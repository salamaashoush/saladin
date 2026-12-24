use crate::Table;
use crate::mock::{self, FOE, ME, NOW, Troupe};
use bevy::prelude::*;
use saladin_interface::facts::past::{Past, What};
use saladin_interface::state::Happened;
use saladin_protocol::{Event, Struck, Tick};
use saladin_sim::BuildingKind;

fn whats(t: &mut Table) -> Vec<What> {
    t.world().resource::<Past>().deeds.iter().map(|d| d.what).collect()
}

fn tell(t: &mut Table, event: Event) {
    let tick = t.world().resource::<Tick>().0;
    t.world().write_message(Happened { tick, event });
    t.frames(1);
}

/// The clock stands still, so no book has its turn.
#[test]
fn news_is_kept_whenever_it_comes() {
    let mut t = Table::new(UVec2::new(1920, 1080));
    t.show("field");
    let company = t.world().resource::<Troupe>().0.companies[0];
    for event in [Event::Broke { company }, Event::Rallied { company }, Event::Shattered { company }] {
        tell(&mut t, event);
        t.frames(4);
        assert!(whats(&mut t).contains(&What::Told(event)), "{event:?}");
    }
    let past = t.world().resource::<Past>();
    assert!(past.deeds.iter().any(|d| d.what == What::Told(Event::Broke { company }) && d.at.is_some()));
    assert!(past.companies[&company].gone.is_some_and(|tick| tick >= NOW));
}

#[test]
fn a_piece_is_named_after_it_is_gone() {
    let mut t = Table::new(UVec2::new(1920, 1080));
    t.show("field");
    let (mine, his) = (mock::keep_of(t.world(), ME), mock::keep_of(t.world(), FOE));
    let raze = |t: &mut Table, building, owner| {
        let e = mock::entity(t.world(), building);
        t.world().despawn(e);
        tell(t, Event::Razed { building, owner });
    };
    let e = mock::entity(t.world(), mine);
    let tick = t.world().resource::<Tick>().0;
    t.world().entity_mut(e).insert(Struck(tick));
    t.frames(1);
    raze(&mut t, mine, ME);
    assert!(whats(&mut t).contains(&What::Breached { of: ME, kind: BuildingKind::Keep }));

    raze(&mut t, his, FOE);
    assert!(!whats(&mut t).contains(&What::Breached { of: FOE, kind: BuildingKind::Keep }), "nobody had struck it");
}
