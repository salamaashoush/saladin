//! Everything the interface says about the things in the game. Plain English
//! first, the lore second, and numbers only from the tables the sim uses.

use crate::art::Icon;
use saladin_protocol::{SignalKind, Terms};
use saladin_sim::map::GateKind;
use saladin_sim::mind::{Goal, Step};
use saladin_sim::prospect::Effect;
use saladin_sim::{
    NodeKind,
    BuildingKind, Call, Calling, Choice, CompanyKind, Difficulty, Drill, Faction, GateStance, Good, Grant, Moment,
    Persona, Ration, Role, Shape, SiteKind, Task, Tax, Theatre, Trait, company_def, structure_def,
};

pub fn faction(f: Faction) -> &'static str {
    match f {
        Faction::Ayyubid => "Ayyubid",
        Faction::Crusader => "Crusader",
    }
}

pub fn faction_line(f: Faction) -> &'static str {
    match f {
        Faction::Ayyubid => "Fast horse, thirst and distance. Refuse battle until it is already won.",
        Faction::Crusader => "Stone and mail. Hold the ground you chose, then strike once.",
    }
}

pub fn good(g: Good) -> &'static str {
    match g {
        Good::Wood => "Wood",
        Good::Stone => "Stone",
        Good::Iron => "Iron",
        Good::Gold => "Gold",
        Good::Grain => "Grain",
        Good::Flour => "Flour",
        Good::Food => "Food",
        Good::Arms => "Arms",
        Good::Pitch => "Pitch",
    }
}

pub fn good_icon(g: Good) -> Icon {
    match g {
        Good::Wood => Icon::Wood,
        Good::Stone => Icon::Stone,
        Good::Iron => Icon::Iron,
        Good::Gold => Icon::Gold,
        Good::Grain => Icon::Grain,
        Good::Flour => Icon::Flour,
        Good::Food => Icon::Food,
        Good::Arms => Icon::Arms,
        Good::Pitch => Icon::Pitch,
    }
}

pub fn good_line(g: Good) -> (&'static str, &'static str) {
    match g {
        Good::Wood => ("Houses, halls and engines.", "Cut from timber within 45 tiles of a store. A closer store means shorter walks."),
        Good::Stone => ("Walls, towers and the Keep.", "Quarried from bare rock. Quarrymen share their calling with those who mine iron and gold."),
        Good::Iron => ("Smiths beat it into arms.", "Two iron and two wood make two arms at a Smithy."),
        Good::Gold => ("Pays soldiers.", "From tax, ore, khans, demesnes and the market. The dearest companies cost most of it."),
        Good::Grain => ("Reaped from farms.", "Eaten raw it feeds one. Milled and baked, the same grain feeds two."),
        Good::Flour => ("Ground at the Mill.", "On its way from Mill to Bakery. Build them close: carrying is walking."),
        Good::Food => ("Feeds the town and raises men.", "Bread, meat and fish. Companies far from a store draw on it too."),
        Good::Arms => ("Mail and blades for heavy companies.", "Sergeants, crossbows, knights and mamluks need arms. Lighter men do not."),
        Good::Pitch => ("Burns.", "Fills pitch trenches and the pots of naffatun. Drawn from seeps."),
    }
}

/// Where a company comes from. A place is remembered where a number is not.
pub fn company_name(kind: CompanyKind, number: u16) -> String {
    const CRUSADER: [&str; 24] = [
        "Tyre", "Nablus", "Jaffa", "Kerak", "Sidon", "Ibelin", "Tortosa", "Beirut", "Hebron", "Caesarea", "Ramla",
        "Arsuf", "Toron", "Ascalon", "Gibelet", "Banyas", "Safed", "Tripoli", "Beaufort", "Acre", "Bethlehem",
        "Haifa", "Nazareth", "Montreal",
    ];
    const AYYUBID: [&str; 24] = [
        "Hama", "Damascus", "Homs", "Aleppo", "Bosra", "Mosul", "Harran", "Baalbek", "Edessa", "Raqqa", "Sinjar",
        "Qalyub", "Amid", "Mardin", "Bilbeis", "Fustat", "Shayzar", "Manbij", "Palmyra", "Aswan", "Damietta", "Azaz",
        "Tikrit", "Erbil",
    ];
    let label = company_def(kind).label;
    if matches!(company_def(kind).role, Role::Engine | Role::Hull) {
        return format!("{label} {}", roman(number.max(1)));
    }
    let i = usize::from(number.saturating_sub(1));
    let homes = if company_def(kind).side == Some(Faction::Crusader) { &CRUSADER } else { &AYYUBID };
    let home = homes[i % homes.len()];
    match i / homes.len() {
        0 => format!("{label} of {home}"),
        again => format!("{label} of {home} {}", roman(again as u16 + 1)),
    }
}

