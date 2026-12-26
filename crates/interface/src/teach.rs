//! A first match that guides without stopping anybody. Each lesson waits for
//! the thing itself to be done, in any order, and points at where it is done.

use crate::action::{Drawer, UiAction};
use crate::art::Icon;
use crate::el::{El, Motion, col, el, icon, prose, row, spacer, text};
use crate::facts::army::ArmyFacts;
use crate::facts::town::TownFacts;
use crate::facts::war::WarFacts;
use crate::facts::{Gather, Me};
use crate::keys::Binding;
use crate::layout::Canvas;
use crate::mount::{Mark, mount};
use crate::state::{Cue, Nav, Preferences};
use crate::theme::{self, Type, space};
use bevy::prelude::*;
use saladin_bridge::{CameraView, Screen, Selection};
use saladin_sim::{BuildingKind, SiteKind, Task};

struct Lesson {
    name: &'static str,
    icon: Icon,
    title: &'static str,
    /// What to do, with `{key}` where the key belongs.
    ask: &'static str,
    /// Why one would.
    why: &'static str,
    key: Option<Binding>,
    mark: Option<&'static str>,
    done: fn(&Seen) -> bool,
}

struct Seen<'a> {
    town: &'a TownFacts,
    army: &'a ArmyFacts,
    war: &'a WarFacts,
    nav: &'a Nav,
    picked: &'a Selection,
    me: u64,
    looked: bool,
}

fn has(s: &Seen, k: BuildingKind) -> bool {
    s.town.has(k) || s.town.rising.get(k as usize).is_some_and(|&n| n > 0)
}

const LESSONS: &[Lesson] = &[
    Lesson {
        name: "look",
        icon: Icon::Eye,
        title: "Look about you",
        ask: "Push the pointer to an edge of the screen, or hold W A S D. The wheel brings you closer.",
        why: "This is your seat. The banners at the top are the sides of this war.",
        key: None,
        mark: Some("map"),
        done: |s| s.looked,
    },
    Lesson {
        name: "house",
        icon: Icon::House,
        title: "Give people a reason to come",
        ask: "Press {key} and choose a House. Turn it with R, then set it near the Keep.",
        why: "Settlers walk in by themselves while there is a free bed and the town is content.",
        key: Some(Binding::Build),
        mark: Some("build"),
        done: |s| has(s, BuildingKind::House),
    },
    Lesson {
        name: "farm",
        icon: Icon::Grain,
        title: "Bread before banners",
        ask: "Build a Farm on the greenest ground you see. The reach shown around it is how far hands will walk.",
        why: "Food raises soldiers and feeds them far from home. Richer soil gives a bigger crop.",
        key: Some(Binding::Build),
        mark: Some("build"),
        done: |s| has(s, BuildingKind::Farm),
    },
    Lesson {
        name: "company",
        icon: Icon::Sergeants,
        title: "Your first company",
        ask: "Click its card below, or draw a box around the men.",
        why: "They answer as one man. The two bars on the card are their number and their nerve.",
        key: None,
        mark: Some("cards"),
        done: |s| !s.picked.companies.is_empty(),
    },
    Lesson {
        name: "march",
        icon: Icon::March,
        title: "Send them out",
        ask: "Click the ground with the right button. Hold it and drag to draw the line they will form.",
        why: "They march there and fight only if they must. Advance, on {key}, fights whatever shows itself.",
        key: Some(Binding::Verb(saladin_bridge::Verb::Advance)),
        mark: None,
        done: |s| s.army.companies.iter().any(|c| c.task != Task::Hold),
    },
    Lesson {
        name: "village",
        icon: Icon::Village,
        title: "Claim a village",
        ask: "Lead the company to the nearest village and stand beside it for 20 seconds.",
        why: "Land pays: food and gold, a larger army, or the favour of the faithful. You choose which.",
        key: None,
        mark: Some("map"),
        done: |s| s.war.sites.iter().any(|v| v.owner == s.me && v.kind == SiteKind::Village),
    },
    Lesson {
        name: "labour",
        icon: Icon::Hammer,
        title: "Who does what",
        ask: "Open the town with {key}. Slide the shares, and see who waits and why.",
        why: "Nobody needs to be sent by hand. You decide how many, and they find the work.",
        key: Some(Binding::Town),
        mark: Some("town"),
        done: |s| s.nav.drawer == Some(Drawer::Town),
    },
    Lesson {
        name: "barracks",
        icon: Icon::Standard,
        title: "A second company",
        ask: "Build a Barracks and raise men there.",
        why: "Every four soldiers take one man from the town. Raise what the enemy cannot answer.",
        key: Some(Binding::Build),
        mark: Some("build"),
        done: |s| s.army.companies.len() > 1,
    },
    Lesson {
        name: "cause",
        icon: Icon::City,
        title: "What the war is about",
        ask: "Look at the bars at the top. Point at yours to see what drains it.",
        why: "From minute 8, whoever holds the City drains the Cause of every enemy. At nothing, a host dissolves.",
        key: None,
        mark: Some("cause"),
        done: |s| s.war.seconds > 480,
    },
];

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Lessons {
    now: Option<usize>,
    /// Passed over in this match.
    skipped: Vec<&'static str>,
    first_look: Option<Vec2>,
}

