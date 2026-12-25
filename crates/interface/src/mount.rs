//! Puts views on screen and keeps them true, touching only what changed.

use crate::action::{Dial, Field, UiAction};
use crate::art::{Art, Surface, SurfaceMaterial, Surfaces};
use crate::el::{El, Entry, Motion, Picture, Slide, Tip, Words};
use crate::theme;
use bevy::input_focus::AutoFocus;
use bevy::input_focus::tab_navigation::{TabGroup, TabIndex};
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::platform::collections::HashMap;
use crate::ground::ChartMaterial;
use bevy::prelude::*;
use bevy::text::{EditableText, FontSize, LetterSpacing, LineHeight, TextCursorStyle, TextLayout};
use bevy::ui::InteractionDisabled;
use bevy::ui_widgets::{Button, ScrollArea, SelectAllOnFocus, Slider, SliderRange, SliderStep, SliderThumb, SliderValue, TextInput, TrackClick};
use std::any::TypeId;

/// The entity's own look, before hand or focus touch it.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Skin {
    pub surface: Option<Surface>,
    pub fill: Color,
    pub hover_fill: Option<Color>,
    pub shut: bool,
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Acts {
    pub left: Option<UiAction>,
    pub right: Option<UiAction>,
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Tipped(pub Box<Tip>);

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Moves {
    pub motion: Motion,
    pub since: f32,
}

/// Where in the source an element was made.
#[derive(Component, Clone, Copy, Debug)]
pub struct MadeAt(pub &'static std::panic::Location<'static>);

/// On the topmost element of a view: the slot it is mounted under.
#[derive(Component, Clone, Copy, Debug)]
pub struct View(pub &'static str);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark(pub &'static str);

/// Shows the whole ground of the match.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Locates;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dials(pub Dial);

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Writes(pub Field);

/// What stands on screen for one element.
struct Mounted {
    el: El,
    entity: Entity,
    kids: Vec<Mounted>,
}

/// Counts of the work done, for the measure of what the interface costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub drawn: u64,
    pub made: u64,
    pub changed: u64,
    pub gone: u64,
}

/// The layer all views hang from, and what each of them last drew.
#[derive(Resource, Default)]
pub struct Stage {
    pub root: Option<Entity>,
    views: HashMap<TypeId, Mounted>,
    pub work: Work,
}

impl Stage {
    /// Every element on screen, as it was last drawn.
    pub fn each(&self, see: &mut dyn FnMut(&El)) {
        fn walk(m: &Mounted, see: &mut dyn FnMut(&El)) {
            see(&m.el);
            m.kids.iter().for_each(|k| walk(k, see));
        }
        self.views.values().for_each(|m| walk(m, see));
    }
}

struct Hands<'a> {
    world: &'a mut World,
    work: Work,
}

/// Draw `view` under the slot named by `Slot`. `None` takes it off screen.
pub fn mount<Slot: 'static>(In(next): In<Option<El>>, world: &mut World) {
    let id = TypeId::of::<Slot>();
    let mut stage = world.remove_resource::<Stage>().unwrap_or_default();
    let Some(root) = stage.root else {
        world.insert_resource(stage);
        return;
    };
    let mut hands = Hands { world, work: stage.work };
    hands.work.drawn += 1;
    match (stage.views.remove(&id), next) {
        (Some(old), Some(next)) => {
            let before = old.entity;
            let now = hands.patch(old, next, root);
            if now.entity != before {
                hands.world.entity_mut(now.entity).insert(View(std::any::type_name::<Slot>()));
            }
            stage.views.insert(id, now);
        }
        (None, Some(next)) => {
            let now = hands.make(next);
            hands.world.entity_mut(now.entity).insert(View(std::any::type_name::<Slot>()));
            hands.world.entity_mut(root).add_child(now.entity);
            stage.views.insert(id, now);
        }
        (Some(old), None) => hands.remove(old),
        (None, None) => {}
    }
    stage.work = hands.work;
    world.insert_resource(stage);
}

fn skin(el: &El) -> Skin {
    Skin { surface: el.surface, fill: el.fill, hover_fill: el.hover_fill, shut: el.shut }
}

fn has_hand(el: &El) -> bool {
    el.act.is_some() || el.act_right.is_some()
}

fn pickable(el: &El) -> Pickable {
    let caught = el.solid || el.scrolls || el.modal || has_hand(el) || el.tip.is_some() || el.slide.is_some() || el.entry.is_some();
    if caught { Pickable::default() } else { Pickable::IGNORE }
}

