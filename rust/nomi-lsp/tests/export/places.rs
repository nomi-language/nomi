//! The rows that ask about a place, whose answers come from the checked
//! program, and why the ones that are not Go's are not.

use std::collections::{BTreeMap, BTreeSet};

use nomi_lsp::position::Lines;
use nomi_lsp::uri;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::{written, Client, Failed, Names, Row};

/// The kinds, each with its method. There are many rows of them, so the list
/// has how many of a program's differ for one reason.
pub const PLACES: [(&str, &str); 7] = [
    ("definition", "textDocument/definition"),
    ("type_definition", "textDocument/typeDefinition"),
    ("implementation", "textDocument/implementation"),
    ("references", "textDocument/references"),
    ("highlight", "textDocument/documentHighlight"),
    ("prepare_rename", "textDocument/prepareRename"),
    ("rename", "textDocument/rename"),
];

/// Asks the `rows` of one kind of the program `id`.
pub fn ask(
    client: &mut Client,
    id: &str,
    (kind, method): (&'static str, &str),
    rows: Vec<Value>,
) -> Result<Vec<Row>, Failed> {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
        let (path, place) = client.names.asked(&row);
        // A manifest is no document of these requests.
        let Some(position) = client.names.position(&path, place) else {
            continue;
        };
        let params = json!({
            "textDocument": {"uri": uri::of(&client.names.root.join(&path))},
            "position": position,
            "context": {"includeDeclaration": row["declaration"]},
            "newName": row["to"],
        });
        let own = match client.asked(method, params)? {
            Ok(answer) => client.names.places(kind, &path, &answer),
            Err(error) => json!({"error": error["message"]}),
        };
        let of_go = match row.get("error") {
            Some(error) => json!({"error": error}),
            None => row["answer"].clone(),
        };
        let own = sorted(own);
        let of_go = sorted(of_go);
        let is_none = |x: &Value| x.is_null() || x.as_array().is_some_and(|x| x.is_empty());
        let why = match own == of_go || is_none(&own) && is_none(&of_go) {
            true => String::new(),
            false => client.names.reason(kind, id, &row, &own, &of_go),
        };
        *counts.entry(why).or_default() += 1;
    }
    let row = |(why, count)| Row {
        kind,
        name: kind.to_string(),
        why,
        count,
    };
    Ok(counts.into_iter().map(row).collect())
}

/// An answer whose places are in the order of their text. A client reads
/// nothing in the order that a server gives them.
fn sorted(mut answer: Value) -> Value {
    if let Some(places) = answer.as_array_mut() {
        places.sort_by_key(Value::to_string);
    }
    answer
}

/// A place of an answer.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Written {
    file: String,
    at: String,
    /// The text there.
    text: String,
    /// Whether that is a name, and all of it.
    is_name: bool,
}

impl Written {
    /// Where the text is, in the bytes of its line.
    fn columns(&self) -> (&str, usize, usize) {
        let (line, col) = self.at.split_once(':').unwrap_or_default();
        let col = col.parse().unwrap_or_default();
        (line, col, col + self.text.len())
    }

    /// Whether the two places have a part of the text in common.
    fn meets(&self, other: &Written) -> bool {
        let (line, start, end) = self.columns();
        let (of_other, first, last) = other.columns();
        self.file == other.file && line == of_other && start < last && first < end
    }

    /// Whether this is the label `x:` of which `other` is the `x`.
    fn is_punned(&self, other: &Written) -> bool {
        self.file == other.file
            && self.at == other.at
            && self.text.strip_suffix(':') == Some(&*other.text)
    }
}

