//! The World Editor (Step 6): pick, drag and snap pieces in the lane; edit their
//! numbers in a panel; undo and redo; a live verdict from the solver; "make it easier"
//! and "suggest fixes", both judged by the solver.
//!
//! The editor changes the course, never a run. Every change is an `Edit` that goes
//! through `Switch::to`, as a choice in the menu does: the course is validated, the
//! scene is rebuilt, and the solver judges the new course from scratch.

use std::error::Error;
use std::ops::{BitOr, BitOrAssign};
use std::path::Path;

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseWheel;
use bevy::picking::mesh_picking::MeshPickingPlugin;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use bevy_egui::input::EguiWantsInput;
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, egui};
use cc_sim::{Course, Piece, Track, step};
use cc_solve::{
    Change, Easier, FixSettings, MakeEasier, Proposal, SuggestFixes, nudge,
};

use crate::board::{BoardRequest, Leaderboard, ServerSettings};
use crate::edit::{Edit, Frame, History};
use crate::flow::Switch;
use crate::run::{ActiveCourse, Phase};
use crate::solver::{SolveMode, SolverSettings, Verdict};
use crate::store::Store;
use crate::view::{FollowCamera, PieceView};
use crate::work::Work;

// ANCHOR: state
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
// ANCHOR_END: state

// ANCHOR: plugin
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
// ANCHOR_END: plugin

fn enter(
    mut editor: ResMut<Editor>,
    mut settings: ResMut<SolverSettings>,
    active: Res<ActiveCourse>,
    start: Res<EditorStart>,
    mode: Res<SolveMode>,
) {
    *settings = SolverSettings::EDIT;
    let (x, y) = active.course.spawn;
    editor.camera = EditCamera {
        x: x + 8.0,
        y: y + 1.0,
        distance: 18.0,
    };
    editor.selected = None;
    match *start {
        EditorStart::Nothing => {}
        EditorStart::Easier => start_easier(&mut editor, &active.course, *mode),
        EditorStart::Fix => start_fixes(&mut editor, &active.course, *mode),
    }
}

fn leave(mut editor: ResMut<Editor>, mut settings: ResMut<SolverSettings>) {
    *settings = SolverSettings::PLAY;
    editor.drag = None;
    editor.preview = None;
}

// ANCHOR: apply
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
// ANCHOR_END: apply

// ANCHOR: drag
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
// ANCHOR_END: drag

// ANCHOR: keys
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
// ANCHOR_END: keys

// ANCHOR: jobs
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
// ANCHOR_END: jobs

// ANCHOR: gizmos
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
// ANCHOR_END: gizmos

// ANCHOR: commands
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
// ANCHOR_END: commands

/// Makes a piece of one kind at `x`.
type MakePiece = fn(f32) -> Piece;

/// A new piece of each kind, near `x`: valid on its own, to be adjusted.
const KINDS: [(&str, MakePiece); 8] = [
    ("Ground", |x| Piece::Ground {
        x0: x,
        x1: x + 5.0,
        top: 0.0,
    }),
    ("Wall", |x| Piece::Wall {
        x0: x,
        x1: x + 0.6,
        top: 1.0,
    }),
    ("Beam", |x| Piece::LowBeam {
        x0: x,
        x1: x + 2.0,
        bottom: 1.0,
        thickness: 0.4,
    }),
    ("Warped", |x| Piece::WarpedWall {
        x0: x,
        x1: x + 3.0,
        top: 3.5,
    }),
    ("Bars", |x| Piece::Bars {
        x0: x,
        y: 2.6,
        spacing: 0.8,
        count: 5,
    }),
    ("Rope", |x| Piece::Rope {
        x,
        top: 7.0,
        length: 4.0,
    }),
    ("Bed", |x| Piece::Trampoline {
        x0: x,
        x1: x + 2.0,
        top: 0.1,
        restitution: 0.8,
    }),
    ("Cannon", |x| Piece::Cannon {
        x,
        y: 0.9,
        radius: 0.25,
        speed: 8.0,
        every_ticks: 180,
        range: 25.0,
    }),
];

