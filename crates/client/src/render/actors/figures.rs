//! One entity per figure. The CPU decides which clip a figure is in and since
//! when; the vertex shader does the rest from the clock.

use std::collections::HashMap;

use bevy::camera::visibility::NoAutoAabb;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

use super::catalogue::CATALOGUE;
use super::clips::{Clip, ClipTable, Motion, THROWN_FLIGHT, THROWN_SECS};
use super::material::{
    ActorRow, FIGURE_MATERIAL, FIGURE_ROWS, FLAG_CRUSADER, FLAG_MOUNTED, FLAG_OWNED, FLAG_PARTS, MAX_FIGURES, Rows, Track,
    pack_colour,
};
use super::models::{Model, Models, kit};
use super::rig::Skeleton;
use super::scene::{Activity, ActorId, ActorScene, FigureDraw, FigureLook, Side, colour};
use super::view::{Lens, level};
use crate::render::core::frame::Frame;

/// Height in pixels below which each coarser mesh takes over.
const BORDERS: [f32; 3] = [150.0, 62.0, 26.0];
/// How long the dead lie before the ground takes them.
const LIE: f32 = 9.0;
const SINK: f32 = 2.5;
/// How high a horse throws a man, in tiles.
const TOSSED: f32 = 0.42;

#[derive(Component)]
pub struct Figure {
    pub draw: FigureDraw,
    pub motion: Motion,
    pub unit: f32,
    row: u32,
    level: usize,
    from: Vec3,
    /// Seconds since the last description arrived.
    age: f32,
    yaw: f32,
    speed: f32,
    seed: f32,
    size: f32,
    /// How much larger than life the present view shows it.
    swell: f32,
    /// So far off that the banner overhead has become a sign.
    pub sign: bool,
    clip: Clip,
    now: Track,
    before: Track,
    clip_before: Clip,
    died: Option<f32>,
    flight: Option<Flight>,
    /// The way a thrown man looks until he is up, back to where he fell from.
    felled: Option<f32>,
}

/// A man in the air between where he was struck and where he comes down.
#[derive(Clone, Copy)]
struct Flight {
    from: Vec3,
    age: f32,
}

#[derive(Resource)]
pub struct Cast {
    pub figures: HashMap<ActorId, Entity>,
    rows: Rows<ActorRow>,
    seen: u64,
}

impl Default for Cast {
    fn default() -> Self {
        Self { figures: HashMap::new(), rows: Rows::new(MAX_FIGURES), seen: 0 }
    }
}

impl Cast {
    pub fn take(&mut self, row: ActorRow) -> Option<u32> {
        self.rows.take(row)
    }

    pub fn set(&mut self, index: u32, row: ActorRow) {
        self.rows.set(index, row);
    }

    pub fn row(&self, index: u32) -> Option<&ActorRow> {
        self.rows.rows.get(index as usize)
    }

    pub fn give_back(&mut self, index: u32) {
        self.rows.give_back(index);
    }
}

pub fn seed(id: ActorId, salt: u64) -> f32 {
    let mut x = (id ^ salt.rotate_left(32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 31)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((x ^ (x >> 29)) >> 40) as f32 / (1u64 << 24) as f32
}

/// People are drawn larger than life, the more so the farther off they are:
/// from high up a man of true size is four pixels tall.
pub fn swell(view: f32) -> f32 {
    1.12 + 0.48 * ((view - 18.0) / 60.0).clamp(0.0, 1.0)
}

/// Somebody's man, engine or hull, and not game.
fn owned(look: FigureLook) -> bool {
    !matches!(look, FigureLook::Deer | FigureLook::Boar | FigureLook::Gull | FigureLook::Tunny | FigureLook::Carp)
}

pub struct FiguresPlugin;

impl Plugin for FiguresPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .add_systems(Update, (match_figures, animate_figures).chain().in_set(super::ActorSystems::Draw))
            .add_systems(PostUpdate, upload.before(bevy::asset::AssetEventSystems));
    }
}

