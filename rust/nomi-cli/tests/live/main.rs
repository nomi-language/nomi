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
//!
//! `limits` and `input` run on every system, but for the test of `input` that has
//! a shell close the standard input. The others are of a Unix system. `signals`
//! could hold Windows to the same: a program that is started there in a process
//! group of its own (`CREATE_NEW_PROCESS_GROUP`) can be sent Ctrl-Break, which is
//! its SIGINT. That takes `GenerateConsoleCtrlEvent`, which needs `unsafe` or a
//! crate for it.

mod child;
#[cfg(unix)]
#[path = "../engine/mod.rs"]
mod engine;
mod input;
mod limits;
#[cfg(unix)]
mod pty;
#[cfg(unix)]
mod signals;
#[cfg(unix)]
mod sockets;
#[cfg(unix)]
mod terminal;