impl Lessons {
    pub fn skip(&mut self) {
        if let Some(i) = self.now {
            self.skipped.push(LESSONS[i].name);
        }
    }

    pub fn mark(&self) -> Option<&'static str> {
        self.now.and_then(|i| LESSONS[i].mark)
    }

    /// Show this lesson, whatever has been done.
    pub fn show(&mut self, name: &str) {
        self.now = LESSONS.iter().position(|l| l.name == name);
    }
}

fn teach(
    (town, army, war): (Res<TownFacts>, Res<ArmyFacts>, Res<WarFacts>),
    (nav, picked): (Res<Nav>, Res<Selection>),
    me: Res<Me>,
    view: Res<CameraView>,
    mut prefs: ResMut<Preferences>,
    mut lessons: ResMut<Lessons>,
    mut cues: MessageWriter<Cue>,
) {
    if !prefs.lessons || me.watching || me.fallen || war.over {
        if lessons.now.is_some() {
            lessons.now = None;
        }
        return;
    }
    let first = *lessons.bypass_change_detection().first_look.get_or_insert(view.center);
    let seen = Seen {
        town: &town,
        army: &army,
        war: &war,
        nav: &nav,
        picked: &picked,
        me: me.id,
        looked: view.center.distance(first) > 12.,
    };
    if let Some(l) = lessons.now.map(|i| &LESSONS[i])
        && (l.done)(&seen)
        && !prefs.learned.iter().any(|n| n == l.name)
    {
        prefs.learned.push(l.name.into());
        cues.write(Cue::Tidings);
    }
    let next = LESSONS
        .iter()
        .position(|l| !prefs.learned.iter().any(|n| n == l.name) && !lessons.skipped.contains(&l.name) && !(l.done)(&seen));
    if lessons.now != next {
        lessons.now = next;
    }
}

fn view(
    lessons: Res<Lessons>,
    prefs: Res<Preferences>,
    me: Res<Me>,
    canvas: Res<Canvas>,
    nav: Res<Nav>,
    screen: Res<State<Screen>>,
) -> Option<El> {
    let i = lessons.now?;
    if *screen.get() != Screen::Playing || nav.overlay.is_some() || nav.atlas || nav.drawer.is_some() {
        return None;
    }
    let l = &LESSONS[i];
    let key = l.key.map(|b| prefs.keys.name(b)).unwrap_or_default();
    let fill = |s: &str| s.replace("{key}", &key);
    Some(
        col(space::SMALL)
            .key(i as u64)
            .surface(crate::art::Surface::vellum(&me.livery))
            .shadow(20.)
            .solid()
            .w(332.)
            .pad(22., 18.)
            .pin(Some(canvas.margin() + 14.), Some(228.), None, None)
            .motion(Motion::Slide(Vec2::new(-40., 0.)))
            .kid(
                row(space::SMALL)
                    .kid(icon(l.icon, 30.).tint(theme::RUBRIC))
                    .kid(prose(l.title, Type::Heading).px(20.).tint(theme::RUBRIC)),
            )
            .kid(prose(fill(l.ask), Type::Body).tint(theme::SCRIPT))
            .kid(prose(fill(l.why), Type::Voice).px(17.5).tint(theme::SCRIPT_DIM))
            .kid(
                row(space::SMALL)
                    .kid(row(5.).kids((0..LESSONS.len()).map(|k| {
                        el().size(7., 7.).round(3.5).fill(if k <= i { theme::RUBRIC } else { theme::SCRIPT_DIM.with_alpha(0.35) })
                    })))
                    .kid(spacer())
                    .kid(word("Not now", UiAction::SkipLesson))
                    .kid(word("End lessons", UiAction::EndLessons)),
            ),
    )
}

