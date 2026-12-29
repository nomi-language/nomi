//! An error, with where it is. How one is printed is the caller's.

use std::path::PathBuf;

/// A place in a file on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub path: PathBuf,
    /// 0 when only the file is known.
    pub line: i32,
    /// 0 is the whole line.
    pub col: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub at: Spot,
    pub message: String,
    /// What a tool knows it by. The errors of a list's text have none.
    pub code: &'static str,
    pub args: Vec<String>,
    pub hints: Vec<String>,
    /// The places that it speaks of, each with what is said of it.
    pub related: Vec<(Spot, String)>,
}
