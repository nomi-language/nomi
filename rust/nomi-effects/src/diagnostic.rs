//! An error, with where it is, in the two forms that a command prints.

use std::path::PathBuf;

use nomi_project::files::shown;

/// A place in a file on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub path: PathBuf,
    pub line: i32,
    /// 0 is the whole line.
    pub col: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub at: Spot,
    /// Where it ends, when that is known.
    pub end: Option<(i32, i32)>,
    /// The source line that it is on.
    pub text: String,
    pub message: String,
    /// What a tool knows it by. The errors of a list's text have none.
    pub code: &'static str,
    pub args: Vec<String>,
    pub hints: Vec<String>,
    /// The places that it speaks of, each with what is said of it.
    pub related: Vec<(Spot, String)>,
}

impl Spot {
    fn text(&self) -> String {
        let path = shown(&self.path);
        match (self.line, self.col) {
            (0, _) => path,
            (line, 0) => format!("{path}:{line}"),
            (line, col) => format!("{path}:{line}:{col}"),
        }
    }
}

impl Diagnostic {
    /// `path:line:col: message`, and the same for each help and note.
    pub fn lines(&self) -> String {
        let at = self.at.text();
        let mut out = format!("{at}: {}", self.message);
        for hint in &self.hints {
            out += &format!("\n{at}: help: {hint}");
        }
        for (at, what) in &self.related {
            out += &format!("\n{}: note: {what}", at.text());
        }
        out
    }

    /// It with its source line, ending in a line break.
    pub fn shown(&self) -> String {
        let (Spot { line, .. }, text) = (&self.at, &self.text);
        let is_quoted = *line > 0 && !text.is_empty();
        let number = line.to_string();
        let pad = " ".repeat(if is_quoted { number.len() } else { 1 });
        let mut out = format!("error: {}\n{pad}--> {}\n", self.message, self.at.text());
        if is_quoted {
            let marked = self.underlined();
            out += &format!("{pad} |\n{number} | {text}\n{pad} | {marked}\n");
        }
        for hint in &self.hints {
            out += &format!("{pad} = help: {hint}\n");
        }
        for (at, what) in &self.related {
            out += &format!("{pad} = note: {what}: {}\n", at.text());
        }
        out
    }

    /// The carets under the source line.
    fn underlined(&self) -> String {
        let line = self.text.as_bytes();
        let place = |x: i32| usize::try_from(x - 1).unwrap_or(0).min(line.len());
        let from = place(self.at.col);
        let to = match self.end {
            Some((at, _)) if at > self.at.line => line.len(),
            Some((at, col)) if at == self.at.line && place(col) > from => place(col),
            _ => (from + 1).min(line.len()),
        };
        let part = |x: &[u8]| String::from_utf8_lossy(x).into_owned();
        let before = part(&line[..from]);
        let blank = |x| if x == '\t' { '\t' } else { ' ' };
        let marks = part(&line[from..to]).chars().count().max(1);
        before.chars().map(blank).collect::<String>() + &"^".repeat(marks)
    }
}

/// All of `them`, as a command prints them. `is_short` asks for the lines
/// alone.
pub fn printed(them: &[Diagnostic], is_short: bool) -> String {
    let form = if is_short {
        Diagnostic::lines
    } else {
        Diagnostic::shown
    };
    let all: Vec<_> = them.iter().map(form).collect();
    all.join("\n").trim_end_matches('\n').to_string()
}
