//! What a newcomer has to know, written from the tables the match itself uses.

use saladin_interface::words;
use saladin_sim::companies::Role;
use saladin_sim::structures::{Need, Pen};
use saladin_sim::{BuildingKind, CompanyKind, Faction, Goods, Good, company_def, structure_def};
use std::fmt::Write;

use crate::orders::name;

pub const TOPICS: &str = "start, buildings, companies, economy, war, orders";

pub fn price(goods: &Goods) -> String {
    let list: Vec<String> = Good::ALL.iter().filter(|g| goods.get(**g) > 0).map(|g| format!("{} {}", goods.get(*g), name(*g))).collect();
    if list.is_empty() { "nothing".into() } else { list.join(" + ") }
}

pub fn topic(said: &str, side: Faction) -> Result<String, String> {
    Ok(match said.trim().to_ascii_lowercase().as_str() {
        "" | "start" => START.into(),
        "buildings" => buildings(side),
        "companies" => companies(side),
        "economy" => ECONOMY.into(),
        "war" => WAR.into(),
        "orders" => ORDERS.into(),
        _ => return Err(format!("There is no page \"{said}\". Pages: {TOPICS}.")),
    })
}

const START: &str = "\
# Saladin, for a new lord
A realm of the Crusades: a keep, a town that works by itself, and an army led by companies.

You lose when your Cause runs out or your keep falls. You win when no enemy is left. Cause starts at 1000 and falls
when enemies hold the City, when your men die, and when a rival finishes a great work. Whoever takes a Keep, by storm or on
terms, wins 200 Cause and a third of its lord's stores; knocking it down wins nothing.

Each turn: read the state, send a few orders, let 10 to 40 seconds pass. Orders are answered one by one, and a refusal
says what to do instead. Settlers find their own work; you choose what is built and how many work at what.

An opening that holds:
1. At once: two farms, a house and a store. Leave `near` out and the mason finds a good lot: a store goes where timber
   and stone are close. Settlers cut and quarry by themselves.
2. Labour about 4 farming, 4 wood, 2 rock, 1 craft, 3 building.
3. A mill and a bakery once farms are ripe: bread feeds more than grain.
4. A barracks by minute 3 to 4 and two companies of foot. Keep raising: an undefended town is raided.
5. Houses before beds run out. No beds, no newcomers.
6. A market as soon as wood or stone piles up. Gold is short all through a match, and most men cost gold: sell what you
   have in plenty.
7. Villages near you by minute 6: walk a company in and hold. Each gives goods without end.
8. The City has a garrison, and its gates open to claims at minute 8. Whoever holds it wears all others down.
9. Behind on Cause? Stand before the Keep of whoever has the City with at least 3 strength, and more than he has there.
   After 30 seconds he is besieged: he loses 30 a minute and the City drains nobody. The same can be done to you: keep walls and men.
10. Raise the keep: it lifts the cap on your host.

You may keep to the war and hand the rest to deputies with `delegate`: town, muster, battle and watch (the defence of home), each by itself.
Pages: start, buildings, companies, economy, war, orders.
";

const ECONOMY: &str = "\
# The town
- Settlers come by themselves while mood is over 50 and beds are free. They leave when it falls under 25.
- Mood: rations and light taxes lift it, and so do a well, a bakery, a shrine and a market within nine tiles of
  the houses, further along a road. Smoke from smithies and pitch works lowers it.
- Farms want fertile ground. A field grows, ripens and is cut; more hands bring it on sooner. Grain goes to the mill, flour
  to the bakery, and out comes food.
- An orchard grows on ground too poor for wheat, needs nobody until its fruit is ripe, and gives food at once. The first
  fruit takes longest. A noria (water wheel) beside a river or lake makes every farm and orchard within 11 tiles grow 40%
  faster; a second one over the same fields adds nothing.
- A fishery sends out three boats, one hand to each. They row to schools within 16 tiles, so build it as near to the
  schools as the shore allows; the placement tells how much food a minute to expect. A school fished down to two fifths
  is left alone until it has bred again. Enemy ships drive the boats home.
- A varied table lifts the mood: bread, fish, game and fruit, 4 for every kind after the first that came in lately.
- Goods are carried on backs. A store beside the timber and a road to it are worth more than more hands.
- Wood, stone and iron near home run out. Look for the next deposit before that.
- \"Held up\" in the state names what stands still and why. Mend that first.
- Gold comes from tax, from selling at a market, and from gold ore. Prices move against whoever trades much at once.
- Companies beyond the strength your keep leads want pay in gold every minute, and go home without it.
- Raising and refilling take settlers out of the town. Beds alone bring nobody: keep the mood at 50 or more.
";

