//! The bench as elements: outlines and marks over the picture, a bar that says
//! what the hands do, and the panel that tells.
//!
//! What is laid out by the picture's own pixels is brought to the units of the
//! design here and nowhere else.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use saladin_interface::Draw;
use saladin_interface::action::{Bench as Ask, Field, UiAction};
use saladin_interface::art::{Icon, Surface};
use saladin_interface::el::{El, Tip, col, el, icon, prose, row, rule, spacer, text};
use saladin_interface::facts::Me;
use saladin_interface::interact::mark::GLASS;
use saladin_interface::keys::Binding;
use saladin_interface::kit;
use saladin_interface::layout::Canvas;
use saladin_interface::mount::mount;
use saladin_interface::state::{Forms, Preferences};
use saladin_interface::theme::{self, Livery, Type, space};

use super::hand::{WISHES, frame_of, worth_sending};
use super::sheet::{Section, plain};
use super::{Bench, Inspector, Mark};
use crate::inspector::report::ink::letter;
use crate::inspector::report::{Reports, Sent, Standing};

/// Over every panel of the game, and under the tips.
const OVER: i32 = 90;
const EDGE: f32 = 8.;
const WIDE: f32 = 430.;
const NOTE_LIMIT: usize = 4000;
/// How thick a mark is drawn, in units of the design.
const INK: f32 = 3.;
/// A frame smaller than this is widened to it, or nobody would see it.
const LEAST: f32 = 14.;
const MEANT: Color = theme::WATER;
const PICKED: Color = theme::BRASS_LIGHT;
const MARKED: Color = theme::BAD;

fn ask(ask: Ask) -> UiAction {
    UiAction::Bench(ask)
}

#[derive(SystemParam)]
struct Seen<'w> {
    inspector: Res<'w, Inspector>,
    bench: Res<'w, Bench>,
    reports: Res<'w, Reports>,
    forms: Res<'w, Forms>,
    canvas: Res<'w, Canvas>,
    me: Res<'w, Me>,
    prefs: Res<'w, Preferences>,
    time: Res<'w, Time<Real>>,
}

impl Seen<'_> {
    /// Width of the panel, as far as the screen has room for it.
    fn wide(&self) -> f32 {
        WIDE.min(self.canvas.size.x * 0.36)
    }

    /// Large type on a small screen: the lists make room for each other.
    fn crowded(&self) -> bool {
        self.canvas.size.y < 800.
    }

    /// The things the player still wants to see of what he sent.
    fn kept(&self) -> impl DoubleEndedIterator<Item = (usize, &Sent)> {
        self.reports.0.iter().enumerate().filter(|(_, report)| !self.bench.put_away.contains(&report.id))
    }
}

/// A frame of the picture in units of the design, large enough to see and
/// inside the screen.
fn placed(frame: Rect, canvas: &Canvas) -> Option<Rect> {
    if frame.size() == Vec2::ZERO && frame.min == Vec2::ZERO {
        return None;
    }
    let frame = Rect { min: frame.min / canvas.scale, max: frame.max / canvas.scale };
    let frame = Rect::from_center_size(frame.center(), frame.size().max(Vec2::splat(LEAST)));
    let seen = frame.intersect(Rect::from_corners(Vec2::ONE, canvas.size - Vec2::ONE));
    (!seen.is_empty()).then_some(seen)
}

/// Tints what is meant, unless that would tint half the picture.
fn washed(frame: Rect, canvas: &Canvas, colour: Color) -> Color {
    let share = frame.size().element_product() / canvas.size.element_product();
    if share < 0.08 { colour.with_alpha(0.1) } else { Color::NONE }
}

fn outline(frame: Rect, thick: f32, colour: Color) -> El {
    let halo = el().cover().edge(1., theme::NIGHT.with_alpha(0.75)).round(2.);
    el().size(frame.width(), frame.height())
        .pin(Some(frame.min.x), Some(frame.min.y), None, None)
        .round(3.)
        .edge(thick, colour)
        .kid(halo)
}

