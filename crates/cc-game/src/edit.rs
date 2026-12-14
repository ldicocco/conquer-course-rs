//! Edits of a course and their history (Step 6): what the World Editor's undo and redo
//! work on. Plain data, no Bevy, so the tests can drive it alone.
//!
//! An edit is a diff, not a copy of the course: the pieces it changed, the piece it
//! added or removed, or the course's own numbers, each with its before and after. Undo
//! applies the before, redo the after.

use cc_sim::{Course, Piece};
use cc_solve::Change;

// ANCHOR: edit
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
// ANCHOR_END: edit

// ANCHOR: history
/// The undo and redo stacks.
#[derive(Clone, Debug, Default)]
pub struct History {
    done: Vec<Edit>,
    undone: Vec<Edit>,
    /// The piece whose field edits the last edit is collecting, if it is one.
    merging: Option<usize>,
}

impl History {
    /// Record an edit already applied. A new edit clears what could be redone.
    pub fn push(&mut self, edit: Edit) {
        self.done.push(edit);
        self.undone.clear();
        self.merging = None;
    }

    /// Record an edit of one piece's fields, merged with the previous edit if that was
    /// of the same piece's fields: dragging a number in the panel makes one edit per
    /// frame, and one undo should take back the whole drag. A drag of the piece in
    /// the lane, or a fix, is its own edit.
    pub fn push_field(&mut self, change: Change) {
        let index = change.index;
        if self.merging == Some(index)
            && let Some(Edit::Pieces(last)) = self.done.last_mut()
            && let [only] = last.as_mut_slice()
        {
            only.after = change.after;
            self.undone.clear();
            return;
        }
        self.push(Edit::Pieces(vec![change]));
        self.merging = Some(index);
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
// ANCHOR_END: history

#[cfg(test)]
mod tests {
    use super::*;

    fn course() -> Course {
        Course {
            name: "Test".into(),
            seed: 0,
            spawn: (1.0, 0.0),
            finish_x: 30.0,
            kill_y: -6.0,
            params: cc_sim::Params::EARTH,
            pieces: vec![
                Piece::Ground {
                    x0: 0.0,
                    x1: 40.0,
                    top: 0.0,
                },
                Piece::Wall {
                    x0: 10.0,
                    x1: 10.6,
                    top: 0.7,
                },
            ],
        }
    }

    #[test]
    // ANCHOR: history_test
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
    // ANCHOR_END: history_test

    #[test]
    fn field_edits_of_one_piece_are_one_undo() {
        let mut c = course();
        let mut history = History::default();
        let before = c.pieces[1].clone();
        for k in 1..=5_u16 {
            let after = cc_solve::nudge(&before, 0.0, 0.1 * f32::from(k));
            c.pieces[1] = after.clone();
            history.push_field(Change {
                index: 1,
                before: before.clone(),
                after,
            });
        }
        assert!(history.undo(&mut c));
        assert_eq!(c, course());
        assert!(!history.can_undo());
    }
    #[test]
    fn a_field_edit_after_a_drag_is_its_own_undo() {
        let mut c = course();
        let mut history = History::default();
        let start = c.pieces[1].clone();
        let dragged = cc_solve::nudge(&start, 0.5, 0.0);
        c.pieces[1] = dragged.clone();
        history.push(Edit::Pieces(vec![Change {
            index: 1,
            before: start,
            after: dragged.clone(),
        }]));
        let typed = cc_solve::nudge(&dragged, 0.0, 0.2);
        c.pieces[1] = typed.clone();
        history.push_field(Change {
            index: 1,
            before: dragged.clone(),
            after: typed,
        });
        assert!(history.undo(&mut c));
        assert_eq!(c.pieces[1], dragged);
        assert!(history.undo(&mut c));
        assert_eq!(c, course());
    }
}
