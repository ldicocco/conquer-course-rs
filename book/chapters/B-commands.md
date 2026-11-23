# Appendix B · Command Reference

> [!NOTE]
> This appendix grows with the project. It covers the commands of Steps 0–3 and the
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

`golden` exits with a failure status if any golden file doesn't match, so it can run in
CI. Use `golden --write` only after a deliberate change to the simulator's behavior,
and commit the new files with the change (Chapter 5).

## cc-game

The game (Chapters 7–9): `cargo run -p cc-game -- [options]`.

```text
Usage: cc-game [OPTIONS]

Options:
      --course <COURSE>          Course name in assets/courses/ or a path [default: training]
      --tape <TAPE>              Replay this tape (a .tape.ron or a golden file) instead of reading the keyboard
      --record <RECORD>          Write the run's tape here when it ends
      --screenshot <SCREENSHOT>  Save a screenshot here, then exit
      --shot-tick <SHOT_TICK>    Tick of the screenshot (default, and at the latest: when the run ends)
      --exit-on-end              Exit when the run ends
      --no-debug                 Start with the debug view hidden
```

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
| R | restart the run |
| Tab | toggle the debug view |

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
