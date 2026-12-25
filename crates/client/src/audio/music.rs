//! The score: each people has its own, for quiet hours and for battle, with
//! silence between the pieces so that the world is heard as well.

use bevy::audio::{AudioPlayer, AudioSink, AudioSource, PlaybackMode, PlaybackSettings, Volume};
use bevy::prelude::*;
use saladin_bridge::{LocalPlayer, Outcome, Screen};
use saladin_protocol::{GameIndex, Realm};
use saladin_sim::Faction;

use super::bank::Bank;
use super::synth::Rng32;
use crate::camera::CameraState;
use crate::render::actors::scene::{Activity, ActorScene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mood {
    Title,
    Peace(Faction),
    Battle(Faction),
    Won(Faction),
    Lost(Faction),
}

impl Mood {
    fn pieces(self) -> &'static [&'static str] {
        use Faction::{Ayyubid, Crusader};
        match self {
            Self::Title => &["exploration", "river"],
            Self::Peace(Crusader) => &["harvest", "bard", "inn", "market", "minstrel", "exploration", "feast"],
            Self::Peace(Ayyubid) => &["caravan", "courtyard", "river"],
            Self::Battle(Crusader) => &["battle", "storm"],
            Self::Battle(Ayyubid) => &["charge", "walls"],
            Self::Won(Crusader) => &["victory"],
            Self::Won(Ayyubid) => &["won"],
            Self::Lost(Crusader) => &["defeat"],
            Self::Lost(Ayyubid) => &["lost"],
        }
    }

    /// Seconds of quiet after a piece; none for a mood that plays once.
    fn rest(self, rng: &mut Rng32) -> Option<f64> {
        match self {
            Self::Title => Some(6.0),
            Self::Peace(_) => Some(f64::from(rng.range(18.0, 50.0))),
            Self::Battle(_) => Some(0.5),
            Self::Won(_) | Self::Lost(_) => None,
        }
    }

    /// Seconds it takes to come in, and the one before it to go.
    fn turn(self) -> f32 {
        match self {
            Self::Battle(_) => 1.2,
            Self::Won(_) | Self::Lost(_) => 0.6,
            _ => 3.0,
        }
    }
}

#[cfg(test)]
pub fn pieces() -> impl Iterator<Item = &'static str> {
    use Faction::{Ayyubid, Crusader};
    [Mood::Title].into_iter().chain([Ayyubid, Crusader].into_iter().flat_map(|f| [Mood::Peace(f), Mood::Battle(f), Mood::Won(f), Mood::Lost(f)]))
        .flat_map(|m| m.pieces().iter().copied())
}

/// Men fighting in sight before it is a battle, and seconds it is thought to go on.
const BATTLE: usize = 6;
const LINGERS: f64 = 16.0;

#[derive(Resource)]
pub struct Director {
    mood: Option<Mood>,
    battle_until: f64,
    assess_at: f64,
    /// When the next piece may begin, while none plays.
    next_at: Option<f64>,
    /// Pieces of this mood still to be heard before any comes again.
    left: Vec<&'static str>,
    last: &'static str,
    rng: Rng32,
}

impl Default for Director {
    fn default() -> Self {
        Self { mood: None, battle_until: 0.0, assess_at: 0.0, next_at: None, left: Vec::new(), last: "", rng: Rng32::new(0x51AD) }
    }
}

impl Director {
    fn draw(&mut self, mood: Mood) -> &'static str {
        if self.left.is_empty() {
            self.left = mood.pieces().to_vec();
        }
        // The one just heard does not come straight back.
        let fresh: Vec<usize> = (0..self.left.len()).filter(|&n| self.left[n] != self.last || self.left.len() == 1).collect();
        self.last = self.left.swap_remove(fresh[self.rng.next_u32() as usize % fresh.len()]);
        self.last
    }
}

#[derive(Component)]
pub struct Playing {
    piece: &'static str,
    /// Belongs to the mood of the moment.
    wanted: bool,
    fade: f32,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct Stage<'w, 's> {
    screen: Res<'w, State<Screen>>,
    outcome: Option<Res<'w, Outcome>>,
    local: Option<Res<'w, LocalPlayer>>,
    index: Option<Res<'w, GameIndex>>,
    realms: Query<'w, 's, &'static Realm>,
    camera: Res<'w, CameraState>,
    scene: Option<Res<'w, ActorScene>>,
}

impl Stage<'_, '_> {
    fn faction(&self) -> Faction {
        let realm = || self.realms.get(self.index.as_ref()?.get(self.local.as_ref()?.id)?).ok();
        realm().map_or(Faction::Crusader, |r| r.faction)
    }

    fn battle(&self) -> bool {
        let near = |at: Vec3| at.xz().distance_squared(self.camera.center.xz()) < 46.0 * 46.0;
        let fighting = |s: &ActorScene| s.figures.iter().filter(|f| f.activity == Activity::Fight && near(f.at)).take(BATTLE).count();
        self.scene.as_ref().is_some_and(|s| fighting(s) >= BATTLE)
    }

