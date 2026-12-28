//! What is wrong with a file, as the protocol writes it.

use std::cell::OnceCell;

use nomi_check::diagnostic::Diagnostic;
use nomi_check::program::Program;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::position::{Lines, Range};
use crate::recover::Panic;

const ERROR: u8 = 1;
const INFORMATION: u8 = 3;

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

/// An error of the checker, in the file that `extents` are of.
pub fn of_checker(error: &Diagnostic, program: &Program, extents: &Extents) -> Value {
    let range = match error.end.is_known() {
        true => extents.lines.range(error.pos, error.end),
        false => extents.at(error.pos),
    };
    let message = helped(&error.problem.message(program), &error.hints(program));
    diagnostic(range, ERROR, CHECKER, error.problem.code(), &message)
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
