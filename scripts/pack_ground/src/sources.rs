/// Name of the list, beside the packed arrays, of the files they were made of.
pub const LIST: &str = "sources.txt";

/// One line for every file under `layers`: its hash and its name, by name.
pub fn list(layers: &std::path::Path) -> std::io::Result<String> {
    let mut names: Vec<String> = std::fs::read_dir(layers)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()?;
    names.retain(|name| name.ends_with(".png") || name.ends_with(".json"));
    names.sort();
    names.into_iter().map(|name| Ok(format!("{:016x} {name}\n", hash(&std::fs::read(layers.join(&name))?)))).collect()
}

/// FNV-1a over eight bytes at a time: it only has to notice an edit, and the
/// build waits for it.
fn hash(bytes: &[u8]) -> u64 {
    let step = |state: u64, word: u64| (state ^ word).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
    let chunks = bytes.chunks_exact(8);
    let rest = chunks.remainder().iter().fold(0, |word, byte| word << 8 | u64::from(*byte));
    let state = chunks.fold(0xcbf2_9ce4_8422_2325, |state, chunk| {
        step(state, u64::from_le_bytes(chunk.try_into().expect("chunks of eight")))
    });
    step(step(state, rest), bytes.len() as u64)
}

/// Names whose lines differ between two lists.
pub fn changed(packed: &str, now: &str) -> Vec<String> {
    let differs = |a: &str, b: &str| -> Vec<String> {
        a.lines()
            .filter(|line| !b.lines().any(|other| other == *line))
            .filter_map(|line| line.split_once(' ').map(|(_, name)| name.to_owned()))
            .collect()
    };
    let mut names = differs(packed, now);
    names.extend(differs(now, packed));
    names.sort();
    names.dedup();
    names
}
