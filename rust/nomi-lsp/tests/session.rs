//! Sessions with the binary, over its standard streams, as an editor has them.

use std::fs;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use nomi_compile::load;
use nomi_lsp::library::Library;
use nomi_lsp::rpc::{self, Read};
use nomi_lsp::uri;
use serde_json::{json, Value};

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

struct Session {
    server: Child,
    messages: Receiver<Value>,
    /// What came while something else was waited for.
    kept: Vec<Value>,
    asked: u32,
}

impl Session {
    /// A server that the client of `folder` has initialized.
    fn new(folder: &Path) -> Session {
        let mut session = Session::start();
        let params = json!({"rootUri": uri::of(folder), "capabilities": {}});
        let said = session.ask("initialize", params).unwrap();
        assert_eq!(said["capabilities"]["textDocumentSync"]["change"], 1);
        session.tell("initialized", json!({}));
        let watch = session.next(|x| x["method"] == "client/registerCapability");
        session.send(json!({"jsonrpc": "2.0", "id": watch["id"], "result": null}));
        session
    }

    fn start() -> Session {
        let mut server = Command::new(env!("CARGO_BIN_EXE_nomi-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut from = BufReader::new(server.stdout.take().unwrap());
        let (to, messages) = channel();
        std::thread::spawn(move || {
            while let Ok(Read::Message(message)) = rpc::read(&mut from) {
                if to.send(message).is_err() {
                    return;
                }
            }
        });
        Session {
            server,
            messages,
            kept: Vec::new(),
            asked: 0,
        }
    }

    fn send(&mut self, message: Value) {
        rpc::write(self.server.stdin.as_mut().unwrap(), &message).unwrap();
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.send(rpc::notification(method, params));
    }

    /// Drops what came and was not asked for.
    fn drain(&mut self) {
        self.kept.clear();
        while self.messages.try_recv().is_ok() {}
    }

    fn next(&mut self, is_it: impl Fn(&Value) -> bool) -> Value {
        if let Some(at) = self.kept.iter().position(&is_it) {
            return self.kept.remove(at);
        }
        loop {
            let message = self.messages.recv_timeout(LIMIT).expect("a message");
            if is_it(&message) {
                return message;
            }
            self.kept.push(message);
        }
    }

    fn ask(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        self.asked += 1;
        let id = json!(self.asked);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.answer(&id)
    }

    fn answer(&mut self, id: &Value) -> Result<Value, Value> {
        let said = self.next(|x| x["id"] == *id && x.get("method").is_none());
        match said.get("error") {
            Some(error) => Err(error["code"].clone()),
            None => Ok(said["result"].clone()),
        }
    }

    fn open(&mut self, uri: &str, text: &str) {
        let document = json!({"uri": uri, "languageId": "nomi", "version": 1, "text": text});
        self.tell("textDocument/didOpen", json!({"textDocument": document}));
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
        let id = self.server.id().to_string();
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
        let message = self.next(is_it);
        let found = message["params"]["diagnostics"].as_array().unwrap();
        let one = |x: &Value| {
            let line = x["range"]["start"]["line"].as_u64().unwrap();
            (line, x["message"].as_str().unwrap().to_string())
        };
        found.iter().map(one).collect()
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
        self.server.wait().unwrap().code().unwrap()
    }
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
    assert_eq!(session.ask("shutdown", Value::Null), Err(json!(-32600)));
    assert_eq!(session.exit(), 0);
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

    // The other file is checked with what this one said before.
    session.edit(
        &at_shapes,
        "pub fn area(side: Int) -> Int\n    side *\nend\n",
    );
    let found = session.published(&at_shapes);
    assert_eq!(found.len(), 1, "{found:?}");
    let wrong = main.replace("area(2)", "area(True)");
    session.edit(&at_main, &wrong);
    session.settles(&at_main, &[(4, "Int")]);

    // One that never parsed has its own errors, and its program none.
    let fresh = Folder::new(
        "fresh",
        &[("main.nomi", &main), ("shapes.nomi", "pub fn (\n")],
    );
    let (at_main, at_shapes) = (fresh.uri("main.nomi"), fresh.uri("shapes.nomi"));
    session.open(&at_main, &main);
    session.settles(&at_main, &[]);
    session.open(&at_shapes, "pub fn (\n");
    assert_eq!(session.published(&at_shapes).len(), 1);
    session.edit(&at_shapes, SHAPES);
    session.settles(&at_shapes, &[]);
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
    assert_eq!(early, Err(json!(-32002)));
    session
        .ask("initialize", json!({"capabilities": {}}))
        .unwrap();
    assert_eq!(session.ask("initialize", json!({})), Err(json!(-32600)));
    assert_eq!(session.ask("nomi/none", json!({})), Err(json!(-32601)));
    let nothing = json!({"textDocument": {"uri": "file:///not/open.nomi"}});
    let answer = session.ask("textDocument/documentSymbol", nothing);
    assert_eq!(answer, Ok(Value::Null));

    let body = b"Content-Length: 3\r\n\r\n{,}";
    session
        .server
        .stdin
        .as_mut()
        .unwrap()
        .write_all(body)
        .unwrap();
    assert_eq!(session.answer(&Value::Null), Err(json!(-32700)));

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
    assert!(answer.is_ok() || answer == Err(json!(-32800)), "{answer:?}");
    // The client leaves with no `shutdown`.
    assert_eq!(session.exit(), 1);
}

/// How long an edit's diagnostics take in a large project, which
/// `NOMI_LSP_PROJECT` names. `TestWriteGeneratedProject`
/// (`internal/projectgen`) writes it. The time is from the edit's being sent
/// to the answer's being read, and has the 50 ms that an edit waits.
#[test]
fn what_an_edit_costs() {
    let Some(project) = std::env::var_os("NOMI_LSP_PROJECT") else {
        return;
    };
    let project = Path::new(&project);
    let library = Library::load().map_err(|x| x.to_string()).unwrap();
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
            let mut took = Vec::new();
            for n in 2..11 {
                if is_settled {
                    session.settle();
                }
                let new = new.replace('N', &n.to_string());
                session.drain();
                let sent = Instant::now();
                session.edit(uri, &text.replacen(old, &new, 1));
                assert_eq!(session.published(uri), []);
                took.push(sent.elapsed());
            }
            took.sort();
            let after = if is_settled {
                "at rest"
            } else {
                "one after another"
            };
            println!("{what}, {after}: median {:?}, most {:?}", took[4], took[8]);
        }
        session.edit(uri, text);
        assert_eq!(session.published(uri), []);
    }
}
