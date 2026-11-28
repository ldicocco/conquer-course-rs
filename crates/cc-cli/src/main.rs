//! `cc-cli`: headless tools around the simulator.
//!
//! ```sh
//! cargo run -p cc-cli -- table                       # the moves × obstacles table
//! cargo run -p cc-cli -- autopilot training --out /tmp/t.tape.ron
//! cargo run -p cc-cli -- run training /tmp/t.tape.ron --trace 12
//! cargo run -p cc-cli -- golden                      # verify golden files
//! cargo run -p cc-cli -- golden --write              # regenerate them (after a deliberate change)
//! cargo run -p cc-cli --release -- bench training
//! cargo run -p cc-cli -- link make training training.tape.ron   # a share link
//! cargo run -p cc-cli -- link check '?course=training&tape=...'   # replay one
//! cargo run -p cc-cli -- rig --write                 # rewrite the runner's glTF (Step 8)
//! cargo run -p cc-cli --release -- slice street.json --from 48.85,2.29 --to 48.86,2.30
//! ```

mod autopilot;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use cc_share::{CourseRef, Link};
use cc_sim::primitives::{Move, ObstacleKind, Status, TABLE, cell};
use cc_sim::{Course, Golden, Outcome, SimState, Tape, Track, replay, seconds, step};
use cc_solve::{Limits, Strategy, difficulty, timing_windows};
use clap::{Parser, Subcommand};

/// Longest run any tool simulates: 10 minutes.
const MAX_TICKS: u32 = 10 * 60 * cc_sim::TICK_HZ;

#[derive(Parser)]
#[command(about = "Headless tools for the ConquerCourse simulator")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

