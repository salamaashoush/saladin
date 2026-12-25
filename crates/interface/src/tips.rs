//! Tips beside whatever the pointer rests on or the keyboard holds. They come
//! after a moment, and say more to whoever stays.

use crate::art::Surface;
use crate::el::{El, Tip, col, el, icon, prose, row, spacer, text};
use crate::facts::Me;
use crate::kit;
use crate::layout::Canvas;
use crate::mount::{Tipped, mount};
use crate::state::{Lent, Preferences};
use crate::theme::{self, Type, space};
use bevy::input_focus::{InputFocus, InputFocusVisible};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerId;
use bevy::prelude::*;

/// Held this much longer, a tip tells the rest.
const DEEPER: f32 = 1.1;
const WIDTH: f32 = 352.;

#[derive(Clone, Debug, PartialEq)]
struct Shown {
    tip: Tip,
    /// What it is about, in units of the design.
    about: Rect,
    deep: bool,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Tips {
    over: Option<Entity>,
    since: f32,
    shown: Option<Shown>,
    /// It was up when the interface was lent out, and stands as it was.
    kept: bool,
}

impl Tips {
    /// What is said now, and whether all of it is.
    pub fn says(&self) -> Option<(&Tip, bool)> {
        self.shown.as_ref().map(|s| (&s.tip, s.deep))
    }
}

#[derive(bevy::ecs::system::SystemParam)]
struct Pointed<'w, 's> {
    hover: Res<'w, HoverMap>,
    focus: Res<'w, InputFocus>,
    visible: Res<'w, InputFocusVisible>,
    tipped: Query<'w, 's, (&'static Tipped, &'static ComputedNode, &'static UiGlobalTransform)>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Pointed<'_, '_> {
    fn over(&self) -> Option<Entity> {
        let up = |e: Entity| std::iter::once(e).chain(self.parents.iter_ancestors(e)).find(|a| self.tipped.contains(*a));
        if self.visible.0
            && let Some(e) = self.focus.get()
        {
            return up(e);
        }
        let under = self.hover.get(&PointerId::Mouse)?;
        let (top, _) = under.iter().min_by(|a, b| a.1.depth.total_cmp(&b.1.depth))?;
        up(*top)
    }
}

fn watch(pointed: Pointed, keys: Res<ButtonInput<KeyCode>>, time: Res<Time<Real>>, prefs: Res<Preferences>, lent: Res<Lent>, mut tips: ResMut<Tips>) {
    let now = time.elapsed_secs();
    let over = pointed.over();
    if lent.0 && tips.kept && over.is_none() {
        return;
    }
    if over != tips.over {
        // Going from one to its neighbour does not begin the wait anew.
        let warm = tips.shown.is_some() && over.is_some();
        tips.since = if warm { now - prefs.tip_delay } else { now };
        tips.over = over;
        tips.shown = None;
        tips.kept = !lent.0;
    }
    let Some(e) = over else { return };
    let waited = now - tips.since;
    if waited < prefs.tip_delay {
        return;
    }
    let Ok((tip, node, at)) = pointed.tipped.get(e) else { return };
    let deep = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]) || prefs.hold_tips && waited > prefs.tip_delay + DEEPER;
    let to = node.inverse_scale_factor();
    let about = Rect::from_center_size(at.translation * to, node.size() * to);
    let shown = Some(Shown { tip: (*tip.0).clone(), about, deep });
    if tips.shown != shown {
        tips.shown = shown;
    }
}

pub fn draw(l: &theme::Livery, t: &Tip, deep: bool) -> El {
    let head = row(space::BASE)
        .kid(prose(&t.title, Type::Heading).tint(theme::PEARL))
        .kid(spacer())
        .when(!t.keys.is_empty(), |e| e.kid(kit::cap(&t.keys)));
    col(6.)
        .surface(Surface::panel(l))
        .pad(15., 12.)
        .shadow(22.)
        .node(|n| n.max_width = px(WIDTH))
        .kid(head)
        .when(!t.price.is_empty(), |e| {
            e.kid(row(space::BASE).kids(t.price.iter().map(|&(i, n, short)| {
                row(space::TIGHT).kid(icon(i, 22.)).kid(text(n.to_string(), Type::Strong).tint(if short { theme::BAD } else { theme::PEARL }))
            })))
        })
        .when(!t.body.is_empty(), |e| e.kid(prose(&t.body, Type::Body)))
        .when(!t.fault.is_empty(), |e| e.kid(prose(&t.fault, Type::Strong).tint(theme::WARN)))
        .when(!t.deep.is_empty() && deep, |e| {
            e.kid(el().h(1.).fill(theme::BRASS.with_alpha(0.3))).kid(prose(&t.deep, Type::Voice).px(17.5).tint(theme::PEARL_DIM))
        })
        .when(!t.deep.is_empty() && !deep, |e| {
            // Three grains that promise more.
            e.kid(row(4.).kids((0..3).map(|_| el().size(4., 4.).round(2.).fill(theme::BRASS.with_alpha(0.8)))))
        })
}

fn view(tips: Res<Tips>, canvas: Res<Canvas>, me: Res<Me>) -> Option<El> {
    let s = tips.shown.as_ref()?;
    let (w, h) = (canvas.size.x, canvas.size.y);
    let at = s.about.center();
    let gap = 10.;
    let (mut left, mut right, mut top, mut bottom) = (None, None, None, None);
    if at.x < w * 0.5 {
        left = Some((s.about.min.x).max(gap));
    } else {
        right = Some((w - s.about.max.x).max(gap));
    }
    if at.y < h * 0.5 {
        top = Some(s.about.max.y + gap);
    } else {
        bottom = Some(h - s.about.min.y + gap);
    }
    // Something as tall as the screen leaves room only beside itself.
    if s.about.height() > h * 0.6 {
        (top, bottom) = (Some(h * 0.3), None);
        (left, right) = if at.x < w * 0.5 { (Some(s.about.max.x + gap), None) } else { (None, Some(w - s.about.min.x + gap)) };
    }
    Some(draw(&me.livery, &s.tip, s.deep).pin(left, top, right, bottom).z(100).mark(TIP))
}

/// What the note beside the pointer is marked with.
pub const TIP: &str = "tip";

pub(crate) struct Slot;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Tips>()
        .add_systems(Update, (watch, view.pipe(mount::<Slot>).run_if(resource_changed::<Tips>)).chain().in_set(crate::Draw));
}
