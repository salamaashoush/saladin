//! What the interface takes from a frame, in the war the gallery shows.

use crate::{mock, scenes};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::UiSystems;
use saladin_bridge::{FrameSet, Selection};
use saladin_interface::mount::Stage;
use saladin_protocol::{Tick, Treasury};
use saladin_sim::Good;
use std::time::{Duration, Instant};

/// Microseconds of the systems of the interface, and of Bevy laying it out.
#[derive(Resource, Default)]
struct Clock {
    began: Option<Instant>,
    ours: Vec<f64>,
    after: Vec<f64>,
}

fn begin(mut c: ResMut<Clock>) {
    c.began = Some(Instant::now());
}

fn ours(mut c: ResMut<Clock>) {
    let took = c.began.expect("a beginning").elapsed().as_secs_f64() * 1e6;
    c.ours.push(took);
}

fn after(mut c: ResMut<Clock>) {
    let took = c.began.expect("a beginning").elapsed().as_secs_f64() * 1e6;
    c.after.push(took);
}

fn told(name: &str, app: &mut App, mut each: impl FnMut(&mut World, u64)) {
    for i in 0..30 {
        each(app.world_mut(), i);
        app.update();
    }
    let before = app.world().resource::<Stage>().work;
    *app.world_mut().resource_mut::<Clock>() = Clock::default();
    let n = 600;
    for i in 0..n {
        each(app.world_mut(), 30 + i);
        app.update();
    }
    let now = app.world().resource::<Stage>().work;
    let c = app.world().resource::<Clock>();
    let tell = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        (v.iter().sum::<f64>() / v.len() as f64, v[v.len() * 99 / 100])
    };
    let ((a, a99), (b, b99)) = (tell(&c.ours), tell(&c.after));
    println!(
        "{name:<34} interface {a:>6.0} us, p99 {a99:>6.0}   layout {b:>6.0} us, p99 {b99:>6.0}   a frame: {:.2} drawn, {:.2} made, {:.2} changed",
        (now.drawn - before.drawn) as f64 / n as f64,
        (now.made - before.made) as f64 / n as f64,
        (now.changed - before.changed) as f64 / n as f64,
    );
}

pub fn tell(app: &mut App) {
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(16_667)));
    app.init_resource::<Clock>()
        .add_systems(Update, (begin.before(FrameSet::Interface), ours.after(FrameSet::Interface)))
        .add_systems(PostUpdate, (begin.before(UiSystems::Prepare), after.after(UiSystems::Stack).after(UiSystems::PostLayout)));
    for name in ["town", "eight"] {
        let scene = scenes::ALL.iter().find(|s| s.name == name).expect("a scene");
        scenes::clear(app.world_mut());
        app.update();
        (scene.set)(app.world_mut());
        for _ in 0..8 {
            app.update();
        }
        (scene.then)(app.world_mut());
        for _ in 0..400 {
            app.update();
        }
        let nodes = app.world_mut().query::<&Node>().iter(app.world()).count();
        println!("{name}: {nodes} nodes");
        told("  standing still", app, |_, _| {});
        // Sixty frames a second to twenty ticks.
        told("  the clock runs, stores move", app, |w, i| {
            if i % 3 == 0 {
                w.resource_mut::<Tick>().0 += 1;
                let me = mock::entity(w, mock::ME);
                w.get_mut::<Treasury>(me).expect("a treasury").0.add(Good::Wood, 1);
            }
        });
        told("  another company every 6 frames", app, |w, i| {
            if i % 6 == 0 {
                let all = &w.resource::<mock::Troupe>().0.companies;
                let one = all[(i / 6) as usize % all.len()];
                w.insert_resource(Selection { companies: vec![one], ..default() });
            }
        });
        app.world_mut().insert_resource(Selection::default());
    }
}
