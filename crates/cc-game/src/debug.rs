//! The debug view (Tab): hitbox, velocity, and where the run goes next.
//!
//! The prediction is the simulator itself: the current state is cloned and stepped
//! ahead, the same way the solver will search (Step 5). Two futures are drawn: keep
//! holding what you hold now, and jump now (or, hanging, let go now). The original
//! game found that showing where a jump lands helps players without spoiling the
//! course. A circle shows the arm's reach around the shoulder.

use bevy::prelude::*;
use cc_sim::{
    Events, Input, Mode, SimState, Track, hold_in_reach, ledge_in_reach, step,
};

use crate::run::{ActiveCourse, HeldInput, InputSource, Run};
use crate::view::PlayerView;

// ANCHOR: settings
/// How far ahead the prediction looks: 1.5 s.
const PREDICT_TICKS: usize = 180;
/// Draw the debug lines a little in front of the lane, toward the camera.
const Z: f32 = 0.9;

#[derive(Resource)]
pub struct DebugView {
    pub enabled: bool,
}

impl Default for DebugView {
    fn default() -> Self {
        DebugView { enabled: true }
    }
}

pub struct DebugPlugin;

impl Plugin for DebugPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugView>()
            .add_systems(Update, draw_debug.run_if(|d: Res<DebugView>| d.enabled));
    }
}
// ANCHOR_END: settings

// ANCHOR: predict
struct Prediction {
    path: Vec<Vec3>,
    landings: Vec<Vec3>,
    ok: bool,
}

/// Step a copy of the run ahead, holding `held` (after `first` for one tick).
fn predict(track: &Track, start: &SimState, first: Input, held: Input) -> Prediction {
    let mut s = start.clone();
    let h = track.params.body_height * 0.5;
    let mut path = vec![Vec3::new(s.x, s.y + h, Z)];
    let mut landings = Vec::new();
    let mut ok = true;
    let inputs = std::iter::once(first).chain(std::iter::repeat(held));
    for input in inputs.take(PREDICT_TICKS) {
        step(track, &mut s, input);
        path.push(Vec3::new(s.x, s.y + s.height(track) * 0.5, Z));
        if s.events.has(Events::LANDED) {
            landings.push(Vec3::new(s.x, s.y, Z));
        }
        let stopped = s.events.has(Events::BLOCKED) && s.mode == Mode::Running;
        if stopped || s.events.has(Events::HIT) || s.mode == Mode::Fallen {
            ok = false;
            break;
        }
        if s.mode.is_final() {
            break;
        }
    }
    Prediction { path, landings, ok }
}
// ANCHOR_END: predict

// ANCHOR: draw_debug
fn draw_debug(
    mut gizmos: Gizmos,
    run: Res<Run>,
    active: Res<ActiveCourse>,
    source: Res<InputSource>,
    held: Res<HeldInput>,
    player: Single<&Transform, With<PlayerView>>,
) {
    let track = &active.track;
    let p = &track.params;
    let s = &run.current;
    let at = player.translation;

    // ANCHOR: draw_body
    // Hitbox, as the simulator sees it.
    let height = s.height(track);
    let center = Vec3::new(at.x, at.y + height * 0.5, Z);
    gizmos.rect(
        Isometry3d::from_translation(center),
        Vec2::new(p.body_width, height),
        Color::srgb(1.0, 1.0, 1.0),
    );

    // Velocity, 0.25 s worth.
    if s.vx != 0.0 || s.vy != 0.0 {
        gizmos.arrow(
            center,
            center + Vec3::new(s.vx, s.vy, 0.0) * 0.25,
            Color::srgb(0.2, 0.4, 1.0),
        );
    }
    // ANCHOR_END: draw_body

    if s.mode.is_final() {
        return;
    }
    // ANCHOR: draw_reach
    // The arm's reach around the shoulder: green when a hold or a ledge is in it.
    let (sx, sy) = s.shoulder(track);
    let (dx, dy) = (at.x - s.x, at.y - s.y);
    let shoulder = Vec3::new(sx + dx, sy + dy, Z);
    let hold = hold_in_reach(track, s).map(|i| {
        let h = track.holds[usize::from(i)];
        // The nearest point of the hold, as the simulator measures it.
        Vec3::new(h.x, sy.clamp(h.y - h.length, h.y), Z)
    });
    let ledge = ledge_in_reach(track, s).map(|l| Vec3::new(l.x, l.y, Z));
    let target = hold.or(ledge);
    let reach_color = if target.is_some() {
        Color::srgb(0.2, 0.9, 0.4)
    } else {
        Color::srgba(0.8, 0.8, 0.8, 0.35)
    };
    gizmos.circle(
        Isometry3d::from_translation(shoulder),
        p.arm_reach,
        reach_color,
    );
    if let Some(t) = target {
        gizmos.line(shoulder, t, reach_color);
        gizmos.circle(Isometry3d::from_translation(t), 0.08, reach_color);
    }
    // ANCHOR_END: draw_reach

    // ANCHOR: draw_futures
    let held = source.input_at(s.tick, held.0);
    let keep = predict(track, s, held, held);
    let good = Color::srgb(0.1, 0.75, 0.3);
    let bad = Color::srgb(0.95, 0.2, 0.15);
    gizmos.linestrip(keep.path, if keep.ok { good } else { bad });
    for l in keep.landings {
        gizmos.circle(Isometry3d::from_translation(l), 0.15, good);
    }

    // "Jump now": only meaningful when a press would start a jump. Hanging, the
    // other future is "let go now".
    let can_jump =
        s.mode == Mode::Running || (s.mode == Mode::Airborne && s.coyote > 0);
    let other = if s.mode.is_attached() {
        Some(held.without(Input::GRAB_L | Input::GRAB_R))
    } else if can_jump && !held.has(Input::JUMP) {
        Some(held | Input::JUMP)
    } else {
        None
    };
    if let Some(first) = other {
        let rest = first.without(Input::JUMP);
        let jump = predict(track, s, first, rest);
        let color = if jump.ok {
            Color::srgb(1.0, 0.85, 0.2)
        } else {
            Color::srgb(1.0, 0.5, 0.3)
        };
        gizmos.linestrip(jump.path, color.with_alpha(0.8));
        for l in jump.landings {
            gizmos.circle(Isometry3d::from_translation(l), 0.25, color);
        }
    }
    // ANCHOR_END: draw_futures
}
// ANCHOR_END: draw_debug