/// The home alone, where the badge already tells the kind.
pub fn company_short(kind: CompanyKind, number: u16) -> String {
    let full = company_name(kind, number);
    full.split_once(" of ").map_or(full.clone(), |(_, home)| home.into())
}

pub fn roman(n: u16) -> String {
    let mut n = n;
    let mut out = String::new();
    for (v, s) in [(100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

pub fn company_icon(k: CompanyKind) -> Icon {
    match k {
        CompanyKind::Levy => Icon::Levy,
        CompanyKind::Sergeants => Icon::Sergeants,
        CompanyKind::Crossbows => Icon::Crossbows,
        CompanyKind::Knights => Icon::Knights,
        CompanyKind::Turcopoles => Icon::Turcopoles,
        CompanyKind::SpearGuard => Icon::SpearGuard,
        CompanyKind::Archers => Icon::Archers,
        CompanyKind::Turkmens => Icon::Turkmens,
        CompanyKind::Mamluks => Icon::Mamluks,
        CompanyKind::Naffatun => Icon::Naffatun,
        CompanyKind::Ram => Icon::Ram,
        CompanyKind::Mangonel => Icon::Mangonel,
        CompanyKind::Barge => Icon::Barge,
        CompanyKind::Galley => Icon::Galley,
        CompanyKind::RoundShip => Icon::RoundShip,
        CompanyKind::FireGalley => Icon::FireGalley,
    }
}

/// What it is for, and how it is beaten.
pub fn company_line(k: CompanyKind) -> (&'static str, &'static str) {
    match k {
        CompanyKind::Levy => ("Settlers with spears, in eight seconds.", "Every man is a worker taken from his place. The fields wait and the dead do not come back."),
        CompanyKind::Sergeants => ("The line. Mail, shields, patience.", "Hold them against horse. Beat them from the flank or with crossbows."),
        CompanyKind::Crossbows => ("Slow, and goes through mail.", "Keep them behind a line or on a wall. Horse that reaches them ends them."),
        CompanyKind::Knights => ("One decisive charge.", "The first blow lands three times over. Braced spears break it, and so does a second try too soon."),
        CompanyKind::Turcopoles => ("Light horse with bows. Your eyes.", "They see far and flee well. They cannot stand in a line."),
        CompanyKind::SpearGuard => ("Cheap spears that stop horse.", "Hold before the charge lands. Archers wear them down."),
        CompanyKind::Archers => ("A great many arrows.", "Best at men without mail. They need somebody in front of them."),
        CompanyKind::Turkmens => ("Shoot, ride, shoot again.", "Feign flight and turn on whoever follows. Never let them be pinned."),
        CompanyKind::Mamluks => ("Heavy horse that stays in the fight.", "A lighter charge than knights, and no hurry afterward. Dear to lose."),
        CompanyKind::Naffatun => ("Throws fire at engines and gates.", "It must come very close. Fire shakes men and lights dry grass."),
        CompanyKind::Ram => ("Opens gates.", "Its hides turn arrows. Men with axes stop it, and so does a ditch."),
        CompanyKind::Mangonel => ("Breaks walls and nerve from afar.", "Slow and nearly helpless. Leave a company with it."),
        CompanyKind::Barge => ("Carries two companies over water.", "It cannot fight. What it carries drowns with it."),
        CompanyKind::Galley => ("Oars, bows and a ram.", "Send it at a ship to ram and board her. Soldiers aboard decide the boarding. Off a beach it shoots what stands there."),
        CompanyKind::RoundShip => ("A castle that sails. Carries three companies.", "Hard to board and slow to turn. Fire is what it fears."),
        CompanyKind::FireGalley => ("Throws fire over ships and quays.", "Burns timber fast and a harbour with it. Few hands aboard, so never let it be boarded."),
    }
}

pub fn building_line(k: BuildingKind) -> (&'static str, &'static str) {
    match k {
        BuildingKind::Keep => ("Your seat. If it falls, 400 Cause falls with it, and whoever takes it wins 200.", "Raise it twice for a higher company cap and a council each time."),
        BuildingKind::House => ("Room for six settlers.", "A house served by a well, a bakery, a shrine and a market is content. Roads carry service further."),
        BuildingKind::Store => ("Goods are banked here. Supply starts here.", "Put it beside the work. Holds 300 more of each good, and burns with its share."),
        BuildingKind::Market => ("Trade one good for another.", "Caravans from your khans unload here. Lifts the mood of houses it reaches."),
        BuildingKind::Shrine => ("Lifts the mood of houses it reaches.", "Gives one company a preacher, who steadies its nerve and its neighbours'."),
        BuildingKind::Farm => ("Grows grain on fertile ground.", "Better soil gives a bigger crop. More hands ripen it sooner. A ripe field left uncut is lost."),
        BuildingKind::Mill => ("Turns grain into flour.", "Half of the chain that doubles your bread. Place it between farm and bakery."),
        BuildingKind::Bakery => ("Bakes flour into bread, two for one.", "Also lifts the mood of houses it reaches."),
        BuildingKind::Fishery => ("Three boats row out to the schools and bring home fish.", "Each boat wants a hand. The nearer the school, the more trips a day. Enemy ships drive boats home."),
        BuildingKind::Smithy => ("Beats iron and wood into arms.", "The difference between a levy and an army. Keep it behind a wall."),
        BuildingKind::PitchWorks => ("Boils pitch from a seep.", "For pitch trenches and naffatun."),
        BuildingKind::Barracks => ("Raises companies on foot.", "Townsmen enlist, one for every four men who march out."),
        BuildingKind::Stable => ("Raises companies on horse.", "Fast, dear and decisive."),
        BuildingKind::Workshop => ("Builds rams and mangonels.", "Nothing else opens a stone wall quickly."),
        BuildingKind::Harbour => ("Launches ships, mends them, and is a store.", "Needs the open sea beside it. Enemy warships close by shut it until yours drive them off."),
        BuildingKind::Camp => ("A store, water and shelter in the field.", "The only thing you may build far from home. Holds two companies. It is what your enemy will raid."),
        BuildingKind::Road => ("Carriers and companies move a third faster.", "Bakery, shrine and market reach further along it."),
        BuildingKind::Palisade => ("A quick line of stakes.", "Stops horse and buys time. Any foot with axes goes through, and it burns."),
        BuildingKind::Wall => ("Stone, with a walkway for missile troops.", "Every tile has its own strength, so three thick must be breached three times."),
        BuildingKind::Stair => ("The way up onto a wall.", "Whoever stands at its foot may use it, friend or not."),
        BuildingKind::Tower => ("Height, range and sight. Holds one company.", "Missile troops on it shoot three tiles further."),
        BuildingKind::GreatTower => ("The strongest piece of a castle.", "Holds two companies or carries an engine."),
        BuildingKind::Gatehouse => ("Opens for you and your allies.", "Auto shuts it when an enemy comes near. Enemies on top of it open it."),
        BuildingKind::Ditch => ("Stops engines and slows men.", "Joined to fresh water it floods, and then nothing crosses."),
        BuildingKind::PitchTrench => ("Hidden until a fire arrow lights it.", "Burns for 20 seconds. Mud and rain spoil it."),
        BuildingKind::Well => ("Clean water. Lifts the mood of houses it reaches, and soldiers near it drink.", "Cheap and small. Set it among the houses, or by the gate where your army waits."),
        BuildingKind::GreatWork => ("Raised in three stages, each of which wins Cause. Finished, it drains every enemy.", "Everybody sees it rise, whatever the fog. If it falls, the Cause it won is lost with it."),
        BuildingKind::Orchard => ("Fruit from ground too poor for wheat. Nobody need tend it.", "Young trees take their time. After that they bear every two and a half minutes, and want hands only at the picking."),
        BuildingKind::Noria => ("Waters every field and orchard within 11 tiles.", "They ripen two fifths sooner. It stands beside a river or a lake, and burns."),
        BuildingKind::Postern => ("A hidden door in the field with a lookout. A passage runs from it to your Keep.", "Send a company in the Keep to it and they come out behind the enemy. Send one from outside and it goes home unseen. An enemy finds it only by walking onto it."),
        BuildingKind::Stakes => ("Breaks a charge.", "Hidden in tall grass. Men on foot walk through slowly."),
    }
}

/// The device for a kind without a painted render.
/// How far a piece has been raised.
pub fn level(k: BuildingKind, level: u8) -> &'static str {
    let n = usize::from(level.clamp(1, 3)) - 1;
    match k {
        BuildingKind::Keep => ["First", "Second", "Third"][n],
        BuildingKind::GreatWork => ["First stage", "Second stage", "Finished"][n],
        BuildingKind::House => ["One storey", "Two storeys", ""][n],
        BuildingKind::Barracks => ["Drill yard", "Hall of arms", ""][n],
        BuildingKind::Store | BuildingKind::Smithy => ["Small", "Large", ""][n],
        _ => ["Low", "High", ""][n],
    }
}

/// What raising it to this level is called, and what it brings.
pub fn raise(k: BuildingKind, to: u8) -> (&'static str, String) {
    use saladin_sim::labour::{beds, room_in};
    match k {
        BuildingKind::Keep => ("Raise the Keep", "Two more companies, and a council that lasts the whole match.".into()),
        BuildingKind::GreatWork => {
            let cause = saladin_sim::structures::GREAT_CAUSE[usize::from(to.clamp(1, 3)) - 1] / 10;
            let name = if to == 3 { "Finish it" } else { "Raise the next stage" };
            // Taken every two seconds, and told in whole points.
            let drain = saladin_sim::cause::DRAIN_GREAT * 3;
            let more = if to == 3 { format!(" Every enemy then loses {drain} Cause a minute.") } else { String::new() };
            (name, format!("Wins {cause} Cause while it stands, and lifts the mood by {}.{more}", saladin_sim::mood::PRIDE))
        }
        BuildingKind::House => ("Add a storey", format!("Beds for {} more.", beds(k, to) - beds(k, to - 1))),
        BuildingKind::Store => ("Enlarge it", format!("Room for {} more of every good.", room_in(k, to) - room_in(k, to - 1))),
        BuildingKind::Smithy => ("Enlarge it", "Mail for every new company, which bears a fifth more.".into()),
        BuildingKind::Barracks => {
            ("Raise a hall of arms", format!("You lead one more company. {} such halls count.", saladin_sim::companies::CAP_HALLS))
        }
        BuildingKind::Wall => ("Raise this stretch", "No ladder reaches the top. Three quarters stronger, all along to the next gate or tower.".into()),
        _ => ("Raise it higher", "Higher, and three quarters stronger.".into()),
    }
}

/// One line of what a place is worth: its sign, the number, the words, and
/// whether that is good.
pub struct Worth {
    pub icon: Icon,
    pub figure: String,
    pub words: String,
    pub tone: i32,
}

pub fn worth(effects: &[Effect], faction: Faction) -> Vec<Worth> {
    let name = |k: BuildingKind| building_name(k, faction);
    let mut out = Vec::new();
    let reach = |pick: fn(&Effect) -> Option<BuildingKind>| effects.iter().filter_map(pick).map(name).collect::<Vec<_>>().join(", ");
    let near = reach(|e| if let Effect::Served(k) = e { Some(*k) } else { None });
    let far = reach(|e| if let Effect::Unserved(k) = e { Some(*k) } else { None });
    if !near.is_empty() {
        out.push(Worth { icon: Icon::Mood, figure: "In reach".into(), words: near, tone: 1 });
    }
    if !far.is_empty() {
        out.push(Worth { icon: Icon::MoodLow, figure: "Too far".into(), words: far, tone: -1 });
    }
    for e in effects {
        let (icon, figure, words) = match *e {
            Effect::Served(_) | Effect::Unserved(_) => continue,
            Effect::Harvest { good: g, crop, pct } => {
                (if g == Good::Food { Icon::Food } else { Icon::Grain }, format!("{:+}%", pct - 100), format!("soil: {crop} {} a harvest", good(g).to_lowercase()))
            }
            Effect::Watered => (Icon::Well, format!("+{}%", saladin_sim::farming::WATERED), "growth, a water wheel reaches it".into()),
            Effect::Waters(0) => (Icon::Well, "None".into(), "no field or orchard near enough to water".into()),
            Effect::Waters(n) => (Icon::Well, n.to_string(), format!("{} watered: +{}% growth", if n == 1 { "plot" } else { "plots" }, saladin_sim::farming::WATERED)),
            Effect::Wind(pct) if pct > 0 => (Icon::Fast, format!("{pct:+}%"), "pace, open to the wind".into()),
            Effect::Wind(pct) => (Icon::Fast, format!("{pct:+}%"), "pace, sheltered from the wind".into()),
            Effect::Yard(pct) => (Icon::Link, format!("{pct:+}%"), "pace, one yard with a store".into()),
            Effect::Carry { tiles, seconds } => (Icon::Clock, format!("{seconds} s"), format!("a load, the store {} off", count(tiles, "tile", "tiles"))),
            Effect::Deposits { good: g, count: n, pct } => {
                let what = match g {
                    Good::Wood => "trees near".to_string(),
                    _ => format!("{} {} near", good(g).to_lowercase(), if n == 1 { "deposit" } else { "deposits" }),
                };
                (good_icon(g), n.to_string(), if pct > 0 { format!("{what}, {pct:+}% a load") } else { what })
            }
            Effect::Schools { count: 0, .. } => (Icon::Food, "None".into(), "no school in reach: the boats would lie idle".into()),
            Effect::Schools { count: n, food } => (Icon::Food, format!("{food} a minute"), format!("from {}", if n == 1 { "1 school".into() } else { format!("{n} schools") })),
            Effect::Serves(n) => (Icon::Mood, n.to_string(), format!("more {} served", if n == 1 { "home" } else { "homes" })),
            Effect::Fouls(n) => (Icon::MoodLow, n.to_string(), format!("{} under its smoke", if n == 1 { "home" } else { "homes" })),
            Effect::Tinder(n) => (Icon::Fire, "Dry".into(), format!("fire leaps between this and {n} more")),
            Effect::Fouled(k) => (Icon::MoodLow, "Smoke".into(), format!("from the {}", name(k))),
        };
        out.push(Worth { icon, figure, words, tone: e.tone() });
    }
    out
}

pub fn building_icon(k: BuildingKind) -> Icon {
    match k {
        BuildingKind::Well => Icon::Well,
        BuildingKind::Postern => Icon::Postern,
        BuildingKind::GreatWork => Icon::Crown,
        BuildingKind::Road => Icon::Road,
        BuildingKind::Ditch => Icon::Ditch,
        BuildingKind::PitchTrench => Icon::PitchTrench,
        BuildingKind::Keep => Icon::Seat,
        _ => Icon::House,
    }
}

/// By `Dish`.
pub const DISHES: [&str; saladin_sim::mood::DISHES] = ["bread", "fish", "game", "fruit"];

pub fn building_name(k: BuildingKind, f: Faction) -> &'static str {
    match (k, f) {
        (BuildingKind::Shrine, Faction::Ayyubid) => "Mosque",
        (BuildingKind::Shrine, Faction::Crusader) => "Chapel",
        (BuildingKind::GreatWork, f) => saladin_sim::structures::great_name(f),
        _ => structure_def(k).label,
    }
}

pub fn task(t: Task) -> (Icon, &'static str) {
    match t {
        Task::Hold => (Icon::Hold, "Holding"),
        Task::March => (Icon::March, "Marching"),
        Task::Advance => (Icon::Advance, "Advancing"),
        Task::Attack => (Icon::Attack, "Attacking"),
        Task::Patrol => (Icon::Patrol, "On patrol"),
        Task::Guard => (Icon::Guard, "Guarding"),
        Task::Occupy => (Icon::Occupy, "Taking position"),
        Task::Fill => (Icon::Fill, "Filling the ditch"),
        Task::Withdraw => (Icon::Withdraw, "Withdrawing"),
    }
}

pub fn drill(d: Drill) -> Option<(Icon, &'static str)> {
    match d {
        Drill::None => None,
        Drill::Brace => Some((Icon::Brace, "Braced")),
        Drill::Charge => Some((Icon::Charge, "Charging")),
        Drill::Feign => Some((Icon::Feign, "Feigning flight")),
    }
}

pub fn shape(s: Shape) -> (Icon, &'static str, &'static str) {
    match s {
        Shape::Line => (Icon::Line, "Line", "Full front and full volume of fire."),
        Shape::Column => (Icon::Column, "Column", "Marches 15% faster. Struck in column, nerve suffers half as much again."),
        Shape::Wedge => (Icon::Wedge, "Wedge", "A charge cuts two ranks deep. Archers shoot half as well."),
        Shape::Square => (Icon::Square, "Square", "No flank and no rear. Half the pace and half the arrows."),
    }
}

pub fn trait_(t: Trait) -> (Icon, &'static str, &'static str) {
    match t {
        Trait::Steady => (Icon::Steady, "Steady", "A friend's flight shocks it half as much."),
        Trait::HardRiders => (Icon::HardRiders, "Hard riders", "Ready to charge again five seconds sooner."),
        Trait::Frugal => (Icon::Frugal, "Frugal", "Draws a quarter less from your stores."),
    }
}

pub fn site(k: SiteKind) -> (Icon, &'static str, &'static str) {
    match k {
        SiteKind::City => (Icon::City, "The Holy City", "Whoever holds it drains the Cause of every enemy."),
        SiteKind::Village => (Icon::Village, "Village", "Gives one grant: food and gold, a larger army, or the favour of the faithful."),
        SiteKind::Well => (Icon::Well, "Well", "Water and supply for 20 tiles around. In green country it also watches as far. Held by an enemy, it gives you nothing."),
        SiteKind::Khan => (Icon::Khan, "Khan", "Sends a caravan of 60 gold to your market every 90 seconds."),
    }
}

pub fn grant(g: Grant) -> (Icon, &'static str, &'static str) {
    match g {
        Grant::Demesne => (Icon::Demesne, "Demesne", "60 food and 15 gold a minute."),
        Grant::Fief => (Icon::Fief, "Fief", "One more company. Horse raised here costs a quarter less."),
        Grant::Endowment => (Icon::Endowment, "Endowment", "The City drains you 15% less. Companies resting here mend twice as fast."),
    }
}

pub fn crossing(k: GateKind) -> &'static str {
    match k {
        GateKind::Gap => "Gap",
        GateKind::Pass => "Pass",
        GateKind::HighPass => "High pass",
        GateKind::WaterGap => "Gorge",
        GateKind::Ford => "Ford",
        GateKind::Bridge => "Bridge",
        GateKind::Ramp => "Ascent",
        GateKind::Strait => "Strait",
    }
}

