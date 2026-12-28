//! What is wrong with a file, as the protocol writes it.

use std::cell::OnceCell;

use nomi_check::arena::FileId;
use nomi_check::aside::Aside;
use nomi_check::diagnostic::{Diagnostic, Problem, Severity};
use nomi_check::program::Program;
use nomi_check::source::Sources;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::position::{Lines, Range};
use crate::recover::Panic;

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
    /// Where each token that is no blank starts and ends, once one is asked
    /// for.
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
            ends.filter(|(start, end)| start < end).collect()
        })
    }

    /// The range of the token at `pos`. Where a line ends it is the line's
    /// break, and where the text ends the token before.
    fn at(&self, pos: Pos) -> Range {
        let tokens = self.tokens();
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
    pub sources: &'c Sources,
    pub program: &'c Program,
    /// Whether the editor shows the other places that an error names. For one
    /// that does not, they are lines of the message.
    pub takes_related: bool,
    pub uri: &'c dyn Fn(FileId) -> Option<String>,
}

impl Shown<'_> {
    /// What is wrong with `file`, or with its catalog for `locale`.
    pub fn of(&self, file: FileId, locale: Option<&str>) -> Vec<Value> {
        let all = self.program.diagnostics.iter();
        let mut its = all
            .filter(|x| x.file == file && x.catalog.as_deref() == locale)
            .peekable();
        if its.peek().is_none() {
            return Vec::new();
        }
        let text = match locale {
            None => &self.sources[file].text,
            Some(locale) => self.sources.catalog_text(file, locale).unwrap_or_default(),
        };
        let extents = Extents::new(text);
        its.map(|x| self.one(x, &extents)).collect()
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
        let mut message = helped(&x.problem.message(self.program), &x.hints(self.program));
        let mut related = Vec::new();
        for beside in &x.related {
            let Some(uri) = (self.uri)(beside.file) else {
                continue;
            };
            let what = beside.what.message(self.program);
            if self.takes_related {
                let lines = Lines::new(&self.sources[beside.file].text);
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
