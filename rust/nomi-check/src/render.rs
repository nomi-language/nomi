//! A diagnostic as `nomi check` prints it:
//!
//! ```text
//! error: type mismatch: expected Int, got String
//!   --> main.nomi:12:9
//!    |
//! 12 |     total = name
//!    |             ^^^^
//!    = help: did you mean 'count'?
//!    = note: 'count' is declared here: main.nomi:3:5
//! ```
//!
//! A [`Report`] is what is printed: a diagnostic of the checker's, a syntax
//! error, or an error that a later stage finds, in words. A fix is in it and
//! is not printed, since only a tool applies one.

use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::token::{Pos, TokenKind};
use nomi_syntax::{highlight, lexer};
use nomi_text::color::{painted, BOLD, BOLD_RED, BOLD_YELLOW, CYAN, DIM};

use crate::arena::FileId;
use crate::diagnostic::{Diagnostic, Edit, Fix, Severity};
use crate::program::Program;
use crate::source::Sources;
use crate::table::HashMap;

/// What is wrong at a place, in words: what a command prints and a tool reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub severity: Severity,
    /// The code a tool recognizes it by, or "".
    pub code: &'static str,
    /// What the message names that a reader of the code acts on.
    pub args: Vec<String>,
    /// The file it is in, as whoever made the report calls it.
    pub path: String,
    /// The start, whose line is 0 when only the file is known.
    pub pos: Pos,
    /// One past the last byte, or unknown for a point.
    pub end: Pos,
    pub message: String,
    pub hints: Vec<String>,
    pub related: Vec<Place>,
    pub fix: Option<Fix>,
    /// The text of its line, when there is any.
    line: Option<String>,
}

/// Another place that a report names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub pos: Pos,
    pub end: Pos,
    pub message: String,
}

impl Report {
    /// The error `message` at `pos` of the file `path`, whose text is `text`.
    /// It ends where the token there does.
    pub fn new(path: &str, text: &str, pos: Pos, message: String) -> Report {
        Report {
            severity: Severity::Error,
            code: "",
            args: Vec::new(),
            path: path.into(),
            pos,
            end: token_ends(text).get(&pos).copied().unwrap_or_default(),
            message,
            hints: Vec::new(),
            related: Vec::new(),
            fix: None,
            line: line_of(text, pos),
        }
    }

    /// A syntax error of the file `path`, whose text is `text`.
    pub fn of_syntax(path: &str, text: &str, why: &ParseError) -> Report {
        let edit = |x: &nomi_syntax::diagnostic::Edit| Edit::new(x.start, x.end, x.text.clone());
        let fix = why.fix.as_deref().filter(|x| !x.edits.is_empty());
        Report {
            code: why.code,
            hints: why.hints.clone(),
            fix: fix.map(|x| Fix {
                title: x.title.clone(),
                edits: x.edits.iter().map(edit).collect(),
                rename: x.rename,
                path: None,
            }),
            ..Report::new(path, text, why.pos, why.message.clone())
        }
    }

    /// `x`, with each file named as `path` says. A catalog is in the
    /// directory that holds its file's package.
    pub fn of(
        sources: &Sources,
        program: &Program,
        x: &Diagnostic,
        path: &dyn Fn(FileId) -> String,
    ) -> Report {
        let file = path(x.file);
        let (text, path_of) = match &x.catalog {
            None => (&*sources[x.file].text, file),
            Some(locale) => {
                let inside = format!("{}.nomi", sources.in_package(x.file));
                let root = file.strip_suffix(&*inside).unwrap_or_default();
                let text = sources.catalog_text(x.file, locale).unwrap_or_default();
                let catalog = sources.catalog_path(x.file, locale);
                (text, root.to_string() + &catalog)
            }
        };
        let related = x.related.iter().map(|x| Place {
            path: path(x.file),
            pos: x.pos,
            end: x.end,
            message: x.what.message(program),
        });
        Report {
            severity: x.problem.severity(),
            code: x.problem.code(),
            args: x.problem.args(program),
            path: path_of,
            pos: x.pos,
            end: x.end,
            message: x.problem.message(program),
            hints: x.hints(program),
            related: related.collect(),
            fix: x.fix.clone(),
            line: line_of(text, x.pos),
        }
    }

