//! What the renderer is told to draw. Nothing here knows about the
//! simulation: whoever owns the game state fills an [`ActorScene`] with plain
//! descriptions and the drawing side matches them to entities by id.

use std::collections::HashMap;

use bevy::prelude::*;

pub type ActorId = u64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Ayyubid,
    Crusader,
}

impl Side {
    pub fn key(self) -> &'static str {
        match self {
            Self::Ayyubid => "ayyubid",
            Self::Crusader => "crusader",
        }
    }
}

/// Whose it is: which culture built it and the player's colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Livery {
    pub side: Side,
    /// 0xRRGGBB, sRGB.
    pub colour: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FigureLook {
    Settler,
    Levy,
    Sergeant,
    SpearGuard,
    Archer,
    Crossbowman,
    Naffatun,
    Priest,
    /// Leads from the front rank.
    Captain,
    /// Carries the company's banner.
    Bearer,
    Commander,
    Knight,
    Turcopole,
    Turkmen,
    Mamluk,
    Ram,
    Mangonel,
    Trebuchet,
    Camel,
    Ox,
    Cart,
    Barge,
    Galley,
    RoundShip,
    FireGalley,
    Skiff,
    Deer,
    Boar,
    Gull,
    /// In the sea, and in rivers and lakes.
    Tunny,
    Carp,
}

impl FigureLook {
    /// Half the width and length of a ship and the height of her side, in tiles.
    pub fn hull(self) -> Option<(Vec2, f32)> {
        Some(match self {
            Self::Skiff => (Vec2::new(0.4, 0.9), 0.4),
            Self::Barge => (Vec2::new(0.5, 1.2), 1.1),
            Self::Galley => (Vec2::new(0.65, 1.9), 1.2),
            Self::FireGalley => (Vec2::new(0.6, 1.7), 1.2),
            Self::RoundShip => (Vec2::new(0.75, 1.9), 1.7),
            _ => return None,
        })
    }

    /// Belongs to a host rather than a town or the wild.
    pub fn marches(self) -> bool {
        (Self::Levy..=Self::Trebuchet).contains(&self)
    }

    /// Fights with something held in the hand.
    pub fn strikes(self) -> bool {
        matches!(
            self,
            Self::Settler
                | Self::Levy
                | Self::Sergeant
                | Self::SpearGuard
                | Self::Captain
                | Self::Commander
                | Self::Knight
                | Self::Mamluk
        )
    }
}

/// What a figure is busy with. Walking and running follow from how fast it
/// actually moves, so they are not listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    #[default]
    Idle,
    /// Looking out from a wall or a post.
    Watch,
    Brace,
    /// Striking, shooting or throwing, whichever the figure does.
    Fight,
    Charge,
    Rout,
    Stagger,
    Build,
    Hammer,
    Chop,
    Dig,
    Reap,
    Graze,
    /// Up a ladder.
    Climb,
    /// At the oars, with his back to where he goes.
    Row,
    /// Drawing a net over the side.
    Haul,
    /// Ridden down, until he is on his feet again.
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Good {
    Wood,
    Stone,
    Iron,
    Gold,
    Grain,
    Flour,
    Food,
    Arms,
    Pitch,
}

/// Ties a repeated action to the game's own clock: the blow lands at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// Share of the cycle already gone, 0..1.
    pub phase: f32,
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FigureDraw {
    pub id: ActorId,
    pub look: FigureLook,
    pub livery: Livery,
    /// Where it stands, on the drawn ground, wall walk or water.
    pub at: Vec3,
    pub up: Vec3,
    /// Yaw in radians; zero faces +z.
    pub facing: f32,
    pub activity: Activity,
    pub beat: Option<Beat>,
    pub load: Option<Good>,
    /// 0..1.
    pub health: f32,
    pub selected: bool,
    /// Carries the company's banner.
    pub standard: bool,
    /// Tiles between here and where its row already is.
    pub late: f32,
}

