# Appendix F · Glossary

> [!NOTE]
> This glossary grows with the project. It covers the terms of Steps 0–2. Terms marked
> *(planned)* belong to later steps and are listed so that early chapters can use them.

**Autopilot.** The greedy rollout policy in `cc-cli` that produces golden tapes: hold
RIGHT, and press JUMP or DOWN at the last moment that still works. Not the solver.
Chapter 6.

**Base input.** What the autopilot holds when it has nothing to decide: RIGHT, and
DOWN as well while falling, so every landing is braced. Chapter 6.

**Brace.** Holding DOWN in the air before landing. A landing faster than
`hard_landing_speed` is clean with a brace and a stumble without one. Chapter 4.

**Cell.** One move × obstacle pair in the primitives table, with a status, keys and a
rule. Chapter 2.

**Course.** What a designer writes: spawn, finish, pieces and optional parameters, in
a RON file. Compare *track*. Chapter 3.

**Coyote time.** A few ticks (`coyote_ticks`, 67 ms) after running off an edge during
which a jump is still allowed. Named after the cartoon coyote who runs off cliffs.
Chapter 4.

**Crawl.** The end of a slide when there is no room to stand: the body keeps sliding at
`crawl_speed` until it can stand. Chapter 4.

**Decision point** *(planned)*. A state where a player's choice matters (on the
ground, at the top of a swing, near a grab). The solver branches only there. Chapter 14.

**Default members.** The workspace members Cargo builds when no `-p` is given:
`cc-sim` and `cc-cli`, so plain `cargo build` doesn't compile Bevy. Chapter 7.

**Determinism.** The same inputs give the same result, bit for bit, on every run and
every platform. Chapter 5.

**EPS.** The contact tolerance (0.1 mm) of the collision code: a body resting exactly
on a surface is on it, not inside it. Chapter 3.

**Exponential smoothing.** Moving a value toward a target by the fraction
$k = 1 - e^{-r \Delta t}$ each frame, which behaves the same at any frame rate. Used
by the camera and the runner's pose. Chapter 8.

**Fingerprint.** A stable hash of everything in a course that affects a run (not its
name). Tapes store it. Chapter 3.

**Fixed step.** Advancing a simulation by a constant time step (1/120 s here) however
long frames take. In Bevy, the `FixedUpdate` schedule. Chapters 1 and 7.

**Ghost** *(planned)*. A second runner drawn translucent, driven by a recorded tape.
Chapter 13.

**Golden file.** A tape with the exact result (outcome, ticks, final hash) it must
reproduce, committed to the repository and checked by tests. Chapter 5.

**Hard landing.** A landing faster than `hard_landing_speed` (6.5 m/s downward, the
speed of a drop of about 2.15 m). Without a brace it is a stumble. Chapter 4.

**Held mask.** The bitmask of buttons held during a tick (`Input`). The simulator's
only input; presses are derived from consecutive masks. Chapters 4 and 7.

**Jump buffer.** A jump pressed in the air is kept for `jump_buffer_ticks` ticks,
counting the press tick, and happens on landing if the runner touches down in time.
Chapter 4.

**Kill plane.** The height (`kill_y`) below which a falling body ends the run.
Chapter 3.

**Lache** *(planned)*. Swinging on a bar, letting go at the front of the swing and
flying to the next bar. Chapter 11.

**Look-ahead.** In the autopilot, the distance a rollout must cover safely for an
action to count as working. Chapter 6.

**ManualDuration.** A Bevy time strategy that advances the clock by a fixed amount per
update; the game's wiring tests use it to simulate frame rates. Chapter 7.

**Minimum gain.** The autopilot's rule that a press must get at least 0.5 m farther on
the ground than not pressing. Chapter 6.

**Overstep.** The part of a fixed step that has accumulated but not yet run; as a
fraction of the step, the weight for drawing between the last two states.
Chapter 8.

**Piece.** One element of a course: `Ground`, `Wall` or `LowBeam` (more in Step 3).
Chapter 3.

**Primitives table.** The table of every move against every obstacle kind, decided
before the code and checked by tests. Chapter 2.

**Referee.** The simulator, as the single source of truth that every other part asks.
Chapter 1.

**Rollout.** Copying the simulator's state and stepping the copy ahead with some
inputs, to see what would happen. Used by the autopilot and the debug view.
Chapters 6 and 9.

**Semi-implicit Euler.** Updating velocity from acceleration first, then position from
the new velocity. Stable and cheap; its error is explained in Chapter 5.

**SOCD.** Simultaneous opposite cardinal directions: LEFT and RIGHT held together.
Resolved to neutral. Chapter 4.

**Stable hash.** A hash whose value is fixed by its definition (64-bit FNV-1a here),
unlike `std::hash`, so it can be stored in files and compared across platforms and
versions. Chapter 5.

**Status.** In the primitives table: *Implemented*, *Planned* or *NotApplicable*.
Chapter 2.

**Stumble.** The state after a hard landing without a brace: slowed, with no control,
for `stumble_ticks`. Chapter 4.

**Tape.** A run as its input changes: `(tick, held mask)` pairs plus the course's
fingerprint. Chapter 5.

**Tape tick, trace tick.** A tape's tick is the tick an input is held during; a trace
prints the state after each step, so the same press shows up there one tick later.
Chapter 5.

**Tick.** One step of the simulation, 1/120 s.

**Timing window** *(planned)*. The range of ticks in which a press still clears an
obstacle; measured by shifting presses in a known-good tape. Chapter 15.

**Track.** A course compiled for stepping: solid boxes sorted by x, the parameters and
the fingerprint. Chapter 3.
