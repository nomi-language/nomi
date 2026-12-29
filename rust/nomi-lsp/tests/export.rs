//! What the server answers, against what the Go server does.
//!
//! `NOMI_LSP_CASES` names a tree that `TestLSPExport` (`internal/lsp`) wrote.
//! Each of its programs is opened in a server of its own, and each question
//! the server takes is asked. `tests/differs.txt` lists the rows whose answer
//! is another, each with the reason, and the test fails when others are.
//! `NOMI_LSP_UPDATE=1` writes the list instead. An export with fewer programs
//! is held to the lines of its own.
//!
//! The parser's errors are held to Go's this way too. What the checker says is
//! `nomi-check`'s, and its own tests hold it. Here it is only counted.

use std::cell::RefCell;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_lsp::library::Library;
use nomi_lsp::position::{Lines, Position};
use nomi_lsp::rpc;
use nomi_lsp::server::Server;
use nomi_lsp::uri;
use nomi_syntax::token::Pos;
use serde_json::{json, Value};

type Failed = Box<dyn std::error::Error + Send + Sync>;

/// The kinds of row that hold a request's answer, each with its method.
const REQUESTS: [(&str, &str); 5] = [
    ("symbols", "textDocument/documentSymbol"),
    ("lenses", "textDocument/codeLens"),
    ("links", "textDocument/documentLink"),
    ("formatting", "textDocument/formatting"),
    ("workspace_symbols", "workspace/symbol"),
];

/// The kinds whose rows ask about a place, each with its method. Their answers
/// come from the checked program. There are many of them, so the list has how
/// many of a program's rows differ for one reason.
const PLACES: [(&str, &str); 7] = [
    ("definition", "textDocument/definition"),
    ("type_definition", "textDocument/typeDefinition"),
    ("implementation", "textDocument/implementation"),
    ("references", "textDocument/references"),
    ("highlight", "textDocument/documentHighlight"),
    ("prepare_rename", "textDocument/prepareRename"),
    ("rename", "textDocument/rename"),
];

/// How long an answer may take. Only a server that says nothing takes it.
const LIMIT: Duration = Duration::from_secs(120);

#[test]
fn answers_are_those_of_the_go_server() -> Result<(), Failed> {
    let Some(export) = std::env::var_os("NOMI_LSP_CASES") else {
        return Ok(());
    };
    let mut programs = Vec::new();
    find(Path::new(&export), &mut programs)?;
    let programs = sessions(programs)?;
    let library = Arc::new(Library::load().map_err(|x| x.to_string())?);
    let temp = std::env::temp_dir().join(format!("nomi-lsp-export-{}", std::process::id()));
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |x| x.get()) {
            scope.spawn(|| loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                let Some(program) = programs.get(n) else {
                    return;
                };
                let ran = run(program, &temp.join(n.to_string()), &library);
                let ran = ran.map_err(|why| format!("{}: {why}", program[0].display()));
                found.lock().unwrap().push(ran);
            });
        }
    });
    _ = fs::remove_dir_all(&temp);
    let found = found.into_inner()?;
    let found: Vec<Vec<Ran>> = found.into_iter().collect::<Result<_, _>>()?;
    let found: Vec<Ran> = found.into_iter().flatten().collect();

    let mut counts = BTreeMap::<(&str, &str), usize>::new();
    for row in found.iter().flat_map(|x| &x.rows) {
        *counts.entry((row.kind, &row.why)).or_default() += row.count;
    }
    println!("{} sessions of {} programs", programs.len(), found.len());
    for ((kind, why), n) in counts {
        println!(
            "{n:6} {kind}: {}",
            if why.is_empty() { "the same" } else { why }
        );
    }
    let differs = found
        .iter()
        .flat_map(|x| x.rows.iter().map(move |y| (x, y)));
    let differs = differs.filter(|x| !x.1.why.is_empty() && x.1.kind != CHECKER);
    let lines = differs.map(|(x, y)| match PLACES.iter().any(|x| x.0 == y.kind) {
        true => format!("{} {} ({}): {}", x.id, y.name, y.count, y.why),
        false => format!("{} {}: {}", x.id, y.name, y.why),
    });
    let ids: BTreeSet<&str> = found.iter().map(|x| &*x.id).collect();
    hold(lines.collect(), &ids)
}

