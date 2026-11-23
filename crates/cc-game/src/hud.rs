//! Text on screen: time, speed and state; recent events; how to play; the result.

use bevy::prelude::*;
use cc_sim::{Events, Mode, Outcome, TICK_HZ};

use crate::keyboard::HELP;
use crate::run::{ActiveCourse, EventLog, InputSource, Run};

#[derive(Component)]
struct Stats;

#[derive(Component)]
struct Banner;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud)
            .add_systems(Update, update_hud);
    }
}

// ANCHOR: label_panel
/// Bevy's built-in font covers ASCII only, so the HUD sticks to it.
fn label(size: f32) -> (TextFont, TextColor) {
    (
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(0.97, 0.97, 0.98)),
    )
}

fn panel() -> BackgroundColor {
    BackgroundColor(Color::srgba(0.05, 0.06, 0.09, 0.6))
}
// ANCHOR_END: label_panel

// ANCHOR: spawn_hud
fn spawn_hud(mut commands: Commands) {
    commands.spawn((
        Stats,
        Text::new(""),
        label(17.0),
        panel(),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            top: px(12),
            padding: UiRect::axes(px(10), px(6)),
            ..default()
        },
    ));
    commands.spawn((
        Banner,
        Text::new(""),
        label(32.0),
        Node {
            position_type: PositionType::Absolute,
            left: percent(30),
            top: percent(32),
            ..default()
        },
    ));
    commands.spawn((
        Text::new(HELP),
        label(15.0),
        panel(),
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(12),
            padding: UiRect::axes(px(10), px(4)),
            ..default()
        },
    ));
}
// ANCHOR_END: spawn_hud

fn seconds(ticks: u32) -> f32 {
    ticks as f32 / TICK_HZ as f32
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Running => "running",
        Mode::Airborne => "in the air",
        Mode::Sliding { ticks_left: 0 } => "crawling",
        Mode::Sliding { .. } => "sliding",
        Mode::Stumbling { .. } => "stumbling",
        Mode::Fallen => "fell",
        Mode::Finished => "finished",
    }
}

fn event_names(e: Events) -> String {
    let all = [
        (Events::JUMPED, "jump"),
        (Events::LANDED, "land"),
        (Events::HARD_LANDING, "hard landing!"),
        (Events::BRACED, "braced"),
        (Events::SLID, "slide"),
        (Events::BLOCKED, "blocked"),
        (Events::HEAD_BUMP, "head bump"),
        (Events::FELL, "fell"),
        (Events::FINISHED, "finish"),
    ];
    all.iter()
        .filter(|(f, _)| e.has(*f))
        .map(|(_, n)| *n)
        .collect::<Vec<_>>()
        .join(", ")
}

// ANCHOR: update_hud
fn update_hud(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    log: Res<EventLog>,
    source: Res<InputSource>,
    mut stats: Single<&mut Text, (With<Stats>, Without<Banner>)>,
    mut banner: Single<&mut Text, (With<Banner>, Without<Stats>)>,
) {
    let s = &run.current;
    let p = &active.track.params;
    let speed = s.vx.abs();
    let bar_len = 20;
    let filled = ((speed / p.run_speed) * bar_len as f32).round() as usize;
    let bar: String =
        "#".repeat(filled.min(bar_len)) + &"-".repeat(bar_len - filled.min(bar_len));
    // How far a jump started now would carry, by the formula (the debug view shows the
    // simulator's answer).
    let reach = if s.mode == Mode::Running {
        format!(
            "  a jump now carries ~{:.1} m",
            speed * 2.0 * p.jump_speed / p.gravity
        )
    } else {
        String::new()
    };
    let replay = if matches!(*source, InputSource::Replay(_)) {
        "  [replay]"
    } else {
        ""
    };
    let recent: Vec<String> = log
        .0
        .iter()
        .rev()
        .take(4)
        .map(|(tick, e)| format!("  {:>6.2} s  {}", seconds(*tick), event_names(*e)))
        .collect();
    stats.0 = format!(
        "{}{replay}\n\
         time {:>6.2} s    x {:>6.1} / {:.0} m\n\
         speed {:>4.1} m/s [{bar}]{reach}\n\
         {}\n\
         {}",
        active.course.name,
        seconds(s.tick),
        s.x,
        active.course.finish_x,
        speed,
        mode_name(s.mode),
        recent.join("\n"),
    );
    banner.0 = match run.summary.map(|r| r.outcome) {
        Some(Outcome::Finished) => {
            format!("Finished in {:.2} s - R to run again", seconds(s.tick))
        }
        Some(Outcome::Fell) => "Fell - R to try again".to_string(),
        _ => String::new(),
    };
}
// ANCHOR_END: update_hud
