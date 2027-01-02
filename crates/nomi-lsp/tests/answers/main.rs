//! What the server answers to the questions of `tests/cases` ([`cases`]), and
//! how an answer is written down.

use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use nomi_lsp::library::Library;
use nomi_lsp::position::{Lines, Position};
use nomi_lsp::rpc;
use nomi_lsp::server::Server;
use nomi_lsp::uri;
use nomi_project::files::{real, slashed};
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

mod actions;
mod cases;
mod completions;
mod drawn;
mod places;

#[allow(dead_code)]
#[path = "../../../nomi-text/tests/json/mod.rs"]
mod json;
#[allow(dead_code)]
#[path = "../../../nomi-syntax/tests/sources/mod.rs"]
mod sources;

type Failed = Box<dyn std::error::Error + Send + Sync>;

/// The kinds of row that hold a request's answer, each with its method.
const REQUESTS: [(&str, &str); 5] = [
    ("symbols", "textDocument/documentSymbol"),
    ("lenses", "textDocument/codeLens"),
    ("links", "textDocument/documentLink"),
    ("formatting", "textDocument/formatting"),
    ("workspace_symbols", "workspace/symbol"),
];

/// How long an answer may take. Only a server that says nothing takes it.
const LIMIT: Duration = Duration::from_secs(120);

fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    real(&root).unwrap_or(root)
}

fn text(x: &Value) -> String {
    x.as_str().unwrap_or_default().to_string()
}

/// The kinds whose answers have what the server reads in the folder.
const NEED_FOLDER: [&str; 3] = ["workspace_symbols", "completion", "resolve"];

/// A client that has the documents of `program` open, with its files in the
/// directory `temp` when it has them itself.
fn opened(
    program: &Value,
    temp: &Path,
    library: &Arc<Library>,
    needs_folder: bool,
) -> Result<Client, Failed> {
    let base = text(&program["base"]);
    let root = match base.is_empty() {
        true => temp.to_path_buf(),
        false => real(&repository().join(&base))?,
    };
    if base.is_empty() {
        fs::create_dir_all(temp)?;
        for (path, text) in program["files"].as_object().into_iter().flatten() {
            let path = temp.join(path);
            path.parent().map_or(Ok(()), fs::create_dir_all)?;
            fs::write(path, text.as_str().unwrap_or_default())?;
        }
    }
    // The documents the client has open.
    let main = text(&program["document"]);
    let mut open: BTreeMap<String, String> = BTreeMap::new();
    for (path, text) in program["open"].as_object().into_iter().flatten() {
        open.insert(path.clone(), text.as_str().unwrap_or_default().to_string());
    }
    let mut named: Vec<String> = Some(main.clone()).into_iter().collect();
    if program["all"] == json!(true) {
        sources(&root, &root, &mut named)?;
    }
    for path in named.into_iter().filter(|x| !x.is_empty()) {
        let read = || fs::read_to_string(root.join(&path));
        if let Entry::Vacant(place) = open.entry(path.clone()) {
            place.insert(read()?);
        }
    }
    let (out, messages) = channel();
    let mut client = Client {
        server: Server::new(library.clone(), out),
        messages,
        library: library.clone(),
        inputs: BTreeSet::new(),
        kept: Vec::new(),
        names: Names {
            root: root.clone(),
            document: main.clone(),
            open,
            texts: RefCell::default(),
            repository: repository(),
        },
    };
    let folder = root.join(text(&program["folder"]));
    let publish = json!({"relatedInformation": program["no_related"] != json!(true)});
    let kinds = match program["no_create"] == json!(true) {
        true => json!([]),
        false => json!(["create"]),
    };
    let edits = json!({"documentChanges": true, "resourceOperations": kinds});
    client.ask(
        "initialize",
        json!({
            "rootUri": uri::of(&folder),
            "capabilities": {"workspace": {"workspaceEdit": edits}, "textDocument": {
                "publishDiagnostics": publish,
                "completion": {"completionItem": {"snippetSupport": program["snippets"]}},
            }},
        }),
    )?;
    client.server.wait = LIMIT;
    if needs_folder {
        client.tell("initialized", json!({}));
    }
    for (path, text) in &client.names.open.clone() {
        let document = json!({"uri": uri::of(&root.join(path)), "text": text});
        client.tell("textDocument/didOpen", json!({"textDocument": document}));
    }
    // The answers are from after the server's work behind them.
    if !client.server.rest() {
        return Err("the server does not come to rest".into());
    }
    Ok(client)
}

