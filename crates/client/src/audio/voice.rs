//! Who answers the player, and with what. The lines are recordings made by
//! `scripts/bake_voices.py`, kept as `voices/{speaker}-{bark}-{n}.ogg`.

use bevy::audio::{AudioPlayer, PlaybackMode, PlaybackSettings, Volume};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use saladin_bridge::LocalPlayer;
use saladin_interface::state::Happened;
use saladin_protocol::{Company, Event, GameIndex, Owner, Realm};
use saladin_sim::{CompanyKind, Faction};

use super::bank::Bank;
use super::synth::Rng32;

const GAIN: f32 = 0.85;
/// Clicks closer together than this are one conversation.
const BREATH: f32 = 0.45;

/// What is said, the most pressing last.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Bark {
    Raised,
    Rallied,
    Broken,
    Chosen,
    March,
    Attack,
    Hold,
    Retreat,
    Wood,
    Food,
    Stone,
    Gold,
    Build,
    Danger,
}

impl Bark {
    fn name(self) -> &'static str {
        match self {
            Self::Raised => "raised",
            Self::Rallied => "rallied",
            Self::Broken => "broken",
            Self::Chosen => "chosen",
            Self::March => "march",
            Self::Attack => "attack",
            Self::Hold => "hold",
            Self::Retreat => "retreat",
            Self::Wood => "wood",
            Self::Food => "food",
            Self::Stone => "stone",
            Self::Gold => "gold",
            Self::Build => "build",
            Self::Danger => "danger",
        }
    }

    /// News waits for an answer to end; an answer cuts short whatever is said,
    /// except a commander going down.
    fn weight(self) -> u8 {
        match self {
            Self::Raised => 0,
            Self::Rallied => 1,
            Self::Broken => 2,
            Self::Danger => 4,
            _ => 3,
        }
    }
}

/// Everybody has the tongue of his own people, so most need their side named.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Speaker {
    Settler(Faction),
    Company(CompanyKind, Faction),
    Commander(Faction),
}

impl Speaker {
    fn name(self) -> &'static str {
        use CompanyKind::*;
        let of = |faction, ayyubid, crusader| if faction == Faction::Ayyubid { ayyubid } else { crusader };
        match self {
            Self::Settler(f) => of(f, "settler-ayyubid", "settler-crusader"),
            Self::Commander(f) => of(f, "commander-ayyubid", "commander-crusader"),
            Self::Company(kind, f) => match kind {
                Levy => of(f, "levy-ayyubid", "levy-crusader"),
                Sergeants => "sergeants",
                Crossbows => "crossbows",
                Knights => "knights",
                Turcopoles => "turcopoles",
                SpearGuard => "spear-guard",
                Archers => "archers",
                Turkmens => "turkmens",
                Mamluks => "mamluks",
                Naffatun => "naffatun",
                Ram | Mangonel => of(f, "crew-ayyubid", "crew-crusader"),
                Barge | Galley | RoundShip | FireGalley => of(f, "sailors-ayyubid", "sailors-crusader"),
            },
        }
    }
}

fn file(who: Speaker, bark: Bark) -> String {
    format!("{}-{}", who.name(), bark.name())
}

/// The hand and the news push here; the most pressing line of a frame is said.
#[derive(Resource, Default)]
pub struct VoiceQueue(pub Vec<(Speaker, Bark)>);

/// What the player's own companies cry out on the field.
pub fn overhear(
    mut news: MessageReader<Happened>,
    mut queue: ResMut<VoiceQueue>,
    index: Res<GameIndex>,
    local: Res<LocalPlayer>,
    companies: Query<(&Company, &Owner)>,
    realms: Query<&Realm>,
) {
    let Some(faction) = index.get(local.id).and_then(|e| realms.get(e).ok()).map(|r| r.faction) else {
        news.clear();
        return;
    };
    let mine = |id: u64| {
        let (company, owner) = companies.get(index.get(id)?).ok()?;
        (owner.0 == local.id).then_some(Speaker::Company(company.kind, faction))
    };
    for Happened { event, .. } in news.read() {
        let said = match *event {
            Event::Broke { company } => mine(company).map(|who| (who, Bark::Broken)),
            Event::Rallied { company } => mine(company).map(|who| (who, Bark::Rallied)),
            Event::Raised { company } => mine(company).map(|who| (who, Bark::Raised)),
            Event::CommanderDown { player, .. } if player == local.id => Some((Speaker::Commander(faction), Bark::Danger)),
            _ => None,
        };
        queue.0.extend(said);
    }
}

struct Speaking {
    voice: Entity,
    bark: Bark,
    since: f32,
}

