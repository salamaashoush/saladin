//! What a piece of the interface looks like, as plain data. A view is a system
//! that returns one of these; `mount` compares it with what stands on screen
//! and changes only the difference.

use crate::action::UiAction;
use crate::art::{Icon, Surface};
use crate::theme::{self, Type};
use crate::ground::ChartMaterial;
use bevy::prelude::*;
use saladin_bridge::Over;

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    Icon(Icon),
    Image(Handle<Image>),
    Chart(Handle<ChartMaterial>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub text: String,
    pub kind: Type,
    pub px: f32,
    pub colour: Color,
    pub justify: Justify,
    pub wrap: bool,
    /// Words too long for a line, such as paths, go on in the next.
    pub split: bool,
    pub spacing: f32,
    pub shadow: Option<(Vec2, Color)>,
}

/// Said when the pointer rests or the focus stays; `deep` is added when it is
/// held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    pub title: String,
    pub body: String,
    pub deep: String,
    pub keys: String,
    pub price: Vec<(Icon, i32, bool)>,
    /// Said in warning, such as why a button is shut.
    pub fault: String,
}

impl Tip {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Tip {
        Tip { title: title.into(), body: body.into(), ..Tip::default() }
    }

    pub fn deep(mut self, text: impl Into<String>) -> Tip {
        self.deep = text.into();
        self
    }

    pub fn keys(mut self, keys: impl Into<String>) -> Tip {
        self.keys = keys.into();
        self
    }

    pub fn fault(mut self, fault: impl Into<String>) -> Tip {
        self.fault = fault.into();
        self
    }

    pub fn price(mut self, price: Vec<(Icon, i32, bool)>) -> Tip {
        self.price = price;
        self
    }
}

/// How a thing moves when it appears or while it waits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Arrives from this far away.
    Slide(Vec2),
    /// Comes up from this far below, after so many seconds. Its parent clips
    /// it until then.
    Rise(f32, f32),
    /// Swells and settles, over and over, until somebody looks.
    Pulse,
    /// Starts large and settles; anew whenever the number changes.
    Stamp(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    pub value: f32,
    pub range: (f32, f32),
    pub step: f32,
    pub setting: crate::action::Dial,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub field: crate::action::Field,
    pub text: String,
    pub limit: usize,
    /// More than one, and Enter begins the next.
    pub lines: u8,
    pub hint: String,
    pub px: f32,
    pub spacing: f32,
}

/// The line of source that made an element. Two of them never tell elements
/// apart: what is drawn is the same wherever it was written.
#[derive(Clone, Copy, Debug)]
pub struct Built(pub &'static std::panic::Location<'static>);

