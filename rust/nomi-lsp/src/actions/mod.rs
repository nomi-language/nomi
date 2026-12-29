//! What an editor offers to change: the fixes of a diagnostic, the changes
//! of the code in a range, and those of a file's imports.
//!
//! A fix answers a diagnostic that the client sends with the request. It is
//! for the problem that the diagnostic was published for, which is found again
//! by its place and its message ([`Doc::is_shown_as`]), so a fix is made from
//! what the parser or the checker holds and never from a message. A problem
//! that carries its own edit is offered as it is ([`fixes`]).
//!
//! Every edit is of the text that was checked. One that writes code writes a
//! tree with the formatter, or puts pieces of the text together, and has the
//! result formatted when the text before it was ([`Doc::rewritten`]).

mod fixes;
mod imports;

use std::ops::Range;
use std::path::Path;

use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_syntax::ast::Node;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::document::Document;
use crate::position::{Lines, Position};
use crate::reading::{At, Reader};
use crate::view::View;

pub const QUICK_FIX: &str = "quickfix";
pub const EXTRACT: &str = "refactor.extract";
pub const INLINE: &str = "refactor.inline";
pub const REWRITE: &str = "refactor.rewrite";
pub const ORGANIZE: &str = "source.organizeImports";
pub const FIX_ALL: &str = "source.fixAll";

/// What the server says it has, so that an editor can run one by its kind when
/// it saves a file.
pub fn provider() -> Value {
    json!({"codeActionKinds": [QUICK_FIX, EXTRACT, INLINE, REWRITE, ORGANIZE, FIX_ALL]})
}

/// What a request comes with, besides its document.
pub struct Asked<'r> {
    pub reader: &'r Reader,
    pub open: &'r [&'r Document],
    pub folder: Option<&'r Path>,
    pub range: &'r Value,
    /// `context`: the diagnostics there, and the kinds that are wanted.
    pub context: &'r Value,
}

/// The answer to `textDocument/codeAction` of `document`.
pub fn actions(at: &At, document: &Document, asked: &Asked) -> Value {
    let lines = document.lines();
    let doc = Doc {
        at,
        view: &at.view,
        file: at.file,
        uri: &document.uri,
        path: &document.path,
        text: &document.text,
        nodes: &at.view.sources[at.file].tree,
        lines: &lines,
    };
    let diagnostics = asked.context["diagnostics"].as_array();
    let shown: Vec<Shown> = { diagnostics.into_iter().flatten() }
        .map(|x| Shown::new(x, &lines))
        .collect();
    let wants = |kind: &str| is_wanted(&asked.context["only"], kind);
    let mut out = Vec::new();
    if wants(QUICK_FIX) && !shown.is_empty() {
        out.extend(imports::removals(&doc, &shown));
        out.extend(imports::additions(&doc, &shown));
        out.extend(fixes::carried(&doc, &shown, asked));
    }
    if wants(ORGANIZE) {
        out.extend(imports::organize(&doc));
    }
    if wants(FIX_ALL) {
        out.extend(imports::fix_all(&doc));
    }
    match out.is_empty() {
        true => Value::Null,
        false => out.into_iter().map(Action::json).collect(),
    }
}

/// Whether a request that wants the kinds `only` wants `kind`. A kind stands
/// for those below it too, as `refactor` for `refactor.inline`.
fn is_wanted(only: &Value, kind: &str) -> bool {
    let only = only.as_array().map_or(&[][..], |x| x);
    let is_it = |x: &str| {
        let below = kind.strip_prefix(x);
        x.is_empty() || below.is_some_and(|x| x.is_empty() || x.starts_with('.'))
    };
    only.is_empty() || only.iter().filter_map(Value::as_str).any(is_it)
}

/// A diagnostic that the client sent.
pub struct Shown<'r> {
    json: &'r Value,
    start: Pos,
    end: Pos,
    /// The message without its hints and notes.
    headline: &'r str,
    /// None when the client left it out.
    code: Option<&'r str>,
}

