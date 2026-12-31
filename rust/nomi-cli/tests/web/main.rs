//! `nomi build --web` and `nomi run --web`: the folder that a build writes,
//! what its programs do under Node, and the server.
//!
//! Node runs a folder's own `nomi.js` in a worker, by the harness that the Go
//! command's folders have (`cmd/nomi/testdata/web/harness.mjs`). It gives Node
//! a browser's `Worker`, and a `fetch` that reads files.
//!
//! `NOMI_ENGINE_WEB` names the engine's module. Without it the tests build this
//! workspace's, which needs Rust's `wasm32-wasip1`: with no such target they
//! check nothing, and say so. The one under Node says so too with no `node`.
//!
//! The server listens on this machine alone, and no browser is opened.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const HELLO: &str = r#"import std::io

fn main()
    io.write("What is your name? ")
    case io.read_line()
        Ok(Some(name)) -> io.print("Hello, ${name}! héllo ✓")
        _ -> io.print("no name")
    end
end
"#;

const STARTUP: &str = r#"import std::io

struct App
    name: String
end

fn boot(startup: Startup) -> Result<App, String>
    io.print(Startup.args(startup))
    io.print(Map.get(Startup.env(startup), "NAME"))
    Ok(App{name: "app"})
end

fn main()
    io.print("main ran")
end
"#;

const TRAP: &str = r#"import std::io

fn main()
    zero = String.length("")
    io.print("dividing")
    io.print("${100 / must NonZeroInt.option_from(zero)}")
end
"#;

const SPIN: &str = "fn main()
    _ = Iter.loop(0, fn n -> n + 1)
end
";

const FILE: &str = r#"import
    std::fs
    std::io
end

fn main() -> Result<Unit, io.Error>
    text = try fs.read_text("data.txt")
    try fs.write_text("out/shout.txt", String.uppercase(text))
    io.print(text)
    Ok(Unit)
end
"#;

const TASKS: &str = r#"import
    std::duration.Duration
    std::io
    std::timer
end

fn main()
    timer.sleep(Duration.milliseconds(20))
    io.print("slept")
end
"#;

const DRAW: &str = "import
    std::canvas
    std::picture
end

fn main()
    picture.circle(60) |> picture.fill(.Yellow) |> canvas.show()
end
";

const SERVES: &str = r#"import
    std::io
    std::net
end

fn main()
    case net.dial("127.0.0.1:1")
        Ok(_) -> io.print("connected")
        Err(why) -> io.print(why)
    end
end
"#;

const GAME: &str = r#"import std::io
import std::json.{FromJson, ToJson}

struct Game
    word: String
    guesses: List<String>
end

derive ToJson for Game
derive FromJson for Game

enum Outcome
    Won
    Playing {left: Int}
end

derive ToJson for Outcome
derive FromJson for Outcome

once words = loaded()

fn loaded() -> List<String>
    io.print("loading the words")
    ["pipeline"]
end

export fn new_game(n: Int) -> Game
    Game{word: must Iter.get(words, n), guesses: []}
end

export fn guess(game: Game, letter: String) -> Game
    {..game, guesses: [letter, ..game.guesses]}
end

export fn outcome(game: Game) -> Outcome
    Outcome.Playing{left: 6 - Iter.count(game.guesses)}
end

export fn add(a: Int, name: Int) -> Int
    a + name
end

export fn nothing()
    io.print("called")
end
"#;

const BOTH: &str = r#"import std::io

struct App
    name: String
end

fn boot(startup: Startup) -> Result<App, String>
    case Startup.args(startup)
        [] -> Ok(App{name: "app"})
        _ -> Err("no arguments")
    end
end

fn main()
    io.print("main ran")
end

export fn name() -> String
    App.name
end
"#;

