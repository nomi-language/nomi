//! What is wrong with a file, as the protocol writes it.

use std::cell::OnceCell;
use std::fs;
use std::path::Path;

use nomi_check::arena::FileId;
use nomi_check::aside::Aside;
use nomi_check::diagnostic::{Diagnostic, Fix, Problem, Severity};
use nomi_check::lack::Lack;
use nomi_check::render::{Place, Report};
use nomi_check::rules::leftovers::{leftovers, Leftover};
use nomi_check::rules::onces::Cyclic;
use nomi_check::rules::unused::Unused;
use nomi_project::files::slashed;
use nomi_syntax::diagnostic::ParseError;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use nomi_text::quote::quote;
use serde_json::{json, Value};

use crate::position::{Lines, Range};
use crate::recover::Panic;
use crate::uri;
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

/// The fix of something that is shown at `pos` with `message`, without its
/// hints. A code action finds it by those two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried {
    pub pos: Pos,
    pub message: String,
    pub fix: Fix,
}

/// What is shown in a file, and the fixes of it that no check holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    pub shown: Vec<Value>,
    pub fixes: Vec<Carried>,
}

impl Findings {
    pub fn of(shown: Vec<Value>) -> Findings {
        let fixes = Vec::new();
        Findings { shown, fixes }
    }

    pub fn add(&mut self, other: Findings) {
        self.shown.extend(other.shown);
        self.fixes.extend(other.fixes);
    }

    /// Leaves each thing that several programs say of a file once, and has them
    /// by their places.
    pub fn sort(&mut self) {
        let mut said = Vec::new();
        self.shown.retain(|x| {
            let of = (x["message"].clone(), x["range"].clone());
            let is_new = !said.contains(&of);
            said.push(of);
            is_new
        });
        let place = |x: &Value| {
            let start = &x["range"]["start"];
            (start["line"].as_u64(), start["character"].as_u64())
        };
        self.shown.sort_by_key(place);
    }
}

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

fn end_of(start: Pos, end: Pos) -> Pos {
    match end.is_known() {
        true => end,
        false => start,
    }
}

/// Another place that an error names, from `start` to `end` when that is known.
fn beside(uri: String, text: &str, (start, end): (Pos, Pos), what: &str) -> Value {
    let range = Lines::new(text).range(start, end_of(start, end)).json();
    json!({"location": {"uri": uri, "range": range}, "message": what})
}

