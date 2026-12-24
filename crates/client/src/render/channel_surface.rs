use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

pub fn depth(seed: u64, x: f32, z: f32) -> f32 {
    let grid = world_grid(seed);
    if let Some(surface)=grid.surface() {
        return surface.sample(V2::new(Fx::from_num(x),Fx::from_num(z))).depth().to_num();
    }
    let Some(field) = grid.channels() else { return 0.0; };
    if !(0.0..=WORLD_SIZE as f32).contains(&x) || !(0.0..=WORLD_SIZE as f32).contains(&z) { return 20.0; }
    let point = V2::new(Fx::from_num(x), Fx::from_num(z));
    let signed = field.water_at(point).to_num::<f32>();
    if signed >= -0.001 { return 0.0; }
    let measured = field.sample(&field.depth,point).to_num::<f32>();
    if matches!(grid.biome[tile_index(point.x,point.y)], Biome::DeepWater | Biome::ShallowWater) {
        measured.max((-signed * 0.30).clamp(0.0,20.0))
    } else { measured * (-signed / 0.4).clamp(0.0,1.0) }
}
use saladin_sim::{
    Biome, Fx, V2, WORLD_SIZE,
    channels::FIELD_SIZE,
    worldgrid::{tile_index, world_grid},
};

pub fn separate_bed(seed: u64, terrain: &mut Mesh) -> Option<Mesh> {
    if let Some(surface)=world_grid(seed).surface() { return Some(separate_surface(seed,terrain,surface)); }
    use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
    let field = world_grid(seed).channels()?;
    let positions = terrain.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let mut bed = positions.to_vec();
    let mut water_positions = Vec::new();
    let mut depths = Vec::new();
    let mut water_indices = Vec::new();
    let mut remap = vec![u32::MAX; positions.len()];
    let indices: Vec<_> = terrain.indices()?.iter().collect();
    for triangle in indices.chunks_exact(3) {
        let center = triangle.iter().map(|&i| Vec3::from(positions[i])).sum::<Vec3>() / 3.0;
        let p = V2::new(Fx::from_num(center.x), Fx::from_num(center.z));
        if center.x >= 0.0 && center.z >= 0.0 && center.x <= WORLD_SIZE as f32 && center.z <= WORLD_SIZE as f32 && field.water_at(p) > Fx::ZERO { continue; }
        for &i in triangle {
            if remap[i] == u32::MAX {
                let [x,y,z] = positions[i];
                let p = V2::new(Fx::from_num(x), Fx::from_num(z));
                let ocean = matches!(world_grid(seed).biome[tile_index(p.x,p.y)], Biome::DeepWater | Biome::ShallowWater);
                let depth = depth(seed,x,z);
                bed[i][1] = y-depth;
                remap[i] = water_positions.len() as u32;
                water_positions.push(positions[i]);
                depths.push([depth, f32::from(!ocean)]);
            }
            water_indices.push(remap[i]);
        }
    }
    terrain.insert_attribute(Mesh::ATTRIBUTE_POSITION, VertexAttributeValues::Float32x3(bed));
    terrain.compute_area_weighted_normals();
    let mut water = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    water.insert_attribute(Mesh::ATTRIBUTE_POSITION, water_positions);
    water.insert_attribute(Mesh::ATTRIBUTE_UV_0, depths);
    water.insert_indices(Indices::U32(water_indices));
    water.compute_area_weighted_normals();
    Some(water)
}