/// Words at a frame, on whatever side has room for them.
fn label(frame: Rect, canvas: &Canvas, body: El) -> El {
    const HIGH: f32 = 30.;
    let left = frame.min.x < canvas.size.x * 0.6;
    let (l, r) = if left { (Some(frame.min.x), None) } else { (None, Some((canvas.size.x - frame.max.x).max(2.))) };
    let top = if frame.min.y > HIGH + 4. {
        frame.min.y - HIGH - 4.
    } else if frame.max.y + HIGH + 4. < canvas.size.y {
        frame.max.y + 4.
    } else {
        frame.min.y + 4.
    };
    body.h(HIGH).pad(9., 0.).round(4.).fill(theme::NIGHT.with_alpha(0.9)).pin(l, Some(top), r, None)
}

fn stretch(from: Vec2, to: Vec2) -> El {
    let (long, middle) = (from.distance(to) + INK, (from + to) / 2.);
    el().size(long, INK)
        .pin(Some(middle.x - long / 2.), Some(middle.y - INK / 2.), None, None)
        .round(INK / 2.)
        .fill(MARKED)
        .turn((to - from).to_angle())
}

fn marks(mark: &Mark, canvas: &Canvas) -> El {
    let all = el().cover();
    match mark {
        Mark::Point(at) => {
            let frame = Rect::from_center_size(*at, Vec2::splat(LEAST * canvas.scale));
            all.maybe(placed(frame, canvas).map(|frame| outline(frame, INK, MARKED).round(LEAST)))
        }
        Mark::Box(frame) => all.maybe(placed(*frame, canvas).map(|frame| outline(frame, INK, MARKED))),
        Mark::Line(path) => all.kids(path.windows(2).map(|two| stretch(two[0] / canvas.scale, two[1] / canvas.scale))),
    }
}

fn dye(standing: &Standing) -> Color {
    match standing {
        Standing::Writing => theme::PEARL_FAINT,
        Standing::Sent => theme::WATER,
        Standing::Taken(_) => theme::WARN,
        Standing::Answered(_) => theme::GOOD,
        Standing::Failed(_) => theme::BAD,
    }
}

fn number(n: usize, fill: Color) -> El {
    kit::badge(&n.to_string(), theme::field_of(fill)).rigid()
}

struct Glass;

/// Everything that lies on the picture itself.
fn glass(s: Seen) -> Option<El> {
    if !s.inspector.open {
        return None;
    }
    let canvas = &*s.canvas;
    let picked = s.inspector.picked.iter().enumerate().filter_map(|(n, found)| Some((n, found, placed(found.frame, canvas)?)));
    let outlines = picked.clone().map(|(_, _, frame)| outline(frame, 2., PICKED));
    let numbers = picked.map(|(n, _, frame)| number(n + 1, theme::BRASS).pin(Some(frame.min.x.max(2.)), Some(frame.min.y.max(2.)), None, None));
    let under = s.inspector.meant().filter(|_| s.bench.stroke.as_ref().is_none_or(|stroke| !stroke.wide));
    let meant = under.and_then(|found| Some((found, placed(found.frame, canvas)?)));
    let stroke = s.bench.stroke.as_ref().filter(|stroke| stroke.wide).and_then(|stroke| {
        let (from, to) = (*stroke.path.first()?, *stroke.path.last()?);
        Some(if s.bench.pen { Mark::Line(stroke.path.clone()) } else { Mark::Box(Rect::from_corners(from, to)) })
    });
    let letters = s.inspector.marks.iter().enumerate().filter_map(|(n, mark)| {
        let frame = placed(frame_of(mark), canvas)?;
        let left = (frame.max.x - 10.).min(canvas.size.x - 24.);
        Some(kit::badge(&letter(n), theme::field_of(MARKED)).rigid().pin(Some(left), Some((frame.min.y - 10.).max(2.)), None, None))
    });
    let pins = s.bench.pins.iter().filter_map(|(n, at)| {
        let report = s.reports.0.get(*n)?;
        let at = *at / canvas.scale;
        let inside = Rect::from_corners(Vec2::ZERO, canvas.size).contains(at);
        inside.then(|| {
            row(4.)
                .key(*n as u64)
                .h(26.)
                .pad(6., 0.)
                .round(13.)
                .fill(theme::NIGHT.with_alpha(0.9))
                .edge(1.5, dye(&report.standing))
                .pin(Some(at.x - 13.), Some(at.y - 32.), None, None)
                .act(ask(Ask::Report(report.id.clone())))
                .tip(Tip::new(plain(&report.title), standing(&report.standing).0))
                .kid(icon(Icon::Pin, 15.).tint(dye(&report.standing)))
                .kid(text((n + 1).to_string(), Type::Strong).px(15.))
        })
    });
    Some(
        el().cover()
            .solid()
            .clip()
            .mark(GLASS)
            .z(OVER)
            .kid(el().cover().key(0).kids(outlines))
            .kid(el().cover().key(1).kids(s.inspector.marks.iter().map(|m| marks(m, canvas))).maybe(stroke.map(|m| marks(&m, canvas))))
            .kid(el().cover().key(2).maybe(meant.map(|(_, frame)| outline(frame, 1.5, MEANT).fill(washed(frame, canvas, MEANT)))))
            .kid(el().cover().key(3).kids(numbers).kids(letters).kids(pins))
            .kid(el().cover().key(4).maybe(meant.map(|(found, frame)| {
                let deep = (s.inspector.under.len() > 1).then(|| format!("{} of {}", s.inspector.deep + 1, s.inspector.under.len()));
                let body = row(space::SMALL)
                    .kid(text(plain(&found.name), Type::Strong).px(16.))
                    .maybe(deep.map(|deep| text(deep, Type::Small).tint(MEANT)));
                label(frame, canvas, body)
            }))),
    )
}