/// Holds the list to `lines`, which are of the programs `ids`.
fn hold(lines: BTreeSet<String>, ids: &BTreeSet<&str>) -> Result<(), Failed> {
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/differs.txt");
    let had = fs::read_to_string(&list).unwrap_or_default();
    let had = had.lines().map(String::from);
    let is_run = |x: &String| ids.contains(x.split(' ').next().unwrap_or_default());
    let (mut had, others): (BTreeSet<_>, BTreeSet<_>) = had.partition(is_run);
    if std::env::var_os("NOMI_LSP_UPDATE").is_some() {
        let all = others.union(&lines).map(|x| format!("{x}\n"));
        fs::write(&list, all.collect::<String>())?;
        had = lines.clone();
    }
    let gone = had.difference(&lines).map(|x| format!("- {x}"));
    let new = lines.difference(&had).map(|x| format!("+ {x}"));
    let changed: Vec<String> = gone.chain(new).collect();
    match changed.is_empty() {
        true => Ok(()),
        false => Err(format!("{}:\n{}", list.display(), changed.join("\n")).into()),
    }
}

/// The directories of the export's programs.
fn find(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Failed> {
    if dir.join("program.json").is_file() {
        out.push(dir.to_path_buf());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            find(&entry.path(), out)?;
        }
    }
    Ok(())
}

/// The programs that one server is asked about, one after another: those of a
/// directory whose files are all open, and else each by itself.
fn sessions(programs: Vec<PathBuf>) -> Result<Vec<Vec<PathBuf>>, Failed> {
    let mut out: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for dir in programs {
        let program: Value = serde_json::from_str(&fs::read_to_string(dir.join("program.json"))?)?;
        let is_shared = program["all"] == json!(true)
            && program["open"].is_null()
            && program["files"].is_null()
            && program["folder"].is_null()
            && program["no_related"].is_null();
        let key = match program["base"].as_str() {
            Some(base) if is_shared && !base.is_empty() => base.to_string(),
            _ => dir.display().to_string(),
        };
        out.entry(key).or_default().push(dir);
    }
    // The longest are begun first, so that none is left alone at the end.
    let mut out: Vec<Vec<PathBuf>> = out.into_values().collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.len()));
    Ok(out)
}

/// What came of a program's rows.
struct Ran {
    id: String,
    rows: Vec<Row>,
}

struct Row {
    kind: &'static str,
    /// What names it in the list, after the program.
    name: String,
    /// Why the answer is another than Go's, or "" when it is the same.
    why: String,
    /// How many rows this is.
    count: usize,
}

/// The rows of what the checker says, which are counted alone.
const CHECKER: &str = "diagnostics of the checker";

fn repository() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize().unwrap_or(root)
}

fn text(x: &Value) -> String {
    x.as_str().unwrap_or_default().to_string()
}

