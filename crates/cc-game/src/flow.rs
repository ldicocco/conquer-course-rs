//! The game around a run (Step 4): the menu, the countdown, the results, best runs,
//! the ghost and share links.
//!
//! Nothing here decides anything about a run. Times come from the referee: from
//! [`Run`] as it is stepped, and from [`GhostRun::new`], which replays a tape before
//! its time is shown. This module only chooses which course to play, which run to
//! race, and which runs to keep.

use std::time::Duration;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use cc_share::{CourseRef, Link};
use cc_sim::{Course, Outcome, RunSummary, Tape, Track, seconds};
use leafwing_input_manager::prelude::ActionState;

use crate::hud::{label, panel};
use crate::keyboard::{Action, ReadKeys};
use crate::run::{
    ActiveCourse, Ghost, GhostOrigin, GhostRun, InputSource, Phase, Run, RunEnded,
};
use crate::solver::Verdict;
use crate::store::{self, Store};

// ANCHOR: settings
#[derive(Resource, Clone, Debug)]
pub struct FlowSettings {
    pub store: Store,
    /// Printed in front of a share link's query string (natively; in a browser the
    /// link is the page's own address).
    pub share_base: String,
    /// Shown in the menu, e.g. why a link could not be used.
    pub notice: Option<String>,
}

/// Your fastest finished run on the active course, as the referee timed it.
#[derive(Resource, Default)]
pub struct Records {
    pub best: Option<(Tape, RunSummary)>,
    /// The record the run that just ended set, if it set one.
    pub new_best: Option<NewBest>,
}

/// A record set by a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewBest {
    /// The first finish on this course.
    First,
    /// Faster than the best before, `previous` ticks.
    Faster { previous: u32 },
}

/// The countdown before a run: three beats.
const BEAT: Duration = Duration::from_millis(500);

#[derive(Resource)]
struct Countdown(Timer);

/// The menu: the built-in courses, and the course from a link or a file if there is
/// one (`custom`, listed first). Since Step 9, also the server's community list, after
/// the built-in courses.
#[derive(Resource, Default)]
pub(crate) struct Menu {
    cursor: usize,
    custom: Option<Course>,
    /// Shared courses that someone besides their author has finished (`board.rs`
    /// fills it from the server, after checking each one).
    pub(crate) community: Vec<Course>,
    /// Your best time on each entry, in ticks; refreshed on entering the menu.
    best: Vec<Option<u32>>,
}
// ANCHOR_END: settings

#[derive(Component)]
struct Banner;

#[derive(Component)]
struct Screen;

/// The screen's text, and whether it is shown at all.
type ScreenText<'w, 's> = Single<
    'w,
    's,
    (&'static mut Text, &'static mut Visibility),
    (With<Screen>, Without<Banner>),
>;

// ANCHOR: plugin
pub struct FlowPlugin(pub FlowSettings);

impl Plugin for FlowPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0.clone())
            .init_resource::<Records>()
            .init_resource::<Menu>()
            .insert_resource(Countdown(Timer::new(BEAT * 3, TimerMode::Once)))
            .add_systems(Startup, (spawn_screens, set_up_menu, load_records).chain())
            .add_systems(PreUpdate, phase_keys.after(ReadKeys))
            .add_systems(OnEnter(Phase::Menu), refresh_menu)
            .add_systems(OnEnter(Phase::Countdown), |mut c: ResMut<Countdown>| {
                c.0.reset();
            })
            .add_systems(
                Update,
                (
                    count_down.run_if(in_state(Phase::Countdown)),
                    keep_records,
                    draw_screens,
                )
                    .chain(),
            );
    }
}
// ANCHOR_END: plugin

// ANCHOR: load_best
/// A best run kept by the store, if it decodes, belongs to this course and, replayed
/// by the referee, finishes. Anything else is ignored: the store is outside the game.
fn load_best(store: &Store, course: &Course) -> Option<(Tape, RunSummary)> {
    let fingerprint = course.fingerprint();
    let tape = cc_share::decode_tape(&store.load(fingerprint)?).ok()?;
    let ghost = GhostRun::new(&Track::new(course), tape, GhostOrigin::Best).ok()?;
    (ghost.summary.outcome == Outcome::Finished).then_some((ghost.tape, ghost.summary))
}
// ANCHOR_END: load_best

// ANCHOR: ghost_rule
/// The ghost is the run to beat: the fastest finished run known for this course,
/// yours or a shared one. A ghost from `--ghost` is kept as it is (it was asked for).
/// The solver's ideal run (Step 5) only stands in until you have a run of your own.
pub(crate) fn faster(ghost: Option<&GhostRun>, ticks: u32) -> bool {
    let Some(g) = ghost else {
        return true;
    };
    match g.origin {
        GhostOrigin::File => false,
        GhostOrigin::Ideal => true,
        GhostOrigin::Best | GhostOrigin::Shared | GhostOrigin::Board => {
            g.summary.outcome != Outcome::Finished || ticks < g.summary.ticks
        }
    }
}
// ANCHOR_END: ghost_rule

