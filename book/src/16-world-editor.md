# The World Editor

The original ConquerCourse let players build courses, and its editor did something
most level editors don't: it told you whether your course could be finished. That is
a referee's job, and this project has one. Step 6 builds the editor around it: drag
pieces in the lane, type their numbers in a panel, undo and redo, and after every edit
the solver of Chapter 14 says "fastest 12.40 s" or "no route; stuck at x = 34.0 m".
Two buttons ask the solver for more: make the course easier, or suggest how to fix a
course that can't be finished. Those are the subject of Chapter 17; this chapter is
about the editor itself.

The rule that shaped it is the one that shaped the game: the editor changes the course,
never a run. Every change is a small diff of the course, validated by `cc-sim`, applied
the same way the menu applies a change of course, and judged by the solver from
scratch. Nothing the editor draws or remembers can make a course clearable that the
referee says is not.

**In this chapter you will learn:**

- how the editor fits the game's phases, and why each piece is drawn under a root of its
  own;
- how a piece is picked and dragged with Bevy's mesh picking, snapped to a grid, and
  committed only when the drag ends;
- how edits are diffs, and how undo, redo and the merging of a dragged number work;
- how the panel is built with bevy_egui 0.43 and egui 0.36, by collecting commands and
  running them afterward;
- how the live verdict reuses the solver with different settings, and how long work
  runs off the frame natively and in a browser;
- what was found while building it, including a run of black screenshots that had
  nothing to do with the code.

## A phase for editing

### Opening the editor

The editor is a fifth phase, `Phase::Edit`, next to Chapter 13's four. F2 opens it
from the menu or the results screen, `--edit` from the command line, and `&edit` in a
browser's address. Entering it resets the run, like entering the menu, so the runner
waits at the spawn while you edit; Enter plays the course from the countdown, and Esc
goes back to the menu.

`crates/cc-game/src/editor.rs` holds the editor's state:

```rust
{{#include ../../crates/cc-game/src/editor.rs:state}}
```

and its plugin:

```rust
{{#include ../../crates/cc-game/src/editor.rs:plugin}}
```

Everything runs only in `Phase::Edit`, except attaching observers to new pieces, which
must also happen when a course is built outside the editor. In the editor, the
follow camera of Chapter 8 is off (`follow_camera.run_if(not(in_state(Phase::Edit)))`
in the view), and the editor places the camera itself: the arrows or WASD pan, the wheel
zooms, and the view looks straight at the lane, so that a drag on screen is a drag in
the lane.

### A root per piece

Chapter 8 drew the course as boxes under one root, which Chapter 13 made replaceable.
The editor needs to pick and move *one* piece, so each piece now has a root of its own,
with its index in the course:

```rust
{{#include ../../crates/cc-game/src/view.rs:pieces}}
```

The change is at the top of the loop: a `PieceView(index)` entity with a transform,
and the piece's meshes as its children. Moving the root's transform moves the
whole piece, posts and rails included. A rope's pivot is a child too, so it moves with
its beam.

## Picking and dragging

### Observers on pieces

Bevy's mesh picking is not part of `DefaultPlugins` (*Bevy Beyond Games*, Volume 1,
Chapter 22); the editor adds `MeshPickingPlugin`. Then every mesh can be hit by the
pointer, and pointer events bubble up the hierarchy, from the mesh to its piece's root
to the course's root. The editor listens at the piece's root, with four observers
attached to every new `PieceView`:

```rust
{{#include ../../crates/cc-game/src/editor.rs:drag}}
```

Five details matter.

**Which piece.** An observer on an entity sees events from its children too, and
`event_target()` is the entity the observer is on (the bubbling has reached it), so it is
the piece's root whichever mesh was hit. An observer that handles an event stops its
bubbling with `propagate(false)`.

**Only in the editor.** The observers exist in every phase, so `select` and
`drag_start` check the phase first, and the other two act only on a drag that
`drag_start` began. A click on a wall during a run does nothing.

**Where in the lane.** A pointer position is in window pixels. The drag converts it to a
point in the lane: the camera's ray through the pixel, intersected with the plane z = 0,
where the simulator's world lives. The offset of the drag is the difference between the
point under the pointer now and where it grabbed the piece, so the grabbed point stays
under the pointer at any zoom. Adding up the event's `delta`, the change in screen
pixels since the previous drag event, would drift as soon as the camera moved;
*Bevy Beyond Games*, Volume 1, Chapter 22, makes the same point. The intersection is one
division: the ray's origin plus its direction times $t = -z_0 / d_z$.

**Snapping.** The offset is rounded to 10 cm. Positions on a course are decimals that a
designer reads, and a grid keeps them so.

