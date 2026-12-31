//! The rows that ask about a place, whose answers come from the checked
//! program, and why the ones that are not Go's are not.

use std::collections::{BTreeMap, BTreeSet};

use nomi_lsp::uri;
use nomi_syntax::lexer::lex;
use nomi_syntax::token::{Pos, TokenKind};
use serde_json::{json, Value};

use crate::{texts, Client, Failed, Names, Row};

/// The kinds, each with its method. There are many rows of them, so the list
/// has how many of a program's differ for one reason.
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

/// Asks the `rows` of one kind of the program `id`.
pub fn ask(
    client: &mut Client,
    id: &str,
    (kind, method): (&'static str, &str),
    rows: Vec<Value>,
) -> Result<Vec<Row>, Failed> {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows {
        let own = own(client, (kind, method), &row)?;
        let of_go = match row.get("error") {
            Some(error) => json!({"error": error}),
            None => row["answer"].clone(),
        };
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

/// A place of an answer.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Written {
    file: String,
    at: String,
    /// The text there.
    text: String,
    /// Whether that is a name, and all of it.
    is_name: bool,
    line: usize,
    col: usize,
}

impl Written {
    /// Whether the two places have a part of the text in common.
    fn meets(&self, other: &Written) -> bool {
        let end = |x: &Written| x.col + x.text.len();
        let is_one = self.line == other.line && self.col < end(other) && other.col < end(self);
        is_one && self.file == other.file
    }

    /// Whether this is the label `x:` of which `other` is the `x`.
    fn is_punned(&self, other: &Written) -> bool {
        self.file == other.file
            && self.at == other.at
            && self.text.strip_suffix(':') == Some(&*other.text)
    }
}

/// Why the items or the calls of an answer are others than Go's.
fn known_of_calls(own: &Value, of_go: &Value) -> Option<String> {
    let (own, of_go) = (own.as_array()?, of_go.as_array()?);
    // An item alone is a call with no place.
    let calls = |x: &[Value]| -> BTreeSet<(String, String)> {
        let calls = x.iter().flat_map(|x| {
            let calls = x["calls"].as_array().into_iter().flatten();
            let calls = calls.filter_map(Value::as_str).map(str::to_string);
            let calls: Vec<String> = calls.collect();
            let of = x["at"].as_str().unwrap_or_default().to_string();
            match calls.is_empty() {
                true => vec![(of, String::new())],
                false => calls.into_iter().map(|x| (of.clone(), x)).collect(),
            }
        });
        calls.collect()
    };
    let start = |x: &str| x.split('-').next().unwrap_or_default().to_string();
    let (mine, theirs) = (calls(own), calls(of_go));
    let mut why = BTreeSet::new();
    for (of, at) in theirs.difference(&mine) {
        why.insert(match () {
            _ if mine.iter().any(|x| x.0 == *of && start(&x.1) == start(at)) => {
                "Go marks an alias with the length of the function's name"
            }
            _ if at.is_empty() && mine.len() == 1 => "Go leads to the import of a re-exported name",
            _ if mine.iter().any(|x| x.1 == *at) => "Go leads to another function of the name",
            // Go gives what it makes a line after every text's last.
            _ if at.split(':').next()?.parse::<u32>().ok()? > 1 << 30 => {
                "Go has the calls that a phrase compiles to"
            }
            _ if of.contains(".nomi:") => "Go has another file at the line and column of an answer",
            _ => return None,
        });
    }
    if mine
        .difference(&theirs)
        .any(|x| theirs.iter().all(|y| start(&x.1) != start(&y.1)))
    {
        why.insert("Go leaves out some of the calls");
    }
    let why: Vec<&str> = why.into_iter().collect();
    (!why.is_empty()).then(|| why.join("; "))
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
            let at = self.read(&self.document, row["at"].as_str()?)?;
            let start = self.position(&at.file, &at.at)?;
            let item = json!({"uri": uri(&at.file), "selectionRange": {"start": start}});
            return Some((at.file, json!({"item": item})));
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

    /// An item of a hierarchy as the export writes it.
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

    /// A call as the export writes it. Its ranges are in the caller's file,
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

    /// The text before `12:8` in the document at `path`.
    pub fn before(&self, path: &str, at: &str) -> Option<String> {
        let (line, col) = at.split_once(':')?;
        let (line, col): (usize, usize) = (line.parse().ok()?, col.parse().ok()?);
        let text = self.text(path);
        let mut out: Vec<&str> = (1..line).map(|x| text.line(x)).collect();
        out.push(text.line(line).get(..col - 1)?);
        Some(out.join("\n"))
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

    /// A hover as the export writes it.
    fn hovered(&self, path: &str, answer: &Value) -> Value {
        if answer.is_null() {
            return Value::Null;
        }
        let text = answer["contents"]["value"].as_str().unwrap_or_default();
        let root = self.root.display().to_string();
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
        let of = text.line(line);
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
            line,
            col,
            file,
        })
    }

    /// Why the answer to `row` of the program `id` is another than Go's.
    fn reason(&self, kind: &str, id: &str, row: &Value, own: &Value, of_go: &Value) -> String {
        let (path, at) = self.asked(row);
        let shown = std::env::var("NOMI_LSP_SHOW").unwrap_or_default();
        if let Some(why) = self.known((kind, id), &path, at, own, of_go) {
            if shown.split('|').any(|x| x == why) {
                self.show((kind, id), row, own, of_go);
            }
            return why;
        }
        // One of std beside no other has no module that it imports.
        if id.starts_with("broken/std/") {
            return "Go takes a name for std's when its import leads nowhere".into();
        }
        if id.starts_with("files/std/_fixtures/") {
            return "a fixture of std's tests, which this server's std does not have".into();
        }
        let is_wrong = ["broken/", "snippets/"].iter().any(|x| id.starts_with(x))
            || self.text(&path).contains("// expect type-error");
        if shown == kind || shown == "places" && !is_wrong {
            self.show((kind, id), row, own, of_go);
        }
        match is_wrong {
            true => "a program with an error, which Go goes on past another way".to_string(),
            false => "another answer".to_string(),
        }
    }

    /// Prints a row with its line and both answers.
    fn show(&self, (kind, id): (&str, &str), row: &Value, own: &Value, of_go: &Value) {
        let (path, at) = self.asked(row);
        let line = at.split(':').next().and_then(|x| x.parse::<usize>().ok());
        let text = self.text(&path);
        let line = text.lines().nth(line.unwrap_or(1) - 1);
        let line = line.unwrap_or_default();
        let at = row["at"].as_str().unwrap_or_default();
        let to = row["to"].as_str().unwrap_or_default();
        let to = match &row["files"] {
            Value::Null => to.to_string(),
            files => files.to_string(),
        };
        println!("{kind} {id} {at} | {line}\n  own {own}\n  go  {of_go}\n  {to}");
    }

    /// The reason for a difference that is known.
    fn known(
        &self,
        (kind, id): (&str, &str),
        path: &str,
        at: &str,
        own: &Value,
        of_go: &Value,
    ) -> Option<String> {
        if kind == "file_rename" {
            return self.known_of_files(own, of_go);
        }
        if kind == "hover" {
            return texts::of_hover(id, at, own, of_go);
        }
        if kind == "signature" {
            return texts::of_signature(own, of_go);
        }
        if kind.ends_with("calls") {
            return known_of_calls(own, of_go);
        }
        let word = self.word(path, at);
        if own["error"].is_string() || of_go["error"].is_string() || kind == "prepare_rename" {
            return refusal(own, of_go, word.as_deref()).or_else(|| self.unsaved());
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
        if of_gos.iter().all(|x| x.file.ends_with("html.nomi")) && mine.is_empty() {
            return Some("Go leads a place in an `Html` literal to what writes its slot".into());
        }
        if mine.is_empty() && kind == "type_definition" && of_gos[0].text == "Comparable" {
            return Some("Go leads a value of an interface's `self` to the interface".into());
        }
        if mine.is_empty() {
            return self.unsaved();
        }
        let is_part = |x: &&Written| mine.iter().any(|y| y.meets(x) && y != *x);
        if kind != "rename" && of_gos.iter().any(|x| is_part(&x)) {
            return Some("Go takes another part of a path or of a name with a dot".into());
        }
        let missed: Vec<&Written> = mine.iter().filter(|x| !of_gos.contains(x)).collect();
        let more: Vec<&Written> = of_gos.iter().filter(|x| !mine.contains(x)).collect();
        // The label of a record is a thing of its own here.
        let is_alone = matches!(&mine[..], [x] if is_asked(x));
        if is_alone && kind != "rename" && more.iter().all(|x| x.text == word) && !more.is_empty() {
            return Some("Go joins things that share a name".into());
        }
        let is_led = matches!(kind, "definition" | "type_definition");
        if is_led && is_self {
            return Some("Go answers a name with itself, and not what it is a use of".into());
        }
        let mut why = BTreeSet::new();
        let is_module = |x: &Written| matches!(&mine[..], [y] if y.at == "1:1" && y.file == x.file);
        let is_twin = |x: &&Written| x.at == at && x.file != path;
        for x in &more {
            let elsewhere = |y: &Written| y.at == x.at && y.file != x.file;
            why.insert(match () {
                _ if is_led && of_gos.iter().any(is_asked) => "Go answers a label with itself",
                _ if is_led && is_module(x) => "Go leads a part of a path to a name in the module",
                _ if mine.iter().any(elsewhere) || more.iter().any(is_twin) => {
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
                _ if !is_led && x.is_name && x.text == word => "Go joins things that share a name",
                _ if !x.is_name || !x.text.contains(&word) => {
                    "Go has a place that does not write the name"
                }
                _ if x.text.contains('.') => {
                    "Go takes another part of a path or of a name with a dot"
                }
                _ if kind == "rename" => "Go writes the new name over an alias",
                _ if is_led && x.text == word && mine.iter().any(is_asked) => {
                    "Go joins things that share a name"
                }
                _ if is_led && mine.iter().any(|y| y.text == x.text && y != *x) => {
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

    /// Whether the program may import a document that was never saved.
    fn unsaved(&self) -> Option<String> {
        let mut open = self.open.keys().filter(|x| **x != self.document);
        let is_it = open.any(|x| !self.root.join(x).is_file());
        is_it.then(|| "an import of a document that is on no disk".into())
    }

    /// Why the edits for a file's new name are others than Go's.
    fn known_of_files(&self, own: &Value, of_go: &Value) -> Option<String> {
        let (own, of_go) = (own.as_array()?, of_go.as_array()?);
        let read = |x: &Value| self.read(&self.document, x[0].as_str()?);
        let names: BTreeSet<String> = own.iter().filter_map(read).map(|x| x.text).collect();
        let mut why = BTreeSet::new();
        for edit in of_go.iter().filter(|x| !own.contains(x)) {
            let place = read(edit)?;
            why.insert(match () {
                _ if !names.contains(&place.text) => {
                    "Go writes the new name over a path that goes on below the file"
                }
                _ if place.file.starts_with('_') => "Go edits a folder that no other request reads",
                _ => return None,
            });
        }
        if own.iter().any(|x| !of_go.contains(x)) {
            why.insert("Go leaves out some of the uses");
        }
        let why: Vec<&str> = why.into_iter().collect();
        Some(why.join("; "))
    }

    /// The name at `at`, or None for a mark, a number or a keyword.
    fn word(&self, path: &str, at: &str) -> Option<String> {
        let (line, col) = at.split_once(':')?;
        let (line, col): (usize, usize) = (line.parse().ok()?, col.parse().ok()?);
        let text = self.text(path);
        let line = text.line(line).get(col - 1..)?;
        let token = lex(line.as_bytes()).into_iter().next()?;
        let is_name = matches!(token.kind, TokenKind::Ident | TokenKind::TypeIdent);
        let len = line.find(|x: char| !x.is_alphanumeric() && x != '_');
        is_name.then(|| line[..len.unwrap_or(line.len())].to_string())
    }
}

/// The help for a call as the export writes it.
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
        _ if is(&own, "outside this project") && of_go.is_none() => {
            "Go renames a field that another package declares"
        }
        _ if is(&own, "in the standard library") && of_go.is_none() => {
            "Go renames a field that std declares"
        }
        _ if own.is_none()
            && (is(&of_go, "in the standard library") || is(&of_go, "part of an import path")) =>
        {
            "Go refuses a name that the file's own `as` gives"
        }
        _ if is(&of_go, "nothing to rename") => "Go has nothing to rename at a name",
        _ if own.is_some() && of_go.is_some() => "both refuse, for two reasons",
        _ => return None,
    };
    Some(why.into())
}
