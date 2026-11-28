//! Text on screen: time, speed and state; the ghost; recent events; how to play. The
//! banner and the menu belong to the game's phases (`flow.rs`).

use bevy::prelude::*;
use cc_sim::{Events, Hand, Mode, Piece, seconds};

use crate::keyboard::HELP;
use crate::run::{ActiveCourse, EventLog, Ghost, InputSource, Run};
use crate::solver::Verdict;

#[derive(Component)]
struct Stats;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_hud)
            .add_systems(Update, update_hud);
    }
}

// ANCHOR: label_panel
/// Bevy's built-in font covers ASCII only, so the HUD sticks to it.
pub(crate) fn label(size: f32) -> (TextFont, TextColor) {
    (
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(Color::srgb(0.97, 0.97, 0.98)),
    )
}

pub(crate) fn panel() -> BackgroundColor {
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

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Running => "running",
        Mode::Airborne => "in the air",
        Mode::Sliding { ticks_left: 0 } => "crawling",
        Mode::Sliding { .. } => "sliding",
        Mode::Stumbling { .. } => "stumbling",
        Mode::Fallen => "fell",
        Mode::Finished => "finished",
        Mode::WallRun => "running up the wall",
        Mode::Hanging {
            hand: Hand::Left, ..
        } => "hanging (Q)",
        Mode::Hanging { .. } => "hanging (E)",
        Mode::Ledge { .. } => "pulling up",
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
        (Events::WALL_RUN, "wall run"),
        (Events::GRABBED, "grab"),
        (Events::RELEASED, "let go"),
        (Events::CLIMBED, "up"),
        (Events::BOUNCED, "bounce"),
        (Events::HIT, "hit!"),
    ];
    all.into_iter()
        .filter(|&(flag, _)| e.has(flag))
        .map(|(_, name)| name)
        .collect::<Vec<_>>()
        .join(", ")
}

// ANCHOR: update_hud
fn update_hud(
    run: Res<Run>,
    active: Res<ActiveCourse>,
    log: Res<EventLog>,
    source: Res<InputSource>,
    ghost: Res<Ghost>,
    verdict: Res<Verdict>,
    mut stats: Single<&mut Text, With<Stats>>,
) {
    let s = &run.current;
    let p = &active.track.params;
    let speed = s.vx.abs();
    let bar_len = 20u8;
    let filled = (((speed / p.run_speed) * f32::from(bar_len)).round() as usize)
        .min(bar_len.into());
    let bar = "#".repeat(filled) + &"-".repeat(usize::from(bar_len) - filled);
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
    // ANCHOR: warped_hint
    // The next warped wall within 30 m, and the run it takes, by the formula.
    let warped = active
        .course
        .pieces
        .iter()
        .filter_map(|piece| match *piece {
            Piece::WarpedWall { x0, top, .. } if x0 > s.x && x0 - s.x < 30.0 => {
                Some((x0, top))
            }
            _ => None,
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|_| s.mode == Mode::Running)
        .map(|(_, top)| {
            let height = top - s.y;
            let lip = match (
                p.wall_run_speed_needed(height, false),
                p.wall_run_speed_needed(height, true),
            ) {
                (Some(run), Some(jump)) => {
                    format!("reach the lip at {run:.1} m/s, or {jump:.1} with a jump")
                }
                (None, Some(jump)) => {
                    format!("reach the lip only with a jump, at {jump:.1} m/s")
                }
                _ => "the lip is out of reach".to_string(),
            };
            format!("\nwarped wall {height:.1} m: {lip}")
        })
        .unwrap_or_default();
    // ANCHOR_END: warped_hint
    let replay = if matches!(*source, InputSource::Replay(_)) {
        "  [replay]"
    } else {
        ""
    };
    // ANCHOR: ghost_hud
    // Where the ghost is: ahead or behind, or its time once it has finished.
    let ghost = match &ghost.0 {
        Some(g) if g.current.mode == Mode::Finished => {
            format!("\nghost finished in {:.2} s", seconds(g.current.tick))
        }
        Some(g) if g.current.mode == Mode::Fallen => "\nghost fell".to_string(),
        Some(g) => {
            let gap = g.current.x - s.x;
            let side = if gap >= 0.0 { "ahead" } else { "behind" };
            format!("\nghost {:.1} m {side}", gap.abs())
        }
        None => String::new(),
    };
    // ANCHOR_END: ghost_hud
    let recent: Vec<String> = log
        .0
        .iter()
        .rev()
        .take(4)
        .map(|&(tick, e)| format!("  {:>6.2} s  {}", seconds(tick), event_names(e)))
        .collect();
    stats.0 = format!(
        "{}{replay}\n\
         time {:>6.2} s    x {:>6.1} / {:.0} m\n\
         speed {:>4.1} m/s [{bar}]{reach}{warped}{ghost}\n\
         {}\n\
         {}\n\
         {}",
        crate::display_name(&active.course),
        seconds(s.tick),
        s.x,
        active.course.finish_x,
        speed,
        verdict_line(&verdict),
        mode_name(s.mode),
        recent.join("\n"),
    );
}

// ANCHOR: verdict_line
/// The solver's verdict in one line (Step 5).
pub fn verdict_line(verdict: &Verdict) -> String {
    match verdict {
        Verdict::Idle => String::new(),
        Verdict::Searching { expanded } => {
            format!("solver: searching ({expanded} nodes)")
        }
        Verdict::Measuring { route, .. } => format!(
            "solver: fastest {:.2} s; measuring the windows",
            seconds(route.ticks)
        ),
        Verdict::Solved { route, windows, .. } => {
            let hardest = cc_solve::difficulty(windows).map_or(String::new(), |d| {
                format!(
                    ", hardest press {} ms",
                    d.narrowest * 1000 / cc_sim::TICK_HZ
                )
            });
            format!("solver: fastest {:.2} s{hardest}", seconds(route.ticks))
        }
        Verdict::NoRoute { farthest, .. } => {
            format!("solver: no route; stuck at x = {farthest:.1} m")
        }
    }
}
// ANCHOR_END: verdict_line
// ANCHOR_END: update_hud
