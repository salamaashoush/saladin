use crate::{Table, scenes};
use bevy::prelude::*;
use saladin_interface::el::El;
use saladin_interface::layout::Canvas;
use saladin_interface::mount::Stage;

/// Every scene drawn at this size, and what does not fit in it.
fn every_scene(size: UVec2) {
    let mut t = Table::new(size);
    let mut bad: Vec<String> = Vec::new();
    for scene in scenes::ALL {
        t.show(scene.name);
        bad.extend(over_the_edge(&mut t).into_iter().map(|w| format!("{}: {w}", scene.name)));
    }
    assert!(bad.is_empty(), "at {size}:\n{}", bad.join("\n"));
}

/// Words cut off by the screen or by a panel that does not scroll.
fn over_the_edge(t: &mut Table) -> Vec<String> {
    let world = t.world();
    let canvas = *world.resource::<Canvas>();
    let screen = Rect::from_corners(Vec2::ZERO, canvas.size * canvas.scale);
    let mut words = world.query::<(Entity, &Text, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>();
    let mut nodes = world.query::<(&Node, &ComputedNode, &UiGlobalTransform, Option<&ChildOf>)>();
    let mut out = Vec::new();
    for (e, text, node, at, seen) in words.iter(world) {
        if text.0.is_empty() || !seen.get() {
            continue;
        }
        assert!(node.size().min_element() > 0., "{:?} has no size", text.0);
        let me = Rect::from_center_size(at.translation, node.size());
        // Names on a map may run off its edge.
        let mut up = world.get::<ChildOf>(e).map(|c| c.parent());
        let (mut scrolls, mut mapped) = (false, false);
        let mut panel: Option<Rect> = None;
        while let Some((n, c, g, parent)) = up.and_then(|e| nodes.get(world, e).ok()) {
            scrolls |= n.overflow.y == OverflowAxis::Scroll;
            mapped |= n.overflow == Overflow::clip();
            if panel.is_none() && n.padding.left != Val::ZERO && c.size().x > 200. * canvas.scale {
                panel = Some(Rect::from_center_size(g.translation, c.size()));
            }
            up = parent.map(|p| p.parent());
        }
        if scrolls || mapped {
            continue;
        }
        for (what, r) in [("screen", Some(screen)), ("panel", panel)] {
            let Some(r) = r.map(|r| r.inflate(1.5)) else { continue };
            if !(r.contains(me.min) && r.contains(me.max)) {
                out.push(format!("{:?} runs over its {what}: {me:?} in {r:?}", text.0));
            }
        }
    }
    out
}

#[test]
fn everything_fits_a_small_laptop() {
    every_scene(UVec2::new(1280, 720));
}

#[test]
fn everything_fits_a_desk() {
    every_scene(UVec2::new(1920, 1080));
}

#[test]
fn everything_fits_a_large_screen() {
    every_scene(UVec2::new(3840, 2160));
}

#[test]
fn everything_fits_a_very_wide_screen() {
    every_scene(UVec2::new(3440, 1440));
}

#[test]
fn everything_fits_an_old_square_screen() {
    every_scene(UVec2::new(1280, 1024));
}

#[test]
fn every_word_can_be_written_in_the_fonts_that_ship() {
    let mut t = Table::new(UVec2::new(1920, 1080));
    for scene in scenes::ALL {
        t.show(scene.name);
        let mut words = Vec::new();
        t.world().resource::<Stage>().each(&mut |e: &El| {
            words.extend(e.words.iter().map(|w| w.text.clone()));
            if let Some(t) = &e.tip {
                words.extend([t.title.clone(), t.body.clone(), t.deep.clone(), t.fault.clone()]);
            }
        });
        assert!(!words.is_empty(), "{} shows nothing", scene.name);
        for w in words {
            assert!(w.chars().all(|c| c == '\n' || (' '..='~').contains(&c)), "{}: {w:?}", scene.name);
        }
    }
}
