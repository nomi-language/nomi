//! A debug adapter, `nomi dap`: it speaks the Debug Adapter Protocol on its
//! standard input and output, compiles the program that a client launches
//! (`nomi-compile`) and runs it in this process under `nomi-vm`'s debugger. The
//! editor extensions start it. `tests/conversations.rs` holds it to recorded
//! conversations.
//!
//! # A launch
//!
//! A session is one launch of one program. `"mode": "run"` runs the `main` of a
//! file, or of a package with one entry point. `"mode": "test"` runs a file's
//! tests, or with `line` the test, the group or the example there, as `nomi
//! test --line` does.
//!
//! What the program writes comes to the client as events. A program that is run
//! has a terminal that the client opens, if it can, since the debug console has
//! no input to give. The client runs `nomi dap-terminal <address>` there, which
//! connects back and carries the two ways (`terminal`). On Unix the address is a
//! Unix socket in a directory that only the user can enter. On Windows it is a
//! port of this machine with a secret, which is what connects has to send first
//! (`connection`).
//!
//! The program is lowered with what a debugger needs: a mark before each
//! statement, arm, turn of a loop and stage of a pipeline, and each name with
//! its type and where it can be read. A stop is at a mark. The parts of a value
//! are read off it as it is held, with no code of the program's run, and by the
//! names that Nomi reads them by, `first` and `second` for a tuple's.
//!
//! # One thread
//!
//! One thread answers the client and runs the program (`server`). It takes the
//! requests that came, then pumps the program for a few steps, so a request is
//! answered between two statements, and a stop is told after the answer to the
//! request that led to it. Another thread reads the requests, and a third what
//! is typed in the program's terminal. A host call that waits outside the
//! engine, such as a request over the network, holds the answers up until it
//! returns.
//!
//! # The parts
//!
//! * `client` has the messages in and out.
//! * `launch` reads a launch's configuration and compiles its program.
//! * `session` is a launched program: how it starts, goes on, stops and ends.
//! * `inspect` has what a client reads of a stopped program: its stack, scopes
//!   and variables, where each is bound, and what an `io.capture` holds.
//! * `breakpoints` has the lines and functions that stop, and what a
//!   condition, a count and a log message decide there.
//! * `evaluate` compiles an expression and runs it where the program stands.
//! * `terminal` has the program's input and output.
//! * `connection` has how a terminal reaches its session on each system.
//!
//! # Expressions
//!
//! A watch, a hover, the console, a condition and a log message all evaluate
//! an expression in one way (`evaluate`). A name and a path of fields from one
//! are read of the stopped program. Anything else goes through three crates:
//!
//! * `nomi_compile::expression` makes a function of it, after the text of the
//!   frame's file, and lowers the whole program again with that function last,
//!   so the numbers of the program's own functions are those of the image that
//!   runs. A closure of the stopped program holds such a number.
//! * `nomi-effects` says what the function can reach. One with an effect, or
//!   with a call whose cost no limit on steps bounds, is refused.
//! * [`nomi_vm::Evaluator`] calls it in a world of its own beside the
//!   program's, with the bindings the program has computed and the app fields
//!   of the frame. No statement of it stops or is recorded, so the program goes
//!   on, or back, as if it had not run.
//!
//! An expression is compiled once for the same file and names. A condition and
//! a log message are compiled when the breakpoint is set, for the names of the
//! line it stops at, and one that is wrong is said there. That checks the whole
//! program each time.
//!
//! In a frame of std the expression is in a file of its own beside the entry,
//! so it sees the names of the frame and what the prelude has, and not what is
//! private to that module.
//!
//! # Names
//!
//! A frame, a value and a step-in target are numbered from 1 as they are
//! handed out, until the program goes on. A place in the source keeps its
//! number, since it does not move.
//!
//! # Windows
//!
//! A client there can write a drive's letter in lower case, which no position
//! has.

use std::io::{Read, Write};

mod breakpoints;
mod client;
mod connection;
mod evaluate;
mod inspect;
mod launch;
mod server;
mod session;
mod terminal;

pub use terminal::COMMAND as TERMINAL;

/// The depth of an expression is the depth of the calls that read it.
const STACK: usize = 256 << 20;

/// Answers a client on this process's standard input and output until it
/// disconnects or its input ends. A program that still runs is stopped.
pub fn serve() -> Result<(), String> {
    serve_on(std::io::stdin(), std::io::stdout())
}

/// Answers a client that writes to `from` and reads `to`.
pub fn serve_on(
    from: impl Read + Send + 'static,
    to: impl Write + Send + 'static,
) -> Result<(), String> {
    let thread = std::thread::Builder::new().stack_size(STACK);
    let serving = thread.spawn(move || server::Server::new(from, to)?.run());
    let serving = serving.map_err(|why| why.to_string())?;
    // The panic has said why.
    let failed = |_| Err("the adapter failed".to_string());
    serving.join().unwrap_or_else(failed)
}

/// Carries this process's terminal to the session at `address`, which had a
/// client run it there.
pub fn carry(address: &str) -> Result<(), String> {
    terminal::carry(address).map_err(|why| why.to_string())
}
