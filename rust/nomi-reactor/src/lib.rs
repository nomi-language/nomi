//! `nomi_engine_reactor.wasm`: the engine as a reactor of WASI, a module with
//! no command, whose host loads a program and calls what it exports
//! (vmrunner/reactor). `nomi build-vm --reactor` writes it as it is, and `nomi
//! build --target wasip1/wasm` with a program that has an `export fn` in it.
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
//! `options.rs` reads the options of the two that take them. `crossing.rs` has
//! what the module imports beside WASI, by which its host answers the program's
//! own `host fn`s while a call runs. The host has to end that call before the
//! next.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Duration;

use nomi_effects::{held_by_host, HostList};
use nomi_vm::{
    attached_to_module, compiled_image, compiled_program, write_standard, Answer, Host, HostCalls,
    Instance, Outcome, Standard,
};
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
    program: Option<Result<Instance, String>>,
    /// How long a call may take that does not say.
    limit: Option<Duration>,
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
    fn program(&mut self, options: &Options) -> Result<&mut Instance, String> {
        let image = attached_to_module();
        if self.program.is_none() && image.is_none() {
            return Err(NO_PROGRAM.into());
        }
        let start = || start(image.unwrap_or_default(), options, "the boot");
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
                let image = compiled_image("the loaded program", data)?;
                self.program = Some(Ok(start(image, options, "the load")?));
            }
        }
        let program = self.program(options)?;
        let exports = program.exports().into_iter().map(|x| x.signature);
        let exports = exports.collect();
        self.limit = options.timeout.or(self.limit);
        Ok(exports)
    }

    fn call(&mut self, name: &str, args: &str, limit: Option<Duration>) -> Result<String, String> {
        let limit = limit.or(self.limit);
        let program = self.program(&Options::default())?;
        let asked = program.call(name, args, limit);
        let answer = asked.and_then(|()| program.finish());
        told(answer, &format!("the call to `{name}`"), limit)
    }

    fn main(&mut self) -> Result<(), (u8, String)> {
        let limit = self.limit;
        let program = self.program(&Options::default()).map_err(|why| (1, why))?;
        let asked = program.main(limit);
        let answer = asked.and_then(|()| program.finish());
        let status = match &answer {
            Err(no) => match no.outcome {
                Outcome::Exited(status) => status as u8,
                _ => 1,
            },
            Ok(_) => 0,
        };
        let told = told(answer, "main", limit);
        told.map(|_| ()).map_err(|why| (status, why))
    }
}

/// Starts the program of `image`, held to what `options` say. `what` is what a
/// host calls that.
fn start(image: &[u8], options: &Options, what: &str) -> Result<Instance, String> {
    let names = [STD, HOST, HOST_CALLS].map(|x| format!("nomi_load_with's \"{x}\""));
    let calls = HostCalls {
        name: &names[2],
        keys: options.host_calls.as_deref().unwrap_or_default(),
        call: crossing::call,
    };
    let program = compiled_program(image, Some(calls))?;
    let image = program.image();
    let std = options.std.as_deref();
    // Whoever says what the program may have of std gives it nothing else.
    let host = options.host.as_deref().or(std.map(|_| &[][..]));
    if std.is_some() || host.is_some() {
        let list = |allowed, name| HostList { name, allowed };
        held_by_host(
            image,
            std.map(|x| list(x, &names[0])),
            host.map(|x| list(x, &names[1])),
        )?;
    }
    let host = Host {
        input: Box::new(std::io::stdin()),
        args: std::env::args().skip(1).collect(),
        output: Some(Box::new(write_standard)),
        standard: true,
        ..Host::default()
    };
    let mut program = Instance::start(Arc::new(program), host, false, options.timeout);
    let answer = program.finish();
    told(answer, what, options.timeout).map(|_| program)
}

/// An answer, or what a host is told when there is none, which `limit` may be
/// why.
fn told(answer: Answer, what: &str, limit: Option<Duration>) -> Result<String, String> {
    answer.map_err(|no| match (no.outcome, limit) {
        (Outcome::Stopped, Some(limit)) => {
            let ms = limit.as_millis();
            format!("{what} was stopped after {ms} ms, its timeout_ms")
        }
        _ => no.why,
    })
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
        with_reactor(|x| x.call(&name, &args, options.timeout))?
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
