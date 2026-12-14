# Chapter 18 · The Dojo

The original ConquerCourse had a Dojo: pages where an obstacle became a physics lesson,
with sliders and plots, so that a player who had just failed a jump could see why. The
article's point about it is the one this book has made since Chapter 1: the lessons
used the game's own simulator, so what a lesson showed was what the game did. A lesson
computed by a separate, tidier model would teach the textbook and then be contradicted
by the course.

Step 7 builds three such lessons, and the rule for them is strict: every number on a
Dojo page comes from `cc-sim`, stepped tick by tick, next to the textbook's formula.
Where the two disagree, the page shows by how much, and the chapter explains why. Two
of the three disagreements turned out to be lessons in themselves.

**In this chapter you will learn:**

- how the lessons are organized: a pure crate computes them, the game draws them, the
  command line prints them;
- how the jump lesson compares the referee with the parabola, and checks a copy of the
  integration rule at other steps against the referee bit for bit;
- why the apex error halves when the rate doubles and the range error doesn't;
- how the swing lesson times the referee's pendulum against the small-angle and exact
  periods, and computes the exact one with the arithmetic-geometric mean;
- what the trampoline's energy plot shows about restitution and about the integrator;
- how the Dojo and the Labs are drawn with egui and egui_plot.

## Lessons as data

The lessons live in a new crate, `crates/cc-lab`, which depends only on `cc-sim`,
`cc-solve` and `libm`. It computes data; it draws nothing:

```rust
//! Lessons (Step 7): every number of the Dojo and the Labs comes from the referee.
//!
//! - [`dojo`]: physics. A jump against the parabola, and the integrator at other steps;
//!   a swing's period against its amplitude; a trampoline's energy.
//! - [`labs`]: computer science. Greedy against A* on the same course; the timing of
//!   two presses as a map; determinism, and how far one changed tick goes.
//!
//! The crate computes data, the game draws it (`cc-game/src/lab.rs`) and the command
//! line prints it (`cc-cli lab`). Like the solver it depends only on the referee, so a
//! lesson's numbers are the same in the game, in a browser, and in the book.

pub mod dojo;
pub mod labs;

/// A course written in the lesson itself: lessons need simple, exact settings.
pub(crate) fn course(
    name: &str,
    finish_x: f32,
    pieces: Vec<cc_sim::Piece>,
) -> cc_sim::Course {
    cc_sim::Course {
        name: name.to_string(),
        seed: 0,
        spawn: (1.0, 0.0),
        finish_x,
        kill_y: -6.0,
        params: cc_sim::Params::EARTH,
        pieces,
    }
}
```

Three clients use it: the game draws the lessons in a window (`cc-game/src/lab.rs`,
below), `cc-cli lab <lesson>` prints them as tables, which is where this chapter's
numbers come from, and `crates/cc-lab/tests/lessons.rs` checks that each lesson says
what it claims. A lesson builds its own small course in code: a lesson needs exact
settings (a rope at a known height, a bed with a known restitution), and a course in
code says them where the lesson is.

## The gap jump

### Three flights

The first lesson is the jump, the obstacle every player meets first. It computes the
same flight three ways:

