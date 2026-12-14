//! The Dojo and the Labs (Step 7): lessons drawn from the referee's own numbers.
//!
//! F3 opens a window of tabs. The physics lessons (the Dojo) recompute when a slider
//! moves; they take a few thousand steps. The computer-science lessons (the Labs) run
//! searches and many replays, so they run as `Work`, off the frame. Every number comes
//! from `cc_lab`, which computes it with `cc-sim` and `cc-solve`.

use std::str::FromStr;
use std::sync::LazyLock;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use cc_lab::dojo::{self, Energy, Jump, Swing};
use cc_lab::labs::{self, Attempt, Divergence, TimingMap, TimingSearch};
use cc_sim::{Course, Golden, Input, Tape, Track};
use cc_solve::{Limits, Search, Status, Strategy};
use egui_plot::{Legend, Line, Plot, PlotPoints, Points};

use crate::UnknownName;
use crate::run::{ActiveCourse, MAX_REPLAY_TICKS, Phase};
use crate::solver::SolveMode;
use crate::work::Work;

// ANCHOR: state
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Jump,
    Swing,
    Energy,
    Search,
    Timing,
    Determinism,
}

/// The lessons' settings and results.
#[derive(Resource)]
struct Lab {
    tab: Tab,
    speed: f32,
    jump: Option<Jump>,
    swings: Vec<Swing>,
    height: f32,
    restitution: f32,
    energy: Vec<Energy>,
    search: Work<Vec<Attempt>>,
    attempts: Vec<Attempt>,
    timing: Work<(String, TimingMap)>,
    map: Option<(String, TimingMap)>,
    flip_tick: u32,
    flip_button: usize,
    divergence: Option<(String, Divergence)>,
}

impl Default for Lab {
    fn default() -> Self {
        Lab {
            tab: Tab::Jump,
            speed: 7.0,
            jump: None,
            swings: Vec::new(),
            height: 3.0,
            restitution: 0.8,
            energy: Vec::new(),
            search: Work::Idle,
            attempts: Vec::new(),
            timing: Work::Idle,
            map: None,
            // RIGHT let go for one tick, two seconds in: the flip that matters most.
            flip_tick: 200,
            flip_button: 2,
            divergence: None,
        }
    }
}
// ANCHOR_END: state

/// A tab by its name, for `--lab` and `&lab=`.
impl FromStr for Tab {
    type Err = UnknownName;

    fn from_str(name: &str) -> Result<Tab, UnknownName> {
        Ok(match name {
            "jump" => Tab::Jump,
            "swing" => Tab::Swing,
            "energy" => Tab::Energy,
            "search" => Tab::Search,
            "timing" => Tab::Timing,
            "determinism" => Tab::Determinism,
            _ => {
                let expected = "jump, swing, energy, search, timing or determinism";
                return Err(UnknownName::new(name, expected));
            }
        })
    }
}

/// The lab opens on this tab (scripts, screenshots), and starts its work if it has
/// any.
pub struct LabPlugin(pub Tab);

/// The tab of the first visit; later visits open on the tab that was left.
#[derive(Resource)]
struct OpenOn(Option<Tab>);

impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Lab>()
            .insert_resource(OpenOn(Some(self.0)))
            .add_systems(OnEnter(Phase::Lab), open)
            .add_systems(Update, forget)
            .add_systems(Update, (keys, poll).run_if(in_state(Phase::Lab)))
            .add_systems(EguiPrimaryContextPass, window.run_if(in_state(Phase::Lab)));
    }
}

/// Entering the lab the first time: the tab asked for, and its work started.
fn open(
    mut lab: ResMut<Lab>,
    mut on: ResMut<OpenOn>,
    active: Res<ActiveCourse>,
    mode: Res<SolveMode>,
) {
    let Some(tab) = on.0.take() else {
        return;
    };
    lab.tab = tab;
    match tab {
        Tab::Search if lab.attempts.is_empty() => {
            start_compare(&mut lab, &active.course, *mode)
        }
        Tab::Timing if lab.map.is_none() => {
            start_timing(&mut lab, &active.course, *mode)
        }
        _ => {}
    }
}

/// The Labs' results belong to the course they were computed on: a new course drops
/// them, and the work still running for the old one.
fn forget(active: Res<ActiveCourse>, mut lab: ResMut<Lab>) {
    if !active.is_changed() || active.is_added() {
        return;
    }
    lab.search = Work::Idle;
    lab.attempts.clear();
    lab.timing = Work::Idle;
    lab.map = None;
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<Phase>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next.set(Phase::Menu);
    }
}

fn poll(mut lab: ResMut<Lab>) {
    if let Some(found) = lab.search.poll() {
        lab.attempts = found;
    }
    if let Some(found) = lab.timing.poll() {
        lab.map = Some(found);
    }
}

