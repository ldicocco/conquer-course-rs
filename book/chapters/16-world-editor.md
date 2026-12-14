# Chapter 16 · The World Editor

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
/// Drags snap to this grid, m.
const SNAP: f32 = 0.1;

/// What to start when the editor opens: nothing, or a tuning job at once (for
/// scripts and the book's screenshots).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorStart {
    #[default]
    Nothing,
    Easier,
    Fix,
}

/// `easier` or `fix`, for `--edit-run` and `&edit=`.
impl std::str::FromStr for EditorStart {
    type Err = crate::UnknownName;

    fn from_str(name: &str) -> Result<EditorStart, crate::UnknownName> {
        match name {
            "easier" => Ok(EditorStart::Easier),
            "fix" => Ok(EditorStart::Fix),
            _ => Err(crate::UnknownName::new(name, "easier or fix")),
        }
    }
}

/// The editor's state.
#[derive(Resource, Default)]
pub struct Editor {
    pub selected: Option<usize>,
    pub history: History,
    /// Why the last edit was refused, or what the last command did.
    pub message: Option<String>,
    drag: Option<Drag>,
    easier: Work<Easier>,
    easier_found: Option<Easier>,
    fixes: Work<Vec<Proposal>>,
    proposals: Vec<Proposal>,
    /// The changes shown in teal (a fix, or "make it easier"), and the path of the
    /// route on the changed course, if known.
    preview: Option<(Vec<Change>, Vec<Vec3>)>,
    camera: EditCamera,
}

/// A piece being dragged: where the pointer grabbed it in the lane, and the snapped
/// offset so far.
struct Drag {
    piece: usize,
    start: Vec2,
    offset: Vec2,
}

/// The editor's own camera: it looks at (`x`, `y`) in the lane from `distance` m.
#[derive(Clone, Copy, Debug)]
struct EditCamera {
    x: f32,
    y: f32,
    distance: f32,
}

impl Default for EditCamera {
    fn default() -> Self {
        EditCamera {
            x: 0.0,
            y: 1.0,
            distance: 18.0,
        }
    }
}
```

and its plugin:

```rust
pub struct EditorPlugin(pub EditorStart);

impl Plugin for EditorPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<EguiPlugin>() {
            app.add_plugins(EguiPlugin::default());
        }
        app.add_plugins(MeshPickingPlugin)
            .insert_resource(self.0)
            .init_resource::<Editor>()
            .add_systems(OnEnter(Phase::Edit), enter)
            .add_systems(OnExit(Phase::Edit), leave)
            .add_systems(Update, attach_observers)
            .add_systems(
                Update,
                (keys, move_camera, poll_jobs, draw_gizmos)
                    .chain()
                    .run_if(in_state(Phase::Edit)),
            )
            .add_systems(EguiPrimaryContextPass, panel.run_if(in_state(Phase::Edit)));
    }
}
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
// Holds are numbered in the order of the pieces, as `Track::holds` numbers them.
let mut holds = 0u16;
// Walls are drawn down to the pit's floor (they are solid all the way down).
let pit = active.course.kill_y + 0.5;
for (index, piece) in active.course.pieces.iter().enumerate() {
    // Each piece under a root of its own: the editor picks and drags it (Step 6).
    let root = (
        PieceView(index),
        Transform::default(),
        Visibility::default(),
    );
    commands.spawn(root).with_children(|commands| match *piece {
        Piece::Ground { x0, x1, top } => {
            let y0 = top - GROUND_DEPTH;
            let solid = Aabb {
                x0,
                x1,
                y0,
                y1: top,
            };
            spawn_box(commands, meshes, ground.clone(), solid, LANE_DEPTH);
        }
        Piece::Wall { x0, x1, top } => {
            let material = wall.clone();
            spawn_wall(commands, meshes, material, (x0, x1), top, pit);
        }
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => {
            let (y0, y1) = (bottom, bottom + thickness);
            let solid = Aabb { x0, x1, y0, y1 };
            spawn_box(commands, meshes, beam.clone(), solid, LANE_DEPTH + 0.6);
            // Posts at both ends, behind and in front of the lane: decoration only.
            for x in [x0 + 0.1, x1 - 0.1] {
                for z in [-(LANE_DEPTH * 0.5 + 0.2), LANE_DEPTH * 0.5 + 0.2] {
                    commands.spawn((
                        Mesh3d(meshes.add(Cuboid::new(
                            0.15,
                            bottom + thickness + 3.0,
                            0.15,
                        ))),
                        MeshMaterial3d(post.clone()),
                        Transform::from_xyz(x, (bottom + thickness - 3.0) * 0.5, z),
                    ));
                }
            }
        }
        Piece::WarpedWall { x0, x1, top } => {
            let material = warped.clone();
            spawn_wall(commands, meshes, material, (x0, x1), top, pit);
            // A pale lip along the top of the face: what the hands grab.
            let material = lip_color.clone();
            let lip = (x0 - 0.03, x0 + 0.12);
            spawn_wall(commands, meshes, material, lip, top + 0.02, top - 0.1);
        }
        Piece::Bars {
            x0,
            y,
            spacing,
            count,
        } => {
            let x1 = x0 + spacing * f32::from(count.saturating_sub(1));
            for i in 0..count {
                commands.spawn((
                    Mesh3d(meshes.add(Cylinder::new(0.06, LANE_DEPTH + 0.4))),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(x0 + spacing * f32::from(i), y, 0.0)
                        .with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
                ));
            }
            holds += count;
            // Side rails and four posts: decoration only.
            for z in [-(LANE_DEPTH * 0.5 + 0.2), LANE_DEPTH * 0.5 + 0.2] {
                let rail = Aabb {
                    x0: x0 - 0.3,
                    x1: x1 + 0.3,
                    y0: y - 0.04,
                    y1: y + 0.04,
                };
                let (cx, cy) = ((rail.x0 + rail.x1) * 0.5, y);
                commands.spawn((
                    Mesh3d(meshes.add(Cuboid::new(rail.x1 - rail.x0, 0.08, 0.08))),
                    MeshMaterial3d(post.clone()),
                    Transform::from_xyz(cx, cy, z),
                ));
                for x in [x0 - 0.3, x1 + 0.3] {
                    commands.spawn((
                        Mesh3d(meshes.add(Cuboid::new(0.12, 6.0, 0.12))),
                        MeshMaterial3d(post.clone()),
                        Transform::from_xyz(x, y - 3.0, z),
                    ));
                }
            }
        }
        Piece::Rope { x, top, length } => {
            // A beam across the lane to hang the rope from, and the rope itself
            // on a pivot at the anchor, so it can swing.
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.2, 0.2, LANE_DEPTH + 0.6))),
                MeshMaterial3d(post.clone()),
                Transform::from_xyz(x, top + 0.1, 0.0),
            ));
            commands.spawn((
                RopeView {
                    hold: holds,
                    drawn: 0.0,
                },
                Transform::from_xyz(x, top, 0.0),
                Visibility::default(),
                children![(
                    Mesh3d(meshes.add(Cylinder::new(0.03, length))),
                    MeshMaterial3d(rope_color.clone()),
                    Transform::from_xyz(0.0, -length * 0.5, 0.0),
                )],
            ));
            holds += 1;
        }
        Piece::Trampoline { x0, x1, top, .. } => {
            let frame = Aabb {
                x0,
                x1,
                y0: top - GROUND_DEPTH,
                y1: top - 0.06,
            };
            spawn_box(commands, meshes, post.clone(), frame, LANE_DEPTH);
            let bed = Aabb {
                x0: x0 + 0.05,
                x1: x1 - 0.05,
                y0: top - 0.06,
                y1: top,
            };
            spawn_box(commands, meshes, bed_color.clone(), bed, LANE_DEPTH);
        }
        Piece::Cannon { x, y, radius, .. } => {
            // Beside the lane, pointing at the start; the balls fly in the lane.
            let z = -(LANE_DEPTH * 0.5 + 0.6);
            commands.spawn((
                Mesh3d(meshes.add(Cylinder::new(radius * 1.4, 1.4))),
                MeshMaterial3d(cannon_color.clone()),
                Transform::from_xyz(x + 0.3, y, z)
                    .with_rotation(Quat::from_rotation_z(FRAC_PI_2)),
            ));
            commands.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.6, y.max(0.2), 0.6))),
                MeshMaterial3d(post.clone()),
                Transform::from_xyz(x + 0.5, y * 0.5 - 0.1, z),
            ));
        }
    });
}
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
/// Where a pointer at `position` (window pixels) points in the lane's plane, z = 0.
fn lane_point(camera: &Camera, at: &GlobalTransform, position: Vec2) -> Option<Vec2> {
    let ray = camera.viewport_to_world(at, position).ok()?;
    let dir = *ray.direction;
    if dir.z.abs() < 1e-6 {
        return None;
    }
    let t = -ray.origin.z / dir.z;
    Some((ray.origin + dir * t).truncate())
}