pub fn calling(c: Calling) -> (Icon, &'static str, &'static str) {
    match c {
        Calling::Farming => (Icon::Farming, "Farming", "Fields, herds and boats"),
        Calling::Wood => (Icon::Woodcutting, "Woodcutting", "Timber for the store"),
        Calling::Rock => (Icon::Quarrying, "Quarrying", "Stone, iron and gold"),
        Calling::Craft => (Icon::Crafting, "Crafts", "Mill, bakery, smithy, pitch"),
        Calling::Building => (Icon::Building, "Building", "Raise and mend"),
    }
}

pub fn ration(r: Ration) -> (&'static str, i32) {
    match r {
        Ration::None => ("None", -30),
        Ration::Half => ("Half", -10),
        Ration::Full => ("Full", 0),
        Ration::Double => ("Double", 15),
    }
}

pub fn tax(t: Tax) -> (&'static str, i32) {
    match t {
        Tax::None => ("None", 10),
        Tax::Light => ("Light", 0),
        Tax::Fair => ("Fair", -10),
        Tax::Heavy => ("Heavy", -25),
    }
}

pub fn gate(g: GateStance) -> (Icon, &'static str, &'static str) {
    match g {
        GateStance::Auto => (Icon::Gate, "Auto", "Opens for friends, shuts when an enemy is near."),
        GateStance::Open => (Icon::GateOpen, "Open", "Stays open, whoever comes."),
        GateStance::Shut => (Icon::GateShut, "Shut", "Nobody passes."),
    }
}

