//! What an editor offers to change: the fixes of a diagnostic, the changes
//! of the code in a range, and those of a file's imports.
//!
//! A fix answers a diagnostic that the client sends with the request. It is
//! for the problem that the diagnostic was published for, which is found again
//! by its place and its message (`Shown::is_of`), so a fix is made from
//! what the parser or the checker holds and never from a message. A problem
//! that carries its own edit is offered as it is (`fixes`).
//!
//! Every edit is of the text that was checked. One that writes code writes a
//! tree with the formatter, or puts pieces of the text together, and has the
//! result formatted when the text before it was (`Doc::rewritten`).

mod branches;
mod code;
mod defaults;
mod fills;
mod fixes;
mod generate;
mod imports;
mod pipes;
mod plurals;
mod translations;
mod variables;

use std::cell::OnceCell;
use std::ops::Range;
use std::path::Path;

use nomi_check::arena::FileId;
use nomi_check::diagnostic::Diagnostic;
use nomi_complete::InCatalog;
use nomi_query::names_at;
use nomi_syntax::ast::Node;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::diagnostics::Carried;
use crate::document::Document;
use crate::lowering::Lowerings;
use crate::position::{Lines, Position};
use crate::reading::{At, Reader};
use crate::view::View;
use code::Code;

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
    /// The open files of Nomi.
    pub open: &'r [&'r Document],
    /// The open manifests and catalogs.
    pub inputs: Vec<&'r Document>,
    pub lowerings: &'r Lowerings,
    /// Whether the editor takes an edit that makes a file.
    pub makes_files: bool,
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
        is_formatted: OnceCell::new(),
    };
    let shown = Shown::all(asked.context, &lines);
    let wants = |kind: &str| is_wanted(&asked.context["only"], kind);
    let mut out = Vec::new();
    if wants(QUICK_FIX) && !shown.is_empty() {
        out.extend(imports::removals(&doc, &shown));
        out.extend(imports::additions(&doc, &shown));
        out.extend(fills::fills(&doc, &shown));
        out.extend(fixes::returns(&doc, &shown));
        out.extend(fixes::carried(&doc, &shown, asked));
    }
    if wants(QUICK_FIX) {
        out.extend(translations::missing(&doc, &shown, asked));
    }
    let start = lines.pos(position(&asked.range["start"]));
    let end = lines.pos(position(&asked.range["end"]));
    if let Some(code) = Code::new(&doc, start, end) {
        if wants(QUICK_FIX) {
            out.extend(generate::functions(&code, &shown));
        }
        if !code.is_damaged() {
            type Offers = fn(&Code) -> Vec<Offer>;
            let all: [(&'static str, Offers); 6] = [
                (REWRITE, pipes::to_pipe),
                (REWRITE, pipes::from_pipe),
                (REWRITE, branches::matches),
                (REWRITE, branches::turned),
                (EXTRACT, variables::extracted),
                (INLINE, variables::inlined),
            ];
            for (kind, offers) in all.into_iter().filter(|x| wants(x.0)) {
                let offers = offers(&code).into_iter();
                out.extend(offers.filter_map(|x| doc.change(x.title, kind, x.text)));
            }
        }
    }
    if wants(REWRITE) {
        out.extend(plurals::forms(&doc, start));
        out.extend(defaults::annotation(&doc, start));
    }
    if wants(ORGANIZE) {
        out.extend(imports::organize(&doc));
    }
    if wants(FIX_ALL) {
        out.extend(imports::fix_all(&doc));
    }
    answer(out)
}

fn answer(all: Vec<Action>) -> Value {
    match all.is_empty() {
        true => Value::Null,
        false => all.into_iter().map(Action::json).collect(),
    }
}

/// A request for the actions in a manifest or a catalog, or in a source file
/// whose project does not load.
pub struct InInput<'r> {
    pub document: &'r Document,
    pub open: Vec<&'r Document>,
    pub range: &'r Value,
    pub context: &'r Value,
}