impl FigureDraw {
    pub fn new(id: ActorId, look: FigureLook, livery: Livery, at: Vec3, facing: f32) -> Self {
        Self {
            id,
            look,
            livery,
            at,
            up: Vec3::Y,
            facing,
            activity: Activity::Idle,
            beat: None,
            load: None,
            health: 1.0,
            selected: false,
            standard: false,
            late: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureLook {
    LowKeep,
    Keep,
    HighKeep,
    House,
    TallHouse,
    Store,
    LargeStore,
    Market,
    Shrine,
    Farm,
    Mill,
    Bakery,
    Fishery,
    Smithy,
    LargeSmithy,
    PitchWorks,
    Barracks,
    HallOfArms,
    Stable,
    Workshop,
    Harbour,
    Camp,
    Palisade,
    Wall,
    HighWall,
    Stair,
    HighStair,
    Tower,
    GreatTower,
    Gatehouse,
    Stakes,
    Postern,
    /// The shed over a gallery being dug, and the earth out of it.
    Gallery,
    Spoil,
    Well,
    Orchard,
    Noria,
    /// A cathedral or a madrasa, by the stages it has reached.
    GreatWorkFootings,
    GreatWorkWalls,
    GreatWork,
    // Places nobody built, which change hands.
    VillageA,
    VillageB,
    VillageC,
    Waterhole,
    Spring,
    Khan,
    Post,
    CityGround,
    Sanctuary,
    CityGate,
    CityTower,
    CityWall,
    CityQuarterA,
    CityQuarterB,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
    /// Still in the hand of whoever is placing it.
    Plan,
    /// Marked out on the ground, with no work done.
    Laid,
    /// Share of the work done, 0..1.
    Rising(f32),
    #[default]
    Standing,
    Rubble,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StructureDraw {
    pub id: ActorId,
    pub look: StructureLook,
    pub livery: Livery,
    /// Centre of the footprint, on the ground.
    pub at: Vec3,
    pub facing: f32,
    pub stage: Stage,
    /// 0..1.
    pub health: f32,
    /// How fiercely it burns, 0..1.
    pub fire: f32,
    pub open: bool,
    /// Its workers are at it: sails turn, chimneys smoke.
    pub busy: bool,
    /// Neighbours a wall joins, clockwise from north (-z): N, NE, E, SE, S,
    /// SW, W, NW from the lowest bit.
    pub links: u8,
    /// Neighbours it was joined to until they fell, in the same order.
    pub torn: u8,
    /// Those of its `links` where the next walk lies lower than its own.
    pub drops: u8,
    /// North, east, south and west of it: what the length of wall joins that it
    /// runs on by into a tower or gate standing there, or nothing.
    pub roots: [u8; 4],
    /// It is a step in a wall that runs aslant, and is drawn as a length of that
    /// line. Holds those of its two `links` where the line bends.
    pub slant: Option<u8>,
    pub selected: bool,
}

impl StructureDraw {
    pub fn new(id: ActorId, look: StructureLook, livery: Livery, at: Vec3, facing: f32) -> Self {
        Self {
            id,
            look,
            livery,
            at,
            facing,
            stage: Stage::Standing,
            health: 1.0,
            fire: 0.0,
            open: false,
            busy: false,
            links: 0,
            torn: 0,
            drops: 0,
            roots: [0; 4],
            slant: None,
            selected: false,
        }
    }
}

/// Scenery that never moves on its own: deposits, crops, carcasses, ruins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropDraw {
    pub id: ActorId,
    /// A name from the library's `props` table.
    pub look: &'static str,
    pub at: Vec3,
    pub turn: Quat,
    pub scale: Vec3,
    /// Multiplies the authored colour.
    pub tint: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundLook {
    Road,
    Ditch,
    Pitch,
}

/// One tile of earthworks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundDraw {
    pub look: GroundLook,
    /// The middle of the line it is a length of, within its tile.
    pub at: Vec2,
    /// The way that line lies off the middle of the tile, where it runs aslant.
    pub slant: Option<Vec2>,
    /// How much of the work is done, from zero to one.
    pub done: f32,
    /// The water has found it.
    pub wet: bool,
    pub fire: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotLook {
    Arrow,
    Bolt,
    Stone,
    FirePot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotDraw {
    pub look: ShotLook,
    pub from: Vec3,
    pub to: Vec3,
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BurstLook {
    Dust,
    Sparks,
    Splash,
    /// Wood chips.
    Chips,
    /// Stone falling from a wall.
    Debris,
    Fire,
    Smoke,
    Blood,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BurstDraw {
    pub look: BurstLook,
    pub at: Vec3,
    pub toward: Vec3,
    /// One is a single blow; ten is a wall coming down.
    pub force: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingDraw {
    pub at: Vec3,
    pub radius: f32,
    pub colour: u32,
    /// Broken into dashes that travel, for areas rather than selections.
    pub dashed: bool,
}

/// A stroke that lies on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineDraw {
    pub from: Vec2,
    pub to: Vec2,
    pub wide: f32,
    pub colour: u32,
    /// An area washed with colour and hemmed, rather than a stroke.
    pub plate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BannerDraw {
    pub id: ActorId,
    pub livery: Livery,
    /// Foot of the pole.
    pub at: Vec3,
    pub height: f32,
}

/// A scaling ladder, from where its rails stand to where they touch the wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LadderDraw {
    pub id: ActorId,
    pub foot: Vec3,
    pub head: Vec3,
    /// From lying on the ground at zero to leaning on the wall at one.
    pub up: f32,
}

/// Scenery that stays as it is from one description to the next, so that only
/// what is different has to be told.
#[derive(Clone, Debug, Default)]
pub struct Standing {
    rows: HashMap<ActorId, PropDraw>,
    /// Set or taken away in this revision.
    changed: Vec<ActorId>,
    /// The revision that swept everything away.
    swept: u64,
}

impl Standing {
    pub fn set(&mut self, draw: PropDraw) {
        if self.rows.insert(draw.id, draw) != Some(draw) {
            self.changed.push(draw.id);
        }
    }

    pub fn take(&mut self, id: ActorId) {
        if self.rows.remove(&id).is_some() {
            self.changed.push(id);
        }
    }

    pub fn get(&self, id: ActorId) -> Option<&PropDraw> {
        self.rows.get(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &PropDraw> {
        self.rows.values()
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }
}

#[derive(Resource, Clone, Debug, Default)]
pub struct ActorScene {
    /// Raise this whenever the lists change; the renderer reads them once per
    /// revision.
    pub revision: u64,
    /// Whose people and buildings may come into sight. Their art is brought in
    /// quietly before they do.
    pub sides: Vec<Side>,
    /// Seconds between revisions. Positions glide over that long, so a game
    /// that thinks 20 times a second still moves every frame. Zero for a
    /// source that describes every frame itself.
    pub step: f32,
    /// How much of the next step had already gone when this was described.
    pub ahead: f32,
    /// The same moment told once more with something else in hand.
    pub again: bool,
    pub figures: Vec<FigureDraw>,
    pub structures: Vec<StructureDraw>,
    /// Scenery told anew each time.
    pub props: Vec<PropDraw>,
    pub standing: Standing,
    pub banners: Vec<BannerDraw>,
    pub ladders: Vec<LadderDraw>,
    pub rings: Vec<RingDraw>,
    /// Buildings not yet ordered, following the pointer. Read every frame,
    /// whatever the revision.
    pub plans: Vec<StructureDraw>,
    pub plan_rings: Vec<RingDraw>,
    pub plan_lines: Vec<LineDraw>,
    /// Earthworks, which are drawn as worked ground.
    pub grounds: Vec<GroundDraw>,
    /// Figures missing from `figures` because they died. Any other absence is
    /// someone stepping out of sight.
    pub fallen: Vec<ActorId>,
    /// Drained as they are drawn.
    pub shots: Vec<ShotDraw>,
    pub bursts: Vec<BurstDraw>,
}

impl ActorScene {
    /// What stands otherwise than at revision `seen`, or nothing when that is too
    /// long ago to say and all of it has to be read.
    pub fn restood(&self, seen: u64) -> Option<&[ActorId]> {
        let next = seen == self.revision || seen + 1 == self.revision && self.standing.swept != self.revision;
        next.then_some(self.standing.changed.as_slice())
    }

    /// Empties the standing lists for a fresh description. Events stay until
    /// they have been drawn.
    pub fn begin(&mut self, step: f32) {
        self.revision += 1;
        self.step = step;
        self.ahead = 0.0;
        self.again = false;
        self.figures.clear();
        self.structures.clear();
        self.props.clear();
        self.standing.changed.clear();
        self.grounds.clear();
        self.banners.clear();
        self.ladders.clear();
        self.rings.clear();
        self.fallen.clear();
    }

    pub fn clear(&mut self) {
        self.begin(0.0);
        self.sides.clear();
        self.standing = Standing { swept: self.revision, ..Standing::default() };
        self.plans.clear();
        self.plan_rings.clear();
        self.plan_lines.clear();
        self.shots.clear();
        self.bursts.clear();
    }
}

pub fn colour(srgb: u32) -> Vec3 {
    let [_, r, g, b] = srgb.to_be_bytes();
    let linear = Color::srgb_u8(r, g, b).to_linear();
    Vec3::new(linear.red, linear.green, linear.blue)
}