    fn mood(&self, director: &mut Director, now: f64) -> Mood {
        if *self.screen.get() != Screen::Playing {
            return Mood::Title;
        }
        let faction = self.faction();
        match self.outcome.as_deref() {
            Some(Outcome::Won) => return Mood::Won(faction),
            Some(Outcome::Lost) => return Mood::Lost(faction),
            _ => {}
        }
        if now >= director.assess_at {
            director.assess_at = now + 0.5;
            if self.battle() {
                director.battle_until = now + LINGERS;
            }
        }
        if now < director.battle_until { Mood::Battle(faction) } else { Mood::Peace(faction) }
    }
}

pub fn conduct(
    mut commands: Commands,
    time: Res<Time<Real>>,
    volumes: super::Volumes,
    stage: Stage,
    bank: Option<Res<Bank>>,
    mut director: ResMut<Director>,
    mut playing: Query<(Entity, &mut Playing, &mut PlaybackSettings, Option<&mut AudioSink>)>,
) {
    let Some(bank) = bank else { return };
    let now = time.elapsed_secs_f64();
    let mood = stage.mood(&mut director, now);
    if director.mood != Some(mood) {
        director.mood = Some(mood);
        director.left.clear();
        director.next_at = Some(now);
        playing.iter_mut().for_each(|(_, mut p, _, _)| p.wanted = false);
    }
    let step = time.delta_secs().min(0.1) / mood.turn();
    let mut heard = false;
    for (entity, mut piece, mut settings, sink) in &mut playing {
        let over = sink.as_ref().is_some_and(|sink| sink.empty());
        piece.fade = (piece.fade + if piece.wanted { step } else { -step }).clamp(0.0, 1.0);
        if over || !piece.wanted && piece.fade == 0.0 {
            commands.entity(entity).despawn();
            continue;
        }
        heard |= piece.wanted;
        settings.volume = Volume::Linear(piece.fade * volumes.music());
        if let Some(mut sink) = sink {
            sink.set_volume(settings.volume);
        }
    }
    if heard {
        director.next_at = None;
        return;
    }
    match director.next_at {
        Some(at) if now >= at => {
            let piece = director.draw(mood);
            let Some(sound) = bank.piece(piece) else { return };
            commands.spawn((
                Playing { piece, wanted: true, fade: 0.0 },
                AudioPlayer::<AudioSource>(sound.clone()),
                PlaybackSettings { mode: PlaybackMode::Once, volume: Volume::Linear(0.0), ..default() },
            ));
            director.next_at = None;
        }
        Some(_) => {}
        None => director.next_at = mood.rest(&mut director.rng).map(|quiet| now + quiet),
    }
}

pub fn inspect(world: &World) -> serde_json::Value {
    let playing: Vec<_> = world
        .try_query::<(&Playing, Option<&AudioSink>)>()
        .map(|mut query| {
            let told = |(piece, sink): (&Playing, Option<&AudioSink>)| {
                serde_json::json!({
                    "piece": piece.piece, "wanted": piece.wanted, "fade": piece.fade,
                    "seconds": sink.map(|sink| sink.position().as_secs_f64()),
                    "volume": sink.map(|sink| sink.volume().to_linear()),
                })
            };
            query.iter(world).map(told).collect()
        })
        .unwrap_or_default();
    let mood = world.get_resource::<Director>().and_then(|d| d.mood).map(|m| format!("{m:?}"));
    serde_json::json!({ "mood": mood, "music": playing, "beds": super::beds::inspect(world) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn app(master: f32) -> App {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<CameraState>()
            .init_resource::<Director>()
            .insert_resource(saladin_bridge::Settings { master_volume: master, ..default() })
            .init_resource::<saladin_interface::state::Preferences>()
            .insert_resource(State::new(Screen::Playing))
            .insert_resource(Bank::of(&[], &[], &pieces().collect::<Vec<_>>()))
            .add_systems(Update, conduct);
        app
    }

    fn pass(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 10.0) as u32 {
            app.world_mut().resource_mut::<Time<Real>>().advance_by(Duration::from_millis(100));
            app.update();
        }
    }

    fn heard(app: &mut App) -> Vec<(&'static str, bool)> {
        let world = app.world_mut();
        world.query::<&Playing>().iter(world).map(|p| (p.piece, p.wanted)).collect()
    }

    #[test]
    fn battle_takes_over_and_never_doubles_a_piece() {
        let mut app = app(0.0);
        pass(&mut app, 1.0);
        for battle in [true, false, true, false] {
            let now = app.world().resource::<Time<Real>>().elapsed_secs_f64();
            app.world_mut().resource_mut::<Director>().battle_until = if battle { now + 100.0 } else { 0.0 };
            pass(&mut app, 0.4);
            let own = if battle { Mood::Battle(Faction::Crusader) } else { Mood::Peace(Faction::Crusader) };
            let wanted: Vec<_> = heard(&mut app).into_iter().filter(|p| p.1).collect();
            assert_eq!(wanted.len(), 1, "{wanted:?}");
            assert!(own.pieces().contains(&wanted[0].0), "{} during {own:?}", wanted[0].0);
            let world = app.world_mut();
            for settings in world.query_filtered::<&PlaybackSettings, With<Playing>>().iter(world) {
                assert_eq!(settings.volume, Volume::Linear(0.0), "it is heard with the sound off");
            }
        }
        pass(&mut app, 5.0);
        assert_eq!(heard(&mut app).len(), 1, "what was faded out is still there");
    }

    #[test]
    fn a_match_is_mourned_or_cheered_once() {
        let mut app = app(1.0);
        app.insert_resource(Outcome::Lost);
        pass(&mut app, 2.0);
        assert_eq!(heard(&mut app), [("defeat", true)]);
        let world = app.world_mut();
        let piece = world.query_filtered::<Entity, With<Playing>>().single(world).unwrap();
        world.despawn(piece);
        pass(&mut app, 60.0);
        assert!(heard(&mut app).is_empty());
    }

    #[test]
    fn every_piece_is_heard_before_one_comes_again() {
        let mut director = Director::default();
        let mood = Mood::Peace(Faction::Crusader);
        let count = mood.pieces().len();
        let mut last = "";
        for _ in 0..5 {
            let mut round: Vec<_> = (0..count).map(|_| director.draw(mood)).collect();
            assert_ne!(round[0], last);
            last = round[count - 1];
            round.sort_unstable();
            round.dedup();
            assert_eq!(round.len(), count);
        }
    }
}