pub fn moment(m: Moment) -> (&'static str, &'static str) {
    match m {
        Moment::KeepTwo => ("The second Keep", "Your household has grown. How will it be ordered?"),
        Moment::HolyCity => ("The Holy City", "Your banner is known in the City. What will you make of it?"),
        Moment::KeepThree => ("The third Keep", "Masters of a craft offer their service. Which will you take?"),
    }
}

/// The two ways a council may go. They are for good.
pub fn choice(m: Moment, f: Faction, c: Choice) -> (Icon, &'static str, &'static str) {
    use Choice::{First, Second};
    use Faction::{Ayyubid, Crusader};
    match (m, f, c) {
        (Moment::KeepTwo, Crusader, First) => (Icon::Relic, "Military Order", "Sergeants and Knights stand far longer. Each costs 20 more gold."),
        (Moment::KeepTwo, Crusader, Second) => (Icon::Ship, "Italian Compact", "Caravans carry half as much again. Harbours raise Crossbowmen."),
        (Moment::KeepTwo, Ayyubid, First) => (Icon::Mamluks, "Askar of Egypt", "Mamluks are raised at the Keep as well, 20 seconds sooner."),
        (Moment::KeepTwo, Ayyubid, Second) => (Icon::Turkmens, "Turkmen Clans", "Turkmen horse costs no gold and feeds itself in the field."),
        (Moment::HolyCity, Crusader, First) => (Icon::Endowment, "Pilgrim Road", "Endowments also give 20 gold a minute."),
        (Moment::HolyCity, Crusader, Second) => (Icon::Relic, "True Cross", "Your commander steadies men 20 tiles around. His capture costs twice the Cause."),
        (Moment::HolyCity, Ayyubid, First) => (Icon::Council, "Diwan", "Grants change at once, and a village may hold two."),
        (Moment::HolyCity, Ayyubid, Second) => (Icon::Horn, "The Preaching", "Levies stand firmer, and go home unharmed when they shatter."),
        (Moment::KeepThree, Crusader, First) => (Icon::Castle, "Concentric Walls", "Towers and Camps are half as strong again."),
        (Moment::KeepThree, Crusader, Second) => (Icon::Mangonel, "Great Engines", "Mangonels throw two tiles further."),
        (Moment::KeepThree, Ayyubid, First) => (Icon::Quarrying, "Sappers", "Foot beside a wall for 40 seconds bring down three tiles of it."),
        (Moment::KeepThree, Ayyubid, Second) => (Icon::Naffatun, "Fire Masters", "Naffatun throw two tiles further and burn gates."),
    }
}

