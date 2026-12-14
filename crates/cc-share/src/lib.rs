//! Share links: a course and a run in a URL, with no server (Step 4).
//!
//! ```text
//! ?course=training&tape=AdPBjTr...        a built-in course, by name
//! ?custom=eJyNkM1u...&tape=AdPBjTr...     any course, carried in the link
//! ```
//!
//! A tape is written in a small binary format (varints, a few bytes per change of
//! input), a course as compact RON compressed with deflate; both are then base64url,
//! which needs no escaping in a URL. Everything that comes out of a link is untrusted:
//! decoding checks every rule a recorded tape obeys ([`Tape::check`]) and validates the
//! course, and the caller still replays the run before believing its time.
//!
//! This crate sits next to `cc-sim` rather than inside it, because the simulator
//! depends on no format crate (CLAUDE.md, rule 2). Since Step 9 it also holds what
//! every copy of the game and the server must agree on: the built-in courses
//! ([`builtin`]) and the server's messages ([`api`]).

pub mod api;
pub mod builtin;

use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use cc_sim::{BadTape, Course, CourseError, Input, Tape};

// ANCHOR: format
/// First byte of an encoded tape. A new layout gets a new number, and old links
/// keep decoding.
pub const TAPE_FORMAT: u8 = 1;

/// Inflating a course stops here: a link cannot make the game allocate more.
const MAX_COURSE_BYTES: usize = 64 * 1024;

/// Longest course name a link may carry: names are file stems such as `training`.
const MAX_NAME: usize = 32;
// ANCHOR_END: format

// ANCHOR: error
/// Why a link, or a part of one, was rejected.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkError {
    /// Not valid base64url.
    Base64,
    /// A tape format this version does not know.
    Format(u8),
    /// The bytes end in the middle of a field.
    Truncated,
    /// A number does not fit its field.
    Overflow,
    /// The tape decodes but breaks a rule of recorded tapes.
    Tape(BadTape),
    /// The course does not inflate to UTF-8 text, or is too large.
    Deflate,
    /// The course text is not valid RON, or fails validation.
    Course(CourseError),
    /// A course name with characters other than `a-z 0-9 _ -`, or too long.
    BadName,
    /// Neither `course=` nor `custom=`, or both.
    NoCourse,
    /// The tape was recorded on another course.
    WrongCourse { tape: u64, course: u64 },
}
// ANCHOR_END: error

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Base64 => write!(f, "not valid base64url"),
            LinkError::Format(v) => write!(f, "unknown tape format {v}"),
            LinkError::Truncated => write!(f, "the data ends too early"),
            LinkError::Overflow => write!(f, "a number is too large"),
            LinkError::Tape(bad) => write!(f, "bad tape: {bad}"),
            LinkError::Deflate => write!(f, "the course does not inflate"),
            LinkError::Course(e) => write!(f, "bad course: {e}"),
            LinkError::BadName => write!(f, "a course name is a-z, 0-9, _ and -"),
            LinkError::NoCourse => {
                write!(f, "a link names one course: course=<name> or custom=<data>")
            }
            LinkError::WrongCourse { tape, course } => write!(
                f,
                "the tape was recorded on course {tape:016x}, not {course:016x}"
            ),
        }
    }
}

impl std::error::Error for LinkError {}

impl From<base64::DecodeError> for LinkError {
    fn from(_: base64::DecodeError) -> Self {
        LinkError::Base64
    }
}

impl From<BadTape> for LinkError {
    fn from(bad: BadTape) -> Self {
        LinkError::Tape(bad)
    }
}

impl From<CourseError> for LinkError {
    fn from(e: CourseError) -> Self {
        LinkError::Course(e)
    }
}

// ANCHOR: varint
/// LEB128: seven bits per byte, low bits first, the high bit set on every byte but
/// the last. Numbers below 128 take one byte.
fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn take_varint(bytes: &mut &[u8]) -> Result<u32, LinkError> {
    let mut v: u32 = 0;
    for shift in (0..35).step_by(7) {
        let (&b, rest) = bytes.split_first().ok_or(LinkError::Truncated)?;
        *bytes = rest;
        let bits = u32::from(b & 0x7f);
        if shift == 28 && bits > 0x0f {
            return Err(LinkError::Overflow);
        }
        v |= bits << shift;
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(LinkError::Overflow)
}
// ANCHOR_END: varint

// ANCHOR: tape_bytes
/// A tape as bytes: the format, the course fingerprint (8 bytes, little-endian), then
/// one pair of varints per change: ticks since the previous change, and the buttons.
pub fn tape_to_bytes(tape: &Tape) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + 3 * tape.changes.len());
    out.push(TAPE_FORMAT);
    out.extend_from_slice(&tape.course.to_le_bytes());
    let mut last = 0;
    for &(tick, input) in &tape.changes {
        put_varint(&mut out, tick - last);
        put_varint(&mut out, u32::from(input.0));
        last = tick;
    }
    out
}

