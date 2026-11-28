# Appendix H · Further Reading

> [!NOTE]
> The sources of the whole project, Steps 0–10.

## The original

- Han Qi, "ConquerCourse: Building a Physics and Computer Science Ninja game", Level Up
  Coding, November 2026:
  <https://levelup.gitconnected.com/conquercourse-building-a-physics-and-computer-science-ninja-game-1b25ba567936>.
  It is not part of the repository (a local copy can be kept in `references/`, which
  git ignores). The sections "Simulator on a single 120Hz Clock", "Try one: the Search
  Lab", "Challenges" and "Upfront planning Move-Obstacle Interactions" are the ones
  this project draws on most; for Steps 9 and 10, "Network Effects",
  "User Generated Content and Abuse Protection", "Programmatic filming" and the design
  problem "In World Slicer, keep the part above the slice or below it?"
- The game itself: <https://conquercourse.pages.dev/>.

## Bevy Beyond Games

Luciano Di Cocco, *Bevy Beyond Games: Building Simulations, Visualizations and Tools
with Rust's Data-Driven Engine*, three volumes, Bevy 0.20. The chapters each step uses:

| Step | Topic | Chapters |
|---|---|---|
| 1 | fixed step, headless apps, testing | Vol 1 Ch 9, 11, 14 |
| 1 | reproducible physics and randomness | Vol 2 Ch 2, 11 |
| 2 | app, plugins, schedules, messages | Vol 1 Ch 4, 7 |
| 2 | rendering, gizmos, UI, screenshots | Vol 1 Ch 18, 19, 21, 24 |
| 2 | build profiles | Vol 1 Ch 28, App A |
| 2 | input actions, cameras | Vol 3 Ch 4, 5 |
| 4 | states; WebAssembly; saving; recording and replay | Vol 1 Ch 10, 28; Vol 2 Ch 3, 17 |
| 5 | performance, async tasks; routing with A* | Vol 1 Ch 12, 13; Vol 2 Ch 12 |
| 6 | picking, egui, inspectors, workbench, selection | Vol 1 Ch 22, 23; Vol 3 Ch 1, 2, 8, 10 |
| 9 | async ecosystems, HTTP | Vol 2 Ch 5 |
| 10 | large worlds, realistic views, offscreen capture | Vol 3 Ch 11, 13; Vol 1 Ch 24 |

## Simulation and determinism

- Glenn Fiedler, "Fix Your Timestep!":
  <https://gafferongames.com/post/fix_your_timestep/>. The classic explanation of fixed
  steps, accumulators and interpolation (Chapters 7–8).
- Glenn Fiedler, "Floating Point Determinism":
  <https://gafferongames.com/post/floating_point_determinism/>. What makes
  floating-point results differ across machines (Chapter 5).
- The FNV hash: <http://www.isthe.com/chongo/tech/comp/fnv/> (Chapter 5).

## Algorithms

- P. E. Hart, N. J. Nilsson and B. Raphael, "A Formal Basis for the Heuristic
  Determination of Minimum Cost Paths", *IEEE Transactions on Systems Science and
  Cybernetics* 4(2), 1968: A* and why an admissible heuristic gives optimal paths
  (Chapter 14).
- I. Pohl, "Heuristic search viewed as path finding in a graph", *Artificial
  Intelligence* 1(3–4), 1970: weighted heuristics and their bounded suboptimality
  (Chapter 14).
- Amit Patel's notes on A* for games: <https://theory.stanford.edu/~amitp/GameProgramming/>,
  including ties, heuristics and their slack (Chapter 14).
- S. Kirkpatrick, C. D. Gelatt and M. P. Vecchi, "Optimization by Simulated
  Annealing", *Science* 220(4598), 1983 (Chapter 17).
- On the pendulum's exact period and the arithmetic-geometric mean: J. M. Borwein and
  P. B. Borwein, *Pi and the AGM*, Wiley, 1987 (Chapter 18).

## The server

- The SQLite documentation on window functions, which give each player's best and the
  ranks (Chapter 21): <https://www.sqlite.org/windowfunctions.html>; on upsert,
  which keeps the best of a week: <https://www.sqlite.org/lang_upsert.html>; and on
  write-ahead logging: <https://www.sqlite.org/wal.html>.
