//! What an editor draws over a whole document or a part of one: the color of
//! each name, the inlay hints, and the values beside the code of a paused
//! program.

use nomi_lsp::uri;
use serde_json::{json, Value};

use crate::{Client, Failed, Names, Text};

/// The kinds, each with its method.
pub const DRAWN: [(&str, &str); 3] = [
    ("tokens", "textDocument/semanticTokens/full"),
    ("hints", "textDocument/inlayHint"),
    ("inline_values", "textDocument/inlineValue"),
];

/// What the server answers to a `row` of one kind, and the document that it is
/// about.
pub fn own(
    client: &mut Client,
    (kind, method): (&str, &str),
    row: &Value,
) -> Result<(String, Vec<Value>), Failed> {
    let names = &client.names;
    let asked = row["at"].as_str().unwrap_or(&names.document);
    // A place is a range, `2:1-2:1`, after the file when that is another.
    let (path, stopped) = match asked.rsplit_once('-') {
        Some((start, _)) if kind == "inline_values" => names.place_of(start),
        _ => (asked.to_string(), String::new()),
    };
    let text = names.text(&path);
    let mut params = json!({"textDocument": {"uri": uri::of(&names.path(&path))}});
    if let Some(range) = row["range"].as_str() {
        params["range"] = names.range(&path, range).ok_or("no range in a row")?;
    }
    if kind == "inline_values" {
        let start = names.position(&path, &stopped).ok_or("no place in a row")?;
        let stopped = json!({"start": start, "end": start});
        params["context"] = json!({"frameId": 1, "stoppedLocation": stopped});
    }
    let answer = client.ask(method, params)?;
    Ok((path, written(kind, &text, &answer)))
}

/// The items of an answer as the export writes them.
fn written(kind: &str, text: &Text, answer: &Value) -> Vec<Value> {
    match kind {
        "tokens" => tokens(text, answer),
        "hints" => hints(text, answer),
        _ => {
            let one = |x: &Value| {
                let line = x["range"]["start"]["line"].as_u64().unwrap_or_default() + 1;
                json!([line.to_string(), x["variableName"]])
            };
            answer.as_array().into_iter().flatten().map(one).collect()
        }
    }
}

/// Each token as its range, its type and its modifiers.
fn tokens(text: &Text, answer: &Value) -> Vec<Value> {
    let legend = nomi_lsp::tokens::provider()["legend"].take();
    let data = answer["data"].as_array().into_iter().flatten();
    let data: Vec<u64> = data.filter_map(Value::as_u64).collect();
    let (mut line, mut start) = (0, 0);
    let mut out = Vec::new();
    for token in data.as_chunks::<5>().0 {
        if token[0] > 0 {
            start = 0;
        }
        (line, start) = (line + token[0], start + token[1]);
        let place = |character: u64| json!({"line": line, "character": character});
        let range = json!({"start": place(start), "end": place(start + token[2])});
        let mut item = vec![
            Value::from(text.written(&range)),
            legend["tokenTypes"][token[3] as usize].clone(),
        ];
        let modifiers = legend["tokenModifiers"].as_array().into_iter().flatten();
        let has = |x: &(usize, &Value)| token[4] & (1 << x.0) != 0;
        item.extend(modifiers.enumerate().filter(has).map(|x| x.1.clone()));
        out.push(Value::Array(item));
    }
    out
}

/// Each hint as the export has it, which leaves out what is not so.
fn hints(text: &Text, answer: &Value) -> Vec<Value> {
    let one = |x: &Value| {
        let range = json!({"start": x["position"], "end": x["position"]});
        let at = text.written(&range);
        let at = at.split('-').next().unwrap_or_default();
        let mut out = json!({"at": at, "label": x["label"], "kind": x["kind"]});
        for (from, to) in [
            ("tooltip", "tooltip"),
            ("paddingLeft", "left"),
            ("paddingRight", "right"),
        ] {
            if !x[from].is_null() {
                out[to] = x[from].clone();
            }
        }
        out
    };
    answer.as_array().into_iter().flatten().map(one).collect()
}

impl Names {
    /// The file and the place of `main.nomi:12:8` or of `12:8`.
    pub fn place_of(&self, at: &str) -> (String, String) {
        match at.rmatch_indices(':').nth(1) {
            Some((colon, _)) => (at[..colon].to_string(), at[colon + 1..].to_string()),
            None => (self.document.clone(), at.to_string()),
        }
    }

    /// The range that `12:8-12:13` is in the document at `path`.
    pub fn range(&self, path: &str, range: &str) -> Option<Value> {
        let (start, end) = range.split_once('-')?;
        let (start, end) = (self.position(path, start)?, self.position(path, end)?);
        Some(json!({"start": start, "end": end}))
    }
}