fn upload(mut cast: ResMut<Cast>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    cast.rows.upload(&FIGURE_ROWS, &mut buffers);
}

fn match_figures(
    mut commands: Commands,
    scene: Res<ActorScene>,
    mut cast: ResMut<Cast>,
    mut models: ResMut<Models>,
    frame: Res<Frame>,
    mut figures: Query<&mut Figure>,
) {
    let clock = frame.time.x;
    for draw in &scene.figures {
        let current = cast.figures.get(&draw.id).copied();
        if let Some(mut figure) = current.and_then(|e| figures.get_mut(e).ok()) {
            if figure.draw.look == draw.look && figure.draw.livery.side == draw.livery.side && figure.died.is_none() {
                if cast.seen != scene.revision {
                    figure.follow(draw, scene.step, frame.time.z, scene.again);
                    figure.age = scene.ahead - frame.time.z;
                } else if figure.draw.selected != draw.selected {
                    figure.draw.selected = draw.selected;
                }
                continue;
            }
            commands.entity(current.expect("just looked up")).despawn();
            cast.rows.give_back(figure.row);
            cast.figures.remove(&draw.id);
        } else if current.is_some() {
            // Spawned this frame; its components arrive with the next flush.
            continue;
        }
        let Some(model) = models.figure(draw) else { continue };
        let Some(row) = cast.rows.take(ActorRow::default()) else {
            warn_once!("more than {MAX_FIGURES} figures at once; the rest are not drawn");
            break;
        };
        let figure = Figure::new(*draw, model, row, clock);
        let entity = commands
            .spawn((
                Mesh3d(model.levels[figure.level].clone()),
                MeshMaterial3d(FIGURE_MATERIAL),
                MeshTag::new(row),
                model.bounds,
                NoAutoAabb,
                figure.transform(draw.at),
                figure,
            ))
            .id();
        cast.figures.insert(draw.id, entity);
    }
    if cast.seen == scene.revision {
        return;
    }
    cast.seen = scene.revision;
    let present: std::collections::HashSet<_> = scene.figures.iter().map(|f| f.id).collect();
    let Cast { figures: entities, rows, .. } = &mut *cast;
    entities.retain(|id, entity| {
        if present.contains(id) {
            return true;
        }
        let Ok(mut figure) = figures.get_mut(*entity) else { return true };
        if scene.fallen.contains(id) {
            figure.died = Some(clock);
        } else {
            rows.give_back(figure.row);
            commands.entity(*entity).despawn();
        }
        false
    });
}

fn since(start: f32, now: f32) -> f32 {
    let gone = now - start;
    if gone < -1800.0 { gone + 3600.0 } else { gone }
}

impl Figure {
    fn new(draw: FigureDraw, model: &Model, row: u32, clock: f32) -> Self {
        let motion = CATALOGUE.figure(draw.look).motion;
        let man = matches!(motion.skeleton(), Skeleton::Foot | Skeleton::Mounted | Skeleton::Beast);
        let own = seed(draw.id, 1);
        let mut figure = Self {
            draw,
            motion,
            unit: model.unit,
            row,
            level: 2,
            from: draw.at,
            age: 0.0,
            yaw: draw.facing,
            speed: 0.0,
            seed: own,
            size: if man { 0.955 + 0.09 * seed(draw.id, 2) } else { 1.0 },
            swell: 1.0,
            sign: false,
            clip: Clip::Idle,
            now: Track::default(),
            before: Track::default(),
            clip_before: Clip::Idle,
            died: None,
            flight: None,
            felled: None,
        };
        figure.clip = figure.wanted(clock);
        figure.now = Track { phase: own, start: clock, rate: 0.0, blend: clock - 10.0 };
        figure.clip_before = figure.clip;
        figure
    }

