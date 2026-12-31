//! What says when a socket is ready: tokio's reactor, on one thread that starts
//! with the first socket and has every socket of the process.
//!
//! It is the poller and nothing more. No task of a program runs on it. A read,
//! a write or an accept is tried by the task that wants it. One that cannot go
//! on leaves the waker of those who wait for the socket (`ask::Waiting`), and
//! the poller's thread wakes it when the socket is ready. That a socket is ready
//! is kept, so a try of one that is not makes no call of the system's.

use std::future::pending;
use std::io::{Error, Result};
use std::sync::OnceLock;

use socket2::SockRef;
use tokio::runtime::{Builder, EnterGuard, Handle};

pub(crate) use tokio::net::{TcpListener, TcpStream, UdpSocket};
#[cfg(unix)]
pub(crate) use tokio::net::{UnixDatagram, UnixListener, UnixStream};

/// Has the sockets that are made while this is held be the poller's.
pub(crate) fn enter() -> Result<EnterGuard<'static>> {
    static POLLER: OnceLock<std::result::Result<Handle, String>> = OnceLock::new();
    let started = POLLER.get_or_init(|| start().map_err(|error| error.to_string()));
    match started {
        Ok(poller) => Ok(poller.enter()),
        Err(why) => Err(Error::other(format!("no poller: {why}"))),
    }
}

/// Has the poller watch a socket, whose calls wait for nothing from then on.
/// `from` makes it tokio's.
pub(crate) fn watched<S, T>(socket: S, from: impl FnOnce(S) -> Result<T>) -> Result<T>
where
    for<'a> SockRef<'a>: From<&'a S>,
{
    let _poller = enter()?;
    SockRef::from(&socket).set_nonblocking(true)?;
    from(socket)
}

fn start() -> Result<Handle> {
    let runtime = Builder::new_current_thread().enable_io().build()?;
    let handle = runtime.handle().clone();
    let thread = std::thread::Builder::new().name("nomi-poller".to_owned());
    thread.spawn(move || runtime.block_on(pending::<()>()))?;
    Ok(handle)
}
