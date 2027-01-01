//! `nomi build --target wasip1/wasm`, `nomi build --no-vm` and `nomi build-vm`:
//! what a module that they write does under a WASI runtime, which is Node's
//! (`run.mjs`), and what a reactor answers its host (`reactor.mjs`, whose lines
//! are `reactor.txt`). The `wasmtime` crate has no WASI host in it.
//!
//! `NOMI_ENGINE_WASI` and `NOMI_ENGINE_REACTOR` name the engine's modules.
//! Without them the tests build this workspace's, as the tests of `nomi build
//! --web` do theirs.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use serde_json::{json, Value};

use support::{has_node, module, Dir};

#[path = "../support/mod.rs"]
mod support;

const ENGINE_WASI: &str = "NOMI_ENGINE_WASI";

const HELLO: &str = r#"import std::io

struct App
    greeting: String
end

fn boot(startup: Startup) -> Result<App, String>
    case Startup.args(startup)
        [greeting] -> Ok(App{greeting: greeting})
        _ -> Err("it takes a greeting")
    end
end

fn main()
    case io.read_line()
        Ok(Some(name)) -> io.print("${App.greeting}, ${name}! ✓")
        _ -> io.print("no name")
    end
end
"#;

const FILES: &str = r#"import
    std::embed
    std::fs
    std::io
end

embed site `site`

fn main() -> Result<Unit, io.Error>
    text = try fs.read_text("data.txt")
    try fs.create_dir("out")
    try fs.write_text("out/shout.txt", String.uppercase(text), mode: .ReplaceAtomically)
    dir = try fs.open_dir("out")
    defer fs.Dir.close(dir)
    io.print(try fs.Dir.read_text(dir, "shout.txt"))
    case fs.Dir.read_text(dir, "../data.txt")
        Ok(_) -> io.print("it got out")
        Err(e) -> io.print(e)
    end
    case fs.list("out")
        Ok(all) ->
            all
            |> Iter.map(fn entry -> entry.name)
            |> Iter.to_list()
            |> io.print()
        Err(e) -> io.print(e)
    end
    io.print(try embed.Files.sum(site, "site/large.bin"))
    Ok(Unit)
end
"#;

const DIALS: &str = r#"import
    std::http
    std::io
end

fn main()
    case http.get("http://127.0.0.1:1/")
        Ok(_) -> io.print("answered")
        Err(e) -> io.print(e)
    end
end
"#;

const GAME: &str = r#"import
    std::io
    std::json.{FromJson, ToJson}
end

struct App
    player: String
end

fn boot(startup: Startup) -> Result<App, String>
    case Startup.args(startup)
        [player] ->
            io.print("booted for ${player}")
            Ok(App{player: player})
        _ -> Err("it takes a player")
    end
end

struct Score
    name: String
    n: Int
end

derive FromJson for Score
derive ToJson for Score

export fn add(score: Score) -> Score
    {..score, name: "${App.player}: ${score.name}", n: score.n * 2}
end

export fn double(n: Int) -> Int
    n * 2
end

export fn nothing()
    Unit
end

export fn divide(a: Int, b: Int) -> Int
    a / must NonZeroInt.option_from(b)
end

export fn forever() -> Int
    Iter.loop(0, fn n -> n + 1)
end

fn main()
    case io.read_line()
        Ok(Some(line)) -> io.print("${App.player} said ${line}")
        _ -> io.print("nothing")
    end
end
"#;

const WORDS: &str = r#"import std::io

export fn shout(text: String) -> String
    String.uppercase(text)
end

fn main()
    io.print("words main ran")
end
"#;

/// Programs whose own `host fn`s the host of a reactor answers.
const HOSTED: &str = r#"import
    std::json.{FromJson, ToJson}
    helpers::util
end

struct Point
    x: Int
    y: Int
end

derive ToJson for Point
derive FromJson for Point

host fn add(a: Int, b: Int) -> Int

host fn greet(name: String) -> String

host fn mirror(p: Point) -> Point

host fn note(text: String)

export fn sum(a: Int, b: Int) -> Int
    add(a, b) + 1
end

export fn hello(name: String) -> String
    "${greet(name)} / ${util.shout(name)}"
end

export fn flip(x: Int, y: Int) -> Int
    p = mirror(Point{x:, y:})
    p.x * 10 + p.y
end

export fn told(text: String) -> String
    note(text)
    "noted"
end
"#;

const HOSTED_UTIL: &str = r#"pub host fn shout(text: String) -> String
"#;

const HOSTED_FUNCTION: &str = r#"host fn apply(n: Int, f: (Int) -> Int) -> Int

export fn twice(n: Int) -> Int
    apply(n, fn x -> x * 2)
end
"#;

const HOSTED_RESULT: &str = r#"host fn lookup(id: Int) -> Result<String, String>

export fn find(id: Int) -> String
    case lookup(id)
        Ok(name) -> name
        Err(why) -> "not found: ${why}"
    end
end

export fn found(id: Int) -> Result<String, String>
    lookup(id)
end
"#;