struct Bar;

/// What the hands do now, along the top.
fn bar(s: Seen) -> Option<El> {
    let recording = s.bench.recording.map(|until| (until - s.time.elapsed_secs_f64()).max(0.).ceil() as u32);
    let key = s.prefs.keys.name(Binding::Inspect);
    let slim = |body: El| {
        body.h(38.).pad(12., 0.).round(5.).solid().fill(theme::NIGHT.with_alpha(0.97)).edge(1., theme::BRASS.with_alpha(0.5)).align(AlignItems::Center)
    };
    let hung = |body: El| row(0.).justify(JustifyContent::Center).mark("inspector bar").z(OVER + 1).kid(body);
    if let Some(left) = recording {
        let body = row(space::SMALL)
            .kid(el().size(11., 11.).round(5.5).rigid().fill(theme::BAD))
            .kid(text(format!("Recording, {left} s left"), Type::Strong))
            .kid(kit::cap(&key))
            .kid(text("ends it", Type::Small));
        // The game is played meanwhile, so this must not catch a press.
        let mut body = slim(body);
        body.solid = false;
        return Some(hung(body).pin(Some(0.), Some(EDGE), Some(0.), None));
    }
    if !s.inspector.open {
        return None;
    }
    let l = &s.me.livery;
    let hint = |cap: &str, words: &str| row(5.).rigid().kid(kit::cap(cap)).kid(text(words, Type::Small).tint(theme::PEARL));
    if s.bench.aside {
        return Some(hung(slim(row(space::BASE).kid(hint("Tab", "bring the panel back")).kid(hint(&key, "close")))).pin(Some(0.), Some(EDGE), Some(0.), None));
    }
    let room = s.canvas.size.x - s.wide() - EDGE * 3.;
    let pen = s.bench.pen;
    let mut parts = vec![
        hint("Click", "pick"),
        hint("Shift", "add"),
        row(2.)
            .rigid()
            .kid(kit::choice(l, "Box", !pen, ask(Ask::Pen(false))).h(28.).tip(Tip::new("Draw boxes", "Drag over the picture to frame what you mean.")))
            .kid(kit::choice(l, "Pen", pen, ask(Ask::Pen(true))).h(28.).tip(Tip::new("Draw freely", "Drag over the picture to circle it or point at it."))),
        hint("Wheel drag", "turn"),
        hint("F", "go up to it"),
        hint("[ ]", "deeper"),
        hint("Tab", "hide"),
        hint(&key, "close"),
    ];
    if room > 960. {
        parts.push(row(0.).rigid().kid(kit::cap("?")).tip(Tip::new(
            "The camera",
            "Drag with the wheel pressed, or Alt and the left button, to turn about what is under the pointer. With Shift it slides. \
             The wheel goes toward the pointer. F frames what is picked. Number pad: 1 front, 3 side, 7 top, with Ctrl from the other side, \
             4 6 8 2 step round. Home, or closing the bench, goes back to where you stood.",
        )));
        parts.insert(3, hint("Ctrl", "point"));
        parts.insert(4, hint("Ctrl Z", "undo mark"));
        let (tint, words) = if s.bench.stilled { (theme::WATER, "The world stands still") } else { (theme::WARN, "The world goes on") };
        parts.insert(0, text(words, Type::Strong).px(15.5).tint(tint).rigid());
    }
    let side = Some(s.wide() + EDGE * 2.);
    let (left, right) = if s.bench.left { (side, Some(EDGE)) } else { (Some(EDGE), side) };
    Some(hung(slim(row(space::BASE).kids(parts))).pin(left, Some(EDGE), right, None))
}