fn separate_surface(seed:u64,terrain:&mut Mesh,surface:&saladin_sim::surface::SurfaceGrid)->Mesh {
    use bevy::mesh::{Indices,PrimitiveTopology};
    let positions=terrain.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
    let mut bed=positions.to_vec();
    let mut levels=Vec::with_capacity(positions.len());
    let mut depths=Vec::with_capacity(positions.len());
    let mut fresh=Vec::with_capacity(positions.len());
    for (i,&[x,_,z]) in positions.iter().enumerate() {
        let point=V2::new(Fx::from_num(x),Fx::from_num(z));
        let inside=(0.0..=WORLD_SIZE as f32).contains(&x)&&(0.0..=WORLD_SIZE as f32).contains(&z);
        let sample=surface.sample(point);
        let level=if inside {surface.water_level(point).to_num()}else{crate::terrain::ocean_height(seed)};
        bed[i][1]=if inside {sample.ground.to_num()}else{level-20.0};
        levels.push(level);
        depths.push(level-bed[i][1]);
        fresh.push(f32::from(inside && !matches!(world_grid(seed).biome[tile_index(point.x,point.y)],Biome::DeepWater|Biome::ShallowWater)));
    }
    let mut vertices=Vec::new();
    let mut uv=Vec::new();
    let mut indices=Vec::new();
    let mut remap=vec![u32::MAX;positions.len()];
    let source:Vec<_>=terrain.indices().unwrap().iter().collect();
    for tri in source.chunks_exact(3) {
        if tri.iter().all(|&i|depths[i]<=0.0){continue}
        let center=tri.iter().map(|&i|Vec3::from(positions[i])).sum::<Vec3>()/3.0;
        if (0.0..WORLD_SIZE as f32).contains(&center.x)&&(0.0..WORLD_SIZE as f32).contains(&center.z) {
            let x=(center.x*2.0).floor() as usize;
            let y=(center.z*2.0).floor() as usize;
            if !surface.wettable(x,y){continue}
        }
        for &i in tri {
            if remap[i]==u32::MAX {
                remap[i]=vertices.len() as u32;
                vertices.push([positions[i][0],levels[i],positions[i][2]]);
                uv.push([depths[i],fresh[i]]);
            }
            indices.push(remap[i]);
        }
    }
    terrain.insert_attribute(Mesh::ATTRIBUTE_POSITION,bed);
    terrain.compute_area_weighted_normals();
    let mut water=Mesh::new(PrimitiveTopology::TriangleList,RenderAssetUsages::RENDER_WORLD);
    water.insert_attribute(Mesh::ATTRIBUTE_POSITION,vertices);
    water.insert_attribute(Mesh::ATTRIBUTE_UV_0,uv);
    water.insert_indices(Indices::U32(indices));
    water.compute_area_weighted_normals();
    water
}

