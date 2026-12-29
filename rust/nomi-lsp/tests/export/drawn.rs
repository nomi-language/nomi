//! The rows of what an editor draws over a whole document or a part of one:
//! the color of each name, the inlay hints, and the values beside the code of
//! a paused program. An answer has many items, and each is compared by itself,
//! so the list has how many of a program's differ for one reason.

use std::collections::BTreeMap;

use nomi_lsp::uri;
use serde_json::{json, Value};

use crate::{Client, Failed, Names, Row, Text};

/// The kinds, each with its method.
pub const DRAWN: [(&str, &str); 1] = [("tokens", "textDocument/semanticTokens/full")];

/// Asks the `rows` of one kind.
pub fn ask(
    client: &mut Client,
    id: &str,
    (kind, method): (&'static str, &str),
    rows: Vec<Value>,
) -> Result<Vec<Row>, Failed> {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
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
        let own = written(kind, &text, &answer);
        let mut of_go = keyed(
            kind,
            row["answer"].as_array().into_iter().flatten().cloned(),
        );
        for (place, own) in keyed(kind, own.into_iter()) {
            let theirs = of_go.remove(&place);
            let why = why(kind, id, &path, &text, &place, Some(&own), theirs.as_ref());
            *counts.entry(why).or_default() += 1;
        }
        for (place, theirs) in of_go {
            let why = why(kind, id, &path, &text, &place, None, Some(&theirs));
            *counts.entry(why).or_default() += 1;
        }
    }
    let row = |(why, count)| Row {
        kind,
        name: kind.to_string(),
        why,
        count,
    };
    Ok(counts.into_iter().map(row).collect())
}

/// The items of an answer by where each is.
fn keyed(kind: &str, items: impl Iterator<Item = Value>) -> BTreeMap<String, Value> {
    let place = |x: &Value| match kind {
        "tokens" => {
            let range = x[0].as_str().unwrap_or_default();
            range.split('-').next().unwrap_or_default().to_string()
        }
        _ => x.to_string(),
    };
    items.map(|x| (place(&x), x)).collect()
}

/// The items of an answer as the export writes them.
fn written(kind: &str, text: &Text, answer: &Value) -> Vec<Value> {
    match kind {
        "tokens" => tokens(text, answer),
        _ => Vec::new(),
    }
}

/// Each token as its range, its type and its modifiers.
fn tokens(text: &Text, answer: &Value) -> Vec<Value> {
    let legend = nomi_lsp::tokens::provider()["legend"].take();
    let data = answer["data"].as_array().into_iter().flatten();
    let data: Vec<u64> = data.filter_map(Value::as_u64).collect();
    let (mut line, mut start) = (0, 0);
    let mut out = Vec::new();
    for token in data.chunks_exact(5) {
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

/// Why an item is another than Go's, or "" when it is the same.
fn why(
    kind: &str,
    id: &str,
    path: &str,
    text: &Text,
    place: &str,
    own: Option<&Value>,
    of_go: Option<&Value>,
) -> String {
    if own == of_go {
        return String::new();
    }
    let known = match kind {
        "tokens" => of_token(id, path, text, place, own, of_go),
        _ => None,
    };
    if let Some(why) = known {
        return why.to_string();
    }
    let is_wrong = ["broken/", "snippets/"].iter().any(|x| id.starts_with(x))
        || text.contains("// expect type-error");
    let shown = std::env::var("NOMI_LSP_SHOW");
    if shown.is_ok_and(|x| x == kind || x == "drawn") {
        let line = place.split(':').next().and_then(|x| x.parse().ok());
        let line = text.line(line.unwrap_or(1));
        let show = |x: Option<&Value>| x.map_or("nothing".to_string(), Value::to_string);
        println!(
            "{kind} {id} {path}:{place} | {line} | own {} | go {}",
            show(own),
            show(of_go)
        );
    }
    match is_wrong {
        true => "a program with an error, which Go goes on past another way".to_string(),
        false => "another answer".to_string(),
    }
}

fn of_token(
    id: &str,
    path: &str,
    text: &Text,
    place: &str,
    own: Option<&Value>,
    of_go: Option<&Value>,
) -> Option<&'static str> {
    if path.ends_with(".toml") {
        return Some("a catalog, which is no document of this server");
    }
    if path.starts_with("_fixtures/") {
        return Some("a fixture of std's tests, which this server's std does not have");
    }
    let (line, col) = place.split_once(':')?;
    let line = text.line(line.parse().ok()?);
    let (before, after) = line.split_at_checked(col.parse::<usize>().ok()?.checked_sub(1)?)?;
    let first = line.trim_start().trim_start_matches("pub ");
    let first = first.split(' ').next().unwrap_or_default();
    let Some(theirs) = of_go.and_then(Value::as_array) else {
        let is_in_type = ["type", "subtype", "typealias", "impl", "derive"].contains(&first);
        return match own?[1].as_str()? {
            _ if before.ends_with('.') => Some("Go has no token for some names after a dot"),
            "parameter" if line.contains("host fn ") => {
                Some("Go has no token for a parameter of a host function")
            }
            "type" | "interface" if is_in_type => {
                Some("Go has no token for a type parameter of a type or an impl, or for its bound")
            }
            _ if id.starts_with("files/std/") => {
                Some("Go leaves out some names in the files of std")
            }
            _ => None,
        };
    };
    let range = theirs[0].as_str().and_then(|x| x.split_once('-'))?;
    if range.0 == range.1 {
        return Some("Go has a token of no length for what the text does not write");
    }
    if theirs[1] == "variable" && own.is_none_or(|x| x[1] != "variable") {
        return Some("Go takes what it does not find for a variable");
    }
    let Some(own) = own else {
        let is_options = after.starts_with("Options") && first == "derive";
        return is_options
            .then_some("the checker records no use of the options that a derive names");
    };
    if own[0] != theirs[0] {
        return Some("Go measures a name by another's length");
    }
    if after.starts_with("Json.DecodeError") && theirs[1] == "struct" {
        return Some("Go colors the first part of a dotted name as the whole");
    }
    let left = theirs.iter().filter(|x| **x != json!("effect"));
    let left: Value = left.cloned().collect();
    (*own == left).then_some("Go marks what has effects, which it finds by lowering the program")
}

impl Names {
    /// The file and the place of `main.nomi:12:8` or of `12:8`.
    fn place_of(&self, at: &str) -> (String, String) {
        match at.rmatch_indices(':').nth(1) {
            Some((colon, _)) => (at[..colon].to_string(), at[colon + 1..].to_string()),
            None => (self.document.clone(), at.to_string()),
        }
    }

    /// The range that `12:8-12:13` is in the document at `path`.
    fn range(&self, path: &str, range: &str) -> Option<Value> {
        let (start, end) = range.split_once('-')?;
        let (start, end) = (self.position(path, start)?, self.position(path, end)?);
        Some(json!({"start": start, "end": end}))
    }
}