/// Opens the first of `programs`, and asks the rows of each.
fn run(programs: &[PathBuf], temp: &Path, library: &Arc<Library>) -> Result<Vec<Ran>, Failed> {
    let dir = &programs[0];
    let program: Value = serde_json::from_str(&fs::read_to_string(dir.join("program.json"))?)?;
    let base = text(&program["base"]);
    let root = match base.is_empty() {
        true => temp.to_path_buf(),
        false => repository().join(&base).canonicalize()?,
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
    client.ask(
        "initialize",
        json!({
            "rootUri": uri::of(&folder),
            "capabilities": {"textDocument": {"publishDiagnostics": publish}},
        }),
    )?;
    client.server.wait = LIMIT;
    if programs
        .iter()
        .any(|x| x.join("workspace_symbols.jsonl").exists())
    {
        // The server reads the folder, which only these rows need.
        client.tell("initialized", json!({}));
    }
    for (path, text) in &client.names.open.clone() {
        let document = json!({"uri": uri::of(&root.join(path)), "text": text});
        client.tell("textDocument/didOpen", json!({"textDocument": document}));
    }

    programs.iter().map(|dir| rows(&mut client, dir)).collect()
}

/// The rows of the program in `dir`, whose documents `client` has open.
fn rows(client: &mut Client, dir: &Path) -> Result<Ran, Failed> {
    let program: Value = serde_json::from_str(&fs::read_to_string(dir.join("program.json"))?)?;
    let root = client.names.root.clone();
    let main = text(&program["document"]);
    client.names.document = main.clone();
    let of_go = |kind: &str| -> Result<Vec<Value>, Failed> {
        let path = dir.join(format!("{kind}.jsonl"));
        if !path.exists() {
            return Ok(Vec::new());
        }
        let rows = fs::read_to_string(path)?;
        let rows = rows.lines().map(serde_json::from_str);
        Ok(rows.collect::<Result<_, _>>()?)
    };
    if let (Some(text), Some(sum)) = (client.names.open.get(&main), program["sha256"].as_str()) {
        let own = nomi_crypto::sha256(text.as_bytes()).into_iter();
        if own.map(|x| format!("{x:02x}")).collect::<String>() != sum {
            return Err("the export is of another source tree".into());
        }
    }

    let mut out = Ran {
        id: text(&program["id"]),
        rows: Vec::new(),
    };
    for (kind, method) in REQUESTS {
        for row in of_go(kind)? {
            let path = row["at"].as_str().unwrap_or(&main).to_string();
            let document = json!({"uri": uri::of(&root.join(&path))});
            let params = json!({"textDocument": document, "query": row["query"]});
            let answer = client.ask(method, params)?;
            let own = client.names.answer(kind, &path, &answer);
            let why = match own == row["answer"] {
                true => String::new(),
                false => why(kind, &own, &row["answer"]),
            };
            let at = row["at"].as_str().or(row["query"].as_str());
            let name = at.map_or(kind.to_string(), |x| format!("{kind} {x:?}"));
            out.rows.push(Row {
                kind,
                name,
                why,
                count: 1,
            });
        }
    }
    for (kind, method) in PLACES {
        let mut counts = BTreeMap::<String, usize>::new();
        for row in of_go(kind)? {
            let at = row["at"].as_str().unwrap_or_default();
            // A place in another file, or in a manifest, is no row of these.
            let Some(position) = client.names.position(at) else {
                continue;
            };
            let params = json!({
                "textDocument": {"uri": uri::of(&root.join(&main))},
                "position": position,
                "context": {"includeDeclaration": row["declaration"]},
                "newName": row["to"],
            });
            let own = match client.asked(method, params)? {
                Ok(answer) => client.names.places(kind, &answer),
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
                false => client.names.why(kind, &out.id, &row, &own, &of_go),
            };
            *counts.entry(why).or_default() += 1;
        }
        for (why, count) in counts {
            let name = kind.to_string();
            out.rows.push(Row {
                kind,
                name,
                why,
                count,
            });
        }
    }
    for row in of_go("diagnostics")? {
        let path = row["at"].as_str().unwrap_or(&main).to_string();
        if !path.ends_with(".nomi") {
            continue;
        }
        let answer = client.published(&uri::of(&root.join(&path)))?;
        let own = client.names.answer("diagnostics", &path, &answer);
        let of = |x: &Value, is_parsed: bool| {
            let all = x.as_array().into_iter().flatten();
            let is = |x: &&Value| x["source"] == "nomi" && x["severity"] == 1;
            let mut out: Vec<_> = all.filter(|x| is(x) == is_parsed).cloned().collect();
            out.sort_by_key(Value::to_string);
            Value::Array(out)
        };
        for (kind, is_parsed) in [("diagnostics", true), (CHECKER, false)] {
            let (own, of_go) = (of(&own, is_parsed), of(&row["answer"], is_parsed));
            let why = match own == of_go {
                true => String::new(),
                false => why(kind, &own, &of_go),
            };
            let name = match row["at"].as_str() {
                Some(at) => format!("{kind} {at:?}"),
                None => kind.to_string(),
            };
            out.rows.push(Row {
                kind,
                name,
                why,
                count: 1,
            });
        }
    }
    Ok(out)
}

/// An answer whose places are in the order of their text. A client reads
/// nothing in the order that a server gives them.
fn sorted(mut answer: Value) -> Value {
    if let Some(places) = answer.as_array_mut() {
        places.sort_by_key(Value::to_string);
    }
    answer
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

/// Why an answer is another than Go's.
fn why(kind: &str, own: &Value, of_go: &Value) -> String {
    if kind == CHECKER {
        return why_checker(own, of_go);
    }
    if *own == written_only(of_go) {
        return "Go has what it makes for a declaration, on a line the file does not have".into();
    }
    if kind == "diagnostics" {
        if let Some(why) = why_errors(own, of_go) {
            return why;
        }
    }
    if std::env::var_os("NOMI_LSP_SHOW").is_some() {
        println!("{kind}\n  own {own}\n  go  {of_go}");
    }
    "another answer".to_string()
}

/// What a difference in what the checker says is of. Go's is `CHECKER` too when
/// it is of a `dbg` or a `todo`, or in a manifest.
fn why_checker(own: &Value, of_go: &Value) -> String {
    if std::env::var("NOMI_LSP_SHOW").is_ok_and(|x| x == "checker") {
        println!("{CHECKER}\n  own {own}\n  go  {of_go}");
    }
    let texts = |all: &Value, field: &str| -> BTreeSet<String> {
        let all = all.as_array().into_iter().flatten();
        all.map(|x| format!("{} {}", x["message"], x[field]))
            .collect()
    };
    let of_tools = ["nomi-dbg", "nomi-todo"];
    let is_tools = |x: &&Value| x["source"].as_str().is_some_and(|x| of_tools.contains(&x));
    let left = of_go.as_array().into_iter().flatten();
    let left: Value = left.filter(|x| !is_tools(x)).cloned().collect();
    if *own == left {
        return "no warning of a dbg or a todo".into();
    }
    if texts(own, "") != texts(of_go, "") {
        return "another set of messages".into();
    }
    for field in ["range", "related", "severity", "code"] {
        if texts(own, field) != texts(of_go, field) {
            return format!("another {field}");
        }
    }
    "another".into()
}

/// The codes of the errors that come from lowering a program, and from running
/// its typed literals and the rules of its subtypes.
const LATER: [&str; 5] = [
    "invalid-literal",
    "literal-breaks-rule",
    "effect-not-allowed",
    "effect-not-declared",
    "not-supported-yet",
];

/// Why the errors under the parser's name are others than Go's, when each
/// difference is one that is known.
fn why_errors(own: &Value, of_go: &Value) -> Option<String> {
    let mut own = own.as_array()?.clone();
    let mut why = BTreeSet::new();
    for error in of_go.as_array()? {
        let ends = error["range"].as_str().and_then(|x| x.split_once('-'))?;
        let is_empty = ends.0 == ends.1;
        // Where Go shows what it knows no place for.
        let is_first = ends.0 == "1:1";
        let same = own.iter().position(|x| x == error).or_else(|| {
            let is_it = |x: &Value| x["message"] == error["message"] && x["code"] == error["code"];
            own.iter().position(|x| (is_empty || is_first) && is_it(x))
        });
        match (same, error["code"].as_str()) {
            (Some(at), _) if own[at] == *error => _ = own.remove(at),
            (Some(at), _) => {
                own.remove(at);
                why.insert(match is_empty {
                    true => "Go's range is empty",
                    false => "Go shows an error at the end of the text over its first word",
                });
            }
            (None, Some(code)) if LATER.contains(&code) => {
                why.insert("Go lowers the program and runs what its literals stand for too");
            }
            (None, _) => return None,
        }
    }
    let why: Vec<&str> = why.into_iter().collect();
    own.is_empty().then(|| why.join("; "))
}

/// Go's answer without the parts that no text is at. Go gives what it makes
/// for a `derive` or a `phrase` a line past every file's end.
fn written_only(answer: &Value) -> Value {
    let is_written = |x: &&Value| {
        let place = x["range"].as_str().or(x[0].as_str());
        let line = place.and_then(|x| x.split(':').next()?.parse::<u32>().ok());
        line.is_none_or(|x| x < 1 << 30)
    };
    let Some(items) = answer.as_array() else {
        return answer.clone();
    };
    items.iter().filter(is_written).cloned().collect()
}

struct Client {
    server: Server,
    messages: Receiver<Value>,
    kept: Vec<Value>,
    names: Names,
}

impl Client {
    fn tell(&mut self, method: &str, params: Value) {
        self.server.handle(rpc::notification(method, params));
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Failed> {
        let answer = self.asked(method, params)?;
        answer.map_err(|error| format!("{method}: {error}").into())
    }

    /// What the server answers, or its error.
    fn asked(&mut self, method: &str, params: Value) -> Result<Result<Value, Value>, Failed> {
        self.server.handle(rpc::request("asked", method, params));
        let mut said = self.next(|x| x["id"] == "asked")?;
        Ok(match said.get("error") {
            Some(error) => Err(error.clone()),
            None => Ok(said["result"].take()),
        })
    }

    /// What is first published for `uri`.
    fn published(&mut self, uri: &str) -> Result<Value, Failed> {
        let is_it = |x: &Value| {
            x["method"] == "textDocument/publishDiagnostics" && x["params"]["uri"] == uri
        };
        Ok(self.next(is_it)?["params"]["diagnostics"].clone())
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

/// Writes an answer as the export does: a place in bytes and from 1, and a
/// file by its path in the project.
struct Names {
    root: PathBuf,
    /// The file whose places are written without it.
    document: String,
    open: BTreeMap<String, String>,
    texts: RefCell<HashMap<String, Rc<str>>>,
    repository: PathBuf,
}

impl Names {
    fn answer(&self, kind: &str, path: &str, answer: &Value) -> Value {
        let Some(items) = answer.as_array() else {
            return Value::Null;
        };
        let text = self.text(path);
        let lines = Lines::new(&text);
        let range = |x: &Value| Value::from(written(&lines, x));
        let symbol = |x: &Value| {
            let uri = x["location"]["uri"].as_str().unwrap_or_default();
            let file = self.file(uri);
            let text = self.text(&file);
            let at = written(&Lines::new(&text), &x["location"]["range"]);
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
                let range = written(&lines, &x["range"]);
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
                let root = format!("{}/", self.root.display());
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
        let at = written(&Lines::new(&self.text(&file)), &location["range"]);
        match file == path {
            true => at,
            false => format!("{file}:{at}"),
        }
    }

    fn related(&self, path: &str, x: &Value) -> Value {
        json!([self.place(path, &x["location"]), x["message"]])
    }

    /// The position of `12:8` in the document.
    fn position(&self, at: &str) -> Option<Value> {
        let (line, col) = at.split_once(':')?;
        let pos = Pos::new(line.parse().ok()?, col.parse().ok()?);
        let at = Lines::new(self.open.get(&self.document)?).position(pos);
        Some(json!({"line": at.line, "character": at.character}))
    }

    /// An answer of one of [`PLACES`].
    fn places(&self, kind: &str, answer: &Value) -> Value {
        if kind == "prepare_rename" && !answer.is_null() {
            let range = written(&Lines::new(&self.text(&self.document)), &answer["range"]);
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
                let text = self.text(&self.document);
                let mark = if x["kind"] == json!(3) { "=" } else { "" };
                Value::from(written(&Lines::new(&text), &x["range"]) + mark)
            }
            _ => self.place(&self.document, x).into(),
        };
        items.map(one).collect()
    }

    /// Why the answer to `row` of the program `id` is another than Go's.
    fn why(&self, kind: &str, id: &str, row: &Value, own: &Value, of_go: &Value) -> String {
        let at = row["at"].as_str().unwrap_or_default();
        let text = self.open.get(&self.document).map_or("", |x| x);
        let place = at.split_once(':');
        let line = place.and_then(|x| x.0.parse::<usize>().ok());
        let line = text.lines().nth(line.unwrap_or(1) - 1).unwrap_or_default();
        let col = place.and_then(|x| x.1.parse::<usize>().ok()).unwrap_or(1);
        let token = line.get(col - 1..).unwrap_or_default();
        let word = token
            .split(|x: char| !x.is_alphanumeric() && x != '_')
            .next();
        let word = word.unwrap_or_default();
        let is_no_name = word.is_empty()
            || word == "_"
            || word.starts_with(|x: char| x.is_ascii_digit())
            || nomi_syntax::lexer::lex(word.as_bytes())[0].kind
                != nomi_syntax::token::TokenKind::Ident
                && !word.starts_with(char::is_uppercase);
        let is_self = |x: &Value| x.as_str().is_some_and(|x| x.starts_with(&format!("{at}-")));
        if kind == "definition"
            && is_no_name
            && of_go
                .as_array()
                .is_some_and(|x| x.len() == 1 && is_self(&x[0]))
        {
            return "Go answers a keyword, a literal and `_` with itself".into();
        }
        if std::env::var("NOMI_LSP_SHOW").is_ok_and(|x| x == kind || x == "places") {
            println!("{kind} {id} {at} | {line}\n  own {own}\n  go  {of_go}");
        }
        "another answer".to_string()
    }

    /// The text of a file, which is read once.
    fn text(&self, path: &str) -> Rc<str> {
        if let Some(text) = self.texts.borrow().get(path) {
            return text.clone();
        }
        let read = |x: PathBuf| fs::read_to_string(x).unwrap_or_default();
        let text: Rc<str> = match (self.open.get(path), path.strip_prefix("<std>/")) {
            (Some(text), _) => text.as_str().into(),
            (None, Some(name)) => read(self.repository.join("std").join(name)).into(),
            (None, None) => read(self.root.join(path)).into(),
        };
        self.texts
            .borrow_mut()
            .insert(path.to_string(), text.clone());
        text
    }

    /// What the export calls the file at `uri`.
    fn file(&self, uri: &str) -> String {
        let path = uri::path(uri).unwrap_or_default();
        let repository = &self.repository;
        for (root, name) in [
            (&self.root, ""),
            (&repository.join("std"), "<std>/"),
            (repository, "<root>/"),
        ] {
            if let Ok(below) = path.strip_prefix(root) {
                return format!("{name}{}", below.display());
            }
        }
        path.display().to_string()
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

/// `12:8-12:13`
fn written(lines: &Lines, range: &Value) -> String {
    let place = |x: &Value| {
        let number = |x: &Value| x.as_u64().unwrap_or_default() as u32;
        let at = Position {
            line: number(&x["line"]),
            character: number(&x["character"]),
        };
        let Pos { line, col } = lines.pos(at);
        format!("{line}:{col}")
    };
    format!("{}-{}", place(&range["start"]), place(&range["end"]))
}
