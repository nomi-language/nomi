//! What `nomi-rs` does while it runs, which a line of `cases/commands.txt`
//! cannot show: at a terminal, under a signal, at a time limit, and with a
//! standard input that goes on.
//!
//! * `terminal` runs it at a pseudo-terminal ([`pty`]): the modes that
//!   `std::terminal` sets and puts back, color, and the REPL's editing.
//! * `signals` sends it signals, and what `build` wrote too.
//! * `limits` has tests that do not end.
//! * `sockets` starts it with sockets that it did not open.
//! * `input` gives it standard input a piece at a time.
//!
//! Nothing waits for a time that was guessed. A test waits for a line of output,
//! for the mode of a terminal or for the end of a process, and fails when that
//! has not come in [`child::LONGEST`].

#![cfg(unix)]

mod child;
#[path = "../engine/mod.rs"]
mod engine;
mod input;
mod limits;
mod pty;
mod signals;
mod sockets;
mod terminal;
