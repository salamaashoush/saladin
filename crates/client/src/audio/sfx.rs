//! Single sounds: an arrow loosed, a blow, a cry, an axe, a wall coming down.
//! They follow what the scene describes, never the simulation itself.

use bevy::audio::{AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, SpatialListener, Volume};
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;

use super::bank::Bank;
use super::synth::*;
use crate::camera::CameraState;
use crate::render::actors::scene::{Activity, ActorId, ActorScene, BurstLook, FigureDraw, FigureLook, ShotLook, Stage};

const SFX_GAIN: f32 = 0.8;
/// Sounds farther than this from the camera focus are skipped entirely.
pub const EARSHOT: f32 = 46.0;
/// Single sounds started in one frame; what is left over is in the bed.
const AT_ONCE: usize = 6;

/// Every kind of take this module asks the bank for.
#[cfg(test)]
pub const TAKES: [&str; 19] = [
    "bow", "crossbow", "clash", "haft", "thud", "cry", "axe", "pick", "nail", "anvil", "launch", "stone", "timber", "ram", "fall",
    "splash", "ignite", "gull", "reap",
];

/// A sickle stroke: airy band-passed noise with a slow onset, then the dry
/// rustle of the cut stalks going over. No knock — nothing here is being struck,
/// which is the whole difference from `chop`.
pub fn reap(rng: &mut Rng32) -> Vec<f32> {
    let dur = 0.26;
    let mut out = noise(dur, rng);
    bandpass(&mut out, rng.range(2600.0, 3400.0), 1.1);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SRF;
        *s *= adsr(t, dur, 0.03, 0.06, 0.35, 0.14) * 0.85;
    }
    let mut straw = noise(0.2, rng);
    bandpass(&mut straw, rng.range(1100.0, 1500.0), 2.0);
    for (i, s) in straw.iter_mut().enumerate() {
        *s *= adsr(i as f32 / SRF, 0.2, 0.01, 0.05, 0.2, 0.12) * 0.55;
    }
    mix(&mut out, &straw, 0.06, 1.0);
    finalize(&mut out, 0.42);
    out
}


/// How loud something at a place is, or nothing when it is out of hearing.
/// From high up single things are fainter.
pub fn earshot(cam: &CameraState, at: Vec3) -> Option<f32> {
    let d = at.xz().distance(cam.center.xz());
    let high = ((cam.view_size - 20.0) / 80.0).clamp(0.0, 1.0);
    (d <= EARSHOT).then(|| (1.0 - d / EARSHOT).powi(2) * (1.0 - 0.6 * high))
}

/// Stands where the player does; sounds are set round it at arm's length, so
/// that it hears where they come from and nothing of how far.
#[derive(Component)]
pub struct Ears;

pub fn grow_ears(mut commands: Commands) {
    commands.spawn((Ears, SpatialListener::new(0.2), Transform::default(), GlobalTransform::default()));
}

/// The direction a place on the ground is heard from.
fn bearing(cam: &CameraState, at: Vec3) -> Vec3 {
    let off = Quat::from_rotation_y(-cam.yaw) * (at - cam.center);
    let side = (off.x / 24.0).clamp(-1.0, 1.0);
    Vec3::new(side, 0.0, -(1.0 - side * side).sqrt())
}

/// Whoever has a sound to make, loudest first, and then the few that are played.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Mixer<'w, 's> {
    commands: Commands<'w, 's>,
    bank: Option<Res<'w, Bank>>,
    volumes: super::Volumes<'w>,
    cam: Res<'w, CameraState>,
    rng: Local<'s, Option<Rng32>>,
    asked: Local<'s, Vec<(&'static str, f32, Vec3)>>,
}

impl Mixer<'_, '_> {
    fn ask(&mut self, take: &'static str, loud: f32, at: Vec3) {
        if let Some(near) = earshot(&self.cam, at) {
            self.asked.push((take, near * loud, at));
        }
    }

