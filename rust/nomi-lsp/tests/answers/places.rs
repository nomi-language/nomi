//! The questions about a place, whose answers come from the checked program.

use nomi_lsp::uri;
use nomi_project::files::slashed;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

use crate::{Client, Failed, Names};

/// The kinds, each with its method.
pub const PLACES: [(&str, &str); 13] = [
    ("hover", "textDocument/hover"),
    ("signature", "textDocument/signatureHelp"),
    ("definition", "textDocument/definition"),
    ("type_definition", "textDocument/typeDefinition"),
    ("implementation", "textDocument/implementation"),
    ("references", "textDocument/references"),
    ("highlight", "textDocument/documentHighlight"),
    ("prepare_rename", "textDocument/prepareRename"),
    ("rename", "textDocument/rename"),
    ("calls", "textDocument/prepareCallHierarchy"),
    ("incoming_calls", "callHierarchy/incomingCalls"),
    ("outgoing_calls", "callHierarchy/outgoingCalls"),
    ("file_rename", "workspace/willRenameFiles"),
];

/// What the server answers to a `row` of one kind.
pub fn own(
    client: &mut Client,
    (kind, method): (&str, &str),
    row: &Value,
) -> Result<Value, Failed> {
    let asked = client.names.params(kind, row);
    let (path, params) = asked.ok_or_else(|| format!("{kind}: no place in {row}"))?;
    Ok(sorted(match client.asked(method, params)? {
        Ok(answer) => client.names.places(kind, &path, &answer),
        Err(error) => json!({"error": error["message"]}),
    }))
}

/// An answer whose places are in the order of their text. A client reads
/// nothing in the order that a server gives them.
fn sorted(mut answer: Value) -> Value {
    if let Some(places) = answer.as_array_mut() {
        places.sort_by_key(Value::to_string);
    }
    answer
}

impl Names {
    /// What a request of `kind` sends for `row`, and the document that the
    /// places of its answer are written from. None for a row about a manifest,
    /// which is no document of these requests.
    fn params(&self, kind: &str, row: &Value) -> Option<(String, Value)> {
        let uri = |path: &str| uri::of(&self.path(path));
        if kind == "file_rename" {
            let files = row["files"].as_array().into_iter().flatten();
            let name = |x: &Value| uri(x.as_str().unwrap_or_default());
            let files = files.map(|x| json!({"oldUri": name(&x[0]), "newUri": name(&x[1])}));
            let files: Value = files.collect();
            return Some((self.document.clone(), json!({"files": files})));
        }
        if matches!(kind, "incoming_calls" | "outgoing_calls") {
            let (start, _) = row["at"].as_str()?.rsplit_once('-')?;
            let (file, start) = self.place_of(start);
            let start = self.position(&file, &start)?;
            let item = json!({"uri": uri(&file), "selectionRange": {"start": start}});
            return Some((file, json!({"item": item})));
        }
        let (path, place) = self.asked(row);
        let params = json!({
            "textDocument": {"uri": uri(&path)},
            "position": self.position(&path, place)?,
            "context": {"includeDeclaration": row["declaration"]},
            "newName": row["to"],
        });
        Some((path, params))
    }

    /// An item of a hierarchy as a case has it.
    fn item(&self, x: &Value) -> Value {
        let file = self.file(x["uri"].as_str().unwrap_or_default());
        let place = json!({"uri": x["uri"], "range": x["selectionRange"]});
        let text = self.text(&file);
        let range = |x: &Value| text.written(x);
        let mut out = json!({
            "name": x["name"],
            "kind": x["kind"],
            "at": self.place(&self.document, &place),
            "range": range(&x["range"]),
        });
        if let Some(detail) = x["detail"].as_str() {
            out["detail"] = detail.into();
        }
        out
    }