/// The link to a run on the active course: by name if it is built in, carried in the
/// link otherwise.
fn share_link(active: &ActiveCourse, tape: Option<&Tape>) -> Link {
    let course = match active.builtin {
        Some(name) => CourseRef::Named(name.to_string()),
        None => CourseRef::Inline(active.course.clone()),
    };
    Link {
        course,
        tape: tape.cloned(),
    }
}

/// The address bar (in a browser) holds the course and the ghost's run.
pub(crate) fn publish(active: &ActiveCourse, ghost: &Ghost) {
    let tape = ghost.0.as_ref().map(|g| &g.tape);
    store::show_in_address_bar(&share_link(active, tape).to_string());
}

// ANCHOR: load_records
/// At start-up: your best on this course, and the ghost if none was given.
fn load_records(
    settings: Res<FlowSettings>,
    active: Res<ActiveCourse>,
    mut records: ResMut<Records>,
    mut ghost: ResMut<Ghost>,
) {
    records.best = load_best(&settings.store, &active.course);
    if let Some((tape, summary)) = &records.best
        && faster(ghost.0.as_ref(), summary.ticks)
        && let Ok(best) = GhostRun::new(&active.track, tape.clone(), GhostOrigin::Best)
    {
        ghost.0 = Some(best);
    }
    publish(&active, &ghost);
}
// ANCHOR_END: load_records

/// The menu lists the course being played first when it is not a built-in one.
fn set_up_menu(active: Res<ActiveCourse>, mut menu: ResMut<Menu>) {
    if active.builtin.is_none() {
        menu.custom = Some(active.course.clone());
    }
    let builtin = crate::builtin_courses();
    menu.cursor = active
        .builtin
        .and_then(|name| builtin.iter().position(|(n, _)| *n == name))
        .map_or(0, |i| i + usize::from(menu.custom.is_some()));
}

impl Menu {
    fn len(&self) -> usize {
        usize::from(self.custom.is_some()) + crate::BUILTIN.len() + self.community.len()
    }

    /// The course at `index`, and its name in the list.
    fn entry(&self, index: usize) -> (Course, String) {
        if let (Some(course), 0) = (&self.custom, index) {
            return (course.clone(), crate::display_name(course));
        }
        let i = index - usize::from(self.custom.is_some());
        match crate::builtin_courses().get(i) {
            Some((_, course)) => (course.clone(), course.name.clone()),
            None => {
                let course = &self.community[i - crate::BUILTIN.len()];
                (course.clone(), crate::display_name(course))
            }
        }
    }
}

fn refresh_menu(settings: Res<FlowSettings>, mut menu: ResMut<Menu>) {
    menu.best = (0..menu.len())
        .map(|i| load_best(&settings.store, &menu.entry(i).0).map(|(_, s)| s.ticks))
        .collect();
}

// ANCHOR: switch
/// Everything a change of course replaces. The World Editor uses it too (Step 6).
#[derive(SystemParam)]
pub(crate) struct Switch<'w> {
    settings: Res<'w, FlowSettings>,
    active: ResMut<'w, ActiveCourse>,
    run: ResMut<'w, Run>,
    ghost: ResMut<'w, Ghost>,
    records: ResMut<'w, Records>,
}

impl Switch<'_> {
    pub(crate) fn active(&self) -> &ActiveCourse {
        &self.active
    }

    pub(crate) fn store(&self) -> &Store {
        &self.settings.store
    }

    /// Play `course` from now on: a fresh run, your best on it, and that as the ghost.
    pub(crate) fn to(&mut self, course: Course) {
        *self.active = ActiveCourse::new(course);
        *self.run = Run::new(&self.active.track);
        let best = load_best(&self.settings.store, &self.active.course);
        self.ghost.0 = best.clone().and_then(|(tape, _)| {
            GhostRun::new(&self.active.track, tape, GhostOrigin::Best).ok()
        });
        self.records.best = best;
        self.records.new_best = None;
        publish(&self.active, &self.ghost);
    }
}
// ANCHOR_END: switch