    fn play(&mut self, most: usize) {
        let mut asked = std::mem::take(&mut *self.asked);
        let effects = self.volumes.effects();
        let Some(bank) = self.bank.as_deref().filter(|_| effects > 0.0 && !asked.is_empty()) else { return };
        asked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.2.x.total_cmp(&b.2.x)));
        let balance = 1.0 / (asked.len().min(most) as f32).powf(0.35);
        let rng = self.rng.get_or_insert(Rng32::new(0x5EED));
        for (take, loud, at) in asked.into_iter().take(most) {
            let takes = bank.takes(take);
            if takes.is_empty() || loud < 0.01 {
                continue;
            }
            self.commands.spawn((
                AudioPlayer::<AudioSource>(takes[rng.next_u32() as usize % takes.len()].clone()),
                PlaybackSettings {
                    mode: PlaybackMode::Despawn,
                    volume: Volume::Linear(loud * balance * effects * SFX_GAIN * rng.range(0.85, 1.0)),
                    speed: rng.range(0.93, 1.08),
                    spatial: true,
                    ..default()
                },
                Transform::from_translation(bearing(&self.cam, at)),
                GlobalTransform::from_translation(bearing(&self.cam, at)),
            ));
        }
    }
}

/// Arrows by the volley, stones by the arm that throws them.
pub fn projectile_sfx(mut mixer: Mixer, scene: Res<ActorScene>, time: Res<Time>, mut quiet_until: Local<f32>) {
    let now = time.elapsed_secs();
    for shot in &scene.shots {
        match shot.look {
            ShotLook::Stone => mixer.ask("launch", 1.0, shot.from),
            ShotLook::FirePot => mixer.ask("ignite", 0.6, shot.from),
            ShotLook::Arrow if now >= *quiet_until => mixer.ask("bow", 0.55, shot.from),
            ShotLook::Bolt if now >= *quiet_until => mixer.ask("crossbow", 0.6, shot.from),
            _ => {}
        }
    }
    if !mixer.asked.is_empty() {
        *quiet_until = now + 0.07;
    }
    mixer.play(3);
}

/// What stood or stirred at the last description, to hear what has changed.
#[derive(Default)]
pub struct Before {
    revision: u64,
    figures: HashMap<ActorId, (Vec3, FigureLook)>,
    ruins: HashSet<ActorId>,
    alight: HashSet<ActorId>,
}

/// Men falling, ships going down, buildings catching fire and coming down.
pub fn loss_sfx(mut mixer: Mixer, scene: Res<ActorScene>, mut before: Local<Before>) {
    if before.revision == scene.revision {
        return;
    }
    before.revision = scene.revision;
    for (at, look) in scene.fallen.iter().filter_map(|id| before.figures.get(id)) {
        if look.hull().is_some() {
            mixer.ask("fall", 0.9, *at);
            mixer.ask("splash", 1.0, *at);
        } else {
            mixer.ask(if matches!(look, FigureLook::Ram | FigureLook::Mangonel | FigureLook::Trebuchet) { "timber" } else { "cry" }, 0.5, *at);
        }
    }
    let ruins = || scene.structures.iter().filter(|draw| draw.stage == Stage::Rubble);
    let alight = || scene.structures.iter().filter(|draw| draw.stage != Stage::Rubble && draw.fire > 0.05);
    for draw in ruins().filter(|draw| !before.ruins.contains(&draw.id)) {
        mixer.ask("fall", 1.0, draw.at);
    }
    for draw in alight().filter(|draw| !before.alight.contains(&draw.id)) {
        mixer.ask("ignite", 0.9, draw.at);
    }
    before.ruins = ruins().map(|draw| draw.id).collect();
    before.alight = alight().map(|draw| draw.id).collect();
    before.figures = scene.figures.iter().map(|draw| (draw.id, (draw.at, draw.look))).collect();
    mixer.play(AT_ONCE);
}

/// Blows that land on something: flesh, mail, timber, stone or the sea.
pub fn impact_sfx(mut mixer: Mixer, scene: Res<ActorScene>) {
    for burst in &scene.bursts {
        let hard = (burst.force / 3.0).min(1.0);
        match burst.look {
            BurstLook::Blood => mixer.ask("thud", 0.45, burst.at),
            BurstLook::Sparks => mixer.ask("haft", 0.4, burst.at),
            BurstLook::Chips if burst.force >= 2.0 => mixer.ask("ram", 1.0, burst.at),
            BurstLook::Chips => mixer.ask("timber", 0.45, burst.at),
            BurstLook::Debris if burst.force < 5.0 => mixer.ask("stone", 0.5 + 0.5 * hard, burst.at),
            BurstLook::Splash => mixer.ask("splash", 0.25 + 0.75 * hard, burst.at),
            _ => {}
        }
    }
    mixer.play(4);
}