pub fn call(c: Call) -> (Icon, &'static str, &'static str) {
    match c {
        Call::Fleet => (Icon::Ship, "Fleet from Pisa", "Crossbowmen and Knights land in 60 seconds, at a Harbour if you hold one."),
        Call::Loan => (Icon::Coin, "Templar loan", "300 gold now. 390 is taken back over four minutes."),
        Call::Masons => (Icon::Hammer, "Masons", "Every building mends. Walls and Camps gain 30% for five minutes."),
        Call::Vow => (Icon::Heart, "The vow", "All nerve is restored. For 90 seconds no flight shakes its neighbours."),
        Call::Pilgrims => (Icon::People, "Pilgrims", "Ten settlers arrive, with 300 food."),
        Call::Emirs => (Icon::Turkmens, "Emirs of the Jazira", "Three companies of Turkmen horse ride for you, for five minutes."),
        Call::WaterTrain => (Icon::Thirst, "Water train", "Nobody of yours thirsts for four minutes."),
        Call::Guides => (Icon::Eye, "Desert guides", "Enemy caravans, camps and commander are shown for three minutes."),
        Call::Fidais => (Icon::Skull, "Fida'is", "The enemy commander is taken in 60 seconds, unless two companies guard him. He is warned."),
        Call::Alms => (Icon::Gift, "Alms", "Your next four companies cost no gold."),
    }
}

