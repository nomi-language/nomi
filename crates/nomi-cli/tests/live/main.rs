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
//! What Windows does not have is marked where it is. Its console can send a
//! program one signal, Ctrl-Break, which is SIGINT there ([`interrupt`]), so a
//! test of another, or of `std::signals`, is of Unix alone. So are `sockets`,
//! and the test of `input` that has a shell close the standard input.

mod child;
#[path = "../engine/mod.rs"]
mod engine;
mod input;
#[path = "../interrupt/mod.rs"]
mod interrupt;
mod limits;
mod pty;
mod signals;
#[cfg(unix)]
mod sockets;
mod terminal;