/// (x, y) points, for a plot.
fn plot_points(points: impl Iterator<Item = (f32, f32)>) -> PlotPoints<'static> {
    points.map(|(x, y)| [f64::from(x), f64::from(y)]).collect()
}

/// A line of (x, y) points.
fn line(name: &str, points: impl Iterator<Item = (f32, f32)>) -> Line<'static> {
    Line::new(name, plot_points(points))
}

// ANCHOR: window
fn window(
    mut contexts: EguiContexts,
    mut lab: ResMut<Lab>,
    active: Res<ActiveCourse>,
    mode: Res<SolveMode>,
    mut next: ResMut<NextState<Phase>>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    egui::Window::new("Dojo and Labs")
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .default_size([900.0, 560.0])
        .collapsible(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Dojo:");
                ui.selectable_value(&mut lab.tab, Tab::Jump, "Gap jump");
                ui.selectable_value(&mut lab.tab, Tab::Swing, "Rope swing");
                ui.selectable_value(&mut lab.tab, Tab::Energy, "Stored energy");
                ui.separator();
                ui.label("Labs:");
                ui.selectable_value(&mut lab.tab, Tab::Search, "Search");
                ui.selectable_value(&mut lab.tab, Tab::Timing, "Timing");
                ui.selectable_value(&mut lab.tab, Tab::Determinism, "Determinism");
                if ui.button("Back (Esc)").clicked() {
                    next.set(Phase::Menu);
                }
            });
            ui.separator();
            match lab.tab {
                Tab::Jump => jump_tab(ui, &mut lab),
                Tab::Swing => swing_tab(ui, &mut lab),
                Tab::Energy => energy_tab(ui, &mut lab),
                Tab::Search => search_tab(ui, &mut lab, &active.course, *mode),
                Tab::Timing => timing_tab(ui, &mut lab, &active.course, *mode),
                Tab::Determinism => determinism_tab(ui, &mut lab),
            }
        });
    Ok(())
}
// ANCHOR_END: window

// ANCHOR: jump_tab
fn jump_tab(ui: &mut egui::Ui, lab: &mut Lab) {
    let changed = ui
        .add(
            egui::Slider::new(&mut lab.speed, 1.0..=7.0).text("speed at take-off, m/s"),
        )
        .changed();
    if changed || lab.jump.is_none() {
        lab.jump = Some(dojo::jump(lab.speed));
    }
    let Some(jump) = &lab.jump else {
        return;
    };
    ui.label(
        "The referee's flight (120 Hz) against the parabola, and the referee's \
         integration rule at other steps. Errors in mm: apex, range.",
    );
    ui.horizontal(|ui| {
        for (hz, flight) in &jump.steps {
            let (apex, range) = dojo::errors(flight, lab.speed);
            ui.label(format!(
                "{hz:>3} Hz: {:+.1}, {:+.1}",
                apex * 1000.0,
                range * 1000.0
            ));
        }
    });
    Plot::new("jump")
        .legend(Legend::default())
        .data_aspect(1.0)
        .show(ui, |plot| {
            plot.line(line(
                "parabola",
                jump.parabola.iter().map(|point| (point.x, point.y)),
            ));
            for (hz, flight) in &jump.steps {
                if *hz == 30 {
                    let points = flight.iter().map(|point| (point.x, point.y));
                    plot.line(line("30 Hz", points));
                }
            }
            let referee =
                plot_points(jump.referee.iter().map(|point| (point.x, point.y)));
            plot.points(Points::new("referee", referee).radius(1.5));
        });
}
// ANCHOR_END: jump_tab

fn swing_tab(ui: &mut egui::Ui, lab: &mut Lab) {
    if lab.swings.is_empty() {
        lab.swings = (1..=8_u16)
            .map(|i| dojo::swing(0.15 * f32::from(i), 3.0))
            .collect();
    }
    ui.label(
        "A rope's period against the amplitude: the referee (with its air drag), \
         the small-angle formula 2pi sqrt(L/g), and the exact period \
         4 sqrt(L/g) K(sin(a/2)).",
    );
    let deg = |a: f32| a.to_degrees();
    Plot::new("swing")
        .legend(Legend::default())
        .show(ui, |plot| {
            plot.line(line(
                "referee",
                lab.swings.iter().map(|s| (deg(s.amplitude), s.referee)),
            ));
            plot.line(line(
                "small angle",
                lab.swings.iter().map(|s| (deg(s.amplitude), s.small_angle)),
            ));
            plot.line(line(
                "exact",
                lab.swings.iter().map(|s| (deg(s.amplitude), s.exact)),
            ));
        });
}