struct Panel;

fn stack(s: &Seen) -> El {
    let rows = s.inspector.under.iter().enumerate().map(|(n, found)| {
        let on = n == s.inspector.deep;
        let had = s.inspector.picked.iter().any(|picked| picked.subject == found.subject);
        row(6.)
            .h(24.)
            .rigid()
            .pad(7., 0.)
            .round(3.)
            .clip()
            .fill(if on { MEANT.with_alpha(0.2) } else { Color::NONE })
            .hover_fill(theme::PEARL.with_alpha(0.1))
            .act(ask(Ask::Pick(n)))
            .kid(text(plain(&found.name), Type::Body).px(15.5).tint(if on { theme::PEARL } else { theme::PEARL_DIM }))
            .kid(spacer())
            .when(had, |e| e.kid(icon(Icon::Check, 14.).tint(PICKED)))
    });
    let none = s.inspector.under.is_empty();
    col(3.)
        .rigid()
        .kid(kit::section("Under the pointer"))
        .when(none, |e| e.kid(prose("Point at anything in the picture.", Type::Small)))
        .when(!none, |e| e.kid(col(1.).rigid().scrolls().node(|n| n.max_height = px(if s.crowded() { 72. } else { s.canvas.size.y * 0.15 })).kids(rows)))
}

fn section(s: &Seen, l: &Livery, n: usize, section: &Section) -> El {
    // Which sections there are changes with the thing, but not what they are.
    let folded = n > 1 && section.long();
    let open = folded == s.bench.turned.contains(&section.name);
    let head = row(6.)
        .h(25.)
        .rigid()
        .pad(4., 0.)
        .round(3.)
        .hover_fill(theme::PEARL.with_alpha(0.08))
        .act(ask(Ask::Fold(section.name.clone())))
        .kid(icon(if open { Icon::Down } else { Icon::Forward }, 13.).tint(l.accent_light))
        .kid(text(section.name.clone(), Type::Strong).px(15.5).tint(theme::BRASS_LIGHT))
        .kid(spacer())
        .kid(text((section.lines.len() + section.more).to_string(), Type::Small).tint(theme::PEARL_FAINT));
    let lines = section.lines.iter().map(|line| {
        let name = prose(line.name.clone(), Type::Small).split().tint(if line.text.is_empty() { theme::PEARL } else { theme::PEARL_DIM });
        let row_ = row(space::SMALL).rigid().align(AlignItems::FlexStart).margin(8. + 10. * line.depth.min(6) as f32, 0., 4., 0.);
        if line.text.is_empty() {
            return row_.kid(name.grow());
        }
        row_.kid(name.node(|n| (n.width, n.flex_shrink) = (percent(36), 0.))).kid(prose(line.text.clone(), Type::Small).split().tint(theme::PEARL).grow())
    });
    col(1.)
        .key(n as u64)
        .rigid()
        .kid(head)
        .when(open, |e| e.kids(lines))
        .when(open && section.more > 0, |e| e.kid(text(format!("and {} more in the copy", section.more), Type::Small).margin(8., 0., 0., 0.)))
}

