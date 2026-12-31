//! The compiler, the engine and the editors' help for the pages of the site, as
//! one module of WebAssembly (cmd/nomi-wasm and cmd/nomi-draw).
//!
//! # A request
//!
//! The module is a WASI preview 1 program that reads one request on its
//! standard input and writes one answer on its standard output, both JSON
//! ([`answer`]). The page's script calls `_start` for the first request and
//! `__main_void`, which is `main` without the set-up, for each later one, so
//! what the statics hold stays between them: std's files as they were checked,
//! the last block that an editor read, and the pictures that run. Nothing is
//! exported for it, so there is no `unsafe` and no tool beside `cargo`.
//! A panic is a trap: the script then makes a new instance.
//!
//! # The page's script
//!
//! `tour/src/lib/engine` has it:
//!
//! - `page.mjs` has the functions that the site's worker calls, with the names
//!   and the answers of cmd/nomi-wasm and cmd/nomi-draw.
//! - `module.mjs` asks the module, and `wasi.mjs` has the calls of WASI, with
//!   files in memory.
//! - `webassembly.mjs` runs the modules of `std::wasm` on the page's own engine.
//!   `nomi-wasm` asks it over a file (its `run/page.rs`), and an import that a
//!   module calls is a request with nothing in it, which this answers while the
//!   request that runs the program waits.
//! - `display.mjs` steps the pictures of a block: their input, their ticks and
//!   what they draw. `pads.mjs` reads the controllers.
//! - `frame.mjs` reads the text of a frame ([`nomi_page::text`]) and compares two.
//!
//! # A block
//!
//! [`nomi_web::block`] writes the files of a block below `/tour`, which is the
//! working directory, and `nomi-compile` reads them there as it reads a project
//! on a disk. The program gets a file system of its own with the data files.
//!
//! # What there is not
//!
//! There are no sockets and no processes, and a program that asks for one gets
//! an `Err`. There are no threads: a wait of the program's holds up the worker
//! that the module is in, but for a picture's, which the page's script steps
//! ([`picture`]).
//!
//! # The engine alone
//!
//! What `nomi build --web` writes runs on `nomi-engine-web`, which the same
//! script loads. What the two share is [`nomi_page`].
mod editor;
mod picture;

use std::io::{Read, Write};
use std::path::Path;

use nomi_web::{block, format, packages, run};
use serde_json::{json, Value};

/// The answer to a request, which has the name of what it asks as `op`.
fn answer(asked: &Value) -> Value {
    let text = |name: &str| asked[name].as_str().unwrap_or_default();
    let number = |name: &str| asked[name].as_u64().unwrap_or_default();
    let (source, file) = (text("source"), text("file"));
    let root = Path::new(block::ROOT);
    let (line, col) = (number("line") as u32, number("col") as u32);
    match text("op") {
        "run" => run::run(source, true),
        "tests" => run::run(source, false),
        "tool" => run::tool(root, source, text("package"), text("name")).0,
        "reference" => run::reference(text("module"), source, text("context")),
        "format" => format::source(source),
        "format-test" => format::test_body(source),
        "tokens" => {
            let files = asked["files"].as_array();
            let files = files.map(|x| x.iter().filter_map(Value::as_str).collect());
            editor::semantic_tokens(source, files)
        }
        "hover" => editor::hover(source, file, line, col).into(),
        "complete" => editor::completions(source, file, line, col),
        "warm" => {
            // The declarations of std, which every program's check goes on from.
            nomi_check::check_bodies_of(nomi_compile::std::shared(), |_| false);
            Value::Null
        }
        "picture" => picture::build(root, number("key"), source),
        "picture-start" => picture::start(number("key")),
        "picture-pump" => picture::pump(number("key"), &asked["input"]),
        "picture-end" => picture::end(number("key"), text("output"), asked["stopped"].as_str()),
        other => json!({"error": format!("no operation {other}")}),
    }
}

fn main() {
    let mut asked = Vec::new();
    let read = std::io::stdin().read_to_end(&mut asked);
    // A module that a program runs has called an import (`webassembly.mjs`).
    if read.is_ok() && asked.is_empty() {
        return nomi_host::answer_import();
    }
    let asked = read.ok().and_then(|_| serde_json::from_slice(&asked).ok());
    // What is said of a file names it from here.
    let _ = std::fs::create_dir_all(block::ROOT);
    let _ = std::env::set_current_dir(block::ROOT);
    nomi_compile::compiler::register();
    let said = answer(&asked.unwrap_or_default());
    let _ = std::io::stdout().write_all(said.to_string().as_bytes());
}