const FAILS: &str = "fn main() -> Result<Unit, String>
    Err(\"no setup\")
end

export fn one() -> Int
    1
end
";

const EXPORTS_SERVE: &str = r#"import std::net

export fn dial?() -> Bool
    case net.dial("127.0.0.1:1")
        Ok(_) -> True
        Err(_) -> False
    end
end
"#;

/// The engine's module, or None when it cannot be built here.
fn engine() -> Option<&'static Path> {
    static ENGINE: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        if let Some(engine) = std::env::var_os("NOMI_ENGINE_WEB") {
            return Some(engine.into());
        }
        let root = Command::new("rustc").args(["--print", "sysroot"]).output();
        let root = String::from_utf8(root.ok()?.stdout).ok()?;
        if !Path::new(root.trim())
            .join("lib/rustlib/wasm32-wasip1")
            .is_dir()
        {
            return None;
        }
        let made = Path::new(env!("CARGO_BIN_EXE_nomi-rs"));
        let target = made.ancestors().nth(2).expect("a target directory");
        let mut cargo = Command::new(env!("CARGO"));
        cargo
            .args(["build", "--quiet", "--manifest-path"])
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.toml"))
            .args(["-p", "nomi-page", "--target", "wasm32-wasip1"])
            .arg("--target-dir")
            .arg(target);
        let mut profile = "debug";
        if cfg!(debug_assertions) {
            // With none of it, a program's frames are too many for the stack.
            cargo.env("CARGO_PROFILE_DEV_OPT_LEVEL", "1");
        } else {
            cargo.arg("--release");
            profile = "release";
        }
        assert!(cargo.status().expect("cargo runs").success());
        let dir = target.join("wasm32-wasip1").join(profile);
        Some(dir.join("nomi-engine-web.wasm"))
    });
    let engine = ENGINE.as_deref();
    if engine.is_none() {
        println!("no wasm32-wasip1 to build the engine for, so this checks nothing");
    }
    engine
}

/// A directory of a test's own, which is removed after it.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("web-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir.canonicalize().unwrap())
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
    }

    fn nomi(&self, engine: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nomi-rs"));
        for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"] {
            command.env(name, self.0.join(".home"));
        }
        command.env("NOMI_ENGINE_WEB", engine);
        command.env("NOMI_ARTIFACT_CACHE", "off");
        command.env("NOMI_BROWSER", "none");
        command.env_remove("NAME").args(args).current_dir(&self.0);
        command
    }

    /// What a command prints to standard error, and its status.
    fn does(&self, engine: &Path, args: &[&str]) -> (i32, String) {
        let Output { status, stderr, .. } = self.nomi(engine, args).output().unwrap();
        let said = String::from_utf8(stderr).unwrap();
        (status.code().unwrap(), said)
    }

    /// The path of every file below `name`.
    fn files(&self, name: &str) -> BTreeSet<String> {
        let root = self.0.join(name);
        let (mut out, mut dirs) = (BTreeSet::new(), vec![root.clone()]);
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else {
                    let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
                    out.insert(name.replace('\\', "/"));
                }
            }
        }
        out
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What a build writes.
const WRITTEN: [&str; 11] = [
    "app.wasm",
    "engine/display.mjs",
    "engine/frame.mjs",
    "engine/module.mjs",
    "engine/pads.mjs",
    "engine/program.mjs",
    "engine/wasi.mjs",
    "engine/webassembly.mjs",
    "index.html",
    "nomi.d.ts",
    "nomi.js",
];

#[test]
fn a_build_writes_a_folder_that_is_whole() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new("folder");
    dir.write("hello.nomi", HELLO);
    dir.write("draw.nomi", DRAW);
    dir.write("web/img/logo.svg", "<svg/>");
    dir.write("web/about.html", "<p>about</p>");
    dir.write("web/.env", "SECRET=1");
    dir.write("site/_headers", "/*");
    let built = dir.does(engine, &["build", "--web", "hello.nomi", "-o", "site"]);
    assert_eq!(built, (0, String::new()));
    let mut want: BTreeSet<_> = WRITTEN.map(String::from).into();
    want.extend(["_headers", "about.html", "img/logo.svg"].map(String::from));
    assert_eq!(dir.files("site"), want);

    // `app.wasm` is the engine, and then a section that ends the file.
    let app = std::fs::read(dir.0.join("site/app.wasm")).unwrap();
    let module = std::fs::read(engine).unwrap();
    let section = app.strip_prefix(&*module).expect("the engine is first");
    assert_eq!(section[0], 0);
    let at = section.windows(10).position(|x| x == b"nomi.image");
    assert!(at.is_some_and(|at| at < 8), "{at:?}");

    // Each script that one of them names is there.
    for name in WRITTEN.iter().filter(|x| x.ends_with("js")) {
        let text = dir.read(&format!("site/{name}"));
        for line in text.lines().filter(|x| x.starts_with("import ")) {
            let from = line.split('"').nth(1).unwrap();
            let base = Path::new(name).parent().unwrap();
            let named = base.join(from.trim_start_matches("./"));
            let named = named.to_str().unwrap().replace('\\', "/");
            assert!(WRITTEN.contains(&&*named), "{name} imports {from}");
        }
    }
    let page = dir.read("site/index.html");
    assert!(page.contains("<title>hello</title>"), "{page}");
    assert!(!page.contains("<canvas>") && !page.contains("__nomi"));

    // A program that draws has a canvas. With no `-o` it is named for its file.
    let built = dir.does(engine, &["build", "--web", "--static=web/img", "draw.nomi"]);
    assert_eq!(built, (0, String::new()));
    assert!(dir
        .read("draw-web/index.html")
        .contains("<canvas></canvas>"));
    assert!(dir.files("draw-web").contains("logo.svg"));
}