// ANCHOR: phase_keys
/// The keys that move between phases. In `PreUpdate`, so a phase set here applies in
/// the same frame, before the fixed loop.
fn phase_keys(
    actions: Single<&ActionState<Action>>,
    phase: Res<State<Phase>>,
    mut next: ResMut<NextState<Phase>>,
    mut menu: ResMut<Menu>,
    source: Res<InputSource>,
    mut switch: Switch,
) {
    let pressed = |action| actions.just_pressed(&action);
    match phase.get() {
        Phase::Menu => {
            // A replay belongs to its course: no choosing then.
            let live = matches!(*source, InputSource::Live);
            let step = match (pressed(Action::MenuUp), pressed(Action::MenuDown)) {
                (true, false) if live => Some(menu.len() - 1),
                (false, true) if live => Some(1),
                _ => None,
            };
            if let Some(step) = step {
                menu.cursor = (menu.cursor + step) % menu.len();
                let (course, _) = menu.entry(menu.cursor);
                switch.to(course);
            }
            if pressed(Action::Start) {
                next.set(Phase::Countdown);
            } else if pressed(Action::Edit) && live {
                next.set(Phase::Edit);
            } else if pressed(Action::Lab) {
                next.set(Phase::Lab);
            }
        }
        Phase::Countdown | Phase::Running => {
            if pressed(Action::Back) {
                next.set(Phase::Menu);
            } else if pressed(Action::Restart) {
                next.set(Phase::Countdown);
            }
        }
        Phase::Ended => {
            if pressed(Action::Back) {
                next.set(Phase::Menu);
            } else if pressed(Action::Restart) || pressed(Action::Start) {
                next.set(Phase::Countdown);
            } else if pressed(Action::Share) {
                print_link(&switch.settings, &switch.active, &switch.ghost);
            } else if pressed(Action::Edit) && matches!(*source, InputSource::Live) {
                next.set(Phase::Edit);
            }
        }
        // The editor and the lab read their own keys, so that typing in their panels
        // is not a command.
        Phase::Edit | Phase::Lab => {}
    }
}
// ANCHOR_END: phase_keys

fn print_link(settings: &FlowSettings, active: &ActiveCourse, ghost: &Ghost) {
    let tape = ghost.0.as_ref().map(|g| &g.tape);
    let link = share_link(active, tape);
    println!("share link: {}{link}", settings.share_base);
}

fn count_down(
    time: Res<Time>,
    mut countdown: ResMut<Countdown>,
    mut next: ResMut<NextState<Phase>>,
) {
    if countdown.0.tick(time.delta()).is_finished() {
        next.set(Phase::Running);
    }
}

// ANCHOR: keep_records
/// When a live run finishes: a new best is kept, and a run faster than the ghost
/// becomes the ghost (and the link in the address bar).
fn keep_records(
    mut ended: MessageReader<RunEnded>,
    source: Res<InputSource>,
    settings: Res<FlowSettings>,
    active: Res<ActiveCourse>,
    run: Res<Run>,
    mut records: ResMut<Records>,
    mut ghost: ResMut<Ghost>,
) {
    for RunEnded(summary) in ended.read() {
        records.new_best = None;
        // A replay is not a new run, and only a finish has a time.
        if !matches!(*source, InputSource::Live) || summary.outcome != Outcome::Finished
        {
            continue;
        }
        let previous = records.best.as_ref().map(|(_, best)| best.ticks);
        if previous.is_none_or(|best| summary.ticks < best) {
            records.best = Some((run.tape.clone(), *summary));
            records.new_best = Some(
                previous
                    .map_or(NewBest::First, |previous| NewBest::Faster { previous }),
            );
            settings
                .store
                .save(active.track.fingerprint, &cc_share::encode_tape(&run.tape));
        }
        if faster(ghost.0.as_ref(), summary.ticks)
            && let Ok(mut you) =
                GhostRun::new(&active.track, run.tape.clone(), GhostOrigin::Best)
        {
            // Placed where the run ended, so it does not jump back to the start.
            you.prev = run.current.clone();
            you.current = run.current.clone();
            ghost.0 = Some(you);
            publish(&active, &ghost);
            print_link(&settings, &active, &ghost);
        }
    }
}
// ANCHOR_END: keep_records

// ANCHOR: spawn_screens
/// A large line in the middle (the banner) and a panel under it (the screen), both
/// below the stats panel, whose height grows with the event list.
fn spawn_screens(mut commands: Commands) {
    let centered = |top| Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: percent(top),
        justify_content: JustifyContent::Center,
        ..default()
    };
    commands.spawn(centered(28.0)).with_child((
        Banner,
        Text::new(""),
        label(44.0),
        TextLayout::justify(Justify::Center),
        // Light text over a light sky: a shadow keeps it readable.
        TextShadow {
            offset: Vec2::splat(3.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.7),
        },
    ));
    commands.spawn(centered(40.0)).with_child((
        Screen,
        Text::new(""),
        label(19.0),
        panel(),
        TextLayout::justify(Justify::Center),
        Node {
            padding: UiRect::axes(px(18), px(10)),
            ..default()
        },
    ));
}
// ANCHOR_END: spawn_screens

/// `+0.42 s` or `-0.42 s`: a time against another.
fn delta(ticks: u32, other: u32) -> String {
    format!("{:+.2} s", seconds(ticks) - seconds(other))
}