    fn follow(&mut self, draw: &FigureDraw, step: f32, dt: f32, again: bool) {
        if again && draw.at == self.draw.at {
            self.draw = *draw;
            return;
        }
        let gone = draw.at.distance(self.draw.at);
        let span = if step > 0.0 { step } else { dt.max(1e-4) };
        let shown = self.shown(step);
        let felled = draw.activity == Activity::Down;
        if felled && self.draw.activity != Activity::Down {
            let back = shown - draw.at;
            self.flight = Some(Flight { from: shown, age: 0.0 });
            self.felled = Some(if back.xz().length() > 0.1 { back.x.atan2(back.z) } else { self.yaw });
        } else if !felled {
            self.flight = None;
            self.felled = None;
        }
        // From where he was, not from where he was last seen: a picture that comes
        // once a tick shows him at the start of his step and he would never leave it.
        self.from = if step > 0.0 { self.draw.at } else { draw.at };
        // Nobody walks ten tiles in a tick: that is a landing or a load.
        if felled {
            self.from = draw.at;
            self.speed = 0.0;
        } else if gone > 4.0 {
            self.from = draw.at;
            self.speed = 0.0;
        } else {
            let rate = 1.0 - (-span * 9.0).exp();
            self.speed += (gone / span - self.speed) * rate;
        }
        self.age = 0.0;
        self.draw = *draw;
    }

    fn shown(&self, step: f32) -> Vec3 {
        if let Some(flight) = self.flight {
            let gone = flight.age / (THROWN_FLIGHT * THROWN_SECS);
            if gone < 1.0 {
                return flight.from.lerp(self.draw.at, gone) + Vec3::Y * (TOSSED * 4.0 * gone * (1.0 - gone));
            }
        }
        if step > 0.0 { self.from.lerp(self.draw.at, (self.age / step).clamp(0.0, 1.0)) } else { self.draw.at }
    }

    fn transform(&self, at: Vec3) -> Transform {
        let level = matches!(self.motion.skeleton(), Skeleton::Foot | Skeleton::Hull | Skeleton::Boat | Skeleton::Bird);
        let lean = if level { Quat::IDENTITY } else { Quat::from_rotation_arc(Vec3::Y, self.draw.up.normalize_or(Vec3::Y)) };
        Transform { translation: at, rotation: lean * Quat::from_rotation_y(self.yaw), scale: Vec3::splat(self.size * self.swell) }
    }

    fn wanted(&self, clock: f32) -> Clip {
        if self.died.is_some() {
            if matches!(self.clip, Clip::Thrown | Clip::Lie) {
                return Clip::Lie;
            }
            return if self.seed < 0.5 { Clip::Fall } else { Clip::Topple };
        }
        match self.draw.activity {
            Activity::Climb => return Clip::Climb,
            Activity::Row => return Clip::Row,
            Activity::Haul => return Clip::Haul,
            Activity::Down => return Clip::Thrown,
            _ => {}
        }
        let pace = self.speed / (self.unit * self.size);
        let moving = pace > if self.clip == Clip::Walk || self.clip == Clip::Run { 0.12 } else { 0.25 };
        if moving {
            let run = match self.motion.skeleton() {
                Skeleton::Mounted => 3.6,
                Skeleton::Beast => 1.8,
                _ => 2.1,
            };
            return match (self.draw.activity, self.draw.load) {
                (Activity::Rout, _) => Clip::Rout,
                (Activity::Charge, _) => Clip::Charge,
                (_, Some(_)) => Clip::CarryWalk,
                _ if pace > if self.clip == Clip::Run { run * 0.85 } else { run } => Clip::Run,
                _ => Clip::Walk,
            };
        }
        // Lowered like a spear, the banner would go through whatever he stands
        // behind, and nobody would know where their company is.
        if self.draw.look == FigureLook::Bearer && matches!(self.draw.activity, Activity::Fight | Activity::Charge) {
            return Clip::Watch;
        }
        match self.draw.activity {
            Activity::Idle if self.draw.load.is_some() => Clip::CarryIdle,
            Activity::Idle | Activity::Rout => {
                // Every man changes his mind in his own time.
                let spell = 7.0 + 8.0 * self.seed;
                let turn = ((clock + self.seed * 97.0) / spell) as u64;
                match seed(self.draw.id, turn + 11) {
                    x if x < 0.55 => Clip::Idle,
                    x if x < 0.85 => Clip::Shift,
                    _ => Clip::Watch,
                }
            }
            Activity::Watch => Clip::Watch,
            Activity::Brace => Clip::Brace,
            Activity::Fight => Clip::Strike,
            Activity::Charge => Clip::Brace,
            Activity::Stagger => Clip::Stagger,
            Activity::Build => Clip::Build,
            Activity::Hammer => Clip::Hammer,
            Activity::Chop => Clip::Chop,
            Activity::Dig => Clip::Dig,
            Activity::Reap => Clip::Reap,
            Activity::Graze => Clip::Graze,
            Activity::Climb => Clip::Climb,
            Activity::Row => Clip::Row,
            Activity::Haul => Clip::Haul,
            Activity::Down => Clip::Thrown,
        }
    }

