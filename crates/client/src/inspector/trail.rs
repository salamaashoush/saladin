//! The last seconds as facts: orders given and refused, what the program wrote
//! to its log, how long frames took, and where watched things were.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use bevy::log::tracing::field::{Field, Visit};
use bevy::log::tracing::{Event, Subscriber};
use bevy::log::tracing_subscriber::layer::Context;
use bevy::log::tracing_subscriber::{Layer, registry::Registry};
use bevy::log::{BoxedLayer, Level};
use bevy::prelude::*;
use bevy::time::Real;
use saladin_bridge::{FrameSet, Screen, Selection, Settings};
use saladin_protocol::{Body, GameId, GameIndex, PlayerCommand, Recorder, Refusal, Soldier, StateHash, Tick};
use serde_json::{Value, json};

use super::{Inspector, Subject};
use crate::game::{Happenings, LocalInput, session::Session};
use crate::render::actors::clips::Clip;
use crate::render::actors::figures::{Cast, Figure};
use crate::render::actors::scene::ActorId;
use crate::render::core::frame::Frame;
use crate::render::core::sim_source::flat;
use crate::render::sync::row_of;

const SPAN: f64 = 15.0;
/// Figures followed at once, those nearest the middle of the view first.
const FOLLOWED: usize = 512;
/// Moments of one thing written to a report, the newest of them.
const LINES_OF_LOG: usize = 2000;
const LOG_FILES: usize = 10;
const LOG_FILE_BYTES: u64 = 8 << 20;
/// Orders and refusals kept, however quickly a script gives them.
const MOST_NOTES: usize = 4000;

enum What {
    Order(PlayerCommand),
    Refused(Refusal),
    Tick(u64),
    /// Frames of one second: how many, their mean and the longest.
    Pace { frames: u32, mean: f32, worst: f32 },
    /// A frame that took far longer than those before it.
    Slow { ms: f32, usual: f32 },
}

struct Note {
    at: f64,
    tick: u64,
    what: What,
}

/// Where a figure was and what it did in one tick.
#[derive(Clone, Copy)]
struct Seen {
    id: ActorId,
    /// As the simulation has it, and as it was drawn.
    row: Option<Vec2>,
    drawn: Vec3,
    clip: Clip,
    cycle: f32,
    target: u64,
}

struct Moment {
    at: f64,
    tick: u64,
    seen: Vec<Seen>,
}

#[derive(Default)]
struct Pages {
    notes: VecDeque<Note>,
    moments: VecDeque<Moment>,
    watched: Vec<ActorId>,
    /// Instants on the clock the log uses, for the program's own seconds.
    zero: Option<Instant>,
}

#[derive(Resource, Clone, Default)]
pub struct Trail(Arc<Mutex<Pages>>);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Trail {
    /// One entry to a line, oldest first.
    pub fn lines(&self) -> Vec<Value> {
        written(&held(&self.0))
    }

    /// What one figure did over the last seconds, a tick to a line.
    pub fn of(&self, id: ActorId) -> Vec<Value> {
        let pages = held(&self.0);
        let seen = |moment: &Moment| moment.seen.iter().find(|seen| seen.id == id).map(|seen| told(moment, seen));
        pages.moments.iter().filter_map(seen).collect()
    }
}

fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn told(moment: &Moment, seen: &Seen) -> Value {
    json!({
        "at": round(moment.at),
        "tick": moment.tick,
        "id": seen.id,
        "row": seen.row.map(|at| [round(at.x.into()), round(at.y.into())]),
        "drawn": seen.drawn.to_array().map(|v| round(v.into())),
        "clip": format!("{:?}", seen.clip),
        "cycle": round(seen.cycle.into()),
        "target": seen.target,
    })
}

