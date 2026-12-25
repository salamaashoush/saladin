use super::{Common, common_changed};
use crate::action::UiAction;
use crate::art::{Icon, Surface};
use crate::el::{El, Tip, col, el, icon, row, text};
use crate::facts::army::{ArmyFacts, CompanyFact, LordFact, Spirit};
use crate::kit;
use crate::mount::mount;
use crate::theme::{self, Type};
use crate::words;
use bevy::prelude::*;
use saladin_bridge::act::Pick;
use saladin_bridge::{Groups, Selection};

pub fn spirit_colour(s: Spirit) -> Color {
    match s {
        Spirit::Steady => theme::PEARL,
        Spirit::Shaken => theme::BRASS_LIGHT,
        Spirit::Wavering => theme::WARN,
        Spirit::Broken => theme::BAD,
    }
}

fn mark(device: Icon, c: Color) -> El {
    el().centred().size(24., 24.).round(12.).fill(theme::NIGHT.with_alpha(0.86)).edge(1., c.with_alpha(0.75)).kid(icon(device, 17.).tint(c))
}

/// Width of the card of the only company in hand.
const ALONE: f32 = 92.;

fn card(c: &Common, f: &CompanyFact, held: bool, alone: bool, w: f32) -> El {
    let l = &c.me.livery;
    let dye = c.prefs.dyes.of(c.me.seat, crate::theme::Side::Mine);
    let (task_icon, task) = words::task(f.task);
    let state = words::drill(f.drill).unwrap_or((task_icon, task));
    let state = if f.spirit == Spirit::Broken { (Icon::Broken, "Fleeing") } else { state };
    let mut needs = Vec::new();
    if f.dry() {
        needs.push("They are thirsty: no water, no nerve.");
    }
    if f.hungry() {
        needs.push("They are on short rations.");
    }
    if f.owed() {
        needs.push("They have earned an honour.");
    }
    if f.hired {
        needs.push("They serve for gold, and go home when it runs out.");
    }
    let (what, deep) = words::company_line(f.kind);
    let tip = Tip::new(
        f.name(),
        format!(
            "{} of {} men, {}% of their health.\n{}, nerve {}. {}.{}\n{what}",
            f.men,
            f.size,
            f.health,
            f.spirit.word(),
            f.nerve,
            state.1,
            if f.kills > 0 { format!(" {} slain.", f.kills) } else { String::new() }
        ),
    )
    .fault(needs.join(" "))
    .deep(deep)
    .keys(f.group.map(|g| g.to_string()).unwrap_or_default());
    let picture = el()
        .centred()
        .wide()
        .h(if alone { 78. } else { 60. })
        .surface(Surface::shield(l, dye, c.me.seat).lit(held).dimmed(f.spirit == Spirit::Broken))
        .kid(icon(words::company_icon(f.kind), if alone { 52. } else { 41. }).tint(theme::PEARL).margin(0., 0., 0., 6.));
    let part = f.men as f32 / f.size.max(1) as f32;
    let select = |add| UiAction::Select { what: Selection { companies: vec![f.id], ..default() }, add };
    let nerve = spirit_colour(f.spirit);
    let alarms = [
        (f.fighting, Icon::Attack, theme::BAD),
        (f.dry(), Icon::Thirst, theme::WATER),
        (f.hungry(), Icon::Hunger, theme::WARN),
        (f.owed(), Icon::Honour, theme::BRASS_LIGHT),
        (f.hired, Icon::Gold, theme::BRASS_LIGHT),
    ];
    let marks = col(1.)
        .pin(None, Some(-4.), Some(-4.), None)
        .kids(alarms.into_iter().filter(|(on, ..)| *on).take(3).map(|(_, i, t)| mark(i, t)));
    let e = col(3.)
        .key(f.id)
        .w(if alone { ALONE } else { w })
        .rigid()
        .surface(Surface::quiet(l).chosen(held))
        .pad(5., 5.)
        .act(select(false))
        .act_right(select(true))
        .tip(tip)
        .kid(picture)
        .kid(
            row(3.)
                .justify(JustifyContent::Center)
                .kid(text(f.men.to_string(), Type::Figure).px(if alone { 24. } else { 20. }).tint(if part < 0.5 { theme::WARN } else { theme::PEARL }))
                .kid(icon(state.0, if alone { 24. } else { 19. }).tint(theme::PEARL_DIM)),
        )
        .kid(kit::bar(l, None, if alone { 9. } else { 7. }, part, theme::GOOD))
        .kid(kit::bar(l, None, if alone { 9. } else { 7. }, f.nerve as f32 / 100., nerve))
        .kid(marks);
    let e = e.when(f.group.is_some(), |e| {
        e.kid(row(0.).pin(Some(-4.), Some(-6.), None, None).kid(kit::cap(&f.group.unwrap_or(0).to_string())))
    });
    kit::pulse(e, f.spirit == Spirit::Wavering && f.fighting)
}

