//! How a session and the terminal of its program reach each other. The session
//! listens, and gives the client an address, one word, to hand to what it runs
//! in the terminal, which connects to it.
//!
//! Each system has one way, [`System`]:
//!
//! * Unix has a socket in a directory that only this user can enter (`unix`).
//! * Windows has Unix sockets, but the stable standard library has none there. It
//!   has a port of this machine, which any process here can connect to, so the
//!   address holds a secret that the terminal says first (`tcp`).
//!
//! `tcp` uses nothing of Windows, so the tests of every system run it.

use std::io::{Read, Result, Write};

#[cfg(any(windows, test))]
pub mod tcp;
#[cfg(unix)]
mod unix;

#[cfg(windows)]
pub use tcp::Loopback as System;
#[cfg(unix)]
pub use unix::Socket as System;

/// Where a session listens for its terminal, until it is dropped.
pub trait Listener: Sized {
    fn new() -> Result<Self>;

    fn address(&self) -> String;

    /// The terminal, if it has connected. This does not wait.
    fn accept(&mut self) -> Result<Option<Box<dyn Stream>>>;

    /// Connects to the session that listens at `address`.
    fn connect(address: &str) -> Result<Box<dyn Stream>>;
}

/// One end of a connection. A read of it waits.
pub trait Stream: Read + Write + Send {
    /// The same end, for another thread.
    fn try_clone(&self) -> Result<Box<dyn Stream>>;

    /// Ends what this end sends. The other one reads what was sent, then the
    /// end of its input.
    fn finish(&self) -> Result<()>;
}
