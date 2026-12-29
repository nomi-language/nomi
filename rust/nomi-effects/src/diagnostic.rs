//! An error, with where it is. How one is printed is the caller's.

use std::path::PathBuf;

use crate::fix::Fix;

/// A place in a file on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub path: PathBuf,
    /// 0 when only the file is known.
    pub line: i32,
    /// 0 is the whole line.
    pub col: i32,
}

/// Another place that an error speaks of, and what it says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Related {
    pub at: Spot,
    /// The line and the column that it ends before.
    pub end: (i32, i32),
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub at: Spot,
    pub message: String,
    /// What a tool knows it by. The errors of a list's text have none.
    pub code: &'static str,
    pub args: Vec<String>,
    pub hints: Vec<String>,
    pub related: Vec<Related>,
    /// What a tool offers to do about it.
    pub fix: Option<Fix>,
}
