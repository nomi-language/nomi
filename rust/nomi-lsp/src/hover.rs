//! What an editor shows over a place, and beside a call that is being written.

use nomi_hover::help::help_at;
use nomi_hover::hover_at;
use serde_json::{json, Value};

use crate::reading::At;
use crate::view::Written;

fn place(at: &At) -> nomi_hover::At<'_> {
    nomi_hover::At {
        program: &at.view.program,
        sources: &at.view.sources,
        file: at.file,
        pos: at.pos,
    }
}

/// The answer to `textDocument/hover`.
pub fn hover(at: &At) -> Value {
    let Some(found) = hover_at(place(at)) else {
        return Value::Null;
    };
    let mut written = Written::new(&at.view);
    let range = written.lines(at.file).range(found.start, found.end);
    json!({
        "contents": {"kind": "markdown", "value": found.markdown},
        "range": range.json(),
    })
}

/// The answer to `textDocument/signatureHelp`.
pub fn signature_help(at: &At) -> Value {
    let Some(found) = help_at(place(at)) else {
        return Value::Null;
    };
    let parameters = found.signature.parameters.iter();
    let parameters: Vec<Value> = parameters.map(|x| json!({"label": x})).collect();
    let mut signature = json!({"label": found.signature.label, "parameters": parameters});
    if !found.doc.is_empty() {
        signature["documentation"] = json!({"kind": "markdown", "value": found.doc});
    }
    json!({
        "signatures": [signature],
        "activeSignature": 0,
        "activeParameter": found.active,
    })
}
