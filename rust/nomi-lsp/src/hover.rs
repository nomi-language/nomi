//! What an editor shows over a place, and beside a call that is being written.

use nomi_effects::Mark;
use nomi_hover::help::help_at;
use nomi_hover::hover_at;
use nomi_syntax::token::Pos;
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

/// The answer to `textDocument/hover`. `marks` is what is known of the
/// effects in the file.
pub fn hover(at: &At, marks: &[Mark]) -> Value {
    let Some(mut found) = hover_at(place(at)) else {
        return Value::Null;
    };
    for text in effects(marks, at.pos, found.start) {
        found.markdown += "\n\n";
        found.markdown += text;
    }
    let mut written = Written::new(&at.view);
    let range = written.lines(at.file).range(found.start, found.end);
    json!({
        "contents": {"kind": "markdown", "value": found.markdown},
        "range": range.json(),
    })
}

/// What `marks` say at `pos`, in the token that starts at `start`, each once.
pub fn effects(marks: &[Mark], pos: Pos, start: Pos) -> Vec<&str> {
    let place = |x: Pos| (x.line as i32, x.col as i32);
    let is_here = |x: &&Mark| {
        let from = (x.at.line, x.at.col);
        from <= place(pos) && place(pos) < x.end || from == x.end && from == place(start)
    };
    let here: Vec<&Mark> = marks.iter().filter(is_here).collect();
    let is_told = here.iter().any(|x| !x.fills && !x.is_uses);
    let mut out: Vec<&str> = Vec::new();
    for mark in here {
        let is_left_out = mark.fills && is_told;
        if !is_left_out && !out.contains(&&*mark.text) {
            out.push(&mark.text);
        }
    }
    out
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
