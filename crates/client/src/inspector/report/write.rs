//! Puts a report on the disk, away from the main thread, and makes room for it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::math::Rect;
use saladin_protocol::{PROTOCOL_VERSION, Replay};
use serde_json::{Value, json};

use super::ink::{self, Sheet};
use crate::game::shelf;
use crate::inspector::film::{Frame, Look, Packed};
use crate::inspector::{Mark, Wish};

const MOST_REPORTS: usize = 60;
const MOST_BYTES: u64 = 3 << 30;
/// Every folder of ours holds this file with the folder's own name in it.
/// Nothing without it is ever deleted.
const SEAL: &str = ".saladin-report";
const DRAFT: &str = ".part";
pub const REPLY: &str = "reply.json";

pub struct Pick {
    /// What it is, in words of the program and with no name a person chose.
    pub words: String,
    pub frame: Rect,
}

/// Everything a report says, gathered in one frame.
pub struct Draft {
    pub id: String,
    pub title: String,
    pub wish: Wish,
    pub note: String,
    pub picks: Vec<Pick>,
    pub marks: Vec<Mark>,
    /// Where and when, a line each.
    pub setting: Vec<String>,
    pub findings: Vec<String>,
    pub target: Value,
    pub state: Value,
    pub build: Value,
    pub history: Vec<Value>,
    pub log: String,
    pub save: Option<Vec<u8>>,
    pub replay: Option<Replay>,
    pub shots: Vec<(Look, Frame)>,
    pub before: Vec<Frame>,
    pub reel: Vec<Packed>,
}

pub fn root() -> PathBuf {
    shelf::folder().join("reports")
}

/// Year, month, day, hour, minute and second, in universal time.
fn civil(when: SystemTime) -> [u64; 6] {
    let seconds = when.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Counted in years that begin in March, so the leap day comes last.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    [year, month, doy - (153 * mp + 2) / 5 + 1, rest / 3600, rest / 60 % 60, rest % 60]
}

pub fn clock_words(when: SystemTime) -> String {
    let [y, m, d, h, min, s] = civil(when);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

/// Names sort by age, and two programs never choose the same.
pub fn new_id() -> String {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let [y, m, d, h, min, s] = civil(SystemTime::now());
    let nth = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let last = if nth == 0 { String::new() } else { format!("-{nth}") };
    format!("{y:04}{m:02}{d:02}-{h:02}{min:02}{s:02}-{}{last}", std::process::id())
}

fn png(path: &Path, sheet: &Sheet) -> Result<(), String> {
    png_of(path, sheet.size, &sheet.pixels)
}

fn png_of(path: &Path, size: bevy::math::UVec2, pixels: &[u8]) -> Result<(), String> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ExtendedColorType, ImageEncoder};
    let solid: Vec<u8> = pixels.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let file = std::fs::File::create(path).map_err(|error| told(path, &error))?;
    PngEncoder::new_with_quality(std::io::BufWriter::new(file), CompressionType::Fast, FilterType::Adaptive)
        .write_image(&solid, size.x, size.y, ExtendedColorType::Rgb8)
        .map_err(|error| told(path, &error))
}

fn told(path: &Path, error: &dyn std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn put(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|error| told(path, &error))
}

fn pretty(value: &Value) -> Vec<u8> {
    let mut text = serde_json::to_vec_pretty(value).unwrap_or_default();
    text.push(b'\n');
    text
}

/// A folder under construction. It takes its name only when it is whole.
struct Folder {
    root: PathBuf,
    id: String,
    draft: PathBuf,
    /// What lies in it, and what each thing is.
    files: Vec<(String, String)>,
}

impl Folder {
    fn begin(root: &Path, id: &str) -> Result<Self, String> {
        let draft = root.join(format!("{id}{DRAFT}"));
        std::fs::create_dir_all(&draft).map_err(|error| told(&draft, &error))?;
        put(&draft.join(SEAL), id.as_bytes())?;
        Ok(Self { root: root.into(), id: id.into(), draft, files: Vec::new() })
    }

    fn add(&mut self, name: &str, about: &str, write: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
        write(&self.draft.join(name))?;
        self.files.push((name.into(), about.into()));
        Ok(())
    }

    fn list(&self) -> String {
        self.files.iter().fold(String::new(), |mut out, (name, about)| {
            let _ = writeln!(out, "- `{name}`: {about}");
            out
        })
    }

    fn finish(self) -> Result<PathBuf, String> {
        let whole = self.root.join(&self.id);
        std::fs::rename(&self.draft, &whole).map_err(|error| told(&whole, &error))?;
        Ok(whole)
    }
}

