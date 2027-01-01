//! What says when a socket is ready: tokio's reactor, on one thread that starts
//! with the first socket and has every socket of the process.
//!
//! It is the poller and nothing more. No task of a program runs on it. A read,
//! a write or an accept is tried by the task that wants it. One that cannot go
//! on leaves the waker of those who wait for the socket (`ask::Waiting`), and
//! the poller's thread wakes it when the socket is ready. That a socket is ready
//! is kept, so a try of one that is not makes no call of the system's.
//!
//! What a connection does of itself from time to time, which is a WebSocket's
//! pings, is done there too ([`every`]).

#[cfg_attr(unix, path = "poller/unix.rs")]
#[cfg_attr(windows, path = "poller/windows.rs")]
mod local;

use std::future::{pending, poll_fn};
use std::io::{Error, Result};
use std::sync::OnceLock;
use std::task::{Poll, Waker};
use std::time::Duration;

use socket2::SockRef;
use tokio::runtime::{Builder, EnterGuard, Handle};

#[cfg(unix)]
pub(crate) use local::UnixDatagram;
pub(crate) use local::{listener, paths, stream, UnixListener, UnixStream};
pub(crate) use tokio::net::{TcpListener, TcpStream, UdpSocket};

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

/// Something a connection does of itself.
pub(crate) trait Task: Send + 'static {
    /// Goes on with it, and answers whether there is to be another, or `None`
    /// when `waker` is to be woken first.
    fn go(&mut self, waker: &Waker) -> Option<bool>;
}

/// Does what `next` makes each time so much time is over, until it makes nothing
/// or one that is the last.
pub(crate) fn every<T: Task>(
    time: Duration,
    next: impl Fn() -> Option<T> + Send + 'static,
) -> Result<()> {
    let _poller = enter()?;
    // It ends by itself.
    drop(tokio::spawn(async move {
        loop {
            tokio::time::sleep(time).await;
            let Some(mut task) = next() else { return };
            let goes = poll_fn(|cx| task.go(cx.waker()).map_or(Poll::Pending, Poll::Ready));
            if !goes.await {
                return;
            }
        }
    }));
    Ok(())
}

fn start() -> Result<Handle> {
    let runtime = Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;
    let handle = runtime.handle().clone();
    let thread = std::thread::Builder::new().name("nomi-poller".to_owned());
    thread.spawn(move || runtime.block_on(pending::<()>()))?;
    Ok(handle)
}
