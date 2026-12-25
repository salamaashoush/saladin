//! Takes up a report again: the same match at the same tick, seen from where
//! the camera stood, with the clock held.

use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::Virtual;
use saladin_bridge::{Screen, Selection};
use saladin_interface::action::PlaybackAsk;
use saladin_interface::state::PlaybackRequest;
use saladin_protocol::TICKS_PER_SECOND;
use serde_json::{Value, json};

use crate::camera::{CameraState, Free, GameCamera};
use crate::game::{session::Session, shell};
use crate::render::readiness::MatchPresentation;

/// How long before a crash its recording is taken up.
const LEAD: u64 = 5 * TICKS_PER_SECOND;

/// Seconds the picture gets to come to rest, for trodden ground, counters and
/// smoothed edges all grow into what they are.
const SETTLE: Duration = Duration::from_secs(2);

/// The moment that is being taken up again.
#[derive(Resource)]
pub enum Reopening {
    Loading(Value),
    /// Standing as it was, until the clock shows this.
    Settling(Duration),
    /// A recording, to be wound to shortly before its end.
    Recording,
}

/// The camera, clock and selection as `restore` takes them.
pub fn view(world: &mut World) -> Value {
    let pose = world.query_filtered::<(&Transform, &Projection), With<GameCamera>>().iter(world).next().map(|(at, lens)| {
        let fov = if let Projection::Perspective(lens) = lens { Some(lens.fov) } else { None };
        json!({ "eye": at.translation.to_array(), "turn": at.rotation.to_array(), "fov": fov })
    });
    let camera = world.get_resource::<CameraState>().map(|c| {
        json!({ "center": c.center.to_array(), "view_size": c.view_size, "yaw": c.yaw, "steeper": c.steeper, "free": c.free.map(|f| f.pitch) })
    });
    let clock = world.get_resource::<Time<Virtual>>().map(|t| {
        json!({ "elapsed": t.elapsed().as_secs_f64(), "paused": t.is_paused(), "speed": t.relative_speed() })
    });
    let selection = world.get_resource::<Selection>().map(|s| {
        json!({ "companies": s.companies, "men": s.men, "settlers": s.settlers, "commander": s.commander,
            "building": s.building, "other": s.other })
    });
    let overstep = world.get_resource::<crate::game::Pace>().map(|pace| pace.overstep);
    json!({ "camera": camera, "pose": pose, "clock": clock, "selection": selection, "overstep": overstep })
}

fn found(name: &Path) -> Option<PathBuf> {
    let inside = super::write::root().join(name);
    [name.to_path_buf(), inside].into_iter().find(|folder| folder.join("report.md").is_file())
}

/// Loads the match of a report, given by its folder or its name.
pub fn open(world: &mut World, name: &Path) -> Result<(), String> {
    let folder = found(name).ok_or_else(|| format!("there is no report {}", name.display()))?;
    let save = folder.join("match.war");
    if !save.is_file() {
        let replay = folder.join("match.replay");
        if !replay.is_file() {
            return Err("no match was running when this was reported".into());
        }
        shell::open(world, &replay)?;
        world.insert_resource(Reopening::Recording);
        return Ok(());
    }
    let text = std::fs::read(folder.join("state.json")).map_err(|error| error.to_string())?;
    let state: Value = serde_json::from_slice(&text).map_err(|error| format!("state.json: {error}"))?;
    shell::open_as(world, &save, state["player"].as_u64())?;
    let mut clock = world.resource_mut::<Time<Virtual>>();
    clock.pause();
    let from = sent(&state).saturating_sub(SETTLE);
    if from > clock.elapsed() {
        clock.advance_to(from);
    }
    world.insert_resource(Reopening::Loading(state));
    Ok(())
}

/// Every pose follows the clock, so it has to show the second it showed.
fn sent(state: &Value) -> Duration {
    Duration::try_from_secs_f64(state["view"]["clock"]["elapsed"].as_f64().unwrap_or_default()).unwrap_or_default()
}

