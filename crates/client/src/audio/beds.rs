//! What is heard without looking for it: wind, birds or crickets, the shore, the
//! hum of a town, an army on the move and the din of a battle. Each is a loop
//! that is as loud as what makes it is near.

use bevy::audio::{AudioPlayer, AudioSink, AudioSource, PlaybackMode, PlaybackSettings, Volume};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::bank::Bank;
use super::sfx::earshot;
use crate::camera::CameraState;
use crate::environment::ShoreList;
use crate::render::actors::scene::{Activity, ActorId, ActorScene, FigureDraw, FigureLook, Stage};
use crate::render::sky::light_rig::LightRig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Bed {
    Wind,
    Birds,
    Night,
    Shore,
    River,
    Murmur,
    Melee,
    March,
    Hooves,
    Oars,
    Fire,
}

const BEDS: [Bed; 11] = [
    Bed::Wind, Bed::Birds, Bed::Night, Bed::Shore, Bed::River, Bed::Murmur, Bed::Melee, Bed::March, Bed::Hooves, Bed::Oars, Bed::Fire,
];

#[cfg(test)]
pub const NAMES: [&str; 11] = ["wind", "birds", "night", "shore", "river", "murmur", "melee", "march", "hooves", "oars", "fire"];

impl Bed {
    fn file(self) -> &'static str {
        match self {
            Self::Wind => "wind",
            Self::Birds => "birds",
            Self::Night => "night",
            Self::Shore => "shore",
            Self::River => "river",
            Self::Murmur => "murmur",
            Self::Melee => "melee",
            Self::March => "march",
            Self::Hooves => "hooves",
            Self::Oars => "oars",
            Self::Fire => "fire",
        }
    }

    /// Volume where it is at its loudest.
    fn most(self) -> f32 {
        match self {
            Self::Wind => 0.35,
            Self::Birds => 0.35,
            Self::Night => 0.3,
            Self::Shore => 0.5,
            Self::River => 0.4,
            Self::Murmur => 0.4,
            Self::Melee => 0.8,
            Self::March => 0.55,
            Self::Hooves => 0.7,
            Self::Oars => 0.5,
            Self::Fire => 0.6,
        }
    }
}

/// Seconds between two looks at the scene, and how fast a bed comes and goes.
const LOOK: f32 = 0.25;
const EASE: f32 = 1.4;
/// Tiles a second that count as being on the move.
const MOVES: f32 = 0.5;

#[derive(Resource, Default)]
pub struct Heard {
    wanted: HashMap<Bed, f32>,
    look_in: f32,
    places: HashMap<ActorId, Vec3>,
}

#[derive(Component)]
pub struct Loop {
    bed: Bed,
    loud: f32,
}

/// How full a sound is with so much of what makes it: the first few count most.
fn fullness(sum: f32, half: f32) -> f32 {
    sum / (sum + half)
}

fn afoot(draw: &FigureDraw) -> bool {
    !matches!(draw.look, FigureLook::Gull | FigureLook::Deer | FigureLook::Boar | FigureLook::Settler | FigureLook::Tunny | FigureLook::Carp) && draw.look.hull().is_none()
}

fn mounted(look: FigureLook) -> bool {
    matches!(look, FigureLook::Knight | FigureLook::Turcopole | FigureLook::Turkmen | FigureLook::Mamluk | FigureLook::Commander)
}