```rust
/// One point of a flight: time `t`, s, and the feet's position (`x`, `y`), m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f32,
    pub x: f32,
    pub y: f32,
}

/// A jump in the lab: a flight from the ground at `speed` along x and
/// `Params::jump_speed` up, by three methods.
pub struct Jump {
    /// The referee's flight, tick by tick, from take-off to landing.
    pub referee: Vec<Point>,
    /// The parabola: x = v t, y = v_up t - g t² / 2, up to its landing.
    pub parabola: Vec<Point>,
    /// The referee's integration rule (semi-implicit Euler: speed, then position)
    /// at other steps: (step in Hz, flight).
    pub steps: Vec<(u32, Vec<Point>)>,
}

/// The referee's flight: a body in the air above flat ground with the jump's speeds,
/// no key held (no air control), until it lands.
fn referee_flight(speed: f32) -> Vec<Point> {
    let c = course(
        "Jump lab",
        200.0,
        vec![Piece::Ground {
            x0: -10.0,
            x1: 210.0,
            top: 0.0,
        }],
    );
    let track = Track::new(&c);
    let mut s = SimState::spawn(&track);
    s.x = 0.0;
    s.vx = speed;
    s.vy = track.params.jump_speed;
    s.mode = Mode::Airborne;
    s.coyote = 0;
    let mut points = vec![Point {
        t: 0.0,
        x: s.x,
        y: s.y,
    }];
    loop {
        step(&track, &mut s, Input::NONE);
        points.push(Point {
            t: cc_sim::seconds(s.tick),
            x: s.x,
            y: s.y,
        });
        if s.events.has(Events::LANDED) || s.tick > 10 * TICK_HZ {
            return points;
        }
    }
}

/// The same rule at another step: speed first, then position, in `f32`. At 120 Hz it
/// is the referee's flight bit for bit (the test checks it).
fn integrate(p: &Params, speed: f32, hz: u32) -> Vec<Point> {
    let dt = 1.0 / hz as f32;
    let (mut x, mut y, mut vy) = (0.0f32, 0.0f32, p.jump_speed);
    let mut points = vec![Point { t: 0.0, x, y }];
    for n in 1..=10 * hz {
        vy -= p.gravity * dt;
        x += speed * dt;
        y += vy * dt;
        let landed = y <= 0.0;
        points.push(Point {
            t: n as f32 / hz as f32,
            x,
            y: y.max(0.0),
        });
        if landed {
            break;
        }
    }
    points
}

pub fn jump(speed: f32) -> Jump {
    let p = Params::EARTH;
    let airtime = p.jump_airtime();
    let parabola = (0..=100)
        .map(|i| {
            let t = airtime * i as f32 / 100.0;
            Point {
                t,
                x: speed * t,
                y: p.jump_speed * t - 0.5 * p.gravity * t * t,
            }
        })
        .collect();
    Jump {
        referee: referee_flight(speed),
        parabola,
        steps: [30, 60, 120, 240]
            .into_iter()
            .map(|hz| (hz, integrate(&p, speed, hz)))
            .collect(),
    }
}

/// A flight's apex and range against the parabola's, m: (apex error, range error).
pub fn errors(flight: &[Point], speed: f32) -> (f32, f32) {
    let p = Params::EARTH;
    let range = speed * p.jump_airtime();
    let top = flight.iter().map(|point| point.y).fold(f32::MIN, f32::max);
    let end = flight.last().map_or(0.0, |point| point.x);
    (top - p.jump_apex(), end - range)
}
```

The **referee's** flight starts a body in the air over flat ground with the jump's
vertical speed (`jump_speed`, 4.2 m/s) and a chosen horizontal speed, holds no key, so
that there is no air control, and steps `cc_sim::step` until it lands. The
**parabola** is the textbook: $x = v t$, $y = v_\uparrow t - g t^2/2$. And the
**integrator** is the referee's integration rule written out again, semi-implicit
Euler (speed first, then position, Chapter 4), at 30, 60, 120 and 240 Hz.

The third is the interesting one. The referee runs only at 120 Hz: `DT` is a constant,
and every golden file depends on it. To show what the step does to the flight, the lab
has to integrate at other steps, which means re-implementing the rule outside the
referee. A re-implementation is exactly what this project avoids, because it can
disagree with the original. So the test pins it down: at 120 Hz, the lab's integrator
must produce the referee's flight bit for bit.

```rust
fn the_lab_integrator_at_120_hz_is_the_referee() {
    for speed in [3.0, 5.0, 7.0] {
        let jump = dojo::jump(speed);
        let (_, at_120) = jump.steps.iter().find(|(hz, _)| *hz == 120).unwrap();
        // Bit for bit, up to the landing tick (where the referee stops on the ground
        // and the integrator clamps at zero).
        let n = jump.referee.len().min(at_120.len()) - 1;
        assert_eq!(&jump.referee[..n], &at_120[..n], "{speed} m/s");
        // The apex's error is proportional to the step (Chapter 5): it halves when the
        // rate doubles. The range's is not: the landing is found on a tick, so it is
        // off by up to one step's distance, and two rates can land on the same instant.
        let error = |hz: u32| {
            let (_, flight) = jump.steps.iter().find(|(h, _)| *h == hz).unwrap();
            errors(flight, speed)
        };
        for hz in [30, 60, 120] {
            let ratio = error(hz).0 / error(2 * hz).0;
            assert!((1.9..2.1).contains(&ratio), "{speed} m/s, {hz} Hz: {ratio}");
            let step = speed / hz as f32;
            assert!(error(hz).1.abs() <= step * 1.01, "{speed} m/s, {hz} Hz");
        }
    }
}
```

