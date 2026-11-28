//! The drum lane (Step 5): the presses of the solver's route as notes that scroll
//! toward a line, like a rhythm game's. Each note is as long as its timing window, so
//! a wide note is an easy press and a thin one a precise press. A note turns green when
//! you press its key inside the window, red when the window passes without it.

use bevy::prelude::*;
use cc_sim::{Input, TICK_HZ, Tape, seconds};
use cc_solve::{Choice, Window};

use crate::hud::{label, panel};
use crate::run::{Phase, Run};
use crate::solver::Verdict;

// ANCHOR: layout
/// Pixels per second of run time.
const PX_PER_S: f32 = 240.0;
/// Where the line is, from the strip's left edge.
const LINE_PX: f32 = 120.0;
const HEIGHT_PX: f32 = 40.0;

#[derive(Component)]
struct Lane;

/// One note: the window it stands for.
#[derive(Component)]
struct Note(Window);
// ANCHOR_END: layout

pub struct DrumPlugin;

impl Plugin for DrumPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_lane).add_systems(
            Update,
            (
                spawn_notes.run_if(resource_changed::<Verdict>),
                scroll_notes,
            )
                .chain(),
        );
    }
}

fn spawn_lane(mut commands: Commands) {
    commands
        .spawn((
            Lane,
            Node {
                position_type: PositionType::Absolute,
                left: px(12),
                right: px(12),
                bottom: px(64),
                height: px(HEIGHT_PX),
                overflow: Overflow::clip(),
                ..default()
            },
            panel(),
            Visibility::Hidden,
        ))
        .with_child((
            // The line: press when a note's marker crosses it.
            Node {
                position_type: PositionType::Absolute,
                left: px(LINE_PX),
                width: px(2),
                height: percent(100),
                ..default()
            },
            BackgroundColor(Color::srgb(1.0, 1.0, 1.0)),
            ZIndex(1),
        ));
}

// ANCHOR: spawn_notes
/// The color of a key's notes.
fn color(choice: Choice) -> Color {
    match choice {
        Choice::Press(Input::JUMP) => Color::srgb(0.35, 0.75, 0.95),
        Choice::Press(Input::DOWN) => Color::srgb(0.95, 0.6, 0.2),
        Choice::Press(_) => Color::srgb(0.7, 0.5, 0.95),
        Choice::Release => Color::srgb(0.95, 0.85, 0.3),
    }
}

/// A new verdict: one note per window, inside the lane.
fn spawn_notes(
    mut commands: Commands,
    verdict: Res<Verdict>,
    lane: Single<Entity, With<Lane>>,
    old: Query<Entity, With<Note>>,
) {
    for note in &old {
        commands.entity(note).despawn();
    }
    let Verdict::Solved { windows, .. } = &*verdict else {
        return;
    };
    for &window in windows {
        let width = seconds(window.width()) * PX_PER_S;
        // Where in the note the route's own press is.
        let marker = seconds(window.early) * PX_PER_S;
        let (_, key) = window.press.choice.label();
        commands.entity(*lane).with_child((
            Note(window),
            Node {
                position_type: PositionType::Absolute,
                width: px(width.max(4.0)),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(color(window.press.choice).with_alpha(0.55)),
            children![
                (
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(marker),
                        width: px(2),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.1, 0.1, 0.12)),
                ),
                (Text::new(key), label(16.0)),
            ],
        ));
    }
}
// ANCHOR_END: spawn_notes

// ANCHOR: pressed_in
/// Did the run take this decision inside the window? A press is a button that became
/// held; a release is the grab keys that stopped being held.
fn pressed_in(tape: &Tape, window: &Window) -> bool {
    let (from, to) = (
        window.press.tick.saturating_sub(window.early),
        window.press.tick + window.late,
    );
    // Each change beside the mask held before it.
    let held_before =
        std::iter::once(Input::NONE).chain(tape.changes.iter().map(|&(_, held)| held));
    tape.changes
        .iter()
        .zip(held_before)
        .any(|(&(tick, now), before)| {
            let edge = match window.press.choice {
                Choice::Press(button) => now.pressed_since(before).has(button),
                Choice::Release => {
                    let grabs = Input::GRAB_L | Input::GRAB_R;
                    before.0 & grabs.0 != 0 && now.0 & grabs.0 == 0
                }
            };
            edge && (from..=to).contains(&tick)
        })
}
// ANCHOR_END: pressed_in

// ANCHOR: scroll_notes
/// Move the notes with the run's clock, and color the ones that have passed.
fn scroll_notes(
    phase: Res<State<Phase>>,
    run: Res<Run>,
    fixed: Res<Time<Fixed>>,
    mut lane: Single<&mut Visibility, With<Lane>>,
    mut notes: Query<(&Note, &mut Node, &mut BackgroundColor)>,
) {
    **lane = match phase.get() {
        Phase::Menu | Phase::Edit | Phase::Lab => Visibility::Hidden,
        _ => Visibility::Inherited,
    };
    let now = (run.current.tick as f32 + fixed.overstep_fraction()) / TICK_HZ as f32;
    for (Note(window), mut node, mut background) in &mut notes {
        let start = window.press.tick.saturating_sub(window.early);
        let t = seconds(start);
        node.left = px(LINE_PX + (t - now) * PX_PER_S);
        let end = window.press.tick + window.late;
        let base = color(window.press.choice);
        background.0 = if pressed_in(&run.tape, window) {
            Color::srgb(0.3, 0.85, 0.35)
        } else if run.current.tick > end {
            Color::srgb(0.85, 0.25, 0.25).with_alpha(0.7)
        } else {
            base.with_alpha(0.55)
        };
    }
}
// ANCHOR_END: scroll_notes