impl<'r> Shown<'r> {
    fn new(json: &'r Value, lines: &Lines) -> Shown<'r> {
        let message = json["message"].as_str().unwrap_or_default();
        let place = |x: &str| lines.pos(position(&json["range"][x]));
        Shown {
            json,
            start: place("start"),
            end: place("end"),
            headline: message.split('\n').next().unwrap_or_default(),
            code: json["code"].as_str().filter(|x| !x.is_empty()),
        }
    }

    fn covers(&self, pos: Pos) -> bool {
        pos == self.start || self.start <= pos && pos < self.end
    }

    /// Whether this is what a problem at `pos` with `message` was published
    /// as.
    fn is_of(&self, pos: Pos, message: &str) -> bool {
        self.covers(pos) && self.headline == message
    }
}

pub fn position(json: &Value) -> Position {
    let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
    Position {
        line: number(&json["line"]),
        character: number(&json["character"]),
    }
}

/// What the editor lists, with the edits that it makes.
pub struct Action<'r> {
    title: String,
    kind: &'static str,
    /// The diagnostics that it is for.
    of: Vec<&'r Value>,
    /// Whether an editor may apply it unasked, as the one likely wanted. None
    /// for one that is no fix.
    is_preferred: Option<bool>,
    /// A `WorkspaceEdit`.
    edit: Value,
}

impl Action<'_> {
    fn json(self) -> Value {
        let mut out = json!({"title": self.title, "kind": self.kind, "edit": self.edit});
        if !self.of.is_empty() {
            out["diagnostics"] = self.of.into_iter().cloned().collect();
        }
        if let Some(is) = self.is_preferred {
            out["isPreferred"] = is.into();
        }
        out
    }
}

/// The document that a request is of, with its program.
pub struct Doc<'r> {
    at: &'r At,
    view: &'r View,
    file: FileId,
    uri: &'r str,
    path: &'r Path,
    text: &'r str,
    nodes: &'r [Node],
    lines: &'r Lines<'r>,
}

impl<'r> Doc<'r> {
    /// What the checker says of the document.
    fn problems(&self) -> impl Iterator<Item = &'r Diagnostic> {
        let program = &self.view.program;
        let all = program.diagnostics.iter().chain(&program.warnings);
        let file = self.file;
        all.filter(move |x| x.file == file && x.catalog.is_none())
    }

    /// The text edit that writes `text` over the bytes at `place`.
    fn edit(&self, place: Range<usize>, text: impl Into<String>) -> Value {
        let (start, end) = (self.lines.at(place.start), self.lines.at(place.end));
        json!({"range": self.lines.range(start, end).json(), "newText": text.into()})
    }

    /// The `WorkspaceEdit` that makes `edits` in the document.
    fn edits(&self, edits: Vec<Value>) -> Value {
        json!({"changes": {self.uri: edits}})
    }

    fn fix(&self, title: impl Into<String>, of: &Shown<'r>, edits: Vec<Value>) -> Action<'r> {
        Action {
            title: title.into(),
            kind: QUICK_FIX,
            of: vec![of.json],
            is_preferred: Some(true),
            edit: self.edits(edits),
        }
    }

    /// The bytes of the lines that `place` is on, with the last one's line
    /// feed.
    fn whole_lines(&self, place: Range<usize>) -> Range<usize> {
        let start = self.text[..place.start].rfind('\n').map_or(0, |x| x + 1);
        let last = place.end.saturating_sub(1).max(place.start);
        let end = self.text[last..].find('\n');
        start..end.map_or(self.text.len(), |x| last + x + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_stands_for_those_below_it() {
        for (only, kind, is) in [
            (json!(null), QUICK_FIX, true),
            (json!([]), QUICK_FIX, true),
            (json!([""]), QUICK_FIX, true),
            (json!(["source"]), ORGANIZE, true),
            (json!(["source.fixAll"]), ORGANIZE, false),
            (json!(["refactor.ex"]), EXTRACT, false),
            (json!(["quickfix", "refactor.inline"]), INLINE, true),
        ] {
            assert_eq!(is_wanted(&only, kind), is, "{only} {kind}");
        }
    }
}
