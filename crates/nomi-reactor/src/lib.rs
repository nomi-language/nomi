//! `nomi_engine_reactor.wasm`: the engine as a reactor of WASI, a module with
//! no command, whose host loads a program and calls what it exports. `nomi
//! build-vm --reactor` writes it as it is, and `nomi build --target
//! wasip1/wasm` with a program that has an `export fn` in it.
//!
//! What it exports, beside `memory` and WASI's `_initialize`:
//!
//! - `nomi_alloc` and `nomi_free` have the memory that the two sides hand each
//!   other (`memory.rs`).
//! - `nomi_load` and `nomi_load_with` start the program: the one in the module
//!   for no bytes, or a compiled one (`.nomic`) from the host. An instance runs
//!   one program for its life.
//! - `nomi_call` and `nomi_call_with` call an exported function by its name,
//!   with the text of a JSON array.
//! - `nomi_main` runs `main`, and answers the status that `nomi run` ends with.
//!
//! The answer of a load and of a call is a JSON object, `{"ok": ...}` or
//! `{"error": "..."}`, and stays where it is until it is freed. The program in
//! the module starts with the first of these that asks something of it, and a
//! program that did not start says why each time.
//!
//! `nomi-embed` loads the program and calls it, as for any Rust program. What is
//! here is the module's: its exports, its memory, the JSON of its options and
//! the import. `options.rs` reads the options of the two exports that take them,
//! which nomi-embed's messages call by the names there. `crossing.rs` has
//! what the module imports beside WASI, by which its host answers the program's
//! own `host fn`s while a call runs. The host has to end that call before the
//! next.

use std::cell::RefCell;

use nomi_embed::{Error, Names, Program, Standard};
use nomi_vm::{attached_to_module, write_standard};
use serde_json::json;

use memory::{hold, packed, read};
use options::{Options, HOST, HOST_CALLS, STD, TIMEOUT};

mod crossing;
mod memory;
mod options;

const NO_PROGRAM: &str = "this reactor has no program yet: write a compiled program (.nomic) into memory from nomi_alloc and pass it to nomi_load first";
const NOT_BUILT_IN: &str =
    "this reactor has no program built in: pass it a compiled program (.nomic)";
const LOADED: &str = "this reactor already loaded a program, and a reactor runs one program for its life. To run another, instantiate the module again";
const BUILT_IN: &str = "this reactor carries the program `nomi build` embedded in it, so it loads no other. Load programs into a reactor `nomi build-vm --reactor` writes, which carries none";
const BUSY: &str =
    "this reactor is answering another call: a host function that it calls cannot call it back";
const BOOTED: &str = "this reactor's program was booted by an earlier call, so nomi_load_with's options cannot hold it: pass them in the first call, an empty nomi_load_with";

/// The one program of this instance of the module.
#[derive(Default)]
struct Reactor {
    /// The program, or why the one in the module did not start.
    program: Option<Result<Program, String>>,
}

thread_local! {
    static REACTOR: RefCell<Reactor> = RefCell::default();
}

/// What `does` answers, unless the reactor is doing something already.
fn with_reactor<T>(does: impl FnOnce(&mut Reactor) -> T) -> Result<T, String> {
    REACTOR.with(|x| Ok(does(&mut *x.try_borrow_mut().map_err(|_| BUSY)?)))
}

impl Reactor {
    /// The program, which starts here when it is the module's and has not.
    fn program(&mut self, options: &Options) -> Result<&mut Program, String> {
        let image = attached_to_module();
        if self.program.is_none() && image.is_none() {
            return Err(NO_PROGRAM.into());
        }
        let start = || {
            let program = Program::from_image(image.unwrap_or_default(), given(options));
            program.map_err(|why| told(why, "the boot"))
        };
        let program = self.program.get_or_insert_with(start);
        program.as_mut().map_err(|why| why.clone())
    }

    /// Starts the compiled program `data`, or the module's own when that is
    /// empty, and answers what it exports.
    fn load(&mut self, data: &[u8], options: &Options) -> Result<serde_json::Value, String> {
        let is_built_in = attached_to_module().is_some();
        let is_started = self.program.is_some();
        match (data.is_empty(), is_built_in) {
            (_, false) if is_started => return Err(LOADED.into()),
            (true, false) => return Err(NOT_BUILT_IN.into()),
            (false, true) => return Err(BUILT_IN.into()),
            (true, true) if is_started && !options.is_empty() => return Err(BOOTED.into()),
            (true, true) => {}
            // One that does not start leaves room for another.
            (false, false) => {
                let program = Program::from_compiled(data, given(options));
                self.program = Some(Ok(program.map_err(|why| told(why, "the load"))?));
            }
        }
        let program = self.program(options)?;
        let exports = program.exports().into_iter().map(|x| x.signature);
        Ok(exports.collect())
    }