fn listen(heard: &mut Heard, cam: &CameraState, scene: &ActorScene, shore: Option<&ShoreList>, night: bool) {
    let (mut melee, mut march, mut hooves, mut oars, mut fire, mut town) = (0.0, 0.0, 0.0, 0.0, 0.0f32, 0.0);
    let mut places = HashMap::with_capacity(scene.figures.len());
    for draw in &scene.figures {
        let Some(near) = earshot(cam, draw.at) else { continue };
        let moves = heard.places.get(&draw.id).is_some_and(|before| before.distance(draw.at) > MOVES * LOOK);
        places.insert(draw.id, draw.at);
        if draw.activity == Activity::Fight {
            melee += near;
        }
        if draw.look == FigureLook::Settler {
            town += near;
        } else if moves && mounted(draw.look) {
            hooves += near;
        } else if moves && afoot(draw) {
            march += near;
        } else if moves && draw.look.hull().is_some() {
            oars += near;
        }
    }
    heard.places = places;
    for draw in scene.structures.iter().filter(|s| s.stage == Stage::Standing) {
        let Some(near) = earshot(cam, draw.at) else { continue };
        fire = fire.max(near * draw.fire.min(1.0).sqrt());
        town += near * if draw.busy { 0.8 } else { 0.25 };
    }
    for trench in scene.grounds.iter().filter(|g| g.fire) {
        if let Some(near) = earshot(cam, Vec3::new(trench.at.x, cam.center.y, trench.at.y)) {
            fire = fire.max(near);
        }
    }
    // The sea lies lower than any water that runs into it.
    let sea = shore.map_or(f32::MAX, |s| s.0.iter().map(|p| p.y).fold(f32::MAX, f32::min)) + 0.05;
    let water = |salt: bool| {
        let points = shore.iter().flat_map(|s| &s.0).filter(|p| (p.y < sea) == salt);
        let nearest = points.map(|p| p.xz().distance_squared(cam.center.xz())).fold(f32::MAX, f32::min).sqrt();
        (1.0 - nearest / 30.0).max(0.0)
    };
    let high = ((cam.view_size - 10.0) / 75.0).clamp(0.0, 1.0);
    let quiet = 1.0 - 0.8 * fullness(melee, 6.0);
    heard.wanted = HashMap::from([
        (Bed::Wind, 0.35 + 0.65 * high),
        (Bed::Birds, if night { 0.0 } else { (1.0 - high) * quiet }),
        (Bed::Night, if night { (1.0 - 0.7 * high) * quiet } else { 0.0 }),
        (Bed::Shore, water(true)),
        (Bed::River, water(false) * (1.0 - high)),
        (Bed::Murmur, fullness(town, 9.0) * (1.0 - 0.6 * high) * quiet),
        (Bed::Melee, fullness(melee, 9.0)),
        (Bed::March, fullness(march, 14.0)),
        (Bed::Hooves, fullness(hooves, 6.0)),
        (Bed::Oars, fullness(oars, 1.5)),
        (Bed::Fire, fire),
    ]);
}

#[allow(clippy::too_many_arguments, reason = "each is a different resource of the engine")]
pub fn play_beds(
    mut commands: Commands,
    bank: Option<Res<Bank>>,
    volumes: super::Volumes,
    cam: Res<CameraState>,
    time: Res<Time>,
    scene: Res<ActorScene>,
    shore: Option<Res<ShoreList>>,
    rig: Option<Res<LightRig>>,
    mut heard: ResMut<Heard>,
    mut loops: Query<(&mut Loop, &mut PlaybackSettings, Option<&mut AudioSink>)>,
) {
    let Some(bank) = bank else { return };
    if loops.is_empty() {
        for bed in BEDS {
            if let Some(sound) = bank.bed(bed.file()) {
                let settings = PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() };
                commands.spawn((Loop { bed, loud: 0.0 }, AudioPlayer::<AudioSource>(sound.clone()), settings));
            }
        }
        return;
    }
    heard.look_in -= time.delta_secs();
    if heard.look_in <= 0.0 {
        heard.look_in = LOOK;
        let night = rig.is_some_and(|rig| rig.setup.illuminance < 2600.0);
        listen(&mut heard, &cam, &scene, shore.as_deref(), night);
    }
    let effects = volumes.effects();
    let ease = 1.0 - (-time.delta_secs() * EASE).exp();
    for (mut one, mut settings, sink) in &mut loops {
        let wanted = heard.wanted.get(&one.bed).copied().unwrap_or(0.0) * one.bed.most();
        one.loud += (wanted - one.loud) * ease;
        settings.volume = Volume::Linear(one.loud * effects);
        if let Some(mut sink) = sink {
            sink.set_volume(settings.volume);
        }
    }
}