impl Shown<'_> {
    /// What is wrong with `file`, or with `catalog`, one of its package
    /// ([`nomi_check::diagnostic::Diagnostic::catalog`]). What the
    /// parser says comes first, and a warning of each `dbg` and `todo` last,
    /// after what its manifest says of it.
    pub fn of(&self, file: FileId, catalog: Option<&str>) -> Vec<Value> {
        let mut out = self.problems(file, catalog);
        if catalog.is_none() {
            let misplaced = self.view.misplaced(file).map(|(pos, message)| {
                let range = Extents::new(self.view.text(file)).at(pos);
                diagnostic(range, ERROR, CHECKER, "", &message)
            });
            out.extend(misplaced);
            out.extend(self.leftovers(file));
        }
        out
    }

    fn leftovers(&self, file: FileId) -> Vec<Value> {
        let found = leftovers(&self.view.sources, &self.view.program, file);
        if found.is_empty() {
            return Vec::new();
        }
        let lines = Lines::new(&self.view.sources[file].text);
        let one = |(pos, of): (Pos, Leftover)| {
            let (keyword, source, code, message) = match of {
                Leftover::Dbg(_) => (
                    "dbg",
                    "nomi-dbg",
                    "debug-expression",
                    "`dbg` is debug-only code; remove it before production".to_string(),
                ),
                Leftover::Todo(reason) => (
                    "todo",
                    "nomi-todo",
                    "todo-expression",
                    match reason {
                        Some(x) => format!("todo {}", quote(x.as_bytes())),
                        None => "`todo`: code not written yet; `nomi build` refuses it".to_string(),
                    },
                ),
            };
            let range = lines.range(pos, pos.right(keyword.len()));
            diagnostic(range, WARNING, source, code, &message)
        };
        let (dbgs, todos): (Vec<_>, Vec<_>) =
            { found.into_iter() }.partition(|x| matches!(x.1, Leftover::Dbg(_)));
        dbgs.into_iter().chain(todos).map(one).collect()
    }

    fn problems(&self, file: FileId, catalog: Option<&str>) -> Vec<Value> {
        let (sources, program) = (&self.view.sources, &self.view.program);
        let source = &sources[file];
        let mut out = match catalog {
            None if !source.errors.is_empty() => of_parser(&source.text, &source.errors),
            _ => Vec::new(),
        };
        let all = program.diagnostics.iter();
        let all = all.chain(&program.warnings);
        let mut its = all
            .filter(|x| x.file == file && x.catalog.as_deref() == catalog)
            .peekable();
        if its.peek().is_none() {
            return out;
        }
        let text = match catalog {
            None => &source.text,
            Some(catalog) => sources.catalog_at(file, catalog).unwrap_or_default(),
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
                let text = &sources[beside.file].text;
                related.push(self::beside(uri, text, (beside.pos, beside.end), &what));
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
/// first token of the file. `x` is the error in a manifest that says why.
pub fn of_project(text: &str, why: &str, x: Option<&Report>, takes_related: bool) -> Findings {
    let extents = Extents::new(text);
    let first = extents.tokens().first();
    let range = first.map_or(Range::default(), |x| extents.lines.range(x.0, x.1));
    let pos = first.map_or(Pos::new(1, 1), |x| x.0);
    let here = x.map(|x| Place {
        path: x.path.clone(),
        pos: x.pos,
        end: x.end,
        message: "the build stops here".to_string(),
    });
    let places: Vec<&Place> = here
        .iter()
        .chain(x.iter().flat_map(|x| &x.related))
        .collect();
    let shown = placed(
        (range, ERROR, "manifest"),
        why.to_string(),
        &places,
        takes_related,
    );
    Findings {
        shown: vec![shown],
        fixes: Vec::from_iter(x.and_then(|x| carried(x, pos, why))),
    }
}

/// That this server failed at a file.
pub fn of_panic(why: &Panic) -> Value {
    let code = "internal-language-server-error";
    diagnostic(Range::default(), ERROR, NOMI, code, &why.to_string())
}

/// That the compiler failed to lower the program that starts in a file, which
/// a run of it says too.
pub fn of_compiler_panic(why: &Panic) -> Value {
    let code = "internal-compiler-error";
    diagnostic(Range::default(), ERROR, NOMI, code, &why.of("compiler"))
}

/// What the lowering of the program that starts in `file` says there. An error
/// in another file is where this one leads to it, or at the top. The other
/// places that one names are beside it for every editor.
pub fn of_lowering(view: &View, file: FileId, reports: &[Report]) -> Findings {
    let lines = Lines::new(view.text(file));
    let range = |x: &Place| lines.range(x.pos, end_of(x.pos, x.end));
    let own = slashed(&view.path(file).unwrap_or_default());
    let mut out = Findings::default();
    for x in reports {
        let severity = number(x.severity);
        let code = match x.code {
            "" => "not-supported-yet",
            code => code,
        };
        let message = helped(&x.message, &x.hints);
        let related = x.related.clone();
        let site = Place {
            path: x.path.clone(),
            pos: x.pos,
            end: x.end,
            message: x.message.clone(),
        };
        let is_at = |x: &&Place| x.path == own;
        let mut add = |at: Option<&Place>, message: String, related: &[Place]| {
            let range = at.map_or(Range::default(), range);
            let one = |of: &Place| {
                let path = Path::new(&of.path);
                // A manifest is no file of the program.
                let text = match view.file(path) {
                    Some(file) => view.text(file).to_string(),
                    None => fs::read_to_string(path).unwrap_or_default(),
                };
                beside(uri::of(path), &text, (of.pos, of.end), &of.message)
            };
            let all: Vec<Value> = related.iter().map(one).collect();
            let mut one = diagnostic(range, severity, NOMI, code, &message);
            if !all.is_empty() {
                one["relatedInformation"] = all.into();
            }
            out.shown.push(one);
            out.fixes.extend(x.fix.clone().map(|mut fix| {
                if x.path != own {
                    fix.path.get_or_insert_with(|| x.path.clone());
                }
                Carried {
                    pos: at.map_or(Pos::new(1, 1), |x| x.pos),
                    message: message.split('\n').next().unwrap_or_default().to_string(),
                    fix,
                }
            }));
        };
        if x.path == own {
            add(Some(&site), message, &related);
        } else if !x.pos.is_known() {
            add(None, message, &related);
        } else if related.iter().any(|x| is_at(&x)) {
            for of in related.iter().filter(is_at) {
                let message = format!("{}\n{message}", of.message);
                add(Some(of), message, std::slice::from_ref(&site));
            }
        } else {
            let name = x.path.rsplit('/').next().unwrap_or_default();
            let Pos { line, col } = x.pos;
            let message = format!("in {name}:{line}:{col}: {message}");
            let all = [vec![site], related].concat();
            add(None, message, &all);
        }
    }
    out
}

fn number(severity: Severity) -> u8 {
    match severity {
        Severity::Error => ERROR,
        Severity::Warning => WARNING,
        Severity::Hint => HINT,
    }
}

/// An error in `text`, a manifest, over what its line `line` holds. One that is
/// at no line is over the first word, as the report of a program that it stops
/// is, so that what both say is shown once.
pub fn at_line(text: &str, line: Option<u32>, message: &str) -> Value {
    let (start, end) = match line {
        Some(line) => {
            let held = text.split('\n').nth((line as usize).saturating_sub(1));
            let held = held.unwrap_or_default().trim_end_matches([' ', '\t', '\r']);
            let start = held.len() - held.trim_start_matches([' ', '\t']).len();
            let at = |col: usize| Pos::new(line, col as u32 + 1);
            (at(start), at(held.len().max(start)))
        }
        None => {
            let x = Report::new("", text, Pos::new(1, 1), String::new());
            (x.pos, end_of(x.pos, x.end))
        }
    };
    let range = Lines::new(text).range(start, end);
    diagnostic(range, ERROR, NOMI, "", message)
}

/// What the lowering of a program says of `text`, a manifest.
pub fn in_manifest(text: &str, x: &Report) -> Findings {
    let line = Some(x.pos.line).filter(|x| *x > 0);
    let mut shown = at_line(text, line, &helped(&x.message, &x.hints));
    if !x.code.is_empty() {
        shown["code"] = json!(x.code);
    }
    let fix = x.fix.clone().map(|fix| {
        let held = text
            .split('\n')
            .nth((x.pos.line as usize).saturating_sub(1));
        let held = held.unwrap_or_default();
        let start = held.len() - held.trim_start_matches([' ', '\t']).len();
        Carried {
            pos: Pos::new(x.pos.line.max(1), start as u32 + 1),
            message: x.message.clone(),
            fix,
        }
    });
    Findings {
        shown: vec![shown],
        fixes: Vec::from_iter(fix),
    }
}

/// Why a project does not load, `x`, in the manifest that says it, whose text
/// is `text`.
pub fn of_unread(text: &str, x: &Report, takes_related: bool) -> Findings {
    let range = Lines::new(text).range(x.pos, end_of(x.pos, x.end));
    let message = helped(&x.message, &x.hints);
    let places: Vec<&Place> = x.related.iter().collect();
    let of = (range, number(x.severity), x.code);
    Findings {
        shown: vec![placed(of, message, &places, takes_related)],
        fixes: Vec::from_iter(carried(x, x.pos, &x.message)),
    }
}

/// The fix of `x`, which is shown at `pos` with `message`.
fn carried(x: &Report, pos: Pos, message: &str) -> Option<Carried> {
    x.fix.clone().map(|fix| Carried {
        pos,
        message: message.split('\n').next().unwrap_or_default().to_string(),
        fix,
    })
}

/// An error of the checker's with the places of other files that it names.
fn placed(
    (range, severity, code): (Range, u8, &str),
    mut message: String,
    places: &[&Place],
    takes_related: bool,
) -> Value {
    let mut related = Vec::new();
    for of in places {
        let path = Path::new(&of.path);
        if takes_related {
            let text = fs::read_to_string(path).unwrap_or_default();
            related.push(beside(uri::of(path), &text, (of.pos, of.end), &of.message));
        } else {
            let name = of.path.rsplit('/').next().unwrap_or_default();
            let Pos { line, col } = of.pos;
            message += &format!("\nnote: {} ({name}:{line}:{col})", of.message);
        }
    }
    let mut out = diagnostic(range, severity, CHECKER, code, &message);
    if !related.is_empty() {
        out["relatedInformation"] = related.into();
    }
    out
}

/// A part of a text that nothing needs, which an editor draws faded.
pub fn unneeded(range: Range, message: &str) -> Value {
    let mut out = diagnostic(range, HINT, NOMI, "", message);
    out["tags"] = json!([UNNECESSARY]);
    out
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
