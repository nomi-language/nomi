//! Sessions with the server, as an editor has them.
//!
//! [`Session`] is the editor. Most sessions are with the binary, over its
//! standard streams. [`Session::here`] has the server in the test's own process,
//! for what is said once it has nothing left to do ([`Session::rest`]) and for
//! a request that does not wait. A test waits for a message, and never for a
//! time.
//!
//! The sessions that start here are of one kind of request each. The modules
//! have those of what comes between: [`edits`], [`disk`], [`manifests`],
//! [`lowered`], [`std_files`] and [`protocol`].

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use nomi_compile::load;
use nomi_lsp::library::Library;
use nomi_lsp::rpc::{self, Read};
use nomi_lsp::server::{Next, Server};
use nomi_lsp::uri;
use serde_json::{json, Value};

mod disk;
mod edits;
mod lowered;
mod manifests;
mod protocol;
mod std_files;

/// How long a message may take. Only a server that says nothing takes it.
const LIMIT: Duration = Duration::from_secs(60);

/// A folder with some files, which is gone when the test is done.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Folder {
        let name = format!("nomi-lsp-{}-{name}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(name));
        for (path, text) in files {
            folder.write(path, text);
        }
        folder
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn uri(&self, path: &str) -> String {
        uri::of(&self.0.join(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

/// Where the server runs.
enum Served {
    Binary(Child),
    Here(Box<Server>),
}

static LIBRARY: LazyLock<Arc<Library>> = LazyLock::new(|| Arc::new(Library::load()));

struct Session {
    server: Served,
    messages: Receiver<Value>,
    /// What was published last for each file.
    last: BTreeMap<String, Value>,
    /// What came while something else was waited for.
    kept: Vec<Value>,
    /// The diagnostics that `published` took last.
    shown: Value,
    asked: u32,
}

impl Session {
    /// A server that the client of `folder` has initialized.
    fn new(folder: &Path) -> Session {
        Session::start().of(folder)
    }

    /// The server in this process, for the client of `folder`. A request there
    /// waits as long as `wait` for the check of what was said before it.
    fn here(folder: &Path, wait: Duration) -> Session {
        let (out, messages) = channel();
        let mut server = Server::new(LIBRARY.clone(), out);
        server.wait = wait;
        Session::with(Served::Here(Box::new(server)), messages).of(folder)
    }

    fn of(mut self, folder: &Path) -> Session {
        let capabilities = json!({"workspace": {"semanticTokens": {"refreshSupport": true}}});
        let params = json!({"rootUri": uri::of(folder), "capabilities": capabilities});
        let said = self.ask("initialize", params).unwrap();
        assert_eq!(said["capabilities"]["textDocumentSync"]["change"], 1);
        self.tell("initialized", json!({}));
        let watch = self.next(|x| x["method"] == "client/registerCapability");
        self.send(json!({"jsonrpc": "2.0", "id": watch["id"], "result": null}));
        self
    }

    fn start() -> Session {
        let none: [(&str, &str); 0] = [];
        Session::started(none, None)
    }

    /// The binary, with the variables of `set`. The client reads nothing until
    /// the other end of `silence` is gone.
    fn started<V: AsRef<OsStr>>(
        set: impl IntoIterator<Item = (&'static str, V)>,
        silence: Option<Receiver<()>>,
    ) -> Session {
        let mut server = Command::new(env!("CARGO_BIN_EXE_nomi-lsp"))
            .envs(set)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut from = BufReader::new(server.stdout.take().unwrap());
        let (to, messages) = channel();
        std::thread::spawn(move || {
            silence.map(|x| x.recv());
            while let Ok(Read::Message(message)) = rpc::read(&mut from) {
                if to.send(message).is_err() {
                    return;
                }
            }
        });
        Session::with(Served::Binary(server), messages)
    }

    fn with(server: Served, messages: Receiver<Value>) -> Session {
        Session {
            server,
            messages,
            last: BTreeMap::new(),
            kept: Vec::new(),
            shown: Value::Null,
            asked: 0,
        }
    }

    fn binary(&mut self) -> &mut Child {
        match &mut self.server {
            Served::Binary(server) => server,
            Served::Here(_) => panic!("the server is in this process"),
        }
    }

    fn send(&mut self, message: Value) {
        match &mut self.server {
            Served::Binary(server) => {
                rpc::write(server.stdin.as_mut().unwrap(), &message).unwrap();
            }
            Served::Here(server) => assert_eq!(server.handle(message), Next::Read),
        }
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(rpc::notification(method, params));
    }

    /// Drops what came and was not asked for.
    fn drain(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            self.hear(&message);
        }
        self.kept.clear();
    }

    /// Takes what is published in `message`, if it is that.
    fn hear(&mut self, message: &Value) {
        if message["method"] == "textDocument/publishDiagnostics" {
            let params = &message["params"];
            let uri = params["uri"].as_str().unwrap().to_string();
            self.last.insert(uri, params["diagnostics"].clone());
        }
    }

    /// Waits until the server in this process has nothing left to do.
    fn rest(&mut self) {
        // Its answer comes once the files of the folder are read.
        self.ask("workspace/symbol", json!({"query": ""})).unwrap();
        let Served::Here(server) = &mut self.server else {
            panic!("only the server in this process says when it rests");
        };
        let wait = std::mem::replace(&mut server.wait, LIMIT);
        let rests = server.rest();
        server.wait = wait;
        assert!(rests, "the server comes to no rest");
        self.drain();
    }

    /// What was published last for `uri`, which may be nothing yet.
    fn last(&self, uri: &str) -> Vec<(u64, String)> {
        self.last.get(uri).map_or(Vec::new(), said)
    }

    fn next(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.kept.iter().position(&is_it) {
            return self.kept.remove(at);
        }
        loop {
            let message = self.messages.recv_timeout(LIMIT).expect("a message");
            self.hear(&message);
            if is_it(&message) {
                return message;
            }
            self.kept.push(message);
        }
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        let id = self.start_asking(method, params);
        self.answer(&id)
    }

    /// Sends a request, whose answer `answer` takes by the id.
    fn start_asking(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        let id = json!(self.asked);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// Asks about the place at `(line, character)` of a document, with `more`.
    fn ask_at(
        &mut self,
        method: &str,
        uri: &str,
        (line, character): (u32, u32),
        mut more: Value,
    ) -> Result<Value, Value> {
        more["textDocument"] = json!({"uri": uri});
        more["position"] = json!({"line": line, "character": character});
        self.ask(method, more)
    }

    fn answer(&mut self, id: &Value) -> Result<Value, Value> {
        let said = self.next(|x| x["id"] == *id && x.get("method").is_none());
        match said.get("error") {
            Some(error) => Err(error.clone()),
            None => Ok(said["result"].clone()),
        }
    }

    fn open(&mut self, uri: &str, text: &str) {
        let document = json!({"uri": uri, "languageId": "nomi", "version": 1, "text": text});
        self.tell("textDocument/didOpen", json!({"textDocument": document}));
    }

    /// Says that something else made (1), wrote (2) or deleted (3) `files`.
    fn on_disk(&mut self, files: &[(&str, u32)]) {
        let changes = files.iter().map(|x| json!({"uri": x.0, "type": x.1}));
        let changes: Vec<Value> = changes.collect();
        self.tell(
            "workspace/didChangeWatchedFiles",
            json!({"changes": changes}),
        );
    }

    fn edit(&mut self, uri: &str, text: &str) {
        let params = json!({
            "textDocument": {"uri": uri, "version": 2},
            "contentChanges": [{"text": text}],
        });
        self.tell("textDocument/didChange", params);
    }

    /// Waits until the server has nothing to do.
    fn settle(&mut self) {
        let id = self.binary().id().to_string();
        let used = || {
            let ps = Command::new("ps").args(["-o", "time=", "-p", &id]).output();
            ps.unwrap().stdout
        };
        let mut before = used();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let now = used();
            if now == before {
                return;
            }
            before = now;
        }
    }

    fn close(&mut self, uri: &str) {
        self.tell(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        );
    }

    /// The first line and the message of each error next published for `uri`.
    fn published(&mut self, uri: &str) -> Vec<(u64, String)> {
        let is_it = |x: &Value| {
            x["method"] == "textDocument/publishDiagnostics" && x["params"]["uri"] == uri
        };
        self.shown = self.next(is_it)["params"]["diagnostics"].take();
        said(&self.shown)
    }

    /// Waits until `uri` has the errors with these texts, in order.
    fn settles(&mut self, uri: &str, errors: &[(u64, &str)]) {
        let is_it = |x: &(u64, String), y: &(u64, &str)| x.0 == y.0 && x.1.contains(y.1);
        loop {
            let found = self.published(uri);
            let mut pairs = found.iter().zip(errors);
            if found.len() == errors.len() && pairs.all(|(x, y)| is_it(x, y)) {
                return;
            }
            eprintln!("{uri}: {found:?}");
        }
    }

    fn exit(mut self) -> i32 {
        self.tell("exit", Value::Null);
        self.binary().wait().unwrap().code().unwrap()
    }
}

/// The first line and the message of each of the `diagnostics`.
fn said(diagnostics: &Value) -> Vec<(u64, String)> {
    let one = |x: &Value| {
        let line = x["range"]["start"]["line"].as_u64().unwrap();
        (line, x["message"].as_str().unwrap().to_string())
    };
    diagnostics.as_array().unwrap().iter().map(one).collect()
}

/// The code of an answer that is an error.
fn code(answer: Result<Value, Value>) -> Option<i64> {
    answer.err()?["code"].as_i64()
}

const MAIN: &str =
    "import shapes.area\n\nfn main()\n    area(2) |> Int.to_string() |> io.print()\nend\n";
const SHAPES: &str = "pub fn area(side: Int) -> Int\n    side * side\nend\n";

#[test]
fn a_session() {
    let main = format!("import std::io\n{MAIN}");
    let folder = Folder::new("session", &[("main.nomi", &main), ("shapes.nomi", SHAPES)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::new(&folder.0);
    session.open(&at_main, &main);
    assert_eq!(session.published(&at_main), []);

    // An error in the text that the editor has and the disk does not. Its
    // column is after characters that are one unit and several bytes.
    let wrong = main.replace("area(2)", "\"é—\" |> area()");
    session.edit(&at_main, &wrong);
    let message = session.next(|x| x["method"] == "textDocument/publishDiagnostics");
    let found = message["params"]["diagnostics"][0].clone();
    assert_eq!(found["source"], "nomi-type", "{found}");
    let line: Vec<u16> = wrong.lines().nth(4).unwrap().encode_utf16().collect();
    let character = |x: &str| found["range"][x]["character"].as_u64().unwrap() as usize;
    let at = String::from_utf16(&line[character("start")..character("end")]).unwrap();
    assert!(at == "\"é—\"" || at.starts_with("area"), "{at}");
    session.edit(&at_main, &main);
    session.settles(&at_main, &[]);

    // An edit of one file reaches the other.
    session.open(&at_shapes, SHAPES);
    let changed = SHAPES.replace("area(", "area_of(");
    session.edit(&at_shapes, &changed);
    session.settles(&at_main, &[(1, "area")]);

    // The close leaves the disk's text.
    session.close(&at_shapes);
    session.settles(&at_main, &[]);
    assert_eq!(session.ask("shutdown", Value::Null), Ok(Value::Null));
    assert_eq!(code(session.ask("shutdown", Value::Null)), Some(-32600));
    assert_eq!(session.exit(), 0);
}

/// The edited file is published before its program is checked. That check has
/// not seen that `totals` uses the impl of `shows`, and leaves the import to
/// the one that has.
#[test]
fn an_edited_file_comes_first() {
    let main = "import\n    std::io\n    shows\n    things.Thing\n    totals.total\nend\n\nfn main()\n    io.print(total(Thing{size: 2}))\nend\n";
    let shows = "import things.Thing\n\nimpl Display for Thing\n    fn to_string(_: Thing) -> String\n        \"a thing\"\n    end\nend\n";
    let totals =
        "import things.Thing\n\npub fn total(thing: Thing) -> String\n    \"${thing}\"\nend\n";
    let folder = Folder::new(
        "first",
        &[
            ("main.nomi", main),
            ("shows.nomi", shows),
            ("things.nomi", "pub struct Thing\n    size: Int\nend\n"),
            ("totals.nomi", totals),
        ],
    );
    let at_main = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&at_main, main);
    assert_eq!(session.published(&at_main), []);

    session.edit(&at_main, &main.replace("size: 2", "size: True"));
    let found = session.published(&at_main);
    assert!(
        matches!(&found[..], [(8, x)] if x.contains("Bool")),
        "{found:?}"
    );
    session.settle();
    // The whole check finds the same, so nothing more is said.
    session.drain();
    assert!(session.kept.is_empty());

    // An import that no file needs is said once every file is checked, and
    // then stays while the file is edited.
    let unused = |x: &(u64, String)| x.1.contains("unused");
    let more = main.replace("    shows\n", "    shows\n    std::path\n    spare\n");
    folder.write("spare.nomi", "pub fn spare() -> Int\n    1\nend\n");
    session.edit(&at_main, &more);
    let found = session.published(&at_main);
    assert!(!found.iter().any(unused), "{found:?}");
    let found = session.published(&at_main);
    assert_eq!(found.iter().filter(|x| unused(x)).count(), 2, "{found:?}");
    session.settle();
    session.edit(&at_main, &format!("{more}\n"));
    let found = session.published(&at_main);
    assert_eq!(found.iter().filter(|x| unused(x)).count(), 2, "{found:?}");
}

/// What was published stays, so an edit that comes after it is answered by the
/// next that is published.
#[test]
fn a_file_with_no_error_is_published_once() {
    let folder = Folder::new("once", &[("shapes.nomi", SHAPES)]);
    let uri = folder.uri("shapes.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, SHAPES);
    assert_eq!(session.published(&uri), []);
    // The colors are asked for again when the file is lowered.
    session.next(|x| x["method"] == "workspace/semanticTokens/refresh");
    // The checker reads a request after all that it says of that.
    session
        .ask_at("textDocument/hover", &uri, (0, 8), json!({}))
        .unwrap();
    assert!(session.kept.is_empty(), "{:?}", session.kept);
}

#[test]
fn a_file_that_does_not_parse() {
    let main = format!("import std::io\n{MAIN}");
    let folder = Folder::new("broken", &[("main.nomi", &main), ("shapes.nomi", SHAPES)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::new(&folder.0);
    session.open(&at_main, &main);
    session.open(&at_shapes, SHAPES);
    session.settles(&at_main, &[]);
    session.settles(&at_shapes, &[]);

    // The other file is checked with what the parser reads of this one, and a
    // request reads that too.
    let broken = "pub fn half(side: Int) -> Int\n    side /\nend\n";
    session.edit(&at_shapes, &format!("{SHAPES}\n{broken}"));
    let found = session.published(&at_shapes);
    assert_eq!(found.len(), 1, "{found:?}");
    let wrong = main.replace("area(2)", "area(True)");
    session.edit(&at_main, &wrong);
    session.settles(&at_main, &[(4, "Int")]);
    let found = session.ask_at("textDocument/definition", &at_main, (4, 4), json!({}));
    assert_eq!(places(&found.unwrap()), [(at_shapes.clone(), 0, 7, 11)]);

    // One of which nothing parses has its own error, and declares nothing.
    let fresh = Folder::new(
        "fresh",
        &[("main.nomi", &main), ("shapes.nomi", "pub fn (\n")],
    );
    let (at_main, at_shapes) = (fresh.uri("main.nomi"), fresh.uri("shapes.nomi"));
    session.open(&at_main, &main);
    session.settles(&at_main, &[(1, "area")]);
    session.open(&at_shapes, "pub fn (\n");
    assert_eq!(session.published(&at_shapes).len(), 1);
    session.edit(&at_shapes, SHAPES);
    session.settles(&at_shapes, &[]);
}

/// The places of an answer: the file, the line, and the columns.
fn places(answer: &Value) -> Vec<(String, u64, u64, u64)> {
    let all = answer.as_array().into_iter().flatten();
    let all = all.map(|x| {
        let (start, end) = (&x["range"]["start"], &x["range"]["end"]);
        let number = |x: &Value| x.as_u64().unwrap();
        let uri = x["uri"].as_str().unwrap_or_default().to_string();
        let columns = (number(&start["character"]), number(&end["character"]));
        (uri, number(&start["line"]), columns.0, columns.1)
    });
    all.collect()
}

#[test]
fn the_places_of_a_name() {
    let main = format!("import std::io\n{MAIN}");
    let shapes = format!("{SHAPES}\npub fn volume(side: Int) -> Int\n    area(side) * side\nend\n");
    let folder = Folder::new("places", &[("main.nomi", &main), ("shapes.nomi", &shapes)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::new(&folder.0);
    session.open(&at_main, &main);

    // The other file is not open.
    let defined = (at_shapes.clone(), 0, 7, 11);
    let found = session.ask_at("textDocument/definition", &at_main, (4, 5), json!({}));
    assert_eq!(places(&found.unwrap()), std::slice::from_ref(&defined));
    let uses = [
        (at_main.clone(), 1, 14, 18),
        (at_main.clone(), 4, 4, 8),
        defined,
        (at_shapes.clone(), 5, 4, 8),
    ];
    let with = json!({"context": {"includeDeclaration": true}});
    let found = session.ask_at("textDocument/references", &at_main, (4, 5), with);
    assert_eq!(places(&found.unwrap()), uses);
    let found = session.ask_at(
        "textDocument/documentHighlight",
        &at_main,
        (4, 5),
        json!({}),
    );
    let here = [(String::new(), 1, 14, 18), (String::new(), 4, 4, 8)];
    assert_eq!(places(&found.unwrap()), here);

    // An answer is from the edit that was sent before the request.
    let moved = format!("// A line above.\n{main}");
    session.edit(&at_main, &moved);
    let found = session.ask_at(
        "textDocument/documentHighlight",
        &at_main,
        (5, 5),
        json!({}),
    );
    let here = [(String::new(), 2, 14, 18), (String::new(), 5, 4, 8)];
    assert_eq!(places(&found.unwrap()), here);

    // A rename has the same places, and takes no name that is there already.
    let to = |x: &str| json!({"newName": x});
    let found = session.ask_at("textDocument/rename", &at_main, (5, 5), to("surface"));
    let changes = found.unwrap()["changes"].clone();
    let lines = |uri: &str| {
        places(&changes[uri])
            .iter()
            .map(|x| x.1)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (lines(&at_main), lines(&at_shapes)),
        (vec![2, 5], vec![0, 5])
    );
    assert_eq!(changes[&at_main][0]["newText"], "surface");
    let found = session.ask_at("textDocument/rename", &at_main, (5, 5), to("volume"));
    let why = found.unwrap_err()["message"].clone();
    let expected =
        "'area' cannot be renamed to 'volume', which is a name here already, at shapes.nomi:5:8";
    assert_eq!(why, expected);
    let found = session.ask_at("textDocument/prepareRename", &at_main, (5, 20), json!({}));
    let why = found.unwrap_err()["message"].clone();
    assert_eq!(why, "'to_string' is declared in the standard library");
}

#[test]
fn what_a_place_says() {
    let folder = Folder::new("hover", &[("main.nomi", MAIN), ("shapes.nomi", SHAPES)]);
    let uri = folder.uri("main.nomi");
    let line = MAIN.lines().position(|x| x.contains("area(")).unwrap() as u32;
    let text = MAIN.lines().nth(line as usize).unwrap();
    let name = text.find("area(").unwrap() as u32;
    let mut session = Session::new(&folder.0);
    session.open(&uri, MAIN);
    let found = session.ask_at("textDocument/hover", &uri, (line, name), json!({}));
    let found = found.unwrap();
    assert_eq!(found["contents"]["kind"], "markdown");
    let says = found["contents"]["value"].as_str().unwrap();
    assert!(
        says.starts_with("```nomi\nfn area(side: Int) -> Int\n```"),
        "{says}"
    );
    let range = json!({
        "start": {"line": line, "character": name},
        "end": {"line": line, "character": name + 4},
    });
    assert_eq!(found["range"], range);
    let place = (line, name + 5);
    let found = session.ask_at("textDocument/signatureHelp", &uri, place, json!({}));
    let found = found.unwrap();
    assert_eq!(found["signatures"][0]["label"], "fn area(side: Int) -> Int");
    assert_eq!(found["activeParameter"], 0);
    // Nothing is there.
    let found = session.ask_at("textDocument/hover", &uri, (line, 0), json!({}));
    assert_eq!(found, Ok(Value::Null));
}

#[test]
fn what_can_be_changed() {
    let main = MAIN.replace("area(2)", "cube(2)");
    let files = [("main.nomi", &*main), ("shapes.nomi", SHAPES)];
    let folder = Folder::new("actions", &files);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, &main);
    let is_it = |x: &Value| {
        let params = &x["params"];
        let shown = params["diagnostics"].as_array();
        params["uri"] == *uri && shown.is_some_and(|x| x.len() == 3)
    };
    let shown = session.next(is_it)["params"]["diagnostics"].take();
    let mut ask = |place: (u32, u32), diagnostics: &Value, only: Value| {
        let place = json!({"line": place.0, "character": place.1});
        let params = json!({
            "textDocument": {"uri": uri},
            "range": {"start": place, "end": place},
            "context": {"diagnostics": diagnostics, "only": only},
        });
        let found = session.ask("textDocument/codeAction", params).unwrap();
        found.as_array().cloned().unwrap_or_default()
    };
    let titles = |all: &[Value]| -> Vec<String> {
        let all = all.iter().map(|x| x["title"].as_str().unwrap().into());
        all.collect()
    };

    // A fix names the diagnostic it is for, and not the other one.
    let found = ask((3, 5), &shown, json!(["quickfix"]));
    let fix = |title: &str| found.iter().find(|x| x["title"] == title).unwrap();
    let of = |title: &str| {
        let of = fix(title)["diagnostics"].as_array().unwrap();
        of.iter()
            .map(|x| x["message"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let generated = of("Generate function 'cube'");
    assert!(
        matches!(&generated[..], [x] if x.contains("cube")),
        "{generated:?}"
    );
    let removed = of("Remove unused import");
    assert!(
        matches!(&removed[..], [x] if x.contains("area")),
        "{removed:?}"
    );
    let edits = &fix("Generate function 'cube'")["edit"]["changes"][&uri];
    let text = "\nfn cube(arg1: Int) -> Int\n    todo\nend\n";
    assert_eq!(edits[0]["newText"], text);

    // No diagnostic, and one kind of action.
    let found = ask((0, 0), &json!([]), json!(["quickfix"]));
    assert_eq!(titles(&found), [""; 0]);
    let found = ask((3, 5), &json!([]), json!(["refactor"]));
    assert!(
        titles(&found).contains(&"Convert from pipe".to_string()),
        "{found:?}"
    );
    let found = ask((3, 5), &json!([]), json!(["source.organizeImports"]));
    assert_eq!(titles(&found), ["Organize imports"]);
}

/// What takes several lines is offered in code, and not in a doc example, whose
/// lines each start as a comment's do. It is so in a file that parses and in one
/// that does not yet.
#[test]
fn a_change_of_a_doc_example_stays_in_its_comment() {
    let whole = r#"pub struct Even
    n: Int

    pub fn double(even: Even) -> Int
        even.n * 2
    end

    /// An even number.
    //! assert Even.of(3) == Err("odd")
    //
    pub fn of(n: Int) -> Result<Even, String>
        if Int.odd?(n) then return Err("odd")
        Ok(Even{n:})
    end
end
"#;
    let half = whole.replace("even.n * 2", "case even\n        end");
    let folder = Folder::new("examples", &[("main.nomi", whole)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, whole);
    let mut offered = |text: &str, before: &str| {
        let lines = text.lines().zip(0..);
        let (line, number) = lines.into_iter().find(|x| x.0.contains(before)).unwrap();
        let place = json!({"line": number, "character": line.find("Err(").unwrap()});
        let more = json!({
            "range": {"start": place, "end": place},
            "context": {"diagnostics": [], "only": ["refactor.rewrite"]},
        });
        session.edit(&uri, text);
        let found = session.ask_at("textDocument/codeAction", &uri, (number, 0), more);
        let found = found.unwrap().as_array().cloned().unwrap_or_default();
        let mut titles = found.iter().map(|x| x["title"].as_str().unwrap());
        titles.any(|x| x == "Pattern match on the result of Err")
    };
    assert!(offered(whole, "then return Err("));
    assert!(!offered(whole, "//! assert"));
    assert!(!offered(&half, "//! assert"));
}

#[test]
fn the_plural_forms_of_a_phrase() {
    let text = "phrase items(count: Int) `{$count} items`\n\nfn main()\n    _ = items\nend\n";
    let folder = Folder::new("plurals", &[("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, text);
    let place = json!({"line": 0, "character": 30});
    let more = json!({
        "range": {"start": place, "end": place},
        "context": {"diagnostics": [], "only": ["refactor.rewrite"]},
    });
    let found = session.ask_at("textDocument/codeAction", &uri, (0, 30), more);
    let found = found.unwrap();
    assert_eq!(found[0]["title"], "Add plural forms for `$count`");
    let arms = "`\n    .input {$count :integer}\n    .match $count\n    \
                one {{{$count} items}}\n    * {{{$count} items}}\n    `";
    assert_eq!(found[0]["edit"]["changes"][&uri][0]["newText"], arms);
}

/// The tokens of `uri`, each its line, column, length and type.
fn tokens(session: &mut Session, uri: &str) -> Vec<(u64, u64, u64, u64)> {
    let params = json!({"textDocument": {"uri": uri}});
    let answer = session.ask("textDocument/semanticTokens/full", params);
    let data = answer.unwrap()["data"].clone();
    let data = data.as_array().unwrap().iter().map(|x| x.as_u64().unwrap());
    let data: Vec<u64> = data.collect();
    let (mut line, mut column) = (0, 0);
    let one = |x: &[u64; 5]| {
        column = if x[0] > 0 { x[1] } else { column + x[1] };
        line += x[0];
        (line, column, x[2], x[3])
    };
    data.as_chunks::<5>().0.iter().map(one).collect()
}

/// The effects of a call, the names that act and the errors that only the
/// lowered program has come behind the check, and go with the text.
#[test]
fn what_a_program_says_once_it_is_lowered() {
    let manifest =
        "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[effects.self]\neffects = []\n";
    let text = "import\n    std::calendar.Date\n    std::io\nend\n\nfn greet()\n    io.print(\"hi\")\nend\n\nfn main()\n    greet()\n    _ = Date\"2026-02-30\"\nend\n";
    let folder = Folder::new("lowered", &[("nomi.toml", manifest), ("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    let hover = |session: &mut Session, place: (u32, u32)| {
        let found = session.ask_at("textDocument/hover", &uri, place, json!({}));
        let found = found.unwrap()["contents"]["value"].clone();
        found.as_str().unwrap_or_default().to_string()
    };
    let refresh = |x: &Value| x["method"] == "workspace/semanticTokens/refresh";
    session.open(&uri, text);
    session.settles(&uri, &[]);
    let errors = [(11, "2026-02-30"), (6, "std::io")];
    session.next(refresh);
    session.settles(&uri, &errors[..]);
    let has = "Has effects: `std::io`, which `nomi.toml` does not allow in";
    assert!(hover(&mut session, (6, 8)).contains(has));
    let of_main = hover(&mut session, (9, 4));
    assert!(of_main.contains("`std::io` through `greet`"), "{of_main}");
    let acting = |session: &mut Session| {
        let params = json!({"textDocument": {"uri": uri}});
        let answer = session.ask("textDocument/semanticTokens/full", params);
        let data = answer.unwrap()["data"].clone();
        let modifiers = data.as_array().unwrap().iter().skip(4).step_by(5);
        modifiers.filter(|x| x.as_u64() == Some(4)).count()
    };
    // `greet`, its `io.print`, `main` and its `greet`.
    assert_eq!(acting(&mut session), 4);

    // They are of the text that was lowered.
    let pure = text
        .replace("    std::io\n", "")
        .replace("io.print(\"hi\")", "_ = 1")
        .replace("02-30", "02-28");
    session.edit(&uri, &pure);
    assert_eq!(acting(&mut session), 0);
    session.next(refresh);
    session.settles(&uri, &[]);
    assert!(!hover(&mut session, (8, 4)).contains("Has effects"));
}

#[test]
fn the_colors_of_names() {
    let folder = Folder::new("tokens", &[("main.nomi", MAIN), ("shapes.nomi", SHAPES)]);
    let (at_main, at_shapes) = (folder.uri("main.nomi"), folder.uri("shapes.nomi"));
    let mut session = Session::new(&folder.0);
    session.open(&at_main, MAIN);
    let (function, parameter) = (0, 6);
    let line = MAIN.lines().position(|x| x.contains("area(")).unwrap();
    let column = MAIN.lines().nth(line).unwrap().find("area(").unwrap();
    let call = (line as u64, column as u64, 4, function);
    assert!(tokens(&mut session, &at_main).contains(&call));
    session.open(&at_shapes, SHAPES);
    session.settle();

    // The tokens after an edit are those of the edit, and those of another
    // file are of what the edit makes of it.
    let renamed = SHAPES
        .replace("(side: Int)", "(length: Int)")
        .replace("side", "length");
    session.edit(&at_shapes, &format!("// A line above.\n{renamed}"));
    let found = tokens(&mut session, &at_shapes);
    assert!(found.contains(&(1, 7, 4, function)), "{found:?}");
    assert!(found.contains(&(1, 12, 6, parameter)), "{found:?}");
    session.edit(&at_shapes, "// Nothing.\n");
    assert_eq!(tokens(&mut session, &at_shapes), []);
    assert!(!tokens(&mut session, &at_main).contains(&call));
}

/// The hints on the lines of `range`, each its line, column and label.
fn hints(session: &mut Session, uri: &str, range: (u32, u32)) -> Vec<(u64, u64, String)> {
    let params = json!({
        "textDocument": {"uri": uri},
        "range": {
            "start": {"line": range.0, "character": 0},
            "end": {"line": range.1, "character": 0},
        },
    });
    let answer = session.ask("textDocument/inlayHint", params).unwrap();
    let one = |x: &Value| {
        let at = |of: &str| x["position"][of].as_u64().unwrap();
        let label = x["label"].as_str().unwrap().to_string();
        (at("line"), at("character"), label)
    };
    answer.as_array().unwrap().iter().map(one).collect()
}

const AREAS: &str = "fn area(side: Int, by: Int) -> Int
    total = side * by
    total
end

fn areas(sides: List<Int>) -> List<Int>
    sides
    |> Iter.map(fn x -> area(x, 2))
    |> Iter.to_list()
end
";

#[test]
fn what_stands_between_the_code() {
    let folder = Folder::new("hints", &[("main.nomi", AREAS)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, AREAS);
    let of = |line, column, label: &str| (line, column, label.to_string());
    let expected = [
        of(1, 9, ": Int"),
        of(7, 16, "f:"),
        of(7, 20, ": Int"),
        of(7, 29, "side:"),
        of(7, 32, "by:"),
        of(7, 35, "Iter<Int>"),
    ];
    let all = hints(&mut session, &uri, (0, 9));
    assert_eq!(all, expected);
    assert_eq!(hints(&mut session, &uri, (0, 3)), all[..1]);

    // The hints after an edit are those of the edit.
    session.edit(&uri, &format!("// A line above.\n{AREAS}"));
    assert_eq!(hints(&mut session, &uri, (0, 3)), [of(2, 9, ": Int")]);

    // An editor is told to ask again when the user turns some off.
    let set = json!({"inlayHints": {"parameterNames": false, "pipeTypes": false}});
    let params = json!({"settings": {"nomi": set}});
    session.tell("workspace/didChangeConfiguration", params);
    session.next(|x| x["method"] == "workspace/inlayHint/refresh");
    let types = [of(2, 9, ": Int"), of(8, 20, ": Int")];
    assert_eq!(hints(&mut session, &uri, (0, 10)), types);
}

#[test]
fn the_values_of_a_paused_program() {
    let folder = Folder::new("values", &[("main.nomi", AREAS)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, AREAS);
    let at = |line| json!({"line": line, "character": 0});
    let mut ask = |line: u32| {
        let params = json!({
            "textDocument": {"uri": uri},
            "range": {"start": at(0), "end": at(9)},
            "context": {"frameId": 1, "stoppedLocation": {"start": at(line), "end": at(line)}},
        });
        let answer = session.ask("textDocument/inlineValue", params).unwrap();
        let one = |x: &Value| {
            assert_eq!(x["caseSensitiveLookup"], true);
            let line = x["range"]["start"]["line"].as_u64().unwrap();
            (line, x["variableName"].as_str().unwrap().to_string())
        };
        answer
            .as_array()
            .unwrap()
            .iter()
            .map(one)
            .collect::<Vec<_>>()
    };
    let of = |line, name: &str| (line, name.to_string());
    let names = [
        of(0, "side"),
        of(0, "by"),
        of(1, "total"),
        of(1, "side"),
        of(1, "by"),
    ];
    assert_eq!(ask(1), names);
    // Nothing of a function that the program is not in.
    assert_eq!(ask(6), [of(5, "sides"), of(6, "sides")]);
    assert_eq!(ask(4), []);
}

/// A text that does not parse, a word that an import would bring from a file
/// that nothing imports yet, and the documentation that comes when it is asked
/// for.
#[test]
fn what_can_be_typed() {
    const OTHER: &str = "/// Twice `n`.\npub fn doubled(n: Int) -> Int\n    n + n\nend\n";
    let text = "fn main()\n    dou\nend\n";
    let folder = Folder::new("completion", &[("main.nomi", text), ("other.nomi", OTHER)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, text);
    let items = |session: &mut Session, place| {
        let found = session.ask_at("textDocument/completion", &uri, place, json!({}));
        found.unwrap()["items"].as_array().unwrap().clone()
    };
    let found = items(&mut session, (1, 7));
    let doubled = found.iter().find(|x| x["label"] == "other.doubled");
    let doubled = doubled.unwrap();
    assert_eq!(
        doubled["detail"],
        "fn doubled(n: Int) -> Int (import other)"
    );
    assert_eq!(doubled["textEdit"]["newText"], "other.doubled");
    let edit = &doubled["additionalTextEdits"][0];
    assert_eq!(edit["newText"], "import other\n\n");
    assert_eq!(edit["range"]["start"], json!({"line": 0, "character": 0}));
    assert!(doubled["documentation"].is_null());
    let said = session.ask("completionItem/resolve", doubled.clone());
    let doc = json!({"kind": "markdown", "value": "Twice `n`."});
    assert_eq!(said.unwrap()["documentation"], doc);
    // After a `.` that nothing follows.
    session.edit(&uri, "import other\n\nfn main()\n    other.\nend\n");
    let found = items(&mut session, (3, 10));
    let labels: Vec<&Value> = found.iter().map(|x| &x["label"]).collect();
    assert_eq!(labels, ["doubled"]);
}

/// The labels of what completes at a place.
fn labels(session: &mut Session, uri: &str, place: (u32, u32)) -> Vec<String> {
    let found = session.ask_at("textDocument/completion", uri, place, json!({}));
    let found = found.unwrap();
    let items = found["items"].as_array().into_iter().flatten();
    items.map(|x| x["label"].as_str().unwrap().into()).collect()
}

/// A manifest and a catalog that are typed and not saved.
#[test]
fn what_can_be_typed_beside_the_source() {
    let cart = "pub phrase greeting(name: String) `Hello, {$name}!`\n\npub phrase bye() `Bye`\n";
    let catalog = "[greeting]\nsource = \"Hello, {$name}!\"\ntext = \"Hej, {$\"\n";
    let manifest = "[package]\nname = \"shop\"\n\n[i18n]\nlocales = [\"en\", \"pl\"]\n";
    let folder = Folder::new(
        "beside",
        &[
            ("cart.nomi", cart),
            ("locales/pl/cart.toml", ""),
            ("nomi.toml", manifest),
        ],
    );
    let (at_catalog, at_manifest) = (folder.uri("locales/pl/cart.toml"), folder.uri("nomi.toml"));
    let mut session = Session::new(&folder.0);
    session.open(&at_catalog, catalog);
    assert_eq!(labels(&mut session, &at_catalog, (2, 15)), ["name"]);
    session.edit(&at_catalog, &format!("{catalog}\n["));
    assert_eq!(labels(&mut session, &at_catalog, (4, 1)), ["bye"]);

    session.open(&at_manifest, manifest);
    let typed = format!("{manifest}\n[effects.self]\neffects = [\"std::f");
    session.edit(&at_manifest, &typed);
    let found = labels(&mut session, &at_manifest, (7, 19));
    assert!(found.contains(&"std::fs".to_string()), "{found:?}");
    assert!(labels(&mut session, &at_manifest, (1, 8)).is_empty());
}

/// A project does not load while the directory of a dependency is not there.
#[test]
fn what_can_be_typed_without_a_dependency() {
    let main = "import std::io\n\nfn main()\n    io.pri\nend\n";
    let manifest = "[package]\nname = \"shop\"\n\n[dependencies]\nsql = { dir = \"../none\" }\n";
    let files = [("main.nomi", main), ("nomi.toml", manifest)];
    let folder = Folder::new("missing", &files);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, main);
    assert_eq!(labels(&mut session, &uri, (3, 10)), ["print", "eprint"]);
}

#[test]
fn the_calls_of_a_function() {
    let main = format!("import std::io\n{MAIN}");
    let folder = Folder::new("calls", &[("main.nomi", &main), ("shapes.nomi", SHAPES)]);
    let at_main = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&at_main, &main);
    let found = session.ask_at(
        "textDocument/prepareCallHierarchy",
        &at_main,
        (4, 5),
        json!({}),
    );
    let item = found.unwrap()[0].clone();
    assert_eq!(
        (&item["name"], &item["detail"]),
        (&json!("area"), &json!("(side: Int) -> Int"))
    );
    let found = session.ask("callHierarchy/incomingCalls", json!({"item": item}));
    let call = found.unwrap()[0].clone();
    assert_eq!(call["from"]["name"], "main");
    assert_eq!(
        call["fromRanges"][0]["start"],
        json!({"line": 4, "character": 4})
    );
    let found = session.ask("callHierarchy/outgoingCalls", json!({"item": call["from"]}));
    let found = found.unwrap();
    let names = found.as_array().unwrap().iter().map(|x| &x["to"]["name"]);
    assert_eq!(names.collect::<Vec<_>>(), ["area", "to_string", "print"]);
}

#[test]
fn a_file_that_gets_another_name() {
    let main = "import\n    std::io\n    shapes\nend\n\nfn main()\n    io.print(\"${shapes.area(2)}\")\nend\n";
    let folder = Folder::new("moved", &[("main.nomi", main), ("shapes.nomi", SHAPES)]);
    let at_main = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&at_main, main);
    let file =
        json!({"oldUri": folder.uri("shapes.nomi"), "newUri": folder.uri("forms/flat.nomi")});
    let found = session.ask("workspace/willRenameFiles", json!({"files": [file]}));
    let edits = found.unwrap()["changes"][&at_main].clone();
    let texts = edits.as_array().unwrap().iter().map(|x| &x["newText"]);
    assert_eq!(texts.collect::<Vec<_>>(), ["forms::flat", "flat"]);
    let ends: Vec<_> = places(&edits).iter().map(|x| (x.1, x.2, x.3)).collect();
    assert_eq!(ends, [(2, 4, 10), (6, 16, 22)]);
}

#[test]
fn a_catalog_and_a_place_beside() {
    let cart = "/// Greets.\npub phrase greeting(name: String) `Hello, {$name}!`\n";
    let catalog = "[greeting]\nsource = '''Hi, {$name}!'''\ntext = '''Hej, {$name}!'''\n";
    let main = "import\n    std::io\n    cart\nend\n\nfn main()\n    io.print(Phrase.format(cart.greeting(\"Anna\"), Locale\"pl\"))\nend\n";
    let manifest = "[package]\nname = \"shop\"\nentry_points = [\"main\"]\n\n[i18n]\nlocales = [\"en\", \"pl\"]\n";
    let folder = Folder::new(
        "catalog",
        &[
            ("cart.nomi", cart),
            ("locales/pl/cart.toml", catalog),
            ("main.nomi", main),
            ("nomi.toml", manifest),
        ],
    );
    let (at_cart, at_catalog) = (folder.uri("cart.nomi"), folder.uri("locales/pl/cart.toml"));
    let mut session = Session::new(&folder.0);
    session.open(&at_cart, cart);
    session.settles(&at_cart, &[]);
    session.settles(&at_catalog, &[(1, "older English text")]);
    session.edit(&at_cart, &cart.replace("Hello", "Hi"));
    session.settles(&at_catalog, &[]);

    // This client does not say that it shows the places beside an error.
    let wrong = "fn one() -> Int\n    True\nend\n";
    session.edit(&at_cart, wrong);
    session.settles(
        &at_cart,
        &[(1, "note: the return type is declared here (cart.nomi:1:13)")],
    );
}

/// A catalog that no Nomi file reads says so at its first line.
#[test]
fn a_catalog_that_nothing_reads_says_so() {
    let cart = "/// Greets.\npub phrase greeting(name: String) `Hello, {$name}!`\n";
    let catalog = "[greeting]\nsource = '''Hello, {$name}!'''\ntext = '''Hej, {$name}!'''\n";
    let manifest = "[package]\nname = \"shop\"\n\n[i18n]\nlocales = [\"en\", \"pl\"]\n";
    let folder = Folder::new(
        "unread",
        &[
            ("cart.nomi", cart),
            ("locales/pl/cart.toml", catalog),
            ("locales/pl/gone.toml", catalog),
            ("locales/de/cart.toml", catalog),
            ("nomi.toml", manifest),
        ],
    );
    let at_cart = folder.uri("cart.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&at_cart, cart);
    session.settles(&folder.uri("locales/de/cart.toml"), &[(0, "locales")]);
    session.settles(&folder.uri("locales/pl/gone.toml"), &[(0, "gone.nomi")]);
}

/// The fixes that the document at `uri` gets at the line `line` for what was
/// taken last.
fn fixes(session: &mut Session, uri: &str, line: u32) -> Vec<Value> {
    let place = json!({"line": line, "character": 0});
    let more = json!({
        "range": {"start": place, "end": place},
        "context": {"diagnostics": session.shown, "only": ["quickfix"]},
    });
    let found = session.ask_at("textDocument/codeAction", uri, (line, 0), more);
    found.unwrap().as_array().cloned().unwrap_or_default()
}

/// A manifest that is open counts before it is saved, and says which names of
/// its lists nothing needs.
#[test]
fn a_manifest_is_a_document() {
    let manifest = "[package]\nname = \"app\"\nentry_points = [\"main\"]\n\n[effects.self]\neffects = [\"std::io\"]\n";
    let main = "import std::io\n\nfn main()\n    io.print(\"hi\")\nend\n";
    let folder = Folder::new("manifest", &[("nomi.toml", manifest), ("main.nomi", main)]);
    let (at_main, at_manifest) = (folder.uri("main.nomi"), folder.uri("nomi.toml"));
    let mut session = Session::new(&folder.0);
    session.open(&at_main, main);
    session.open(&at_manifest, manifest);
    session.settles(&at_manifest, &[]);

    let wrong = manifest.replace("effects.self", "effect.self");
    session.edit(&at_manifest, &wrong);
    session.settles(&at_manifest, &[(4, "effect")]);
    session.settles(&at_main, &[(0, "nomi.toml:5: ")]);

    let more = manifest.replace("\"std::io\"", "\"std::io\", \"std::fs\"");
    session.edit(&at_manifest, &more);
    session.settles(&at_main, &[]);
    session.settles(
        &at_manifest,
        &[(5, "nothing in this package's own code has")],
    );
    let hover = session.ask_at("textDocument/hover", &at_manifest, (5, 14), json!({}));
    let hover = hover.unwrap()["contents"]["value"].to_string();
    assert!(hover.contains("main.nomi:4:5"), "{hover}");
    let uses = session.ask_at("textDocument/references", &at_manifest, (5, 14), json!({}));
    assert_eq!(uses.unwrap()[0]["uri"], at_main);

    // A call that the list does not allow has the edit of the manifest.
    let none = manifest.replace("\"std::io\"", "");
    session.edit(&at_manifest, &none);
    session.settles(&at_main, &[(3, "std::io")]);
    let found = fixes(&mut session, &at_main, 3);
    assert_eq!(
        found[0]["title"], "Allow std::io for this package in nomi.toml",
        "{found:?}"
    );
    let edits = &found[0]["edit"]["changes"][&at_manifest];
    assert_eq!(edits[0]["newText"], "effects = [\"std::io\"]\n");
}

#[test]
fn a_catalog_is_a_document() {
    let cart = "/// Greets.\npub phrase greeting(name: String) `Hello, {$name}!`\n\nfn main()\n    _ = greeting(\"Anna\")\nend\n";
    let catalog = "[greeting]\nsource = '''Hi, {$name}!'''\ntext = '''Hej, {$name}!'''\n";
    let manifest = "[package]\nname = \"shop\"\nentry_points = [\"main\"]\n\n[i18n]\nlocales = [\"en\", \"pl\"]\n";
    let files = [
        ("main.nomi", cart),
        ("locales/pl/main.toml", catalog),
        ("nomi.toml", manifest),
    ];
    let folder = Folder::new("catalog-open", &files);
    let (at_cart, at_catalog) = (folder.uri("main.nomi"), folder.uri("locales/pl/main.toml"));
    let mut session = Session::new(&folder.0);
    session.open(&at_cart, cart);
    session.open(&at_catalog, catalog);
    session.settles(&at_catalog, &[(1, "older English text")]);
    let (parameter, column) = (6, 17);
    assert!(tokens(&mut session, &at_catalog).contains(&(1, column, 5, parameter)));
    let hover = session.ask_at("textDocument/hover", &at_catalog, (0, 2), json!({}));
    let hover = hover.unwrap()["contents"]["value"].to_string();
    assert!(hover.contains("phrase greeting(name: String)") && hover.contains("Greets."));
    let found = fixes(&mut session, &at_catalog, 1);
    let title = "Mark the pl translation of `greeting` current";
    assert_eq!(found[0]["title"], title, "{found:?}");
    session.edit(&at_catalog, &catalog.replace("Hi", "Hello"));
    session.settles(&at_catalog, &[]);

    // A phrase that the catalog lacks gets an entry in it.
    session.edit(&at_catalog, "");
    session.settles(&at_cart, &[(1, "pl: `greeting` has no translation")]);
    let found = fixes(&mut session, &at_cart, 1);
    let title = "Add the pl translation of `greeting` to locales/pl/main.toml";
    assert_eq!(found[0]["title"], title, "{found:?}");
    let entry = catalog.replace("Hej", "Hello").replace("Hi", "Hello");
    let edits = &found[0]["edit"]["changes"][&at_catalog];
    assert_eq!(edits[0]["newText"], entry);
}

#[test]
fn the_closed_files_of_the_folder() {
    let main = "fn main()\n    area(2)\nend\n";
    let folder = Folder::new(
        "closed",
        &[("other.nomi", "fn f() -> Int\n    True\nend\n")],
    );
    folder.write("_old/skipped.nomi", "fn (");
    let (other, late) = (folder.uri("other.nomi"), folder.uri("main.nomi"));
    let mut session = Session::new(&folder.0);
    session.settles(&other, &[(1, "Int")]);

    // What another program writes.
    folder.write("main.nomi", main);
    let created = json!({"changes": [{"uri": late, "type": 1}]});
    session.tell("workspace/didChangeWatchedFiles", created);
    session.settles(&late, &[(1, "area")]);
    let found = session
        .ask("workspace/symbol", json!({"query": "MN"}))
        .unwrap();
    assert_eq!(found[0]["name"], "main");
    fs::remove_file(folder.0.join("main.nomi")).unwrap();
    let deleted = json!({"changes": [{"uri": late, "type": 3}]});
    session.tell("workspace/didChangeWatchedFiles", deleted);
    session.settles(&late, &[]);
    let kept = session.kept.iter().map(Value::to_string);
    assert!(!kept.into_iter().any(|x| x.contains("skipped")));
}

#[test]
fn what_a_client_does_wrong() {
    let mut session = Session::start();
    let early = session.ask("textDocument/hover", json!({}));
    assert_eq!(code(early), Some(-32002));
    session
        .ask("initialize", json!({"capabilities": {}}))
        .unwrap();
    assert_eq!(code(session.ask("initialize", json!({}))), Some(-32600));
    assert_eq!(code(session.ask("nomi/none", json!({}))), Some(-32601));
    let nothing = json!({"textDocument": {"uri": "file:///not/open.nomi"}});
    let answer = session.ask("textDocument/documentSymbol", nothing);
    assert_eq!(answer, Ok(Value::Null));

    let body = b"Content-Length: 3\r\n\r\n{,}";
    session
        .binary()
        .stdin
        .as_mut()
        .unwrap()
        .write_all(body)
        .unwrap();
    assert_eq!(code(session.answer(&Value::Null)), Some(-32700));

    // A request is answered once, taken back or not.
    let text = "fn f() -> Int\n    1\nend\n".repeat(2000);
    session.open("untitled:a", &text);
    let params = json!({"textDocument": {"uri": "untitled:a"}});
    session.asked += 1;
    let id = json!(session.asked);
    let method = "textDocument/formatting";
    session.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    session.tell("$/cancelRequest", json!({"id": id}));
    let answer = session.answer(&id);
    assert!(matches!(code(answer), None | Some(-32800)));
    // The client leaves with no `shutdown`.
    assert_eq!(session.exit(), 1);
}

/// How long an edit's diagnostics take in a large project, which
/// `NOMI_LSP_PROJECT` names. The time is from the edit's being sent to the
/// answer's being read, and has the 50 ms that an edit waits.
#[test]
fn what_an_edit_costs() {
    let Some(project) = std::env::var_os("NOMI_LSP_PROJECT") else {
        return;
    };
    let project = Path::new(&project);
    let library = Library::load();
    let check = |path: &Path| {
        let at = Instant::now();
        let read = load::program(&library.sources, path);
        let loaded = read.unwrap_or_else(|_| panic!("{} is read", path.display()));
        let took = at.elapsed();
        let own = |file| loaded.paths.contains_key(&file);
        let program = nomi_check::check_bodies_of(&loaded.sources, own);
        assert!(program.diagnostics.is_empty());
        let all = at.elapsed();
        println!(
            "{} files: read in {took:?}, checked in {:?}",
            loaded.paths.len(),
            all - took
        );
    };
    let one = std::env::temp_dir().join(format!("nomi-lsp-{}-one.nomi", std::process::id()));
    fs::write(&one, "fn main()\n    _ = 1\nend\n").unwrap();
    for _ in 0..3 {
        check(&one);
        check(&project.join("main.nomi"));
    }
    fs::remove_file(&one).unwrap();

    let started = Instant::now();
    let mut session = Session::new(project);
    let hub_body = "(n: Int) -> Int\n    n + 1\n";
    let mut opened = Vec::new();
    for path in ["main.nomi", "core/util.nomi"] {
        let (uri, text) = (
            uri::of(&project.join(path)),
            fs::read_to_string(project.join(path)).unwrap(),
        );
        session.open(&uri, &text);
        assert_eq!(session.published(&uri), []);
        println!("{:?} until {path} is published", started.elapsed());
        opened.push((uri, text));
    }
    session.settle();
    println!("{:?} until the folder is checked", started.elapsed());
    let [(main, main_text), (hub, hub_text)] = &opened[..] else {
        unreachable!()
    };
    for (what, uri, text, old, new) in [
        (
            "a body of the entry",
            main,
            main_text,
            "total = 0\n",
            "total = N\n",
        ),
        (
            "a body of a hub",
            hub,
            hub_text,
            hub_body,
            "(n: Int) -> Int\n    n + N\n",
        ),
        (
            "a signature of a hub",
            hub,
            hub_text,
            hub_body,
            "(n: Int, extra: Int = N) -> Int\n    n + extra + 1\n",
        ),
    ] {
        assert!(text.contains(old), "{what} is in the text");
        for is_settled in [true, false] {
            let (mut took, mut whole, mut lowered) = (Vec::new(), Vec::new(), Vec::new());
            let mut colors = Vec::new();
            for n in 2..11 {
                if is_settled {
                    session.settle();
                }
                let new = new.replace('N', &n.to_string());
                session.drain();
                let sent = Instant::now();
                session.edit(uri, &text.replacen(old, &new, 1));
                if !is_settled {
                    // An editor asks for them right after an edit.
                    assert_ne!(tokens(&mut session, uri), []);
                    colors.push(sent.elapsed());
                }
                assert_eq!(session.published(uri), []);
                took.push(sent.elapsed());
                if is_settled {
                    // It waits for the whole program.
                    let place = (0, 0);
                    let answer = session.ask_at("textDocument/definition", uri, place, json!({}));
                    answer.unwrap();
                    whole.push(sent.elapsed());
                    if uri == main {
                        // The colors are asked for again once it is lowered,
                        // which begins 400 ms after the edit. Nothing in the
                        // hub acts, so its colors stay.
                        session.next(|x| x["method"] == "workspace/semanticTokens/refresh");
                        lowered.push(sent.elapsed());
                    }
                }
            }
            took.sort();
            whole.sort();
            lowered.sort();
            let after = if is_settled {
                "at rest"
            } else {
                "one after another"
            };
            println!("{what}, {after}: median {:?}, most {:?}", took[4], took[8]);
            colors.sort();
            if let [.., most] = colors[..] {
                println!("  and its tokens: median {:?}, most {most:?}", colors[4]);
            }
            if is_settled {
                println!(
                    "  and its program: median {:?}, most {:?}",
                    whole[4], whole[8]
                );
            }
            if let [.., most] = lowered[..] {
                println!("  and its effects: median {:?}, most {most:?}", lowered[4]);
            }
        }
        session.edit(uri, text);
        assert_eq!(session.published(uri), []);
    }
    let id = session.binary().id().to_string();
    let ps = Command::new("ps").args(["-o", "rss=", "-p", &id]).output();
    let memory = String::from_utf8(ps.unwrap().stdout).unwrap();
    println!("the server has {} KB", memory.trim());
}

/// The functions of the interfaces that the `where` of a function gives its
/// type parameter.
#[test]
fn what_can_follow_a_type_parameter() {
    let text = "fn show<T>(x: T) -> List<String> where T: Display\n    T.\nend\n";
    let folder = Folder::new("bounds", &[("main.nomi", text)]);
    let uri = folder.uri("main.nomi");
    let mut session = Session::new(&folder.0);
    session.open(&uri, text);
    assert_eq!(labels(&mut session, &uri, (1, 6)), ["to_string"]);
}
