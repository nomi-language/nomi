//! Programs that a Rust program loads and calls. The compiler is in the tests
//! in either build of the crate, so the one without it loads the same bytes.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_compile::command::build::compiled_of;
use nomi_compile::command::on_its_own_stack;
use nomi_compile::command::program::read;
use nomi_embed::{Error, Options, Program, Standard};

/// A directory that is gone with this.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let name = format!("nomi-embed-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    /// The path of the file `name`, which holds `text`.
    fn file(&self, name: &str, text: &str) -> std::path::PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The bytes that `nomi build --no-vm` writes of the program in `path`.
fn built(path: &Path) -> Vec<u8> {
    let made = on_its_own_stack(|| compiled_of(read(path)?, path));
    let made = made.unwrap_or_else(|why| panic!("{why}"));
    made.unwrap_or_else(|why| panic!("{}", why.lines()))
        .concat()
}

/// The same of a program in one file, whose tests are called `name`.
fn bytes(name: &str, text: &str) -> Vec<u8> {
    built(&Dir::new(name).file("app.nomi", text))
}

fn refused(loaded: Result<Program, Error>) -> Error {
    loaded.err().expect("it does not load")
}

const COUNTER: &str = r#"import
    std::io
    std::json.{FromJson, ToJson}
end

struct App
    start: Int
end

struct State
    count: Int
    log: List<String>
end

derive FromJson for State
derive ToJson for State

fn boot(startup: Startup) -> Result<App, String>
    io.print("booted")
    Ok(App{start: List.length(Startup.args(startup))})
end

once worked_out = work()

fn work() -> Int
    io.print("worked out")
    40
end

export fn first() -> State
    State{count: App.start, log: []}
end

export fn step(state: State, event: String) -> State
    State{count: state.count + worked_out, log: [event, ..state.log]}
end

export fn divide(a: Int, b: Int) -> Int
    a / must NonZeroInt.option_from(b)
end

export fn forever(n: Int) -> Int
    forever(n + 1)
end

fn main()
    io.print("main")
end
"#;

/// What a program has written, and the output that an embedder gives it.
fn written() -> (Arc<Mutex<String>>, impl FnMut(Standard, &[u8]) + Send) {
    let text = Arc::new(Mutex::new(String::new()));
    let to = text.clone();
    let output = move |_: Standard, bytes: &[u8]| {
        to.lock().unwrap().push_str(&String::from_utf8_lossy(bytes));
    };
    (text, output)
}