pub fn persona(p: Persona) -> (&'static str, &'static str) {
    match p {
        Persona::Raider => ("Raider", "Takes caravans and burns barns. Rarely stands."),
        Persona::Besieger => ("Besieger", "Comes late, with engines, and does not leave."),
        Persona::Steward => ("Steward", "Builds well, feeds his men and waits for your mistake."),
        Persona::Zealot => ("Zealot", "Goes for the City, whatever it costs."),
    }
}

pub fn lord_name(f: Faction, p: Persona) -> &'static str {
    match (f, p) {
        (Faction::Crusader, Persona::Raider) => "Reynald",
        (Faction::Crusader, Persona::Besieger) => "Conrad",
        (Faction::Crusader, Persona::Steward) => "Raymond",
        (Faction::Crusader, Persona::Zealot) => "Gerard",
        (Faction::Ayyubid, Persona::Raider) => "Taqi al-Din",
        (Faction::Ayyubid, Persona::Besieger) => "Al-Adil",
        (Faction::Ayyubid, Persona::Steward) => "Al-Afdal",
        (Faction::Ayyubid, Persona::Zealot) => "Gokbori",
    }
}

pub fn difficulty(d: Difficulty) -> (&'static str, &'static str) {
    match d {
        Difficulty::Easy => ("Squire", "Plans two steps ahead and gives you time after a battle."),
        Difficulty::Normal => ("Knight", "Plans four steps ahead and runs two operations at once."),
        Difficulty::Hard => ("Marshal", "Plans eight steps ahead and never rests. It has no more goods or sight than you."),
    }
}