fn written(pages: &Pages) -> Vec<Value> {
    let mut lines: Vec<(f64, Value)> = Vec::new();
    for note in &pages.notes {
        let mut line = match &note.what {
            What::Order(command) => {
                let command = serde_json::to_value(command).map(saladin_protocol::devctl::readable).unwrap_or_default();
                json!({ "order": command })
            }
            What::Refused(refusal) => json!({
                "refused": refusal.why.to_string(),
                "player": refusal.player,
                "place": refusal.at.map(|at| flat(at).to_array()),
            }),
            What::Tick(hash) => json!({ "hash": format!("{hash:016x}") }),
            What::Pace { frames, mean, worst } => json!({ "frames": frames, "mean_ms": round((*mean).into()), "worst_ms": round((*worst).into()) }),
            What::Slow { ms, usual } => json!({ "slow_frame_ms": round((*ms).into()), "usual_ms": round((*usual).into()) }),
        };
        line["at"] = json!(round(note.at));
        line["tick"] = json!(note.tick);
        lines.push((note.at, line));
    }
    for moment in &pages.moments {
        for seen in moment.seen.iter().filter(|seen| pages.watched.contains(&seen.id)) {
            lines.push((moment.at, told(moment, seen)));
        }
    }
    if let (Some(zero), Ok(log)) = (pages.zero, LOG.try_lock()) {
        let now = zero.elapsed().as_secs_f64();
        for line in &log.lines {
            let at = line.when.saturating_duration_since(zero).as_secs_f64();
            if now - at <= SPAN {
                let said = json!({ "at": round(at), "log": line.level.as_str(), "from": line.from, "text": line.text });
                lines.push((at, said));
            }
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    lines.into_iter().map(|(_, line)| line).collect()
}

pub fn plugin(app: &mut App) {
    let trail = Trail::default();
    *held(&RUNNING_TRAIL) = Some(trail.clone());
    app.insert_resource(trail)
        .add_systems(First, pace.after(bevy::time::TimeSystems))
        .add_systems(
            Update,
            (
                orders.after(FrameSet::Control).before(FrameSet::Advance),
                (refusals, ticks).chain().after(FrameSet::Advance).before(FrameSet::Publish),
            )
                .run_if(resource_exists::<Session>)
                .run_if(kept),
        )
        .add_systems(
            Update,
            follow
                .after(crate::render::actors::ActorSystems::Draw)
                .run_if(in_state(Screen::Playing))
                .run_if(kept),
        )
        .add_systems(
            Last,
            (
                hold_recording.run_if(resource_exists_and_changed::<Session>),
                let_go.run_if(resource_removed::<Session>),
            ),
        );
}

fn kept(settings: Option<Res<Settings>>) -> bool {
    settings.is_some_and(|settings| settings.inspector)
}

fn forget(pages: &mut Pages, now: f64) {
    while pages.notes.front().is_some_and(|note| now - note.at > SPAN) || pages.notes.len() > MOST_NOTES {
        pages.notes.pop_front();
    }
}

#[derive(Default)]
struct Second {
    began: f64,
    frames: u32,
    total: f32,
    worst: f32,
    usual: f32,
}

fn pace(time: Res<Time<Real>>, tick: Option<Res<Tick>>, settings: Option<Res<Settings>>, trail: Res<Trail>, mut second: Local<Second>) {
    let now = time.elapsed_secs_f64();
    let mut pages = held(&trail.0);
    if pages.zero.is_none() {
        pages.zero = Some(time.startup());
    }
    if !kept(settings) {
        return;
    }
    let tick = tick.map_or(0, |tick| tick.0);
    let ms = time.delta_secs() * 1000.0;
    let usual = second.usual;
    // Twice the usual and a picture of a slow screen on top cannot be missed.
    if usual > 0.0 && ms > usual * 2.0 + 1000.0 / 60.0 {
        pages.notes.push_back(Note { at: now, tick, what: What::Slow { ms, usual } });
    }
    second.usual = if usual > 0.0 { usual + (ms - usual) * 0.05 } else { ms };
    second.frames += 1;
    second.total += ms;
    second.worst = second.worst.max(ms);
    if now - second.began >= 1.0 {
        let what = What::Pace { frames: second.frames, mean: second.total / second.frames as f32, worst: second.worst };
        pages.notes.push_back(Note { at: now, tick, what });
        *second = Second { began: now, usual: second.usual, ..default() };
    }
    forget(&mut pages, now);
}

fn orders(time: Res<Time<Real>>, tick: Res<Tick>, given: Res<LocalInput>, trail: Res<Trail>) {
    if given.0.is_empty() {
        return;
    }
    let at = time.elapsed_secs_f64();
    let note = |command: &PlayerCommand| Note { at, tick: tick.0, what: What::Order(command.clone()) };
    held(&trail.0).notes.extend(given.0.iter().map(note));
}

fn refusals(time: Res<Time<Real>>, tick: Res<Tick>, happened: Res<Happenings>, trail: Res<Trail>) {
    if happened.refusals.is_empty() {
        return;
    }
    let at = time.elapsed_secs_f64();
    let note = |refusal: &Refusal| Note { at, tick: tick.0, what: What::Refused(refusal.clone()) };
    held(&trail.0).notes.extend(happened.refusals.iter().map(note));
}

fn ticks(time: Res<Time<Real>>, tick: Res<Tick>, hash: Res<StateHash>, trail: Res<Trail>, mut last: Local<u64>) {
    if *last != tick.0 {
        *last = tick.0;
        held(&trail.0).notes.push_back(Note { at: time.elapsed_secs_f64(), tick: tick.0, what: What::Tick(hash.0) });
    }
}

/// Follows everybody near the middle of the view, for nobody knows yet which
/// of them will be asked about.
fn follow(
    (time, tick, frame, trail): (Res<Time<Real>>, Res<Tick>, Res<Frame>, Res<Trail>),
    (inspector, selection): (Res<Inspector>, Res<Selection>),
    (cast, index): (Res<Cast>, Res<GameIndex>),
    figures: Query<(&Figure, &Transform)>,
    rows: Query<(Option<&Body>, Option<&Soldier>)>,
    members: Query<(&GameId, &saladin_protocol::Member)>,
    (mut last, mut near): (Local<u64>, Local<Vec<(f32, ActorId, Entity)>>),
) {
    let mut pages = held(&trail.0);
    if selection.is_changed() || inspector.is_changed() {
        pages.watched.clear();
        pages.watched.extend(inspector.picked.iter().filter_map(|found| match found.subject {
            Subject::Figure(id) => Some(id),
            _ => None,
        }));
        pages.watched.extend(selection.men.iter().chain(&selection.settlers).chain(&selection.other));
        pages.watched.extend(members.iter().filter(|(_, member)| selection.companies.contains(&member.0)).map(|(id, _)| id.0));
    }
    if *last == tick.0 {
        return;
    }
    *last = tick.0;
    let focus = frame.focus.xz();
    near.clear();
    near.extend(cast.figures.iter().filter_map(|(id, entity)| {
        let (_, at) = figures.get(*entity).ok()?;
        Some((at.translation.xz().distance_squared(focus), *id, *entity))
    }));
    if near.len() > FOLLOWED {
        near.select_nth_unstable_by(FOLLOWED, |a, b| a.0.total_cmp(&b.0));
        near.truncate(FOLLOWED);
    }
    let now = time.elapsed_secs_f64();
    let old = pages.moments.front().is_some_and(|moment| now - moment.at > SPAN);
    let mut seen = if old { pages.moments.pop_front().map(|moment| moment.seen).unwrap_or_default() } else { Vec::new() };
    // A slow stretch leaves more than one behind the span.
    while pages.moments.front().is_some_and(|moment| now - moment.at > SPAN) {
        pages.moments.pop_front();
    }
    seen.clear();
    seen.extend(near.iter().filter_map(|(_, id, entity)| {
        let (figure, at) = figures.get(*entity).ok()?;
        let (body, soldier) = index.get(row_of(*id)).and_then(|row| rows.get(row).ok()).unwrap_or_default();
        Some(Seen {
            id: *id,
            row: body.map(|body| flat(body.pos)),
            drawn: at.translation,
            clip: figure.clip(),
            cycle: figure.cycle(frame.time.x),
            target: soldier.map_or(0, |soldier| soldier.target),
        })
    }));
    pages.moments.push_back(Moment { at: now, tick: tick.0, seen });
}

static RUNNING_TRAIL: Mutex<Option<Trail>> = Mutex::new(None);
/// The recording of the running match, which a crash has to find by itself.
static RUNNING_MATCH: Mutex<Option<Recorder>> = Mutex::new(None);

fn hold_recording(session: Res<Session>, mut began: Local<Option<u64>>) {
    // The session changes every tick, its recording never.
    if *began != Some(session.began) || held(&RUNNING_MATCH).is_none() {
        *began = Some(session.began);
        *held(&RUNNING_MATCH) = session.driver.recorder();
    }
}

fn let_go() {
    *held(&RUNNING_MATCH) = None;
}

// What the program writes to its log.

struct Line {
    when: Instant,
    level: Level,
    from: std::borrow::Cow<'static, str>,
    text: String,
}

struct Log {
    lines: VecDeque<Line>,
    /// Texts of lines gone by, to write new ones into.
    spare: Vec<String>,
}

static LOG: Mutex<Log> = Mutex::new(Log { lines: VecDeque::new(), spare: Vec::new() });
/// How the last run ended, if it ended badly.
static LAST_WORDS: OnceLock<String> = OnceLock::new();

#[derive(Default)]
struct Said {
    text: String,
    /// Where it came from, for lines handed on from the plain `log` crate.
    from: Option<String>,
}

impl Visit for Said {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_debug(field, &format_args!("{value}"));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write;
        match field.name() {
            "log.target" => return self.from = Some(format!("{value:?}")),
            "log.module_path" | "log.file" | "log.line" => return,
            _ => {}
        }
        // Writing to a string cannot fail.
        let _ = if field.name() == "message" { write!(self.text, "{value:?}") } else { write!(self.text, " {}={value:?}", field.name()) };
    }
}

struct Listener(Option<Mutex<Sender<String>>>);

impl<S: Subscriber> Layer<S> for Listener {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let about = event.metadata();
        let mut said = Said { text: LOG.try_lock().ok().and_then(|mut log| log.spare.pop()).unwrap_or_default(), from: None };
        said.text.clear();
        event.record(&mut said);
        let from = said.from.map_or(std::borrow::Cow::Borrowed(about.target()), std::borrow::Cow::Owned);
        if let Some(Ok(file)) = self.0.as_ref().map(Mutex::lock) {
            let _ = file.send(format!("{} {:>5} {}: {}\n", super::report::clock_words(SystemTime::now()), about.level(), from, said.text));
        }
        let mut log = held(&LOG);
        if log.lines.len() >= LINES_OF_LOG && let Some(old) = log.lines.pop_front() {
            log.spare.push(old.text);
        }
        log.lines.push_back(Line { when: Instant::now(), level: *about.level(), from, text: said.text });
    }
}