    fn act(&mut self, clock: f32) {
        let wanted = self.wanted(clock);
        let timing = self.motion.timing(wanted);
        let own = 0.9 + 0.2 * self.seed;
        let mut phase = self.now.phase + since(self.now.start, clock) * self.now.rate;
        let mut rate = if timing.stride > 0.0 {
            // Legs that would blur slide a little instead.
            (self.speed / (timing.stride * self.unit * self.size)).min(3.2 / timing.seconds.max(1.0))
        } else if timing.looping {
            own / timing.seconds
        } else {
            1.0 / timing.seconds
        };
        let mut change = wanted != self.clip;
        if change {
            let both_walk = timing.stride > 0.0 && self.motion.timing(self.clip).stride > 0.0;
            self.before = self.now;
            self.clip_before = self.clip;
            self.clip = wanted;
            self.now.blend = clock;
            self.before.blend = match wanted {
                Clip::Stagger | Clip::Fall | Clip::Topple | Clip::Thrown => 0.10,
                Clip::Strike => 0.18,
                _ if timing.stride > 0.0 => 0.22,
                _ => 0.38,
            };
            phase = match () {
                // One comes on a man already lying as he lies.
                () if wanted == Clip::Thrown => self.draw.beat.map_or(0.0, |beat| beat.phase),
                () if !timing.looping => 0.0,
                () if both_walk => phase.fract(),
                () => seed(self.draw.id, 5),
            };
        }
        if matches!(wanted, Clip::Strike | Clip::Row | Clip::Haul) && let Some(beat) = self.draw.beat {
            rate = 1.0 / beat.seconds.max(0.2);
            let due = beat.phase + self.age * rate;
            let off = (phase - due + 0.5).rem_euclid(1.0) - 0.5;
            if change || off.abs() > 0.06 {
                phase = due;
                change = true;
            }
        }
        // A track older than this would lose sub-frame precision.
        let stale = since(self.now.start, clock) > 600.0;
        if change || stale || (rate - self.now.rate).abs() > 0.05 * self.now.rate.max(0.05) {
            self.now.phase = if timing.looping { phase.rem_euclid(1.0) } else { phase };
            self.now.start = clock;
            self.now.rate = rate;
        }
    }

    fn shows(&self) -> u32 {
        let tool = match self.clip {
            Clip::Chop => kit::AXE,
            Clip::Dig => kit::PICK,
            Clip::Reap => kit::SICKLE,
            Clip::Build | Clip::Hammer => kit::HAMMER,
            _ => 0,
        };
        let load = self.draw.load.map_or(0, kit::good);
        let bit = |part: u8| if part == 0 { 0 } else { FLAG_PARTS << (part - 1) };
        let banner = if self.draw.look == FigureLook::Bearer && !self.sign { kit::STANDARD } else { 0 };
        bit(tool) | bit(load) | bit(banner)
    }