fn word(words: &str, act: UiAction) -> El {
    row(0.)
        .pad(7., 3.)
        .round(3.)
        .hover_fill(theme::RUBRIC.with_alpha(0.15))
        .act(act)
        .kid(text(words, Type::Strong).px(15.5).tint(theme::SCRIPT))
}

/// A frame of light around the thing the lesson speaks of.
#[derive(Component)]
struct Halo;

fn hang_halo(mut commands: Commands, stage: Res<crate::mount::Stage>) {
    let Some(root) = stage.root else { return };
    commands.spawn((
        Halo,
        ChildOf(root),
        bevy::picking::Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(px(3)),
            border_radius: BorderRadius::all(px(8)),
            display: Display::None,
            ..default()
        },
        // Over the panels it points at, and under whatever covers those.
        ZIndex(30),
        BorderColor::all(theme::BRASS_LIGHT),
    ));
}

fn point(
    lessons: Res<Lessons>,
    marks: Query<(&Mark, &ComputedNode, &UiGlobalTransform), Without<Halo>>,
    time: Res<Time<Real>>,
    prefs: Res<Preferences>,
    mut halo: Single<(&mut Node, &mut BorderColor), With<Halo>>,
) {
    let want = lessons.mark().and_then(|m| marks.iter().find(|(k, ..)| k.0 == m));
    let (node, colour) = &mut *halo;
    let mut next = (**node).clone();
    let Some((_, target, at)) = want else {
        next.display = Display::None;
        node.set_if_neq(next);
        return;
    };
    let to = target.inverse_scale_factor();
    let (size, centre) = (target.size() * to + 10., at.translation * to);
    next.display = Display::Flex;
    (next.left, next.top) = (px((centre.x - size.x / 2.).round()), px((centre.y - size.y / 2.).round()));
    (next.width, next.height) = (px(size.x.round()), px(size.y.round()));
    node.set_if_neq(next);
    let a = if prefs.motion { 0.55 + 0.45 * (time.elapsed_secs() * 3.2).sin() } else { 1. };
    colour.set_if_neq(BorderColor::all(theme::BRASS_LIGHT.with_alpha(a)));
}

struct Slot;

fn forget(mut lessons: ResMut<Lessons>) {
    *lessons = Lessons::default();
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Lessons>()
        .add_systems(PostStartup, hang_halo)
        .add_systems(OnEnter(Screen::Loading), forget)
        .add_systems(OnExit(Screen::Playing), forget)
        .add_systems(Update, teach.after(Gather).before(crate::Draw).run_if(in_state(Screen::Playing)))
        .add_systems(
            Update,
            view.pipe(mount::<Slot>)
                .run_if(resource_changed::<Lessons>.or_else(resource_changed::<Nav>).or_else(resource_changed::<Canvas>).or_else(state_changed::<Screen>))
                .in_set(crate::Draw),
        )
        .add_systems(Update, point.after(crate::Draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lessons_are_short_and_every_key_has_a_name() {
        let names: std::collections::HashSet<_> = LESSONS.iter().map(|l| l.name).collect();
        assert_eq!(names.len(), LESSONS.len());
        for l in LESSONS {
            assert!(l.ask.len() < 130 && l.why.len() < 130, "{}", l.name);
            assert_eq!(l.key.is_some(), l.ask.contains("{key}") || l.why.contains("{key}") || l.mark == Some("build"), "{}", l.name);
            assert!(l.ask.is_ascii() && l.why.is_ascii());
        }
    }
}