const WAR: &str = "\
# War
- Companies have nerve. Losses, flank blows and thirst wear it down; under 20 they run. Pull them out before.
- Spears that `brace` stop horse. Horse rides down bowmen. Bowmen beat slow foot in the open. Charge home from the side.
- Far from a store of your own a host eats your food and tires; build a camp or a store on the way. In dry country keep
  near wells and rivers: thirst breaks an army before the enemy does.
- Near a store, `refill` fills up companies out of your settlers.
- Walls stop men, not stones. Foot climbs low walls with ladders (`enter` the wall) and goes down
  inside by them. Men who `enter` an enemy gatehouse from the wall open it to all the rest. Rams and mangonels break gates and
  towers. Pitch trenches burn.
- Surround an enemy place and after a while you may offer it terms: it falls without a storm.
- Men on walls and in towers shoot further and are hard to hit. `enter` puts them there.
- Fight near what you can supply, together, and against half of him.
";

const ORDERS: &str = r#"# Orders
Give `turn` a list. A place is [x, y], an id, a name from the state, or "home". Companies are one id, a list of ids, or
"all", "foot", "missile", "horse", "engines", "ships".
{"do":"build","what":"farm","count":2}
{"do":"build","what":"barracks","near":[120,88]}
{"do":"line","what":"palisade","corners":[[110,80],[110,96],[126,96]]}
{"do":"raise","what":"spear_guard","count":2}
{"do":"trade","sell":"wood","buy":"gold","amount":100}
{"do":"go","who":"all","to":"City","how":"advance"}
{"do":"go","who":[4410,4522],"to":[150,120],"how":"withdraw"}
{"do":"attack","who":"horse","target":5120}
{"do":"enter","who":4410,"building":2051}
{"do":"labour","farming":4,"wood":3,"rock":2,"craft":2,"building":3}
{"do":"policy","ration":"full","tax":"light"}
{"do":"delegate","town":true}
{"do":"say","text":"Leave my village alone."}
"#;

fn buildings(side: Faction) -> String {
    let mut out = String::from("# Buildings\nname: price; what for\n");
    for &kind in BuildingKind::ALL {
        let def = structure_def(kind);
        if kind == BuildingKind::Keep {
            continue;
        }
        let needs = match def.needs {
            Need::Nothing => String::new(),
            Need::Fertile => "; fertile ground".into(),
            Need::Rooted => "; ground with some soil".into(),
            Need::Shore => "; beside water".into(),
            Need::Stream => "; beside a river or a lake".into(),
            Need::SeaBerth => "; beside the open sea".into(),
            Need::Near(node) => format!("; near {}", name(node)),
        };
        let after = def.requires.map_or(String::new(), |r| format!("; after a {}", name(r)));
        let makes = def.recipe.as_ref().map_or(String::new(), |r| {
            format!("; {} into {} {} every {} s", price(&r.takes), r.gives.1, name(r.gives.0), r.secs.to_num::<i32>())
        });
        let raises: Vec<String> =
            def.raises.iter().filter(|k| company_def(**k).side.is_none_or(|s| s == side)).map(name).collect();
        let raises = if raises.is_empty() { String::new() } else { format!("; raises {}", raises.join(", ")) };
        let line = if def.pen == Pen::Line { " (drawn with `line`, price a tile)" } else { "" };
        let _ = writeln!(
            out,
            "- {}{line}: {}; {}{makes}{raises}{needs}{after}",
            name(kind),
            price(&def.price),
            words::building_line(kind).0.trim_end_matches('.'),
        );
    }
    out
}

fn companies(side: Faction) -> String {
    let mut out = String::from("# Companies you can raise\n");
    for &kind in CompanyKind::ALL {
        let def = company_def(kind);
        if def.side.is_some_and(|s| s != side) {
            continue;
        }
        let from = BuildingKind::ALL.iter().find(|b| structure_def(**b).raises.contains(&kind)).map_or("levy".into(), name);
        let role = match def.role {
            Role::Foot => "foot",
            Role::Missile => "bows",
            Role::Horse => "horse",
            Role::Engine => "engine",
            Role::Hull => "ship",
        };
        let _ = writeln!(
            out,
            "- {} ({role}, from {from}): {} men, {}, {} s, weighs {:.1}; {}",
            name(kind),
            def.men,
            price(&def.price),
            def.raise_secs.to_num::<i32>(),
            def.weight.to_num::<f64>(),
            words::company_line(kind).0,
        );
    }
    out
}