pub fn combat_sfx(mut mixer: Mixer, scene: Res<ActorScene>, mut swings: Local<HashMap<ActorId, f32>>) {
    let mut now = HashMap::with_capacity(swings.len());
    let ram = |look| look == FigureLook::Ram;
    for draw in scene.figures.iter().filter(|draw| draw.activity == Activity::Fight && (draw.look.strikes() || ram(draw.look))) {
        let Some(beat) = draw.beat else { continue };
        now.insert(draw.id, beat.phase);
        // The blow lands where the cycle starts over.
        if swings.get(&draw.id).is_none_or(|before| beat.phase + 0.3 > *before) {
            continue;
        }
        if ram(draw.look) { mixer.ask("ram", 1.0, draw.at) } else { mixer.ask("clash", 0.5, draw.at) }
    }
    *swings = now;
    mixer.play(4);
}

/// The trades, each at the pace of its own tool and quicker with more hands.
pub fn work_sfx(mut mixer: Mixer, time: Res<Time>, scene: Res<ActorScene>, mut next: Local<[f32; 5]>) {
    const TRADES: [(Activity, &str, f32, f32); 5] = [
        (Activity::Chop, "axe", 0.9, 0.45),
        (Activity::Dig, "pick", 1.0, 0.4),
        (Activity::Build, "nail", 0.7, 0.35),
        (Activity::Hammer, "anvil", 1.1, 0.3),
        (Activity::Reap, "reap", 0.7, 0.35),
    ];
    let now = time.elapsed_secs();
    let mut hands = [(0u32, 0.0f32, Vec3::ZERO); 5];
    for draw in &scene.figures {
        let Some(n) = TRADES.iter().position(|t| t.0 == draw.activity) else { continue };
        let Some(near) = earshot(&mixer.cam, draw.at) else { continue };
        hands[n].0 += 1;
        if near > hands[n].1 {
            (hands[n].1, hands[n].2) = (near, draw.at);
        }
    }
    for (n, (_, take, every, loud)) in TRADES.into_iter().enumerate() {
        let (count, _, at) = hands[n];
        if count > 0 && now >= next[n] {
            mixer.ask(take, loud, at);
            next[n] = now + (every / (1.0 + count as f32 * 0.12)).max(0.24);
        }
    }
    mixer.play(5);
}