/// The inverse of [`tape_to_bytes`], for bytes from anywhere: the result has passed
/// [`Tape::check`].
pub fn tape_from_bytes(mut bytes: &[u8]) -> Result<Tape, LinkError> {
    let (&format, rest) = bytes.split_first().ok_or(LinkError::Truncated)?;
    if format != TAPE_FORMAT {
        return Err(LinkError::Format(format));
    }
    let (course, rest) = rest.split_first_chunk().ok_or(LinkError::Truncated)?;
    bytes = rest;
    let mut tape = Tape {
        course: u64::from_le_bytes(*course),
        changes: Vec::new(),
    };
    let mut tick: u32 = 0;
    while !bytes.is_empty() {
        let delta = take_varint(&mut bytes)?;
        let buttons = take_varint(&mut bytes)?;
        tick = tick.checked_add(delta).ok_or(LinkError::Overflow)?;
        let buttons = u16::try_from(buttons).map_err(|_| LinkError::Overflow)?;
        tape.changes.push((tick, Input(buttons)));
    }
    tape.check()?;
    Ok(tape)
}
// ANCHOR_END: tape_bytes

// ANCHOR: text
/// A tape as URL-safe text.
pub fn encode_tape(tape: &Tape) -> String {
    URL_SAFE_NO_PAD.encode(tape_to_bytes(tape))
}

pub fn decode_tape(text: &str) -> Result<Tape, LinkError> {
    tape_from_bytes(&URL_SAFE_NO_PAD.decode(text)?)
}

/// A course as URL-safe text: compact RON, deflated. The name is left out: shared
/// content carries no free text (PLAN.md, Step 9), and the fingerprint, which the tape
/// is checked against, never included it.
pub fn encode_course(course: &Course) -> String {
    let anonymous = Course {
        name: String::new(),
        ..course.clone()
    };
    let ron = ron::to_string(&anonymous).expect("a course always serializes");
    URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(ron.as_bytes(), 9))
}

/// The inverse of [`encode_course`]; the course is validated.
pub fn decode_course(text: &str) -> Result<Course, LinkError> {
    let packed = URL_SAFE_NO_PAD.decode(text)?;
    let ron =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MAX_COURSE_BYTES)
            .map_err(|_| LinkError::Deflate)?;
    let ron = String::from_utf8(ron).map_err(|_| LinkError::Deflate)?;
    Ok(Course::parse_with(&ron, ron::from_str)?)
}
// ANCHOR_END: text

// ANCHOR: link
/// Which course a link plays.
#[derive(Debug, Clone, PartialEq)]
pub enum CourseRef {
    /// A built-in course, by its file stem.
    Named(String),
    /// A course carried in the link itself.
    Inline(Course),
}

/// A course, and optionally a run on it to race as a ghost.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub course: CourseRef,
    pub tape: Option<Tape>,
}

/// A course name a link may use: a file stem, never a path.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
        })
}

/// The query string, starting with `?`.
impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.course {
            CourseRef::Named(name) => write!(f, "?course={name}")?,
            CourseRef::Inline(course) => {
                write!(f, "?custom={}", encode_course(course))?
            }
        }
        if let Some(tape) = &self.tape {
            write!(f, "&tape={}", encode_tape(tape))?;
        }
        Ok(())
    }
}

/// A whole URL or just its query string (with or without `?`). Unknown keys are
/// ignored. An inline course is validated and the tape is checked; a named course can
/// only be checked against its tape once the caller has loaded it (see
/// [`Link::check_course`]).
impl FromStr for Link {
    type Err = LinkError;

    fn from_str(url: &str) -> Result<Link, LinkError> {
        let query = url.split_once('?').map_or(url, |(_, q)| q);
        let query = query.split_once('#').map_or(query, |(q, _)| q);
        let mut course = None;
        let mut tape = None;
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("course", name)) => {
                    if !valid_name(name) {
                        return Err(LinkError::BadName);
                    }
                    if course.is_some() {
                        return Err(LinkError::NoCourse);
                    }
                    course = Some(CourseRef::Named(name.to_string()));
                }
                Some(("custom", data)) => {
                    if course.is_some() {
                        return Err(LinkError::NoCourse);
                    }
                    course = Some(CourseRef::Inline(decode_course(data)?));
                }
                Some(("tape", data)) => tape = Some(decode_tape(data)?),
                _ => {}
            }
        }
        let link = Link {
            course: course.ok_or(LinkError::NoCourse)?,
            tape,
        };
        if let CourseRef::Inline(course) = &link.course {
            link.check_course(course)?;
        }
        Ok(link)
    }
}

impl Link {
    /// The tape, if any, must have been recorded on `course`.
    pub fn check_course(&self, course: &Course) -> Result<(), LinkError> {
        match &self.tape {
            Some(tape) if tape.course != course.fingerprint() => {
                Err(LinkError::WrongCourse {
                    tape: tape.course,
                    course: course.fingerprint(),
                })
            }
            _ => Ok(()),
        }
    }
}
// ANCHOR_END: link

