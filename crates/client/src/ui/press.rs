//! Button presses as messages. Every control carries [`PressTarget`]; the widget
//! layer turns a pointer or keyboard activation into one [`Clicked`], so a press
//! and release that land inside a single slow frame still reach their handler.

use bevy::ecs::query::{QueryData, QueryFilter, ROQueryItem};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ActivateOnPress, Button};

#[derive(Message, Clone, Copy, Debug)]
pub struct Clicked(pub Entity);

#[derive(Bundle, Default)]
pub struct PressTarget {
    button: Button,
    on_press: ActivateOnPress,
    hovered: Hovered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Resting,
    Hovered,
    Held,
}

impl Touch {
    pub fn of(hovered: &Hovered, held: bool) -> Self {
        if held { Self::Held } else if hovered.get() { Self::Hovered } else { Self::Resting }
    }
}

pub fn clicked<'a, D: QueryData, F: QueryFilter>(
    clicks: &'a mut MessageReader<Clicked>,
    controls: &'a Query<D, F>,
) -> impl Iterator<Item = ROQueryItem<'a, 'a, D>> {
    clicks.read().filter_map(|click| controls.get(click.0).ok())
}

pub struct PressPlugin;

impl Plugin for PressPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Clicked>().add_observer(
            |activated: On<Activate>, mut clicks: MessageWriter<Clicked>| {
                clicks.write(Clicked(activated.entity));
            },
        );
    }
}