/// Stops the clock on the very instant, not a frame later.
pub fn settle(mut commands: Commands, reopening: Option<Res<Reopening>>, mut clock: ResMut<Time<Virtual>>, session: Option<ResMut<Session>>) {
    let Some(Reopening::Settling(until)) = reopening.as_deref() else { return };
    if clock.elapsed() + clock.delta() < *until {
        return;
    }
    clock.pause();
    if *until > clock.elapsed() {
        clock.advance_to(*until);
    }
    if let Some(mut session) = session {
        session.held = false;
    }
    commands.remove_resource::<Reopening>();
}

fn floats<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let list = value.as_array()?;
    let mut out = [0.0; N];
    for (out, value) in out.iter_mut().zip(list) {
        *out = value.as_f64()? as f32;
    }
    (list.len() == N).then_some(out)
}

/// Stands the camera and the selection as they were, once the match is there.
pub fn restore(world: &mut World) {
    let shown = *world.resource::<State<Screen>>().get() == Screen::Playing && world.resource::<MatchPresentation>().ready;
    if !shown || matches!(world.resource::<Reopening>(), Reopening::Settling(_)) {
        return;
    }
    let Some(reopening) = world.remove_resource::<Reopening>() else { return };
    let Reopening::Loading(state) = reopening else {
        let length = world.get_resource::<saladin_interface::state::Playback>().map_or(0, |playback| playback.length);
        world.write_message(PlaybackRequest::Ask(PlaybackAsk::Seek(length.saturating_sub(LEAD))));
        return;
    };
    let view = &state["view"];
    let number = |value: &Value| value.as_f64().map(|v| v as f32);
    let camera = &view["camera"];
    if let (Some(center), Some(size), Some(yaw), Some(steeper)) =
        (floats::<3>(&camera["center"]), number(&camera["view_size"]), number(&camera["yaw"]), number(&camera["steeper"]))
    {
        let center = Vec3::from_array(center);
        let mut state = world.resource_mut::<CameraState>();
        *state = CameraState {
            center,
            target_center: center,
            view_size: size,
            target_view: size,
            yaw,
            target_yaw: yaw,
            framed: true,
            zoom_anchor: None,
            steeper,
            free: number(&camera["free"]).map(|pitch| Free { pitch, target_pitch: pitch, home: (center, size, yaw) }),
        };
    }
    let mut cameras = world.query_filtered::<(&mut Transform, Option<&mut bevy::anti_alias::taa::TemporalAntiAliasing>), With<GameCamera>>();
    for (mut at, smoothing) in cameras.iter_mut(world) {
        if let (Some(eye), Some(turn)) = (floats::<3>(&view["pose"]["eye"]), floats::<4>(&view["pose"]["turn"])) {
            at.translation = Vec3::from_array(eye);
            at.rotation = Quat::from_array(turn);
        }
        if let Some(mut smoothing) = smoothing {
            smoothing.reset = true;
        }
    }
    let ids = |key: &str| -> Vec<u64> {
        view["selection"][key].as_array().map(|list| list.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
    };
    world.insert_resource(Selection {
        companies: ids("companies"),
        men: ids("men"),
        settlers: ids("settlers"),
        commander: view["selection"]["commander"].as_bool().unwrap_or_default(),
        building: view["selection"]["building"].as_u64(),
        other: view["selection"]["other"].as_u64(),
    });
    if let (Some(overstep), Some(mut session)) =
        (view["overstep"].as_f64(), world.get_resource_mut::<Session>())
    {
        session.stand_at(Duration::try_from_secs_f64(overstep).unwrap_or_default());
        session.held = true;
    }
    let mut clock = world.resource_mut::<Time<Virtual>>();
    let until = sent(&state).max(clock.elapsed() + SETTLE);
    clock.unpause();
    world.insert_resource(Reopening::Settling(until));
}