fn log_folder() -> PathBuf {
    crate::game::shelf::folder().join("log")
}

/// The end of the program's log, including what it said when it last died.
pub fn log_tail() -> String {
    let mut out = String::new();
    if let Some(words) = LAST_WORDS.get() {
        out.push_str("The run before this one ended badly:\n");
        out.push_str(words);
        out.push_str("\nThis run:\n");
    }
    // The crash writer comes here too, and must not wait for a lock its own
    // thread may hold.
    let Ok(log) = LOG.try_lock() else { return out };
    let now = Instant::now();
    for line in &log.lines {
        let ago = now.saturating_duration_since(line.when).as_secs_f32();
        out.push_str(&format!("-{ago:.2}s {:>5} {}: {}\n", line.level, line.from, line.text));
    }
    out
}

/// Errors and warnings of the last seconds, newest last.
pub fn complaints() -> Vec<String> {
    let Ok(log) = LOG.try_lock() else { return Vec::new() };
    let recent = |line: &&Line| line.level <= Level::WARN && line.when.elapsed().as_secs_f64() <= SPAN;
    log.lines.iter().filter(recent).map(|line| format!("{} {}: {}", line.level, line.from, line.text)).collect()
}

/// For `LogPlugin::custom_layer`. The first thing the program sets up, so it
/// also readies the crash writer.
pub fn listen(app: &mut App) -> Option<BoxedLayer> {
    if !kept_from_the_start(app) {
        return None;
    }
    if let Some(words) = super::report::last_crash() {
        let _ = LAST_WORDS.set(words);
    }
    watch_for_panics();
    let (send, lines) = channel();
    let writer = std::thread::Builder::new().name("log".into()).spawn(move || write_log(&lines));
    let layer: Box<dyn Layer<Registry> + Send + Sync> = Box::new(Listener(writer.is_ok().then(|| Mutex::new(send))));
    Some(layer)
}

