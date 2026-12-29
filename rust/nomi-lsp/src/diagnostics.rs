//! What is wrong with a file, as the protocol writes it.

use std::cell::OnceCell;

use nomi_check::arena::FileId;
use nomi_check::aside::Aside;
use nomi_check::diagnostic::{Diagnostic, Problem, Severity};
use nomi_check::lack::Lack;
use nomi_check::rules::onces::Cyclic;
use nomi_check::rules::unused::Unused;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::position::{Lines, Range};
use crate::recover::Panic;
use crate::view::View;

const ERROR: u8 = 1;
const WARNING: u8 = 2;
const INFORMATION: u8 = 3;
const HINT: u8 = 4;
/// The tag of text that could go.
const UNNECESSARY: u8 = 1;

/// Where an error comes from, which an editor shows beside it: the parser and
/// the server, or the checker.
const NOMI: &str = "nomi";
const CHECKER: &str = "nomi-type";

/// A text, and what an error at a point of it is shown over.
pub struct Extents<'t> {
    text: &'t str,
    lines: Lines<'t>,
    /// Where each token that is no blank starts and ends, in order, once one
    /// is asked for.
    tokens: OnceCell<Vec<(Pos, Pos)>>,
}

impl<'t> Extents<'t> {
    pub fn new(text: &'t str) -> Extents<'t> {
        Extents {
            text,
            lines: Lines::new(text),
            tokens: OnceCell::new(),
        }
    }

    fn tokens(&self) -> &[(Pos, Pos)] {
        self.tokens.get_or_init(|| {
            let blank = [TokenKind::Newline, TokenKind::Eof, TokenKind::BlankLine];
            let tokens = lex(self.text.as_bytes()).into_iter();
            let tokens = tokens.filter(|x| !blank.contains(&x.kind));
            let ends = tokens.map(|x| (x.pos, x.finish()));
            let mut ends: Vec<_> = ends.filter(|(start, end)| start < end).collect();
            // A string that does not end is a token too, after its parts.
            ends.sort();
            ends
        })
    }

    /// The range of the token at `pos`. Where a line ends it is the line's
    /// break, and where the text ends the token before. The parser gives
    /// some errors a line alone, whose first token it is then, and some at the
    /// end nothing.
    fn at(&self, pos: Pos) -> Range {
        let tokens = self.tokens();
        let pos = match pos {
            Pos { line: 0, .. } => tokens.last().map_or(pos, |x| x.0),
            Pos { line, col: 0 } => {
                let first = tokens.iter().find(|x| x.0.line == line);
                first.map_or(Pos::new(line, 1), |x| x.0)
            }
            _ => pos,
        };
        let before = &tokens[..tokens.partition_point(|x| x.0 <= pos)];
        // The end of a string is one character after the parts in it.
        let next = self.lines.after(pos);
        match (before.last(), next) {
            (Some(&(start, end)), _) if start == pos || pos < end => self.lines.range(pos, end),
            (_, Some(end)) => self.lines.range(pos, end),
            (Some(&(start, end)), None) => self.lines.range(start, end),
            (None, None) => self.lines.range(pos, pos),
        }
    }
}

/// The parser's errors, each over the token it is at.
pub fn of_parser(text: &str, errors: &[ParseError]) -> Vec<Value> {
    let extents = Extents::new(text);
    let one = |error: &ParseError| {
        let message = helped(&error.message, &error.hints);
        diagnostic(extents.at(error.pos), ERROR, NOMI, error.code, &message)
    };
    errors.iter().map(one).collect()
}

/// What a check of a program found, and what it takes to write it.
pub struct Shown<'c> {
    pub view: &'c View,
    /// Whether the editor shows the other places that an error names. For one
    /// that does not, they are lines of the message.
    pub takes_related: bool,
    /// For a check of some bodies alone, what the last one of them all said
    /// of the file. Without it `view` has every body.
    pub said: Option<&'c [Value]>,
}

/// Whether a check of a file's own bodies alone may find `problem` in the file
/// and be wrong. Each kind here follows from what the bodies of other files
/// do. One that such a check misses is in no list: the whole check adds it.
pub fn needs_others(problem: &Problem) -> bool {
    match problem {
        // An import is there for its impls too, which any file may use. The
        // names of the bodies are the file's own.
        Problem::Unused(Unused::Module(_) | Unused::Parent(_) | Unused::Name { .. }) => true,
        // Said once for a type and an interface, in the first file that asks
        // for the impl. The others are places beside it.
        Problem::Lack(Lack::Impl { .. }) => true,
        // It names the first of the reads that a program reaches in any file.
        Problem::Unbooted(_) => true,
        // It names the shortest way through the bodies of any file.
        Problem::Cyclic(Cyclic::Value { .. }) => true,
        _ => false,
    }
}

/// Whether two diagnostics say the same, wherever they are.
fn is_same(a: &Value, b: &Value) -> bool {
    a["code"] == b["code"] && a["message"] == b["message"]
}

