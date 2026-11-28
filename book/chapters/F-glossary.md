# Appendix F · Glossary

> [!NOTE]
> The terms of the whole project, Steps 0–10, in alphabetical order, each with the
> chapter that explains it.

**A\*.** Best-first search ordered by ticks so far plus a lower bound on the ticks
left (the heuristic); with a bound that never overestimates, its first route is a
fastest one. Chapter 14.

**AGM.** The arithmetic-geometric mean: repeat $a, b \leftarrow (a+b)/2, \sqrt{ab}$.
It gives the complete elliptic integral $K(k) = \pi / (2\,\mathrm{AGM}(1, \sqrt{1-k^2}))$,
and so a pendulum's exact period. Chapter 18.

**Attached body.** A body held by its hands, hanging from a bar, a rope or a ledge
(`Mode::is_attached`). Its mode moves it, not velocity and gravity: `step` sends it to
`hang` or `climb` instead of the free path. Compare *free body*. Chapter 10.

**Audit.** `cc-server audit`: replay every stored run (to the same ticks and hash) and
every shared course's proof (to a finish) with the current build's referee; the
golden-file check, for a database. Chapter 21.

**Autopilot.** The greedy rollout policy in `cc-cli` that produces golden tapes: hold
RIGHT, and press JUMP or DOWN (since Step 3, also grab or let go) at the last moment
that still works. Not the solver. Chapters 6 and 11.

**Base input.** What the autopilot holds when it has nothing to decide: RIGHT, and
DOWN as well while falling, so every landing is braced. Since Step 3 it also keeps
holding on to what it holds and takes a hold ahead when one is in reach. Chapters 6
and 11.

**Base policy.** What a run does between decisions: the base input, held by the
autopilot and the solver alike (`cc_solve::policy`). Chapters 6 and 14.

**Base64url.** Base64 with the URL-safe alphabet (`A-Z a-z 0-9 - _`) and no padding:
binary data as text that goes into a query string without escaping. Share links use it
for tapes and inline courses. Chapter 13.

**Bind pose, inverse bind matrix.** The pose a mesh was made in, and, for each joint,
the matrix that takes a vertex from model space into that joint's own space in it. The
runner's joints have no rotation at rest, so each inverse bind matrix is a translation
by minus the joint's position. Chapter 20.

**Brace.** Holding DOWN in the air before landing. A landing faster than
`hard_landing_speed` is clean with a brace and a stumble without one. Chapter 4.

**Built-in course.** One of the eight courses compiled into the game (and, since Step
9, the server: the list is in `cc-share`), so that a link can name it and the browser,
which has no files, can play it. A course counts as built in only if its fingerprint is
the built-in one's. Chapters 13 and 21.

**Cannonball.** A hazard that a `Cannon` piece fires along the lane toward the start.
Its position at any tick is a formula of the course's seed, so it is never stored in
the state. A hit knocks the body back into a stumble. Chapter 12.

**Cell.** One move × obstacle pair in the primitives table, with a status, keys and a
rule. Chapter 2.

**Center of mass.** The point of a hanging body that swings about the hold,
`swing_length` below the hands. The pendulum's length is measured to it, and a release
starts the flight from it. Chapter 11.

**Claim.** The result a player's game reports with a run (ticks and final hash). The
server ranks its own replay's result, and refuses a run whose replay disagrees with the
claim, which shows a version mismatch instead of hiding it. Chapter 21.

**Clip.** A keyframed motion of the whole skeleton (`cc_rig::Clip`): eleven of them,
one per kind of motion the referee has, each one second long in the glTF file and
never played by the clock: the game seeks it to a phase computed from the state.
Chapter 20.

**Community list.** The shared courses that a player other than their author has
finished (*listed* courses); the game's menu shows up to five after the built-in
courses. Chapter 21.

**Counter-based generator.** A random number generator whose k-th number is computed
directly from the seed and k, with no state to advance: here `splitmix64(seed + k)`.
Cannons use one, so the state a search copies holds no generator. Chapter 12.