type LaneCamera<'w, 's> =
    Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<FollowCamera>>;

/// Each new piece gets the observers that pick and drag it.
fn attach_observers(mut commands: Commands, added: Query<Entity, Added<PieceView>>) {
    for entity in &added {
        commands
            .entity(entity)
            .observe(select)
            .observe(drag_start)
            .observe(drag_move)
            .observe(drag_end);
    }
}

fn select(
    mut click: On<PointerClick>,
    phase: Res<State<Phase>>,
    views: Query<&PieceView>,
    mut editor: ResMut<Editor>,
) {
    if *phase.get() == Phase::Edit
        && let Ok(view) = views.get(click.event_target())
    {
        editor.selected = Some(view.0);
        click.propagate(false);
    }
}

fn drag_start(
    mut drag: On<PointerDragStart>,
    phase: Res<State<Phase>>,
    views: Query<&PieceView>,
    camera: LaneCamera,
    mut editor: ResMut<Editor>,
) {
    if *phase.get() != Phase::Edit || drag.button != PointerButton::Primary {
        return;
    }
    let Ok(view) = views.get(drag.event_target()) else {
        return;
    };
    let (camera, at) = *camera;
    if let Some(start) = lane_point(camera, at, drag.pointer.position) {
        editor.selected = Some(view.0);
        editor.drag = Some(Drag {
            piece: view.0,
            start,
            offset: Vec2::ZERO,
        });
        drag.propagate(false);
    }
}

/// While dragging, only the piece's view moves, snapped to the grid; the course
/// changes once, when the drag ends.
fn drag_move(
    mut drag: On<PointerDrag>,
    camera: LaneCamera,
    mut editor: ResMut<Editor>,
    mut views: Query<&mut Transform, With<PieceView>>,
) {
    let (camera, at) = *camera;
    let Some(now) = lane_point(camera, at, drag.pointer.position) else {
        return;
    };
    let Some(state) = &mut editor.drag else {
        return;
    };
    state.offset = ((now - state.start) / SNAP).round() * SNAP;
    if let Ok(mut transform) = views.get_mut(drag.event_target()) {
        transform.translation = state.offset.extend(0.0);
    }
    drag.propagate(false);
}

fn drag_end(
    mut drag: On<PointerDragEnd>,
    mut editor: ResMut<Editor>,
    mut switch: Switch,
    mut views: Query<&mut Transform, With<PieceView>>,
) {
    let Some(state) = editor.drag.take() else {
        return;
    };
    drag.propagate(false);
    if state.offset == Vec2::ZERO {
        return;
    }
    let before = switch.active().course.pieces[state.piece].clone();
    let after = nudge(&before, state.offset.x, state.offset.y);
    let edit = Edit::Pieces(vec![Change {
        index: state.piece,
        before,
        after,
    }]);
    if !apply(&mut editor, &mut switch, edit, false)
        && let Ok(mut transform) = views.get_mut(drag.event_target())
    {
        // Refused: the piece goes back where it was.
        transform.translation = Vec3::ZERO;
    }
}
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
/// A box around a piece, for the selection and the proposals.
fn outline(piece: &Piece) -> (Vec2, Vec2) {
    let (lo, hi) = match *piece {
        Piece::Ground { x0, x1, top } | Piece::Trampoline { x0, x1, top, .. } => {
            ((x0, top - 0.4), (x1, top))
        }
        Piece::Wall { x0, x1, top } | Piece::WarpedWall { x0, x1, top } => {
            ((x0, top - 2.5), (x1, top))
        }
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => ((x0, bottom), (x1, bottom + thickness)),
        Piece::Bars {
            x0,
            y,
            spacing,
            count,
        } => {
            let x1 = x0 + spacing * f32::from(count.saturating_sub(1));
            ((x0 - 0.15, y - 0.15), (x1 + 0.15, y + 0.15))
        }
        Piece::Rope { x, top, length } => ((x - 0.15, top - length), (x + 0.15, top)),
        Piece::Cannon { x, y, .. } => ((x - 0.4, y - 0.4), (x + 0.4, y + 0.4)),
    };
    (Vec2::new(lo.0, lo.1), Vec2::new(hi.0, hi.1))
}