It does: the same `f32` operations in the same order give the same bits (Chapter 5).
That makes the other rates trustworthy: they are the referee's rule with a different
step, not a different model.

### Errors

```sh
cargo run -p cc-cli --release -- lab jump
```

```text
3 m/s: referee (120 Hz) apex -17.4 mm, range -18.8 mm, 102 ticks
   30 Hz: apex   -69.3 mm, range   -68.8 mm
   60 Hz: apex   -34.7 mm, range   -18.8 mm
  120 Hz: apex   -17.4 mm, range   -18.8 mm
  240 Hz: apex    -8.7 mm, range    -6.3 mm
7 m/s: referee (120 Hz) apex -17.4 mm, range -43.9 mm, 102 ticks
   30 Hz: apex   -69.3 mm, range  -160.5 mm
   60 Hz: apex   -34.7 mm, range   -43.9 mm
  120 Hz: apex   -17.4 mm, range   -43.9 mm
  240 Hz: apex    -8.7 mm, range   -14.7 mm
```

The apex error halves every time the rate doubles: −69.3, −34.7, −17.4, −8.7 mm.
Chapter 5 derived why: the discrete jump lies exactly on a parabola with launch speed
$v - g\Delta t/2$, so its apex is lower by $v \cdot g \Delta t / 2g = v\,\Delta t/2$,
proportional to the step. At 120 Hz, $4.2 \times (1/120) / 2 = 17.5$ mm.

The range error does not halve. At 7 m/s it is −43.9 mm at both 60 and 120 Hz. The
range is measured where the flight lands, and a landing is found on a tick: the first
tick at or below the ground. The continuous flight lasts $2 \times 4.2 / 9.81 = 0.8563$
s; at 60 Hz the 51st tick and at 120 Hz the 102nd fall on the same instant, 0.85 s,
and both land there, $7 \times (0.85 - 0.8563) = -43.9$ mm short. The range's error is
bounded by one step's worth of distance, but where it falls inside that bound depends
on how the flight's time divides into ticks. The test checks exactly that: the apex's
ratio between consecutive rates is between 1.9 and 2.1, and the range's error is at
most one step's distance.

Its first version asserted that the range error, too, shrinks at every doubling. It
passed, because at 3 m/s the two values differed in the last digits, and it would have
failed on the next change of anything. The command's table showed the two equal rows.

### On screen

The game draws the lesson in a window opened with F3 from the menu. The jump tab has a
slider for the take-off speed and draws the parabola, the 30 Hz flight and the
referee's flight as points, one per tick:

```rust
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
```

The lesson is recomputed only when the slider moves (or the first time the tab is
drawn). `line` and `plot_points` are two small helpers of `lab.rs` that turn the
lesson's `(x, y)` pairs of `f32` into egui_plot's points, which are `f64`.