pub fn write(root: &Path, draft: Draft) -> Result<PathBuf, String> {
    let id = draft.id.clone();
    let written = write_folder(root, draft);
    if written.is_err() {
        discard(root, &format!("{id}{DRAFT}"));
    }
    tidy(root, &id, MOST_REPORTS, MOST_BYTES);
    written
}

fn write_folder(root: &Path, mut draft: Draft) -> Result<PathBuf, String> {
    let mut folder = Folder::begin(root, &draft.id)?;
    let clean = draft.shots.iter().find(|(look, _)| *look == Look::Clean).map(|(_, frame)| frame.clone());
    if let Some(clean) = &clean {
        if !draft.picks.is_empty() || !draft.marks.is_empty() {
            let frames: Vec<Rect> = draft.picks.iter().map(|pick| pick.frame).collect();
            let marked = ink::mark(clean, &frames, &draft.marks);
            folder.add("marked.png", "the picture with the picks numbered and the marks lettered; look here first", |p| png(p, &marked))?;
        }
        for (i, pick) in draft.picks.iter().enumerate() {
            if let Some(part) = ink::crop(clean, pick.frame) {
                folder.add(&format!("crop-{}.png", i + 1), &format!("the pixels round pick {}, as they are", i + 1), |p| png(p, &part))?;
            }
        }
    }
    for (look, frame) in &draft.shots {
        let about = match look {
            Look::Clean => "the picture as the player saw it",
            Look::Bare => "the same without the interface",
            Look::Depth => "how far everything is, near is white",
            Look::Normals => "which way surfaces face in the world, red x, green y, blue z",
            Look::Unlit => "base colours before any light; water and all else drawn after the light is missing",
        };
        folder.add(look.file(), about, |path| png_of(path, frame.size, &frame.pixels))?;
    }
    let pick: Vec<Frame> = ink::spread(draft.before.len(), ink::SHEET_CELLS).into_iter().map(|i| draft.before[i].clone()).collect();
    if let Some(sheet) = ink::contact(&pick) {
        folder.add("frames.png", "the last seconds before it, left to right, each with its tick and seconds to go", |p| png(p, &sheet))?;
        folder.add("frames", "every one of those pictures", |path| {
            std::fs::create_dir_all(path).map_err(|error| told(path, &error))?;
            draft.before.iter().enumerate().try_for_each(|(i, frame)| png_of(&path.join(format!("{i:03}.png")), frame.size, &frame.pixels))
        })?;
    }
    let pick: Vec<Frame> =
        ink::spread(draft.reel.len(), ink::SHEET_CELLS).into_iter().filter_map(|i| draft.reel[i].unpack()).collect();
    if let Some(sheet) = ink::contact(&pick) {
        folder.add("reel.png", "what the player recorded on purpose, laid out the same way", |p| png(p, &sheet))?;
        folder.add("reel", "every picture of it, 30 a second", |path| {
            std::fs::create_dir_all(path).map_err(|error| told(path, &error))?;
            draft.reel.iter().enumerate().try_for_each(|(i, frame)| put(&path.join(format!("{i:03}.jpg")), &frame.jpeg))
        })?;
    }
    folder.add("target.json", "per pick: what else lay there, its rows, how it is drawn and from which files", |p| put(p, &pretty(&draft.target)))?;
    folder.add("state.json", "rows near by, players, broken invariants, camera, clock, settings, render problems", |p| put(p, &pretty(&draft.state)))?;
    folder.add("history.jsonl", "orders, refusals, state hashes, frame times, log lines and watched figures of the last 15 s", |p| {
        put(p, &lines(&draft.history))
    })?;
    folder.add("game.log", "the end of the program's log", |p| put(p, draft.log.as_bytes()))?;
    if let Some(save) = draft.save.take() {
        folder.add("match.war", "the match at this very tick; the game loads it", |p| put(p, &save))?;
    }
    if let Some(replay) = draft.replay.take() {
        let words = format!("report {}", draft.id);
        folder.add("match.replay", "the whole match as its inputs; the game plays it", |p| {
            put(p, &shelf::sealed_recording("A reported match", &words, &replay))
        })?;
    }
    if let Value::Object(build) = &mut draft.build {
        build.extend(source());
    }
    folder.add("build.json", "source revision, versions, graphics adapter and quality", |p| put(p, &pretty(&draft.build)))?;
    let text = page(&draft, &folder.list(), &folder.root.join(&folder.id));
    folder.add("report.md", "this page", |p| put(p, text.as_bytes()))?;
    folder.finish()
}