- The generic cell rate algorithm behind governor's token buckets:
  <https://docs.rs/governor/latest/governor/_guide/index.html>.
- MDN on `Number.MAX_SAFE_INTEGER`, why 64-bit ids travel as text:
  <https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Number/MAX_SAFE_INTEGER>.

## Maps, light and film

- OpenStreetMap's copyright and the Open Database License (Chapter 22):
  <https://www.openstreetmap.org/copyright>.
- The Overpass API and its query language, including the `around` filter:
  <https://wiki.openstreetmap.org/wiki/Overpass_API>; the tags the slicer reads:
  <https://wiki.openstreetmap.org/wiki/Key:height> and
  <https://wiki.openstreetmap.org/wiki/Key:building:levels>.
- Eric Haines, "Point in Polygon Strategies", *Graphics Gems IV*, Academic Press,
  1994: the crossing-number test and its rule for points on the line (Chapter 22).
- ffmpeg, for turning a film's frames into a video: <https://ffmpeg.org>.

## Characters and animation

*Bevy Beyond Games* does not cover skeletal animation; Step 8 (Chapter 20) used these.

- The glTF 2.0 specification, Khronos Group:
  <https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html>. The GLB container,
  accessors, skins and inverse bind matrices, and animation samplers.
- Bevy's animation examples for 0.20 (`examples/animation/` in the Bevy repository:
  `animated_mesh`, `animation_graph`, `custom_skinned_mesh`):
  <https://github.com/bevyengine/bevy/tree/v0.20.1/examples/animation>.
- The article's section "One skeleton, so courses still work", and its regret about
  an animation that "had to cheat by blending" (Chapter 20).

## Crates

- Bevy 0.20.1: <https://bevy.org>, <https://docs.rs/bevy/0.20.1>.
- leafwing-input-manager 0.22: <https://docs.rs/leafwing-input-manager/0.22.0>.
- serde and RON: <https://serde.rs>, <https://docs.rs/ron>.
- libm 0.2, a pure-Rust port of musl's math library, for the simulator's `sinf`,
  `cosf` and `atan2f` (Chapters 5 and 11): <https://docs.rs/libm>.
- clap: <https://docs.rs/clap>.
- glam 0.33, Bevy's vector math, used directly by `cc-rig` (Chapter 20):
  <https://docs.rs/glam/0.33.12>.
- serde_json, for the glTF file's JSON, and gltf 1.4 (read back in tests only)
  (Chapter 20): <https://docs.rs/serde_json>, <https://docs.rs/gltf/1.4.1>.
- base64 0.23 (share links, Chapter 13): <https://docs.rs/base64>.
- miniz_oxide 0.9, pure-Rust deflate, which builds for WebAssembly unchanged:
  <https://docs.rs/miniz_oxide>.
- wasm-bindgen and web-sys (the browser build): <https://rustwasm.github.io/docs/wasm-bindgen/>,
  <https://docs.rs/web-sys>.
- egui_plot 0.37 (the Dojo's and the Labs' plots, Chapters 18–19):
  <https://docs.rs/egui_plot/0.37.0>.
- bevy_egui 0.43 and egui 0.36 (the World Editor's panel, Chapter 16):
  <https://docs.rs/bevy_egui/0.43.1>, <https://docs.rs/egui>.
- RFC 4648, section 5, for the base64url alphabet:
  <https://www.rfc-editor.org/rfc/rfc4648#section-5>.
- axum 0.8 and tokio 1 (the server, Chapter 21): <https://docs.rs/axum/0.8.9>,
  <https://tokio.rs>.
- rusqlite 0.43 with the `bundled` SQLite: <https://docs.rs/rusqlite/0.43.0>.
- tower_governor 0.8 (rate limits) and tower-http 0.7 (CORS, static files):
  <https://docs.rs/tower_governor/0.8.0>, <https://docs.rs/tower-http/0.7.1>.
- sha2 0.11 and getrandom 0.4 (tokens): <https://docs.rs/sha2>,
  <https://docs.rs/getrandom>.
- ehttp 0.7, the game's HTTP client, ureq natively and `fetch` in a browser:
  <https://docs.rs/ehttp/0.7.3>.