/// Whether `next` may be said over `now`, which began `ago` seconds back.
fn cuts(next: Bark, now: Bark, ago: f32) -> bool {
    match next.weight().cmp(&now.weight()) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => ago >= BREATH && next.weight() == Bark::Chosen.weight(),
        std::cmp::Ordering::Less => false,
    }
}

/// Any take but the one heard last.
fn another(count: usize, last: Option<usize>, rng: &mut Rng32) -> usize {
    let draw = |of: usize, rng: &mut Rng32| (rng.range(0.0, of as f32) as usize).min(of - 1);
    match last {
        Some(last) if count > 1 && last < count => (last + 1 + draw(count - 1, rng)) % count,
        _ => draw(count, rng),
    }
}

pub struct Mouth {
    speaking: Option<Speaking>,
    last: HashMap<(Speaker, Bark), usize>,
    rng: Rng32,
}

impl Default for Mouth {
    fn default() -> Self {
        Self { speaking: None, last: HashMap::default(), rng: Rng32::new(0x5A1AD) }
    }
}

/// One man speaks at a time.
pub fn play_voices(
    mut commands: Commands,
    time: Res<Time<Real>>,
    volumes: super::Volumes,
    mut queue: ResMut<VoiceQueue>,
    bank: Res<Bank>,
    playing: Query<(), With<AudioPlayer>>,
    mut mouth: Local<Mouth>,
) {
    let mouth = &mut *mouth;
    mouth.speaking.take_if(|s| !playing.contains(s.voice));
    let Some((who, bark)) = queue.0.drain(..).max_by_key(|(_, bark)| *bark) else { return };
    let now = time.elapsed_secs();
    if mouth.speaking.as_ref().is_some_and(|s| !cuts(bark, s.bark, now - s.since)) {
        return;
    }
    let takes = bank.lines(&file(who, bark));
    if takes.is_empty() {
        return;
    }
    let take = another(takes.len(), mouth.last.get(&(who, bark)).copied(), &mut mouth.rng);
    mouth.last.insert((who, bark), take);
    if let Some(old) = mouth.speaking.take() {
        commands.entity(old.voice).try_despawn();
    }
    let settings = PlaybackSettings {
        mode: PlaybackMode::Despawn,
        volume: Volume::Linear(GAIN * volumes.voices()),
        ..default()
    };
    let voice = commands.spawn((AudioPlayer(takes[take].clone()), settings)).id();
    mouth.speaking = Some(Speaking { voice, bark, since: now });
}

/// Every line the game can ask for.
#[cfg(test)]
pub fn script() -> Vec<String> {
    use Bark::*;
    let mut asked = std::collections::BTreeSet::new();
    for faction in [Faction::Ayyubid, Faction::Crusader] {
        let mut say = |who: Speaker, barks: &[Bark]| asked.extend(barks.iter().map(|bark| file(who, *bark)));
        say(Speaker::Settler(faction), &[Chosen, March, Wood, Food, Stone, Gold, Build]);
        say(Speaker::Commander(faction), &[Chosen, March, Attack, Retreat, Danger]);
        for kind in CompanyKind::ALL {
            say(Speaker::Company(*kind, faction), &[Chosen, March, Attack, Hold, Retreat, Raised, Broken, Rallied]);
        }
    }
    asked.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_heard_over_news_and_news_never_over_an_answer() {
        assert!(cuts(Bark::March, Bark::Raised, 0.0));
        assert!(!cuts(Bark::Broken, Bark::March, 9.0));
        assert!(cuts(Bark::Danger, Bark::Attack, 0.0));
        assert!(!cuts(Bark::Chosen, Bark::Danger, 9.0));
        assert!(!cuts(Bark::March, Bark::Chosen, 0.1), "hammering the mouse is one voice");
        assert!(cuts(Bark::March, Bark::Chosen, 1.0));
        assert!(!cuts(Bark::Broken, Bark::Broken, 9.0), "a rout is not a choir");
    }

    #[test]
    fn nobody_says_the_same_thing_twice_running() {
        let mut rng = Rng32::new(3);
        for count in 2..5 {
            let mut last = None;
            let mut heard = std::collections::BTreeSet::new();
            for _ in 0..200 {
                let next = another(count, last, &mut rng);
                assert!(next < count && Some(next) != last);
                heard.insert(next);
                last = Some(next);
            }
            assert_eq!(heard.len(), count);
        }
        assert_eq!(another(1, Some(0), &mut rng), 0);
    }

    #[test]
    fn the_two_sides_do_not_share_a_tongue() {
        let of = |f| Speaker::Company(CompanyKind::Ram, f).name();
        assert_ne!(of(Faction::Ayyubid), of(Faction::Crusader));
    }
}