**Once, at the end.** While the pointer moves, only the piece's view moves. The course
changes once, when the drag ends, so one drag is one edit and one undo, and the solver
is asked once. If the moved piece makes the course invalid (the ground dragged out
from under the spawn, say), the edit is refused and the view snaps back.

### Seeing it

The selected piece has a yellow outline, drawn with gizmos (*Bevy Beyond Games*,
Volume 1, Chapter 19) and following the drag:

```rust
{{#include ../../crates/cc-game/src/editor.rs:gizmos}}
```

The spawn is a white circle and the finish a yellow line. The teal shapes are Chapter
17's.

![The World Editor on a short course with a 2.9 m wall, after "Make it easier": the panel shows the verdict (fastest 5.23 s, hardest press 158 ms), the two pieces, and the helper's result, the hardest press from 158 ms to 208 ms by moving one piece; the teal outline is where the wall would go, 0.6 m lower. The HUD at the top left repeats the verdict.](../images/screens/ch16_make_easier.png)

## Edits as diffs

### Edit and History

PLAN.md asks for an undo stack "holding course diffs". `crates/cc-game/src/edit.rs` has
no Bevy in it:

```rust
{{#include ../../crates/cc-game/src/edit.rs:edit}}
```

An edit carries both sides of what it changed: the pieces it moved (as Chapter 17's
`Change`, a piece before and after), the piece it added or removed with its index, or
the spawn and finish. `apply` and `revert` are each other's inverse, and a history is
two stacks:

```rust
{{#include ../../crates/cc-game/src/edit.rs:history}}
```

A new edit clears the redo stack, as in every editor: once you change something after an
undo, the undone future is gone.

`push_field` exists for the panel. Dragging a number with the mouse changes it a little
every frame, and each change is an edit of the course. Without merging, undoing one drag
of a number would take dozens of Ctrl+Z. So a field edit of the same fields as the
previous edit, one piece's or the course's frame, extends that edit: `extend` replaces
its "after" instead of adding a new edit. Merging stops at `seal`, which the panel calls
on every frame in which no number is being dragged or typed into: two drags of the
same number are two undos, but one drag is one, however many frames it lasts. Any
other edit, or an undo or redo, also ends the merging. The test walks the history both
ways over every kind of edit:

```rust
{{#include ../../crates/cc-game/src/edit.rs:history_test}}
```

### Applying an edit

Every edit, from a drag, the panel, a key or a helper, goes through one function:

```rust
{{#include ../../crates/cc-game/src/editor.rs:apply}}
```

It applies the edit to a copy of the active course and asks `Course::validate`, the
same validation as loading a course from a file (Chapter 3). An invalid course is
refused with the validation's own message, shown in the panel, and nothing changes. A
valid course is recorded in the history: an edit from the panel's numbers, of a piece
or of the frame, goes through `push_field`, to be merged; everything else is pushed
whole. Results of the helpers
belong to the old course, so `forget_tuning` drops them. Then the course goes to
`Switch::to`, the function the menu uses to change course (Chapter 13): a fresh run,
your best run on the new course as the ghost (none, usually), the address bar's link
(in a browser, the link now carries the edited course), and a rebuilt scene. The solver
notices the new `ActiveCourse` and starts judging it.

Undo and redo don't validate: every course in the history was valid when it was
recorded. They also drop a selection that no longer exists, such as the piece of an
undone `Add`.

## The panel

### bevy_egui and egui 0.36

The panel is bevy_egui 0.43, the release for Bevy 0.20 (*Bevy Beyond Games*, Volume 1,
Chapter 23), without its clipboard and URL features, which the editor doesn't need:

```toml
{{#include ../../Cargo.toml:dependencies}}
```

The first version used `egui::SidePanel::right`, which every egui example on the web
uses, and did not compile: egui 0.36 replaced `SidePanel` and `TopBottomPanel` with
`egui::Panel`, shown inside a `Ui` rather than on the context. *Bevy Beyond Games*
builds a root `Ui` for its panels and notes the catch: egui then counts the pointer as
over egui only where it is actively used, so a click on a panel's empty space would fall
through to the scene behind it. A click on the editor's panel must never select the
wall behind it, so the editor uses an `egui::Window` anchored to the right edge instead.
egui knows a window is an area, and bevy_egui's picking backend then blocks every
pointer event beneath it.

### Collecting commands

The panel is drawn every frame by one system in `EguiPrimaryContextPass`, the schedule
bevy_egui runs for UI code. egui's closures borrow the UI; editing the course from
inside them would also borrow the course, the history and the active course, all at
once. So the panel only collects what was clicked:

```rust
{{#include ../../crates/cc-game/src/editor.rs:commands}}
```

and a function carries the commands out after the panel is drawn:

```rust
{{#include ../../crates/cc-game/src/editor.rs:run_command}}
```

`course` borrows the active course from `switch` without copying it. The commands that
read it (the frame's "before", the index of an added piece, the piece to remove) do so
before `apply` borrows `switch` mutably, which the borrow checker accepts because the
shared borrow is not used after that point. `save` names the file after the course's
fingerprint, and `write_course` returns any failure, from creating the directory, from
RON or from the disk, through `?` as one error for the panel's message.

The panel itself is long but plain:

```rust
{{#include ../../crates/cc-game/src/editor.rs:panel}}
```

From top to bottom: the course's name; play, menu, undo and redo; the solver's verdict
(the same line the HUD shows, Chapter 14); the last message, such as why an edit was
refused; the spawn and the finish; the pieces, a list in which a click selects; buttons
that add a piece of each kind near the camera; the selected piece's numbers and a
delete button; the two helpers of Chapter 17; and "Save", which writes the course
natively in a `courses` directory next to the best runs (in a browser the address bar
already holds it). With a leaderboard server, Step 9 put "Share" beside it, which sends
the course to the server with the live verdict's route as its proof (Chapter 21).

The Add buttons come from a table outside the panel, `KINDS`: eight pairs of a name and
a `fn(f32) -> Piece` that makes a valid piece of that kind at a given x (each entry is a
closure that captures nothing, which Rust coerces to a plain function pointer).
`new_piece` snaps the camera's x to the grid before calling it, so a new piece starts
on the same 10 cm grid as a dragged one.

The numbers are drag values, one function per kind of piece:

```rust
{{#include ../../crates/cc-game/src/editor.rs:fields}}
```

Each field reports a `FieldUse`: whether its value changed, and whether it is still in
use, dragged or holding the keyboard focus. `FieldUse` implements `BitOr`, so `|`
combines the fields of a piece into one report, and `From<egui::Response>` makes it
from the widget's answer. `|` rather than `||` is deliberate: `||` would stop drawing
the fields after the first one that changed. The panel collects every field's report
of the frame and calls `History::seal` when none is in use. egui's `Response` has a
`|` of its own, but its `has_focus` only asks about the first widget's id, so it can't
say whether any of them is focused. Two tests drive a real egui context with pointer
and text events: a dragged number is in use until the button is released, and a
number typed into stays in use until a click elsewhere.

### Keys

```rust
{{#include ../../crates/cc-game/src/editor.rs:keys}}
```

Ctrl+Z and Ctrl+Y (or Ctrl+Shift+Z; Cmd on a Mac) undo and redo, Delete or Backspace
removes the selected piece, Enter plays and Esc leaves. None of them, and no panning,
act while egui wants the keyboard: typing "1.5" into a field must not undo anything,
and Backspace in a field must not delete a piece. That is `EguiWantsInput`, which
bevy_egui writes after each pass; the wheel likewise zooms (between 5 and 60 m) only
when egui doesn't want the pointer, so that scrolling the list of pieces doesn't move
the camera. The game's own phase keys (Chapter 13) skip `Phase::Edit` for the same
reason; the editor reads its keys itself.

## The live verdict

### The solver, with other settings

The editor has no solver of its own. The solver plugin of Chapter 14 already restarts
whenever the active course changes, and every edit changes it. What changes in the
editor is the search:

```rust
{{#include ../../crates/cc-game/src/solver.rs:job}}
```

In play the job runs A* with two million nodes, for the fastest route. In the editor it
runs weighted A* ($w = 1.5$, `Strategy::QUICK`) with 300,000 nodes: Chapter 14 measured
it within a tick of A* on seven courses and 7 ticks slower on bars, and a hundred times
cheaper or more on the hardest ones, and in an editor an answer in a fraction of a
second matters more than the last tick. Entering the editor sets `SolverSettings::EDIT`,
leaving it sets `PLAY`.

A course with no route is where the limit shows. A* proves there is no route only by
exhausting every reachable state, which on a long course can be millions of nodes; the
editor's search stops at 300,000 and reports where its farthest state got. For a course
stopped by a wall that is what you want to know: "no route; stuck at x = 44.8 m", the
foot of the wall.

Because the job restarts on every change, the verdict never refers to an older course
than the one on screen. A drag commits once, so it costs one search; dragging a number
in the panel commits every frame, and each new job drops the previous one, which the
async pool cancels at its next yield (Chapter 14).

### Work that doesn't stall a frame

Chapter 17's helpers run for tens of seconds. They are driven like the solver's job, and
the pattern is now a small generic type:

```rust
{{#include ../../crates/cc-game/src/work.rs:work}}
```

A `Work<T>` wraps a closure that does a slice of resumable work and returns the result
once there is one. Natively the closure runs on the async compute pool, 10,000 nodes
at a time, and yields between slices; in a browser, `poll` calls it once per frame with
a budget of 2,000 nodes. Either way `poll` is what the editor calls each frame, and it
returns the result once, then goes back to `Idle`. The editor starts and polls its two
helpers this way:

```rust
{{#include ../../crates/cc-game/src/editor.rs:jobs}}
```

## How it was built

The order was: the pure parts first (`edit.rs` and its tests, then Chapter 17's
`tune.rs` with its command-line tools), then the per-piece roots in the view, the phase,
the observers and the drag, the panel, and last the live verdict's settings and the
`Work` driver.

The first compile of the panel failed on `SidePanel`, and the fix was the window
described above. The second problem was not in the code at all. The first screenshot of
the editor, taken 40 seconds after start so that a helper could finish, came out black:
a 15,057-byte PNG, the same black image the development log recorded during Step 3 and
never explained. A screenshot of the editor at 4 seconds was black too, and so was a
screenshot of the plain menu, which had worked an hour earlier, from a binary whose
only change was the editor. The machine's input had been idle for 23 minutes, while the
display reported itself awake. The likely cause is that the idle session's windows were
no longer presented (a screen saver or a lock), so Bevy read back a black frame; that
would also explain Step 3's intermittent black shots, and it was not confirmed. The
editor's first screenshots were taken from the browser build in headless Chrome, which
renders without a window, as in Chapter 13; that also checked that the editor works in
WebAssembly, egui included. The two in this book were retaken natively, in a session
kept awake, after the arms were shortened (`--edit --course <file> --edit-run easier`
with `--screenshot` and `--shot-after`).

## Common pitfalls

- **Committing on every drag event.** One drag should be one edit and one search: move
  the view while dragging, change the course at the end.
- **Converting drags with `delta`.** Pixel deltas drift with the camera; intersect the
  pointer's ray with the lane instead.
- **Letting the panel's clicks reach the scene.** Use an egui area (a window) so the
  picking backend blocks what is under it, and check `EguiWantsInput` before acting on
  keys.
- **Undo per frame.** A number dragged in a panel is one edit to a person; merge the
  edits of one drag, and only of one: the next drag of the same number is another.
- **Borrowing everything inside egui's closures.** Collect commands; run them after.
- **Trusting a screenshot of an idle session.** Black frames from a session whose
  windows are not presented look like a rendering bug; check the session before the
  code.

## Summary

- `Phase::Edit` (F2, `--edit`, `&edit`) edits the active course; the runner waits at the
  spawn, Enter plays, Esc leaves. The editor places the camera itself.
- Each piece is drawn under a `PieceView(index)` root. Mesh picking and four observers
  per root select and drag pieces; the drag converts the pointer to the lane with a
  ray-plane intersection, snaps to 10 cm, moves only the view, and commits one edit when
  it ends.
- Edits are diffs (`Edit`: pieces changed, a piece added or removed, the spawn and the
  finish) with `apply` and `revert`; `History` is two stacks, and the edits of one drag
  or one typed value are merged until the panel seals them. Every edit is validated
  by `cc-sim` and applied through `Switch::to`.
- The panel is an anchored egui window (egui 0.36 has no `SidePanel`) that collects
  commands and runs them afterward.
- The live verdict is the solver plugin with `SolverSettings::EDIT`: weighted A*, 300,000
  nodes, restarted on every edit. `Work<T>` runs long work on the async pool natively and
  a slice per frame in a browser.

## Exercises

1. Make the spawn and the finish line draggable in the lane, like pieces.
   *Hint:* they are not meshes; give them small pickable meshes of their own, or test the
   pointer against them in a system that runs only when no piece was picked.
2. Add duplicate (Ctrl+D): a copy of the selected piece 2 m further along.
   *Hint:* it is an `Edit::Add` of a `nudge`d copy; the history needs nothing new.
3. Show the verdict on the pieces: color the piece the runner gets stuck at.
   *Hint:* `Verdict::NoRoute` has the farthest x; find the piece whose extent starts
   just after it.
4. Merge undo steps by time instead of by field: edits within half a second of each
   other are one undo.
   *Hint:* store the time of the last push; `push_field` decides whether to merge.
5. Debounce the live verdict: start the job only when the course has not changed for
   0.3 s.
   *Hint:* `start_job` runs on `resource_changed::<ActiveCourse>`; make it set a timer
   instead, and start the job when the timer fires.
