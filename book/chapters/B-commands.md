# Appendix B · Command Reference

> [!NOTE]
> This appendix grows with the project. It covers the commands of Steps 0–8 and the
> book's tools.

## cc-cli

Headless tools around the simulator (Chapter 6). Run them with
`cargo run -p cc-cli -- <command>`. A course is named by its file stem in
`assets/courses/` (`training`) or by a path. The courses in the repository are `flat`,
`gaps` and `training` (Step 1), and `warped`, `bars`, `rope`, `bounce` and `cannons`
(Step 3); each has a golden file.

```text
Headless tools for the ConquerCourse simulator

Usage: cc-cli <COMMAND>

Commands:
  table      Print the moves × obstacles table (Step 0)
  params     Print the body's numbers (`Params::EARTH`) and the quantities derived from them
  run        Replay a tape on a course and print the result
  autopilot  Make a tape with the greedy rollout policy
  golden     Check the golden files against the current simulator, or rewrite them
  bench      Measure simulator steps per second
  solve      Search for the fastest route over decision points (Step 5)
  easier     Widen a course's narrowest timing window by small moves of pieces (Step 6)
  fix        Propose small moves of pieces that make an uncleared course clearable (Step 6)
  lab        Print a lesson of the Dojo or the Labs as a table (Step 7)
  rig        Check the runner's glTF file against the rig builder, or rewrite it (Step 8)
  link       Make a share link, or check one with the referee (Step 4)
  help       Print this message or the help of the given subcommand(s)
```

| Command | Options | What it does |
|---|---|---|
| `table` | `--rules`, `--markdown` | the moves × obstacles grid; each cell's rule; Markdown for Appendix D |
| `params` | `--markdown` | `Params::EARTH` and derived quantities; Markdown for Appendix C |
| `run COURSE TAPE` | `--trace N` | replay a tape (a `.tape.ron` or a golden file) and print the summary; with `--trace`, the state every N ticks and at every event |
| `autopilot COURSE` | `--out FILE` | make a tape with the greedy rollout policy and print its input changes |
| `golden` | `--write` | replay every golden file and compare; with `--write`, regenerate them with the autopilot |
| `bench COURSE` | `--runs N` (2000) | replay the autopilot's tape N times and report steps per second |
| `solve COURSE` | `--greedy`, `--weight W`, `--windows`, `--out FILE`, `--max-nodes N` (2,000,000) | search for the fastest route (A* by default), print its presses and, with `--windows`, each press's timing window and the route's difficulty; write its tape (Chapters 14–15) |
| `easier COURSE` | `--out FILE` | hill-climb 10 cm / 5 cm moves of the pieces near the hardest press while the narrowest window widens; print the moves (Chapter 17) |
| `fix COURSE` | `--seed N` (0), `--out FILE` | for a course with no route: anneal the pieces around where it stops, polish, print up to three fixes with their times (Chapter 17) |
| `lab LESSON` | `--course NAME` (gaps) | print a lesson: `jump`, `swing`, `energy`, `search`, `timing` (on the course) or `determinism` (Chapters 18–19) |
| `rig` | `--write` | print the runner's skeleton and check `assets/characters/runner.glb` against the builder; with `--write`, rewrite it (Chapter 20) |
| `link make COURSE [TAPE]` | `--inline`, `--base URL` | a share link for the course and run, with the sizes of the tape and course in each format (Chapter 13) |
| `link check URL` | | decode a link (quote it), load its course, replay its run and print the result; fails unless the run finishes |

`golden` exits with a failure status if any golden file doesn't match, so it can run in
CI. Use `golden --write` only after a deliberate change to the simulator's behavior,
and commit the new files with the change (Chapter 5). `rig` follows the same rule for
the character's file: `rig --write` after a deliberate change to the skeleton, the
clips or the body, committed with the change.

## cc-game

The game (Chapters 7–9 and 13): `cargo run -p cc-game -- [options]`. Play starts at
the menu; `--tape` starts the replay at once.