fn draw_box(gizmos: &mut Gizmos, piece: &Piece, offset: Vec2, color: Color) {
    let (lo, hi) = outline(piece);
    let center = ((lo + hi) * 0.5 + offset).extend(1.0);
    gizmos.rect(Isometry3d::from_translation(center), hi - lo, color);
}

const TEAL: Color = Color::srgb(0.1, 0.8, 0.75);

/// The selection in yellow, the spawn and the finish, and a previewed fix in teal:
/// the pieces where it would put them, and the route the solver found on it.
fn draw_gizmos(mut gizmos: Gizmos, editor: Res<Editor>, active: Res<ActiveCourse>) {
    let course = &active.course;
    if let Some(i) = editor.selected
        && let Some(piece) = course.pieces.get(i)
    {
        let offset = editor
            .drag
            .as_ref()
            .filter(|d| d.piece == i)
            .map_or(Vec2::ZERO, |d| d.offset);
        draw_box(&mut gizmos, piece, offset, Color::srgb(1.0, 0.9, 0.2));
    }
    let (sx, sy) = course.spawn;
    gizmos.circle(
        Isometry3d::from_translation(Vec3::new(sx, sy + 0.9, 1.0)),
        0.3,
        Color::WHITE,
    );
    let fx = course.finish_x;
    gizmos.line(
        Vec3::new(fx, -2.0, 1.0),
        Vec3::new(fx, 4.0, 1.0),
        Color::srgb(1.0, 0.8, 0.2),
    );
    if let Some((changes, path)) = &editor.preview {
        for c in changes {
            draw_box(&mut gizmos, &c.after, Vec2::ZERO, TEAL);
        }
        gizmos.linestrip(path.iter().copied(), TEAL);
    }
}
```

The spawn is a white circle and the finish a yellow line. The teal shapes are Chapter
17's.

![The World Editor on a short course with a 2.9 m wall, after "Make it easier": the panel shows the verdict (fastest 5.23 s, hardest press 158 ms), the two pieces, and the helper's result, the hardest press from 158 ms to 208 ms by moving one piece; the teal outline is where the wall would go, 0.6 m lower. The HUD at the top left repeats the verdict.](../images/screens/ch16_make_easier.png)

## Edits as diffs

### Edit and History

PLAN.md asks for an undo stack "holding course diffs". `crates/cc-game/src/edit.rs` has
no Bevy in it:

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Pieces changed in place: a drag, a field, "make it easier", a fix.
    Pieces(Vec<Change>),
    Add {
        index: usize,
        piece: Piece,
    },
    Remove {
        index: usize,
        piece: Piece,
    },
    /// The spawn and the finish line.
    Frame {
        before: Frame,
        after: Frame,
    },
}

/// The course's own numbers an editor changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub spawn: (f32, f32),
    pub finish_x: f32,
}

impl Frame {
    pub fn of(course: &Course) -> Frame {
        Frame {
            spawn: course.spawn,
            finish_x: course.finish_x,
        }
    }

    fn set(self, course: &mut Course) {
        course.spawn = self.spawn;
        course.finish_x = self.finish_x;
    }
}

impl Edit {
    /// The course after this edit.
    pub fn apply(&self, course: &mut Course) {
        match self {
            Edit::Pieces(changes) => {
                for c in changes {
                    course.pieces[c.index] = c.after.clone();
                }
            }
            Edit::Add { index, piece } => course.pieces.insert(*index, piece.clone()),
            Edit::Remove { index, .. } => {
                course.pieces.remove(*index);
            }
            Edit::Frame { after, .. } => after.set(course),
        }
    }

    /// The course before this edit.
    pub fn revert(&self, course: &mut Course) {
        match self {
            Edit::Pieces(changes) => {
                for c in changes.iter().rev() {
                    course.pieces[c.index] = c.before.clone();
                }
            }
            Edit::Add { index, .. } => {
                course.pieces.remove(*index);
            }
            Edit::Remove { index, piece } => {
                course.pieces.insert(*index, piece.clone());
            }
            Edit::Frame { before, .. } => before.set(course),
        }
    }
}
```

An edit carries both sides of what it changed: the pieces it moved (as Chapter 17's
`Change`, a piece before and after), the piece it added or removed with its index, or
the spawn and finish. `apply` and `revert` are each other's inverse, and a history is
two stacks:

```rust
/// What the panel's number fields change: one piece, or the course's frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fields {
    Piece(usize),
    Frame,
}

impl Edit {
    /// The fields this edit changes, if it is a field edit: one piece, or the frame.
    fn fields(&self) -> Option<Fields> {
        match self {
            Edit::Pieces(changes) => match changes.as_slice() {
                [only] => Some(Fields::Piece(only.index)),
                _ => None,
            },
            Edit::Frame { .. } => Some(Fields::Frame),
            Edit::Add { .. } | Edit::Remove { .. } => None,
        }
    }

    /// Make this edit end where `next`, an edit of the same fields, ends: the two
    /// become one. `next` is given back if it changes other fields.
    fn extend(&mut self, next: Edit) -> Result<(), Edit> {
        if self.fields().is_none() || self.fields() != next.fields() {
            return Err(next);
        }
        match (self, next) {
            // One change each, of the same piece.
            (Edit::Pieces(last), Edit::Pieces(next)) => {
                for (last, next) in last.iter_mut().zip(next) {
                    last.after = next.after;
                }
                Ok(())
            }
            (Edit::Frame { after, .. }, Edit::Frame { after: next, .. }) => {
                *after = next;
                Ok(())
            }
            (_, next) => Err(next),
        }
    }
}

/// The undo and redo stacks.
#[derive(Clone, Debug, Default)]
pub struct History {
    done: Vec<Edit>,
    undone: Vec<Edit>,
    /// The fields whose edits the last edit is collecting, if it is a field edit
    /// that is not sealed yet.
    merging: Option<Fields>,
}

impl History {
    /// Record an edit already applied. A new edit clears what could be redone.
    pub fn push(&mut self, edit: Edit) {
        self.done.push(edit);
        self.undone.clear();
        self.merging = None;
    }

    /// Record an edit from the panel's number fields, merged with the previous edit if
    /// that was of the same fields and is not sealed: dragging a number makes one
    /// edit per frame, and one undo should take back the whole drag. A drag of the
    /// piece in the lane, or a fix, is its own edit; so is the next drag of the same
    /// number, once [`History::seal`] has ended this one.
    pub fn push_field(&mut self, edit: Edit) {
        let Some(fields) = edit.fields() else {
            return self.push(edit);
        };
        let edit = match self.done.last_mut() {
            Some(last) if self.merging == Some(fields) => match last.extend(edit) {
                Ok(()) => {
                    self.undone.clear();
                    return;
                }
                Err(edit) => edit,
            },
            _ => edit,
        };
        self.push(edit);
        self.merging = Some(fields);
    }

    /// End the field edit being collected: the panel calls this once no number is
    /// dragged or typed into, so the next field edit is an undo of its own.
    pub fn seal(&mut self) {
        self.merging = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Take back the last edit; `false` if there is none.
    pub fn undo(&mut self, course: &mut Course) -> bool {
        let Some(edit) = self.done.pop() else {
            return false;
        };
        edit.revert(course);
        self.undone.push(edit);
        self.merging = None;
        true
    }

    /// Apply again the last edit taken back; `false` if there is none.
    pub fn redo(&mut self, course: &mut Course) -> bool {
        let Some(edit) = self.undone.pop() else {
            return false;
        };
        edit.apply(course);
        self.done.push(edit);
        self.merging = None;
        true
    }
}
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
fn undo_and_redo_walk_the_same_courses() {
    let start = course();
    let mut c = start.clone();
    let mut history = History::default();
    let moved = cc_solve::nudge(&c.pieces[1], 0.5, 0.0);
    let edits = [
        Edit::Pieces(vec![Change {
            index: 1,
            before: c.pieces[1].clone(),
            after: moved.clone(),
        }]),
        Edit::Add {
            index: 2,
            piece: Piece::LowBeam {
                x0: 20.0,
                x1: 22.0,
                bottom: 1.0,
                thickness: 0.4,
            },
        },
        Edit::Remove {
            index: 1,
            piece: moved,
        },
        Edit::Frame {
            before: Frame::of(&c),
            after: Frame {
                spawn: (2.0, 0.0),
                finish_x: 35.0,
            },
        },
    ];
    let mut versions = vec![c.clone()];
    for edit in edits {
        edit.apply(&mut c);
        history.push(edit);
        versions.push(c.clone());
    }
    for expected in versions.iter().rev().skip(1) {
        assert!(history.undo(&mut c));
        assert_eq!(&c, expected);
    }
    assert!(!history.undo(&mut c));
    assert_eq!(c, start);
    for expected in versions.iter().skip(1) {
        assert!(history.redo(&mut c));
        assert_eq!(&c, expected);
    }
    assert!(!history.redo(&mut c));
}
```

### Applying an edit

Every edit, from a drag, the panel, a key or a helper, goes through one function:

```rust
/// Apply an edit to the active course: if the result is a valid course, record the
/// edit and play the new course; otherwise say why and change nothing. Tuning results
/// belong to the old course, so they go.
fn apply(editor: &mut Editor, switch: &mut Switch, edit: Edit, field: bool) -> bool {
    let mut course = switch.active().course.clone();
    edit.apply(&mut course);
    if let Err(e) = course.validate() {
        editor.message = Some(e.to_string());
        return false;
    }
    if field {
        editor.history.push_field(edit);
    } else {
        editor.history.push(edit);
    }
    editor.message = None;
    forget_tuning(editor);
    switch.to(course);
    true
}

fn forget_tuning(editor: &mut Editor) {
    editor.easier = Work::Idle;
    editor.easier_found = None;
    editor.fixes = Work::Idle;
    editor.proposals.clear();
    editor.preview = None;
}

/// Undo or redo: the courses in the history were all valid.
fn walk_history(editor: &mut Editor, switch: &mut Switch, redo: bool) {
    let mut course = switch.active().course.clone();
    let moved = if redo {
        editor.history.redo(&mut course)
    } else {
        editor.history.undo(&mut course)
    };
    if moved {
        editor.selected = editor.selected.filter(|&i| i < course.pieces.len());
        forget_tuning(editor);
        switch.to(course);
    }
}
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
[workspace.dependencies]
cc-sim = { path = "crates/cc-sim" }
cc-share = { path = "crates/cc-share" }
cc-solve = { path = "crates/cc-solve" }
cc-lab = { path = "crates/cc-lab" }
cc-rig = { path = "crates/cc-rig" }
cc-slice = { path = "crates/cc-slice" }
cc-server = { path = "crates/cc-server" }
serde = { version = "1.0", features = ["derive"] }
# Deterministic sin, cos and atan2 for the simulator (Step 3: pendulums).
libm = "0.2.16"
ron = "0.12"
clap = { version = "4.6", features = ["derive"] }
# Bevy is defined once for the whole workspace (Step 2 on).
bevy = "0.20.1"
# Only the keyboard: no gamepads, mouse or picking yet.
leafwing-input-manager = { version = "0.22.0", default-features = false, features = ["keyboard"] }
# The runner's rig (Step 8): vectors and quaternions from Bevy's own glam, so the
# game passes its types straight to cc-rig. Only `std`, which Bevy already turns on:
# any other feature (`libm` above all, which would change Bevy's math) would be
# unified into Bevy's glam and rebuild all of Bevy. JSON for the glTF it writes;
# `gltf` only reads that file back in tests.
glam = { version = "0.33.12", default-features = false, features = ["std"] }
serde_json = "1.0.154"
gltf = { version = "1.4.1", default-features = false, features = ["names", "utils"] }
# Share links (Step 4): pure Rust, so they build for wasm32 as well.
base64 = "0.23.1"
miniz_oxide = "0.9.1"
# The World Editor's panel (Step 6). bevy_egui 0.43 is the line for Bevy 0.20 (Bevy
# Beyond Games, Vol 1 Ch 23). No clipboard or URL opening: the editor needs neither.
bevy_egui = { version = "0.43.1", default-features = false, features = ["render", "default_fonts", "picking", "bevy_ui"] }
# Plots for the Dojo and the Labs (Step 7); 0.37 is on egui 0.36 (0.38 needs 0.37).
egui_plot = "0.37.0"
# The browser build: the address bar and localStorage (Step 4). wasm-bindgen must be
# the version of the installed wasm-bindgen CLI.
wasm-bindgen = "=0.2.130"
web-sys = { version = "0.3.107", features = ["Window", "Location", "History", "Storage"] }
# The server (Step 9): axum on tokio, SQLite through rusqlite (bundled: no system
# library), per-address rate limits from tower_governor, CORS and the web build's
# files from tower-http. Tokens are stored only as SHA-256 hashes; addresses are not
# stored at all (the limit on new players counts them in memory).
axum = "0.8.9"
tokio = { version = "1.54.1", features = ["rt-multi-thread", "macros", "net", "time", "signal"] }
tower = { version = "0.5.3", features = ["util"] }
tower-http = { version = "0.7.1", features = ["cors", "fs"] }
tower_governor = { version = "0.8.0", default-features = false, features = ["axum"] }
rusqlite = { version = "0.43.0", features = ["bundled"] }
sha2 = "0.11.2"
getrandom = "0.4.3"
# The game's client for the server: ureq natively, fetch in a browser.
ehttp = { version = "0.7.3", features = ["json"] }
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
/// What the panel asks for. The panel only collects commands; `run_command` carries
/// them out afterward, with the course and the history free to change.
enum Command {
    Select(usize),
    Field(Change),
    Frame(Frame),
    Add(Piece),
    Remove(usize),
    Undo,
    Redo,
    Play,
    Menu,
    Easier,
    ApplyEasier,
    Fix,
    Preview(usize),
    ApplyFix(usize),
    Save,
    /// Step 9: share the course on the server, with the solver's route as proof.
    Share,
}
```