fn shadow(depth: f32) -> BoxShadow {
    BoxShadow::new(Color::BLACK.with_alpha(0.55), px(0), px(depth * 0.35), px(0), px(depth))
}

/// What kind of thing an entity is cannot change under it.
fn alike(a: &El, b: &El) -> bool {
    a.key == b.key
        && a.words.is_some() == b.words.is_some()
        && a.picture.is_some() == b.picture.is_some()
        && matches!(a.picture, Some((Picture::Chart(_), _))) == matches!(b.picture, Some((Picture::Chart(_), _)))
        && a.surface.is_some() == b.surface.is_some()
        && has_hand(a) == has_hand(b)
        && a.slide.is_some() == b.slide.is_some()
        && a.entry.as_ref().map(|e| e.field) == b.entry.as_ref().map(|e| e.field)
        && a.scrolls == b.scrolls
        && a.modal == b.modal
        && a.locates == b.locates
        && a.over.is_some() == b.over.is_some()
        && a.mark == b.mark
}

impl Hands<'_> {
    fn make(&mut self, el: El) -> Mounted {
        self.work.made += 1;
        let entity = self.world.spawn((el.node.clone(), pickable(&el))).id();
        self.dress(entity, None, &el);
        let mut el = el;
        let kids: Vec<Mounted> = std::mem::take(&mut el.kids).into_iter().map(|k| self.make(k)).collect();
        let ids: Vec<Entity> = kids.iter().map(|k| k.entity).collect();
        self.world.entity_mut(entity).add_children(&ids);
        Mounted { el, entity, kids }
    }

    fn remove(&mut self, m: Mounted) {
        self.work.gone += 1;
        self.world.entity_mut(m.entity).despawn();
    }

    fn patch(&mut self, old: Mounted, mut next: El, parent: Entity) -> Mounted {
        if !alike(&old.el, &next) {
            let at = self.world.get::<Children>(parent).and_then(|c| c.iter().position(|e| e == old.entity));
            self.remove(old);
            let now = self.make(next);
            let mut parent = self.world.entity_mut(parent);
            match at {
                Some(at) => parent.insert_child(at, now.entity),
                None => parent.add_child(now.entity),
            };
            return now;
        }
        let wanted = std::mem::take(&mut next.kids);
        if old.el != next {
            self.work.changed += 1;
            self.dress(old.entity, Some(&old.el), &next);
        }
        let kids = self.patch_kids(old.entity, old.kids, wanted);
        Mounted { el: next, entity: old.entity, kids }
    }

    fn patch_kids(&mut self, entity: Entity, old: Vec<Mounted>, wanted: Vec<El>) -> Vec<Mounted> {
        let before: Vec<Entity> = old.iter().map(|m| m.entity).collect();
        let mut old: Vec<Option<Mounted>> = old.into_iter().map(Some).collect();
        let mut plain = 0;
        let mut kids = Vec::with_capacity(wanted.len());
        for next in wanted {
            // A keyed child is found wherever it went; the rest go by order.
            let found = match next.key {
                Some(_) => old.iter().position(|m| m.as_ref().is_some_and(|m| m.el.key == next.key)),
                None => {
                    while plain < old.len() && old[plain].as_ref().is_none_or(|m| m.el.key.is_some()) {
                        plain += 1;
                    }
                    (plain < old.len()).then_some(plain)
                }
            };
            kids.push(match found.and_then(|i| old[i].take()) {
                Some(was) => self.patch(was, next, entity),
                None => self.make(next),
            });
        }
        for m in old.into_iter().flatten() {
            self.remove(m);
        }
        let after: Vec<Entity> = kids.iter().map(|m| m.entity).collect();
        if before != after {
            self.world.entity_mut(entity).replace_children(&after);
        }
        kids
    }

    /// Write the parts that differ from what the entity wears.
    fn dress(&mut self, entity: Entity, old: Option<&El>, el: &El) {
        let now = self.world.resource::<Time<Real>>().elapsed_secs();
        let new = old.is_none();
        let differs = |same: bool| new || !same;
        let words = el.words.as_ref().filter(|w| old.and_then(|o| o.words.as_ref()) != Some(w));
        let font = words.map(|w| self.world.resource::<Art>().font(w.kind, w.px));
        let picture = el.picture.as_ref().filter(|p| old.and_then(|o| o.picture.as_ref()) != Some(p)).map(|(p, tint)| {
            let mut node = match p {
                Picture::Icon(i) => {
                    let mut n = ImageNode::new(self.world.resource::<Art>().icons.clone());
                    n.rect = Some(Art::icon_rect(*i));
                    n
                }
                Picture::Image(h) => ImageNode::new(h.clone()),
                Picture::Chart(h) => return Painted::Chart(h.clone()),
            };
            node.color = *tint;
            Painted::Image(node)
        });
        let mut e = self.world.entity_mut(entity);
        if old.is_none_or(|o| !std::ptr::eq(o.built.0, el.built.0)) {
            e.insert(MadeAt(el.built.0));
        }
        if let Some(o) = old
            && o.node != el.node
        {
            e.insert(el.node.clone());
        }
        if !new && old.is_some_and(|o| pickable(o) != pickable(el)) {
            e.insert(pickable(el));
        }
        let own = skin(el);
        let plain = own.surface.is_none() && own.fill == Color::NONE && own.hover_fill.is_none();
        if !plain && differs(old.is_some_and(|o| skin(o) == own)) {
            e.insert(own);
        } else if plain && old.is_some_and(|o| skin(o) != own) {
            e.insert((own, BackgroundColor(Color::NONE)));
        }
        if differs(old.is_some_and(|o| o.border == el.border)) && (el.border != Color::NONE || !new) {
            e.insert(BorderColor::all(el.border));
        }
        if differs(old.is_some_and(|o| o.shadow == el.shadow)) && (el.shadow > 0. || !new) {
            e.insert(shadow(el.shadow));
        }
        if let (Some(w), Some(font)) = (words, font) {
            write_words(&mut e, w, font);
        }
        match picture {
            Some(Painted::Image(node)) => _ = e.insert(node),
            Some(Painted::Chart(chart)) => _ = e.insert(MaterialNode(chart)),
            None => {}
        }
        if has_hand(el) || el.hover_fill.is_some() || el.tip.is_some() {
            if differs(old.is_some_and(|o| o.act == el.act && o.act_right == el.act_right)) {
                e.insert(Acts { left: el.act.clone(), right: el.act_right.clone() });
            }
            e.insert_if_new(Hovered::default());
            if has_hand(el) {
                e.insert_if_new((Button, TabIndex(0)));
            }
        }
        if differs(old.is_some_and(|o| o.shut == el.shut)) {
            if el.shut {
                e.insert(InteractionDisabled);
            } else if !new {
                e.remove::<InteractionDisabled>();
            }
        }
        if old.is_none_or(|o| o.tip != el.tip) {
            match &el.tip {
                Some(t) => {
                    e.insert(Tipped(t.clone()));
                }
                None if !new => {
                    e.remove::<Tipped>();
                }
                None => {}
            }
        }
        if old.is_none_or(|o| o.motion != el.motion) {
            match el.motion {
                Some(motion) => {
                    e.insert((Moves { motion, since: now }, UiTransform::IDENTITY));
                }
                None if !new => {
                    e.remove::<Moves>().insert(UiTransform::IDENTITY);
                }
                None => {}
            }
        }
        if let Some(over) = el.over
            && old.and_then(|o| o.over) != Some(over)
        {
            e.insert(over);
        }
        if old.map_or(0., |o| o.turn) != el.turn {
            e.insert(UiTransform::from_rotation(Rot2::radians(el.turn)));
        }
        if let Some(s) = &el.slide
            && old.and_then(|o| o.slide.as_ref()) != Some(s)
        {
            write_slide(&mut e, s, new);
        }
        if let Some(entry) = &el.entry
            && (e.get::<EditableText>().is_none_or(|t| t.value() != entry.text.as_str())
                || old.and_then(|o| o.entry.as_ref()).is_none_or(|was| was.lines != entry.lines))
        {
            write_entry(&mut e, entry);
        }
        if new {
            if let Some(m) = el.mark {
                e.insert(Mark(m));
            }
            if el.locates {
                e.insert(Locates);
            }
            if el.scrolls {
                e.insert((ScrollArea, ScrollPosition::default()));
            }
            if el.modal {
                e.insert(TabGroup::modal());
            }
            if el.first {
                e.insert(AutoFocus);
            }
        }
        if differs(old.is_some_and(|o| o.z == el.z)) && (el.z != 0 || !new) {
            e.insert(ZIndex(el.z));
        }
    }
}