pub fn theatre(t: Theatre) -> (&'static str, &'static str) {
    match t {
        Theatre::Outremer => ("Outremer", "A narrow coast, a ridge behind it, and dry country beyond the rift. Water decides."),
        Theatre::Orontes => ("Orontes", "A broad river valley with few crossings. Hold the fords."),
        Theatre::Taurus => ("Taurus", "High country cut by gorges. Whoever sits in the pass chooses the battle."),
        Theatre::Isles => ("Isles", "Rich islands and open water. Nothing is won without barges."),
    }
}

pub fn goal(g: Goal) -> (Icon, &'static str) {
    match g {
        Goal::Settle => (Icon::House, "Growing the town"),
        Goal::Fortify => (Icon::Castle, "Building walls"),
        Goal::Learn => (Icon::Eye, "Scouting"),
        Goal::Claim => (Icon::Rally, "Claiming ground"),
        Goal::Raid => (Icon::Caravan, "Raiding"),
        Goal::Meet => (Icon::Attack, "Seeking battle"),
        Goal::Besiege => (Icon::Ram, "Laying siege"),
        Goal::Relieve => (Icon::Horn, "Riding to relieve"),
        Goal::Recover => (Icon::Refill, "Recovering"),
    }
}

pub fn step_name(s: Step) -> &'static str {
    match s {
        Step::Scout { .. } => "The scouting",
        Step::Muster { .. } => "The muster",
        Step::Move { .. } => "The march",
        Step::Pitch { .. } => "Pitching camp",
        Step::Feint { .. } => "The feint",
        Step::Turn { .. } => "The ride round their flank",
        Step::Lurk { .. } => "The ambush",
        Step::Strike { .. } => "The attack",
        Step::Drink { .. } => "The halt at the water",
        Step::Breach { .. } => "The breach",
        Step::Storm { .. } => "The storm",
        Step::Hold { .. } => "Holding ground",
        Step::Raise { .. } => "Raising men",
        Step::Draw { .. } => "The wall",
        Step::Offer { .. } => "The offer of terms",
        Step::Withdraw => "The withdrawal",
    }
}

