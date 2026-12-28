//! What is wrong with a file, as the protocol writes it.

use std::collections::HashMap;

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

/// The parser's errors, each over the token it is at.
pub fn of_parser(text: &str, errors: &[ParseError]) -> Vec<Value> {
    if errors.is_empty() {
        return Vec::new();
    }
    let lines = Lines::new(text);
    let ends = ends(text);
    let one = |error: &ParseError| {
        let end = ends.get(&error.pos).copied().unwrap_or(error.pos);
        let range = lines.range(error.pos, end);
        let message = helped(&error.message, &error.hints);
        diagnostic(range, ERROR, NOMI, error.code, &message)
    };
    errors.iter().map(one).collect()
}

/// Where the token that starts at each place ends.
fn ends(text: &str) -> HashMap<Pos, Pos> {
    let tokens = lex(text.as_bytes()).into_iter();
    let shown = tokens.filter(|x| {
        let is_blank = matches!(
            x.kind,
            TokenKind::Newline
                | TokenKind::Eof
                | TokenKind::BlankLine
                | TokenKind::Comment
                | TokenKind::DocComment
        );
        !is_blank && !x.text.is_empty()
    });
    shown.map(|x| (x.pos, x.finish())).collect()
}

/// An error of the checker, in the file that `lines` are of.
pub fn of_checker(error: &Diagnostic, program: &Program, lines: &Lines) -> Value {
    let end = match error.end.is_known() {
        true => error.end,
        false => error.pos,
    };
    let message = helped(&error.problem.message(program), &error.hints(program));
    let range = lines.range(error.pos, end);
    diagnostic(range, ERROR, CHECKER, error.problem.code(), &message)
}

/// That the project does not load, so nothing in it is checked.
pub fn of_project(why: &str) -> Value {
    diagnostic(Range::default(), ERROR, NOMI, "", why)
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