![The gap jump at 7 m/s: the referee's flight as points, one per tick, just under the parabola; the 30 Hz flight visibly lower and shorter. The line above the plot gives the errors at each rate: apex -69.3, -34.7, -17.4, -8.7 mm.](../images/screens/ch18_jump.png)

The plot keeps an aspect ratio of one, so the jump looks like the jump: 6 m long and
0.9 m high. At that scale the referee's 17 mm are a pixel or two; the 30 Hz flight's
69 mm are visible, which is the point of drawing it.

## The rope swing

### Three periods

A pendulum's period depends on its amplitude, which the small-angle formula
$T_0 = 2\pi\sqrt{L/g}$ ignores. The exact period is

$$T = 4\sqrt{\frac{L}{g}}\,K\!\left(\sin\frac{\theta_0}{2}\right),$$

with $K$ the complete elliptic integral of the first kind. $K$ has no closed form, but
it has a beautiful algorithm: the arithmetic-geometric mean of 1 and $\sqrt{1-k^2}$
converges quadratically, and $K = \pi / (2\,\mathrm{AGM})$. Six rounds give every bit
of an `f32`:

```rust
/// One amplitude of the swing lesson: the referee's period, the small-angle period
/// and the exact one, s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub amplitude: f32,
    pub referee: f32,
    pub small_angle: f32,
    pub exact: f32,
}

/// The complete elliptic integral of the first kind, K(k), by the arithmetic-geometric
/// mean: K = π / (2 AGM(1, √(1 - k²))). Six rounds are exact to f32.
fn elliptic_k(k: f32) -> f32 {
    let (mut a, mut b) = (1.0f32, (1.0 - k * k).sqrt());
    for _ in 0..6 {
        (a, b) = ((a + b) * 0.5, (a * b).sqrt());
    }
    std::f32::consts::PI / (2.0 * a)
}

/// Hang from a rope `grip` m below its anchor, let go of nothing, start at rest at
/// `amplitude` rad, and time the swing to the other side and back: the referee's
/// period, drag included (no pumping: no key but the hand's).
pub fn swing(amplitude: f32, grip: f32) -> Swing {
    let c = course(
        "Swing lab",
        200.0,
        vec![
            Piece::Ground {
                x0: -10.0,
                x1: 5.0,
                top: 0.0,
            },
            Piece::Rope {
                x: 20.0,
                top: 9.0,
                length: 6.0,
            },
        ],
    );
    let track = Track::new(&c);
    let p = &track.params;
    let mut s = SimState::spawn(&track);
    s.mode = Mode::Hanging {
        hold: 0,
        hand: Hand::Right,
        grip,
        angle: amplitude,
        omega: 0.0,
    };
    s.prev_input = Input::GRAB_R;
    // The period: from rest at one end, through the other end (the speed's sign flips
    // twice), back to rest.
    let mut flips = 0;
    let mut last = 0.0f32;
    while flips < 2 && s.tick < 60 * TICK_HZ {
        step(&track, &mut s, Input::GRAB_R);
        let Mode::Hanging { omega, .. } = s.mode else {
            break;
        };
        if last != 0.0 && omega.signum() != last.signum() {
            flips += 1;
        }
        if omega != 0.0 {
            last = omega;
        }
    }
    let len = grip + p.swing_length;
    let small_angle = 2.0 * std::f32::consts::PI * (len / p.gravity).sqrt();
    let exact =
        4.0 * (len / p.gravity).sqrt() * elliptic_k(libm::sinf(amplitude * 0.5));
    Swing {
        amplitude,
        referee: cc_sim::seconds(s.tick),
        small_angle,
        exact,
    }
}
```

The referee's period is measured, not computed. The lesson hangs a body on a rope at
the chosen angle, at rest, holding the hand's key and nothing else (no pumping), and
counts ticks until the angular speed has changed sign twice: to the other side and
back. The pendulum's length is the referee's, `grip + swing_length`, the distance from
the hold to the center of mass (Chapter 11).

```text
amplitude  referee  small angle    exact   (s; rope grip 3 m)
    8.6°    4.125        4.111    4.117
   17.2°    4.133        4.111    4.134
   25.8°    4.158        4.111    4.164
   34.4°    4.192        4.111    4.206
   43.0°    4.233        4.111    4.261
   51.6°    4.275        4.111    4.330
   60.2°    4.325        4.111    4.414
   68.8°    4.383        4.111    4.515
   77.3°    4.442        4.111    4.635
```

![The rope swing: period against amplitude, in degrees. The small-angle period is flat; the exact period rises away from it; the referee follows the exact curve at small amplitudes and falls below it as the amplitude grows.](../images/screens/ch18_swing.png)

At small amplitudes the referee follows the exact period: 4.125 s against 4.117 s at
8.6°, a difference of one tick. As the amplitude grows the referee falls behind the
exact curve, 0.19 s short at 77°. The reason is the referee's air drag (`swing_drag`,
Chapter 11). Drag takes energy out on every swing, so by the time the body comes back,
it is swinging less widely than it started; a smaller swing has a shorter period, and
the measured period is a mixture. The textbook pendulum has no drag, so the lesson shows
two effects at once: amplitude lengthens the period, and drag, which the game needs so
that pumping can't build a swing forever, shortens it.