fn energy_tab(ui: &mut egui::Ui, lab: &mut Lab) {
    let changed = ui
        .add(egui::Slider::new(&mut lab.height, 0.5..=6.0).text("drop height, m"))
        .changed()
        | ui.add(
            egui::Slider::new(&mut lab.restitution, 0.3..=1.0).text("restitution"),
        )
        .changed();
    if changed || lab.energy.is_empty() {
        lab.energy = dojo::bounce(lab.height, lab.restitution, 5.0);
    }
    ui.label(
        "Energy per kilogram of a body dropped on a trampoline: kinetic, potential and \
         their sum. Each bounce keeps restitution^2 of it, never less than the bed's \
         minimum bounce.",
    );
    Plot::new("energy")
        .legend(Legend::default())
        .show(ui, |plot| {
            plot.line(line("kinetic", lab.energy.iter().map(|e| (e.t, e.kinetic))));
            plot.line(line(
                "potential",
                lab.energy.iter().map(|e| (e.t, e.potential)),
            ));
            plot.line(line("total", lab.energy.iter().map(|e| (e.t, e.total()))));
        });
}

// ANCHOR: search_tab
fn start_compare(lab: &mut Lab, course: &Course, mode: SolveMode) {
    let mut comparison = labs::Comparison::new(course, 500_000, 4_000);
    lab.search = Work::start(mode, move |budget| {
        comparison.run(budget).map(<[Attempt]>::to_vec)
    });
}

fn search_tab(ui: &mut egui::Ui, lab: &mut Lab, course: &Course, mode: SolveMode) {
    ui.horizontal(|ui| {
        let busy = lab.search.busy();
        if ui
            .add_enabled(!busy, egui::Button::new("Compare on this course"))
            .clicked()
        {
            start_compare(lab, course, mode);
        }
        if busy {
            ui.spinner();
        }
    });
    for a in &lab.attempts {
        let route = a.ticks.map_or("no route".to_string(), |t| {
            format!("{:.3} s", cc_sim::seconds(t))
        });
        ui.label(format!(
            "{:<22} {:>8} expanded  route {route}",
            a.strategy.to_string(),
            a.stats.expanded
        ));
    }
    Plot::new("explored")
        .legend(Legend::default())
        .show(ui, |plot| {
            for a in &lab.attempts {
                let points = plot_points(
                    a.explored
                        .iter()
                        .map(|&(tick, x)| (cc_sim::seconds(tick), x)),
                );
                plot.points(Points::new(a.strategy.to_string(), points).radius(1.0));
            }
        });
}
// ANCHOR_END: search_tab

fn start_timing(lab: &mut Lab, course: &Course, mode: SolveMode) {
    // A quick search for a route, then the map, a row per slice.
    let track = Track::new(course);
    let mut search = Search::new(&track, Strategy::QUICK, Limits::default());
    let mut map: Option<(u32, TimingSearch)> = None;
    lab.timing = Work::start(mode, move |budget| {
        if let Some((ticks, rows)) = &mut map {
            let done = rows.run()?.clone();
            let what = format!("route {:.3} s", cc_sim::seconds(*ticks));
            return Some((what, done));
        }
        match search.run(budget).clone() {
            Status::Searching => None,
            Status::Solved(route) => {
                match TimingSearch::new(&track, &route.plan, 0, 1, 40) {
                    Some(rows) => {
                        map = Some((route.ticks, rows));
                        None
                    }
                    None => Some((
                        "the route has fewer than two presses".into(),
                        TimingMap::default(),
                    )),
                }
            }
            _ => Some(("no route".into(), TimingMap::default())),
        }
    });
}

fn timing_tab(ui: &mut egui::Ui, lab: &mut Lab, course: &Course, mode: SolveMode) {
    let busy = lab.timing.busy();
    if ui
        .add_enabled(!busy, egui::Button::new("Map the first two presses"))
        .clicked()
    {
        start_timing(lab, course, mode);
    }
    if busy {
        ui.spinner();
    }
    let Some((what, map)) = &lab.map else {
        return;
    };
    ui.label(format!(
        "{what}. The route's first two presses, each moved by up to 40 ticks: green, \
         the soonest finish on the map; toward orange, later; dark, no finish."
    ));
    paint_map(ui, map);
}

