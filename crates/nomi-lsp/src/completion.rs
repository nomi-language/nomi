//! What an editor offers while a text is typed.

use std::sync::{Mutex, PoisonError};

use nomi_complete::{complete, Asked, Completion, Indent, Item, ItemKind, Outside};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::document::Document;
use crate::import_edit::import_edit;
use crate::position::{Lines, Position};
use crate::reading::At;

/// The characters that ask for a completion when they are typed. The last two
/// are a catalog's.
pub const TRIGGERS: [&str; 10] = [".", ">", "{", "}", "\"", "`", ":", ",", "$", "["];

/// The completions of one client.
#[derive(Default)]
pub struct Completions {
    snippets: bool,
    /// The number of the last list, and the documentation that its items have.
    /// A list does not carry it: an editor asks for that of the item it shows.
    last: Mutex<(u64, Vec<String>)>,
}

impl Completions {
    /// Those of a client that can do what `capabilities` says.
    pub fn new(capabilities: &Value) -> Completions {
        let item = &capabilities["textDocument"]["completion"]["completionItem"];
        Completions {
            snippets: item["snippetSupport"] == json!(true),
            last: Mutex::default(),
        }
    }

    /// The answer to `textDocument/completion` in `document`, whose program is
    /// that of `at`, and may be of an earlier text.
    pub fn at(
        &self,
        at: &At,
        document: &Document,
        packages: &[String],
        outside: &[Outside],
        params: &Value,
    ) -> Value {
        let context = &params["context"];
        let is_typed = context["triggerKind"] == json!(2);
        let trigger = context["triggerCharacter"].as_str().filter(|_| is_typed);
        let found = complete(&Asked {
            program: &at.view.program,
            sources: &at.view.sources,
            file: at.file,
            text: &document.text,
            pos: place_of(document, &params["position"]),
            trigger: trigger.unwrap_or_default(),
            snippets: self.snippets,
            packages,
            outside,
        });
        found.map_or(Value::Null, |x| self.list(x, document))
    }

    /// `found` as the protocol has it.
    pub fn list(&self, found: Completion, document: &Document) -> Value {
        let lines = document.lines();
        let mut docs = Vec::new();
        let list = {
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            last.0 += 1;
            last.1.clear();
            last.0
        };
        let items = found.items.into_iter().enumerate();
        let items: Vec<Value> = items
            .map(|(i, x)| {
                let doc = x.doc.clone();
                let mut item = written(x, i, document, &lines);
                if !doc.is_empty() {
                    item["data"] = json!({"gen": list, "id": docs.len()});
                    docs.push(doc);
                }
                item
            })
            .collect();
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.0 == list {
            last.1 = docs;
        }
        json!({"isIncomplete": found.is_incomplete, "items": items})
    }

    /// The answer to `completionItem/resolve`: the item, with its
    /// documentation when it is of the last list.
    pub fn resolve(&self, item: &Value) -> Value {
        let mut out = item.clone();
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let id = item["data"]["id"].as_u64().map(|x| x as usize);
        let is_last = item["data"]["gen"] == json!(last.0);
        if let Some(doc) = id.filter(|_| is_last).and_then(|x| last.1.get(x)) {
            out["documentation"] = json!({"kind": "markdown", "value": doc});
        }
        out
    }
}

/// The place of `position`, of a request, in `document`.
pub fn place_of(document: &Document, position: &Value) -> Pos {
    let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
    document.lines().pos(Position {
        line: number(&position["line"]),
        character: number(&position["character"]),
    })
}

/// The item `n` of a list as the protocol has it.
fn written(item: Item, n: usize, document: &Document, lines: &Lines) -> Value {
    let mut out = json!({
        "label": item.label,
        "kind": kind(item.kind),
        // Editors sort by the label when there is nothing else.
        "sortText": format!("{n:04}"),
    });
    let mut detail = item.detail;
    if let Some(import) = &item.import {
        let nodes = &document.parsed().nodes;
        if let Some(edit) = import_edit(&document.text, lines, nodes, import) {
            out["additionalTextEdits"] = json!([edit]);
            if !detail.starts_with("import ") {
                detail = format!("{detail} (import {})", import.text());
                detail = detail.trim_start().to_string();
            }
        }
    }
    if !detail.is_empty() {
        out["detail"] = detail.into();
    }
    match item.indent {
        Indent::Default => {}
        Indent::AsIs => out["insertTextMode"] = json!(1),
        Indent::Adjust => out["insertTextMode"] = json!(2),
    }
    let range = lines.range(
        place(&document.text, item.start),
        place(&document.text, item.end),
    );
    out["textEdit"] = json!({"range": range.json(), "newText": item.text});
    if item.is_snippet {
        out["insertTextFormat"] = json!(2);
    }
    if let Some(filter) = item.filter {
        out["filterText"] = filter.into();
    }
    out
}

/// The place of the byte `offset` of `text`.
fn place(text: &str, offset: usize) -> Pos {
    let before = &text.as_bytes()[..offset];
    let line = before.iter().filter(|x| **x == b'\n').count();
    let start = before
        .iter()
        .rposition(|x| *x == b'\n')
        .map_or(0, |x| x + 1);
    Pos::new(line as u32 + 1, (offset - start) as u32 + 1)
}

/// The protocol's number for a kind.
fn kind(of: ItemKind) -> u8 {
    match of {
        ItemKind::Text => 1,
        ItemKind::Method => 2,
        ItemKind::Function => 3,
        ItemKind::Field => 5,
        ItemKind::Variable => 6,
        ItemKind::Class => 7,
        ItemKind::Interface => 8,
        ItemKind::Module => 9,
        ItemKind::Property => 10,
        ItemKind::Value => 12,
        ItemKind::Enum => 13,
        ItemKind::Keyword => 14,
        ItemKind::Snippet => 15,
        ItemKind::File => 17,
        ItemKind::Folder => 19,
        ItemKind::EnumMember => 20,
        ItemKind::Constant => 21,
        ItemKind::Struct => 22,
    }
}