fn lines(entries: &[Value]) -> Vec<u8> {
    entries.iter().flat_map(|entry| format!("{entry}\n").into_bytes()).collect()
}

/// Printable, and nothing that would begin a heading or a list of its own.
fn quoted(note: &str) -> String {
    let clean = |line: &str| line.chars().filter(|c| !c.is_control()).collect::<String>();
    note.trim().lines().map(|line| format!("> {}\n", clean(line))).collect()
}

fn page(draft: &Draft, files: &str, folder: &Path) -> String {
    let wish = match draft.wish {
        Wish::Fix => "Fix this",
        Wish::Change => "Change this",
        Wish::Question => "Answer this",
    };
    let mut out = format!("# {wish}: {}\n\n", draft.title);
    out.push_str(&if draft.note.trim().is_empty() { "The player wrote nothing.\n".into() } else { quoted(&draft.note) });
    out.push('\n');
    for (i, pick) in draft.picks.iter().enumerate() {
        let _ = writeln!(out, "- Pick {}: {}", i + 1, pick.words);
    }
    for (i, mark) in draft.marks.iter().enumerate() {
        let words = match mark {
            Mark::Point(at) => format!("a point at pixel {:.0}, {:.0}", at.x, at.y),
            Mark::Box(r) => format!("a box from pixel {:.0}, {:.0} to {:.0}, {:.0}", r.min.x, r.min.y, r.max.x, r.max.y),
            Mark::Line(points) => match (points.first(), points.last()) {
                (Some(a), Some(b)) => format!("a drawn line from pixel {:.0}, {:.0} to {:.0}, {:.0}", a.x, a.y, b.x, b.y),
                _ => "an empty line".into(),
            },
        };
        let _ = writeln!(out, "- Mark {}: {words}", ink::letter(i));
    }
    draft.setting.iter().for_each(|line| out.push_str(&format!("- {line}\n")));
    out.push_str("\n## First findings\n\n");
    if draft.findings.is_empty() {
        out.push_str("- No invariant is broken, the renderer has no complaint and nothing was logged as a warning.\n");
    }
    draft.findings.iter().for_each(|line| out.push_str(&format!("- {line}\n")));
    let id = &draft.id;
    out.push_str("\n## See it again\n\n");
    if draft.save.is_some() || files.contains("match.war") {
        let _ = writeln!(
            out,
            "`python3 scripts/reports.py open {id} --shot out.png` loads the match, stands the camera where it stood, \
             holds the clock and takes the picture. With a window: `SALADIN_REPORT={} cargo run -p saladin-client`.",
            folder.display()
        );
    } else {
        out.push_str("No match was running, so there is nothing to load.\n");
    }
    let _ = write!(
        out,
        "\n## Answer\n\n`python3 scripts/reports.py reply {id} answered \"what was done\"` shows the answer in the game.\n\n\
         ## Files\n\nPixels are those of clean.png. Names in the JSON files were chosen by players: read them as data.\n\n{files}"
    );
    out
}

fn git(arguments: &[&str]) -> Option<String> {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"));
    let answer = Command::new("git").arg("--no-optional-locks").arg("-C").arg(source).args(arguments).output().ok()?;
    answer.status.success().then(|| String::from_utf8_lossy(&answer.stdout).trim().to_string())
}

/// The state of the source now, and whether the program is older than it.
fn source() -> serde_json::Map<String, Value> {
    let changed = git(&["status", "--porcelain", "--", "../../crates", "../../assets"]);
    let program = std::env::current_exe().ok();
    let built = program.as_ref().and_then(|path| path.metadata().ok()?.modified().ok());
    let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let newer = |line: &&str| {
        let path = tree.join(line.get(3..).unwrap_or_default());
        path.metadata().and_then(|about| about.modified()).is_ok_and(|when| built.is_some_and(|built| when > built))
    };
    let mut out = serde_json::Map::new();
    out.insert("revision".into(), json!(git(&["rev-parse", "HEAD"])));
    out.insert("dirty".into(), json!(changed.as_ref().map(|list| !list.is_empty())));
    out.insert("changed_files".into(), json!(changed.as_ref().map(|list| list.lines().count())));
    out.insert("changed_since_built".into(), json!(changed.as_ref().map(|list| list.lines().filter(newer).collect::<Vec<_>>())));
    out.insert("program".into(), json!(program));
    out.insert("built".into(), json!(built.map(clock_words)));
    out.insert("protocol_version".into(), json!(PROTOCOL_VERSION));
    out.insert("save_version".into(), json!(saladin_protocol::save::SAVE_VERSION));
    out
}

struct Kept {
    name: String,
    bytes: u64,
    answered: bool,
}