and a function carries the commands out after the panel is drawn:

```rust
fn run_command(
    command: Command,
    editor: &mut Editor,
    switch: &mut Switch,
    mode: SolveMode,
    next: &mut NextState<Phase>,
) {
    let course = &switch.active().course;
    match command {
        Command::Select(i) => editor.selected = Some(i),
        Command::Field(change) => {
            apply(editor, switch, Edit::Pieces(vec![change]), true);
        }
        Command::Frame(after) => {
            let edit = Edit::Frame {
                before: Frame::of(course),
                after,
            };
            apply(editor, switch, edit, true);
        }
        Command::Add(piece) => {
            let index = course.pieces.len();
            if apply(editor, switch, Edit::Add { index, piece }, false) {
                editor.selected = Some(index);
            }
        }
        Command::Remove(index) => {
            let piece = course.pieces[index].clone();
            if apply(editor, switch, Edit::Remove { index, piece }, false) {
                editor.selected = None;
            }
        }
        Command::Undo => walk_history(editor, switch, false),
        Command::Redo => walk_history(editor, switch, true),
        Command::Play => next.set(Phase::Countdown),
        Command::Menu => next.set(Phase::Menu),
        Command::Easier => start_easier(editor, course, mode),
        Command::Fix => start_fixes(editor, course, mode),
        Command::ApplyEasier => {
            if let Some(found) = editor.easier_found.take() {
                apply(editor, switch, Edit::Pieces(found.changes), false);
            }
        }
        Command::Preview(i) => {
            if let Some(p) = editor.proposals.get(i) {
                let path = route_path(&p.course, &p.route.tape);
                let changes = p.changes.clone();
                show(editor, changes, path);
            }
        }
        Command::ApplyFix(i) => {
            if let Some(p) = editor.proposals.get(i) {
                let changes = p.changes.clone();
                apply(editor, switch, Edit::Pieces(changes), false);
            }
        }
        Command::Save => editor.message = Some(save(switch, course)),
        // Handled by the panel, which holds the server's side.
        Command::Share => {}
    }
}

/// Keep the course: natively a RON file next to the best runs; in a browser the
/// address bar already links to it (`Switch::to` put it there).
fn save(switch: &Switch, course: &Course) -> String {
    match switch.store() {
        Store::Dir(dir) => {
            let dir = dir.join("courses");
            let path = dir.join(format!("{:016x}.course.ron", course.fingerprint()));
            match write_course(&dir, &path, course) {
                Ok(()) => format!("Saved to {}", path.display()),
                Err(e) => format!("Cannot save: {e}"),
            }
        }
        Store::Browser => "The address bar links to this course.".into(),
        Store::Off => "Nothing is kept (--fresh).".into(),
    }
}

/// Write `course` as RON to `path`, creating `dir`, the directory it is in.
fn write_course(
    dir: &Path,
    path: &Path,
    course: &Course,
) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let pretty = ron::ser::PrettyConfig::new().depth_limit(2);
    std::fs::write(path, ron::ser::to_string_pretty(course, pretty)?)?;
    Ok(())
}
```