fn write_words(e: &mut EntityWorldMut, w: &Words, font: TextFont) {
    // Text laid out again costs most of all, so its parts are compared too.
    if e.get::<Text>().is_none_or(|t| t.0 != w.text) {
        e.insert(Text::new(w.text.clone()));
    }
    if e.get::<TextFont>() != Some(&font) {
        e.insert(font);
    }
    if e.get::<TextColor>().is_none_or(|c| c.0 != w.colour) {
        e.insert(TextColor(w.colour));
    }
    let layout = TextLayout { justify: w.justify, linebreak: match (w.wrap, w.split) {
        (false, _) => LineBreak::NoWrap,
        (true, false) => LineBreak::WordBoundary,
        (true, true) => LineBreak::WordOrCharacter,
    } };
    if e.get::<TextLayout>().is_none_or(|l| l.justify != layout.justify || l.linebreak != layout.linebreak) {
        e.insert(layout);
    }
    let spacing = LetterSpacing::Px(w.spacing);
    if e.get::<LetterSpacing>() != Some(&spacing) {
        e.insert(spacing);
    }
    let height = LineHeight::RelativeToFont(if w.wrap { 1.22 } else { 1.12 });
    if e.get::<LineHeight>() != Some(&height) {
        e.insert(height);
    }
    match w.shadow {
        Some((offset, color)) if e.get::<TextShadow>().is_none_or(|s| s.offset != offset || s.color != color) => {
            e.insert(TextShadow { offset, color });
        }
        Some(_) => {}
        None => {
            e.remove::<TextShadow>();
        }
    }
}

