//! `nomi build --target wasip1/wasm`: what a module that a build writes does
//! under a WASI runtime, which is Node's (`run.mjs`). The `wasmtime` crate has
//! no WASI host in it.
//!
//! `NOMI_ENGINE_WASI` names the engine's module. Without it the tests build
//! this workspace's, as the tests of `nomi build --web` do theirs.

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

/// The engine's module, or None when it cannot be built here.
fn engine() -> Option<&'static Path> {
    static ENGINE: LazyLock<Option<PathBuf>> =
        LazyLock::new(|| module(ENGINE_WASI, "nomi-vm", "nomi-engine.wasm"));
    ENGINE.as_deref()
}

/// The status of a module that is run as `asked`, and what it prints.
fn ran(asked: Value, stdin: &str) -> (i32, String, String) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wasi/run.mjs");
    let mut node = Command::new("node")
        .args(["--no-warnings", script, &asked.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that ends before it reads closes its input.
    let _ = node.stdin.take().unwrap().write_all(stdin.as_bytes());
    let ran = node.wait_with_output().unwrap();
    let [out, err] = [ran.stdout, ran.stderr].map(|x| String::from_utf8(x).unwrap());
    (ran.status.code().unwrap(), out, err)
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