fn told(s: &Seen, l: &Livery) -> El {
    let picks = s.inspector.picked.iter().enumerate().map(|(n, found)| {
        let on = n == s.bench.shown;
        row(6.)
            .h(28.)
            .rigid()
            .pad(5., 0.)
            .round(3.)
            .clip()
            .fill(if on { PICKED.with_alpha(0.16) } else { Color::NONE })
            .hover_fill(theme::PEARL.with_alpha(0.1))
            .act(ask(Ask::Tell(n)))
            .act_right(ask(Ask::Drop(n)))
            .kid(number(n + 1, theme::BRASS))
            .kid(el().grow().clip().kid(text(plain(&found.name), Type::Strong).px(16.)))
            .kid(kit::icon_button(l, Icon::Close, 22., ask(Ask::Drop(n)), Tip::new("Let it go", "")))
    });
    let copy = kit::quiet(l, "Copy", ask(Ask::Copy)).h(25.).pad(9., 0.).tip(Tip::new("Copy", "Everything known of it, with what is left out here."));
    let head = kit::section("Picked").kids(s.bench.told.is_some().then_some(copy)).rigid();
    let Some(told) = &s.bench.told else {
        return col(3.).grow_tall().kid(head).kid(prose("Click a thing to pick it. Its state is told here and goes with the report.", Type::Small));
    };
    let findings = told.sheet.findings.iter().map(|finding| {
        row(6.)
            .rigid()
            .align(AlignItems::FlexStart)
            .pad(8., 5.)
            .round(3.)
            .fill(theme::ALARM.with_alpha(0.75))
            .kid(prose(finding.clone(), Type::Small).split().tint(theme::PEARL).grow())
    });
    let body = col(3.)
        .key(s.bench.shown as u64)
        .grow_tall()
        .scrolls()
        .kids(findings)
        .kids(told.sheet.sections.iter().enumerate().map(|(n, of)| section(s, l, n, of)));
    col(4.)
        .grow_tall()
        .kid(head)
        .kid(col(1.).rigid().scrolls().node(|n| n.max_height = px(if s.crowded() { 60. } else { s.canvas.size.y * 0.13 })).kids(picks))
        .kid(body)
}

fn standing(of: &Standing) -> (&'static str, Option<&str>) {
    match of {
        Standing::Writing => ("Writing", None),
        Standing::Sent => ("Sent", None),
        Standing::Taken(words) => ("Taken", Some(words)),
        Standing::Answered(words) => ("Answered", Some(words)),
        Standing::Failed(words) => ("Failed", Some(words)),
    }
}

fn reports(s: &Seen, l: &Livery) -> Option<El> {
    s.kept().next()?;
    let rows = s.kept().rev().map(|(n, report)| {
        let (word, more) = standing(&report.standing);
        let open = s.bench.read.as_ref() == Some(&report.id);
        let head = row(6.)
            .h(26.)
            .rigid()
            .pad(5., 0.)
            .round(3.)
            .hover_fill(theme::PEARL.with_alpha(0.1))
            .act(ask(Ask::Report(report.id.clone())))
            .kid(text((n + 1).to_string(), Type::Strong).px(15.).tint(theme::PEARL_DIM))
            .kid(el().grow().clip().kid(text(plain(&report.title), Type::Body).px(15.5)))
            .kid(el().size(8., 8.).round(4.).rigid().fill(dye(&report.standing)))
            .kid(text(word, Type::Small).tint(dye(&report.standing)).rigid());
        let done = matches!(report.standing, Standing::Answered(_) | Standing::Failed(_));
        col(3.).key(n as u64).rigid().kid(head).when(open, |e| {
            e.kid(
                col(5.)
                    .rigid()
                    .margin(20., 0., 6., 5.)
                    .maybe(more.filter(|more| !more.is_empty()).map(|more| prose(more.lines().map(plain).collect::<Vec<_>>().join("\n"), Type::Small).split().tint(theme::PEARL)))
                    .kid(prose(plain(&report.folder.to_string_lossy()), Type::Small).split().px(14.5).tint(theme::PEARL_FAINT))
                    .when(done, |e| e.kid(row(0.).kid(kit::quiet(l, "Put away", ask(Ask::PutAway(report.id.clone()))).h(28.)))),
            )
        })
    });
    // One that is being read shows its answer and the button under it.
    let most = match (s.crowded(), s.bench.read.is_some()) {
        (true, false) => 60.,
        (true, true) => 150.,
        (false, _) => s.canvas.size.y * 0.2,
    };
    Some(
        col(3.)
            .rigid()
            .kid(kit::section("Reports"))
            .kid(col(1.).rigid().scrolls().node(|n| n.max_height = px(most)).kids(rows)),
    )
}

