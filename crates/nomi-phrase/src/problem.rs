//! What is wrong with a text or a catalog, and where in it.

use std::ops::Deref;

/// A part of a text, by its first byte and the one past its last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub(crate) fn new(start: usize, end: usize) -> Span {
        Span { start, end }
    }

    /// The part `start..end` of a text of `length` bytes. It has a byte at
    /// least, the last one of the text when it starts past it.
    pub(crate) fn within(length: usize, start: usize, end: usize) -> Span {
        let start = start.min(length.saturating_sub(1));
        Span::new(start, end.max(start + 1).min(length))
    }
}

/// A part of a message, and where it is written.
#[derive(Clone, Debug)]
pub(crate) struct At<T> {
    pub is: T,
    pub span: Span,
}

impl<T> Deref for At<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.is
    }
}

/// One thing that is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub span: Span,
    pub message: String,
    /// What to do about it.
    pub hints: Vec<String>,
}

impl Problem {
    pub(crate) fn new(span: Span, message: impl Into<String>) -> Problem {
        Problem {
            span,
            message: message.into(),
            hints: Vec::new(),
        }
    }

    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Problem {
        self.hints.push(hint.into());
        self
    }

    /// Starts what it says with the locale of the text, as a compiler does.
    pub(crate) fn in_locale(mut self, tag: &str) -> Problem {
        self.message = format!("{tag}: {}", self.message);
        self
    }
}

/// Joins names in backticks as English does: `a`, `b` and `c`.
pub(crate) fn join(items: &[impl AsRef<str>], word: &str) -> String {
    let quoted = items.iter().map(|item| format!("`{}`", item.as_ref()));
    join_plain(&quoted.collect::<Vec<_>>(), word)
}

pub(crate) fn join_plain(items: &[String], word: &str) -> String {
    match items {
        [] => String::new(),
        [item] => item.clone(),
        [items @ .., last] => format!("{} {word} {last}", items.join(", ")),
    }
}