// ANCHOR: paint_map
/// The map painted cell by cell: dark where the run does not finish, green where it
/// finishes in the fastest time on the map, through yellow to orange the later it
/// finishes. The route's own presses are the outlined cell in the middle.
fn paint_map(ui: &mut egui::Ui, map: &TimingMap) {
    let (Some(&lo), Some(&hi)) = (map.offsets.first(), map.offsets.last()) else {
        return;
    };
    let n = map.offsets.len();
    let finishes = || map.cells.iter().flatten().flatten().copied();
    let best = finishes().min().unwrap_or(0);
    let worst = finishes().max().unwrap_or(1);
    let side =
        (ui.available_height().min(ui.available_width() - 160.0) - 30.0).max(100.0);
    let cell = side / n as f32;
    let size = egui::vec2(side + 160.0, side + 24.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let origin = rect.min;
    for (i, row) in map.cells.iter().enumerate() {
        for (j, outcome) in row.iter().enumerate() {
            let color = match outcome {
                None => egui::Color32::from_rgb(28, 30, 36),
                Some(t) => {
                    let late = (t - best) as f32 / (worst - best).max(1) as f32;
                    let red = (60.0 + 190.0 * late.sqrt()) as u8;
                    let green = (200.0 - 110.0 * late) as u8;
                    egui::Color32::from_rgb(red, green, 70)
                }
            };
            let min = origin + egui::vec2(j as f32 * cell, i as f32 * cell);
            let square = egui::Rect::from_min_size(min, egui::vec2(cell, cell));
            painter.rect_filled(square, 0.0, color);
        }
    }
    let middle = (n / 2) as f32 * cell;
    let mark = egui::Rect::from_min_size(
        origin + egui::vec2(middle, middle),
        egui::vec2(cell, cell),
    );
    let stroke = egui::Stroke::new(1.5, egui::Color32::WHITE);
    painter.rect_stroke(mark, 0.0, stroke, egui::StrokeKind::Outside);
    let text = |at: egui::Vec2, s: String| {
        let font = egui::FontId::proportional(13.0);
        painter.text(
            origin + at,
            egui::Align2::LEFT_TOP,
            s,
            font,
            egui::Color32::LIGHT_GRAY,
        );
    };
    text(
        egui::vec2(0.0, side + 4.0),
        format!("second press: {lo:+} ticks (left) to {hi:+} (right)"),
    );
    text(
        egui::vec2(side + 8.0, 0.0),
        format!("first press:\n{lo:+} ticks (top)"),
    );
    text(
        egui::vec2(side + 8.0, side - 36.0),
        format!("first press:\n{hi:+} ticks (bottom)"),
    );
}
// ANCHOR_END: paint_map

// ANCHOR: determinism_tab
/// The golden training run and its course, both compiled in: the tape was recorded on
/// exactly this course (a file in `assets/courses/` may have been edited since).
static GOLDEN: LazyLock<(Track, Tape)> = LazyLock::new(|| {
    let golden: Golden = ron::from_str(include_str!(
        "../../cc-sim/tests/golden/training.golden.ron"
    ))
    .expect("the golden file parses");
    let course = crate::builtin_course("training").expect("training is built in");
    (Track::new(course), golden.tape)
});

/// The buttons the determinism lab can flip.
const FLIPS: [(&str, Input); 3] = [
    ("JUMP", Input::JUMP),
    ("DOWN", Input::DOWN),
    ("RIGHT", Input::RIGHT),
];

fn determinism_tab(ui: &mut egui::Ui, lab: &mut Lab) {
    let mut changed = ui
        .add(egui::Slider::new(&mut lab.flip_tick, 0..=1400).text("tick"))
        .changed();
    ui.horizontal(|ui| {
        ui.label("flip:");
        for (i, (name, _)) in FLIPS.iter().enumerate() {
            changed |= ui
                .selectable_value(&mut lab.flip_button, i, *name)
                .changed();
        }
    });
    if changed || lab.divergence.is_none() {
        let (track, golden) = &*GOLDEN;
        let (name, button) = FLIPS[lab.flip_button];
        let flipped = labs::flip(golden, lab.flip_tick, button);
        let d = labs::diverge(track, golden, &flipped, MAX_REPLAY_TICKS);
        let what = format!("{name} flipped on tick {}", lab.flip_tick);
        lab.divergence = Some((what, d));
    }
    let Some((what, d)) = &lab.divergence else {
        return;
    };
    let same = d.hashes.0 == d.hashes.1;
    ui.label(format!(
        "The golden training run, and the same run with {what}. Final hashes \
         {:016x} and {:016x}: {}. First different tick: {}. Ends (tick, finished): \
         {:?} and {:?}.",
        d.hashes.0,
        d.hashes.1,
        if same { "equal" } else { "different" },
        d.first.map_or("none".to_string(), |t| t.to_string()),
        d.ends[0],
        d.ends[1],
    ));
    Plot::new("divergence").show(ui, |plot| {
        plot.line(line(
            "distance between the runs, m",
            d.distance.iter().map(|&(t, dx)| (cc_sim::seconds(t), dx)),
        ));
    });
}
// ANCHOR_END: determinism_tab