**Course.** What a designer writes: spawn, finish, pieces and optional parameters, in
a RON file. Compare *track*. Chapter 3.

**Coyote time.** A few ticks (`coyote_ticks`, 67 ms) after running off an edge during
which a jump is still allowed. Named after the cartoon coyote who runs off cliffs.
Chapter 4.

**Crawl.** The end of a slide when there is no room to stand: the body keeps sliding at
`crawl_speed` until it can stand. Chapter 4.

**Cross-fade.** Moving the clips' weights toward the ones the state asks for over
about 1/15 s, so a change of mode doesn't pop. The only memory of the character's
view, and purely cosmetic. Chapter 20.

**Dead band.** The step heights the rules can't climb: above the jump's apex (0.9 m)
and below the shoulder (1.4 m), so neither a jump nor a ledge grab works. Found by the
World Slicer; recorded for the primitives table. Chapter 22.

**Decision point.** A tick on which the solver may take a choice (jump, slide, grab,
let go) instead of the base policy: any tick of a node's window where the choice could
change something. Chapter 14.

**Default members.** The workspace members Cargo builds when no `-p` is given: every
crate but `cc-game`, so plain `cargo build` doesn't compile Bevy. Chapter 7.

**Determinism.** The same inputs give the same result, bit for bit, on every run and
every platform. Chapter 5.

**Difficulty.** A route's narrowest timing window: its hardest press. Chapter 15.

**Divergence.** Where two runs of nearly the same tape part: the first tick whose
states differ in any bit, and how far apart they get. Some flips reconverge to the same
final hash. Chapter 19.

**Dojo.** The physics lessons, computed by the referee: the jump, the swing, stored
energy. F3. Chapter 18.

**Drive.** `cc_rig::drive`: from a `SimState`, the clips to show with their phases
and weights, the body's tilt, and where each hand must be. A pure function of the
state. Chapter 20.

**Drum lane.** The strip of notes in the game, one per press of the solver's route,
each as long as its window, scrolling toward a line and graded green or red. Chapter 15.

**Edit.** A diff of a course in the World Editor: pieces changed, a piece added or
removed, or the spawn and finish, each with before and after. `History` undoes and
redoes edits. Chapter 16.

**Energy.** In simulated annealing, the value the search climbs: farthest progress for a
course with no route; for a clearable one, more than any course is long, less the size
of the change. Chapter 17.

**EPS.** The contact tolerance (0.1 mm) of the collision code: a body resting exactly
on a surface is on it, not inside it. Chapter 3.

**Exponential smoothing.** Moving a value toward a target by the fraction
$k = 1 - e^{-r \Delta t}$ each frame, which behaves the same at any frame rate. Used
by the camera and the runner's pose. Chapter 8.

**Film.** A replay rendered offscreen into numbered PNG files, with a clock that
advances exactly 1/fps s per frame and a shot list for the camera (`cc-game --film`).
Chapter 22.

**Fingerprint.** A stable hash of everything in a course that affects a run (not its
name). Tapes store it. Chapter 3.

**First person.** The camera at the runner's eyes, placed from the referee's shoulder
and center of mass, looking along the lane (C, `--camera first`). Chapter 22.

**Fixed step.** Advancing a simulation by a constant time step (1/120 s here) however
long frames take. In Bevy, the `FixedUpdate` schedule. Chapters 1 and 7.

**Forward kinematics.** Placing every joint from the joints' rotations, parents
first (`Pose::place`). The rig's tests use it to check poses against the referee's
boxes. Chapter 20.

**Free body.** A body that is running, in the air, sliding, stumbling or running up a
wall. It goes through Step 1's five phases, which since Step 3 are in `fly`. Compare
*attached body*. Chapter 10.

**Ghost.** A second runner drawn see-through, driven by a recorded tape through the
same referee, in lockstep with the run and never touching it. It is the fastest
finished run known for the course: yours, a shared one or, since Step 9, the board's
best (a `--ghost` tape is kept as given). Chapter 13.