    fn row(&self) -> ActorRow {
        let mut flags = self.shows();
        if self.draw.livery.side == Side::Crusader {
            flags |= FLAG_CRUSADER;
        }
        if self.motion.skeleton() == Skeleton::Mounted {
            flags |= FLAG_MOUNTED;
        }
        if owned(self.draw.look) {
            flags |= FLAG_OWNED;
        }
        ActorRow {
            now: self.now,
            before: self.before,
            clip: ClipTable::index(self.motion, self.clip),
            clip_before: ClipTable::index(self.motion, self.clip_before),
            colour: pack_colour(colour(self.draw.livery.colour)),
            flags,
            unit: self.unit,
            seed: self.seed,
            health: self.draw.health,
            cloth: 0.0,
        }
    }

    /// Radius of the space it takes up on the ground.
    pub fn radius(&self) -> f32 {
        self.swell * match self.motion.skeleton() {
            Skeleton::Mounted => 0.52 * self.unit,
            Skeleton::Cart => 0.72,
            Skeleton::Hull | Skeleton::Boat => self.draw.look.hull().map_or(1.25, |h| h.0.y),
            Skeleton::Fish => 0.5 * self.unit,
            Skeleton::Beast => 0.4,
            _ => 0.30 * self.unit,
        }
    }

    pub fn height(&self) -> f32 {
        self.swell * match self.motion.skeleton() {
            Skeleton::Mounted => 1.78 * self.unit,
            Skeleton::Cart => 1.25,
            Skeleton::Hull | Skeleton::Boat => self.draw.look.hull().map_or(1.5, |h| h.1 + 0.4),
            Skeleton::Fish => 0.3 * self.unit,
            Skeleton::Beast => 0.9,
            _ => 1.12 * self.unit,
        }
    }

    /// Height of the banner it carries.
    pub fn pole(&self) -> f32 {
        let units = match self.motion.skeleton() {
            Skeleton::Mounted => 1.9,
            _ if self.draw.look == FigureLook::Bearer => 1.89,
            _ => 1.75,
        };
        units * self.unit * self.size * self.swell
    }

    /// Takes the body away at once.
    pub fn bury(&mut self, clock: f32) {
        self.died = self.died.map(|_| clock - LIE - SINK - 1.0);
    }

    pub fn dead(&self) -> bool {
        self.died.is_some()
    }

    pub fn is_ship(look: FigureLook) -> bool {
        look.hull().is_some()
    }

    pub fn afloat(look: FigureLook) -> bool {
        Self::is_ship(look) || matches!(look, FigureLook::Gull | FigureLook::Tunny | FigureLook::Carp)
    }

    /// Tiles per second, as drawn.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn level(&self) -> usize {
        self.level
    }

    /// What a unit of its model is drawn at, before it is grown.
    pub fn unit(&self) -> f32 {
        self.unit
    }

    /// Its place in the table the shader reads.
    pub fn table_row(&self) -> u32 {
        self.row
    }

    /// His own size beside his fellows', and how much larger than life the
    /// present view shows him.
    pub fn grown(&self) -> (f32, f32) {
        (self.size, self.swell)
    }

    /// The way he is turned as drawn, while `draw.facing` is where he will be.
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn clip(&self) -> Clip {
        self.clip
    }

    /// Cycles of the current clip gone by, for effects that keep time with it.
    pub fn cycle(&self, clock: f32) -> f32 {
        self.now.phase + since(self.now.start, clock) * self.now.rate
    }
}