/// Seconds of captivity left when a ransom is first taken.
const RANSOM_LEFT: i32 = 90;

fn lord_card(c: &Common, f: &LordFact, held: bool, with: Option<&CompanyFact>) -> El {
    let l = &c.me.livery;
    let dye = c.prefs.dyes.of(c.me.seat, crate::theme::Side::Mine);
    let (body, foot) = match f.captive {
        Some(s) => {
            let clock = |s: i32| words::clock(s.max(0) as u64 * saladin_protocol::TICKS_PER_SECOND);
            let ransom = match s - RANSOM_LEFT {
                wait if wait > 0 => format!("In {} he can be bought back for 150 gold.", clock(wait)),
                _ => "He is bought back as soon as you have 150 gold.".into(),
            };
            (format!("Taken captive. {ransom} Without it he is let go in {}.", clock(s)), format!("{s} s"))
        }
        None => match with {
            Some(co) => (format!("Rides with the {}.", co.name()), "riding".into()),
            None => ("Stands alone.".into(), "alone".into()),
        },
    };
    let tip = Tip::new("You, their commander", format!("{body} Health {}%.", f.health))
        .deep("Companies near you hold their nerve and rally sooner. If you are taken, every company feels it and the Cause loses 80. You are back at your seat after 90 seconds for 150 gold, or after 180 for none.");
    col(3.)
        .key(u64::MAX)
        .w(70.)
        .rigid()
        .surface(Surface::quiet(l).chosen(held))
        .pad(5., 5.)
        .act(UiAction::Select { what: Selection { commander: true, ..default() }, add: false })
        .act_right(UiAction::LookAt(f.id))
        .tip(tip)
        .kid(
            el().centred()
                .size(60., 60.)
                .surface(Surface::medallion(l, if f.captive.is_some() { theme::PEARL_FAINT } else { dye }))
                .kid(icon(if f.captive.is_some() { Icon::Captive } else { Icon::Commander }, 38.)),
        )
        .kid(row(0.).justify(JustifyContent::Center).kid(text(foot, Type::Small).px(15.)))
        .kid(kit::bar(l, None, 7., f.health as f32 / 100., if f.health < 40 { theme::BAD } else { theme::GOOD }))
}

fn cards(c: Common, army: Res<ArmyFacts>, picked: Res<Selection>, groups: Res<Groups>) -> Option<El> {
    if !c.clear() || c.me.watching || (army.companies.is_empty() && army.lord.is_none()) {
        return None;
    }
    let l = &c.me.livery;
    let room = c.canvas.span() - super::map::SIDE - super::deck::WIDE - 72. - 78.;
    let n = army.companies.len().max(1) as f32;
    // The one in hand stands out from its fellows.
    let alone = picked.companies.len() == 1;
    let w = if alone && n > 1. { (room - ALONE - 5.) / (n - 1.) } else { room / n } - 5.;
    let w = w.clamp(47., 72.);
    let tabs = (1..=10).map(|g| g % 10).filter(|&g| !groups.0[g].is_empty()).map(|g| {
        let on = !picked.companies.is_empty() && groups.0[g].iter().all(|id| picked.companies.contains(id));
        row(5.)
            .key(g as u64)
            .pad(9., 0.)
            .h(24.)
            .surface(Surface::quiet(l).chosen(on))
            .act(UiAction::Pick(Pick::Group(g as u8)))
            .act_right(UiAction::Pick(Pick::StoreGroup(g as u8)))
            .tip(Tip::new(format!("Group {g}"), words::count(groups.0[g].len() as i32, "company", "companies")).deep("Press the number to select it, twice to go there. Hold Ctrl with the number to store what is selected.").keys(g.to_string()))
            .kid(text(g.to_string(), Type::Strong).px(15.5).tint(theme::BRASS_LIGHT))
            .kid(text(groups.0[g].len().to_string(), Type::Small))
    });
    let strip = row(5.)
        .align(AlignItems::FlexEnd)
        .mark("cards")
        .solid()
        .maybe(army.lord.map(|f| lord_card(&c, &f, picked.commander, army.get(f.with))))
        .kids(army.companies.iter().map(|f| card(&c, f, picked.companies.contains(&f.id), alone && picked.companies.contains(&f.id), w)));
    Some(
        col(8.)
            .align(AlignItems::Center)
            .pin(Some(c.canvas.margin() + super::map::SIDE + 36.), None, Some(c.canvas.margin() + super::deck::WIDE + 30.), Some(12.))
            .kid(row(4.).kids(tabs))
            .kid(strip),
    )
}

struct Slot;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        cards
            .pipe(mount::<Slot>)
            .run_if(
                common_changed
                    .or_else(resource_changed::<ArmyFacts>)
                    .or_else(resource_changed::<Selection>)
                    .or_else(resource_changed::<Groups>),
            )
            .in_set(crate::Draw),
    );
}