impl PartialEq for Built {
    fn eq(&self, _: &Built) -> bool {
        true
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct El {
    pub built: Built,
    pub key: Option<u64>,
    pub node: Node,
    pub surface: Option<Surface>,
    pub fill: Color,
    pub hover_fill: Option<Color>,
    pub border: Color,
    pub shadow: f32,
    pub words: Option<Words>,
    pub picture: Option<(Picture, Color)>,
    pub act: Option<UiAction>,
    pub act_right: Option<UiAction>,
    pub shut: bool,
    pub tip: Option<Box<Tip>>,
    pub motion: Option<Motion>,
    pub slide: Option<Slide>,
    pub entry: Option<Entry>,
    /// A name lessons and tests find it by.
    pub mark: Option<&'static str>,
    /// A picture of the ground: a press on it is a place.
    pub locates: bool,
    /// Hangs over this place on the ground.
    pub over: Option<Over>,
    /// Radians it is turned about its middle, clockwise.
    pub turn: f32,
    /// Stops the pointer from reaching the world behind.
    pub solid: bool,
    pub scrolls: bool,
    /// Tab stays inside while this is up.
    pub modal: bool,
    pub first: bool,
    pub z: i32,
    pub kids: Vec<El>,
}

impl Default for El {
    #[track_caller]
    fn default() -> El {
        El {
            built: Built(std::panic::Location::caller()),
            key: None,
            node: Node::default(),
            surface: None,
            fill: Color::NONE,
            hover_fill: None,
            border: Color::NONE,
            shadow: 0.,
            words: None,
            picture: None,
            act: None,
            act_right: None,
            shut: false,
            tip: None,
            motion: None,
            slide: None,
            entry: None,
            mark: None,
            locates: false,
            over: None,
            turn: 0.,
            solid: false,
            scrolls: false,
            modal: false,
            first: false,
            z: 0,
            kids: Vec::new(),
        }
    }
}

#[track_caller]
pub fn el() -> El {
    El::default()
}

#[track_caller]
pub fn row(gap: f32) -> El {
    let mut e = El::default();
    e.node.column_gap = px(gap);
    e.node.align_items = AlignItems::Center;
    e
}

#[track_caller]
pub fn col(gap: f32) -> El {
    let mut e = El::default();
    e.node.flex_direction = FlexDirection::Column;
    e.node.row_gap = px(gap);
    e
}

/// Things laid in rows that wrap.
#[track_caller]
pub fn flow(gap: f32) -> El {
    let mut e = row(gap);
    e.node.flex_wrap = FlexWrap::Wrap;
    e.node.row_gap = px(gap);
    e
}

#[track_caller]
pub fn text(words: impl Into<String>, kind: Type) -> El {
    let colour = match kind {
        Type::Small => theme::PEARL_DIM,
        Type::Heading => theme::BRASS_LIGHT,
        _ => theme::PEARL,
    };
    El {
        words: Some(Words {
            text: words.into(),
            kind,
            px: kind.px(),
            colour,
            justify: Justify::Left,
            wrap: false,
            split: false,
            spacing: if kind == Type::Heading { 0.6 } else { 0. },
            shadow: None,
        }),
        ..El::default()
    }
}

/// Text that breaks into lines.
#[track_caller]
pub fn prose(words: impl Into<String>, kind: Type) -> El {
    // No least width here: the text measure takes it for the width itself.
    let mut e = text(words, kind);
    if let Some(w) = &mut e.words {
        w.wrap = true;
    }
    e
}

#[track_caller]
pub fn icon(icon: Icon, size: f32) -> El {
    let tint = if (icon as u8) <= Icon::Pitch as u8 { Color::WHITE } else { theme::PEARL };
    El { picture: Some((Picture::Icon(icon), tint)), ..El::default() }.size(size, size).rigid()
}

#[track_caller]
pub fn image(image: Handle<Image>, w: f32, h: f32) -> El {
    El { picture: Some((Picture::Image(image), Color::WHITE)), ..El::default() }.size(w, h).rigid()
}

#[track_caller]
pub fn chart(chart: Handle<ChartMaterial>, side: f32) -> El {
    El { picture: Some((Picture::Chart(chart), Color::WHITE)), ..El::default() }.size(side, side).rigid()
}

#[track_caller]
pub fn spacer() -> El {
    el().grow()
}

/// A brass thread between two parts of a panel.
#[track_caller]
pub fn rule() -> El {
    let mut e = el().h(1.).fill(theme::BRASS.with_alpha(0.32));
    e.node.align_self = AlignSelf::Stretch;
    e.rigid()
}

impl El {
    pub fn kids(mut self, kids: impl IntoIterator<Item = El>) -> El {
        self.kids.extend(kids);
        self
    }

    pub fn kid(mut self, kid: El) -> El {
        self.kids.push(kid);
        self
    }

    pub fn maybe(mut self, kid: Option<El>) -> El {
        self.kids.extend(kid);
        self
    }

    pub fn when(self, on: bool, change: impl FnOnce(El) -> El) -> El {
        if on { change(self) } else { self }
    }

    /// What stays the same thing when its neighbours come and go.
    pub fn key(mut self, key: u64) -> El {
        self.key = Some(key);
        self
    }

    pub fn mark(mut self, name: &'static str) -> El {
        self.mark = Some(name);
        self
    }

    pub fn node(mut self, change: impl FnOnce(&mut Node)) -> El {
        change(&mut self.node);
        self
    }

    pub fn w(mut self, v: f32) -> El {
        self.node.width = px(v);
        self
    }

    pub fn h(mut self, v: f32) -> El {
        self.node.height = px(v);
        self
    }

    pub fn size(self, w: f32, h: f32) -> El {
        self.w(w).h(h)
    }

    pub fn wide(mut self) -> El {
        self.node.width = percent(100);
        self
    }

    pub fn tall(mut self) -> El {
        self.node.height = percent(100);
        self
    }

    pub fn min_w(mut self, v: f32) -> El {
        self.node.min_width = px(v);
        self
    }

    pub fn min_h(mut self, v: f32) -> El {
        self.node.min_height = px(v);
        self
    }

    pub fn max_w(mut self, v: f32) -> El {
        self.node.max_width = px(v);
        self
    }

    pub fn grow(mut self) -> El {
        self.node.flex_grow = 1.;
        self.node.flex_basis = px(0);
        self.node.min_width = px(0);
        self
    }

    /// Takes the height that is left in a column.
    pub fn grow_tall(mut self) -> El {
        self.node.flex_grow = 1.;
        self.node.flex_basis = px(0);
        self.node.min_height = px(0);
        self
    }

    pub fn rigid(mut self) -> El {
        self.node.flex_shrink = 0.;
        self
    }

    pub fn pad(mut self, x: f32, y: f32) -> El {
        self.node.padding = UiRect::axes(px(x), px(y));
        self
    }

    pub fn align(mut self, a: AlignItems) -> El {
        self.node.align_items = a;
        self
    }

    pub fn justify(mut self, j: JustifyContent) -> El {
        self.node.justify_content = j;
        self
    }

    pub fn centred(self) -> El {
        self.align(AlignItems::Center).justify(JustifyContent::Center)
    }

    pub fn aligned_self(mut self, a: AlignSelf) -> El {
        self.node.align_self = a;
        self
    }

    fn absolute(mut self) -> El {
        self.node.position_type = PositionType::Absolute;
        self
    }

    /// Pinned to its parent by any sides given.
    pub fn pin(mut self, left: Option<f32>, top: Option<f32>, right: Option<f32>, bottom: Option<f32>) -> El {
        let val = |v: Option<f32>| v.map_or(auto(), px);
        self = self.absolute();
        self.node.left = val(left);
        self.node.top = val(top);
        self.node.right = val(right);
        self.node.bottom = val(bottom);
        self
    }

    /// Over the whole of its parent.
    pub fn cover(self) -> El {
        self.pin(Some(0.), Some(0.), Some(0.), Some(0.))
    }

    pub fn surface(mut self, s: Surface) -> El {
        self.surface = Some(s);
        self
    }

    pub fn fill(mut self, c: Color) -> El {
        self.fill = c;
        self
    }

    pub fn hover_fill(mut self, c: Color) -> El {
        self.hover_fill = Some(c);
        self
    }

    pub fn edge(mut self, w: f32, c: Color) -> El {
        self.node.border = UiRect::all(px(w));
        self.border = c;
        self
    }

    pub fn round(mut self, r: f32) -> El {
        self.node.border_radius = BorderRadius::all(px(r));
        self
    }

    pub fn shadow(mut self, depth: f32) -> El {
        self.shadow = depth;
        self
    }

    pub fn tint(mut self, c: Color) -> El {
        if let Some(w) = &mut self.words {
            w.colour = c;
        }
        if let Some((_, tint)) = &mut self.picture {
            *tint = c;
        }
        self
    }

    pub fn px(mut self, size: f32) -> El {
        if let Some(w) = &mut self.words {
            w.px = size;
        }
        self
    }

    pub fn split(mut self) -> El {
        if let Some(w) = &mut self.words {
            w.split = true;
        }
        self
    }

    pub fn spaced(mut self, by: f32) -> El {
        if let Some(w) = &mut self.words {
            w.spacing = by;
        }
        self
    }

    /// Words that lie over the world and not over a panel.
    pub fn lifted(mut self) -> El {
        if let Some(w) = &mut self.words {
            w.shadow = Some((Vec2::new(0., 1.5), Color::BLACK.with_alpha(0.85)));
        }
        self
    }

    pub fn middle(mut self) -> El {
        if let Some(w) = &mut self.words {
            w.justify = Justify::Center;
        }
        self
    }

    pub fn right(mut self) -> El {
        if let Some(w) = &mut self.words {
            w.justify = Justify::Right;
        }
        self
    }

    pub fn act(mut self, act: UiAction) -> El {
        self.act = Some(act);
        self
    }

    pub fn act_right(mut self, act: UiAction) -> El {
        self.act_right = Some(act);
        self
    }

    pub fn shut(mut self, shut: bool) -> El {
        self.shut = shut;
        if shut {
            self.fade();
        }
        self
    }

    /// Dims what is written on it so far.
    fn fade(&mut self) {
        if let Some(w) = &mut self.words {
            w.colour = w.colour.with_alpha(w.colour.alpha() * 0.42);
        }
        if let Some((_, tint)) = &mut self.picture {
            *tint = tint.with_alpha(tint.alpha() * 0.42);
        }
        self.kids.iter_mut().for_each(El::fade);
    }

    pub fn tip(mut self, tip: Tip) -> El {
        self.tip = Some(Box::new(tip));
        self
    }

    pub fn motion(mut self, m: Motion) -> El {
        self.motion = Some(m);
        self
    }

    pub fn solid(mut self) -> El {
        self.solid = true;
        self
    }

    pub fn locates(mut self) -> El {
        self.locates = true;
        self.solid = true;
        self
    }

    pub fn over(mut self, at: Vec2, around: f32) -> El {
        self.over = Some(Over { at, around });
        self
    }

    pub fn turn(mut self, by: f32) -> El {
        self.turn = by;
        self
    }

    pub fn scrolls(mut self) -> El {
        self.scrolls = true;
        self.node.overflow = Overflow::scroll_y();
        self.node.min_height = px(0);
        self
    }

    pub fn clip(mut self) -> El {
        self.node.overflow = Overflow::clip();
        self
    }

    pub fn modal(mut self) -> El {
        self.modal = true;
        self.solid = true;
        self
    }

    /// Takes the keyboard when it appears.
    pub fn first(mut self) -> El {
        self.first = true;
        self
    }

    pub fn z(mut self, z: i32) -> El {
        self.z = z;
        self
    }

    pub fn margin(mut self, l: f32, t: f32, r: f32, b: f32) -> El {
        self.node.margin = UiRect::new(px(l), px(r), px(t), px(b));
        self
    }

    /// Every element, this one first.
    pub fn walk<'a>(&'a self, see: &mut impl FnMut(&'a El)) {
        see(self);
        for k in &self.kids {
            k.walk(see);
        }
    }
}
