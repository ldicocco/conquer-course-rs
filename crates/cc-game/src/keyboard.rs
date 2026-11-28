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
use crate::run::HeldInput;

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
    // Step 4: the menu and the results screen (see `flow.rs`).
    Start,
    Back,
    MenuUp,
    MenuDown,
    Share,
    /// Step 6: open the World Editor.
    Edit,
    /// Step 7: open the Dojo and the Labs.
    Lab,
    /// Step 9: rank the run that just ended on the server.
    Publish,
    /// Step 9: the leaderboard of all time, or of this week.
    BoardPeriod,
    /// Step 10: the next time of day.
    TimeOfDay,
    /// Step 10: the side camera, or first person.
    Camera,
}

impl Action {
    /// The actions that hold a simulator button, and the button each one holds.
    const BUTTONS: [(Action, Input); 6] = [
        (Action::Left, Input::LEFT),
        (Action::Right, Input::RIGHT),
        (Action::Jump, Input::JUMP),
        (Action::Down, Input::DOWN),
        (Action::GrabLeft, Input::GRAB_L),
        (Action::GrabRight, Input::GRAB_R),
    ];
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
        (Action::Start, KeyCode::Enter),
        (Action::Start, KeyCode::NumpadEnter),
        (Action::Back, KeyCode::Escape),
        // A key may serve two actions: W and S move the run and the menu's cursor.
        (Action::MenuUp, KeyCode::ArrowUp),
        (Action::MenuUp, KeyCode::KeyW),
        (Action::MenuDown, KeyCode::ArrowDown),
        (Action::MenuDown, KeyCode::KeyS),
        (Action::Share, KeyCode::KeyL),
        (Action::Edit, KeyCode::F2),
        (Action::Lab, KeyCode::F3),
        (Action::Publish, KeyCode::KeyP),
        (Action::BoardPeriod, KeyCode::KeyB),
        (Action::TimeOfDay, KeyCode::KeyT),
        (Action::Camera, KeyCode::KeyC),
    ])
}
// ANCHOR_END: map

/// The keys shown in the HUD's help line.
pub const HELP: &str = "A/D or arrows: run (and pump a swing)   W/Up/Space: jump   \
    S/Down: slide (hold in the air to brace)\n\
    Q/E: grab with the left/right hand (hold to hang, let go to fly)   \
    R: restart   Esc: menu   Tab: debug view   T: time of day   C: camera";

// ANCHOR: plugin
/// After this set in `PreUpdate`, `ActionState<Action>` holds this frame's keys.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReadKeys;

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
                    .in_set(ReadKeys)
                    .after(InputManagerSystem::ManualControl),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: read_keys
/// Once per frame: write the held mask, and toggle the debug view. Restarting and the
/// menu are phases of the game, handled in `flow.rs`.
fn read_keys(
    actions: Single<&ActionState<Action>>,
    mut held: ResMut<HeldInput>,
    mut debug: ResMut<DebugView>,
) {
    held.0 = Action::BUTTONS
        .iter()
        .filter(|(action, _)| actions.pressed(action))
        .fold(Input::NONE, |mask, &(_, button)| mask | button);
    if actions.just_pressed(&Action::ToggleDebug) {
        debug.enabled = !debug.enabled;
    }
}
// ANCHOR_END: read_keys