fn kept_from_the_start(app: &App) -> bool {
    app.world().get_resource::<Settings>().is_none_or(|settings| settings.inspector)
}

/// A file for every run, begun afresh when it has grown long. The oldest go.
fn write_log(lines: &Receiver<String>) {
    let folder = log_folder();
    if std::fs::create_dir_all(&folder).is_err() {
        return;
    }
    let run = format!("{}-{}", crate::game::shelf::stamp(), std::process::id());
    let mut part = 0;
    let mut file: Option<(std::io::BufWriter<File>, u64)> = None;
    loop {
        let line = match lines.recv_timeout(Duration::from_millis(500)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                if let Some((file, _)) = &mut file {
                    let _ = file.flush();
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if file.as_ref().is_none_or(|(_, bytes)| *bytes > LOG_FILE_BYTES) {
            part += 1;
            let Ok(new) = File::create(folder.join(format!("{run}-{part}.log"))) else { return };
            file = Some((std::io::BufWriter::new(new), 0));
            clear_old_logs(&folder);
        }
        if let Some((file, bytes)) = &mut file {
            *bytes += line.len() as u64;
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// Names begin with the second the run began, so they sort by age.
fn clear_old_logs(folder: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let ours = |name: &str| {
        name.strip_suffix(".log").is_some_and(|name| {
            let parts: Vec<&str> = name.split('-').collect();
            parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let mut names: Vec<String> = entries.flatten().filter_map(|entry| entry.file_name().into_string().ok()).filter(|name| ours(name)).collect();
    names.sort();
    for name in names.iter().rev().skip(LOG_FILES) {
        let _ = std::fs::remove_file(folder.join(name));
    }
}

/// Panics written down per run. One brings others after it.
const CRASHES: u32 = 2;

fn watch_for_panics() {
    static ARMED: OnceLock<()> = OnceLock::new();
    static WRITTEN: AtomicU32 = AtomicU32::new(0);
    if ARMED.set(()).is_err() {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        before(panic);
        if WRITTEN.fetch_add(1, Ordering::AcqRel) < CRASHES {
            let thread = std::thread::current();
            let words = format!("thread '{}': {panic}", thread.name().unwrap_or("without a name"));
            crash(&words);
        }
    }));
}

/// Writes down what is at hand when the program is about to end. It asks no
/// lock twice, for the thread that fell may hold any of them.
pub fn crash(words: &str) {
    let trail = RUNNING_TRAIL.try_lock().ok().and_then(|trail| trail.clone());
    let history = trail.and_then(|trail| trail.0.try_lock().ok().map(|pages| written(&pages))).unwrap_or_default();
    let recorder = RUNNING_MATCH.try_lock().ok().and_then(|recorder| recorder.clone());
    let replay = recorder.and_then(|recorder| match recorder.try_lock() {
        Ok(replay) => Some(replay.clone()),
        Err(std::sync::TryLockError::Poisoned(replay)) => Some(replay.into_inner().clone()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    });
    super::report::write_crash(words, history, replay);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(at: f64, what: What) -> Note {
        Note { at, tick: (at * 20.0) as u64, what }
    }

    #[test]
    fn lines_come_in_the_order_things_happened_and_only_for_the_watched() {
        let trail = Trail::default();
        let seen = |id| Seen { id, row: Some(Vec2::ONE), drawn: Vec3::ONE, clip: Clip::Walk, cycle: 0.5, target: 7 };
        {
            let mut pages = held(&trail.0);
            pages.notes.push_back(note(1.0, What::Tick(255)));
            pages.notes.push_back(note(3.0, What::Order(PlayerCommand::Pause(true))));
            pages.moments.push_back(Moment { at: 2.0, tick: 40, seen: vec![seen(11), seen(12)] });
            pages.watched.push(12);
        }
        let lines = trail.lines();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0]["hash"], "00000000000000ff");
        assert_eq!((lines[1]["id"].as_u64(), lines[1]["clip"].as_str()), (Some(12), Some("Walk")));
        assert!(lines[2]["order"].to_string().contains("Pause"));
        assert_eq!(trail.of(11).len(), 1, "one that was not watched can still be asked about");
    }

    #[test]
    fn old_notes_are_forgotten() {
        let mut pages = Pages::default();
        pages.notes.extend((0..40).map(|i| note(f64::from(i), What::Tick(0))));
        forget(&mut pages, 39.0);
        assert_eq!(pages.notes.len(), SPAN as usize + 1);
    }

    #[test]
    fn only_our_own_oldest_logs_go() {
        let folder = std::env::temp_dir().join(format!("saladin-logs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for i in 100..115 {
            std::fs::write(folder.join(format!("{i}-7-1.log")), "x").unwrap();
        }
        std::fs::write(folder.join("0-notes.log"), "mine").unwrap();
        clear_old_logs(&folder);
        assert!(folder.join("0-notes.log").exists());
        assert!(!folder.join("104-7-1.log").exists());
        assert!(folder.join("105-7-1.log").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