#[test]
fn a_build_refuses_what_a_page_cannot_have() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new("refusals");
    for (name, text) in [
        ("hello.nomi", HELLO),
        ("serves.nomi", SERVES),
        ("dials.nomi", EXPORTS_SERVE),
        ("file", ""),
        ("mine/nomi.js", "mine"),
        ("plain/index.html", "plain"),
    ] {
        dir.write(name, text);
    }
    let had = dir.files("");
    for (args, want) in [
        (&["hello.nomi", "--static", "none"][..], "nomi build --web: --static none: no such folder\n"),
        (&["hello.nomi", "--static", "file"], "nomi build --web: --static file is a file; it takes a folder\n"),
        (&["hello.nomi", "--static", "mine"], "nomi build --web: mine/nomi.js: the build writes nomi.js, so a static file cannot have that name\n"),
        (&["hello.nomi", "--static", "plain", "-o", "plain/out"], "nomi build --web: the output folder plain/out is inside the static folder plain; name another with -o\n"),
        (&["hello.nomi", "-o", "file"], "nomi build: --web writes a folder, and file is a file\n"),
        (&["serves.nomi"], "nomi build --web: this program opens network connections, which a js/wasm module cannot do:
  serves.nomi:7:18: `net.dial` calls `http/host.dial_with` (reached from fn main)
hint: pass --allow-unsupported connect to build anyway; the calls then answer Err(.Unsupported{...})\n"),
        (&["dials.nomi"], "nomi build --web: this program opens network connections, which a js/wasm module cannot do:
  dials.nomi:4:18: `net.dial` calls `http/host.dial_with` (reached from fn dial?)
hint: pass --allow-unsupported connect to build anyway; the calls then answer Err(.Unsupported{...})\n"),
    ] {
        let args = [&["build", "--web"], args].concat();
        assert_eq!(dir.does(engine, &args), (1, want.to_string()), "{args:?}");
    }
    let none = dir.0.join("none.wasm");
    let (status, said) = dir.does(&none, &["build", "--web", "hello.nomi"]);
    assert!(
        status == 1 && said.starts_with("nomi build: NOMI_ENGINE_WEB="),
        "{said}"
    );
    // With none anywhere, it says how the module is built.
    let mut command = dir.nomi(engine, &["build", "--web", "hello.nomi"]);
    command.env_remove("NOMI_ENGINE_WEB").env("PATH", "");
    let Output { status, stderr, .. } = command.output().unwrap();
    let said = String::from_utf8(stderr).unwrap();
    assert_eq!(status.code(), Some(1));
    let how = "--target wasm32-wasip1 -p nomi-page`, which needs `rustup target add wasm32-wasip1`";
    assert!(said.contains(how), "{said}");
    assert_eq!(dir.files(""), had);
}

/// Whether there is a Node to run a folder.
fn has_node() -> bool {
    let node = Command::new("node").arg("--version").output();
    let has = node.is_ok_and(|x| x.status.success());
    if !has {
        println!("no node on PATH, so this checks nothing");
    }
    has
}

/// What `harness`, a script that takes one argument of JSON, answers.
fn harnessed(harness: &str, asked: Value) -> Value {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../cmd/nomi/testdata/web");
    let ran = Command::new("node")
        .arg(Path::new(dir).join(harness))
        .arg(asked.to_string())
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{errors}");
    serde_json::from_slice(&ran.stdout).unwrap()
}

/// A page calls what a program exports, by `load` in the folder's `nomi.js`,
/// and `nomi.d.ts` has the type of each call.
#[test]
fn a_page_calls_exported_functions() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new("calls");
    for (name, text) in [("game", GAME), ("both", BOTH), ("fails", FAILS)] {
        let file = format!("{name}.nomi");
        dir.write(&file, text);
        let said = dir.does(engine, &["build", "--web", &file]);
        assert_eq!(said, (0, String::new()), "{name}");
    }
    let declared = dir.read("game-web/nomi.d.ts");
    for want in [
        "written by `nomi build --web` for game.nomi:",
        "export interface Game {\n  word: string;\n  guesses: string[];\n}\n",
        r#"export type Outcome = "Won" | { Playing: { left: number | bigint } };"#,
        r#"  call(name: "new_game", n: number | bigint): Promise<Game>;"#,
        r#"  call(name: "guess", game: Game, letter: string): Promise<Game>;"#,
        r#"  call(name: "add", a: number | bigint, name_: number | bigint): Promise<number | bigint>;"#,
        r#"  call(name: "nothing"): Promise<void>;"#,
        "export function load(url: string | URL, options?: NomiLoadOptions): Promise<NomiProgram>;",
    ] {
        assert!(declared.contains(want), "{want}\n{declared}");
    }
    assert!(!declared.contains("unknown"), "{declared}");
    if !has_node() {
        return;
    }
    let load = |name: &str, calls: Value| json!({ "folder": dir.0.join(format!("{name}-web")), "calls": calls, "closeThenCall": true });
    let new = json!({ "word": "pipeline", "guesses": ["e"] });
    let ran = harnessed(
        "load-harness.mjs",
        json!({ "loads": [
            load("game", json!([
                ["new_game", 0], ["guess", new, "p"], ["outcome", new], ["new_game", 4],
                ["nope"], ["add", 1], ["add", 1, "2"], ["nothing"], ["add", 40, 2], ["new_game", 0],
            ])),
            load("both", json!([["name"]])),
            load("fails", json!([["one"]])),
        ] }),
    );
    let game = &ran[0];
    assert_eq!(game["error"], "", "{game}");
    let results = game["results"].as_array().unwrap();
    let value = |i: usize| &results[i]["value"];
    let start = json!({ "word": "pipeline", "guesses": [] });
    assert_eq!(value(0), &start);
    assert_eq!(value(1)["guesses"], json!(["p", "e"]));
    assert_eq!(value(2), &json!({ "Playing": { "left": 5 } }));
    let why = |i: usize| results[i]["error"].as_str().unwrap_or_default();
    assert!(why(3).contains("found nothing"), "{}", results[3]);
    assert_eq!(why(4), "no exported function `nope`; the exported functions are add, guess, new_game, nothing, outcome");
    let add = "`add(a: Int, name: Int) -> Int`";
    assert_eq!(
        why(5),
        format!("{add} takes 2 arguments, and was called with 1")
    );
    assert_eq!(
        why(6),
        format!("argument `name` of {add}: expected Int, got string")
    );
    assert_eq!(results[7], json!({ "undefined": true }));
    assert_eq!((value(8), value(9)), (&json!(42), &start));
    // The words are loaded by the first call alone.
    assert_eq!(game["stdout"], "loading the words\ncalled\n");
    assert_eq!(
        game["exports"][3],
        json!({
            "name": "add",
            "params": [{ "name": "a", "type": "Int" }, { "name": "name", "type": "Int" }],
            "result": "Int",
            "signature": "add(a: Int, name: Int) -> Int",
        })
    );
    assert_eq!(game["afterClose"], "the program was closed");
    let both = (&ran[1]["stdout"], &ran[1]["results"]);
    assert_eq!(both, (&json!("main ran\n"), &json!([{ "value": "app" }])));
    assert_eq!(ran[2]["error"], "error: no setup");
}

