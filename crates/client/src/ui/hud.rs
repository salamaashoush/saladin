use super::assets::UiAssets;
use super::theme::*;
use super::widgets::{cost_line, label, panel_bg_dark};
use crate::input::InputMode;
use crate::selection::{CropInfo, SelectedBuilding};
use crate::{LocalPlayer, UiFont};
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use saladin_sim::{
    AuraTarget, BuildingDef, BuildingKind, FULL_RATION, FormationShape, Fx,
    ResourceCost, ResourceType, V2, accepts, building_def, dist, draws_rations,
    operational, place_error_text, roster_for, techs_in_mask, unit_def, upgrade_def,
};
use saladin_protocol::{Building, Owner, Player, Pos, Unit};
use std::collections::HashSet;

#[derive(Component)]
pub struct HudRoot;

/// A panel that eats pointer input. The click-through band used to be a
/// hardcoded `y > height - 120` against a bar measuring 182 logical px, so 67px
/// of live panel swallowed nothing — and UI scale moved it in both directions.
/// The band is now the panels' own measured rects.
#[derive(Component)]
pub struct HudBlocker;

/// Logical-pixel rects of every `HudBlocker`, refreshed each frame.
#[derive(Resource, Default)]
pub struct HudRects(pub Vec<Rect>);

impl HudRects {
    pub fn hit(&self, cursor: Vec2) -> bool {
        self.0.iter().any(|r| r.contains(cursor))
    }
}

pub fn measure_hud(
    mut rects: ResMut<HudRects>,
    windows: Query<&Window>,
    capture: Option<Res<crate::dev::CaptureTarget>>,
    q: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility), With<HudBlocker>>,
) {
    rects.0.clear();
    let inv = if capture.is_some() { 1.0 } else { windows.single().map_or(1.0, |w| 1.0 / w.scale_factor()) };
    for (n, t, vis) in &q {
        if !vis.get() {
            continue;
        }
        let size = n.size() * inv;
        if size.x <= 0.0 || size.y <= 0.0 {
            continue;
        }
        rects.0.push(Rect::from_center_size(t.translation * inv, size));
    }
}