// ANCHOR: commands
#[derive(Subcommand)]
enum Command {
    /// Print the moves × obstacles table (Step 0).
    Table {
        /// Also list every cell's rule.
        #[arg(long)]
        rules: bool,
        /// Print Markdown (the book's Appendix D is generated with this).
        #[arg(long)]
        markdown: bool,
    },
    /// Print the body's numbers (`Params::EARTH`) and the quantities derived from them.
    Params {
        /// Print Markdown (the book's Appendix C is generated with this).
        #[arg(long)]
        markdown: bool,
    },
    /// Replay a tape on a course and print the result.
    Run {
        /// Course name in assets/courses/ (e.g. `training`) or a path.
        course: String,
        /// A tape (`.tape.ron`) or a golden file.
        tape: PathBuf,
        /// Print the state every N ticks.
        #[arg(long)]
        trace: Option<u32>,
    },
    /// Make a tape with the greedy rollout policy.
    Autopilot {
        course: String,
        /// Write the tape here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Check the golden files against the current simulator, or rewrite them.
    Golden {
        #[arg(long)]
        write: bool,
    },
    /// Measure simulator steps per second.
    Bench {
        course: String,
        #[arg(long, default_value_t = 2000)]
        runs: u32,
    },
    /// Search for the fastest route over decision points (Step 5).
    Solve {
        course: String,
        /// Greedy best-first (by distance) instead of A*.
        #[arg(long, conflicts_with = "weight")]
        greedy: bool,
        /// Weighted A*: multiply the heuristic by this (e.g. 1.5).
        #[arg(long)]
        weight: Option<f32>,
        /// Also measure the timing window of every press.
        #[arg(long)]
        windows: bool,
        /// Write the route's tape here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Give up after this many nodes.
        #[arg(long, default_value_t = 2_000_000)]
        max_nodes: usize,
    },
    /// Widen a course's narrowest timing window by small moves of pieces (Step 6).
    Easier {
        course: String,
        /// Write the easier course here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Propose small moves of pieces that make an uncleared course clearable (Step 6).
    Fix {
        course: String,
        /// Seed of the simulated annealing.
        #[arg(long, default_value_t = 0)]
        seed: u64,
        /// Write the smallest proposal here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Print a lesson of the Dojo or the Labs as a table (Step 7).
    Lab {
        /// jump, swing, energy, search, timing or determinism.
        lesson: String,
        /// The course, for search and timing (default: gaps).
        #[arg(long, default_value = "gaps")]
        course: String,
    },
    /// Check the runner's glTF file against the rig builder, or rewrite it (Step 8).
    Rig {
        #[arg(long)]
        write: bool,
    },
    /// Make a share link, or check one with the referee (Step 4).
    Link {
        #[command(subcommand)]
        action: LinkAction,
    },
    /// Slice OpenStreetMap buildings along a line into a rooftop course, at the
    /// largest scale the solver clears (Step 10).
    Slice {
        /// An Overpass API answer (`[out:json]` ... `out geom;`).
        overpass: PathBuf,
        /// Start of the line: LAT,LON.
        #[arg(long, allow_hyphen_values = true)]
        from: String,
        /// End of the line: LAT,LON.
        #[arg(long, allow_hyphen_values = true)]
        to: String,
        /// The course's name (it carries the map data's attribution).
        #[arg(long, default_value = cc_slice::CREDIT)]
        name: String,
        /// Write the chosen course here (RON).
        #[arg(long)]
        out: Option<PathBuf>,
        /// The solver's node limit for each scale.
        #[arg(long, default_value_t = 300_000)]
        max_nodes: usize,
    },
}

#[derive(Subcommand)]
enum LinkAction {
    /// Encode a course, and optionally a run on it, as a link.
    Make {
        /// Course name in assets/courses/ or a path (a path is always inlined).
        course: String,
        /// A tape (`.tape.ron`) or a golden file.
        tape: Option<PathBuf>,
        /// Put the course itself in the link, even for a built-in course.
        #[arg(long)]
        inline: bool,
        /// Put this in front of the query string (e.g. the web build's address).
        #[arg(long, default_value = "")]
        base: String,
    },
    /// Decode a link, replay its run and print the result.
    Check {
        /// A whole URL or its query string; quote it in the shell.
        url: String,
    },
}
// ANCHOR_END: commands

fn workspace_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap_or(root)
}

fn courses_dir() -> PathBuf {
    workspace_root().join("assets/courses")
}

fn golden_dir() -> PathBuf {
    workspace_root().join("crates/cc-sim/tests/golden")
}

fn course_path(name: &str) -> PathBuf {
    let p = PathBuf::from(name);
    if p.exists() {
        p
    } else {
        courses_dir().join(format!("{name}.course.ron"))
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// ANCHOR: load_course
fn load_course(name: &str) -> Result<Course> {
    let path = course_path(name);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Course::parse_with(&text, ron::from_str)?)
}
// ANCHOR_END: load_course

// ANCHOR: load_tape
/// Read a tape from a `.tape.ron` file, or the tape of a golden file.
fn load_tape(path: &Path) -> Result<Tape> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if let Ok(golden) = ron::from_str::<Golden>(&text) {
        return Ok(golden.tape);
    }
    Ok(ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?)
}
// ANCHOR_END: load_tape

fn pretty() -> ron::ser::PrettyConfig {
    ron::ser::PrettyConfig::new().depth_limit(2)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Table { rules, markdown } => {
            if markdown {
                print_table_markdown();
            } else {
                print_table(rules);
            }
        }
        Command::Params { markdown } => print_params(markdown),
        Command::Run {
            course,
            tape,
            trace,
        } => {
            let track = Track::new(&load_course(&course)?);
            let tape = load_tape(&tape)?;
            if let Some(every) = trace {
                trace_run(&track, &tape, every.max(1));
            }
            let (_, summary) = replay(&track, &tape, MAX_TICKS)?;
            println!(
                "{summary:?}  ({:.3} s, {} presses)",
                seconds(summary.ticks),
                tape.presses()
            );
        }
        Command::Autopilot { course, out } => {
            let track = Track::new(&load_course(&course)?);
            let result = autopilot::autopilot(&track, MAX_TICKS);
            let (_, summary) = replay(&track, &result.tape, MAX_TICKS)?;
            println!(
                "{summary:?}  ({:.3} s, {} presses, {} steps of look-ahead)",
                seconds(summary.ticks),
                result.tape.presses(),
                result.steps
            );
            for &(tick, input) in &result.tape.changes {
                println!("  {tick:>5}  {:>7.3} s  {input:?}", seconds(tick));
            }
            if let Some(out) = out {
                std::fs::write(
                    &out,
                    ron::ser::to_string_pretty(&result.tape, pretty())? + "\n",
                )?;
                println!("wrote {}", out.display());
            }
        }
        Command::Golden { write } => return golden(write),
        Command::Rig { write } => return rig(write),
        Command::Solve {
            course,
            greedy,
            weight,
            windows,
            out,
            max_nodes,
        } => {
            let strategy = match (greedy, weight) {
                (true, _) => Strategy::Greedy,
                (false, Some(w)) => Strategy::Weighted {
                    tenths: (w * 10.0).round() as u16,
                },
                (false, None) => Strategy::AStar,
            };
            return solve(&course, strategy, windows, out.as_deref(), max_nodes);
        }
        Command::Easier { course, out } => make_easier(&course, out.as_deref())?,
        Command::Lab { lesson, course } => lab(&lesson, &course)?,
        Command::Fix { course, seed, out } => {
            return fix(&course, seed, out.as_deref());
        }
        Command::Link {
            action:
                LinkAction::Make {
                    course,
                    tape,
                    inline,
                    base,
                },
        } => make_link(&course, tape.as_deref(), inline, &base)?,
        Command::Link {
            action: LinkAction::Check { url },
        } => return check_link(&url),
        Command::Slice {
            overpass,
            from,
            to,
            name,
            out,
            max_nodes,
        } => return slice(&overpass, &from, &to, &name, out.as_deref(), max_nodes),
        Command::Bench { course, runs } => {
            // ANCHOR: bench
            let track = Track::new(&load_course(&course)?);
            let tape = autopilot::autopilot(&track, MAX_TICKS).tape;
            let start = Instant::now();
            let mut ticks = 0u64;
            let mut check = 0u64;
            for _ in 0..runs {
                let (_, s) = replay(&track, &tape, MAX_TICKS)?;
                ticks += u64::from(s.ticks);
                check = check.wrapping_add(s.final_hash);
            }
            let secs = start.elapsed().as_secs_f64();
            println!(
                "{runs} replays, {ticks} steps in {secs:.3} s: \
                 {:.1} M steps/s on one core (check {check:016x})",
                ticks as f64 / secs / 1e6
            );
            // ANCHOR_END: bench
        }
    }
    Ok(ExitCode::SUCCESS)
}

// ANCHOR: solve
fn solve(
    name: &str,
    strategy: Strategy,
    windows: bool,
    out: Option<&Path>,
    max_nodes: usize,
) -> Result<ExitCode> {
    let track = Track::new(&load_course(name)?);
    let limits = Limits {
        max_nodes,
        max_ticks: MAX_TICKS,
    };
    let start = Instant::now();
    let (status, stats) = cc_solve::solve(&track, strategy, limits);
    let secs = start.elapsed().as_secs_f64();
    println!(
        "{strategy}: {} expanded, {} kept, {} duplicates, {} steps, {secs:.3} s",
        stats.expanded, stats.generated, stats.duplicates, stats.steps
    );
    let cc_solve::Status::Solved(solution) = status else {
        println!(
            "{status:?}: no route found; the farthest state reached x = {:.2} m",
            stats.farthest
        );
        return Ok(ExitCode::FAILURE);
    };
    // The referee has the last word: the tape must replay to a finish.
    let (_, summary) = replay(&track, &solution.tape, MAX_TICKS)?;
    println!(
        "route: {:?} in {:.3} s ({} ticks), {} presses, hash {:016x}",
        summary.outcome,
        seconds(summary.ticks),
        summary.ticks,
        solution.plan.presses.len(),
        summary.final_hash
    );
    let found = if windows {
        let found = timing_windows(&track, &solution.plan, 60, MAX_TICKS);
        Some(found)
    } else {
        None
    };
    for (i, press) in solution.plan.presses.iter().enumerate() {
        let (what, key) = press.choice.label();
        let window = found.as_ref().map_or(String::new(), |w| {
            let w = w[i];
            format!(
                "  window {:>3} ticks ({:>3} ms): -{} / +{}",
                w.width(),
                w.width() * 1000 / cc_sim::TICK_HZ,
                w.early,
                w.late
            )
        });
        println!(
            "  {:>5}  {:>7.3} s  {what:<6} {key:<3}{window}",
            press.tick,
            seconds(press.tick)
        );
    }
    if let Some(d) = found.as_deref().and_then(difficulty) {
        println!(
            "difficulty: narrowest window {} ticks ({} ms), mean {:.1} ticks",
            d.narrowest,
            d.narrowest * 1000 / cc_sim::TICK_HZ,
            d.mean
        );
    }
    if let Some(out) = out {
        std::fs::write(
            out,
            ron::ser::to_string_pretty(&solution.tape, pretty())? + "\n",
        )?;
        println!("wrote {}", out.display());
    }
    Ok(ExitCode::SUCCESS)
}
// ANCHOR_END: solve

// ANCHOR: lab
fn lab(lesson: &str, name: &str) -> Result<()> {
    use cc_lab::{dojo, labs};
    match lesson {
        "jump" => {
            for speed in [3.0, 7.0] {
                let jump = dojo::jump(speed);
                let (a, r) = dojo::errors(&jump.referee, speed);
                println!(
                    "{speed} m/s: referee (120 Hz) apex {:+.1} mm, range {:+.1} mm, \
                     {} ticks",
                    a * 1000.0,
                    r * 1000.0,
                    jump.referee.len() - 1
                );
                for (hz, flight) in &jump.steps {
                    let (a, r) = dojo::errors(flight, speed);
                    println!(
                        "  {hz:>3} Hz: apex {:+7.1} mm, range {:+7.1} mm",
                        a * 1000.0,
                        r * 1000.0
                    );
                }
            }
        }
        "swing" => {
            println!("amplitude  referee  small angle    exact   (s; rope grip 3 m)");
            for i in 1..=9 {
                let s = dojo::swing(0.15 * i as f32, 3.0);
                println!(
                    "  {:>5.1}°  {:>7.3}  {:>11.3}  {:>7.3}",
                    s.amplitude.to_degrees(),
                    s.referee,
                    s.small_angle,
                    s.exact
                );
            }
        }
        "energy" => {
            let energy = dojo::bounce(3.0, 0.8, 4.0);
            println!(
                "    t   kinetic  potential    total   \
                 (J/kg; drop 3 m, restitution 0.8)"
            );
            for e in energy.iter().step_by(24) {
                println!(
                    "{:>5.2}  {:>8.2}  {:>9.2}  {:>7.2}",
                    e.t,
                    e.kinetic,
                    e.potential,
                    e.total()
                );
            }
        }
        "search" => {
            for a in labs::compare(&load_course(name)?, 2_000_000, 0) {
                println!(
                    "{:<22} {:>8} expanded, route {}",
                    a.strategy.to_string(),
                    a.stats.expanded,
                    a.ticks
                        .map_or("none".into(), |t| format!("{:.3} s", seconds(t)))
                );
            }
        }
        "timing" => {
            let track = Track::new(&load_course(name)?);
            let (cc_solve::Status::Solved(route), _) =
                cc_solve::solve(&track, Strategy::QUICK, Limits::default())
            else {
                return Err("no route".into());
            };
            let map = labs::timing_map(&track, &route.plan, 0, 1, 40)
                .ok_or("the route has fewer than two presses")?;
            println!(
                "rows: press 0 moved -40..+40 ticks (every 8); columns: press 1; \
                 '#' finishes in the route's time, '+' later, '.' no finish"
            );
            for (i, row) in map.cells.iter().enumerate().step_by(8) {
                let cells: String = row
                    .iter()
                    .step_by(2)
                    .map(|c| match c {
                        Some(t) if *t == route.ticks => '#',
                        Some(_) => '+',
                        None => '.',
                    })
                    .collect();
                println!("{:>+4} {cells}", map.offsets[i]);
            }
        }
        "determinism" => {
            let track = Track::new(&load_course("training")?);
            let golden = load_tape(&golden_dir().join("training.golden.ron"))?;
            let same = labs::diverge(&track, &golden, &golden, MAX_TICKS);
            println!(
                "twice: hashes {:016x} {:016x}, first difference {:?}",
                same.hashes.0, same.hashes.1, same.first
            );
            let flips = [
                (368, cc_sim::Input::JUMP, "JUMP pressed a tick early"),
                (370, cc_sim::Input::JUMP, "JUMP held a tick longer"),
                (200, cc_sim::Input::RIGHT, "RIGHT let go for a tick"),
                (200, cc_sim::Input::JUMP, "JUMP pressed on flat ground"),
            ];
            for (tick, button, what) in flips {
                let flipped = labs::flip(&golden, tick, button);
                let d = labs::diverge(&track, &golden, &flipped, MAX_TICKS);
                let far = d.distance.iter().map(|&(_, x)| x).fold(0.0f32, f32::max);
                println!(
                    "{what} (tick {tick}): first difference {:?}, same final hash: {}, \
                     ends {:?} / {:?}, farthest apart {far:.3} m",
                    d.first,
                    d.hashes.0 == d.hashes.1,
                    d.ends[0],
                    d.ends[1]
                );
            }
        }
        other => return Err(format!("no lesson {other}").into()),
    }
    Ok(())
}
// ANCHOR_END: lab

// ANCHOR: tune
fn describe(score: &cc_solve::Score) -> String {
    match (score.ticks, score.narrowest) {
        (Some(t), Some((w, x))) => format!(
            "clearable in {:.3} s; narrowest window {w} ticks ({} ms) at x = {x:.1} m",
            seconds(t),
            w * 1000 / cc_sim::TICK_HZ
        ),
        (Some(t), None) => format!("clearable in {:.3} s", seconds(t)),
        (None, _) => format!("no route; stuck at x = {:.2} m", score.farthest),
    }
}

fn print_changes(changes: &[cc_solve::Change]) {
    for c in changes {
        let (a, b) = (
            cc_solve::tune::anchor(&c.before),
            cc_solve::tune::anchor(&c.after),
        );
        println!(
            "  piece {:>2} {:<10} ({:.2}, {:.2}) -> ({:.2}, {:.2})  moved {:.2} m",
            c.index,
            format!("{:?}", c.before)
                .split([' ', '{'])
                .next()
                .unwrap_or(""),
            a.0,
            a.1,
            b.0,
            b.1,
            c.size()
        );
    }
}

fn write_course(out: &Path, course: &Course) -> Result<()> {
    std::fs::write(out, ron::ser::to_string_pretty(course, pretty())? + "\n")?;
    println!("wrote {}", out.display());
    Ok(())
}

fn make_easier(name: &str, out: Option<&Path>) -> Result<()> {
    let course = load_course(name)?;
    let start = Instant::now();
    let mut search = cc_solve::MakeEasier::new(&course);
    let result = loop {
        if let Some(found) = search.run(100_000) {
            break found.clone();
        }
    };
    println!("before: {}", describe(&result.before));
    println!("after:  {}", describe(&result.after));
    println!(
        "{} pieces moved, {:.1} s of search",
        result.changes.len(),
        start.elapsed().as_secs_f64()
    );
    print_changes(&result.changes);
    if let Some(out) = out {
        write_course(out, &result.course)?;
    }
    Ok(())
}

fn fix(name: &str, seed: u64, out: Option<&Path>) -> Result<ExitCode> {
    let course = load_course(name)?;
    let start = Instant::now();
    let settings = cc_solve::FixSettings {
        seed,
        ..cc_solve::FixSettings::default()
    };
    let mut search = cc_solve::SuggestFixes::new(&course, settings);
    while !search.run(100_000) {}
    if let Some(stuck) = search.stuck() {
        println!("course: {}", describe(&stuck));
    }
    println!(
        "{} proposals in {:.1} s",
        search.proposals().len(),
        start.elapsed().as_secs_f64()
    );
    for (i, p) in search.proposals().iter().enumerate() {
        println!(
            "proposal {}: clearable in {:.3} s, {:.2} m of change",
            i + 1,
            seconds(p.route.ticks),
            p.size()
        );
        print_changes(&p.changes);
    }
    match (out, search.proposals().first()) {
        (Some(out), Some(p)) => write_course(out, &p.course)?,
        (_, None) => return Ok(ExitCode::FAILURE),
        _ => {}
    }
    Ok(ExitCode::SUCCESS)
}
// ANCHOR_END: tune

// ANCHOR: make_link
fn make_link(name: &str, tape: Option<&Path>, inline: bool, base: &str) -> Result<()> {
    let course = load_course(name)?;
    let builtin = cc_share::valid_name(name) && !Path::new(name).exists();
    let course_ref = if builtin && !inline {
        CourseRef::Named(name.to_string())
    } else {
        CourseRef::Inline(course.clone())
    };
    let tape = tape.map(load_tape).transpose()?;
    if let Some(tape) = &tape {
        let track = Track::new(&course);
        let (_, summary) = replay(&track, tape, MAX_TICKS)?;
        let ron = ron::to_string(tape)?;
        let bytes = cc_share::tape_to_bytes(tape);
        let deflated = miniz_oxide::deflate::compress_to_vec(&bytes, 9);
        println!(
            "run     {:?} in {:.3} s; {} changes of input, {} presses",
            summary.outcome,
            seconds(summary.ticks),
            tape.changes.len(),
            tape.presses()
        );
        println!(
            "tape    RON {} bytes, binary {} bytes (deflated it would be {}), \
             base64url {} characters",
            ron.len(),
            bytes.len(),
            deflated.len(),
            cc_share::encode_tape(tape).len()
        );
    }
    if let CourseRef::Inline(course) = &course_ref {
        let pretty = ron::ser::to_string_pretty(course, pretty())?;
        let compact = ron::to_string(course)?;
        println!(
            "course  RON {} bytes pretty, {} compact; deflated and base64url {} \
             characters",
            pretty.len(),
            compact.len(),
            cc_share::encode_course(course).len()
        );
    }
    let link = Link {
        course: course_ref,
        tape,
    };
    let url = format!("{base}{}", link.to_query());
    println!("link    {} characters\n{url}", url.len());
    Ok(())
}
// ANCHOR_END: make_link

// ANCHOR: check_link
/// What a server would do with a submitted run: decode, load, replay, and believe
/// only the referee.
fn check_link(url: &str) -> Result<ExitCode> {
    let link = Link::parse(url)?;
    let course = match &link.course {
        CourseRef::Named(name) => {
            let path = courses_dir().join(format!("{name}.course.ron"));
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("no course {name}: {e}"))?;
            Course::parse_with(&text, ron::from_str)?
        }
        CourseRef::Inline(course) => course.clone(),
    };
    link.check_course(&course)?;
    println!(
        "course  {} (fingerprint {:016x}), finish at x = {} m",
        match &link.course {
            CourseRef::Named(name) => name.as_str(),
            CourseRef::Inline(_) => "carried in the link",
        },
        course.fingerprint(),
        course.finish_x
    );
    let Some(tape) = &link.tape else {
        println!("no run in the link");
        return Ok(ExitCode::SUCCESS);
    };
    let (_, summary) = replay(&Track::new(&course), tape, MAX_TICKS)?;
    println!(
        "run     {:?} in {:.3} s ({} ticks, {} presses), final hash {:016x}",
        summary.outcome,
        seconds(summary.ticks),
        summary.ticks,
        tape.presses(),
        summary.final_hash
    );
    Ok(if summary.outcome == Outcome::Finished {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
// ANCHOR_END: check_link

// ANCHOR: trace_run
fn trace_run(track: &Track, tape: &Tape, every: u32) {
    println!(
        "{:>6} {:>8} {:>7} {:>7} {:>7} {:>7}  {:<24} {:<14} events",
        "tick", "t (s)", "x", "y", "vx", "vy", "mode", "input"
    );
    let mut s = SimState::spawn(track);
    while !s.mode.is_final() && s.tick < MAX_TICKS {
        let input = tape.input_at(s.tick);
        step(track, &mut s, input);
        if s.tick.is_multiple_of(every) || !s.events.is_empty() {
            println!(
                "{:>6} {:>8.3} {:>7.3} {:>7.3} {:>7.3} {:>7.3}  {:<24} {:<14} {:?}",
                s.tick,
                seconds(s.tick),
                s.x,
                s.y,
                s.vx,
                s.vy,
                format!("{:?}", s.mode),
                format!("{input:?}"),
                s.events
            );
        }
    }
}
// ANCHOR_END: trace_run

/// Number of cells of the primitives table with this status.
fn count(status: Status) -> usize {
    TABLE.iter().filter(|c| c.status == status).count()
}

fn print_table(rules: bool) {
    let short = |o: ObstacleKind| format!("{o:?}");
    print!("{:<10}", "");
    for &o in ObstacleKind::ALL {
        print!(" {:>10}", short(o));
    }
    println!();
    for &m in Move::ALL {
        print!("{:<10}", format!("{m:?}"));
        for &o in ObstacleKind::ALL {
            let mark = match cell(m, o).status {
                Status::Implemented => "done",
                Status::Planned => "planned",
                Status::NotApplicable => "·",
            };
            print!(" {mark:>10}");
        }
        println!();
    }
    println!(
        "\n{} implemented, {} planned, {} not applicable",
        count(Status::Implemented),
        count(Status::Planned),
        count(Status::NotApplicable)
    );
    if rules {
        println!();
        for c in TABLE {
            let keys = if c.keys.is_empty() {
                String::new()
            } else {
                format!(" [{}]", c.keys)
            };
            println!("{:?} × {:?} ({:?}){keys}: {}", c.mv, c.on, c.status, c.rule);
        }
    }
}

fn print_table_markdown() {
    let header: Vec<String> =
        ObstacleKind::ALL.iter().map(|o| format!("{o:?}")).collect();
    println!("| Move | {} |", header.join(" | "));
    println!("|---|{}", "---|".repeat(header.len()));
    for &m in Move::ALL {
        let row: Vec<&str> = ObstacleKind::ALL
            .iter()
            .map(|&o| match cell(m, o).status {
                Status::Implemented => "done",
                Status::Planned => "planned",
                Status::NotApplicable => "-",
            })
            .collect();
        println!("| {m:?} | {} |", row.join(" | "));
    }
    println!(
        "\n{} implemented, {} planned, {} not applicable.\n",
        count(Status::Implemented),
        count(Status::Planned),
        count(Status::NotApplicable)
    );
    for &m in Move::ALL {
        println!("**{m:?}**\n");
        println!("| Obstacle | Status | Keys | Rule |");
        println!("|---|---|---|---|");
        for &o in ObstacleKind::ALL {
            let c = cell(m, o);
            let keys = if c.keys.is_empty() { "" } else { c.keys };
            println!("| {o:?} | {:?} | {keys} | {} |", c.status, c.rule);
        }
        println!();
    }
}

fn print_params(markdown: bool) {
    let p = cc_sim::Params::EARTH;
    let g = p.gravity;
    // One row per field; the name comes from the identifier itself.
    macro_rules! rows {
        ($($field:ident $unit:literal),+ $(,)?) => {
            [$((stringify!($field), p.$field.to_string(), $unit)),+]
        };
    }
    let rows = rows![
        gravity "m/s²",
        body_width "m",
        body_height "m",
        slide_height "m",
        shoulder_height "m",
        arm_reach "m",
        run_speed "m/s",
        run_accel "m/s²",
        ground_decel "m/s²",
        air_accel "m/s²",
        jump_speed "m/s",
        coyote_ticks "ticks",
        jump_buffer_ticks "ticks",
        slide_min_speed "m/s",
        slide_ticks "ticks",
        slide_decel "m/s²",
        crawl_speed "m/s",
        hard_landing_speed "m/s",
        stumble_ticks "ticks",
        stumble_speed_factor "",
        grab_buffer_ticks "ticks",
        climb_speed "m/s",
        wall_run_factor "",
        wall_run_min_speed "m/s",
        swing_length "m",
        pump_accel "m/s²",
        swing_drag "1/rad",
        max_swing_angle "rad",
        bounce_min_speed "m/s",
        bounce_max_speed "m/s",
        knockback_speed "m/s",
    ];
    let airtime = 2.0 * p.jump_speed / g;
    let derived = [
        ("jump apex, v²/2g", format!("{:.3}", p.jump_apex()), "m"),
        (
            "airtime of a jump on flat ground, 2v/g",
            format!("{airtime:.3}"),
            "s",
        ),
        (
            "jump range at run_speed",
            format!("{:.2}", p.run_speed * airtime),
            "m",
        ),
        (
            "time to run_speed from rest",
            format!("{:.2}", p.run_speed / p.run_accel),
            "s",
        ),
        (
            "overhead reach, shoulder + arm",
            format!("{:.2}", p.shoulder_height + p.arm_reach),
            "m",
        ),
        (
            "highest safe drop without a brace",
            format!("{:.2}", p.safe_drop_height()),
            "m",
        ),
        (
            "slide duration",
            format!("{:.2}", seconds(u32::from(p.slide_ticks))),
            "s",
        ),
        (
            "coyote time",
            format!(
                "{:.0}",
                f32::from(p.coyote_ticks) * 1000.0 / cc_sim::TICK_HZ as f32
            ),
            "ms",
        ),
        (
            "jump buffer",
            format!(
                "{:.0}",
                f32::from(p.jump_buffer_ticks) * 1000.0 / cc_sim::TICK_HZ as f32
            ),
            "ms",
        ),
        (
            "grab buffer",
            format!(
                "{:.0}",
                f32::from(p.grab_buffer_ticks) * 1000.0 / cc_sim::TICK_HZ as f32
            ),
            "ms",
        ),
        (
            "wall run rise at run_speed, (k·v)²/2g",
            format!("{:.2}", p.wall_run_rise(p.run_speed, 0.0)),
            "m",
        ),
        (
            "warped-wall lip in reach, running",
            format!(
                "{:.2}",
                p.overhead_reach() + p.wall_run_rise(p.run_speed, 0.0)
            ),
            "m",
        ),
        (
            "warped-wall lip in reach, with a jump",
            format!(
                "{:.2}",
                p.overhead_reach() + p.wall_run_rise(p.run_speed, p.jump_speed)
            ),
            "m",
        ),
        (
            "bar swing period (small), 2π√(L/g)",
            format!(
                "{:.2}",
                2.0 * std::f32::consts::PI * (p.swing_length / g).sqrt()
            ),
            "s",
        ),
        (
            "swing amplitude pumping sustains",
            format!("{:.2}", (0.75 * p.pump_accel / (p.swing_drag * g)).sqrt()),
            "rad",
        ),
    ];
    if markdown {
        println!("| Field | Value | Unit |\n|---|---|---|");
        for (name, value, unit) in &rows {
            println!("| `{name}` | {value} | {unit} |");
        }
        println!("\n| Derived quantity | Value | Unit |\n|---|---|---|");
        for (name, value, unit) in &derived {
            println!("| {name} | {value} | {unit} |");
        }
    } else {
        for (name, value, unit) in rows.iter().chain(&derived) {
            println!("{name:<40} {value:>8} {unit}");
        }
    }
}

// ANCHOR: rig_cmd
/// The runner's glTF file is built from the body's numbers, so it is checked like a
/// golden file: the committed bytes must be what the builder writes now.
fn rig(write: bool) -> Result<ExitCode> {
    let path = workspace_root().join(cc_rig::ASSET);
    let built = cc_rig::build(&cc_sim::Params::EARTH);
    let skeleton = cc_rig::Skeleton::new(&cc_sim::Params::EARTH);
    println!(
        "{} joints, {} clips, {} bytes",
        cc_rig::Bone::COUNT,
        cc_rig::Clip::COUNT,
        built.len()
    );
    for bone in cc_rig::Bone::ALL {
        let at = skeleton.joint(bone);
        let parent = bone.parent().map_or("-", cc_rig::Bone::name);
        println!(
            "  {:<11} {:>6.3} {:>6.3} {:>6.3}   parent {parent}",
            bone.name(),
            at.x,
            at.y,
            at.z
        );
    }
    if write {
        std::fs::write(&path, &built)?;
        println!("wrote {}", path.display());
        return Ok(ExitCode::SUCCESS);
    }
    let committed = std::fs::read(&path).unwrap_or_default();
    if committed == built {
        println!("{}: ok", cc_rig::ASSET);
        Ok(ExitCode::SUCCESS)
    } else {
        println!(
            "{}: OUT OF DATE ({} bytes committed); `rig --write` rewrites it",
            cc_rig::ASSET,
            committed.len()
        );
        Ok(ExitCode::FAILURE)
    }
}
// ANCHOR_END: rig_cmd

// ANCHOR: golden_cmd
fn golden(write: bool) -> Result<ExitCode> {
    let mut names: Vec<String> = std::fs::read_dir(courses_dir())?
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".course.ron")
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    let mut failures = 0;
    for name in names {
        let course = load_course(&name)?;
        let track = Track::new(&course);
        let path = golden_dir().join(format!("{name}.golden.ron"));
        if write {
            let tape = autopilot::autopilot(&track, MAX_TICKS).tape;
            let (_, expected) = replay(&track, &tape, MAX_TICKS)?;
            if expected.outcome != Outcome::Finished {
                eprintln!(
                    "{name}: the autopilot does not finish ({expected:?}); \
                     no golden file written"
                );
                failures += 1;
                continue;
            }
            let golden = Golden {
                course_file: format!("{name}.course.ron"),
                expected,
                tape,
            };
            std::fs::write(
                &path,
                ron::ser::to_string_pretty(&golden, pretty())? + "\n",
            )?;
            println!(
                "{name}: wrote {} ({:.3} s)",
                path.display(),
                seconds(expected.ticks)
            );
        } else if !path.exists() {
            // A course nobody can finish (`broken`, Step 6) has no golden run.
            println!("{name}: no golden file");
        } else {
            let golden: Golden = ron::from_str(&std::fs::read_to_string(&path)?)?;
            let (_, got) = replay(&track, &golden.tape, MAX_TICKS)?;
            if got == golden.expected {
                println!(
                    "{name}: ok ({:?} in {:.3} s, hash {:016x})",
                    got.outcome,
                    seconds(got.ticks),
                    got.final_hash
                );
            } else {
                println!(
                    "{name}: MISMATCH\n  expected {:?}\n  got      {got:?}",
                    golden.expected
                );
                failures += 1;
            }
        }
    }
    Ok(if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
// ANCHOR_END: golden_cmd

// ANCHOR: slice
/// `LAT,LON` as a point.
fn lat_lon(text: &str) -> Result<cc_slice::LatLon> {
    let (lat, lon) = text
        .split_once(',')
        .ok_or_else(|| format!("{text}: LAT,LON"))?;
    Ok(cc_slice::LatLon {
        lat: lat.trim().parse()?,
        lon: lon.trim().parse()?,
    })
}

fn slice(
    overpass: &Path,
    from: &str,
    to: &str,
    name: &str,
    out: Option<&Path>,
    max_nodes: usize,
) -> Result<ExitCode> {
    use cc_slice::HeightFrom;
    let json = std::fs::read_to_string(overpass)
        .map_err(|e| format!("{}: {e}", overpass.display()))?;
    let buildings = cc_slice::read_overpass(&json)?;
    let (from, to) = (lat_lon(from)?, lat_lon(to)?);
    let (roofs, length) = cc_slice::profile(&buildings, from, to)?;
    let count = |h: HeightFrom| buildings.iter().filter(|b| b.height_from == h).count();
    println!(
        "{} buildings: {} with a height, {} with levels, {} assumed {} m",
        buildings.len(),
        count(HeightFrom::Height),
        count(HeightFrom::Levels),
        count(HeightFrom::Default),
        cc_slice::DEFAULT_HEIGHT
    );
    let lowest = roofs.iter().map(|r| r.height).fold(f64::INFINITY, f64::min);
    let highest = roofs.iter().map(|r| r.height).fold(0.0, f64::max);
    println!(
        "line {length:.1} m: {} roofs from {lowest:.1} to {highest:.1} m high",
        roofs.len()
    );
    let start = Instant::now();
    let attempts = cc_slice::slice(&roofs, name, max_nodes);
    println!("scale  pieces  length    verdict");
    for a in &attempts {
        let (pieces, end) = match &a.course {
            Ok(c) => (c.pieces.len().to_string(), format!("{:.1} m", c.finish_x)),
            Err(e) => (String::new(), e.to_string()),
        };
        let verdict = match a.cleared {
            Some(ticks) => format!("cleared in {:.2} s", seconds(ticks)),
            None if a.course.is_ok() => format!(
                "no route: stuck at {:.2} m ({} nodes)",
                a.farthest, a.expanded
            ),
            None => String::new(),
        };
        println!("1:{:<4} {pieces:>6}  {end:>8}  {verdict}", a.ratio);
    }
    println!("judged in {:.2} s", start.elapsed().as_secs_f64());
    let Some(chosen) = attempts.iter().find(|a| a.cleared.is_some()) else {
        println!("no scale clears this line: try another line, or `cc-cli fix`");
        return Ok(ExitCode::FAILURE);
    };
    let course = chosen.course.as_ref().map_err(|e| e.to_string())?;
    println!("chosen: 1:{}", chosen.ratio);
    if let Some(out) = out {
        let header = format!(
            "// Sliced by `cc-cli slice` (Step 10) from OpenStreetMap data,\n\
             // (c) OpenStreetMap contributors, Open Database License 1.0:\n\
             // https://www.openstreetmap.org/copyright\n\
             // Line {:.6},{:.6} to {:.6},{:.6}, scale 1:{}.\n",
            from.lat, from.lon, to.lat, to.lon, chosen.ratio
        );
        let text = header + &ron::ser::to_string_pretty(course, pretty())? + "\n";
        std::fs::write(out, text)?;
        println!("wrote {}", out.display());
    }
    Ok(ExitCode::SUCCESS)
}
// ANCHOR_END: slice
