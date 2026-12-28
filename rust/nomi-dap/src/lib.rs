//! A debug adapter: `nomi dap` with no Go. It speaks the Debug Adapter
//! Protocol, compiles the program that a client launches (`nomi-compile`) and
//! runs it in this process under `nomi-vm`'s debugger. What it answers is what
//! the Go adapter answers (`internal/dap`, whose package documentation has the
//! protocol's rules), and the recorded conversations of that package's tests
//! hold it to that (`tests/conversations.rs`).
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
//! * `evaluate` reads an expression.
//! * `terminal` has the program's input and output.
//!
//! # Expressions
//!
//! A name and a path of fields from one are read of the stopped program, for a
//! watch, a hover, the console, a condition and a log message. Any other
//! expression is refused. Go compiles one as a function added to the frame's
//! file, whose parameters are the frame's variables at the types the debugger
//! gives, and runs it on a view of the stopped machine. `nomi-compile` checks
//! and lowers such a function as it is. These are missing:
//!
//! * An image that has the program's own functions, symbols and types under
//!   the numbers they have, and the new function after them. A closure of the
//!   stopped program holds a function's number, and `nomi_build::image` numbers
//!   each program from nothing.
//! * A way for the engine to run a function of that image with the stopped
//!   program's bindings and the frame's app fields, for so many steps, without
//!   a statement of it stopping or being recorded.
//! * The walk that finds which effects a function can reach
//!   (`internal/vm/effects.go`), which `nomi effects` needs as well. Without it
//!   a hover could write a file.
//!
//! # Names
//!
//! A frame, a value and a step-in target are numbered from 1 as they are
//! handed out, until the program goes on. A place in the source keeps its
//! number, since it does not move.
//!
//! # Windows
//!
//! The crate builds on Unix only. A terminal is connected by a Unix socket,
//! which Rust's standard library does not have on Windows, and a client there
//! can write a drive's letter in lower case, which no position has.

use std::io::{Read, Write};

mod breakpoints;
mod client;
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

/// Carries this process's terminal to the session at `socket`, which had a
/// client run it there.
pub fn carry(socket: &str) -> Result<(), String> {
    terminal::carry(socket).map_err(|why| why.to_string())
}