impl Names {
    /// The document and the place that a row asks about.
    fn asked<'r>(&self, row: &'r Value) -> (String, &'r str) {
        let at = row["at"].as_str().unwrap_or_default();
        match at.rmatch_indices(':').nth(1) {
            Some((colon, _)) => (at[..colon].to_string(), &at[colon + 1..]),
            None => (self.document.clone(), at),
        }
    }

    /// The position of `12:8` in the document at `path`.
    fn position(&self, path: &str, at: &str) -> Option<Value> {
        let (line, col) = at.split_once(':')?;
        let pos = Pos::new(line.parse().ok()?, col.parse().ok()?);
        let at = Lines::new(self.open.get(path)?).position(pos);
        Some(json!({"line": at.line, "character": at.character}))
    }

    /// An answer of one of [`PLACES`] about the document at `path`.
    fn places(&self, kind: &str, path: &str, answer: &Value) -> Value {
        if kind == "prepare_rename" {
            if answer.is_null() {
                return Value::Null;
            }
            let range = written(&Lines::new(&self.text(path)), &answer["range"]);
            return json!({"range": range, "name": answer["placeholder"]});
        }
        if kind == "rename" {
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
                Value::from(written(&Lines::new(&text), &x["range"]) + mark)
            }
            _ => self.place(&self.document, x).into(),
        };
        items.map(one).collect()
    }

    /// A place of an answer about the document at `path`, with its text.
    fn read(&self, path: &str, place: &str) -> Option<Written> {
        let place = place.trim_end_matches('=');
        let (start, end) = place.rsplit_once('-')?;
        let mut parts = start.rsplitn(3, ':');
        let col: usize = parts.next()?.parse().ok()?;
        let line: usize = parts.next()?.parse().ok()?;
        let file = parts.next().unwrap_or(path).to_string();
        let (last, until) = end.split_once(':')?;
        let text = self.text(&file);
        let of = text.split('\n').nth(line - 1).unwrap_or_default();
        let is_one = last.parse() == Ok(line);
        let until: usize = until.parse().ok()?;
        let end = if is_one { until - 1 } else { of.len() };
        let text = of.get(col - 1..end).unwrap_or_default();
        let in_name = |x: char| x.is_alphanumeric() || x == '_';
        let is_whole = !of.get(end..).unwrap_or_default().starts_with(in_name);
        let mut rest = text.trim_end_matches('?').split(['.', ':']);
        Some(Written {
            is_name: is_whole && rest.all(|x| x.chars().all(in_name)),
            text: text.to_string(),
            at: format!("{line}:{col}"),
            file,
        })
    }

    /// Why the answer to `row` of the program `id` is another than Go's.
    fn reason(&self, kind: &str, id: &str, row: &Value, own: &Value, of_go: &Value) -> String {
        let (path, at) = self.asked(row);
        if let Some(why) = self.known(kind, &path, at, own, of_go) {
            return why;
        }
        if std::env::var("NOMI_LSP_SHOW").is_ok_and(|x| x == kind || x == "places") {
            let line = at.split(':').next().and_then(|x| x.parse::<usize>().ok());
            let text = self.text(&path);
            let line = text.lines().nth(line.unwrap_or(1) - 1);
            let line = line.unwrap_or_default();
            let at = row["at"].as_str().unwrap_or_default();
            let to = row["to"].as_str().unwrap_or_default();
            println!("{kind} {id} {at} | {line}\n  own {own}\n  go  {of_go}\n  {to}");
        }
        "another answer".to_string()
    }

    /// The reason for a difference that is known.
    fn known(
        &self,
        kind: &str,
        path: &str,
        at: &str,
        own: &Value,
        of_go: &Value,
    ) -> Option<String> {
        let word = self.word(path, at);
        if own["error"].is_string() || of_go["error"].is_string() || kind == "prepare_rename" {
            return refusal(own, of_go, word.as_deref());
        }
        let read = |all: &Value| -> Option<Vec<Written>> {
            let mut all = all.as_array().into_iter().flatten();
            all.try_fold(Vec::new(), |mut out, x| {
                let place = x[0].as_str().or(x.as_str())?;
                out.push(self.read(path, place)?);
                Some(out)
            })
        };
        let (mine, of_gos) = (read(own)?, read(of_go)?);
        let is_asked = |x: &Written| x.file == path && x.at == at;
        let is_self = matches!(&of_gos[..], [x] if is_asked(x));
        if is_self && mine.is_empty() {
            return Some("Go answers what nothing defines with itself".into());
        }
        let Some(word) = word else {
            return Some("Go answers a mark or a keyword as it does a name beside it".into());
        };
        if of_gos.is_empty() {
            return Some("Go has no answer".into());
        }
        if kind == "implementation" && of_gos.iter().all(|x| x.file.ends_with(".toml")) {
            return Some("Go answers a parameter of a phrase as it does the phrase".into());
        }
        if of_gos.iter().all(|x| x.file == "<std>/html.nomi") && mine.is_empty() {
            return Some("Go leads a place in an `Html` literal to what writes its slot".into());
        }
        if mine.is_empty() {
            return None;
        }
        let missed: Vec<&Written> = mine.iter().filter(|x| !of_gos.contains(x)).collect();
        let more: Vec<&Written> = of_gos.iter().filter(|x| !mine.contains(x)).collect();
        // The label of a record is a thing of its own here.
        let is_alone = matches!(&mine[..], [x] if is_asked(x));
        if is_alone && kind != "rename" && more.iter().all(|x| x.text == word) && !more.is_empty() {
            return Some("Go joins a record's label to others of the name".into());
        }
        let is_led = matches!(kind, "definition" | "type_definition");
        if is_led && is_self {
            return Some("Go answers a name with itself, and not what it is a use of".into());
        }
        let mut why = BTreeSet::new();
        for x in &more {
            let elsewhere = |y: &Written| y.at == x.at && y.file != x.file;
            why.insert(match () {
                _ if is_led && of_gos.iter().any(is_asked) => "Go answers a label with itself",
                _ if mine.iter().any(elsewhere) => {
                    "Go has another file at the line and column of an answer"
                }
                _ if kind == "rename" && x.text == "self" => {
                    "Go writes the new name over an interface's `self`"
                }
                _ if kind == "rename" && mine.iter().any(|y| y.is_punned(x)) => {
                    "Go writes one name over a punned label, which is two"
                }
                _ if mine.iter().any(|y| y.meets(x)) => {
                    "Go takes another part of a path or of a name with a dot"
                }
                _ if is_led && x.text.starts_with(&format!("{word}.")) => {
                    "Go leads a part of a name with a dot to all of it"
                }
                _ if !is_led && x.is_name && x.text == word => "Go joins two functions of one name",
                _ if !x.is_name || !x.text.contains(&word) => {
                    "Go has a place that does not write the name"
                }
                _ if is_led && mine.iter().any(|y| y.text == x.text && y.file != x.file) => {
                    "Go has another function of the name than the one that runs"
                }
                _ => return None,
            });
        }
        if more.is_empty() {
            for x in &missed {
                why.insert(match () {
                    _ if kind == "implementation" => "Go leaves out what std derives",
                    _ if x.text.contains(&word) => "Go leaves out some of the uses",
                    _ => "Go leaves out uses under another name",
                });
            }
        }
        if missed.is_empty() && more.is_empty() {
            why.insert(match kind {
                "highlight" => "Go has another mark for the name of an import",
                _ => return None,
            });
        }
        let why: Vec<&str> = why.into_iter().collect();
        (!why.is_empty()).then(|| why.join("; "))
    }

    /// The name at `at`, or None for a mark, a number or a keyword.
    fn word(&self, path: &str, at: &str) -> Option<String> {
        let (line, col) = at.split_once(':')?;
        let (line, col): (usize, usize) = (line.parse().ok()?, col.parse().ok()?);
        let text = self.text(path);
        let line = text.split('\n').nth(line - 1)?.get(col - 1..)?;
        let token = lex(line.as_bytes()).into_iter().next()?;
        let is_name = matches!(token.kind, TokenKind::Ident | TokenKind::TypeIdent);
        let len = line.find(|x: char| !x.is_alphanumeric() && x != '_');
        is_name.then(|| line[..len.unwrap_or(line.len())].to_string())
    }
}

/// Why one of the two refuses a rename, or says another thing about it.
fn refusal(own: &Value, of_go: &Value, word: Option<&str>) -> Option<String> {
    let said = |x: &Value| x["error"].as_str().map(str::to_string);
    let (own, of_go) = (said(own), said(of_go));
    let is = |x: &Option<String>, part: &str| x.as_ref().is_some_and(|x| x.contains(part));
    let why = match () {
        _ if is(&own, "which is a name here already") => "Go renames to a name that is taken",
        _ if is(&own, "is a field of a record") => {
            "Go joins a record's label to others of the name"
        }
        _ if word == Some("old") => "Go renames `old`, which is a word of the language",
        _ if is(&own, "part of an import path") && of_go.is_none() => {
            "Go renames a part of an import path"
        }
        _ if is(&own, "in the standard library") && of_go.is_none() => {
            "Go renames a field that std declares"
        }
        _ if own.is_none() && is(&of_go, "in the standard library") => {
            "Go refuses a name that the file's own `as` gives"
        }
        _ if is(&of_go, "nothing to rename") => "Go has nothing to rename at a name",
        _ if own.is_some() && of_go.is_some() => "both refuse, for two reasons",
        _ => return None,
    };
    Some(why.into())
}
