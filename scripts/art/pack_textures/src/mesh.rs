//! Moves a GLB's texture coordinates onto its cell of a page.

use std::error::Error;

use serde_json::Value;

const FLOAT: u64 = 5126;

pub fn moved(glb: &[u8], scale: f32, offset: [f32; 2]) -> Result<Vec<u8>, Box<dyn Error>> {
    let word = |at: usize| glb.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("four bytes")) as usize).ok_or("short file");
    if glb.get(..4) != Some(b"glTF") {
        return Err("not a GLB".into());
    }
    let length = word(12)?;
    let document: Value = serde_json::from_slice(glb.get(20..20 + length).ok_or("short file")?)?;
    let binary = 20 + length + 8;
    let mut accessors: Vec<u64> = document["meshes"]
        .as_array()
        .ok_or("no meshes")?
        .iter()
        .flat_map(|mesh| mesh["primitives"].as_array().into_iter().flatten())
        .map(|primitive| primitive["attributes"]["TEXCOORD_0"].as_u64().ok_or("a primitive without texture coordinates"))
        .collect::<Result<_, _>>()?;
    accessors.sort_unstable();
    accessors.dedup();
    let mut out = glb.to_vec();
    for index in accessors {
        let accessor = &document["accessors"][index as usize];
        if accessor["componentType"].as_u64() != Some(FLOAT) || accessor.get("min").is_some() {
            return Err("texture coordinates are not plain floats".into());
        }
        let view = &document["bufferViews"][accessor["bufferView"].as_u64().ok_or("no view")? as usize];
        let start = binary + (view["byteOffset"].as_u64().unwrap_or(0) + accessor["byteOffset"].as_u64().unwrap_or(0)) as usize;
        let stride = view["byteStride"].as_u64().unwrap_or(8) as usize;
        for i in 0..accessor["count"].as_u64().ok_or("no count")? as usize {
            for (axis, shift) in offset.iter().enumerate() {
                let at = start + i * stride + axis * 4;
                let bytes = out.get_mut(at..at + 4).ok_or("short file")?;
                let value = f32::from_le_bytes((&*bytes).try_into()?);
                if !(-1e-4..=1.0001).contains(&value) {
                    return Err(format!("texture coordinate {value} leaves the sheet").into());
                }
                bytes.copy_from_slice(&(value.clamp(0.0, 1.0) * scale + shift).to_le_bytes());
            }
        }
    }
    Ok(out)
}