```text
Usage: cc-game [OPTIONS]

Options:
      --course <COURSE>          Course name in assets/courses/ or a path [default: training]
      --tape <TAPE>              Replay this tape (a .tape.ron or a golden file) instead of reading the keyboard
      --record <RECORD>          Write the run's tape here when it ends
      --screenshot <SCREENSHOT>  Save a screenshot here, then exit
      --shot-tick <SHOT_TICK>    Tick of the screenshot (default, and at the latest: when the run ends)
      --shot-wait <SHOT_WAIT>    Take the screenshot this many frames after it is due [default: 0]
      --exit-on-end              Exit when the run ends
      --no-debug                 Start with the debug view hidden
      --ghost <GHOST>            Race this tape as the ghost (a .tape.ron or a golden file)
      --link <LINK>              Play a share link: a whole URL or its query string (quote it in the shell)
      --fresh                    Keep no best runs: load none from ~/.conquer-course/, save none
      --share-base <SHARE_BASE>  Printed in front of share links, e.g. the address of the web build [default: ""]
      --edit                     Open the World Editor at once (Step 6)
      --edit-run <EDIT_RUN>      With --edit: start "make it easier" (`easier`) or "suggest fixes" (`fix`)
      --shot-after <SHOT_AFTER>  Take the screenshot this many seconds after the start, instead of at a tick
      --lab <LAB>                Open the Dojo and Labs on a tab: jump, swing, energy, search, timing or determinism (Step 7)
      --zoom <ZOOM>              Follow the runner this many times closer than usual (e.g. 3 for a close-up of the character) [default: 1]
      --no-ui                    Hide the HUD, the drum lane and the screens: pictures of the scene alone
```

A screenshot of the menu needs `--shot-tick 0 --shot-wait 40` (the menu never ticks),
and one of the results screen `--shot-wait 20`. Chapter 20's close-ups of the
character were taken with `--zoom 2` to `--zoom 3`, `--no-ui` and `--no-debug`, with a
`--ghost` tape shifted three seconds later so the ghost stays out of the frame.

When a run ends, the game prints its summary, the same fields `cc-cli run` prints:

```text
run ended: Finished after 1406 ticks (11.717 s), hash 049e14e27c3256b3, 9 presses
```

### Keys

| Key | Action |
|---|---|
| A, D, ←, → | run left, right (both held: neutral); while hanging, pump the swing |
| W, ↑, Space | jump |
| S, ↓ | slide while running; hold in the air to brace |
| Q, E | grab with the left, right hand; hold to hang, let go to fly (Step 3) |
| R | restart the run (through the countdown) |
| Tab | toggle the debug view |
| Enter | start (menu); run again (results) (Step 4) |
| Esc | back to the menu |
| W, S, ↑, ↓ | in the menu: choose a course |
| L | on the results screen: print a link to the ghost's run (natively) |
| F2 | from the menu or the results: open the World Editor (Step 6) |
| F3 | from the menu: open the Dojo and the Labs; Esc closes them (Step 7) |

In the World Editor (Chapter 16):

| Key or action | What it does |
|---|---|
| click, drag a piece | select it; move it, snapped to 10 cm |
| arrows, WASD | pan the camera |
| mouse wheel | zoom |
| Ctrl+Z, Ctrl+Y (or Ctrl+Shift+Z; Cmd on a Mac) | undo, redo |
| Delete, Backspace | remove the selected piece |
| Enter | play the course |
| Esc | back to the menu |

In a browser, `&edit` in the address opens the editor, and `&edit=fix` or
`&edit=easier` also starts a helper; `&lab=search` (or another tab) opens the Dojo and
Labs.

## The browser build

```sh
rustup target add wasm32-unknown-unknown          # once
cargo install wasm-bindgen-cli --version 0.2.130  # once; the version in Cargo.lock
web/build.sh                                      # build into web/dist/
python3 -m http.server --directory web/dist 8080  # then open http://localhost:8080/
cargo test -p cc-sim --target wasm32-unknown-unknown --test golden_wasm
```

`web/build.sh` builds `cc-game` with the `web` profile, runs `wasm-bindgen` and, if it
is installed, `wasm-opt`. The page takes a share link's query string:
`http://localhost:8080/?course=training&tape=...`. The last command runs the golden
replays on WebAssembly in node, with `wasm-bindgen-test-runner` (set as the target's
runner in `.cargo/config.toml`).

## Book tools

| Command | What it does |
|---|---|
| `python3 tools/build_book.py all` | generate, check, diagrams, chapters, contents, PDF |
| `python3 tools/build_book.py check [FILES]` | validate includes, anchors, images, headings |
| `python3 tools/build_book.py generate` | rewrite `book/generated/*.md` with `cc-cli` |
| `python3 tools/build_book.py md` | expand includes into `book/chapters/` |
| `python3 tools/build_book.py diagrams` | render `book/diagrams/*.dot` to SVG |
| `python3 tools/build_book.py contents` | refresh the contents in `book/README.md` |
| `python3 tools/build_book.py pdf [--only NN]` | the whole PDF, or a preview of matching chapters |
| `python3 tools/anchor.py FILE NAME START [END]` | insert an `ANCHOR`/`ANCHOR_END` pair around a region |

`anchor.py` finds the first line containing START and the first line at or after it
containing END (or, without END, the closing brace at the start line's indentation), and
accepts `--end-offset N` to move the end and `--comment` to choose the comment marker
(by default `#` for `.toml` and `.py` files, `//` otherwise). In zsh, call it through a
function rather than a variable, since zsh doesn't split a variable into words.