    fn call(&mut self, name: &str, args: &str, options: &Options) -> Result<String, String> {
        let program = self.program(&Options::default())?;
        let answer = match options.timeout {
            Some(limit) => program.call_within(name, args, limit),
            None => program.call(name, args),
        };
        answer.map_err(|why| told(why, &format!("the call to `{name}`")))
    }

    fn main(&mut self) -> Result<(), (u8, String)> {
        let program = self.program(&Options::default()).map_err(|why| (1, why))?;
        program.main().map_err(|why| {
            let status = match &why {
                Error::Failed { status, .. } => *status,
                _ => 1,
            };
            (status, told(why, "main"))
        })
    }
}

/// What the program is loaded with when the host gives `options`, each called
/// what the host calls it.
fn given(options: &Options) -> nomi_embed::Options {
    let name = |x: &str| format!("nomi_load_with's \"{x}\"");
    let names = Names {
        std: name(STD),
        host: name(HOST),
        answers: name(HOST_CALLS),
    };
    let keys = options.host_calls.iter().flatten();
    let mut out = nomi_embed::Options::new()
        .called(names)
        .answers(keys, crossing::call)
        .args(std::env::args().skip(1))
        .standard_input();
    if let Some(std) = &options.std {
        // Whoever says what the program may have of std gives it nothing else.
        out = out.allow_std(std).allow_host([""; 0]);
    }
    if let Some(host) = &options.host {
        out = out.allow_host(host);
    }
    if let Some(limit) = options.timeout {
        out = out.timeout(limit);
    }
    out
}

/// What the host is told of `error`. `what` is what it calls that which was
/// asked.
fn told(error: Error, what: &str) -> String {
    match error {
        Error::Timeout(limit) => {
            let ms = limit.as_millis();
            format!("{what} was stopped after {ms} ms, its timeout_ms")
        }
        Error::Failed { message, .. } => message,
        other => other.to_string(),
    }
}

/// The `length` bytes at `at` that a host handed the export `to`.
fn handed(to: &str, at: u32, length: i32) -> Result<Vec<u8>, String> {
    let why = || match length < 0 || at == 0 {
        true => format!("{to} was handed a negative length or a null pointer"),
        false => format!("{to} was handed memory that is not from nomi_alloc"),
    };
    read(at, length).ok_or_else(why)
}

/// An address, and a length.
type Part = (u32, i32);

fn load(data: Part, options: Part) -> u64 {
    let load = || {
        let data = handed("nomi_load", data.0, data.1)?;
        let options = handed("nomi_load", options.0, options.1)?;
        let takes = [STD, HOST, HOST_CALLS, TIMEOUT];
        let options = Options::read("nomi_load_with", &options, &takes)?;
        with_reactor(|x| x.load(&data, &options))?
    };
    packed(match load() {
        Ok(exports) => json!({ "ok": exports }).to_string(),
        Err(why) => json!({ "error": why }).to_string(),
    })
}

fn call(name: Part, args: Part, options: Part) -> u64 {
    let call = || {
        let [name, args, options] = [name, args, options].map(|x| handed("nomi_call", x.0, x.1));
        let [name, args] = [name?, args?].map(|x| String::from_utf8_lossy(&x).into_owned());
        let options = Options::read("nomi_call_with", &options?, &[TIMEOUT])?;
        with_reactor(|x| x.call(&name, &args, &options))?
    };
    packed(match call() {
        // The text of a value in JSON.
        Ok(value) => format!("{{\"ok\":{value}}}"),
        Err(why) => json!({ "error": why }).to_string(),
    })
}

#[no_mangle]
pub extern "C" fn nomi_alloc(length: i32) -> u32 {
    usize::try_from(length).map_or(0, |length| hold(vec![0; length]))
}

#[no_mangle]
pub extern "C" fn nomi_free(at: u32, _length: i32) {
    memory::free(at);
}

#[no_mangle]
pub extern "C" fn nomi_load(at: u32, length: i32) -> u64 {
    load((at, length), (0, 0))
}

#[no_mangle]
pub extern "C" fn nomi_load_with(
    at: u32,
    length: i32,
    options_at: u32,
    options_length: i32,
) -> u64 {
    load((at, length), (options_at, options_length))
}

#[no_mangle]
pub extern "C" fn nomi_call(name_at: u32, name_length: i32, args_at: u32, args_length: i32) -> u64 {
    call((name_at, name_length), (args_at, args_length), (0, 0))
}

#[no_mangle]
pub extern "C" fn nomi_call_with(
    name_at: u32,
    name_length: i32,
    args_at: u32,
    args_length: i32,
    options_at: u32,
    options_length: i32,
) -> u64 {
    call(
        (name_at, name_length),
        (args_at, args_length),
        (options_at, options_length),
    )
}

#[no_mangle]
pub extern "C" fn nomi_main() -> i32 {
    let ran = with_reactor(Reactor::main).unwrap_or_else(|why| Err((1, why)));
    let Err((status, why)) = ran else {
        return 0;
    };
    if !why.is_empty() {
        write_standard(Standard::Error, format!("{why}\n").as_bytes());
    }
    status.into()
}
