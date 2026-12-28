//! A diagnostic as `nomi check` prints it, without color:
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
//! A fix is not printed. A tool reads it from the diagnostic.

use nomi_syntax::token::Pos;

use crate::arena::FileId;
use crate::diagnostic::{Diagnostic, Severity};
use crate::program::Program;
use crate::source::Sources;

/// `path:line:col`, with the parts that are known.
fn location(path: &str, at: Pos) -> String {
    match (at.line, at.col) {
        (0, _) => path.to_string(),
        (line, 0) => format!("{path}:{line}"),
        (line, col) => format!("{path}:{line}:{col}"),
    }
}

/// Writes `x`, with each file named as `path` says. A catalog is in the
/// directory that holds its file's package.
pub fn rendered(
    sources: &Sources,
    program: &Program,
    x: &Diagnostic,
    path: &dyn Fn(FileId) -> String,
) -> String {
    let label = match x.problem.severity() {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Hint => "hint",
    };
    let mut lines = vec![format!("{label}: {}", x.problem.message(program))];
    let text = (x.pos.line as usize).checked_sub(1);
    let (whole, path_of) = match &x.catalog {
        None => (&*sources[x.file].text, path(x.file)),
        Some(locale) => {
            let file = path(x.file);
            let inside = format!("{}.nomi", sources.in_package(x.file));
            let root = file.strip_suffix(&*inside).unwrap_or_default();
            let text = sources.catalog_text(x.file, locale).unwrap_or_default();
            (
                text,
                root.to_string() + &sources.catalog_path(x.file, locale),
            )
        }
    };
    let text = text.and_then(|line| whole.split('\n').nth(line));
    let text = text.map(|x| x.strip_suffix('\r').unwrap_or(x));
    let text = text.filter(|x| !x.is_empty());
    let number = x.pos.line.to_string();
    let pad = " ".repeat(if text.is_some() { number.len() } else { 1 });
    lines.push(format!("{pad}--> {}", location(&path_of, x.pos)));
    if let Some(text) = text {
        lines.push(format!("{pad} |"));
        lines.push(format!("{number} | {text}"));
        lines.push(format!("{pad} | {}", underline(text, x.pos, x.end)));
    }
    for hint in x.hints(program) {
        // Its later lines line up under its first.
        let below = format!("\n{pad}{}", " ".repeat(" = help: ".len()));
        lines.push(format!("{pad} = help: {}", hint.replace('\n', &below)));
    }
    for x in &x.related {
        let at = location(&path(x.file), x.pos);
        lines.push(format!("{pad} = note: {}: {at}", x.what.message(program)));
    }
    lines.push(String::new());
    lines.join("\n")
}

/// The carets under `line`, from `start` to `end`. What runs onto later
/// lines is marked to the end of its first and says where it ends.
fn underline(line: &str, start: Pos, end: Pos) -> String {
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
    let mut out: String = before
        .chars()
        .map(|x| if x == '\t' { '\t' } else { ' ' })
        .collect();
    out.push_str(&"^".repeat(marked.chars().count().max(1)));
    if runs_on {
        out.push_str(&format!(" (through line {})", end.line));
    }
    out
}
