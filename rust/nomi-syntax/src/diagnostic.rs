//! What the parser reports about a text it rejects.

use std::fmt;

use crate::token::Pos;

/// An error in the source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub pos: Pos,
    pub message: String,
    /// The diagnostic code, which names the kind of error, or "". Code that
    /// acts on one kind of error reads this and never the message.
    pub code: &'static str,
    pub hints: Vec<String>,
    pub fix: Option<Box<Fix>>,
}

impl ParseError {
    pub fn new(pos: Pos, message: impl Into<String>) -> ParseError {
        ParseError {
            pos,
            message: message.into(),
            code: "",
            hints: Vec::new(),
            fix: None,
        }
    }

    pub fn code(mut self, code: &'static str) -> ParseError {
        self.code = code;
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> ParseError {
        self.hints.push(hint.into());
        self
    }

    pub fn fix(mut self, fix: Fix) -> ParseError {
        self.fix = Some(Box::new(fix));
        self
    }

    /// Whether `other` is the same message at the same place.
    pub fn repeats(&self, other: &ParseError) -> bool {
        self.pos == other.pos && self.message == other.message
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Pos { line, col } = self.pos;
        write!(f, "line {line}, col {col}: {}", self.message)
    }
}

/// An edit that would correct an error, for an editor or `nomi fix`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fix {
    /// The places the fix is about, where they are not the edits' own.
    pub markers: Vec<Pos>,
    pub edits: Vec<Edit>,
    /// What the fix does, as an editor's menu says it.
    pub title: String,
    pub path: String,
    pub rename: bool,
}

/// Replaces the text from `start` up to `end`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

impl Fix {
    /// The fix that writes `text` over the source from `start` to `end`.
    pub fn replace(
        title: impl Into<String>,
        start: Pos,
        end: Pos,
        text: impl Into<String>,
    ) -> Fix {
        Fix {
            title: title.into(),
            edits: vec![Edit {
                start,
                end,
                text: text.into(),
            }],
            ..Fix::default()
        }
    }
}

/// Why a piece of source could not be read. A parsing function returns one
/// where it cannot go on; what the caller does next decides whether the text
/// is rejected.
#[derive(Clone, Debug)]
pub enum Failure {
    At(Box<ParseError>),
    /// An error with no place of its own. The caller gives it one.
    Unplaced(&'static str),
}

pub type Parsed<T> = Result<T, Failure>;

impl From<ParseError> for Failure {
    fn from(e: ParseError) -> Failure {
        Failure::At(Box::new(e))
    }
}

impl Failure {
    /// The error, at `pos` when it has no place of its own.
    pub fn at(self, pos: Pos) -> ParseError {
        match self {
            Failure::At(e) => *e,
            Failure::Unplaced(message) => ParseError::new(pos, message),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::At(e) => e.fmt(f),
            Failure::Unplaced(message) => f.write_str(message),
        }
    }
}

/// The failure that says `message` at `pos`.
pub fn fail<T>(pos: Pos, message: impl Into<String>) -> Parsed<T> {
    Err(ParseError::new(pos, message).into())
}