/// What the server says for a `row` about a document or a project: its
/// diagnostics, or the answer to one of [`REQUESTS`].
fn own(client: &mut Client, kind: &str, row: &Value) -> Result<Value, Failed> {
    let path = row["at"].as_str().unwrap_or(&client.names.document);
    let path = path.to_string();
    let uri = uri::of(&client.names.root.join(&path));
    let document = json!({"uri": uri});
    let answer = match REQUESTS.iter().find(|x| x.0 == kind) {
        Some((_, method)) => client.ask(
            method,
            json!({"textDocument": document, "query": row["query"]}),
        )?,
        None => {
            client.open(&json!({"textDocument": document}));
            let answer = client.published(&uri);
            match path.ends_with(".nomi") {
                true => answer?,
                // Nothing is published of an input that is in no project.
                false => answer.unwrap_or(json!([])),
            }
        }
    };
    Ok(client.names.answer(kind, &path, &answer))
}

/// Every file of Nomi below `dir`, by its path from `root`.
fn sources(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), Failed> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            sources(root, &path, out)?;
        } else if path.extension().is_some_and(|x| x == "nomi") {
            out.push(path.strip_prefix(root)?.to_string_lossy().into_owned());
        }
    }
    Ok(())
}

struct Client {
    server: Server,
    messages: Receiver<Value>,
    library: Arc<Library>,
    /// The manifests and the catalogs that were opened for a request. A question
    /// can be about a closed one, which no editor does.
    inputs: BTreeSet<String>,
    kept: Vec<Value>,
    names: Names,
}

impl Client {
    fn tell(&mut self, method: &str, params: Value) {
        self.server.handle(rpc::notification(method, params));
    }

    /// Opens the document that `params` name, when it is a manifest or a catalog
    /// that is closed.
    fn open(&mut self, params: &Value) {
        let uri = text(&params["textDocument"]["uri"]);
        let file = self.names.file(&uri);
        let is_closed = !self.names.open.contains_key(&file) && !self.inputs.contains(&uri);
        if uri.ends_with(".toml") && is_closed {
            let document = json!({"uri": uri, "text": **self.names.text(&file)});
            self.tell("textDocument/didOpen", json!({"textDocument": document}));
            self.inputs.insert(uri);
            self.server.rest();
        }
    }

    /// Closes what [`Client::open`] opened.
    fn close(&mut self) {
        for uri in std::mem::take(&mut self.inputs) {
            let document = json!({"uri": uri});
            self.tell("textDocument/didClose", json!({"textDocument": document}));
        }
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        let answer = self.asked(method, params)?;
        answer.map_err(|error| format!("{method}: {error}").into())
    }

    /// What the server answers, or its error.
    fn asked(&mut self, method: &str, params: Value) -> Result<Result<Value, Value>, Failed> {
        self.open(&params);
        self.server.handle(rpc::request("asked", method, params));
        let mut said = self.next(|x| x["id"] == "asked")?;
        Ok(match said.get("error") {
            Some(error) => Err(error.clone()),
            None => Ok(said["result"].take()),
        })
    }

    /// What was published last for `uri`.
    fn published(&mut self, uri: &str) -> Result<Value, Failed> {
        let is_it = |x: &Value| {
            x["method"] == "textDocument/publishDiagnostics" && x["params"]["uri"] == uri
        };
        self.kept.extend(self.messages.try_iter());
        let last = self.kept.iter().rfind(|x| is_it(x));
        let last = last.ok_or("nothing is published")?;
        Ok(last["params"]["diagnostics"].clone())
    }

    fn next(&mut self, is_it: impl Fn(&Value) -> bool) -> Result<Value, Failed> {
        if let Some(at) = self.kept.iter().position(&is_it) {
            return Ok(self.kept.remove(at));
        }
        loop {
            let message = self.messages.recv_timeout(LIMIT)?;
            if is_it(&message) {
                return Ok(message);
            }
            self.kept.push(message);
        }
    }
}

/// Writes an answer as a case has it: a place in bytes and from 1, and a
/// file by its path in the project.
struct Names {
    root: PathBuf,
    /// The file whose places are written without it.
    document: String,
    open: BTreeMap<String, String>,
    texts: RefCell<HashMap<String, Rc<Text>>>,
    repository: PathBuf,
}

impl Names {
    fn answer(&self, kind: &str, path: &str, answer: &Value) -> Value {
        let Some(items) = answer.as_array() else {
            return Value::Null;
        };
        let text = self.text(path);
        let range = |x: &Value| Value::from(text.written(x));
        let symbol = |x: &Value| {
            let uri = x["location"]["uri"].as_str().unwrap_or_default();
            let file = self.file(uri);
            let text = self.text(&file);
            let at = text.written(&x["location"]["range"]);
            json!({"name": x["name"], "kind": x["kind"], "at": format!("{file}:{at}")})
        };
        let one = |x: &Value| match kind {
            "symbols" => outlined(x, &range),
            "lenses" => {
                let mut arguments = x["command"]["arguments"].clone();
                arguments[0] = self.file(arguments[0].as_str().unwrap_or_default()).into();
                json!({
                    "range": range(&x["range"]),
                    "title": x["command"]["title"],
                    "command": x["command"]["command"],
                    "arguments": arguments,
                })
            }
            "links" => {
                let target = x["target"].as_str().unwrap_or_default();
                json!([range(&x["range"]), self.file(target)])
            }
            "formatting" => {
                let range = text.written(&x["range"]);
                let place = match path == self.document {
                    true => range,
                    false => format!("{path}:{range}"),
                };
                json!([place, x["newText"]])
            }
            "workspace_symbols" => symbol(x),
            _ => {
                let mut out = x.clone();
                out["range"] = range(&x["range"]);
                let message = x["message"].as_str().unwrap_or_default();
                let root = format!("{}/", slashed(&self.root));
                out["message"] = message.replace(&root, "").into();
                if let Some(related) = x["relatedInformation"].as_array() {
                    out["related"] = related.iter().map(|x| self.related(path, x)).collect();
                    out.as_object_mut().map(|x| x.remove("relatedInformation"));
                }
                out
            }
        };
        items.iter().map(one).collect()
    }

