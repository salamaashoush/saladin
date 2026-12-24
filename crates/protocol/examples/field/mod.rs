//! An empty field, two realms and whatever companies one puts on it.

use bevy_app::App;
use bevy_ecs::prelude::*;
use saladin_protocol::*;
use saladin_sim::*;
use std::sync::Arc;

pub struct Field(pub App);

impl Field {
    /// A drawn map with a seat for each player and nobody on it yet.
    pub fn new(art: &str) -> Field {
        let map = GameMap::from_ascii(art);
        let seats = (1..=map.seats().len() as u64)
            .map(|player| SeatSetup {
                player,
                name: format!("Salama {player}"),
                faction: if player % 2 == 1 { Faction::Crusader } else { Faction::Ayyubid },
                team: player as u8 - 1,
                control: Control::Human,
            })
            .collect();
        let mut app = App::new();
        app.add_plugins(SimPlugin);
        let begin = PlayerCommand::Begin(MatchSetup { map: map.spec(), rules: Rules::ALL, seats });
        app.insert_resource(Map(Arc::new(map)));
        let mut field = Field(app);
        field.give(0, begin);
        field.tick();
        let w = field.world();
        let mut everyone = w.query_filtered::<&GameId, Or<(With<Soldier>, With<Company>, With<Settler>, With<Commander>)>>();
        let ids: Vec<u64> = everyone.iter(w).map(|id| id.0).collect();
        ids.into_iter().for_each(|id| despawn(w, id));
        field
    }

    pub fn world(&mut self) -> &mut World {
        self.0.world_mut()
    }

    pub fn give(&mut self, player: u64, c: PlayerCommand) {
        self.world().resource_mut::<CommandQueue>().0.push((player, c));
    }

    pub fn tick(&mut self) {
        step(self.world());
    }

    pub fn raise(&mut self, player: u64, kind: CompanyKind, men: usize, at: (i32, i32), facing: u8) -> u64 {
        setup::raise_company(self.world(), player, kind, men, Tile::new(at.0, at.1).centre(), facing)
    }

    pub fn order(&mut self, player: u64, companies: &[u64], intent: Intent) {
        self.give(player, PlayerCommand::Order { companies: companies.to_vec(), intent, queued: false });
    }

    pub fn men(&mut self, company: u64) -> Vec<V2> {
        let w = self.world();
        commands::men_of(w, company).iter().filter_map(|m| w.get::<Body>(m.1)).map(|b| b.pos).collect()
    }
}

/// Grass with the two seats out of the way in the corners.
pub fn meadow(size: usize) -> String {
    let mut rows = vec![vec!['.'; size]; size];
    rows[2][2] = '1';
    rows[size - 3][size - 3] = '2';
    rows.into_iter().map(|r| r.into_iter().collect::<String>()).collect::<Vec<_>>().join("\n")
}