#[cfg(test)]
mod tests {
    use super::*;

    fn training() -> Course {
        let text = include_str!("../../../assets/courses/training.course.ron");
        Course::parse_with(text, ron::from_str).unwrap()
    }

    fn sample_tape() -> Tape {
        Tape {
            course: 0x0123_4567_89ab_cdef,
            changes: vec![
                (0, Input::RIGHT),
                (130, Input::RIGHT | Input::JUMP),
                (150, Input::RIGHT),
                (20_000, Input::NONE),
            ],
        }
    }

    #[test]
    // ANCHOR: varint_test
    fn varints_round_trip_at_every_width() {
        for v in [0, 1, 127, 128, 16_383, 16_384, u32::MAX] {
            let mut out = Vec::new();
            put_varint(&mut out, v);
            let mut bytes = &out[..];
            assert_eq!(take_varint(&mut bytes), Ok(v));
            assert!(bytes.is_empty());
        }
        // A sixth byte, or a fifth byte with more than 4 bits, does not fit a u32.
        let mut too_long: &[u8] = &[0xff, 0xff, 0xff, 0xff, 0x1f];
        assert_eq!(take_varint(&mut too_long), Err(LinkError::Overflow));
        let mut cut: &[u8] = &[0x80];
        assert_eq!(take_varint(&mut cut), Err(LinkError::Truncated));
    }
    // ANCHOR_END: varint_test

    #[test]
    fn tapes_round_trip() {
        let tape = sample_tape();
        let bytes = tape_to_bytes(&tape);
        // 1 + 8 header bytes; the changes take 2, 3, 2 and 4 bytes (a delta of 130
        // ticks needs two bytes, one of 19 850 three).
        assert_eq!(bytes.len(), 9 + 2 + 3 + 2 + 4);
        assert_eq!(tape_from_bytes(&bytes), Ok(tape.clone()));
        assert_eq!(decode_tape(&encode_tape(&tape)), Ok(tape));
    }

    #[test]
    // ANCHOR: hostile_test
    fn hostile_bytes_are_rejected() {
        let bytes = tape_to_bytes(&sample_tape());
        assert_eq!(tape_from_bytes(&[]), Err(LinkError::Truncated));
        assert_eq!(tape_from_bytes(&[2]), Err(LinkError::Format(2)));
        assert_eq!(tape_from_bytes(&bytes[..5]), Err(LinkError::Truncated));
        // Cut in the middle of the last change.
        let cut = &bytes[..bytes.len() - 1];
        assert_eq!(tape_from_bytes(cut), Err(LinkError::Truncated));
        // Every prefix and every single-byte change either decodes to a tape that
        // passes the check, or is rejected; none panics.
        for end in 0..bytes.len() {
            let _ = tape_from_bytes(&bytes[..end]);
        }
        for i in 0..bytes.len() {
            for b in [0x00, 0x7f, 0x80, 0xff] {
                let mut bad = bytes.clone();
                bad[i] = b;
                if let Ok(tape) = tape_from_bytes(&bad) {
                    assert_eq!(tape.check(), Ok(()));
                }
            }
        }
        assert_eq!(decode_tape("not base64!"), Err(LinkError::Base64));
    }
    // ANCHOR_END: hostile_test

    #[test]
    fn courses_round_trip_without_their_name() {
        let course = training();
        let back = decode_course(&encode_course(&course)).unwrap();
        assert_eq!(back.name, "");
        assert_eq!(back.fingerprint(), course.fingerprint());
        assert_eq!(
            Course {
                name: course.name.clone(),
                ..back
            },
            course
        );
    }

    #[test]
    // ANCHOR: link_test
    fn links_round_trip_and_reject_paths() {
        let course = training();
        let tape = Tape {
            course: course.fingerprint(),
            ..sample_tape()
        };
        for link in [
            Link {
                course: CourseRef::Named("training".into()),
                tape: Some(tape.clone()),
            },
            Link {
                course: CourseRef::Inline(Course {
                    name: String::new(),
                    ..course.clone()
                }),
                tape: Some(tape.clone()),
            },
            Link {
                course: CourseRef::Named("gaps".into()),
                tape: None,
            },
        ] {
            let url = format!("https://example.org/play/{}#top", link);
            assert_eq!(url.parse::<Link>(), Ok(link));
        }
        // A name is a file stem, never a path.
        assert_eq!(
            "?course=../../secret".parse::<Link>(),
            Err(LinkError::BadName)
        );
        let no_course = format!("?tape={}", encode_tape(&tape));
        assert_eq!(no_course.parse::<Link>(), Err(LinkError::NoCourse));
        // An inline course and a tape from another course do not go together.
        let other = Tape {
            course: 1,
            ..tape.clone()
        };
        let query = format!(
            "?custom={}&tape={}",
            encode_course(&course),
            encode_tape(&other)
        );
        assert!(matches!(
            query.parse::<Link>(),
            Err(LinkError::WrongCourse { .. })
        ));
    }
    // ANCHOR_END: link_test
}
