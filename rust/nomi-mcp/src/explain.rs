//! What each code of a diagnostic means, longer than its message.
//!
//! The texts are in `explanations.txt`: a line with the code, and below it the
//! text, each line of it indented. The Go server has them in its source
//! (`internal/mcp/explain.go`), and the comparison of the two servers fails
//! when one has a text that the other has not.

use nomi_text::quote::quote;
use serde_json::{json, Value};

const TEXTS: &str = include_str!("explanations.txt");

/// Each code with its text, in the order of the codes.
fn all() -> impl Iterator<Item = (&'static str, String)> {
    let entries = TEXTS.split("\n\n").map(str::trim_end);
    entries.filter_map(|x| {
        let (code, text) = x.split_once('\n')?;
        let lines: Vec<&str> = text.lines().map(str::trim_start).collect();
        Some((code, lines.join(" ")))
    })
}

/// The explanation of `code`, or every code when it is empty.
pub fn explain(code: &str) -> Result<Value, String> {
    if code.is_empty() {
        let codes: Vec<&str> = all().map(|x| x.0).collect();
        return Ok(json!({"codes": codes}));
    }
    match all().find(|x| x.0 == code) {
        Some((code, text)) => Ok(json!({"code": code, "explanation": text})),
        None => Err(format!(
            "no diagnostic has the code {}; call explain with no code for the list",
            quote(code.as_bytes())
        )),
    }
}