/// A gull over the shore now and then.
pub fn gull_sfx(mut mixer: Mixer, time: Res<Time>, scene: Res<ActorScene>, mut next: Local<f32>, mut turn: Local<u32>) {
    let now = time.elapsed_secs();
    if now < *next {
        return;
    }
    *turn = turn.wrapping_add(1);
    *next = now + 3.0 + (turn.wrapping_mul(2_654_435_761) >> 24) as f32 / 32.0;
    let near = |d: &&FigureDraw| d.look == FigureLook::Gull && earshot(&mixer.cam, d.at).is_some();
    let gulls: Vec<Vec3> = scene.figures.iter().filter(near).map(|d| d.at).collect();
    if !gulls.is_empty() {
        mixer.ask("gull", 0.35, gulls[*turn as usize * 7 % gulls.len()]);
        mixer.play(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::actors::scene::{Beat, Livery};

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<CameraState>()
            .init_resource::<Time>()
            .init_resource::<ActorScene>()
            .init_resource::<saladin_bridge::Settings>()
            .init_resource::<saladin_interface::state::Preferences>()
            .insert_resource(Bank::of(&TAKES, &[], &[]));
        app
    }

    fn started(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&AudioPlayer>().iter(world).count()
    }

    #[test]
    fn what_lies_to_the_right_is_heard_on_the_right_whichever_way_one_looks() {
        for yaw in [0.0, 1.2, 3.0] {
            let cam = CameraState { yaw, ..default() };
            let right = cam.center + Quat::from_rotation_y(yaw) * Vec3::X * 20.0;
            assert!(bearing(&cam, right).x > 0.7, "{}", bearing(&cam, right));
            assert!((bearing(&cam, right).length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn a_volley_does_not_start_a_hundred_sounds() {
        let mut app = app();
        app.add_systems(Update, impact_sfx);
        let at = app.world().resource::<CameraState>().center;
        for look in [BurstLook::Blood, BurstLook::Dust] {
            let bursts = vec![crate::render::actors::scene::BurstDraw { look, at, toward: Vec3::Y, force: 0.7 }; 100];
            app.world_mut().resource_mut::<ActorScene>().bursts = bursts;
            app.update();
            assert_eq!(started(&mut app), 4, "{look:?}");
        }
    }

    #[test]
    fn melee_audio_follows_strikes_instead_of_a_combat_metronome() {
        let mut app = app();
        app.add_systems(Update, combat_sfx);
        let center = app.world().resource::<CameraState>().center;
        let describe = |app: &mut App, phase: f32| {
            let mut scene = app.world_mut().resource_mut::<ActorScene>();
            scene.begin(0.05);
            for (id, look, activity) in [
                (1, FigureLook::SpearGuard, Activity::Fight),
                (2, FigureLook::Archer, Activity::Fight),
                (3, FigureLook::SpearGuard, Activity::Idle),
            ] {
                let mut draw = FigureDraw::new(id, look, Livery::default(), center, 0.0);
                draw.activity = activity;
                draw.beat = Some(Beat { phase, seconds: 1.0 });
                scene.figures.push(draw);
            }
        };
        describe(&mut app, 0.9);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&AudioPlayer>().iter(world).count(), 0);
        describe(&mut app, 0.0);
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&AudioPlayer>().iter(world).count(), 1,
            "ranged fire and approaching troops must not clang swords");
        for step in 1..20 {
            describe(&mut app, step as f32 * 0.04);
            app.update();
        }
        let world = app.world_mut();
        assert_eq!(world.query::<&AudioPlayer>().iter(world).count(), 1,
            "combat activity without another strike invented repeated impacts");
    }

    fn chop(rng: &mut Rng32) -> Vec<f32> {
        let mut out = noise(0.07, rng);
        bandpass(&mut out, rng.range(620.0, 900.0), 3.0);
        for (i, s) in out.iter_mut().enumerate() {
            *s *= adsr(i as f32 / SRF, 0.07, 0.002, 0.04, 0.15, 0.02);
        }
        // body knock underneath
        let knock = render(0.06, |t| {
            (t * 180.0 * core::f32::consts::TAU).sin() * adsr(t, 0.06, 0.002, 0.04, 0.1, 0.02)
        });
        mix(&mut out, &knock, 0.0, 0.8);
        finalize(&mut out, 0.6);
        out
    }

    /// A peasant cutting wheat made the sound of an axe hitting a tree, so a
    /// farm audibly WAS a lumberyard. The two have to be different EVENTS, not
    /// one event at two volumes: an axe lands a knock — nearly all its energy in
    /// the first few milliseconds — and a sickle sweeps.
    #[test]
    fn a_sickle_does_not_sound_like_an_axe() {
        let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        let onset = |buf: &[f32]| {
            let n = ((0.01 * SRF) as usize).min(buf.len());
            energy(&buf[..n]) / energy(buf).max(1e-9)
        };
        let axe = chop(&mut Rng32::new(7));
        let sickle = reap(&mut Rng32::new(7));
        assert!(!axe.is_empty() && !sickle.is_empty());
        assert!(axe.iter().chain(sickle.iter()).all(|s| s.is_finite() && s.abs() <= 1.0));
        assert!(sickle.len() > axe.len() * 2, "a sweep has to outlast a strike");
        assert!(onset(&axe) > 0.3, "the axe lost its knock: {}", onset(&axe));
        assert!(onset(&sickle) * 3.0 < onset(&axe), "the sickle grew one: {}", onset(&sickle));
    }
}