/// What was just done, for as long as it takes to read.
fn said(s: &Seen) -> Option<El> {
    let (words, _) = s.bench.said.as_ref()?;
    Some(row(6.).rigid().kid(prose(words.clone(), Type::Small).split().tint(theme::GOOD).grow()))
}

fn write(s: &Seen, l: &Livery) -> El {
    let wishes = row(space::TIGHT)
        .rigid()
        .kids(WISHES.iter().enumerate().map(|(n, (wish, name))| kit::choice(l, name, *wish == s.inspector.wish, ask(Ask::Wish(n))).h(30.)));
    let marks = s.inspector.marks.len();
    let worth = worth_sending(&s.inspector) || !s.forms.note.trim().is_empty();
    let frames = Tip::new("Record", "The bench steps back, the world runs, and what you see is kept until you press the key again, or for twelve seconds.");
    col(6.)
        .rigid()
        .kid(rule())
        .kid(row(6.).kid(wishes).kid(spacer()).when(marks > 0, |e| {
            let words = if marks == 1 { "1 mark".into() } else { format!("{marks} marks") };
            e.kid(text(words, Type::Small)).kid(kit::icon_button(l, Icon::Back, 26., ask(Ask::Undo), Tip::new("Take the last mark back", "").keys("Ctrl Z")))
        }))
        .kid(kit::page(l, Field::Note, &s.forms.note, NOTE_LIMIT, "What is wrong, or what should it be?", if s.crowded() { 3 } else { 4 }))
        .maybe(said(s))
        .kid(
            row(space::SMALL)
                .kid(kit::quiet(l, "Record", ask(Ask::Record)).h(36.).tip(frames))
                .kid(spacer())
                .kid(
                    kit::button(l, "Send", ask(Ask::Send))
                        .h(36.)
                        .pad(26., 0.)
                        .shut(!worth)
                        .tip(Tip::new("Send the report", "Pictures, state and the match itself are written to a folder on this computer. Nothing leaves it.").keys("Ctrl Enter")),
                ),
        )
}

fn panel(s: Seen) -> Option<El> {
    if !s.inspector.open || s.bench.aside {
        return None;
    }
    let l = &s.me.livery;
    // Small words are read here, so nothing may show through.
    let mut board = Surface::panel(l).headed(40.);
    board.base = theme::WALNUT_DARK;
    let swap = kit::icon_button(l, if s.bench.left { Icon::Forward } else { Icon::Back }, 28., ask(Ask::Swap), Tip::new("To the other side", "To reach what lies under the panel."));
    let after = row(space::TIGHT).kid(swap).kid(kit::close(l, ask(Ask::Close)));
    let (left, right) = if s.bench.left { (Some(EDGE), None) } else { (None, Some(EDGE)) };
    Some(
        kit::titled(l, "Inspector", Icon::Eye, Some(after))
            .surface(board)
            .w(s.wide())
            .mark("inspector panel")
            .pin(left, Some(EDGE), right, Some(EDGE))
            .z(OVER + 2)
            .kid(stack(&s))
            .kid(told(&s, l))
            .maybe(reports(&s, l))
            .kid(write(&s, l)),
    )
}

/// The bench is there, or was a frame ago.
fn due(inspector: Res<Inspector>, bench: Res<Bench>, mut stood: Local<bool>) -> bool {
    let stands = inspector.open || bench.recording.is_some();
    std::mem::replace(&mut *stood, stands) || stands
}

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (glass.pipe(mount::<Glass>), bar.pipe(mount::<Bar>), panel.pipe(mount::<Panel>)).chain().run_if(due).in_set(Draw),
    );
}