**glTF, GLB.** The Khronos format for 3D scenes: JSON for the structure, a binary
buffer for the numbers; GLB packs both in one file. The runner is a GLB written by
`cc-rig`. Chapter 20.

**Golden file.** A tape with the exact result (outcome, ticks, final hash) it must
reproduce, committed to the repository and checked by tests. Chapter 5.

**Grab buffer.** The jump buffer's twin for the hands: a press of Q or E grabs if a
hold or a ledge comes within reach in the next `grab_buffer_ticks` (15 ticks, 125 ms)
while the key is still held. Chapter 10.

**Greedy best-first.** Search ordered by distance to the finish alone: fast, and its
routes can be much slower than A*'s. Chapter 14.

**Hard landing.** A landing faster than `hard_landing_speed` (6.5 m/s downward, the
speed of a drop of about 2.15 m). Without a brace it is a stumble. Chapter 4.

**Held mask.** The bitmask of buttons held during a tick (`Input`). The simulator's
only input; presses are derived from consecutive masks. Chapters 4 and 7.

**Heuristic slack.** How much a heuristic underestimates. A* expands every node whose
cost plus heuristic is below the best route's, so slack decides how much it
expands. Chapter 14.

**Hill climbing.** Local search that keeps the best single move of each round while it
improves; "make it easier" climbs the narrowest window. Chapter 17.

**Hold.** Something to hang from: a bar or a rope (`Track::holds`). Compare *ledge*.
Chapters 10 and 11.

**Ideal ghost.** The solver's fastest route raced as the ghost when there is no other,
until you finish a run of your own. Chapter 14.

**Inverse kinematics (two-bone).** Bending a chain of two bones so its end reaches a
target: the law of cosines places the middle joint, a pole picks its side. The
runner's arms use it to put the hands on holds, clamped to the bones' lengths so it
never stretches. Chapter 20.

**Jump buffer.** A jump pressed in the air is kept for `jump_buffer_ticks` ticks,
counting the press tick, and happens on landing if the runner touches down in time.
Chapter 4.