#[test]
fn a_program_runs_from_its_folder() {
    let Some(engine) = engine() else { return };
    if !has_node() {
        return;
    }
    let dir = Dir::new("node");
    for (name, text) in [
        ("hello", HELLO),
        ("startup", STARTUP),
        ("trap", TRAP),
        ("spin", SPIN),
        ("file", FILE),
        ("tasks", TASKS),
        ("draw", DRAW),
        ("serves", SERVES),
    ] {
        dir.write(&format!("{name}.nomi"), text);
        let file = format!("{name}.nomi");
        let args = ["build", "--web", &file, "--allow-unsupported", "connect"];
        let said = dir.does(engine, &args);
        let want = match name {
            "file" => "nomi build --web: this program uses files; in the browser it sees only the files run's \"files\" option gives it\n",
            _ => "",
        };
        assert_eq!(said, (0, want.to_string()), "{name}");
    }
    let run = |name: &str, more: Value| {
        let mut run = json!({ "folder": dir.0.join(format!("{name}-web")) });
        run.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        run
    };
    let runs = [
        run("hello", json!({ "stdin": "Ada\n" })),
        run("hello", json!({ "stdinLines": ["Bo"] })),
        run("hello", json!({})),
        run(
            "hello",
            json!({ "stdin": "Cy\n", "worker": false, "contentType": "application/octet-stream" }),
        ),
        run(
            "startup",
            json!({ "args": ["first", "two words"], "env": { "NAME": "x" } }),
        ),
        run("trap", json!({})),
        run("spin", json!({ "timeoutMs": 300 })),
        run("spin", json!({ "abortAfterMs": 300 })),
        run(
            "file",
            json!({ "files": { "data.txt": "seeded\n", "out/keep.txt": "kept" } }),
        ),
        run("file", json!({})),
        run("tasks", json!({})),
        run("draw", json!({ "canvas": true })),
        run("serves", json!({})),
    ];
    let ran = harnessed("harness.mjs", json!({ "runs": runs }));
    let did = |i: usize, want: (i32, &str, &str)| {
        let (stdout, stderr) = (ran[i]["stdout"].as_str(), ran[i]["stderr"].as_str());
        assert_eq!(ran[i]["exitCode"], want.0, "{i}: {}", ran[i]);
        assert_eq!((stdout, stderr), (Some(want.1), Some(want.2)), "{i}");
    };
    did(0, (0, "What is your name? Hello, Ada! héllo ✓\n", ""));
    did(1, (0, "What is your name? Hello, Bo! héllo ✓\n", ""));
    did(2, (0, "What is your name? no name\n", ""));
    did(3, (0, "What is your name? Hello, Cy! héllo ✓\n", ""));
    did(4, (0, "[first, two words]\nSome(x)\nmain ran\n", ""));
    // It says what `nomi run` does.
    let own = dir.nomi(engine, &["run", "trap.nomi"]).output().unwrap();
    let own = String::from_utf8(own.stderr).unwrap();
    did(5, (1, "dividing\n", &own));
    // What is asked for is on the page before the line is read, and the module
    // is fetched once for each run of it.
    assert_eq!(ran[1]["events"][0], "stdout:What is your name? ");
    assert_eq!(ran[1]["events"][1], "read");
    assert_eq!(ran[3]["fetches"], 1);
    assert_eq!(ran[6]["exitCode"], 124);
    assert_eq!(ran[7]["exitCode"], 130);
    did(8, (0, "seeded\n\n", ""));
    let left =
        json!({ "data.txt": "seeded\n", "out/keep.txt": "kept", "out/shout.txt": "SEEDED\n" });
    assert_eq!(ran[8]["files"], left);
    did(9, (1, "", "error: data.txt: not found\n"));
    did(10, (0, "slept\n", ""));
    // Node has no canvas to hand over.
    let said = ran[11]["stderr"].as_str().unwrap();
    assert!(
        said.starts_with(
            "this browser cannot show this program's pictures: it has no OffscreenCanvas\n"
        ),
        "{said}"
    );
    assert_eq!(ran[11]["exitCode"], 1);
    let said = ran[12]["stdout"].as_str().unwrap();
    assert!(said.contains("has no sockets"), "{said}");
}