fn write_slide(e: &mut EntityWorldMut, s: &Slide, new: bool) {
    if new {
        e.insert((
            Slider { track_click: TrackClick::Snap, ..default() },
            SliderStep(s.step),
            Hovered::default(),
            TabIndex(0),
        ));
    }
    e.insert((SliderValue(s.value), SliderRange::new(s.range.0, s.range.1), Dials(s.setting)));
}

/// The knob of a slider, which the widget looks for among its children.
pub fn knob(mut commands: Commands, made: Query<(Entity, &Mark), Added<Mark>>) {
    for (e, mark) in &made {
        if mark.0 == "knob" {
            commands.entity(e).insert(SliderThumb);
        }
    }
}

fn write_entry(e: &mut EntityWorldMut, entry: &Entry) {
    let font = e.world().resource::<Art>().font(theme::Type::Strong, 20.);
    let mut text = EditableText::new(&entry.text);
    text.max_characters = Some(entry.limit);
    let several = entry.lines > 1;
    text.allow_newlines = several;
    text.visible_lines = Some(f32::from(entry.lines));
    e.insert((
        TextInput,
        text,
        TextFont { font_size: FontSize::Px(entry.px), ..font },
        LetterSpacing::Px(entry.spacing),
        TextColor(theme::PEARL),
        TextLayout { justify: Justify::Left, linebreak: if several { LineBreak::WordOrCharacter } else { LineBreak::NoWrap } },
        TextCursorStyle { color: theme::BRASS_LIGHT, selection_color: theme::BRASS.with_alpha(0.4), ..default() },
        Writes(entry.field),
        TabIndex(0),
        Hovered::default(),
    ));
    if !several {
        e.insert(SelectAllOnFocus);
    }
}

enum Painted {
    Image(ImageNode),
    Chart(Handle<ChartMaterial>),
}

type Dressed = (&'static Skin, Option<&'static Hovered>, Option<&'static MaterialNode<SurfaceMaterial>>, Has<Acts>);
type Touched = Or<(Changed<Skin>, Changed<Hovered>, Added<bevy::ui::Pressed>)>;

/// Put the right material on whatever changed its skin or was touched.
pub(crate) fn paint(
    mut commands: Commands,
    mut surfaces: ResMut<Surfaces>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
    touched: Query<(Entity, Dressed, Has<bevy::ui::Pressed>), Touched>,
    mut released: RemovedComponents<bevy::ui::Pressed>,
    all: Query<Dressed>,
) {
    let mut dress = |e: Entity, skin: &Skin, hover: bool, press: bool, wears: Option<&MaterialNode<SurfaceMaterial>>| {
        if let Some(s) = skin.surface {
            let s = if skin.shut { s.idle() } else { s.touched(hover, press) };
            let handle = surfaces.get(&s, &mut materials);
            if wears.is_none_or(|w| w.0 != handle) {
                commands.entity(e).insert(MaterialNode(handle));
            }
        } else {
            let fill = skin.hover_fill.filter(|_| hover && !skin.shut).unwrap_or(skin.fill);
            commands.entity(e).insert(BackgroundColor(fill));
        }
    };
    for (e, (skin, hover, wears, hand), press) in &touched {
        let hover = hover.is_some_and(|h| h.get()) && (hand || skin.hover_fill.is_some());
        dress(e, skin, hover, press, wears);
    }
    for e in released.read() {
        if let Ok((skin, hover, wears, hand)) = all.get(e) {
            dress(e, skin, hand && hover.is_some_and(|h| h.get()), false, wears);
        }
    }
}
