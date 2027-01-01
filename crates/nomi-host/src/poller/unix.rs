//! Streams over Unix sockets as a Unix system has them.

use std::io::Result;
use std::os::unix::net;
use std::path::PathBuf;

use socket2::Socket;

use super::watched;

pub(crate) use tokio::net::{UnixDatagram, UnixListener, UnixStream};

/// A socket that is connected. The system knows the paths of its ends.
pub(crate) fn stream(socket: Socket, _: [Option<&str>; 2]) -> Result<UnixStream> {
    watched(net::UnixStream::from(socket), UnixStream::from_std)
}

/// A socket that listens.
pub(crate) fn listener(socket: Socket, _: &str) -> Result<UnixListener> {
    watched(net::UnixListener::from(socket), UnixListener::from_std)
}

/// The path of this end and of the other, where each has one.
pub(crate) fn paths(socket: &UnixStream) -> [Option<PathBuf>; 2] {
    [socket.local_addr(), socket.peer_addr()].map(|at| Some(at.ok()?.as_pathname()?.to_owned()))
}