    fn label(&self) -> &'static str {
        match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Hint => "hint",
        }
    }

    /// It with its source line, on lines that each end. `shown` is how a path
    /// is written.
    pub fn rendered(&self, shown: &dyn Fn(&str) -> String) -> String {
        self.drawn(shown, false)
    }

    /// [`Report::rendered`], in color when `color` says so.
    pub fn drawn(&self, shown: &dyn Fn(&str) -> String, color: bool) -> String {
        let paint = |code: &str, text: &str| painted(if color { code } else { "" }, text);
        let own = match self.severity {
            Severity::Error => BOLD_RED,
            Severity::Warning => BOLD_YELLOW,
            Severity::Hint => CYAN,
        };
        let label = paint(own, &format!("{}:", self.label()));
        let mut lines = vec![format!("{label} {}", paint(BOLD, &self.message))];
        let (bar, equals) = (paint(CYAN, "|"), paint(CYAN, "="));
        let number = self.pos.line.to_string();
        let width = self.line.as_ref().map_or(1, |_| number.len());
        let pad = " ".repeat(width);
        lines.push(format!(
            "{pad}{} {}",
            paint(CYAN, "-->"),
            location(&shown(&self.path), self.pos)
        ));
        if let Some(text) = &self.line {
            let source = match color {
                true => highlight::line(text),
                false => text.clone(),
            };
            let (before, carets, more) = underline(text, self.pos, self.end);
            let (carets, more) = (paint(own, &carets), paint(DIM, &more));
            let space = if more.is_empty() { "" } else { " " };
            lines.push(format!("{pad} {bar}"));
            lines.push(format!("{} {bar} {source}", paint(CYAN, &number)));
            lines.push(format!("{pad} {bar} {before}{carets}{space}{more}"));
        }
        for hint in &self.hints {
            // Its later lines line up under its first.
            let below = format!("\n{pad}{}", " ".repeat(" = help: ".len()));
            let help = paint(BOLD, "help:");
            let hint = hint.replace('\n', &below);
            lines.push(format!("{pad} {equals} {help} {hint}"));
        }
        for x in &self.related {
            let at = location(&shown(&x.path), x.pos);
            let note = paint(BOLD, "note:");
            lines.push(format!("{pad} {equals} {note} {}: {at}", x.message));
        }
        lines.push(String::new());
        lines.join("\n")
    }

    /// It as `path:line:col: message`, with a line of the same form for each
    /// hint and each other place.
    pub fn short(&self, shown: &dyn Fn(&str) -> String) -> String {
        let at = location(&shown(&self.path), self.pos);
        let mut lines = vec![match self.severity {
            Severity::Error => format!("{at}: {}", self.message),
            _ => format!("{at}: {}: {}", self.label(), self.message),
        }];
        let hints = self.hints.iter();
        lines.extend(hints.map(|x| format!("{at}: help: {}", one_line(x))));
        for x in &self.related {
            let at = location(&shown(&x.path), x.pos);
            lines.push(format!("{at}: note: {}", x.message));
        }
        lines.join("\n")
    }
}

/// Writes `x` as `nomi check` prints it, with each file named as `path` says.
pub fn rendered(
    sources: &Sources,
    program: &Program,
    x: &Diagnostic,
    path: &dyn Fn(FileId) -> String,
) -> String {
    Report::of(sources, program, x, path).rendered(&|x| x.to_string())
}

/// Where each token of `text` ends, by where it starts.
pub(crate) fn token_ends(text: &str) -> HashMap<Pos, Pos> {
    let tokens = lexer::lex(text.as_bytes()).into_iter();
    let tokens = tokens.filter(|x| {
        let blank = matches!(
            x.kind,
            TokenKind::Newline
                | TokenKind::Eof
                | TokenKind::BlankLine
                | TokenKind::Comment
                | TokenKind::DocComment
        );
        !blank && !x.text.is_empty()
    });
    tokens.map(|x| (x.pos, x.finish())).collect()
}

/// The line of `text` that `at` is on, when it holds anything.
fn line_of(text: &str, at: Pos) -> Option<String> {
    let line = text.split('\n').nth((at.line as usize).checked_sub(1)?)?;
    let line = line.strip_suffix('\r').unwrap_or(line);
    Some(line.to_string()).filter(|x| !x.is_empty())
}

/// `hint` with its lines joined (`OneLineHint` in internal/frontend).
fn one_line(hint: &str) -> String {
    let mut out = String::new();
    for line in hint.lines().map(str::trim).filter(|x| !x.is_empty()) {
        if !out.is_empty() {
            let opens = out.ends_with([':', '{']) || line == "}";
            out.push_str(if opens { " " } else { "; " });
        }
        out.push_str(line);
    }
    out
}

/// `path:line:col`, with the parts that are known.
fn location(path: &str, at: Pos) -> String {
    match (at.line, at.col) {
        (0, _) => path.to_string(),
        (line, 0) => format!("{path}:{line}"),
        (line, col) => format!("{path}:{line}:{col}"),
    }
}

/// The carets under `line`, from `start` to `end`, with what stands before them
/// and after. What runs onto later lines is marked to the end of its first and
/// says where it ends.
fn underline(line: &str, start: Pos, end: Pos) -> (String, String, String) {
    let bytes = line.as_bytes();
    let from = (start.col as usize).saturating_sub(1).min(bytes.len());
    let runs_on = end.line > start.line;
    let to = match end.col as usize {
        _ if runs_on => bytes.len(),
        col if end.line == start.line && col > from + 1 => col - 1,
        _ => from + 1,
    };
    let to = to.min(bytes.len());
    let before = String::from_utf8_lossy(&bytes[..from]);
    let marked = String::from_utf8_lossy(&bytes[from..to]);
    let before = before
        .chars()
        .map(|x| if x == '\t' { '\t' } else { ' ' })
        .collect();
    let carets = "^".repeat(marked.chars().count().max(1));
    let more = match runs_on {
        true => format!("(through line {})", end.line),
        false => String::new(),
    };
    (before, carets, more)
}