impl Shown<'_> {
    /// What is wrong with `file`, or with its catalog for `locale`. What the
    /// parser says comes first.
    pub fn of(&self, file: FileId, locale: Option<&str>) -> Vec<Value> {
        let (sources, program) = (&self.view.sources, &self.view.program);
        let source = &sources[file];
        let mut out = match locale {
            None if !source.errors.is_empty() => of_parser(&source.text, &source.errors),
            _ => Vec::new(),
        };
        let all = program.diagnostics.iter();
        let all = all.chain(&program.warnings);
        let mut its = all
            .filter(|x| x.file == file && x.catalog.as_deref() == locale)
            .peekable();
        if its.peek().is_none() {
            return out;
        }
        let text = match locale {
            None => &source.text,
            Some(locale) => sources.catalog_text(file, locale).unwrap_or_default(),
        };
        let extents = Extents::new(text);
        out.extend(its.filter_map(|x| {
            let shown = self.one(x, &extents);
            // What was right before the edit stays until the whole check.
            let is_known = |said: &[Value]| said.iter().any(|x| is_same(x, &shown));
            let waits = needs_others(&x.problem) && self.said.is_some_and(|x| !is_known(x));
            (!waits).then_some(shown)
        }));
        out
    }

    fn one(&self, x: &Diagnostic, extents: &Extents) -> Value {
        // A catalog's text is not Nomi's, and its errors have an end.
        let range = match x.end.is_known() {
            true => extents.lines.range(x.pos, x.end),
            false => extents.at(x.pos),
        };
        let aside = match &x.problem {
            Problem::Aside(aside) => Some(&**aside),
            _ => None,
        };
        let (severity, source) = match (aside, x.problem.severity()) {
            (Some(Aside::NoBase { .. }), _) => (WARNING, "nomi-embed"),
            // `nomi check` prints it, and an editor only marks it.
            (Some(Aside::AsInterface { .. }), _) => (HINT, NOMI),
            (_, Severity::Error) => (ERROR, CHECKER),
            (_, Severity::Warning) => (WARNING, NOMI),
            (_, Severity::Hint) => (HINT, NOMI),
        };
        let (sources, program) = (&self.view.sources, &self.view.program);
        let mut message = helped(&x.problem.message(program), &x.hints(program));
        let mut related = Vec::new();
        for beside in &x.related {
            let Some(uri) = self.view.uri(beside.file) else {
                continue;
            };
            let what = beside.what.message(program);
            if self.takes_related {
                let lines = Lines::new(&sources[beside.file].text);
                let end = match beside.end.is_known() {
                    true => beside.end,
                    false => beside.pos,
                };
                let range = lines.range(beside.pos, end).json();
                let location = json!({"uri": uri, "range": range});
                related.push(json!({"location": location, "message": what}));
            } else {
                let name = uri.rsplit('/').next().unwrap_or_default();
                let Pos { line, col } = beside.pos;
                message += &format!("\nnote: {what} ({name}:{line}:{col})");
            }
        }
        let mut out = diagnostic(range, severity, source, x.problem.code(), &message);
        if !related.is_empty() {
            out["relatedInformation"] = related.into();
        }
        if matches!(aside, Some(Aside::SameType { .. })) {
            out["tags"] = json!([UNNECESSARY]);
        }
        out
    }
}

/// That the project does not load, so nothing in it is checked. It is over the
/// first token of the file.
pub fn of_project(text: &str, why: &str) -> Value {
    let extents = Extents::new(text);
    let first = extents.tokens().first();
    let range = first.map_or(Range::default(), |x| extents.lines.range(x.0, x.1));
    diagnostic(range, ERROR, CHECKER, "manifest", why)
}

pub fn of_panic(why: &Panic) -> Value {
    let code = "internal-language-server-error";
    diagnostic(Range::default(), ERROR, NOMI, code, &why.to_string())
}

/// That an open file of std is not the one that programs are checked with.
pub fn std_differs() -> Value {
    let message = "This file differs from the std this language server runs, so it is not checked, and edits to it have no effect on other files. It may come from another Nomi version; restart the language server if Nomi was updated.";
    diagnostic(Range::default(), INFORMATION, NOMI, "", message)
}

fn helped(message: &str, hints: &[String]) -> String {
    let hints = hints.iter().map(|x| format!("\nhelp: {x}"));
    message.to_string() + &hints.collect::<String>()
}

fn diagnostic(range: Range, severity: u8, source: &str, code: &str, message: &str) -> Value {
    let mut out = json!({
        "range": range.json(),
        "severity": severity,
        "source": source,
        "message": message,
    });
    if !code.is_empty() {
        out["code"] = json!(code);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text that each error of the parser in `text` is shown over.
    fn shown(text: &str) -> Vec<String> {
        let errors = crate::document::parse(text).errors;
        let extents = Extents::new(text);
        let over = |x: &ParseError| {
            let range = extents.at(x.pos);
            assert_eq!(range.start.line, range.end.line, "{}", x.message);
            let line = text.lines().nth(range.start.line as usize);
            let units: Vec<u16> = line.unwrap_or_default().encode_utf16().collect();
            let (start, end) = (range.start.character, range.end.character);
            String::from_utf16_lossy(&units[start as usize..end as usize])
        };
        errors.iter().map(over).collect()
    }

    #[test]
    fn every_error_has_a_range() {
        assert_eq!(shown("import std::io\n\nstruct "), ["struct"]);
        assert_eq!(shown("fn f()\n    \"é${a} "), ["\"é${a} "]);
        assert_eq!(shown("fn f(x: "), [":"]);
    }
}