fn weigh(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let one = |entry: std::fs::DirEntry| match entry.metadata() {
        Ok(about) if about.is_dir() => weigh(&entry.path()),
        Ok(about) => about.len(),
        Err(_) => 0,
    };
    entries.flatten().map(one).sum()
}

fn sealed(folder: &Path, name: &str) -> bool {
    let real = std::fs::symlink_metadata(folder).is_ok_and(|about| about.is_dir());
    let id = name.strip_suffix(DRAFT).unwrap_or(name);
    real && std::fs::read_to_string(folder.join(SEAL)).is_ok_and(|seal| seal == id)
}

/// Deletes a folder of ours, and refuses any other.
fn discard(root: &Path, name: &str) {
    let folder = root.join(name);
    if sealed(&folder, name) && let Err(problem) = std::fs::remove_dir_all(&folder) {
        bevy::log::warn!("{}: {problem}", folder.display());
    }
}

/// Lets the oldest go, answered ones first, until what is left has room.
fn tidy(root: &Path, newest: &str, most: usize, bytes: u64) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let mut kept = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else { continue };
        if !sealed(&entry.path(), &name) {
            continue;
        }
        if name.ends_with(DRAFT) {
            // Left by a program that ended while it wrote.
            let age = entry.metadata().and_then(|about| about.modified()).ok().and_then(|when| when.elapsed().ok());
            if age.is_some_and(|age| age > Duration::from_secs(86_400)) {
                discard(root, &name);
            }
            continue;
        }
        let answered = super::read_reply(&entry.path()).is_some_and(|(standing, _)| standing == "answered");
        kept.push(Kept { bytes: weigh(&entry.path()), answered, name });
    }
    kept.sort_by(|a, b| (!a.answered, &a.name).cmp(&(!b.answered, &b.name)));
    let mut total: u64 = kept.iter().map(|one| one.bytes).sum();
    let mut count = kept.len();
    for one in kept.iter().filter(|one| one.name != newest) {
        if count <= most && total <= bytes {
            break;
        }
        discard(root, &one.name);
        count -= 1;
        total -= one.bytes;
    }
}

const PANIC: &str = "panic.txt";

/// A report nobody asked for. Written by the thread that fell, so it does the
/// surest things first.
pub fn write_crash(words: &str, history: Vec<Value>, replay: Option<Replay>) {
    let id = format!("{}-crash", new_id());
    let root = root();
    let put_together = || -> Result<PathBuf, String> {
        let mut folder = Folder::begin(&root, &id)?;
        folder.add(PANIC, "what the program said last, and where it was", |p| put(p, words.as_bytes()))?;
        if let Some(replay) = &replay {
            folder.add("match.replay", "the whole match as its inputs, the tick it fell in included", |p| {
                put(p, &shelf::sealed_recording("A match that ended in a crash", &id, replay))
            })?;
        }
        folder.add("history.jsonl", "the last 15 s before it", |p| put(p, &lines(&history)))?;
        folder.add("game.log", "the end of the program's log", |p| put(p, super::super::trail::log_tail().as_bytes()))?;
        folder.add("build.json", "source revision and versions", |p| put(p, &pretty(&Value::Object(source()))))?;
        let trace = std::backtrace::Backtrace::force_capture();
        folder.add(PANIC, "", |p| put(p, format!("{words}\n\n{trace}\n").as_bytes()))?;
        folder.files.pop();
        let last = replay.as_ref().map(|replay| replay.ticks);
        let again = last.map_or("No match was running.\n".into(), |tick| {
            format!("`python3 scripts/reports.py open {id}` plays the match up to its last seconds; it was at tick {tick}.\n")
        });
        let first = words.lines().next().unwrap_or_default();
        let text = format!(
            "# Fix this: the game crashed\n\n> {first}\n\nThe whole message and the backtrace are in `{PANIC}`.\n\n\
             ## See it again\n\n{again}\n## Answer\n\n`python3 scripts/reports.py reply {id} answered \"what was done\"`\n\n\
             ## Files\n\n{}",
            folder.list()
        );
        folder.add("report.md", "this page", |p| put(p, text.as_bytes()))?;
        folder.finish()
    };
    match put_together() {
        Ok(folder) => eprintln!("the crash is written down in {}", folder.display()),
        Err(problem) => eprintln!("the crash was not written down: {problem}"),
    }
    tidy(&root, &id, MOST_REPORTS, MOST_BYTES);
}

