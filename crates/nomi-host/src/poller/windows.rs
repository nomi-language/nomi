//! Streams over Unix sockets as Windows has them: a path that two programs of
//! this machine meet at, and streams alone.
//!
//! Neither the standard library nor tokio has a type for one there. A socket of
//! Windows is a handle that does not say what it is of, and tokio's `TcpStream`
//! reads, writes and watches any stream's. So one is held as that, and the calls
//! that are of an address of TCP go to `socket2` in its place: an accept, and
//! what the ends are. No safe call reads a path out of an address, so a socket
//! keeps the paths it was made with. One that was accepted does not know the
//! path of who dialed it, which seldom has one.

use std::io::{ErrorKind, Result};
use std::os::windows::io::{AsSocket, BorrowedSocket};
use std::path::PathBuf;
use std::task::{ready, Context, Poll};

use socket2::{SockRef, Socket};
use tokio::io::Interest;
use tokio::net::TcpStream;

use super::watched;

pub(crate) struct UnixStream {
    socket: TcpStream,
    paths: [Option<PathBuf>; 2],
}

pub(crate) struct UnixListener {
    socket: TcpStream,
    path: PathBuf,
}

/// Has the poller watch a socket for streams of any family.
fn held(socket: Socket) -> Result<TcpStream> {
    watched(std::net::TcpStream::from(socket), TcpStream::from_std)
}

/// A socket that is connected, and the paths of its ends.
pub(crate) fn stream(socket: Socket, paths: [Option<&str>; 2]) -> Result<UnixStream> {
    Ok(UnixStream {
        socket: held(socket)?,
        paths: paths.map(|path| path.map(PathBuf::from)),
    })
}

/// A socket that listens at a path.
pub(crate) fn listener(socket: Socket, path: &str) -> Result<UnixListener> {
    Ok(UnixListener {
        socket: held(socket)?,
        path: path.into(),
    })
}

/// The path of this end and of the other, where each is known to have one.
pub(crate) fn paths(socket: &UnixStream) -> [Option<PathBuf>; 2] {
    socket.paths.clone()
}

impl UnixListener {
    /// The next connection. Nothing says who it is from.
    pub(crate) fn poll_accept(&self, cx: &mut Context<'_>) -> Poll<Result<(UnixStream, ())>> {
        loop {
            ready!(self.socket.poll_read_ready(cx))?;
            let accept = || SockRef::from(&self.socket).accept();
            let socket = match self.socket.try_io(Interest::READABLE, accept) {
                // Nothing has come after all, so this asks to be woken again.
                Err(error) if error.kind() == ErrorKind::WouldBlock => continue,
                accepted => held(accepted?.0)?,
            };
            let paths = [Some(self.path.clone()), None];
            return Poll::Ready(Ok((UnixStream { socket, paths }, ())));
        }
    }
}

impl UnixStream {
    pub(crate) fn try_read(&self, into: &mut [u8]) -> Result<usize> {
        self.socket.try_read(into)
    }

    pub(crate) fn try_write(&self, octets: &[u8]) -> Result<usize> {
        self.socket.try_write(octets)
    }

    pub(crate) fn poll_read_ready(&self, cx: &mut Context<'_>) -> Poll<Result<()>> {
        self.socket.poll_read_ready(cx)
    }

    pub(crate) fn poll_write_ready(&self, cx: &mut Context<'_>) -> Poll<Result<()>> {
        self.socket.poll_write_ready(cx)
    }
}

/// For the options of the socket.
impl AsSocket for UnixStream {
    fn as_socket(&self) -> BorrowedSocket<'_> {
        self.socket.as_socket()
    }
}