/// The engine's module, or None when it cannot be built here.
fn engine() -> Option<&'static Path> {
    static ENGINE: LazyLock<Option<PathBuf>> =
        LazyLock::new(|| module(ENGINE_WASI, "nomi-vm", "nomi-engine.wasm"));
    ENGINE.as_deref()
}

/// The engine's module as a reactor.
fn reactor() -> Option<&'static Path> {
    static ENGINE: LazyLock<Option<PathBuf>> =
        LazyLock::new(|| module(REACTOR, "nomi-reactor", "nomi_engine_reactor.wasm"));
    ENGINE.as_deref()
}

const REACTOR: &str = "NOMI_ENGINE_REACTOR";

/// Node with a script of this directory. V8 calls Node's WASI by a faster way
/// from code that it has optimized, and Node 22 on Linux can collect garbage
/// within such a call, which ends it with SIGSEGV (nodejs/node#46777). A module
/// with much memory meets that, so V8 is told to call it as it calls the rest.
fn node(script: &str) -> Command {
    let mut node = Command::new("node");
    node.args(["--no-warnings", "--no-turbo-fast-api-calls", script]);
    node
}

/// The status of a module that is run as `asked`, and what it prints.
fn ran(asked: Value, stdin: &str) -> (i32, String, String) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wasi/run.mjs");
    let mut node = node(script)
        .arg(asked.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that ends before it reads closes its input.
    let _ = node.stdin.take().unwrap().write_all(stdin.as_bytes());
    let ran = node.wait_with_output().unwrap();
    let [out, err] = [ran.stdout, ran.stderr].map(|x| String::from_utf8(x).unwrap());
    // One that a signal ends has none.
    let code = ran.status.code();
    let code = code.unwrap_or_else(|| panic!("node: {}\n{out}\n(stderr)\n{err}", ran.status));
    (code, out, err)
}

#[test]
fn a_module_is_a_command_of_a_wasi_runtime() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new(ENGINE_WASI, "hello");
    dir.write("hello.nomi", HELLO);
    let built = dir.does(engine, &["build", "--target", "wasip1/wasm", "hello.nomi"]);
    assert_eq!(built, (0, String::new()));
    if !has_node() {
        return;
    }
    let module = dir.0.join("hello.wasm");
    let hello = ran(json!({ "module": module, "args": ["Hello"] }), "Ada\n");
    assert_eq!(hello, (0, "Hello, Ada! ✓\n".into(), String::new()));
    let refused = ran(json!({ "module": module }), "");
    let why = "error: it takes a greeting\n";
    assert_eq!(refused, (1, String::new(), why.into()));
}

#[test]
fn a_module_reaches_the_files_of_a_preopened_directory() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new(ENGINE_WASI, "files");
    dir.write("files.nomi", FILES);
    // More than the memory that the engine starts with.
    dir.write("site/large.bin", &"0123456789abcdef".repeat(1 << 20));
    dir.write("here/data.txt", "from a file");
    let args = [
        "build",
        "--target",
        "wasip1/wasm",
        "files.nomi",
        "-o",
        "x.wasm",
    ];
    assert_eq!(dir.does(engine, &args), (0, String::new()));
    if !has_node() {
        return;
    }
    let module = dir.0.join("x.wasm");
    let given = json!({ "module": module, "preopens": { "/": dir.0.join("here") } });
    let (status, out, err) = ran(given, "");
    assert_eq!((status, &*err), (0, ""), "{out}");
    let want = "FROM A FILE
invalid path \"../data.txt\": the path leads outside the directory it is confined to
[shout.txt]
5673abd9d9044951f02f2abefd8bb6386dfe1c6bed483de10731717c329237ec
";
    assert_eq!(out, want);
    assert_eq!(dir.read("here/out/shout.txt"), "FROM A FILE");
    let (status, _, err) = ran(json!({ "module": module }), "");
    assert_eq!((status, &*err), (1, "error: data.txt: not found\n"));
}

#[test]
fn a_build_refuses_what_a_wasi_host_has_not() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new(ENGINE_WASI, "refusals");
    dir.write("dials.nomi", DIALS);
    let dials = ["build", "--target", "wasip1/wasm", "dials.nomi"];
    let (status, why) = dir.does(engine, &dials);
    assert_eq!(status, 1);
    let want = "nomi build --target wasip1/wasm: this program sends network requests, which a wasip1/wasm module cannot do:
  dials.nomi:7:18: `http.get` calls `http/host.default_client` (reached from fn main)
hint: build for your platform without --target, or pass --allow-unsupported network
      to build anyway; the calls then answer Err(.Unsupported{...})
";
    assert_eq!(why, want);
    assert_eq!(dir.files("").len(), 1);
    let allowed = [&dials[..], &["--allow-unsupported", "network"]].concat();
    assert_eq!(dir.does(engine, &allowed), (0, String::new()));
    if has_node() {
        let (status, out, _) = ran(json!({ "module": dir.0.join("dials.wasm") }), "");
        let why = "connecting to 127.0.0.1:1: a WASI program has no sockets: it cannot listen for or open connections\n";
        assert_eq!((status, &*out), (0, why));
    }
    let none = dir.0.join("none.wasm");
    let (status, why) = dir.does(&none, &allowed);
    let want = "nomi build: NOMI_ENGINE_WASI=";
    assert!(status == 1 && why.starts_with(want), "{why}");
}