`course` borrows the active course from `switch` without copying it. The commands that
read it (the frame's "before", the index of an added piece, the piece to remove) do so
before `apply` borrows `switch` mutably, which the borrow checker accepts because the
shared borrow is not used after that point. `save` names the file after the course's
fingerprint, and `write_course` returns any failure, from creating the directory, from
RON or from the disk, through `?` as one error for the panel's message.

The panel itself is long but plain:

```rust
/// The side panel: the verdict, the course, the pieces, the selected piece's numbers,
/// and the two helpers. It collects commands and runs them afterward.
fn panel(
    mut contexts: EguiContexts,
    mut editor: ResMut<Editor>,
    mut switch: Switch,
    verdict: Res<Verdict>,
    mode: Res<SolveMode>,
    mut next: ResMut<NextState<Phase>>,
    mut sharing: Sharing,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let course = switch.active().course.clone();
    let mut commands = Vec::new();
    let mut fields = FieldUse::default();
    // A window anchored on the right rather than a panel: egui counts the pointer as
    // over a window, so a click on it never reaches a piece behind it (Bevy Beyond
    // Games, Vol 1 Ch 23).
    egui::Window::new("World Editor")
        .anchor(egui::Align2::RIGHT_TOP, [-8.0, 8.0])
        .default_width(330.0)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.heading(crate::display_name(&course));
            ui.horizontal(|ui| {
                if ui.button("Play (Enter)").clicked() {
                    commands.push(Command::Play);
                }
                if ui.button("Menu (Esc)").clicked() {
                    commands.push(Command::Menu);
                }
                if ui
                    .add_enabled(editor.history.can_undo(), egui::Button::new("Undo"))
                    .clicked()
                {
                    commands.push(Command::Undo);
                }
                if ui
                    .add_enabled(editor.history.can_redo(), egui::Button::new("Redo"))
                    .clicked()
                {
                    commands.push(Command::Redo);
                }
            });
            ui.label(crate::hud::verdict_line(&verdict));
            if let Some(message) = &editor.message {
                ui.colored_label(egui::Color32::from_rgb(250, 200, 90), message);
            }
            ui.separator();

            ui.label("Course");
            let mut frame = Frame::of(&course);
            let frame_use = number(ui, "spawn x", &mut frame.spawn.0, 0.05)
                | number(ui, "spawn y", &mut frame.spawn.1, 0.05)
                | number(ui, "finish x", &mut frame.finish_x, 0.1);
            if frame_use.changed {
                commands.push(Command::Frame(frame));
            }
            fields |= frame_use;
            ui.separator();

            ui.label("Pieces (click or drag them in the lane)");
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .show(ui, |ui| {
                    for (i, piece) in course.pieces.iter().enumerate() {
                        let selected = editor.selected == Some(i);
                        let text = format!("{i:>2}  {}", describe(piece));
                        if ui.selectable_label(selected, text).clicked() {
                            commands.push(Command::Select(i));
                        }
                    }
                });
            ui.horizontal_wrapped(|ui| {
                ui.label("Add:");
                for (name, make) in KINDS {
                    if ui.small_button(name).clicked() {
                        commands.push(Command::Add(new_piece(make, editor.camera.x)));
                    }
                }
            });
            if let Some(i) = editor.selected
                && let Some(piece) = course.pieces.get(i)
            {
                ui.separator();
                ui.label(format!("Piece {i}: {}", describe(piece)));
                let mut edited = piece.clone();
                let piece_use = piece_fields(ui, &mut edited);
                if piece_use.changed {
                    commands.push(Command::Field(Change {
                        index: i,
                        before: piece.clone(),
                        after: edited,
                    }));
                }
                fields |= piece_use;
                if ui.button("Delete (Del)").clicked() {
                    commands.push(Command::Remove(i));
                }
            }
            ui.separator();

            ui.label("Help from the solver");
            let busy = editor.easier.busy() || editor.fixes.busy();
            let clearable =
                matches!(*verdict, Verdict::Measuring { .. } | Verdict::Solved { .. });
            let stuck = matches!(*verdict, Verdict::NoRoute { .. });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy && clearable,
                        egui::Button::new("Make it easier"),
                    )
                    .clicked()
                {
                    commands.push(Command::Easier);
                }
                if ui
                    .add_enabled(!busy && stuck, egui::Button::new("Suggest fixes"))
                    .clicked()
                {
                    commands.push(Command::Fix);
                }
                if busy {
                    ui.spinner();
                }
            });
            if let Some(found) = &editor.easier_found
                && !found.changes.is_empty()
            {
                let ms = |s: &cc_solve::Score| {
                    s.narrowest.map_or(0, |(w, _)| w * 1000 / cc_sim::TICK_HZ)
                };
                let n = found.changes.len();
                ui.label(format!(
                    "Hardest press: {} ms -> {} ms, moving {n} piece{}",
                    ms(&found.before),
                    ms(&found.after),
                    if n == 1 { "" } else { "s" }
                ));
                if ui.button("Apply").clicked() {
                    commands.push(Command::ApplyEasier);
                }
            }
            for (i, p) in editor.proposals.iter().enumerate() {
                ui.horizontal(|ui| {
                    let what: Vec<String> = p
                        .changes
                        .iter()
                        .map(|c| {
                            let (a, b) = (
                                cc_solve::tune::anchor(&c.before),
                                cc_solve::tune::anchor(&c.after),
                            );
                            let (dx, dy) = (signed(b.0 - a.0), signed(b.1 - a.1));
                            format!("#{} {dx} along, {dy} up", c.index)
                        })
                        .collect();
                    ui.label(format!(
                        "Fix {}: {} ({:.2} s)",
                        i + 1,
                        what.join("; "),
                        cc_sim::seconds(p.route.ticks)
                    ));
                    if ui.small_button("Show").clicked() {
                        commands.push(Command::Preview(i));
                    }
                    if ui.small_button("Apply").clicked() {
                        commands.push(Command::ApplyFix(i));
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    commands.push(Command::Save);
                }
                // A course is shared with a route that finishes it.
                if sharing.settings.url.is_some()
                    && ui
                        .add_enabled(clearable, egui::Button::new("Share"))
                        .clicked()
                {
                    commands.push(Command::Share);
                }
            });
            if let Some(status) = &sharing.board.status {
                ui.small(status);
            }
            ui.small(
                "Arrows or WASD: pan   Wheel: zoom   Ctrl+Z / Ctrl+Y: undo / redo",
            );
        });
    for command in commands {
        match command {
            Command::Share => sharing.share(&course, &verdict),
            command => run_command(command, &mut editor, &mut switch, *mode, &mut next),
        }
    }
    // A drag that ended, or a value typed and confirmed, is a whole edit: the next
    // change of the same number is another undo.
    if !fields.in_use {
        editor.history.seal();
    }
    Ok(())
}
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
/// What number fields did this frame: whether a value changed, and whether one is
/// still being dragged or typed into. `|` combines the fields of a group.
#[derive(Clone, Copy, Debug, Default)]
struct FieldUse {
    changed: bool,
    in_use: bool,
}

impl From<egui::Response> for FieldUse {
    fn from(response: egui::Response) -> FieldUse {
        FieldUse {
            changed: response.changed(),
            in_use: response.dragged() || response.has_focus(),
        }
    }
}

impl BitOr for FieldUse {
    type Output = FieldUse;

    fn bitor(self, other: FieldUse) -> FieldUse {
        FieldUse {
            changed: self.changed || other.changed,
            in_use: self.in_use || other.in_use,
        }
    }
}

impl BitOrAssign for FieldUse {
    fn bitor_assign(&mut self, other: FieldUse) {
        *self = *self | other;
    }
}

/// A number field: dragging it changes it by `speed` per pixel.
fn number(ui: &mut egui::Ui, label: &str, value: &mut f32, speed: f64) -> FieldUse {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).speed(speed).max_decimals(2))
            .into()
    })
    .inner
}

fn count(ui: &mut egui::Ui, label: &str, value: &mut u16) -> FieldUse {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(1..=500)).into()
    })
    .inner
}

/// The fields of one piece.
fn piece_fields(ui: &mut egui::Ui, piece: &mut Piece) -> FieldUse {
    let m = 0.05;
    match piece {
        Piece::Ground { x0, x1, top }
        | Piece::Wall { x0, x1, top }
        | Piece::WarpedWall { x0, x1, top } => {
            number(ui, "x0", x0, m)
                | number(ui, "x1", x1, m)
                | number(ui, "top", top, m)
        }
        Piece::LowBeam {
            x0,
            x1,
            bottom,
            thickness,
        } => {
            number(ui, "x0", x0, m)
                | number(ui, "x1", x1, m)
                | number(ui, "bottom", bottom, m)
                | number(ui, "thickness", thickness, m)
        }
        Piece::Bars {
            x0,
            y,
            spacing,
            count: n,
        } => {
            number(ui, "x0", x0, m)
                | number(ui, "y", y, m)
                | number(ui, "spacing", spacing, m)
                | count(ui, "count", n)
        }
        Piece::Rope { x, top, length } => {
            number(ui, "x", x, m)
                | number(ui, "top", top, m)
                | number(ui, "length", length, m)
        }
        Piece::Trampoline {
            x0,
            x1,
            top,
            restitution,
        } => {
            number(ui, "x0", x0, m)
                | number(ui, "x1", x1, m)
                | number(ui, "top", top, m)
                | number(ui, "restitution", restitution, 0.01)
        }
        Piece::Cannon {
            x,
            y,
            radius,
            speed,
            every_ticks,
            range,
        } => {
            number(ui, "x", x, m)
                | number(ui, "y", y, m)
                | number(ui, "radius", radius, 0.01)
                | number(ui, "speed", speed, 0.1)
                | count(ui, "every (ticks)", every_ticks)
                | number(ui, "range", range, 0.5)
        }
    }
}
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
/// Keys of the editor: undo, redo, delete, play, menu, and the camera. Not while the
/// panel has the keyboard (typing a number is not a command).
fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    wants: Res<EguiWantsInput>,
    time: Res<Time>,
    mut editor: ResMut<Editor>,
    mut switch: Switch,
    mut next: ResMut<NextState<Phase>>,
) {
    if wants.wants_any_keyboard_input() {
        return;
    }
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if ctrl && keys.just_pressed(KeyCode::KeyZ) {
        walk_history(&mut editor, &mut switch, shift);
    } else if ctrl && keys.just_pressed(KeyCode::KeyY) {
        walk_history(&mut editor, &mut switch, true);
    } else if keys.any_just_pressed([KeyCode::Delete, KeyCode::Backspace])
        && let Some(index) = editor.selected
    {
        let piece = switch.active().course.pieces[index].clone();
        if apply(
            &mut editor,
            &mut switch,
            Edit::Remove { index, piece },
            false,
        ) {
            editor.selected = None;
        }
    } else if keys.just_pressed(KeyCode::Enter) {
        next.set(Phase::Countdown);
    } else if keys.just_pressed(KeyCode::Escape) {
        next.set(Phase::Menu);
    }
    // Pan with the arrows or WASD, 10 m/s.
    let d = 10.0 * time.delta_secs();
    let axis = |a: [KeyCode; 2], b: [KeyCode; 2]| {
        f32::from(u8::from(keys.any_pressed(b)))
            - f32::from(u8::from(keys.any_pressed(a)))
    };
    let camera = &mut editor.camera;
    camera.x += d * axis(
        [KeyCode::ArrowLeft, KeyCode::KeyA],
        [KeyCode::ArrowRight, KeyCode::KeyD],
    );
    camera.y += d * axis(
        [KeyCode::ArrowDown, KeyCode::KeyS],
        [KeyCode::ArrowUp, KeyCode::KeyW],
    );
}

/// Zoom with the wheel, then place the camera: straight in front of the lane.
fn move_camera(
    mut wheel: MessageReader<MouseWheel>,
    wants: Res<EguiWantsInput>,
    mut editor: ResMut<Editor>,
    mut camera: Single<&mut Transform, With<FollowCamera>>,
) {
    let scroll: f32 = wheel.read().map(|w| w.y).sum();
    if !wants.wants_any_pointer_input() {
        let c = &mut editor.camera;
        c.distance = (c.distance - scroll).clamp(5.0, 60.0);
    }
    let c = editor.camera;
    **camera = Transform::from_xyz(c.x, c.y + 1.5, c.distance)
        .looking_at(Vec3::new(c.x, c.y, 0.0), Vec3::Y);
}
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
/// The whole work for one course: search, then windows. `advance` does a slice of it.
pub struct Job {
    search: Search,
    windows: Option<(Solution, Stats, WindowSearch)>,
    track: Track,
}

/// Which search the job runs. Play: A*, the fastest route. The editor: weighted A*
/// with a smaller limit, so that a verdict comes back while you edit (Step 6).
#[derive(Resource, Clone, Copy, Debug)]
pub struct SolverSettings {
    pub strategy: Strategy,
    pub max_nodes: usize,
}

impl SolverSettings {
    pub const PLAY: SolverSettings = SolverSettings {
        strategy: Strategy::AStar,
        max_nodes: 2_000_000,
    };
    pub const EDIT: SolverSettings = SolverSettings {
        strategy: Strategy::QUICK,
        max_nodes: 300_000,
    };
}

impl Default for SolverSettings {
    fn default() -> Self {
        SolverSettings::PLAY
    }
}

impl Job {
    pub fn new(track: &Track, settings: SolverSettings) -> Job {
        let limits = Limits {
            max_ticks: MAX_TICKS,
            max_nodes: settings.max_nodes,
        };
        Job {
            search: Search::new(track, settings.strategy, limits),
            windows: None,
            track: track.clone(),
        }
    }

    /// Spend about `budget` node expansions; the verdict so far.
    pub fn advance(&mut self, budget: usize) -> Verdict {
        if let Some((route, stats, windows)) = &mut self.windows {
            return match windows.run(budget) {
                Some(found) => Verdict::Solved {
                    route: route.clone(),
                    stats: *stats,
                    windows: found.to_vec(),
                },
                None => Verdict::Measuring {
                    route: route.clone(),
                    stats: *stats,
                },
            };
        }
        let stats = self.search.stats();
        match self.search.run(budget).clone() {
            Status::Searching => Verdict::Searching {
                expanded: stats.expanded,
            },
            Status::Solved(route) => {
                let stats = self.search.stats();
                let windows = WindowSearch::new(
                    &self.track,
                    route.plan.clone(),
                    REACH,
                    MAX_TICKS,
                );
                self.windows = Some((route.clone(), stats, windows));
                Verdict::Measuring { route, stats }
            }
            Status::NoRoute | Status::OutOfNodes => {
                let stats = self.search.stats();
                Verdict::NoRoute {
                    farthest: stats.farthest,
                    stats,
                }
            }
        }
    }
}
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
/// A piece of resumable work: `step(budget)` spends about `budget` node expansions and
/// returns the result once there is one.
type Step<T> = Box<dyn FnMut(usize) -> Option<T> + Send + Sync>;

#[derive(Default)]
pub enum Work<T> {
    #[default]
    Idle,
    Sliced(Step<T>, usize),
    Background(Task<T>),
}

impl<T: Send + 'static> Work<T> {
    pub fn start(
        mode: SolveMode,
        mut step: impl FnMut(usize) -> Option<T> + Send + Sync + 'static,
    ) -> Work<T> {
        match mode {
            SolveMode::Sliced { budget } => Work::Sliced(Box::new(step), budget),
            SolveMode::Background => {
                Work::Background(AsyncComputeTaskPool::get().spawn(async move {
                    loop {
                        if let Some(done) = step(10_000) {
                            return done;
                        }
                        // Dropping the task cancels it here.
                        yield_now().await;
                    }
                }))
            }
        }
    }

    /// Advance the work (sliced) or look at it (background); the result once done.
    pub fn poll(&mut self) -> Option<T> {
        let done = match self {
            Work::Idle => None,
            Work::Sliced(step, budget) => step(*budget),
            Work::Background(task) => check_ready(task),
        };
        if done.is_some() {
            *self = Work::Idle;
        }
        done
    }

    pub fn busy(&self) -> bool {
        !matches!(self, Work::Idle)
    }
}
```

A `Work<T>` wraps a closure that does a slice of resumable work and returns the result
once there is one. Natively the closure runs on the async compute pool, 10,000 nodes
at a time, and yields between slices; in a browser, `poll` calls it once per frame with
a budget of 2,000 nodes. Either way `poll` is what the editor calls each frame, and it
returns the result once, then goes back to `Idle`. The editor starts and polls its two
helpers this way:

```rust
fn start_easier(editor: &mut Editor, course: &Course, mode: SolveMode) {
    let mut search = MakeEasier::new(course);
    editor.easier_found = None;
    editor.easier = Work::start(mode, move |budget| search.run(budget).cloned());
    editor.message = Some("Making it easier: moving pieces 10 cm at a time".into());
}

fn start_fixes(editor: &mut Editor, course: &Course, mode: SolveMode) {
    let mut search = SuggestFixes::new(course, FixSettings::default());
    editor.proposals.clear();
    editor.preview = None;
    editor.fixes = Work::start(mode, move |budget| {
        search.run(budget).then(|| search.proposals().to_vec())
    });
    editor.message = Some("Looking for fixes: simulated annealing, 3 chains".into());
}

fn poll_jobs(mut editor: ResMut<Editor>) {
    if let Some(found) = editor.easier.poll() {
        editor.message = Some(match found.changes.len() {
            0 => "No small move makes it easier.".into(),
            1 => "1 piece to move: shown in teal.".into(),
            n => format!("{n} pieces to move: shown in teal."),
        });
        show(&mut editor, found.changes.clone(), Vec::new());
        editor.easier_found = Some(found);
    }
    if let Some(found) = editor.fixes.poll() {
        editor.message = Some(match found.len() {
            0 => "No fix found.".into(),
            1 => "1 fix found: shown in teal.".into(),
            n => format!("{n} fixes found; the smallest is shown in teal."),
        });
        editor.proposals = found;
        if let Some(first) = editor.proposals.first() {
            let path = route_path(&first.course, &first.route.tape);
            let changes = first.changes.clone();
            show(&mut editor, changes, path);
        }
    }
}

/// Show changes in teal, and bring the camera to the first: to the middle of the
/// piece, a little to the right so that it is not under the panel.
fn show(editor: &mut Editor, changes: Vec<Change>, path: Vec<Vec3>) {
    if let Some(first) = changes.first() {
        let (x0, x1) = cc_solve::tune::extent(&first.after);
        let (_, y) = cc_solve::tune::anchor(&first.after);
        editor.camera.x = (x0 + x1) * 0.5 + 3.0;
        editor.camera.y = (y * 0.5).max(1.0);
    }
    editor.preview = Some((changes, path));
}

/// A signed distance for the panel: `+0.35`, and `0.00` rather than `-0.00`.
fn signed(v: f32) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    if rounded == 0.0 {
        "0.00".into()
    } else {
        format!("{rounded:+.2}")
    }
}

/// The positions of a route, every fourth tick, to draw it.
fn route_path(course: &Course, tape: &cc_sim::Tape) -> Vec<Vec3> {
    let track = Track::new(course);
    let mut s = cc_sim::SimState::spawn(&track);
    let mut path = Vec::new();
    while !s.mode.is_final() && s.tick < 72_000 {
        if s.tick.is_multiple_of(4) {
            path.push(Vec3::new(s.x, s.y + 0.9, 1.0));
        }
        let input = tape.input_at(s.tick);
        step(&track, &mut s, input);
    }
    path.push(Vec3::new(s.x, s.y + 0.9, 1.0));
    path
}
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