**Keeper.** A shared course that ten players have finished: it never expires (the
article's word, for characters). Chapter 21.

**Kill plane.** The height (`kill_y`) below which a falling body ends the run.
Chapter 3.

**Lab.** The computer-science lessons, and the game's `Phase::Lab` that shows them with
the Dojo: search, timing, determinism. Chapter 19.

**Lache.** Swinging on a bar, letting go at the front of the swing and flying to the
next bar (`Release × Bars`). Chapter 11.

**Ledge.** A top corner of ground, a wall or a warped wall with open air beside it and
above it, which the hands can catch and pull up onto. Chapter 10.

**Lip.** The top edge of a warped wall, caught as a ledge at the top of a wall run.
Chapter 10.

**Listed.** A shared course that someone besides its author has finished: it is in the
community list and expires after 14 days without a ranked run, instead of 30.
Chapter 21.

**Lockstep.** The ghost and the run at the same tick after every frame. The ghost's
system steps it until its tick equals the run's, rather than once per call. Chapter 13.

**Look-ahead.** In the autopilot, the distance a rollout must cover safely for an
action to count as working. Chapter 6.

**ManualDuration.** A Bevy time strategy that advances the clock by a fixed amount per
update; the game's wiring tests use it to simulate frame rates, and films to advance
exactly one frame's time however long a frame takes to render. Chapters 7 and 22.

**Minimum gain.** The autopilot's rule that a press must get at least 0.5 m farther on
the ground than not pressing. Chapter 6.

**Monkey bars.** A row of bars (`Bars` with a `count` above 1) crossed hand over hand:
the free hand takes the next bar when the swing brings it within reach. Chapter 11.

**ODbL.** The Open Database License of OpenStreetMap's data: free use with
attribution ("© OpenStreetMap contributors") and share-alike for derived databases.
Sliced courses carry the credit in their name and file. Chapter 22.

**One skeleton.** The article's rule that every character is fitted to the same
bones, so reach comes from the referee's numbers and not from a mesh. Here the
skeleton is built from `Params`. Chapter 20.

**Overpass API.** A read-only query service for OpenStreetMap data; with
`[out:json]` and `out geom;` it returns ways with their points, the slicer's input.
Chapter 22.

**Overstep.** The part of a fixed step that has accumulated but not yet run; as a
fraction of the step, the weight for drawing between the last two states.
Chapter 8.

**Pass.** The child of a search node that presses nothing: the state after a whole
window of base policy. Chapter 14.

**Phase.** Where the game is, a Bevy state: `Menu`, `Countdown`, `Running` or `Ended`,
and since Steps 6 and 7 `Edit` and `Lab`. Ticks happen only while `Running`; entering
`Countdown` restarts the run. Chapter 13.

**Piece.** One element of a course: `Ground`, `Wall` or `LowBeam` (Step 1), and
`WarpedWall`, `Bars`, `Rope`, `Trampoline` or `Cannon` (Step 3). Chapters 3 and 10.

**PieceView.** The root entity of one piece of the course in the view, which the
editor picks and drags. Chapter 16.

**Plan.** A run as the ticks of its decisions; `run_plan` plays it with the base policy
in between. Chapter 14.

**Pole.** In two-bone IK, a point the middle joint (the elbow) should bend toward;
the runner's is 30 cm behind the elbow the clip chose. Chapter 20.

**Polish.** Undoing a fix's unneeded changes and shrinking the rest, 5 cm at a time,
while the course stays clearable. Chapter 17.

**Primitives table.** The table of every move against every obstacle kind, decided
before the code and checked by tests. Chapter 2.

**Proof.** A tape that finishes a shared course, sent with it and replayed by the
server instead of a search: the editor sends the solver's route. Chapter 21.

**Proposal.** A clearable variant of a course with no route, with its changes and the
route that proves it. Chapter 17.

**Pump.** Holding A or D while hanging, in the direction the body already swings, to
add `pump_accel` and build up the swing, like kicking your legs on a playground swing
(Chapter 11). On a trampoline, jumping on each contact to build height (Chapter 12).

**Quota.** A daily limit on a shared action, counted per player per UTC day (30 ranked
runs, 3 shared courses) and shown as "N of M left today". Chapter 21.

**Rate limit.** A token bucket per network address in front of every route
(tower_governor): 20 requests at once, then one every 250 ms. Chapter 21.

**Referee.** The simulator, as the single source of truth that every other part asks.
Chapter 1.

**Rest pose.** The skeleton with every joint unrotated: standing, the arms hanging
straight down. Every turn in a clip is relative to it. Chapter 20.

**Restitution.** The fraction of the landing speed that a trampoline bed returns,
between 0 and 1. Chapter 12.

**Rig.** A skeleton, the mesh bound to it and the controls that move it; here the
crate `cc-rig`, which builds the runner's and holds its IK. Chapter 20.

**Rollout.** Copying the simulator's state and stepping the copy ahead with some
inputs, to see what would happen. Used by the autopilot and the debug view.
Chapters 6 and 9.

**Script.** A fixed sequence of choices a search must press, in order, all of them;
timing windows use it. Chapter 15.

**Semi-implicit Euler.** Updating velocity from acceleration first, then position from
the new velocity. Stable and cheap; its error is explained in Chapter 5.

**Share link.** A URL whose query string carries a course (`course=<name>` or
`custom=<deflated RON>`) and optionally a run (`tape=<base64url>`). The receiver checks
and replays the run before racing it. Chapter 13.

**Shot list.** A film's camera script: from given ticks of the run, a zoom (eased),
a view and a time of day (cuts). RON, Appendix E. Chapter 22.

**Simulated annealing.** Random local search that also accepts worse moves, with a
probability that shrinks as a temperature cools; "suggest fixes" uses it, seeded.
Chapter 17.

**Skin.** The binding of a mesh to joints: for each vertex, the joints that move it
and their weights. Every vertex of the runner has one joint with weight 1 (rigid
parts). Chapter 20.

**Skyline.** The profile under the slicer's line: where it runs over a building, the
tallest one there, with touching roofs of equal height merged. Chapter 22.

**SOCD.** Simultaneous opposite cardinal directions: LEFT and RIGHT held together.
Resolved to neutral. Chapter 4.

**SplitMix64.** A small 64-bit mixing function, used here as a counter-based
generator for the cannons' timing. Chapter 12.

**Stable hash.** A hash whose value is fixed by its definition (64-bit FNV-1a here),
unlike `std::hash`, so it can be stored in files and compared across platforms and
versions. Chapter 5.

**Status.** In the primitives table: *Implemented*, *Planned* or *NotApplicable*.
Chapter 2.

**Store.** Where best runs are kept between sessions: a file per course in
`~/.conquer-course/` natively, `localStorage` in a browser, keyed by the course's
fingerprint. Chapter 13.

**Stumble.** The state after a hard landing without a brace, or a cannonball hit on
the ground: slowed, with no control, for `stumble_ticks`. Chapters 4 and 12.

**Surface.** What touching a solid does besides stopping the body: `Firm`, `Warped` (a
wall run) or `Bed` (a bounce). Chapter 10.

**Sweep.** The server's expiry rules applied in one transaction, every hour: past days'
counters, expired shared courses and their runs, old weeks' runs that are not a
player's best, idle players. Chapter 21.

**Tape.** A run as its input changes: `(tick, held mask)` pairs plus the course's
fingerprint. Chapter 5.

**Tape tick, trace tick.** A tape's tick is the tick an input is held during; a trace
prints the state after each step, so the same press shows up there one tick later.
Chapter 5.

**Tick.** One step of the simulation, 1/120 s.

**Time of day.** One of four lighting presets (morning, noon, golden hour, dusk): the
sun's direction, color and strength, the sky and the ambient light (T, `--time-of-day`).
View only. Chapter 22.

**Timing map.** The outcome of a plan with two of its presses moved over a grid of
ticks: a rectangle when their windows are independent, a slanted shape when they
interact. Chapter 19.

**Timing window.** The ticks around a press of a route at which it can be pressed and
the route's remaining keys, in order, can still be played to a finish within 0.25 s of
the route. Measured by moving the press a tick at a time and running a scripted
search. Chapter 15.

**Token.** The secret that proves a player's name to the server: 128 random bits, kept
by the game in its store and by the server only as a SHA-256 hash. Chapter 21.

**Trace diff.** Comparing the tick-by-tick traces of the same tapes before and after
a change to the referee. Step 3 used one to show that its changes left every old run
unchanged. Chapter 10.

**Track.** A course compiled for stepping: solid boxes sorted by x, the parameters and
the fingerprint, and since Step 3 the ledges, holds and cannons. Chapters 3 and 10.

**Varint.** A number written in as few bytes as it needs (LEB128: seven bits per
byte, low bits first, the high bit set on every byte but the last). The binary tape
format is pairs of varints. Chapter 13.

**Wall run.** Running up the curved face of a warped wall: hitting it at
`wall_run_min_speed` or faster turns horizontal speed into upward speed, and the feet
rise $((k v_x)^2 + v_y^2)/2g$. Chapter 10.

**Warped wall.** A wall whose face curves into the ground, so that running into it
turns speed into height. Chapter 10.

**Weekly board.** The leaderboard of runs since Monday 00:00 UTC, beside the all-time
board: newcomers can lead it, and nobody's best is lost (B switches). Chapter 21.

**Weighted A\*.** A* with the heuristic multiplied by a weight above 1: far fewer
expansions, and a route at most that many times slower. `Strategy::QUICK` is
w = 1.5. Chapter 14.

**World Slicer.** `cc-slice` and `cc-cli slice`: buildings from OpenStreetMap along a
line, as a rooftop course starting on the first roof, at the largest scale the solver
clears. Chapter 22.