The test holds the referee within 5% of the exact period for amplitudes up to 69°, and
checks that the exact period is never below the small-angle one:

```rust
fn the_referees_swing_is_close_to_the_exact_period() {
    for i in 1..=8 {
        let s = dojo::swing(0.15 * i as f32, 3.0);
        // Within 5%: the referee's swing has air drag, the textbook's doesn't. Drag
        // shrinks the swing as it goes, and a smaller swing is a shorter one, so the
        // referee falls below the exact period as the amplitude grows.
        assert!((s.referee - s.exact).abs() < 0.05 * s.exact, "{s:?}");
        // The small-angle formula drifts away from the exact period as the amplitude
        // grows; the exact period is always the longer.
        assert!(s.exact >= s.small_angle);
    }
}
```

Its first tolerance was 3%, which the largest amplitude passed with 3.0%: a test that
passes by a rounding error is not a test, so the tolerance was widened and the comment
says why the difference grows.

## Stored energy

The trampoline lesson drops a body onto a bed and records its energy per kilogram,
kinetic $\tfrac12 v^2$ and potential $g h$ above the bed, every tick:

```rust
/// One tick of the trampoline lesson: time, and the energies per kilogram, J/kg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Energy {
    pub t: f32,
    pub kinetic: f32,
    pub potential: f32,
}

impl Energy {
    pub fn total(&self) -> f32 {
        self.kinetic + self.potential
    }
}

/// Drop a body from `height` m above a bed of `restitution`, holding no key, and record
/// its energy for `seconds`. Kinetic ½v², potential g·h above the bed.
pub fn bounce(height: f32, restitution: f32, seconds: f32) -> Vec<Energy> {
    let top = 0.2;
    let c = course(
        "Bounce lab",
        200.0,
        vec![
            Piece::Ground {
                x0: -10.0,
                x1: 5.0,
                top: 0.0,
            },
            Piece::Trampoline {
                x0: 5.0,
                x1: 15.0,
                top,
                restitution,
            },
        ],
    );
    let track = Track::new(&c);
    let g = track.params.gravity;
    let mut s = SimState::spawn(&track);
    (s.x, s.y, s.vx, s.vy) = (10.0, top + height, 0.0, 0.0);
    s.mode = Mode::Airborne;
    s.coyote = 0;
    let energy = |s: &SimState| Energy {
        t: cc_sim::seconds(s.tick),
        kinetic: 0.5 * (s.vx * s.vx + s.vy * s.vy),
        potential: g * (s.y - top),
    };
    let mut out = vec![energy(&s)];
    while cc_sim::seconds(s.tick) < seconds && !s.mode.is_final() {
        step(&track, &mut s, Input::NONE);
        out.push(energy(&s));
    }
    out
}
```

```text
    t   kinetic  potential    total   (J/kg; drop 3 m, restitution 0.8)
 0.00      0.00      29.43    29.43
 0.20      1.92      27.43    29.35
 0.40      7.70      21.57    29.27
 0.60     17.32      11.87    29.19
 0.80     17.90       0.99    18.89
 1.00      8.09      10.72    18.81
 1.20      2.12      16.61    18.73
 1.40      0.00      18.64    18.65
...
 2.20      5.30       6.59    11.90
...
 3.20      2.32       5.10     7.41
```

![Stored energy for a 3 m drop on a bed of restitution 0.8: kinetic and potential energy trade places in every flight, and the total drops in steps at each bounce, to 0.64 of what it was, while sloping down slightly in between.](../images/screens/ch18_energy.png)

Two things show. At each bounce the total drops to 64% of what it was: 29.43, 18.89,
11.90, 7.41 J/kg. The bed returns `restitution` of the speed (Chapter 12), and energy
goes as the square of speed: $0.8^2 = 0.64$. The test checks the first bounce keeps
between 0.55 and 0.75.

And between bounces the total is not flat: it slopes down, 29.43 to 29.19 J/kg in the
first 0.6 s of falling. Nothing in the rules takes energy away from a falling body; the
integrator does. Semi-implicit Euler, the rule the jump lesson looked at, follows a
parabola with a slightly smaller launch speed, so the speed it computes at each height
is a little lower than the exact one, and the kinetic energy at a given height is a
little low. The same effect that lowers a jump's apex by 17 mm takes about 1% of the
energy of a 3 m fall (0.8% in its first 0.6 s). A Dojo page is the right place to see
it: the formula says energy is conserved, and the referee, honestly drawn, says it
nearly is.