    /// `12:8-12:13` in the file at `path`, and after its name in another.
    fn place(&self, path: &str, location: &Value) -> String {
        let file = self.file(location["uri"].as_str().unwrap_or_default());
        let at = self.text(&file).written(&location["range"]);
        match file == path {
            true => at,
            false => format!("{file}:{at}"),
        }
    }

    fn related(&self, path: &str, x: &Value) -> Value {
        json!([self.place(path, &x["location"]), x["message"]])
    }

    /// The text of a file, which is read once.
    fn text(&self, path: &str) -> Rc<Text> {
        if let Some(text) = self.texts.borrow().get(path) {
            return text.clone();
        }
        let read = |x: PathBuf| fs::read_to_string(x).unwrap_or_default();
        let text = Rc::new(Text::new(match self.open.get(path) {
            Some(text) => text.clone(),
            None => read(self.path(path)),
        }));
        self.texts
            .borrow_mut()
            .insert(path.to_string(), text.clone());
        text
    }

    /// The file that a case calls `name`.
    fn path(&self, name: &str) -> PathBuf {
        if let Some(name) = name.strip_prefix("<std>/") {
            return self.repository.join("std").join(name);
        }
        match name.strip_prefix("<root>/") {
            Some(name) => self.repository.join(name),
            None => self.root.join(name),
        }
    }

    /// What a case calls the file at `uri`.
    fn file(&self, uri: &str) -> String {
        let path = uri::path(uri).unwrap_or_default();
        let repository = &self.repository;
        for (root, name) in [
            (&self.root, ""),
            (&repository.join("std"), "<std>/"),
            (repository, "<root>/"),
        ] {
            if let Ok(below) = path.strip_prefix(root) {
                return format!("{name}{}", slashed(below));
            }
        }
        slashed(&path)
    }
}

fn outlined(symbol: &Value, range: &impl Fn(&Value) -> Value) -> Value {
    let mut out = HashMap::from([
        ("name", symbol["name"].clone()),
        ("kind", symbol["kind"].clone()),
        ("at", range(&symbol["selectionRange"])),
        ("range", range(&symbol["range"])),
    ]);
    if symbol["detail"].as_str().is_some_and(|x| !x.is_empty()) {
        out.insert("detail", symbol["detail"].clone());
    }
    if let Some(parts) = symbol["children"].as_array() {
        let parts = parts.iter().map(|x| outlined(x, range)).collect();
        out.insert("children", parts);
    }
    json!(out)
}

/// A text, with where each of its lines starts.
struct Text {
    text: String,
    starts: Vec<usize>,
}

impl Deref for Text {
    type Target = str;

    fn deref(&self) -> &str {
        &self.text
    }
}

impl Text {
    fn new(text: String) -> Text {
        let ends = text.match_indices('\n').map(|x| x.0 + 1);
        let starts = std::iter::once(0).chain(ends).collect();
        Text { text, starts }
    }

    /// The line `n`, from 1, without its line feed.
    fn line(&self, n: usize) -> &str {
        let start = |n: usize| self.starts.get(n).copied();
        let from = n.checked_sub(1).and_then(start);
        let from = from.unwrap_or(self.text.len());
        let end = start(n).map_or(self.text.len(), |x| x - 1);
        &self.text[from..end.max(from)]
    }

    /// The position of `pos`. A line is a text of its own to it.
    fn position(&self, pos: Pos) -> Position {
        let line = Lines::new(self.line(pos.line as usize));
        let at = line.position(Pos::new(1, pos.col));
        let line = pos.line.saturating_sub(1);
        Position { line, ..at }
    }

    /// `12:8-12:13`
    fn written(&self, range: &Value) -> String {
        let place = |x: &Value| {
            let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
            let line = number(&x["line"]) + 1;
            let at = Position {
                line: 0,
                character: number(&x["character"]),
            };
            let at = Lines::new(self.line(line as usize)).pos(at);
            format!("{line}:{}", at.col)
        };
        format!("{}-{}", place(&range["start"]), place(&range["end"]))
    }
}