pub fn signal(k: SignalKind) -> (Icon, String) {
    match k {
        SignalKind::Attack => (Icon::SignalAttack, "Attack here".into()),
        SignalKind::Help => (Icon::SignalHelp, "Help here".into()),
        SignalKind::Look => (Icon::SignalLook, "Look here".into()),
        SignalKind::Need(g) => (good_icon(g), format!("We need {}", good(g).to_lowercase())),
    }
}

pub fn terms(t: Terms) -> &'static str {
    match t {
        Terms::None => "No terms offered",
        Terms::Offered { .. } => "Terms offered",
        Terms::Accepted => "Terms accepted",
        Terms::Refused { .. } => "Terms refused",
    }
}

pub fn clock(tick: u64) -> String {
    let secs = tick / saladin_protocol::TICKS_PER_SECOND;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// "1 man", "3 men".
pub fn count(n: i32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// What lies in the ground: its good, its name and what to know of it.
pub fn deposit(kind: NodeKind) -> (Good, &'static str, &'static str) {
    match kind {
        NodeKind::Timber => (Good::Wood, "Timber", "Cut once and gone."),
        NodeKind::Stone => (Good::Stone, "Bare rock", "A quarry holds for a long while."),
        NodeKind::Iron => (Good::Iron, "Iron vein", "Smithies turn it into arms."),
        NodeKind::Gold => (Good::Gold, "Gold", "Worth a wall of its own."),
        NodeKind::Herd => (Good::Food, "A herd", "Early meat, soon eaten."),
        NodeKind::Fish => (Good::Food, "A school of fish", "Boats of a Fishery within 16 tiles come here to cast."),
        NodeKind::Pitch => (Good::Pitch, "A pitch seep", "Build a Pitch works beside it."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_company_of_a_long_war_has_a_name_of_its_own() {
        for kind in [CompanyKind::Sergeants, CompanyKind::Turkmens, CompanyKind::Ram] {
            let mut names: Vec<String> = (1..=80).map(|n| company_name(kind, n)).collect();
            names.sort();
            names.dedup();
            assert_eq!(names.len(), 80, "{kind:?}");
        }
        assert_eq!(roman(49), "XLIX");
        assert_eq!(company_short(CompanyKind::Sergeants, 2), "Nablus");
    }

    #[test]
    fn every_word_is_in_the_fonts() {
        let mut all = String::new();
        for &k in BuildingKind::ALL {
            let (a, b) = building_line(k);
            all += &format!("{a}{b}{}", building_name(k, Faction::Ayyubid));
        }
        for &k in CompanyKind::ALL {
            let (a, b) = company_line(k);
            all += &format!("{a}{b}{}{}", company_name(k, 3), company_name(k, 30));
        }
        for &c in Call::ALL {
            let (_, a, b) = call(c);
            all += &format!("{a}{b}");
        }
        for &m in Moment::ALL {
            for &f in Faction::ALL {
                for &c in Choice::ALL {
                    let (_, a, b) = choice(m, f, c);
                    all += &format!("{a}{b}");
                }
            }
        }
        for &t in Theatre::ALL {
            all += theatre(t).1;
        }
        assert!(all.is_ascii(), "{:?}", all.chars().find(|c| !c.is_ascii()));
    }
}
