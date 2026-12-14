//! The input of one tick: which buttons are held.
//!
//! The simulator receives *held* buttons only and derives presses and releases itself
//! from the previous tick's input. A replay then needs nothing but the held masks, and
//! the game never has to read `just_pressed` inside a fixed step, where a press can be
//! missed or counted twice.

use std::fmt;
use std::ops::{BitOr, BitOrAssign, BitXor};

use serde::{Deserialize, Serialize};

// ANCHOR: input_struct
/// A bitmask of held buttons. Keys are bound to buttons by the game (Step 2):
/// A/D or ←/→ for LEFT/RIGHT, W/↑/Space for JUMP, S/↓ for DOWN, Q and E for the hands.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Input(pub u16);
// ANCHOR_END: input_struct

impl Input {
    // ANCHOR: buttons
    pub const NONE: Input = Input(0);
    pub const LEFT: Input = Input(1 << 0);
    pub const RIGHT: Input = Input(1 << 1);
    pub const JUMP: Input = Input(1 << 2);
    pub const DOWN: Input = Input(1 << 3);
    /// Left hand (Q): monkey bars and ledges (Step 3).
    pub const GRAB_L: Input = Input(1 << 4);
    /// Right hand (E): monkey bars, ledges, rope (Step 3).
    pub const GRAB_R: Input = Input(1 << 5);
    // ANCHOR_END: buttons
    /// Both hands' keys.
    pub const GRABS: Input = Input::GRAB_L.with(Input::GRAB_R);
    /// Every button there is. A mask with other bits set did not come from a keyboard
    /// (Step 4: tapes from links are checked against it).
    pub const ALL: Input = Input((1 << 6) - 1);

    const NAMES: [(Input, &'static str); 6] = [
        (Input::LEFT, "LEFT"),
        (Input::RIGHT, "RIGHT"),
        (Input::JUMP, "JUMP"),
        (Input::DOWN, "DOWN"),
        (Input::GRAB_L, "GRAB_L"),
        (Input::GRAB_R, "GRAB_R"),
    ];

    // ANCHOR: has_with
    pub const fn has(self, buttons: Input) -> bool {
        self.0 & buttons.0 == buttons.0 && buttons.0 != 0
    }

    /// Is any of `buttons` held?
    pub const fn intersects(self, buttons: Input) -> bool {
        self.0 & buttons.0 != 0
    }

    /// `self | buttons`, usable in `const` items (trait operators are not `const`).
    pub const fn with(self, buttons: Input) -> Input {
        Input(self.0 | buttons.0)
    }

    pub const fn without(self, buttons: Input) -> Input {
        Input(self.0 & !buttons.0)
    }
    // ANCHOR_END: has_with

    // ANCHOR: pressed_since
    /// Buttons held now that were not held in `previous`.
    pub const fn pressed_since(self, previous: Input) -> Input {
        Input(self.0 & !previous.0)
    }
    // ANCHOR_END: pressed_since

    // ANCHOR: direction
    /// Horizontal direction: -1, 0 or +1.
    ///
    /// LEFT and RIGHT together give 0 ("neutral"), the usual rule for simultaneous
    /// opposite directions (SOCD) on keyboards, so a player gets no advantage from
    /// holding both.
    pub const fn direction(self) -> i8 {
        match (self.has(Input::LEFT), self.has(Input::RIGHT)) {
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        }
    }
    // ANCHOR_END: direction
}

impl BitOr for Input {
    type Output = Input;

    fn bitor(self, rhs: Input) -> Input {
        self.with(rhs)
    }
}

impl BitOrAssign for Input {
    fn bitor_assign(&mut self, rhs: Input) {
        *self = self.with(rhs);
    }
}

/// `held ^ buttons` toggles those buttons: the Labs flip one press to see what
/// changes (Step 7).
impl BitXor for Input {
    type Output = Input;

    fn bitxor(self, rhs: Input) -> Input {
        Input(self.0 ^ rhs.0)
    }
}

impl fmt::Debug for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Input::NONE {
            return f.write_str("NONE");
        }
        // Bits no key sets (a tape from outside, before `Tape::check`) show as hex.
        let mut sep = "";
        for &(button, name) in &Input::NAMES {
            if self.has(button) {
                write!(f, "{sep}{name}")?;
                sep = "|";
            }
        }
        let unknown = self.without(Input::ALL);
        if unknown != Input::NONE {
            write!(f, "{sep}{:#x}", unknown.0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // ANCHOR: input_test
    fn edges_and_direction() {
        let prev = Input::RIGHT;
        let now = Input::RIGHT | Input::JUMP;
        assert_eq!(now.pressed_since(prev), Input::JUMP);
        assert_eq!(prev.pressed_since(now), Input::NONE);
        assert_eq!((Input::LEFT | Input::RIGHT).direction(), 0);
        assert_eq!(Input::LEFT.direction(), -1);
        assert_eq!(format!("{now:?}"), "RIGHT|JUMP");
        assert_eq!(format!("{:?}", Input(0x41)), "LEFT|0x40");
    }
    // ANCHOR_END: input_test
}