/// A new piece from `make`, at `x` snapped to the grid.
fn new_piece(make: MakePiece, x: f32) -> Piece {
    make((x / SNAP).round() * SNAP)
}

/// The kind of a piece, and where it is, in a few words.
fn describe(piece: &Piece) -> String {
    let (x0, x1) = cc_solve::tune::extent(piece);
    format!("{} {x0:.1}..{x1:.1} m", piece.name())
}

// ANCHOR: fields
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
// ANCHOR_END: fields

// ANCHOR: sharing
/// The server, as the editor sees it (Step 9): whether there is one, what it last
/// said, and where to send a course.
#[derive(SystemParam)]
struct Sharing<'w> {
    settings: Res<'w, ServerSettings>,
    board: Res<'w, Leaderboard>,
    requests: MessageWriter<'w, BoardRequest>,
}

impl Sharing<'_> {
    /// Share `course` with the route the solver found on it: the server replays the
    /// route instead of searching again.
    fn share(&mut self, course: &Course, verdict: &Verdict) {
        if let Verdict::Measuring { route, .. } | Verdict::Solved { route, .. } =
            verdict
            && route.tape.course == course.fingerprint()
        {
            self.requests.write(BoardRequest::Share {
                course: Box::new(course.clone()),
                proof: route.tape.clone(),
            });
        }
    }
}
// ANCHOR_END: sharing

// ANCHOR: panel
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
// ANCHOR_END: panel

// ANCHOR: run_command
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
// ANCHOR_END: run_command

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, Pos2, RawInput, pos2, vec2};

    /// A number field in a bare egui context, driven frame by frame.
    struct Field {
        ctx: egui::Context,
        value: f32,
        time: f64,
        center: Pos2,
    }

    impl Field {
        fn new() -> Field {
            let mut field = Field {
                ctx: egui::Context::default(),
                value: 1.0,
                time: 0.0,
                center: Pos2::ZERO,
            };
            field.frame(Vec::new());
            field
        }

        /// One frame with `events`: what the field reports.
        fn frame(&mut self, events: Vec<Event>) -> FieldUse {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let mut used = FieldUse::default();
            let (value, center) = (&mut self.value, &mut self.center);
            self.ctx
                .run_ui(input, |ui| {
                    let response =
                        ui.add(egui::DragValue::new(&mut *value).speed(0.05));
                    *center = response.rect.center();
                    used = response.into();
                })
                .drop_without_applying_deltas();
            used
        }

        fn press(&mut self, at: Pos2, pressed: bool) -> FieldUse {
            self.frame(vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ])
        }
    }

    #[test]
    fn a_number_is_in_use_while_dragged_and_not_after() {
        let mut field = Field::new();
        let start = field.center;
        field.frame(vec![Event::PointerMoved(start)]);
        field.press(start, true);
        let mut during = FieldUse::default();
        for k in 1..=10_u8 {
            let at = start + vec2(4.0 * f32::from(k), 0.0);
            during |= field.frame(vec![Event::PointerMoved(at)]);
        }
        assert!(during.changed && during.in_use, "{during:?}");
        let end = start + vec2(40.0, 0.0);
        field.press(end, false);
        let after = field.frame(Vec::new());
        assert!(!after.in_use, "a drag that ended is sealed: {after:?}");
    }

    #[test]
    fn a_number_is_in_use_while_typed_into() {
        let mut field = Field::new();
        let at = field.center;
        field.frame(vec![Event::PointerMoved(at)]);
        field.press(at, true);
        field.press(at, false);
        let typing = field.frame(vec![Event::Text("2".into())]);
        assert!(typing.in_use, "a focused field is in use: {typing:?}");
        // A click elsewhere ends the edit.
        let away = pos2(500.0, 500.0);
        field.press(away, true);
        field.press(away, false);
        let after = field.frame(Vec::new());
        assert!(!after.in_use, "{after:?}");
        assert_eq!(field.value, 2.0);
    }
}
