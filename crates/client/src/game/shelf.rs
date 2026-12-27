//! What is kept on disk: saved matches, recordings, and the seat in a match
//! this player may return to.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Notice};
use saladin_interface::state::{Forms, Library, Shelf};
use saladin_interface::words;
use saladin_protocol::replay::Replay;
use saladin_protocol::save::Loaded;
use saladin_protocol::{GameId, Map, Phase, Realm, TICKS_PER_SECOND, Tick};
use serde::{Deserialize, Serialize};

use super::session::Session;

const MAGIC: &[u8; 4] = b"SLDC";
const SAVES: &str = "saves";
const RECORDINGS: &str = "recordings";
/// Shorter matches are not worth a place on the shelf.
const WORTH_KEEPING: u64 = 60 * TICKS_PER_SECOND;

/// What stands on the cover, so a list need not open the books.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cover {
    title: String,
    detail: String,
}

pub fn folder() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(".local/share")
    });
    base.join("saladin")
}

pub fn stamp() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Writes beside the old file and swaps, so a failure leaves the old one whole.
fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let directory = path.parent().ok_or_else(|| std::io::Error::other("the file has no folder"))?;
    std::fs::create_dir_all(directory)?;
    let draft = path.with_extension(format!("{}.part", std::process::id()));
    let written = std::fs::File::create(&draft)
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&draft, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    written
}

fn bind(cover: &Cover, body: &[u8]) -> Vec<u8> {
    let cover = serde_json::to_vec(cover).expect("two strings serialize");
    let mut out = MAGIC.to_vec();
    out.extend((cover.len() as u32).to_le_bytes());
    out.extend(cover);
    out.extend(body);
    out
}

fn unbind(bytes: &[u8]) -> Option<(Cover, &[u8])> {
    let (len, rest) = bytes.strip_prefix(MAGIC)?.split_first_chunk()?;
    let (cover, body) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
    Some((serde_json::from_slice(cover).ok()?, body))
}

/// The cover, and whether this build opens what lies under it, without reading
/// the rest of the file.
fn cover(path: &Path) -> Option<(Cover, bool)> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    unbind(&head).map(|(cover, body)| (cover, Loaded::opens(body) || Replay::opens(body)))
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{} cannot be read: {error}", path.display()))?;
    unbind(&bytes).map(|(_, body)| body.to_vec()).ok_or_else(|| "This is not a match of this game".into())
}

/// The running match as a file that `shell::open` takes up again. Looks only.
pub fn sealed_save(world: &mut World) -> Vec<u8> {
    bind(&describe(world), &saladin_protocol::save::save(world))
}

#[cfg(test)]
pub fn unsealed(bytes: &[u8]) -> Option<&[u8]> {
    unbind(bytes).map(|(_, body)| body)
}

/// A recording as such a file.
pub fn sealed_recording(title: &str, detail: &str, replay: &saladin_protocol::Replay) -> Vec<u8> {
    bind(&Cover { title: title.into(), detail: detail.into() }, &replay.encode())
}

fn describe(world: &mut World) -> Cover {
    let me = world.resource::<LocalPlayer>().id;
    let mut realms: Vec<(u64, String, u8)> =
        world.query::<(&GameId, &Realm)>().iter(world).map(|(id, r)| (id.0, r.name.clone(), r.team)).collect();
    realms.sort_by_key(|(id, ..)| (*id != me, *id));
    let own = realms.first().map(|r| r.2);
    let names = |ours: bool| {
        let side: Vec<&str> = realms.iter().filter(|r| (Some(r.2) == own) == ours).map(|r| r.1.as_str()).collect();
        side.join(", ")
    };
    let title = format!("{} against {}", names(true), names(false));
    let clock = words::clock(world.resource::<Tick>().0);
    let place = world.get_resource::<Map>().map_or("", |map| words::theatre(map.spec().theatre).0);
    Cover { title, detail: format!("{place}, {clock} played") }
}

/// Each sitting has one save, and saving again replaces it.
pub fn save(world: &mut World) -> Result<(), String> {
    let session = world.get_resource::<Session>().filter(|session| !session.networked());
    let began = session.map(|session| session.began).ok_or("Only a match on this machine can be saved")?;
    if world.resource::<saladin_protocol::Match>().phase == Phase::Forming {
        return Err("There is nothing to save yet".into());
    }
    let bytes = bind(&describe(world), &saladin_protocol::save::save(world));
    write(&folder().join(SAVES).join(format!("{began}.war")), &bytes)
        .map_err(|error| format!("The game was not saved: {error}"))?;
    world.write_message(Notice::Saved);
    Ok(())
}

/// Puts the recording of the running match on the shelf.
pub fn keep_recording(world: &mut World) {
    let Some(session) = world.get_resource::<Session>() else { return };
    let began = session.began;
    let Some(replay) = session.driver.recording().filter(|r| r.ticks - r.first >= WORTH_KEEPING) else { return };
    let body = replay.encode();
    let bytes = bind(&describe(world), &body);
    if let Err(problem) = write(&folder().join(RECORDINGS).join(format!("{began}.war")), &bytes) {
        error!("the match was not recorded: {problem}");
    }
}

fn files(folder: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|end| end == "war"))
        .filter_map(|path| Some((path.clone(), std::fs::metadata(&path).ok()?.modified().ok()?)))
        .collect();
    found.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    found
}

pub fn latest_save() -> Option<PathBuf> {
    files(&folder().join(SAVES)).into_iter().map(|(path, _)| path).find(|path| cover(path).is_some_and(|(_, opens)| opens))
}