## The window

The game's side is `crates/cc-game/src/lab.rs`. F3 opens a sixth phase,
`Phase::Lab`, over the course in the background; Esc goes back to the menu. The
lessons and their settings are one resource:

```rust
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
```

and one egui window draws the tab that is open:

```rust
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
```

The plots are egui_plot 0.37, the release on egui 0.36 (0.38 needs egui 0.37, which
bevy_egui 0.43 doesn't use; *Bevy Beyond Games*, Volume 1, Chapter 23, notes the same
constraint).
A Dojo lesson is a few thousand simulator steps, so it is recomputed directly when a
slider moves. The Labs of Chapter 19 run longer, and run as `Work`.

`--lab <tab>` opens the lab on a tab natively, and `&lab=<tab>` in a browser's address;
the screenshots in these chapters were taken with it.

## How it was built

The crate came first, with the command, then the tests, then the window. The
integrator passed the bit-for-bit test on its first run because it was written by
copying the order of the referee's operations (`vy -= g·dt` before `y += vy·dt`); the
test is what makes that a fact rather than an intention. The two surprises were
measurements: the range error that refused to halve, and the energy that slopes between
bounces. Both stayed in the lessons as their point rather than being smoothed away.

The swing is timed by counting sign changes of the angular speed, not by waiting for
the angle to come back: with drag it never comes back to where it started.

The game's window was screenshotted natively for this chapter. One shot came out as the
black 15,057-byte image of Chapters 16 and 17, with the session active this time, and
the same command a minute later worked: the intermittent kind of the Step 3 log.

## Common pitfalls

- **Teaching with a second model.** A lesson computed outside the referee teaches what
  the referee doesn't do. If you must re-implement (to change the step), test the copy
  against the referee bit for bit.
- **Asserting a trend the data doesn't have.** The range error is quantized by the
  landing tick; check the bound, not the trend.
- **Hiding the disagreement.** Drag and integration error are what the game really does;
  draw them, and explain them.
- **Timing a damped oscillation by its position.** Count sign changes of the speed.

## Summary

- `cc-lab` computes the lessons from `cc-sim`; the game draws them in an egui window
  with egui_plot (F3, `--lab`, `&lab=`), `cc-cli lab` prints them, tests check them.
- The jump lesson compares the referee with the parabola and with its own integration
  rule at 30 to 240 Hz; the copy at 120 Hz is the referee bit for bit. The apex error
  is proportional to the step (17.4 mm at 120 Hz); the range error is bounded by one
  step's distance and quantized by the landing tick.
- The swing lesson measures the referee's period and compares it with $2\pi\sqrt{L/g}$
  and the exact $4\sqrt{L/g}\,K(\sin\frac{\theta_0}{2})$, computed by the AGM. The
  referee follows the exact period at small amplitudes and falls below it at large ones
  because of its drag.
- The energy lesson shows each bounce keeping $e^2$ of the energy, and the integrator
  losing a little in every flight.

## Exercises

1. Add a "brace" checkbox to the energy lesson that holds DOWN on the first landing.
   What does the plot show, and which rule of Chapter 12 is it?
   *Hint:* `bounce` in `cc-sim` returns early when DOWN is held.
2. Show the swing lesson with pumping: hold RIGHT while the body swings toward +x and
   LEFT the other way, and plot the amplitude over time. Where does it level off, and
   what does Chapter 11's formula for the cap predict?
   *Hint:* $\sqrt{0.75\,a_{pump} / (c\,g)}$.
3. Add explicit Euler (position first, then speed) to the jump lesson at the same rates,
   and compare its apex error's sign and size with semi-implicit Euler's.
   *Hint:* swap the two lines in `integrate`; the discrete parabola's launch speed
   becomes $v + g\Delta t/2$.
4. Compute the exact period for the referee's actual first half swing, with drag, by
   integrating the equation of motion with a much smaller step, and compare.
   *Hint:* the referee's angular acceleration is in `hang` in `sim.rs`; at 12,000 Hz
   the integrator's own error is negligible.