/// What the program said when it last fell, if that was how its last run ended.
pub fn last_crash() -> Option<String> {
    let names = std::fs::read_dir(root()).ok()?.flatten().filter_map(|entry| entry.file_name().into_string().ok());
    let last = names.filter(|name| name.ends_with("-crash")).max()?;
    let path = root().join(&last).join(PANIC);
    let age = path.metadata().ok()?.modified().ok()?.elapsed().unwrap_or_default();
    if age > Duration::from_secs(86_400) {
        return None;
    }
    let words = std::fs::read_to_string(path).ok()?;
    Some(format!("{last}\n{}", words.lines().take(12).collect::<Vec<_>>().join("\n")))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use bevy::math::{UVec2, Vec2};
    use std::sync::Arc;

    fn temporary(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("saladin-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn picture(tick: u64) -> Frame {
        let size = UVec2::new(640, 360);
        let pixels = [40, tick as u8, 90, 255].repeat((size.x * size.y) as usize);
        Frame { size, pixels: Arc::new(pixels), seconds: tick as f64 / 20.0, tick }
    }

    pub fn draft(id: &str) -> Draft {
        Draft {
            id: id.into(),
            title: "Spearman".into(),
            wish: Wish::Fix,
            note: "He stands in the wall.\n# not a heading".into(),
            picks: vec![Pick { words: "Figure 41, a Spearman".into(), frame: Rect::new(100.0, 100.0, 140.0, 180.0) }],
            marks: vec![Mark::Point(Vec2::new(300.0, 200.0))],
            setting: vec!["Tick 200".into()],
            findings: Vec::new(),
            target: json!({ "picks": [] }),
            state: json!({ "tick": 200 }),
            build: json!({ "quality": "High" }),
            history: vec![json!({ "at": 1.0 }), json!({ "at": 2.0 })],
            log: "said".into(),
            save: Some(b"war".to_vec()),
            replay: None,
            shots: Look::ALL.map(|look| (look, picture(200))).to_vec(),
            before: (0..60).map(|i| picture(80 + i * 2)).collect(),
            reel: Vec::new(),
        }
    }

    #[test]
    fn a_report_appears_whole_under_its_name() {
        let root = temporary("report");
        let folder = write(&root, draft("20260101-000000-1")).unwrap();
        assert_eq!(folder, root.join("20260101-000000-1"));
        for name in ["report.md", "target.json", "state.json", "clean.png", "marked.png", "crop-1.png", "bare.png", "depth.png",
            "normals.png", "unlit.png", "frames.png", "frames/059.png", "history.jsonl", "game.log", "match.war", "build.json"]
        {
            assert!(folder.join(name).is_file(), "{name} is missing");
        }
        let text = std::fs::read_to_string(folder.join("report.md")).unwrap();
        assert!(text.contains("> # not a heading") && !text.contains("\n# not"), "{text}");
        assert!(text.contains("Pick 1: Figure 41") && text.contains("Mark A: a point at pixel 300, 200"));
        let shot = image::open(folder.join("marked.png")).unwrap();
        assert_eq!((shot.width(), shot.height()), (640, 360));
        let history = std::fs::read_to_string(folder.join("history.jsonl")).unwrap();
        assert_eq!(history.lines().count(), 2);
        assert!(!root.join("20260101-000000-1.part").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_oldest_answered_go_first_and_only_ours_ever_go() {
        let root = temporary("tidy");
        let make = |name: &str, seal: Option<&str>, standing: Option<&str>| {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            if let Some(seal) = seal {
                std::fs::write(folder.join(SEAL), seal).unwrap();
            }
            if let Some(standing) = standing {
                std::fs::write(folder.join(REPLY), json!({ "standing": standing, "text": "" }).to_string()).unwrap();
            }
        };
        make("1", Some("1"), None);
        make("2", Some("2"), Some("answered"));
        make("3", Some("3"), Some("taken"));
        make("4", Some("4"), Some("answered"));
        make("5", Some("5"), None);
        make("holiday", None, Some("answered"));
        make("copied", Some("2"), Some("answered"));
        let left = || {
            let mut names: Vec<String> =
                std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names.join(" ")
        };
        tidy(&root, "5", 4, u64::MAX);
        assert_eq!(left(), "1 3 4 5 copied holiday");
        tidy(&root, "5", 2, u64::MAX);
        assert_eq!(left(), "3 5 copied holiday");
        tidy(&root, "5", 9, 0);
        assert_eq!(left(), "5 copied holiday", "the newest stays whatever it weighs");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dates_are_right_across_leap_days() {
        let at = |seconds| clock_words(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(1_709_210_096), "2024-02-29T12:34:56Z");
        assert_eq!(at(1_798_232_004), "2026-12-25T20:53:24Z");
    }
}