pub fn image(seed: u64) -> Option<Image> {
    let grid = world_grid(seed);
    let field = grid.channels()?;
    let mut bytes = Vec::with_capacity(FIELD_SIZE * FIELD_SIZE * 16);
    for y in 0..FIELD_SIZE {
        for x in 0..FIELD_SIZE {
            let p = V2::new(
                Fx::from_num(x) * saladin_sim::fx!("0.5"),
                Fx::from_num(y) * saladin_sim::fx!("0.5"),
            );
            let freshwater = !matches!(
                grid.biome[tile_index(p.x, p.y)],
                Biome::DeepWater | Biome::ShallowWater
            );
            let physical=grid.surface().map(|surface| {
                let sample=surface.sample(p);
                let signed=sample.ground-surface.water_level(p);
                (if sample.water.is_some(){signed}else{signed.max(saladin_sim::fx!("0.001"))},sample.depth())
            });
            for value in [
                physical.map_or_else(||field.water_at(p),|v|v.0).to_num::<f32>(),
                physical.map_or_else(||field.sample(&field.depth,p),|v|v.1).to_num::<f32>(),
                f32::from(field.affected(p)),
                f32::from(freshwater),
            ] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
    }
    Some(Image::new(
        Extent3d {
            width: FIELD_SIZE as u32,
            height: FIELD_SIZE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba32Float,
        RenderAssetUsages::RENDER_WORLD,
    ))
}

pub fn apply(seed: u64, images: &mut Assets<Image>, extension: &mut super::terrain_material::TerrainExtension) {
    if let Some(image) = image(seed) {
        extension.channel_map = Some(images.add(image));
        let field = world_grid(seed).channels().unwrap();
        let mut bytes = Vec::with_capacity(FIELD_SIZE * FIELD_SIZE * 8);
        for y in 0..FIELD_SIZE { for x in 0..FIELD_SIZE {
            let point = V2::new(Fx::from_num(x) * saladin_sim::fx!("0.5"), Fx::from_num(y) * saladin_sim::fx!("0.5"));
            for values in [&field.flow_x, &field.flow_y] {
                bytes.extend_from_slice(&field.sample(values, point).to_num::<f32>().to_le_bytes());
            }
        }}
        extension.flow_map = Some(images.add(Image::new(
            Extent3d { width: FIELD_SIZE as u32, height: FIELD_SIZE as u32, depth_or_array_layers: 1 },
            TextureDimension::D2, bytes, TextureFormat::Rg32Float, RenderAssetUsages::RENDER_WORLD,
        )));
        extension.channels = Vec4::new(WORLD_SIZE as f32, 1.0, 0.08, 4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::{Fx, V2, compose_seed};
    #[test]
    fn canonical_bed_mesh_uses_the_simulation_surface() {
        let seed=(compose_seed(1,1)&u32::MAX as u64)|(5u64<<32);
        let surface=world_grid(seed).surface().unwrap();
        let mut mesh=crate::terrain::build_terrain_mesh(seed);
        let water=separate_bed(seed,&mut mesh).unwrap();
        let positions=mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let source:Vec<_>=mesh.indices().unwrap().iter().collect();
        let mut checked=0;
        for tri in source.chunks_exact(3).step_by(31) {
            let p=tri.iter().map(|&i|Vec3::from(positions[i])).sum::<Vec3>()/3.0;
            if p.x<=0.0 || p.z<=0.0 || p.x>=WORLD_SIZE as f32 || p.z>=WORLD_SIZE as f32 {continue}
            let ground=surface.sample(V2::new(Fx::from_num(p.x),Fx::from_num(p.z))).ground.to_num::<f32>();
            assert!((ground-p.y).abs()<0.0001,"mesh/sim ground {p:?}: {ground}");
            checked+=1;
        }
        assert!(checked>1000);
        assert!(water.count_vertices()>1000);
    }
    #[test]
    fn visible_water_depth_is_the_distance_to_the_submerged_mesh() {
        use bevy::mesh::VertexAttributeValues;
        let seed = compose_seed(1,1);
        let mut bed = crate::terrain::build_terrain_mesh(seed);
        let water = separate_bed(seed, &mut bed).unwrap();
        let positions = bed.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let mut ground = std::collections::HashMap::new();
        for p in positions { ground.insert((p[0].to_bits(),p[2].to_bits()),p[1]); }
        let positions = water.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let Some(VertexAttributeValues::Float32x2(depths)) = water.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!("water depth"); };
        let mut submerged = 0;
        for (p,depth) in positions.iter().zip(depths) {
            let bed = ground[&(p[0].to_bits(),p[2].to_bits())];
            assert!((p[1]-bed-depth[0]).abs() < 0.00001);
            assert!(depth[0] >= 0.0);
            submerged += usize::from(depth[0] > 0.3);
        }
        assert!(submerged > 1000);
        for normal in water.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().as_float3().unwrap() {
            let normal = Vec3::from(*normal);
            assert!(normal.is_finite() && normal.y > 0.0);
        }
        for tri in water.indices().unwrap().iter().collect::<Vec<_>>().chunks_exact(3) {
            let [a,b,c] = [positions[tri[0]],positions[tri[1]],positions[tri[2]]].map(Vec3::from);
            assert!((b-a).cross(c-a).y > 0.0);
        }
    }
    #[test]
    fn the_shader_receives_the_authoritative_signed_bank_field() {
        let seed = (compose_seed(4, 0) & u32::MAX as u64) | (3u64 << 32);
        let grid = world_grid(seed);
        let field = grid.channels().unwrap();
        let field_image = image(seed).unwrap();
        let bytes = field_image.data.as_ref().unwrap();
        let n = FIELD_SIZE;
        let sample = |i: usize| f32::from_le_bytes(bytes[i * 16..i * 16 + 4].try_into().unwrap());
        for y in (1..WORLD_SIZE - 1).step_by(3) {
            for x in (1..WORLD_SIZE - 1).step_by(3) {
                let px = x as f32 + 0.73;
                let py = y as f32 + 0.81;
                let p = V2::new(Fx::from_num(px), Fx::from_num(py));
                let a = (py * 2.0).floor() as usize * n + (px * 2.0).floor() as usize;
                let tx = (px * 2.0).fract();
                let ty = (py * 2.0).fract();
                let top = sample(a) + (sample(a + 1) - sample(a)) * tx;
                let bottom = sample(a + n) + (sample(a + n + 1) - sample(a + n)) * tx;
                let gpu = top + (bottom - top) * ty;
                let authority = field.water_at(p).to_num::<f32>();
                assert!(
                    (gpu - authority).abs() < 0.0002,
                    "bank interpolation at{x},{y}: {gpu}/{authority}"
                );
            }
        }
        assert!(image(4).is_none());
    }
}