// ANCHOR: draw_screens
/// What the banner and the screen are drawn from.
#[derive(SystemParam)]
struct ScreenData<'w> {
    phase: Res<'w, State<Phase>>,
    countdown: Res<'w, Countdown>,
    run: Res<'w, Run>,
    ghost: Res<'w, Ghost>,
    records: Res<'w, Records>,
    menu: Res<'w, Menu>,
    settings: Res<'w, FlowSettings>,
    verdict: Res<'w, Verdict>,
}

fn draw_screens(
    data: ScreenData,
    mut banner: Single<&mut Text, (With<Banner>, Without<Screen>)>,
    mut screen: ScreenText,
) {
    let (text, visibility) = &mut *screen;
    let (big, body) = match data.phase.get() {
        Phase::Menu => (
            "ConquerCourse".to_string(),
            menu_text(&data.menu, &data.ghost, &data.settings, &data.verdict),
        ),
        Phase::Countdown => {
            let left = data.countdown.0.remaining_secs() / BEAT.as_secs_f32();
            (format!("{}", left.ceil().max(1.0)), String::new())
        }
        Phase::Running if data.run.current.tick < 60 => {
            ("GO!".to_string(), String::new())
        }
        Phase::Running | Phase::Edit | Phase::Lab => (String::new(), String::new()),
        Phase::Ended => ended_text(&data.run, &data.ghost, &data.records),
    };
    banner.0 = big;
    **visibility = if body.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    text.0 = body;
}
// ANCHOR_END: draw_screens

fn menu_text(
    menu: &Menu,
    ghost: &Ghost,
    settings: &FlowSettings,
    verdict: &Verdict,
) -> String {
    let mut lines: Vec<String> = (0..menu.len())
        .map(|i| {
            let (_, name) = menu.entry(i);
            let best = menu
                .best
                .get(i)
                .copied()
                .flatten()
                .map_or("-".to_string(), |t| format!("{:.2} s", seconds(t)));
            let mark = if i == menu.cursor { ">" } else { " " };
            format!("{mark} {name:<24} best {best:>9}")
        })
        .collect();
    lines.push(String::new());
    if let Some(g) = &ghost.0 {
        lines.push(ghost_line(g));
    }
    lines.push(crate::hud::verdict_line(verdict));
    if let Some(notice) = &settings.notice {
        lines.push(notice.clone());
    }
    lines.push(
        "Up/Down: choose a course   Enter: start   F2: edit it   F3: Dojo and Labs"
            .to_string(),
    );
    lines.join("\n")
}

fn ghost_line(g: &GhostRun) -> String {
    let whose = match g.origin {
        GhostOrigin::Best => "your best",
        GhostOrigin::Shared => "a shared run",
        GhostOrigin::File => "a tape",
        GhostOrigin::Ideal => "the solver's route",
        GhostOrigin::Board => "the leaderboard's best",
    };
    match g.summary.outcome {
        Outcome::Finished => {
            format!("Ghost: {whose}, {:.2} s", seconds(g.summary.ticks))
        }
        _ => format!("Ghost: {whose}, which does not finish"),
    }
}

fn ended_text(run: &Run, ghost: &Ghost, records: &Records) -> (String, String) {
    let Some(summary) = run.summary else {
        return (String::new(), String::new());
    };
    let mut lines = Vec::new();
    let big = match summary.outcome {
        Outcome::Finished => {
            match records.new_best {
                Some(NewBest::Faster { previous }) => {
                    let gain = delta(summary.ticks, previous);
                    lines.push(format!("New best! ({gain})"));
                }
                Some(NewBest::First) => {
                    lines.push("Your first finish here.".to_string())
                }
                None => {
                    if let Some((_, best)) = &records.best {
                        lines.push(format!("Best {:.2} s", seconds(best.ticks)));
                    }
                }
            }
            format!("Finished in {:.2} s", seconds(summary.ticks))
        }
        Outcome::Fell => format!("Fell at {:.1} m", run.current.x),
        Outcome::TimedOut => format!("Out of time at {:.1} m", run.current.x),
    };
    if let Some(g) = &ghost.0
        && g.tape != run.tape
        && g.summary.outcome == Outcome::Finished
    {
        let line = match summary.outcome {
            Outcome::Finished => {
                format!(
                    "{} against the ghost",
                    delta(summary.ticks, g.summary.ticks)
                )
            }
            _ => format!("The ghost finished in {:.2} s", seconds(g.summary.ticks)),
        };
        lines.push(line);
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    let share = if cfg!(target_arch = "wasm32") {
        "The address bar links to the ghost's run"
    } else {
        "L: print a link to the ghost's run"
    };
    lines.push(format!(
        "Enter or R: run again   Esc: menu   F2: edit\n{share}"
    ));
    (big, lines.join("\n"))
}