fn animate_figures(
    mut commands: Commands,
    scene: Res<ActorScene>,
    frame: Res<Frame>,
    lens: Lens,
    mut models: ResMut<Models>,
    mut cast: ResMut<Cast>,
    mut figures: Query<(Entity, &mut Figure, &mut Transform, &mut Mesh3d)>,
) {
    let (clock, dt) = (frame.time.x, frame.time.z);
    let eye = lens.eye();
    for (entity, mut figure, mut transform, mut mesh) in &mut figures {
        let figure = &mut *figure;
        figure.age += dt;
        if figure.died.is_some() {
            figure.speed = 0.0;
        } else if scene.step > 0.0 && figure.age > scene.step * 4.0 {
            // The game has stopped talking, so nobody is going anywhere.
            figure.speed = 0.0;
        }
        if let Some(flight) = &mut figure.flight {
            flight.age += dt;
        }
        let turn = (figure.felled.unwrap_or(figure.draw.facing) - figure.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        figure.yaw += turn * (1.0 - (-dt * 11.0).exp());
        figure.act(clock);
        figure.swell = if owned(figure.draw.look) { swell(frame.time.w) } else { 1.0 };
        let mut at = figure.shown(scene.step);
        if let Some(died) = figure.died {
            let lying = since(died, clock);
            let ship = Figure::is_ship(figure.draw.look);
            if lying > LIE + SINK || (ship && lying > 5.5) {
                cast.rows.give_back(figure.row);
                commands.entity(entity).despawn();
                continue;
            }
            at.y -= ((lying - LIE) / SINK).max(0.0) * 0.3;
        }
        let place = figure.transform(at);
        if *transform != place {
            *transform = place;
        }
        if let Some(eye) = eye {
            figure.sign = figure.draw.standard && super::banners::strained(eye.lines_of_1080(at, figure.pole()));
            let finest = level(eye.pixels(at, figure.height()), BORDERS, figure.level);
            if finest != figure.level && let Some(model) = models.figure(&figure.draw) {
                figure.level = finest;
                mesh.0 = model.levels[finest].clone();
            }
        }
        let row = figure.row();
        cast.rows.set(figure.row, row);
    }
}

#[cfg(test)]
mod tests {
    use super::super::scene::{Beat, Livery};
    use super::*;

    fn figure(look: FigureLook, id: ActorId) -> Figure {
        let model = Model {
            levels: std::array::from_fn(|_| Handle::default()),
            bounds: default(),
            unit: 0.8,
        };
        Figure::new(FigureDraw::new(id, look, Livery::default(), Vec3::ZERO, 0.0), &model, 0, 100.0)
    }

    fn run(figure: &mut Figure, clock: &mut f32, seconds: f32, edit: impl Fn(&mut FigureDraw)) {
        let step = 0.05;
        for _ in 0..(seconds / step) as usize {
            let mut draw = figure.draw;
            edit(&mut draw);
            figure.follow(&draw, step, step, false);
            figure.age = step;
            *clock += step;
            figure.act(*clock);
        }
    }

    #[test]
    fn a_company_told_to_march_does_not_step_in_unison() {
        let mut phases = Vec::new();
        for id in 0..60 {
            let mut man = figure(FigureLook::SpearGuard, id);
            let mut clock = 100.0;
            run(&mut man, &mut clock, 2.0, |d| d.at.z += 0.05);
            assert_eq!(man.clip, Clip::Walk);
            phases.push(man.cycle(clock).fract());
        }
        for quarter in 0..4 {
            let low = quarter as f32 * 0.25;
            let share = phases.iter().filter(|p| (low..low + 0.25).contains(*p)).count();
            assert!((6..=26).contains(&share), "{share} of 60 men share a quarter of the step");
        }
    }

    /// Pictures that come once a tick, or more seldom, still show him where he is.
    #[test]
    fn he_keeps_up_however_few_pictures_there_are() {
        const TICK: f32 = 0.05;
        for (frame, late) in [(TICK, 0.0), (TICK * 3.0, 0.0), (TICK * 2.0, 0.013), (0.018, 0.0)] {
            let mut man = figure(FigureLook::SpearGuard, 9);
            let (mut now, mut told) = (late, 0);
            for _ in 0..80 {
                now += frame;
                let tick = (now / TICK + 1e-3) as i32;
                if tick != told {
                    let gone = (tick - told) as f32;
                    let mut draw = man.draw;
                    draw.at.z = tick as f32 * 0.06;
                    man.follow(&draw, gone * TICK, frame, false);
                    man.age = now - tick as f32 * TICK + (gone - 1.0) * TICK;
                    told = tick;
                    let due = (now / TICK - 1.0) * 0.06;
                    assert!((man.shown(gone * TICK).z - due).abs() < 0.004, "{frame}: at {} and due at {due}", man.shown(gone * TICK).z);
                } else {
                    man.age += frame;
                }
            }
        }
    }

    #[test]
    fn a_blow_lands_when_the_game_says_it_does() {
        let mut man = figure(FigureLook::Sergeant, 7);
        let mut clock = 100.0;
        for phase in [0.3, 0.35, 0.4] {
            run(&mut man, &mut clock, 0.05, |d| {
                d.activity = Activity::Fight;
                d.beat = Some(Beat { phase, seconds: 1.0 });
            });
        }
        assert_eq!(man.clip, Clip::Strike);
        // The game's last word was 0.40, one step ago.
        assert!((man.cycle(clock).fract() - 0.45).abs() < 0.07, "{}", man.cycle(clock));
    }

    #[test]
    fn a_man_ridden_down_flies_in_an_arc_and_faces_the_horse() {
        let mut man = figure(FigureLook::SpearGuard, 4);
        let mut thrown = man.draw;
        thrown.at = Vec3::X * 0.8;
        thrown.activity = Activity::Down;
        man.follow(&thrown, 0.05, 0.05, false);
        man.act(100.05);
        assert_eq!((man.clip, man.speed), (Clip::Thrown, 0.0));
        assert!((man.felled.unwrap() + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        let mut last = man.shown(0.05).x;
        let mut highest = 0.0f32;
        for _ in 0..12 {
            man.flight.as_mut().unwrap().age += 0.05;
            let at = man.shown(0.05);
            assert!(at.x >= last);
            (last, highest) = (at.x, highest.max(at.y));
        }
        assert!(highest > 0.3 && man.shown(0.05).distance(thrown.at) < 1e-4);
        man.died = Some(100.6);
        man.act(100.6);
        assert_eq!(man.clip, Clip::Lie);
    }

    #[test]
    fn stride_follows_ground_speed_so_feet_do_not_slide() {
        let mut man = figure(FigureLook::Settler, 3);
        let mut clock = 100.0;
        run(&mut man, &mut clock, 3.0, |d| d.at.x += 0.05);
        let covered = man.now.rate * man.motion.timing(man.clip).stride * man.unit * man.size;
        assert!((covered - 1.0).abs() < 0.08, "{covered} tiles of stride per second at 1 tile per second");
        run(&mut man, &mut clock, 1.0, |_| {});
        assert!(matches!(man.clip, Clip::Idle | Clip::Shift | Clip::Watch));
    }

    #[test]
    fn a_track_survives_the_hourly_clock_wrap() {
        assert!((since(3599.0, 1.0) - 2.0).abs() < 1e-3);
        assert_eq!(since(10.0, 12.0), 2.0);
    }

    #[test]
    fn a_porter_shows_his_load_and_only_the_tool_he_is_using() {
        let mut man = figure(FigureLook::Settler, 3);
        man.draw.load = Some(super::super::scene::Good::Grain);
        assert_eq!(man.shows(), FLAG_PARTS << (kit::good(super::super::scene::Good::Grain) - 1));
        man.draw.load = None;
        man.clip = Clip::Chop;
        assert_eq!(man.shows(), FLAG_PARTS);
    }
}
