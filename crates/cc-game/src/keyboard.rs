//! Keys → actions → the held-button mask the simulator reads.
//!
//! leafwing-input-manager, as Bevy Beyond Games Vol 3 Ch 5 recommends for one context
//! with a fixed set of actions. Two keys for every direction (WASD and the arrows),
//! Q and E for the hands so the left hand never has to cross the keyboard.

use bevy::prelude::*;
use cc_sim::Input;
use leafwing_input_manager::plugin::InputManagerSystem;
use leafwing_input_manager::prelude::{
    ActionState, Actionlike, InputManagerPlugin, InputMap,
};

use crate::debug::DebugView;
use crate::run::{ApplyRestart, HeldInput, RestartRun};

// ANCHOR: action
#[derive(Actionlike, Clone, Copy, PartialEq, Eq, Hash, Debug, Reflect)]
pub enum Action {
    Left,
    Right,
    Jump,
    Down,
    GrabLeft,
    GrabRight,
    Restart,
    ToggleDebug,
}

impl Action {
    /// The actions that hold a simulator button.
    const BUTTONS: [Action; 6] = [
        Action::Left,
        Action::Right,
        Action::Jump,
        Action::Down,
        Action::GrabLeft,
        Action::GrabRight,
    ];

    /// The simulator button an action holds, if any.
    fn button(self) -> Option<Input> {
        match self {
            Action::Left => Some(Input::LEFT),
            Action::Right => Some(Input::RIGHT),
            Action::Jump => Some(Input::JUMP),
            Action::Down => Some(Input::DOWN),
            Action::GrabLeft => Some(Input::GRAB_L),
            Action::GrabRight => Some(Input::GRAB_R),
            Action::Restart | Action::ToggleDebug => None,
        }
    }
}
// ANCHOR_END: action

// ANCHOR: map
pub fn default_map() -> InputMap<Action> {
    InputMap::new([
        (Action::Left, KeyCode::KeyA),
        (Action::Left, KeyCode::ArrowLeft),
        (Action::Right, KeyCode::KeyD),
        (Action::Right, KeyCode::ArrowRight),
        (Action::Jump, KeyCode::KeyW),
        (Action::Jump, KeyCode::ArrowUp),
        (Action::Jump, KeyCode::Space),
        (Action::Down, KeyCode::KeyS),
        (Action::Down, KeyCode::ArrowDown),
        (Action::GrabLeft, KeyCode::KeyQ),
        (Action::GrabRight, KeyCode::KeyE),
        (Action::Restart, KeyCode::KeyR),
        (Action::ToggleDebug, KeyCode::Tab),
    ])
}
// ANCHOR_END: map

/// The keys shown in the HUD's help line.
pub const HELP: &str = "A/D or arrows: run   W/Up/Space: jump   \
    S/Down: slide (hold in the air to brace)   R: restart   Tab: debug view";

// ANCHOR: plugin
pub struct KeyboardPlugin;

impl Plugin for KeyboardPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(InputManagerPlugin::<Action>::default())
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn((Name::new("Player input"), default_map()));
            })
            .add_systems(
                PreUpdate,
                read_keys
                    .after(InputManagerSystem::ManualControl)
                    .before(ApplyRestart),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: read_keys
/// Once per frame: write the held mask, and handle the menu-like actions.
fn read_keys(
    actions: Single<&ActionState<Action>>,
    mut held: ResMut<HeldInput>,
    mut restart: MessageWriter<RestartRun>,
    mut debug: ResMut<DebugView>,
) {
    let mut mask = Input::NONE;
    for action in Action::BUTTONS {
        if let Some(button) = action.button()
            && actions.pressed(&action)
        {
            mask = mask.with(button);
        }
    }
    held.0 = mask;
    if actions.just_pressed(&Action::Restart) {
        restart.write(RestartRun);
    }
    if actions.just_pressed(&Action::ToggleDebug) {
        debug.enabled = !debug.enabled;
    }
}
// ANCHOR_END: read_keys