/// A `nomi run --web`, which is killed when a test leaves it running.
struct Server {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
    port: u16,
    /// The lines that it printed before it served.
    said: String,
}

impl Server {
    fn start(mut command: Command) -> Server {
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut said = String::new();
        let port = loop {
            let from = said.len();
            assert_ne!(out.read_line(&mut said).unwrap(), 0, "it ended: {said}");
            let line = &said[from..];
            if let Some((_, rest)) = line.split_once(" at http://localhost:") {
                if line.starts_with("serving ") {
                    break rest.split('/').next().unwrap().parse().unwrap();
                }
            }
        };
        Server {
            child,
            out,
            port,
            said,
        }
    }

    fn ask(&self, method: &str, path: &str) -> TcpStream {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let limit = Some(Duration::from_secs(60));
        stream.set_read_timeout(limit).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\n\r\n"
        )
        .unwrap();
        stream
    }

    /// The status, the type and the body of what is at `path`.
    fn get(&self, path: &str) -> (u16, String, Vec<u8>) {
        let mut all = Vec::new();
        self.ask("GET", path).read_to_end(&mut all).unwrap();
        let at = all.windows(4).position(|x| x == b"\r\n\r\n").unwrap();
        let body = all.split_off(at + 4);
        let head = String::from_utf8(all).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        let kind = head.lines().find_map(|x| x.strip_prefix("Content-Type: "));
        (status, kind.unwrap_or_default().to_string(), body)
    }

    /// The states that it tells a page.
    fn states(&self) -> impl FnMut() -> Value {
        let stream = BufReader::new(self.ask("GET", "/__nomi/events"));
        let mut lines = stream.lines().map(Result::unwrap);
        move || {
            let mut data = lines.by_ref().filter_map(|x| {
                let data = x.strip_prefix("data: ")?;
                Some(serde_json::from_str(data).unwrap())
            });
            data.next().expect("the server tells a state")
        }
    }

    /// Stops it as Ctrl-C does, and the lines that it printed since it served.
    #[cfg(unix)]
    fn stop(mut self) -> String {
        let id = self.child.id().to_string();
        let sent = Command::new("kill").args(["-INT", &id]).status().unwrap();
        assert!(sent.success());
        let mut rest = String::new();
        self.out.read_to_string(&mut rest).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while self.child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "it goes on");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
        rest
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `run --web` looks at files, whose times a machine with much to do can be slow
/// to change: one of these goes on at a time.
static SERVES_ONE: Mutex<()> = Mutex::new(());