impl InInput<'_> {
    /// The `fixes` of what is shown in the file.
    pub fn carried(&self, fixes: &[Carried]) -> Option<Value> {
        let shown = Shown::all(self.context, &self.document.lines());
        let is_wanted = is_wanted(&self.context["only"], QUICK_FIX);
        is_wanted.then(|| answer(fixes::in_input(fixes, &shown, &self.open)))
    }

    /// Those of a catalog.
    pub fn in_catalog(&self, of: &InCatalog) -> Option<Value> {
        let lines = self.document.lines();
        let shown = Shown::all(self.context, &lines);
        let place = |x: &str| lines.offset(lines.pos(position(&self.range[x])));
        let range = place("start")..place("end");
        let catalog = translations::InCatalog::new(of, &self.document.uri, &lines);
        let mut out = Vec::new();
        if is_wanted(&self.context["only"], QUICK_FIX) {
            out.extend(catalog.fixes(&range, &shown));
        }
        if is_wanted(&self.context["only"], REWRITE) {
            out.extend(catalog.plurals(range.start));
        }
        Some(answer(out))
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
    fn all(context: &'r Value, lines: &Lines) -> Vec<Shown<'r>> {
        let all = context["diagnostics"].as_array().into_iter().flatten();
        all.map(|x| Shown::new(x, lines)).collect()
    }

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

/// A change to the code, which is not for a diagnostic.
pub struct Offer {
    title: String,
    /// The whole text after it.
    text: String,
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
    nodes: &'r Vec<Node>,
    lines: &'r Lines<'r>,
    /// Whether the text is what the formatter writes.
    is_formatted: OnceCell<bool>,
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

    /// The `WorkspaceEdit` that makes the document's text `text`, by the lines
    /// that differ. The text is formatted when the document was. None when
    /// nothing differs, when the document parsed and the text does not, or when
    /// a line written for a doc example is outside its comment, which a document
    /// that did not parse before would not tell.
    fn rewritten(&self, text: String) -> Option<Value> {
        let formatted = |x: &str| {
            let out = nomi_format::format(x.as_bytes()).ok()?;
            String::from_utf8(out).ok()
        };
        let was = || formatted(self.text).is_some_and(|x| x == self.text);
        let text = match self.is_formatted.get_or_init(was) {
            true => formatted(&text)?,
            false => text,
        };
        if text == self.text {
            return None;
        }
        let old: Vec<&str> = self.text.split_inclusive('\n').collect();
        let new: Vec<&str> = text.split_inclusive('\n').collect();
        let same = |x: (&&str, &&str)| x.0 == x.1;
        let above = old.iter().zip(&new).take_while(|x| same(*x)).count();
        let last = above.checked_sub(1).map(|x| old[x]);
        let (old, new) = (&old[above..], &new[above..]);
        let both = old.iter().rev().zip(new.iter().rev());
        let below = both.take_while(|x| same(*x)).count();
        let (was, is) = (&old[..old.len() - below], &new[..new.len() - below]);
        // A line that is added goes on with the one above it.
        let first = was.first().or(last.as_ref());
        if first.is_some_and(is_example) && !is.iter().all(is_example) {
            return None;
        }
        let bytes = |x: &[&str]| x.iter().map(|x| x.len()).sum::<usize>();
        let start = self.text.len() - bytes(old);
        let end = self.text.len() - bytes(&old[old.len() - below..]);
        Some(self.edits(vec![self.edit(start..end, is.concat())]))
    }

    /// The action that makes the document's text `text`.
    fn change(
        &self,
        title: impl Into<String>,
        kind: &'static str,
        text: String,
    ) -> Option<Action<'r>> {
        Some(Action {
            title: title.into(),
            kind,
            of: Vec::new(),
            is_preferred: (kind == QUICK_FIX).then_some(true),
            edit: self.rewritten(text)?,
        })
    }

    /// The text with `text` in place of the bytes at `place`.
    fn with(&self, place: Range<usize>, text: &str) -> String {
        [&self.text[..place.start], text, &self.text[place.end..]].concat()
    }

    /// Where the line that holds the byte `at` starts.
    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |x| x + 1)
    }

    /// What the line that holds the byte `at` is indented by.
    fn indent(&self, at: usize) -> &'r str {
        let line = &self.text[self.line_start(at)..];
        let rest = line.trim_start_matches([' ', '\t']);
        &line[..line.len() - rest.len()]
    }

    /// Whether something is before the byte `at` on its line.
    fn is_within_line(&self, at: usize) -> bool {
        !self.text[self.line_start(at)..at].trim().is_empty()
    }

    /// What a change writes at `pos` where the user has to say more, which
    /// checks as a value of any type. It gives a reason where `todo` alone is
    /// a name, one that is in scope or one that `binds`, the text of a
    /// signature or a pattern around it, has.
    fn placeholder(&self, pos: Pos, binds: &str) -> &'static str {
        let is_part = |x: char| !(x.is_ascii_alphanumeric() || x == '_');
        let program = &self.view.program;
        let is_bound = || {
            let mut names = names_at(program, self.file, pos).into_iter();
            names.any(|x| program.text(x.name) == "todo")
        };
        match binds.split(is_part).any(|x| x == "todo") || is_bound() {
            true => "todo \"fill in\"",
            false => "todo",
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

/// Whether a line is one of a doc example.
fn is_example(line: &&str) -> bool {
    line.trim_start().starts_with("//!")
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