#[test]
fn calls_go_on_from_one_boot() {
    let (text, output) = written();
    let options = Options::new().args(["a", "b"]).output(output);
    let mut program = Program::from_compiled(&bytes("calls", COUNTER), options).unwrap();
    let exports: Vec<_> = program.exports().into_iter().map(|x| x.signature).collect();
    assert_eq!(
        exports,
        [
            "first() -> State",
            "step(state: State, event: String) -> State",
            "divide(a: Int, b: Int) -> Int",
            "forever(n: Int) -> Int"
        ]
    );
    let mut state = program.call("first", "[]").unwrap();
    assert_eq!(state, r#"{"count":2,"log":[]}"#);
    for event in ["one", "two", "three"] {
        let args = format!("[{state}, \"{event}\"]");
        state = program.call("step", &args).unwrap();
    }
    assert_eq!(state, r#"{"count":122,"log":["three","two","one"]}"#);
    program.main().unwrap();
    assert_eq!(*text.lock().unwrap(), "booted\nworked out\nmain\n");
}

#[test]
fn a_call_that_fails_leaves_the_next_one_working() {
    let mut program = Program::from_compiled(&bytes("fails", COUNTER), Options::new()).unwrap();
    let Err(Error::Failed { message, status }) = program.call("divide", "[1, 0]") else {
        panic!("it divided by zero");
    };
    assert_eq!(status, 1);
    assert!(message.contains("found nothing"), "{message}");

    let limit = Duration::from_millis(30);
    let stopped = program.call_within("forever", "[0]", limit);
    assert_eq!(stopped, Err(Error::Timeout(limit)));
    let why = stopped.unwrap_err().to_string();
    assert_eq!(why, "stopped after 30 ms, its time limit");

    assert!(matches!(
        program.call("nope", "[]"),
        Err(Error::UnknownExport(why)) if why.starts_with("no exported function `nope`; ")
    ));
    for (args, want) in [
        (
            "[1]",
            "`divide(a: Int, b: Int) -> Int` takes 2 arguments, and was called with 1",
        ),
        (
            "{}",
            "the arguments to `divide(a: Int, b: Int) -> Int` must be a JSON array",
        ),
        (
            r#"[1, "x"]"#,
            "argument `b` of `divide(a: Int, b: Int) -> Int`: expected Int, got string",
        ),
    ] {
        let refused = program.call("divide", args);
        assert_eq!(refused, Err(Error::Arguments(want.into())));
    }
    assert_eq!(program.call("divide", "[9, 3]").as_deref(), Ok("3"));
}

#[test]
fn the_options_limit_every_call() {
    let limit = Duration::from_millis(30);
    let options = Options::new().timeout(limit);
    let mut program = Program::from_compiled(&bytes("limit", COUNTER), options).unwrap();
    let stopped = program.call("forever", "[0]");
    assert_eq!(stopped, Err(Error::Timeout(limit)));
    assert_eq!(program.call("divide", "[9, 3]").as_deref(), Ok("3"));
}

const ASKS: &str = r#"host fn price(item: String) -> Int

host fn note(text: String)

export fn total(items: List<String>) -> Int
    note("counting")
    items
    |> Iter.map(price)
    |> Iter.sum()
end
"#;

#[test]
fn a_closure_answers_the_host_functions() {
    let notes = Arc::new(Mutex::new(Vec::new()));
    let to = notes.clone();
    let options = Options::new().answers(["price", "note"], move |key, args| match (key, args) {
        ("price", r#"["tea"]"#) => Ok("3".into()),
        ("price", r#"["cake"]"#) => Ok("4".into()),
        ("price", _) => Err("it is not for sale".into()),
        _ => {
            to.lock().unwrap().push(args.to_string());
            Ok("null".into())
        }
    });
    let mut program = Program::from_compiled(&bytes("answers", ASKS), options).unwrap();
    let total = program.call("total", r#"[["tea", "cake", "tea"]]"#);
    assert_eq!(total.as_deref(), Ok("10"));
    assert_eq!(*notes.lock().unwrap(), [r#"["counting"]"#]);
    let Err(Error::Failed { message, .. }) = program.call("total", r#"[["sun"]]"#) else {
        panic!("it was for sale");
    };
    assert!(message.contains("it is not for sale"), "{message}");
}

#[test]
fn a_host_function_that_nothing_answers_is_refused() {
    let compiled = bytes("unanswered", ASKS);
    for (options, key) in [
        (Options::new(), "note"),
        (
            Options::new().answers(["note"], |_, _| Ok("null".into())),
            "price",
        ),
    ] {
        let want = format!("no host table of this runner answers {key}, a `host fn` the program declares; list its key in `Options::answers`");
        let loaded = Program::from_compiled(&compiled, options);
        assert_eq!(refused(loaded), Error::Load(want));
    }
}

#[test]
fn a_program_is_held_to_what_it_is_allowed() {
    let compiled = bytes("held", COUNTER);
    let load = |names: &[&str]| {
        let names = names.iter().copied();
        Program::from_compiled(&compiled, Options::new().allow_std(names))
    };
    let Error::Load(why) = refused(load(&["std::startup"])) else {
        panic!("it was not held");
    };
    let want =
        "add \"std::io\" to the names the host passes to `Options::allow_std`, or remove the call";
    assert!(why.contains(want), "{why}");
    assert!(load(&["std::io", "std::startup"]).is_ok());

    // A list of std's says nothing of the program's own.
    let asks = bytes("held-asks", ASKS);
    let none = [""; 0];
    let options = || {
        let options = Options::new().allow_std(none);
        options.answers(["price", "note"], |_, _| Ok("1".into()))
    };
    assert!(Program::from_compiled(&asks, options()).is_ok());
    let held = refused(Program::from_compiled(
        &asks,
        options().allow_host(["note"]),
    ));
    let want =
        "add \"price\" to the names the host passes to `Options::allow_host`, or remove the call";
    assert!(held.to_string().contains(want), "{held}");
}

#[test]
fn a_boot_that_fails_says_why() {
    let text = "struct App\n    n: Int\nend\n\nfn boot(_startup: Startup) -> Result<App, String>\n    Err(\"not today\")\nend\n\nexport fn n() -> Int\n    App.n\nend\n\nfn main()\n    Unit\nend\n";
    let failed = refused(Program::from_compiled(&bytes("boot", text), Options::new()));
    let (message, status) = ("error: not today".to_string(), 1);
    assert_eq!(failed, Error::Failed { message, status });
}

#[test]
fn a_program_moves_to_another_thread() {
    let mut program = Program::from_compiled(&bytes("thread", COUNTER), Options::new()).unwrap();
    let thread = std::thread::spawn(move || program.call("divide", "[9, 3]"));
    assert_eq!(thread.join().unwrap().as_deref(), Ok("3"));
}

#[test]
fn a_program_with_no_main_has_none_to_run() {
    let options = Options::new().answers(["price", "note"], |_, _| Ok("1".into()));
    let mut program = Program::from_compiled(&bytes("no-main", ASKS), options).unwrap();
    assert!(matches!(program.main(), Err(Error::UnknownExport(_))));
}

/// An engine without wasmtime runs no WebAssembly module, and runs the rest of
/// the program.
#[cfg(not(feature = "wasmtime"))]
#[test]
fn a_module_is_not_compiled_without_wasmtime() {
    let text = r#"import std::wasm

export fn compiles() -> String
    case wasm.compile(Bytes.from_list([]))
        Ok(_) -> "compiled"
        Err(_) -> "no module"
    end
end

export fn one() -> Int
    1
end
"#;
    let mut program = Program::from_compiled(&bytes("wasm", text), Options::new()).unwrap();
    let message = "unsupported: std::wasm in this build of the engine".to_string();
    let status = 1;
    assert_eq!(
        program.call("compiles", "[]"),
        Err(Error::Failed { message, status })
    );
    assert_eq!(program.call("one", "[]").as_deref(), Ok("1"));
}

/// An engine without the network has no sockets and no TLS, and says so to the
/// program, which still has what of the same modules opens none.
#[cfg(not(feature = "net"))]
#[test]
fn nothing_is_reached_without_the_network() {
    let text = r#"import
    std::http
    std::net
    std::tls
end

fn told<T, E>(what: Result<T, E>) -> String where E: Display
    case what
        Ok(_) -> "done"
        Err(e) -> "${e}"
    end
end

export fn gets() -> String
    told(http.get("http://127.0.0.1:1/"))
end

export fn dials() -> List<String>
    [
        told(net.dial("127.0.0.1:1")),
        told(net.dial_unix("/tmp/none")),
        told(net.listen("127.0.0.1:0")),
        told(net.lookup_host("localhost")),
    ]
end

export fn secures() -> String
    (one, _) = net.pipe()
    told(tls.client(one, tls.ClientConfig{server_name: Some("localhost")}))
end

export fn pipes() -> String
    (one, _) = net.pipe()
    net.Connection.remote_address(one)
end
"#;
    let mut program = Program::from_compiled(&bytes("net", text), Options::new()).unwrap();
    let none = "this build of the engine has no sockets: it cannot listen for or open connections";
    let got = program.call("gets", "[]").unwrap();
    assert_eq!(got, format!("\"connecting to 127.0.0.1:1: {none}\""));
    let got = program.call("dials", "[]").unwrap();
    assert_eq!(got.matches(none).count(), 3, "{got}");
    let want = "this build of the engine has no name server to ask";
    assert_eq!(got.matches(want).count(), 1, "{got}");
    let message = "unsupported: TLS in this build of the engine".to_string();
    let status = 1;
    assert_eq!(
        program.call("secures", "[]"),
        Err(Error::Failed { message, status })
    );
    assert_eq!(program.call("pipes", "[]").as_deref(), Ok("\"pipe\""));
}

#[cfg(feature = "compiler")]
mod compiled {
    use super::*;
    use nomi_embed::{compile, compile_texts};

    /// A file and its text compile to the bytes that a build writes of it.
    #[test]
    fn a_file_and_a_text_make_one_program() {
        let dir = Dir::new("same");
        let path = dir.file("app.nomi", COUNTER);
        let of_file = compile(&path).unwrap();
        assert!(of_file == built(&path));
        assert!(compile_texts(&[("app.nomi", COUNTER)]).unwrap() == of_file);
    }

    #[test]
    fn a_text_finds_the_ones_beside_it_and_no_file() {
        let main = "import helpers::words\n\nexport fn greet() -> String\n    words.hello()\nend\n";
        let words = "pub fn hello() -> String\n    \"hello\"\nend\n";
        let compiled = compile_texts(&[("main.nomi", main), ("helpers/words.nomi", words)]);
        let mut program = Program::from_compiled(&compiled.unwrap(), Options::new()).unwrap();
        assert_eq!(program.call("greet", "[]").as_deref(), Ok(r#""hello""#));
        let Err(Error::Compile(why)) = compile_texts(&[("main.nomi", main)]) else {
            panic!("it found a file");
        };
        assert!(why.contains("main.nomi:1:8"), "{why}");
        let Err(Error::Compile(why)) = compile_texts(&[]) else {
            panic!("it compiled nothing");
        };
        assert_eq!(why, "there are no files to compile");
    }

    #[test]
    fn what_is_wrong_with_a_source_is_drawn() {
        for (text, want) in [
            ("export fn one() -> Int\n    \"one\"\nend\n", "app.nomi:2:5"),
            ("export fn one() -> Int\n    (1\nend\n", "app.nomi:"),
            (
                "fn one() -> Int\n    1\nend\n",
                "app.nomi declares no `fn main`",
            ),
        ] {
            let Err(Error::Compile(why)) = compile_texts(&[("app.nomi", text)]) else {
                panic!("it compiled {text}");
            };
            assert!(why.contains(want) && !why.contains("(nomi texts)"), "{why}");
        }
    }
}