pub fn cleanup_hud(mut commands: Commands, q: Query<Entity, With<HudRoot>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

/// What the army is actually eating, and what the road is costing. A garrison
/// draws NOTHING, so a food number alone tells a player nothing about the
/// decision he has made — the bar has to say how many men are past the end of
/// the supply line and what they are billing for it.
///
/// `afield` and `bill` are recomputed here through the sim's own `strain`, not
/// mirrored off a sim field: `Unit.ration` is FULL for a man who is merely
/// expensive, and the cost of a march has to be visible BEFORE it turns into a
/// shortage.
pub struct SupplyReadout {
    pub eaters: i32,
    /// Men beyond the reach of any friendly store.
    pub afield: i32,
    pub short: i32,
    /// Worst ration in the army, as a percentage.
    pub worst: i32,
    /// What the column costs, in food per minute.
    pub bill: i32,
}

impl SupplyReadout {
    pub fn line(&self, food: i32) -> (String, bool) {
        match (self.short, self.worst, self.afield) {
            (0, _, 0) => (format!("{food}"), false),
            (0, _, a) => (format!("{food}  {a} AFIELD  -{}/min", self.bill), false),
            (n, 0, _) => (format!("{food}  NO RATIONS  {n} men"), true),
            (n, w, _) => (format!("{food}  RATIONS {w}%  {n} men"), true),
        }
    }
}

/// Economy ticks in a minute — what turns a per-tick bill into a rate a player
/// can compare with the food bar he is watching.
const TICKS_PER_MIN: f32 = 30.0;

pub fn supply_readout(
    army: impl Iterator<Item = (saladin_sim::UnitKind, Fx, V2)>,
    stores: &[V2],
) -> SupplyReadout {
    let (mut eaters, mut afield, mut short, mut worst) = (0, 0, 0, FULL_RATION);
    let mut strain_sum = Fx::ZERO;
    for (kind, r, at) in army {
        if !draws_rations(kind) {
            continue;
        }
        eaters += 1;
        if r < FULL_RATION {
            short += 1;
            worst = worst.min(r);
        }
        // no store anywhere is no supply LINE to be cut, exactly as the sim has it
        let Some(nearest) = stores.iter().map(|s| dist(*s, at)).reduce(Fx::min) else { continue };
        let st = saladin_sim::strain(nearest);
        if st > Fx::ZERO {
            afield += 1;
            strain_sum += st;
        }
    }
    SupplyReadout {
        eaters,
        afield,
        short,
        worst: (worst.to_num::<f32>() * 100.0).clamp(0.0, 100.0) as i32,
        bill: (saladin_sim::supply_bill(strain_sum).to_num::<f32>() * TICKS_PER_MIN).ceil() as i32,
    }
}

/// Where a haul may be dropped, which is also where an army is fed from — the
/// same gate `systems::economy` uses to build its anchor list.
pub fn supply_stores<'a>(
    buildings: impl Iterator<Item = (&'a Owner, &'a Pos, &'a Building)>,
    me: u64,
) -> Vec<V2> {
    buildings
        .filter(|(o, _, b)| o.0 == me && operational(b.state) && building_def(b.kind).accepts != 0)
        .map(|(_, p, _)| p.pos)
        .collect()
}

/// "70W 20S" plus the labour it takes — a price is a time as well as a cost.
pub(super) fn price_line(cost: &ResourceCost, secs: Fx) -> String {
    let c = cost_line(cost);
    let s = secs.to_num::<i32>();
    match (c.is_empty(), s > 0) {
        (true, true) => format!("{s}s"),
        (false, true) => format!("{c}  {s}s"),
        (true, false) => "Free".into(),
        (false, false) => c,
    }
}

/// Where the season stands, in three words a player can read without counting.
pub(super) fn crop_stage_line(crop: &CropInfo) -> (&'static str, Color) {
    match (crop.lodging, crop.ripe) {
        (true, _) => ("Crop is lodging", WARN),
        (_, true) => ("Harvest ready", GOLD),
        _ => ("Growing", ACCENT),
    }
}

fn farm_hands(hands: i32) -> String {
    match hands {
        0 => "no farmhands".into(),
        1 => "1 farmhand".into(),
        n => format!("{n} farmhands"),
    }
}

/// The two axes a field is a function of, on their OWN lines. They shared one
/// before, and `line` takes one colour, so an empty field painted "Rich soil"
/// in alarm red — the card's colour rule is "this needs you", and good ground
/// never does.
pub(super) fn farm_line(crop: &CropInfo) -> String {
    format!("Soil  {}", crop.soil_word())
}

pub(super) fn hands_line(crop: &CropInfo) -> (String, Color) {
    (farm_hands(crop.hands), if crop.hands == 0 { WARN } else { TEXT_DIM })
}

/// The hold of a selected ferry, and how to work it. A laden barge and an empty
/// one were the same row on the card, and unloading is a right-click on nearby
/// ground with nothing else to tell the player it is about to happen.
pub(super) fn cargo_lines(aboard: u32, berths: u32) -> (String, &'static str) {
    let how = if aboard > 0 {
        "Right-click near shore to land"
    } else {
        "Right-click the hull with men picked"
    };
    (format!("Aboard {aboard}/{berths}"), how)
}

pub(super) fn crew_line(builders: i32) -> String {
    match builders {
        0 => "no builders".into(),
        1 => "1 builder".into(),
        n => format!("{n} builders"),
    }
}

/// What this structure DOES, read straight off the def fields. A new role is a
/// row in BUILDING_DEFS, so it shows up here without touching the HUD.
pub(super) fn role_lines(def: &BuildingDef, sel: &SelectedBuilding) -> Vec<String> {
    let mut out = Vec::new();
    if def.accepts != 0 {
        let names: Vec<&str> = [
            (ResourceType::Wood, "Wood"),
            (ResourceType::Stone, "Stone"),
            (ResourceType::Food, "Food"),
            (ResourceType::Gold, "Gold"),
        ]
        .iter()
        .filter(|(r, _)| accepts(def, *r))
        .map(|(_, n)| *n)
        .collect();
        out.push(format!("Drops off {}", names.join(" ")));
    }
    // the roster a hall offers is the faction's, not the table's: an Ayyubid
    // Stable must not advertise a Knight it can never train
    if !def.trains.is_empty() {
        let roster = roster_for(sel.kind, sel.faction);
        let names: Vec<&str> = roster.iter().map(|k| unit_def(*k).label).collect();
        out.push(format!("Trains {}", names.join(", ")));
    }
    if let Some(a) = def.aura {
        out.push(match a.target {
            AuraTarget::Field => "Speeds nearby fields".into(),
            AuraTarget::WaterFood => "Speeds and restocks nearby fishing".into(),
        });
    }
    if def.min_fertility > Fx::ZERO {
        out.push("Farmhands work and reap this field".into());
    }
    if def.hosts_research {
        out.push("Researches upgrades".into());
    }
    if def.enables_trade {
        out.push("Trades goods for gold".into());
    }
    if def.morale_radius > Fx::ZERO {
        out.push("Steadies nearby troops".into());
    }
    if def.attack > 0 {
        out.push(format!("Fires on raiders at {}", def.range.to_num::<i32>()));
    }
    match (def.pop > 0, def.garrison_cap > 0) {
        (true, true) => {
            out.push(format!("Houses {}   Garrison {}/{}", def.pop, sel.occupants, sel.garrison_cap))
        }
        (true, false) => out.push(format!("Houses {}", def.pop)),
        (false, true) => out.push(format!("Garrison {}/{}", sel.occupants, sel.garrison_cap)),
        (false, false) => {}
    }
    if let Some(into) = def.upgrades_to {
        out.push(format!("Becomes a {}", building_def(into).label));
    }
    if def.defeat_on_death {
        out.push("Its fall ends the war".into());
    }
    out
}

/// Marching order names. ASCII only and short enough for a 40px chip — the
/// embedded font has no other glyphs and the atlas pre-warm is ASCII-only.
pub const FORMATION_NAMES: [(FormationShape, &str); 4] = [
    (FormationShape::Line, "Line"),
    (FormationShape::Column, "Col"),
    (FormationShape::Wedge, "Wedge"),
    (FormationShape::Box, "Box"),
];

/// What the mode chip says. Ten distinct refusals used to render as one silent
/// red box; the ghost publishes which one it is and the chip says it out loud.
pub(super) fn mode_hint_text(mode: InputMode, refused: Option<saladin_sim::PlaceError>) -> String {
    match (mode, refused) {
        (InputMode::Build(_), Some(e)) => format!("{}  -  Esc cancels", place_error_text(e)),
        (InputMode::Build(BuildingKind::Wall), None) => {
            "Drag to draw a wall (any direction)  -  Esc cancels".into()
        }
        (InputMode::Build(k), None) if building_def(k).min_fertility > saladin_sim::ZERO => {
            "Green ground is fertile - fields only take on good soil  -  Esc cancels".into()
        }
        (InputMode::Build(k), None) if building_def(k).requires_water => {
            "The quay faces its launch berth  -  Esc cancels".into()
        }
        (InputMode::Build(_), None) => "R rotates the building  -  Esc cancels".into(),
        (InputMode::Demolish, _) => "Click your buildings to demolish  -  Esc cancels".into(),
        (InputMode::AttackMove, _) => {
            "Click where to advance - they fight what they meet  -  Esc cancels".into()
        }
        (InputMode::Normal, _) => String::new(),
    }
}

/// Starvation toast trigger: food low while owning soldiers.
#[derive(Resource, Default)]
pub struct Toasts(pub Vec<(String, f32)>);

pub fn tick_toasts(time: Res<Time>, mut toasts: ResMut<Toasts>) {
    for t in toasts.0.iter_mut() {
        t.1 -= time.delta_secs();
    }
    toasts.0.retain(|t| t.1 > 0.0);
}

#[derive(Component)]
pub struct ToastUi;

pub fn render_toasts(
    mut commands: Commands,
    font: Res<UiFont>,
    assets: Res<UiAssets>,
    toasts: Res<Toasts>,
    q: Query<Entity, With<ToastUi>>,
) {
    if !toasts.is_changed() {
        return;
    }
    for e in &q {
        commands.entity(e).despawn();
    }
    if toasts.0.is_empty() {
        return;
    }
    commands
        .spawn((
            ToastUi,
            HudRoot,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(100.0),
                left: Val::Px(24.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .with_children(|p| {
            for (text, _) in &toasts.0 {
                p.spawn((
                    Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)), ..default() },
                    panel_bg_dark(&assets),
                ))
                .with_children(|p| label(p, &font, text, FONT_SM, TEXT));
            }
        });
}

/// Say out loud why the sim threw a Build away. The ghost mirrors `check_build`
/// locally, so most refusals are visible before the click - but not the ones
/// only the sim can see: a tile someone else took on the same tick, coin spent
/// by an earlier command in the same batch. `CommandFeedback` has recorded them
/// since the command path was rewritten and nothing has ever read it, so those
/// orders vanished in silence.
pub fn watch_refusals(
    local: Res<LocalPlayer>,
    tick: Res<saladin_protocol::Tick>,
    feedback: Res<saladin_protocol::CommandFeedback>,
    mut toasts: ResMut<Toasts>,
    mut last: Local<u64>,
) {
    // the resource lives for one sim tick and the frame rate is higher, so the
    // tick number is what stops one refusal becoming five toasts
    if *last == tick.0 || feedback.0.is_empty() {
        return;
    }
    *last = tick.0;
    let mut said: HashSet<String> = HashSet::new();
    for (owner, err) in &feedback.0 {
        if *owner != local.0 {
            continue;
        }
        let text = place_error_text(*err);
        if said.insert(text.clone()) {
            toasts.0.push((text, 2.2));
        }
    }
}

/// Fire gameplay toasts off sim state edges (starving start, research done).
pub fn watch_toasts(
    local: Res<LocalPlayer>,
    q_players: Query<&Player>,
    q_units: Query<(&Owner, &Pos, &Unit)>,
    q_buildings: Query<(&Owner, &Pos, &Building)>,
    mut toasts: ResMut<Toasts>,
    mut prev_short: Local<bool>,
    mut prev_mask: Local<u64>,
) {
    let Some(p) = q_players.iter().find(|p| p.player_id == local.0) else { return };
    let stores = supply_stores(q_buildings.iter(), local.0);
    let supply = supply_readout(
        q_units.iter().filter(|(o, _, _)| o.0 == local.0).map(|(_, pos, u)| (u.kind, u.ration, pos.pos)),
        &stores,
    );
    let short = supply.short > 0;
    if short && !*prev_short {
        toasts.0.push((
            format!("{} of {} men on {}% rations.", supply.short, supply.eaters, supply.worst),
            2.6,
        ));
    }
    *prev_short = short;
    if p.tech_mask != *prev_mask {
        for t in techs_in_mask(p.tech_mask & !*prev_mask) {
            toasts.0.push((format!("Research complete: {}", upgrade_def(t).label), 2.6));
        }
        *prev_mask = p.tech_mask;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saladin_sim::{BuildStatus, Faction, Stockpile, UnitKind, build_panel_state, hall_label};

    fn sel_of(kind: BuildingKind, faction: Faction) -> SelectedBuilding {
        let d = building_def(kind);
        SelectedBuilding {
            id: Some(1),
            kind,
            faction,
            target_kind: kind,
            garrison_cap: d.garrison_cap,
            max_hp: d.max_hp.max(1),
            hp: d.max_hp.max(1),
            ..default()
        }
    }

    fn sel(kind: BuildingKind) -> SelectedBuilding {
        sel_of(kind, Faction::Ayyubid)
    }

    /// The card is generated from def FIELDS, so a kind with a capability the
    /// HUD cannot describe is a role the player is never told about.
    #[test]
    fn every_structure_says_what_it_is_for() {
      for faction in [Faction::Ayyubid, Faction::Crusader] {
        for &kind in BuildingKind::ALL {
            let d = building_def(kind);
            let lines = role_lines(d, &sel_of(kind, faction));
            let has_role = d.accepts != 0
                || !d.trains.is_empty()
                || d.aura.is_some()
                || d.min_fertility > Fx::ZERO
                || d.hosts_research
                || d.enables_trade
                || d.morale_radius > Fx::ZERO
                || d.attack > 0
                || d.pop > 0
                || d.garrison_cap > 0
                || d.upgrades_to.is_some()
                || d.defeat_on_death;
            assert_eq!(!lines.is_empty(), has_role, "{kind:?} role lines vs def fields");
        }
        // the Farm's mechanic IS its soil: `min_fertility` is what the sim gates
        // siting, growth and the tending crew on, so it is what the card reads
        assert!(
            role_lines(building_def(BuildingKind::Farm), &sel(BuildingKind::Farm))
                .iter()
                .any(|l| l.contains("field")),
            "the Farm's card says nothing about the crop it grows"
        );
        for &kind in BuildingKind::ALL {
            let b = building_def(kind).blurb;
            assert!(!b.is_empty(), "{kind:?} has no blurb, so its card says nothing it does");
            assert!(b.is_ascii(), "{kind:?} blurb is not ASCII: {b:?}");
        }
      }
    }

    /// The embedded font has no non-ASCII glyphs and the atlas pre-warm is
    /// ASCII-only, so one em dash shreds the card.
    #[test]
    fn every_generated_card_string_is_ascii_and_fits() {
        // widest column the card can render before a line wraps
        const MAX_CHARS: usize = 37;
        for faction in [Faction::Ayyubid, Faction::Crusader] {
            for &kind in BuildingKind::ALL {
                let d = building_def(kind);
                let mut strings = role_lines(d, &sel_of(kind, faction));
                strings.push(d.blurb.to_string());
                strings.push(price_line(&d.cost, d.build_time));
                strings.push(price_line(&d.upgrade_cost, d.upgrade_time));
                strings.push(crew_line(0));
                strings.push(crew_line(3));
                strings.push(hall_label(kind, faction).to_string());
                strings.push(format!(
                    "Becoming {}",
                    hall_label(d.upgrades_to.unwrap_or(kind), faction)
                ));
                strings.push(format!("Tended by {}", d.label));
                for s in strings {
                    assert!(s.is_ascii(), "{kind:?}: {s:?} is not ASCII");
                    assert!(s.len() <= MAX_CHARS * 2, "{kind:?}: {s:?} is unreadably long");
                }
            }
        }
        for &kind in UnitKind::ALL {
            let u = unit_def(kind);
            assert!(u.label.is_ascii() && price_line(&u.cost, u.train_time).is_ascii());
        }
        // the march chips and the supply line are generated too
        for (_, name) in FORMATION_NAMES {
            assert!(name.is_ascii() && name.len() <= 6, "{name:?}");
        }
        for (short, worst, afield) in [(0, 100, 0), (0, 100, 14), (3, 0, 3), (12, 62, 12)] {
            let r = SupplyReadout { eaters: 20, afield, short, worst, bill: 126 };
            let (line, warn) = r.line(140);
            assert!(line.is_ascii() && line.len() <= MAX_CHARS, "{line:?}");
            assert_eq!(warn, short > 0);
        }
        for h in crate::input::HOTKEY_HELP {
            assert!(h.0.is_ascii() && h.1.is_ascii(), "{h:?}");
        }
        // the ferry hold, over every capacity the roster can actually offer
        for k in UnitKind::ALL {
            let cap = unit_def(*k).cargo_cap;
            if cap <= 0 {
                continue;
            }
            for aboard in 0..=cap as u32 {
                let (hold, how) = cargo_lines(aboard, cap as u32);
                assert!(hold.is_ascii() && how.is_ascii(), "{hold:?} {how:?}");
                assert!(hold.len() <= MAX_CHARS && how.len() <= MAX_CHARS, "{hold:?} {how:?}");
            }
        }
        // the farm card is generated from live sim numbers, so it is generated
        // over the whole range the sim can hand it
        for cap in [saladin_sim::FARM_CAP_MIN, 102, saladin_sim::FARM_CAP_MAX] {
            for hands in [0, 1, saladin_sim::MAX_BUILDERS] {
                let crop = CropInfo { remaining: cap, cap, hands, ..default() };
                for s in [
                    farm_line(&crop),
                    hands_line(&crop).0,
                    format!("Crop  {}/{}", crop.remaining, crop.cap),
                    crop_stage_line(&crop).0.to_string(),
                    farm_hands(hands),
                ] {
                    assert!(s.is_ascii() && s.len() <= MAX_CHARS, "{s:?}");
                }
            }
        }
    }

    /// The card has to say which of the five states the field is in — that is
    /// the whole point of it, and until now a farm's card said nothing at all.
    #[test]
    fn the_farm_card_names_the_season_the_soil_and_the_crew() {
        let growing = CropInfo { remaining: 40, cap: 102, hands: 2, ..default() };
        assert_eq!(crop_stage_line(&growing).0, "Growing");
        assert_eq!(hands_line(&growing), ("2 farmhands".into(), TEXT_DIM));

        let ripe = CropInfo { remaining: 102, cap: 102, ripe: true, ..default() };
        assert_eq!(crop_stage_line(&ripe).0, "Harvest ready");
        assert_eq!(crop_stage_line(&ripe).1, GOLD);
        // an unworked field is the only half of this pair that ever shouts:
        // the soil is a fact the player chose, the empty crew is a cost he is
        // paying right now. They share no colour because they share no line.
        assert_eq!(hands_line(&ripe), ("no farmhands".into(), WARN));
        assert!(farm_line(&ripe).starts_with("Soil "));
        for cap in [saladin_sim::FARM_CAP_MIN, 102, saladin_sim::FARM_CAP_MAX] {
            let rich = CropInfo { cap, hands: 3, ..default() };
            assert!(farm_line(&rich).contains(rich.soil_word()));
            assert_eq!(hands_line(&rich).1, TEXT_DIM, "worked ground is not a warning");
        }

        // lodging is the only farm state that shouts, because it is the only
        // one that is costing the player something right now
        let lodged = CropInfo { lodging: true, ripe: true, ..ripe };
        assert_eq!(crop_stage_line(&lodged), ("Crop is lodging", WARN));

        // the bar is the crop, not the health: a stripped field reads empty
        assert_eq!(CropInfo { remaining: 0, cap: 102, ..default() }.fill(), 0.0);
        assert_eq!(ripe.fill(), 1.0);
        assert_eq!(CropInfo { remaining: 51, cap: 102, ..default() }.fill(), 0.5);
        // a field with no cap at all must not divide by zero
        assert_eq!(CropInfo::default().fill(), 0.0);
    }

    /// `cap` IS the soil the sim computed at siting time. The word has to move
    /// across the range the worldgen actually produces, or the fertility overlay
    /// still pays off for two seconds and never again.
    #[test]
    fn the_soil_word_reads_the_yield_the_ground_bought() {
        use saladin_sim::{FARM_CAP_MAX, FARM_CAP_MIN, FARM_MIN_FERTILITY, FARM_SOIL_RICH, field_cap};
        let word = |soil| CropInfo { cap: field_cap(soil), ..default() }.soil_word();
        assert_eq!(word(FARM_MIN_FERTILITY), "Thin");
        assert_eq!(word(FARM_SOIL_RICH), "Rich");
        assert_eq!(CropInfo { cap: FARM_CAP_MIN, ..default() }.soil_word(), "Thin");
        assert_eq!(CropInfo { cap: FARM_CAP_MAX, ..default() }.soil_word(), "Rich");
        // every word the card can say is reachable from real ground
        let mut seen: HashSet<&str> = HashSet::new();
        for n in 22..=60 {
            seen.insert(word(Fx::from_num(n) / Fx::from_num(100)));
        }
        assert_eq!(seen.len(), 3, "the soil word collapses to {seen:?}");

        // ...and it has to DISCRIMINATE over the ground a player actually sites
        // on, not merely over the range `field_cap` could theoretically return.
        // Equal thirds of that range called four plots in five "Thin".
        use saladin_sim::{BuildingKind, building_def, check_place, compose_seed, soil_quality, start_point};
        let fp = building_def(BuildingKind::Farm).footprint;
        let half = saladin_sim::fx!("0.5");
        let mut tally: std::collections::BTreeMap<&str, u32> = Default::default();
        let mut plots = 0u32;
        for (base, preset) in [(11u32, 1u8), (48514, 0), (1234, 2)] {
            let seed = compose_seed(base as u64, preset);
            let start = start_point(seed, 0);
            let (sx, sy) = (start.x.to_num::<i32>(), start.y.to_num::<i32>());
            let reach = saladin_sim::TOWN_RADIUS.to_num::<i32>();
            for ty in sy - reach..=sy + reach {
                for tx in sx - reach..=sx + reach {
                    let (x, y) = (Fx::from_num(tx) + half, Fx::from_num(ty) + half);
                    if check_place(seed, BuildingKind::Farm, x, y, |_, _| false, |_, _| true, &[]).is_err() {
                        continue;
                    }
                    plots += 1;
                    let cap = saladin_sim::field_cap(soil_quality(seed, fp, x, y));
                    *tally.entry(CropInfo { cap, ..default() }.soil_word()).or_default() += 1;
                }
            }
        }
        assert!(plots > 500, "only {plots} sitable plots sampled");
        assert_eq!(tally.len(), 3, "real ground only ever says {tally:?}");
        // measured on these three worlds, equal thirds of the cap SPAN scored
        // Thin 72.5% / Fair 22.8% / Rich 4.8%; the bands the card ships score
        // 19.3 / 31.9 / 48.8. 10..60% is the band that separates the two.
        for (w, n) in &tally {
            assert!(
                *n * 10 > plots && *n * 5 < plots * 3,
                "{w:?} claims {n} of {plots} plots: the word carries no information ({tally:?})"
            );
        }
    }

    /// The card only offers what the player's faction can actually field. This
    /// is the whole of faction identity as far as the HUD is concerned, and it
    /// was invisible before: both sides were shown all ten kinds.
    #[test]
    fn a_hall_offers_its_own_factions_roster_and_wears_its_own_name() {
        let stable = |f| role_lines(building_def(BuildingKind::Stable), &sel_of(BuildingKind::Stable, f));
        let ayy = stable(Faction::Ayyubid).join(" ");
        let cru = stable(Faction::Crusader).join(" ");
        assert!(ayy.contains("Mamluk") && !ayy.contains("Knight"), "{ayy}");
        assert!(cru.contains("Knight") && !cru.contains("Mamluk"), "{cru}");
        // one hall, two liturgies — the kind is index-stable, only the name moves
        assert_eq!(hall_label(BuildingKind::Mosque, Faction::Ayyubid), "Mosque");
        assert_eq!(hall_label(BuildingKind::Mosque, Faction::Crusader), "Chapel");
    }

    /// Hunger used to be a single word: STARVING or nothing. Rationing is
    /// proportional AND a garrison is free, so the readout has to report a
    /// share, a count, and — the new half — WHAT THE ROAD COSTS before it turns
    /// into a shortage. A player who cannot see the bill cannot answer it.
    #[test]
    fn the_supply_line_reports_the_road_and_the_share() {
        use saladin_sim::UnitKind::*;
        let keep = V2::new(Fx::from_num(60), Fx::from_num(60));
        let at_home = V2::new(Fx::from_num(64), Fx::from_num(60));
        let out = V2::new(Fx::from_num(300), Fx::from_num(60));

        let full = supply_readout(
            [(Spearman, FULL_RATION, at_home), (Peasant, Fx::ZERO, at_home)].into_iter(),
            &[keep],
        );
        // a peasant on nothing is not on short rations — it never drew any
        assert_eq!((full.eaters, full.short, full.afield, full.bill), (1, 0, 0, 0));
        assert_eq!(full.line(50).0, "50", "a garrison must read as free");
        assert!(!full.line(50).1);

        // fed, but out past the stores: no warning, and the cost is on the bar
        let marching = supply_readout([(Spearman, FULL_RATION, out)].into_iter(), &[keep]);
        assert_eq!((marching.afield, marching.short), (1, 0));
        assert!(marching.bill > 0, "a march that costs nothing to look at");
        let (line, warn) = marching.line(200);
        assert!(!warn && line.contains("1 AFIELD") && line.contains("/min"), "{line}");

        let half = supply_readout(
            [
                (Spearman, saladin_sim::fx!("0.5"), out),
                (Knight, FULL_RATION, out),
                (Chaplain, Fx::ZERO, out),
            ]
            .into_iter(),
            &[keep],
        );
        assert_eq!((half.eaters, half.short, half.worst, half.afield), (2, 1, 50, 2));
        let (line, warn) = half.line(9);
        assert!(warn && line.contains("50%") && line.contains('9'), "{line}");
    }

    /// A locked card keeps its price and gains a reason — never swaps one for
    /// the other, which is how a player learns what to save up for.
    #[test]
    fn a_locked_build_card_still_shows_its_price() {
        let broke = Stockpile::default();
        let rows = build_panel_state(3, &HashSet::new(), &[0i32; BuildingKind::ALL.len()], &broke);
        assert!(!rows.is_empty());
        for r in rows {
            let price = price_line(&r.cost, r.build_time);
            assert!(!price.is_empty() && price != "Free", "{:?} has no price line", r.kind);
            if let BuildStatus::Locked { .. } = r.status {
                assert!(r.note.is_some(), "{:?} is locked with no reason given", r.kind);
            }
        }
    }

    /// Every refusal reaches the player as its own ASCII sentence.
    #[test]
    fn every_placement_refusal_is_spoken_aloud() {
        use saladin_sim::PlaceError::*;
        let all = [
            Terrain, Occupied, NeedsWaterside, OutsideTown, NoApproach, PoorSoil, TooSteep,
            NotBuildable, MissingPrereq(BuildingKind::Barracks), TooMany, CannotAfford,
        ];
        let mut seen: HashSet<String> = HashSet::new();
        for e in all {
            let t = mode_hint_text(InputMode::Build(BuildingKind::House), Some(e));
            assert!(t.is_ascii(), "{t:?}");
            assert!(seen.insert(t.clone()), "{e:?} shares its wording with another refusal: {t}");
        }
        // and a valid spot says what the controls are, not what is wrong
        let ok = mode_hint_text(InputMode::Build(BuildingKind::House), None);
        assert!(ok.contains("rotates"));
        assert!(mode_hint_text(InputMode::Normal, None).is_empty());
        let adv = mode_hint_text(InputMode::AttackMove, None);
        assert!(adv.is_ascii() && adv.contains("advance"), "{adv}");
    }

    #[test]
    fn a_price_states_cost_and_time() {
        let c = ResourceCost::new(70, 20, 0, 0);
        assert_eq!(price_line(&c, Fx::from_num(16)), "70W 20S  16s");
        assert_eq!(price_line(&c, Fx::ZERO), "70W 20S");
        assert_eq!(price_line(&ResourceCost::ZERO, Fx::from_num(3)), "3s");
        assert_eq!(price_line(&ResourceCost::ZERO, Fx::ZERO), "Free");
    }

    /// The click-through band is the panels' MEASURED rects. The old hardcoded
    /// `y > height - 120` left 63 logical px of live build bar passing clicks
    /// through to the map, and blocked bare map either side of it.
    #[test]
    fn the_hud_band_is_exactly_the_panels() {
        let mut rects = HudRects::default();
        rects.0.push(Rect::new(0.0, 0.0, 1280.0, 26.0));
        rects.0.push(Rect::new(260.0, 537.0, 1108.0, 715.0));
        assert!(rects.hit(Vec2::new(600.0, 545.0)), "the top of the build bar eats clicks");
        assert!(rects.hit(Vec2::new(600.0, 10.0)), "the resource bar eats clicks");
        assert!(!rects.hit(Vec2::new(1200.0, 650.0)), "bare map beside the bar does not");
        assert!(!rects.hit(Vec2::new(120.0, 600.0)), "bare map beside the bar does not");
        assert!(!rects.hit(Vec2::new(600.0, 500.0)), "map above the bar does not");
    }
}