    /// A call as a case has it. Its ranges are in the caller's file,
    /// which is that of the asked item for what it calls.
    fn call(&self, path: &str, x: &Value) -> Value {
        let (end, file) = match x.get("from") {
            Some(from) => (from, self.file(from["uri"].as_str().unwrap_or_default())),
            None => (&x["to"], path.to_string()),
        };
        let text = self.text(&file);
        let ranges = x["fromRanges"].as_array().into_iter().flatten();
        let ranges = ranges.map(|x| text.written(x));
        let mut out = self.item(end);
        out["calls"] = ranges.collect();
        out
    }

    /// The document and the place that a row asks about.
    pub fn asked<'r>(&self, row: &'r Value) -> (String, &'r str) {
        let at = row["at"].as_str().unwrap_or_default();
        match at.rmatch_indices(':').nth(1) {
            Some((colon, _)) => (at[..colon].to_string(), &at[colon + 1..]),
            None => (self.document.clone(), at),
        }
    }

    /// The position of `12:8` in the document at `path`.
    pub fn position(&self, path: &str, at: &str) -> Option<Value> {
        let (line, col) = at.split_once(':')?;
        let pos = Pos::new(line.parse().ok()?, col.parse().ok()?);
        let at = self.text(path).position(pos);
        Some(json!({"line": at.line, "character": at.character}))
    }

    /// An answer of one of [`PLACES`] about the document at `path`.
    fn places(&self, kind: &str, path: &str, answer: &Value) -> Value {
        if kind == "hover" {
            return self.hovered(path, answer);
        }
        if kind == "signature" {
            return helped(answer);
        }
        if kind == "prepare_rename" {
            if answer.is_null() {
                return Value::Null;
            }
            let range = self.text(path).written(&answer["range"]);
            return json!({"range": range, "name": answer["placeholder"]});
        }
        if matches!(kind, "rename" | "file_rename") {
            let files = answer["changes"].as_object().into_iter().flatten();
            let edits = files.flat_map(|(uri, edits)| {
                let edits = edits.as_array().into_iter().flatten();
                edits.map(move |x| {
                    let at = json!({"uri": uri, "range": x["range"]});
                    json!([self.place(&self.document, &at), x["newText"]])
                })
            });
            return edits.collect();
        }
        let items = answer.as_array().into_iter().flatten();
        let one = |x: &Value| match kind {
            "highlight" => {
                let text = self.text(path);
                let mark = if x["kind"] == json!(3) { "=" } else { "" };
                Value::from(text.written(&x["range"]) + mark)
            }
            "calls" => self.item(x),
            "incoming_calls" | "outgoing_calls" => self.call(path, x),
            _ => self.place(&self.document, x).into(),
        };
        items.map(one).collect()
    }

    /// A hover as a case has it.
    fn hovered(&self, path: &str, answer: &Value) -> Value {
        if answer.is_null() {
            return Value::Null;
        }
        let text = answer["contents"]["value"].as_str().unwrap_or_default();
        let root = slashed(&self.root);
        let text = text.replace(&format!("{root}/"), "").replace(&root, ".");
        let repository = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let text = text.replace(&nomi_project::clean_path(repository), "<root>");
        // The export leaves out the way that a program reaches an effect.
        let lines = text.split_inclusive('\n');
        let text: String = lines
            .filter(|x| !x.starts_with("    reached from "))
            .collect();
        json!({"range": self.text(path).written(&answer["range"]), "text": text})
    }
}

/// The help for a call as a case has it.
fn helped(answer: &Value) -> Value {
    if answer.is_null() {
        return Value::Null;
    }
    let signatures = answer["signatures"].as_array().into_iter().flatten();
    let signatures = signatures.map(|x| {
        let parameters = x["parameters"].as_array().into_iter().flatten();
        let parameters: Value = parameters.map(|x| x["label"].clone()).collect();
        let mut out = json!({"label": x["label"], "parameters": parameters});
        if let Some(doc) = x["documentation"]["value"].as_str() {
            out["doc"] = doc.into();
        }
        out
    });
    json!({
        "signatures": signatures.collect::<Value>(),
        "active": answer["activeSignature"],
        "parameter": answer["activeParameter"],
    })
}