#[cfg(unix)]
#[test]
fn a_program_is_served_and_built_again() {
    let _one = SERVES_ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(engine) = engine() else { return };
    let dir = Dir::new("serve");
    let program = |text: &str| {
        format!("import\n    std::io\n    words\nend\n\nfn main()\n    io.print(\"{text}\")\n    io.print(words.word())\nend\n")
    };
    let word = |text: &str| format!("pub fn word() -> String\n    \"{text}\"\nend\n");
    dir.write("main.nomi", &program("one"));
    dir.write("words.nomi", &word("a"));
    dir.write("web/about/index.html", "<head></head>about");
    dir.write("web/.env", "SECRET=1");
    let server = Server::start(dir.nomi(engine, &["run", "--web", "--port", "0", "main.nomi"]));
    let mut state = server.states();
    let is = |build: u32, statics: u32| json!({ "build": build, "static": statics, "error": "" });
    assert_eq!(state(), is(1, 0));
    assert!(
        server.said.starts_with("building main.nomi\nbuilt in "),
        "{}",
        server.said
    );

    let html = "text/html; charset=utf-8";
    let (status, kind, page) = server.get("/");
    let page = String::from_utf8(page).unwrap();
    assert_eq!((status, &*kind), (200, html));
    let script =
        "<script type=\"module\" src=\"/__nomi/dev.js?build=1&amp;static=0\"></script>\n  </head>";
    assert!(
        page.contains(script) && page.contains("data-nomi-program=\"app.wasm\""),
        "{page}"
    );
    let (_, kind, first) = server.get("/app.wasm");
    assert_eq!(kind, "application/wasm");
    assert!(first.starts_with(&std::fs::read(engine).unwrap()));
    for name in ["nomi.js", "engine/program.mjs", "__nomi/dev.js"] {
        let (status, kind, _) = server.get(&format!("/{name}"));
        let want = (200, "text/javascript; charset=utf-8");
        assert_eq!((status, &*kind), want, "{name}");
    }
    let about = server.get("/about/").2;
    assert!(about.ends_with(b"static=0\"></script>\n  </head>about"));
    for name in [
        ".env",
        "web/../.env",
        "../main.nomi",
        "%2e%2e/main.nomi",
        "none",
    ] {
        assert_eq!(server.get(&format!("/{name}")).0, 404, "{name}");
    }
    let mut refused = String::new();
    let mut post = server.ask("POST", "/");
    post.read_to_string(&mut refused).unwrap();
    assert!(refused.starts_with("HTTP/1.1 405 "), "{refused}");

    dir.write("main.nomi", &program("two, longer"));
    assert_eq!(state(), is(2, 0));
    let second = server.get("/app.wasm").2;
    assert!(first != second);
    // A build that fails is told, and the last that went well is still served.
    dir.write("main.nomi", &program("three").replace("print", "prnt"));
    let told = state();
    let why = told["error"].as_str().unwrap();
    assert!(
        told["build"] == 2 && why.contains("prnt") && !why.contains('\x1b'),
        "{told}"
    );
    assert!(server.get("/app.wasm").2 == second);
    dir.write("main.nomi", &program("four, and it is mended"));
    assert_eq!(state(), is(3, 0));
    // So is a file that it imports, and a static one that is new.
    dir.write("words.nomi", &word("a longer word"));
    assert_eq!(state(), is(4, 0));
    dir.write("web/new.css", "p {}");
    assert_eq!(state(), is(4, 1));
    assert_eq!(server.get("/new.css").1, "text/css; charset=utf-8");
    let said = server.stop();
    for line in [
        "main.nomi changed; rebuilding\n",
        "the build failed; serving the last good build\n",
        "words.nomi changed; rebuilding\n",
        "web/new.css changed; reloading\n",
    ] {
        assert!(said.contains(line), "{line}{said}");
    }
}