/// None of it may follow the player back to the menu.
pub fn stop_beds(mut commands: Commands, loops: Query<Entity, With<Loop>>, mut heard: ResMut<Heard>) {
    loops.iter().for_each(|e| commands.entity(e).despawn());
    *heard = Heard::default();
}

pub fn inspect(world: &World) -> serde_json::Value {
    let loud = |mut query: QueryState<&Loop>| {
        let audible = query.iter(world).filter(|l| l.loud > 0.005);
        audible.map(|l| (l.bed.file().to_string(), serde_json::json!(l.loud))).collect::<serde_json::Map<_, _>>()
    };
    world.try_query::<&Loop>().map(loud).unwrap_or_default().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::sfx::EARSHOT;
    use crate::render::actors::scene::Livery;
    use std::time::Duration;

    fn app(master: f32) -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<CameraState>()
            .init_resource::<ActorScene>()
            .init_resource::<Heard>()
            .insert_resource(saladin_bridge::Settings { master_volume: master, ..default() })
            .init_resource::<saladin_interface::state::Preferences>()
            .insert_resource(Bank::of(&[], &NAMES, &[]))
            .add_systems(Update, play_beds);
        app
    }

    fn pass(app: &mut App, frames: u32) {
        for _ in 0..frames {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(100));
            app.update();
        }
    }

    fn loud(app: &mut App, bed: Bed) -> f32 {
        let world = app.world_mut();
        world.query::<&Loop>().iter(world).find(|l| l.bed == bed).unwrap().loud
    }

    #[test]
    fn sinks_that_come_late_neither_double_a_bed_nor_ignore_mute() {
        let mut app = app(0.0);
        pass(&mut app, 12);
        let world = app.world_mut();
        assert_eq!(world.query::<&Loop>().iter(world).count(), BEDS.len());
        for settings in world.query_filtered::<&PlaybackSettings, With<Loop>>().iter(world) {
            assert_eq!(settings.volume, Volume::Linear(0.0), "a pending loop ignored mute");
        }
    }

    #[test]
    fn the_din_follows_the_fight_and_the_fight_silences_the_birds() {
        let mut app = app(1.0);
        pass(&mut app, 40);
        let (birds, quiet) = (loud(&mut app, Bed::Birds), loud(&mut app, Bed::Melee));
        assert!(birds > 0.1 && quiet < 0.001, "{birds} {quiet}");
        let centre = app.world().resource::<CameraState>().center;
        for away in [EARSHOT + 10.0, 5.0] {
            let mut scene = app.world_mut().resource_mut::<ActorScene>();
            scene.begin(0.05);
            for id in 0..40 {
                let at = centre + Vec3::X * away;
                let mut draw = FigureDraw::new(id, FigureLook::Sergeant, Livery::default(), at, 0.0);
                draw.activity = Activity::Fight;
                scene.figures.push(draw);
            }
            pass(&mut app, 40);
            assert_eq!(loud(&mut app, Bed::Melee) > 0.3, away < EARSHOT);
        }
        assert!(loud(&mut app, Bed::Birds) < birds / 2.0);
    }

    #[test]
    fn horses_are_heard_when_they_move() {
        let mut app = app(1.0);
        let centre = app.world().resource::<CameraState>().center;
        let ride = |app: &mut App, pace: f32| {
            for n in 0..40 {
                let mut scene = app.world_mut().resource_mut::<ActorScene>();
                scene.begin(0.05);
                for id in 0..12 {
                    let at = centre + Vec3::new(n as f32 * 0.1 * pace, 0.0, id as f32);
                    scene.figures.push(FigureDraw::new(id, FigureLook::Knight, Livery::default(), at, 0.0));
                }
                pass(app, 1);
            }
            loud(app, Bed::Hooves)
        };
        assert!(ride(&mut app, 0.0) < 0.01);
        assert!(ride(&mut app, 3.0) > 0.2);
    }
}