#[test]
fn a_reactor_is_loaded_and_called_by_its_host() {
    let Some(engine) = reactor() else { return };
    let dir = Dir::new(REACTOR, "reactor");
    dir.write("game.nomi", GAME);
    dir.write("words.nomi", WORDS);
    dir.write("hosted/nomi.toml", "[package]\nname = \"hosted\"\n");
    dir.write("hosted/app.nomi", HOSTED);
    dir.write("hosted/helpers/util.nomi", HOSTED_UTIL);
    dir.write("hosted/function.nomi", HOSTED_FUNCTION);
    dir.write("hosted/result.nomi", HOSTED_RESULT);
    std::fs::create_dir(dir.0.join("app")).unwrap();
    for args in [
        "build --target wasip1/wasm game.nomi -o app/game.wasm",
        "build --no-vm game.nomi",
        "build --no-vm words.nomi",
        "build --no-vm hosted/app.nomi -o app.nomic",
        "build --no-vm hosted/function.nomi -o function.nomic",
        "build --no-vm hosted/result.nomi -o result.nomic",
        "build --target wasip1/wasm hosted/app.nomi -o hosted/app.wasm",
        "build-vm --reactor -o vm/nomi-vm-reactor.wasm",
    ] {
        let args: Vec<_> = args.split(' ').collect();
        assert_eq!(dir.does(engine, &args), (0, String::new()), "{args:?}");
    }
    let loader = ["nomi-wasi.d.ts", "nomi-wasi.js"];
    for (folder, module) in [("app", "game.wasm"), ("vm", "nomi-vm-reactor.wasm")] {
        let mut all = vec![module, loader[0], loader[1]];
        all.sort();
        assert_eq!(dir.files(folder).into_iter().collect::<Vec<_>>(), all);
    }
    if !has_node() {
        return;
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wasi/reactor.mjs");
    let ran = node(script).arg(&dir.0).output().unwrap();
    let said = String::from_utf8(ran.stdout).unwrap();
    let failed = String::from_utf8(ran.stderr).unwrap();
    assert!(ran.status.success(), "{said}{failed}");
    let want = include_str!("reactor.txt");
    let lines = said.lines().zip(want.lines());
    for (is, want) in lines {
        assert_eq!(is, want, "{said}");
    }
    assert_eq!(said.lines().count(), want.lines().count());
}

#[test]
fn a_compiled_program_runs_on_an_engine_that_has_none() {
    let Some(engine) = engine() else { return };
    let dir = Dir::new(ENGINE_WASI, "compiled");
    dir.write("here/hello.nomi", HELLO);
    dir.write("calls.nomi", "export fn one() -> Int\n    1\nend\n");
    let does = |args: &str| dir.does(engine, &args.split(' ').collect::<Vec<_>>());
    let nothing = (0, String::new());
    assert_eq!(
        does("build --no-vm here/hello.nomi -o here/hello.nomic"),
        nothing
    );
    assert_eq!(does("build --no-vm calls.nomi"), nothing);
    assert_eq!(does("build-vm --target wasip1/wasm"), nothing);

    // It is run with no source, by the command and by the module.
    std::fs::remove_file(dir.0.join("here/hello.nomi")).unwrap();
    let mut run = dir.nomi(engine, &["run", "here/hello.nomic", "Hi"]);
    let ran_it = run.stdin(Stdio::null()).output().unwrap();
    assert_eq!(String::from_utf8(ran_it.stdout).unwrap(), "no name\n");
    assert_eq!(
        does("run here/hello.nomic"),
        (1, "error: it takes a greeting\n".into())
    );
    let why = "nomi: this program has no `fn main`; it is called through its exported functions. Load it into the reactor `nomi build-vm --reactor` writes\n";
    assert_eq!(does("run calls.nomic"), (1, why.into()));
    if has_node() {
        let given = json!({
            "module": dir.0.join("nomi-vm.wasm"),
            "args": ["/hello.nomic", "Hello"],
            "preopens": { "/": dir.0.join("here") },
        });
        let hello = (0, "Hello, Ada! ✓\n".into(), String::new());
        assert_eq!(ran(given, "Ada\n"), hello);
    }

    let whole = std::fs::read(dir.0.join("here/hello.nomic")).unwrap();
    std::fs::write(dir.0.join("cut.nomic"), &whole[..whole.len() - 1]).unwrap();
    let (status, why) = does("run cut.nomic");
    let start = "nomi run: cut.nomic is truncated: its header says ";
    assert!(status == 1 && why.starts_with(start), "{why}");

    // The one for this machine is the engine's binary as it is.
    let own = env!("CARGO_BIN_EXE_nomi-rs");
    let mut build = dir.nomi(engine, &["build-vm", "-o", "vm"]);
    assert!(build
        .env("NOMI_ENGINE_BIN", own)
        .status()
        .unwrap()
        .success());
    let same = std::fs::read(dir.0.join("vm")).unwrap() == std::fs::read(own).unwrap();
    assert!(same);
}
