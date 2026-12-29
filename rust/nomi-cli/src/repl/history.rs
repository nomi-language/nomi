//! The lines typed at the REPL, which `~/.nomi_history` keeps from one session
//! to the next, for the Go command too: a line of the file for each, the oldest
//! first (history.go in github.com/chzyer/readline).

use std::collections::HashMap;
use std::fs::{rename, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

/// How many lines are kept.
const MOST: usize = 500;

/// The lines, and the one that is typed, which is the last.
///
/// One that is gone back to can be edited, and is as it was once a line is
/// entered.
pub struct History {
    file: Option<File>,
    lines: Vec<Vec<char>>,
    edited: HashMap<usize, Vec<char>>,
    /// The one that is shown.
    at: usize,
}

impl History {
    /// The lines that the file at `path` has. One that cannot be read or
    /// written is of no history.
    pub fn open(path: PathBuf) -> History {
        let read = std::fs::read(&path).unwrap_or_default();
        let read = String::from_utf8_lossy(&read);
        // What follows the last line's end is of a write that was cut off.
        let whole = read.rsplit_once('\n').map_or("", |(whole, _)| whole);
        let count = whole.split('\n').count();
        let lines = whole.lines().map(str::trim).filter(|x| !x.is_empty());
        let mut lines: Vec<Vec<char>> = lines.map(|x| x.chars().collect()).collect();
        lines.drain(..lines.len().saturating_sub(MOST));
        if count > MOST {
            // What is there stays whole when this fails.
            let mut other = path.clone().into_os_string();
            other.push(".tmp");
            let text = lines.iter().map(|x| to_line(x)).collect::<String>();
            let _ = std::fs::write(&other, text).and_then(|()| rename(&other, &path));
        }
        let file = OpenOptions::new().append(true).create(true).open(path);
        let at = lines.len();
        lines.push(Vec::new());
        History {
            file: file.ok(),
            lines,
            edited: HashMap::new(),
            at,
        }
    }

    pub fn at(&self) -> usize {
        self.at
    }

    /// The place of the line that is typed.
    pub fn last(&self) -> usize {
        self.lines.len() - 1
    }

    /// The line `at`, as it is edited.
    pub fn line(&self, at: usize) -> &[char] {
        self.edited.get(&at).unwrap_or(&self.lines[at])
    }

    /// Shows the line `at`.
    pub fn go_to(&mut self, at: usize) -> Vec<char> {
        self.at = at.min(self.lines.len() - 1);
        self.line(self.at).to_vec()
    }

    /// Shows the line before the one that is shown, or after it.
    pub fn go(&mut self, back: bool) -> Option<Vec<char>> {
        let at = match back {
            true => self.at.checked_sub(1)?,
            false => self.at + 1,
        };
        (at < self.lines.len()).then(|| self.go_to(at))
    }

    /// Keeps what the line that is shown has become.
    pub fn edit(&mut self, text: &[char]) {
        self.edited.insert(self.at, text.to_vec());
    }

    /// Starts a new line. The one before it was given up.
    pub fn start_again(&mut self) {
        self.edited.clear();
        self.at = self.lines.len() - 1;
    }

    /// Adds a line that is entered, unless it is empty or is the last again.
    pub fn enter(&mut self, text: &[char]) {
        let new = self.lines.len() - 1;
        let is_again = new > 0 && self.lines[new - 1] == text;
        if !text.is_empty() && !is_again {
            // Go loses an earlier line that is entered as a search found it
            // (rust/go-defects.md).
            let text = match self.edited.get(&self.at) {
                Some(edited) => edited.as_slice(),
                None if self.at == new => text,
                None => &[],
            };
            if let Some(file) = &mut self.file {
                let _ = file.write_all(to_line(text).as_bytes());
            }
            self.lines[new] = text.to_vec();
            self.lines.push(Vec::new());
            let over = self.lines.len().saturating_sub(MOST);
            self.lines.drain(..over);
        }
        self.start_again();
    }
}

fn to_line(text: &[char]) -> String {
    text.iter().chain(&['\n']).collect()
}