fn ago(gone: Duration) -> String {
    let minutes = gone.as_secs() / 60;
    match minutes {
        0..2 => "just now".into(),
        2..60 => format!("{minutes} minutes ago"),
        60..120 => "an hour ago".into(),
        120..1440 => format!("{} hours ago", minutes / 60),
        1440..2880 => "yesterday".into(),
        _ => format!("{} days ago", minutes / 1440),
    }
}

fn list(folder: &Path, now: SystemTime) -> Vec<Shelf> {
    let mut found: Vec<(SystemTime, Shelf)> = Vec::new();
    for (name, recorded) in [(SAVES, false), (RECORDINGS, true)] {
        found.extend(files(&folder.join(name)).into_iter().filter_map(|(path, when)| {
            let (cover, opens) = cover(&path)?;
            let detail = format!("{}, {}", cover.detail, ago(now.duration_since(when).unwrap_or_default()));
            Some((when, Shelf { path: path.to_string_lossy().into_owned(), title: cover.title, detail, recorded, opens }))
        }));
    }
    found.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
    found.into_iter().map(|(_, shelf)| shelf).collect()
}

/// A seat left while its match went on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Absent {
    pub address: String,
    pub code: String,
    pub token: u64,
}

fn absent_file() -> PathBuf {
    folder().join("absent.json")
}

pub fn absent() -> Option<Absent> {
    serde_json::from_slice(&std::fs::read(absent_file()).ok()?).ok()
}

pub fn remember(absent: &Absent) {
    let bytes = serde_json::to_vec(absent).expect("plain fields serialize");
    if let Err(problem) = write(&absent_file(), &bytes) {
        error!("the way back to this match was not kept: {problem}");
    }
}

pub fn forget() {
    let _ = std::fs::remove_file(absent_file());
}

/// The title and the list of chronicles are read again whenever they are shown.
pub fn look(mut library: ResMut<Library>, mut forms: ResMut<Forms>) {
    library.set_if_neq(Library { kept: list(&folder(), SystemTime::now()) });
    let absent = absent().map(|a| (a.code, a.token));
    if forms.absent != absent {
        forms.absent = absent;
    }
}

const WORD: &str = "word.txt";

/// The last picture stands still and no words can be drawn over it any more, so
/// the match is saved, the reason written down and the window closed.
pub fn close_for_want_of_memory(world: &mut World) {
    let folder = folder();
    let played = world.get_resource::<Session>().is_some_and(|s| !s.networked() && s.driver.tick - s.first >= WORTH_KEEPING);
    let kept = match played.then(|| save(world)) {
        Some(Ok(())) => " Your match was saved.",
        Some(Err(_)) => " Your match could not be saved.",
        None => "",
    };
    let words = format!(
        "The graphics card ran out of memory and the game had to close.{kept} Close other programs or lower the graphics quality."
    );
    error!("{words}");
    if let Err(problem) = write(&folder.join(WORD), words.as_bytes()) {
        error!("the reason was not written down: {problem}");
    }
    world.write_message(AppExit::error());
}

/// Tells once why the last sitting ended.
pub fn pass_on_the_word(mut notices: MessageWriter<Notice>) {
    if let Some(words) = take_word(&folder()) {
        notices.write(Notice::Said(words));
    }
}

fn take_word(folder: &Path) -> Option<String> {
    let path = folder.join(WORD);
    let words = std::fs::read_to_string(&path).ok()?;
    if let Err(problem) = std::fs::remove_file(&path) {
        warn!("{}: {problem}", path.display());
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_leaves_the_old_file_whole_and_covers_are_read_alone() {
        let root = std::env::temp_dir().join(format!("saladin-shelf-{}", std::process::id()));
        let path = root.join(SAVES).join("5.war");
        let cover_ = |title: &str| Cover { title: title.into(), detail: "Outremer, 1:00 played".into() };
        write(&path, &bind(&cover_("First"), &[7; 9000])).unwrap();
        write(&path, &bind(&cover_("Second"), &[8; 9000])).unwrap();
        assert!(write(&path.join("below/file.war"), b"third").is_err());
        assert_eq!(read(&path).unwrap(), [8; 9000]);
        std::fs::create_dir_all(root.join(RECORDINGS)).unwrap();
        std::fs::write(root.join(RECORDINGS).join("6.war"), b"rubbish").unwrap();
        let shown = list(&root, SystemTime::now() + Duration::from_secs(3 * 86_400));
        assert_eq!(shown.len(), 1, "rubbish was listed, or a draft was left behind");
        assert_eq!((shown[0].title.as_str(), shown[0].recorded), ("Second", false));
        assert!(!shown[0].opens, "a war no build can read is offered");
        write(&path, &bind(&cover_("Third"), &[&b"SLDN"[..], &saladin_protocol::save::SAVE_VERSION.to_le_bytes(), &[0; 9000]].concat())).unwrap();
        assert!(list(&root, SystemTime::now())[0].opens);
        write(&path, &bind(&cover_("Second"), &[8; 9000])).unwrap();
        assert_eq!(shown[0].detail, "Outremer, 1:00 played, 3 days ago");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_reason_for_an_abrupt_end_is_told_once() {
        let folder = std::env::temp_dir().join(format!("saladin-word-{}", std::process::id()));
        write(&folder.join(WORD), b"The card is full.").unwrap();
        assert_eq!(take_word(&folder).as_deref(), Some("The card is full."));
        assert_eq!(take_word(&folder), None);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