/// Nothing here has a screen, so a plain `nomi run` of a program that draws is
/// `nomi run --web --open` of it.
#[cfg(unix)]
#[test]
fn a_program_that_draws_is_served() {
    let _one = SERVES_ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(engine) = engine() else { return };
    let dir = Dir::new("draws");
    dir.write("draw.nomi", DRAW);
    let why = "this program draws on a screen, which a";
    for args in [&["run", "draw.nomi", "more"][..], &["build", "draw.nomi"]] {
        let (status, said) = dir.does(engine, args);
        assert!(status == 1 && said.contains(why), "{said}");
        let how = "\nhelp: run it in a browser: nomi run --web --open draw.nomi\n";
        assert!(said.ends_with(how), "{said}");
    }
    let server = Server::start(dir.nomi(engine, &["run", "draw.nomi"]));
    let first = format!(
        "this program draws, so it runs in your browser at http://localhost:{}/\n",
        server.port
    );
    assert!(server.said.starts_with(&first), "{}", server.said);
    let page = String::from_utf8(server.get("/").2).unwrap();
    assert!(page.contains("<canvas></canvas>"), "{page}");
    server.stop();
}

#[cfg(unix)]
#[test]
fn a_program_that_is_broken_at_first_is_served_once_it_is_not() {
    let _one = SERVES_ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(engine) = engine() else { return };
    let dir = Dir::new("broken");
    dir.write("broken.nomi", "fn main()\n    undefined_name()\nend\n");
    let server = Server::start(dir.nomi(engine, &["run", "--web", "--port=0", "broken.nomi"]));
    let mut state = server.states();
    let told = state();
    let why = told["error"].as_str().unwrap();
    assert!(
        told["build"] == 0 && why.contains("undefined_name"),
        "{told}"
    );
    let page = String::from_utf8(server.get("/").2).unwrap();
    assert!(page.contains("dev.js?build=0") && page.contains("<title>broken</title>"));
    assert_eq!(server.get("/app.wasm").0, 404);
    dir.write("broken.nomi", "fn main()\n    _ = 1\nend\n");
    assert_eq!(state(), json!({ "build": 1, "static": 0, "error": "" }));
    server.stop();
}
