//! The sockets of an engine that has none. There is never one of these, so
//! nothing here is ever called.

use std::io::Result;
use std::net::SocketAddr;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

pub(crate) enum TcpListener {}
pub(crate) enum TcpStream {}
pub(crate) enum UdpSocket {}

#[cfg(unix)]
pub(crate) use local::{UnixDatagram, UnixListener, UnixStream};

pub(crate) struct EnterGuard;

/// Something a connection does of itself.
pub(crate) trait Task: Send + 'static {
    fn go(&mut self, waker: &Waker) -> Option<bool>;
}

pub(crate) fn enter() -> Result<EnterGuard> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub(crate) fn watched<S, T>(_: S, _: impl FnOnce(S) -> Result<T>) -> Result<T> {
    Err(std::io::ErrorKind::Unsupported.into())
}

pub(crate) fn every<T: Task>(_: Duration, _: impl Fn() -> Option<T>) -> Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

impl TcpListener {
    pub(crate) fn from_std(_: std::net::TcpListener) -> Result<TcpListener> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(crate) fn poll_accept(&self, _: &mut Context<'_>) -> Poll<Result<(TcpStream, SocketAddr)>> {
        match *self {}
    }
}

impl TcpStream {
    pub(crate) fn from_std(_: std::net::TcpStream) -> Result<TcpStream> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(crate) fn try_read(&self, _: &mut [u8]) -> Result<usize> {
        match *self {}
    }

    pub(crate) fn try_write(&self, _: &[u8]) -> Result<usize> {
        match *self {}
    }

    pub(crate) fn poll_read_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
        match *self {}
    }

    pub(crate) fn poll_write_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
        match *self {}
    }

    pub(crate) fn set_nodelay(&self, _: bool) -> Result<()> {
        match *self {}
    }

    pub(crate) fn local_addr(&self) -> Result<SocketAddr> {
        match *self {}
    }

    pub(crate) fn peer_addr(&self) -> Result<SocketAddr> {
        match *self {}
    }
}

impl UdpSocket {
    pub(crate) fn from_std(_: std::net::UdpSocket) -> Result<UdpSocket> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub(crate) fn try_recv(&self, _: &mut [u8]) -> Result<usize> {
        match *self {}
    }

    pub(crate) fn try_send(&self, _: &[u8]) -> Result<usize> {
        match *self {}
    }

    pub(crate) fn try_recv_from(&self, _: &mut [u8]) -> Result<(usize, SocketAddr)> {
        match *self {}
    }

    pub(crate) fn try_send_to(&self, _: &[u8], _: SocketAddr) -> Result<usize> {
        match *self {}
    }

    pub(crate) fn poll_recv_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
        match *self {}
    }

    pub(crate) fn poll_send_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
        match *self {}
    }

    pub(crate) fn local_addr(&self) -> Result<SocketAddr> {
        match *self {}
    }

    pub(crate) fn peer_addr(&self) -> Result<SocketAddr> {
        match *self {}
    }
}

/// The sockets that only Unix has.
#[cfg(unix)]
mod local {
    use std::io::Result;
    use std::os::unix::net::{self, SocketAddr};
    use std::task::{Context, Poll};

    pub(crate) enum UnixListener {}
    pub(crate) enum UnixStream {}
    pub(crate) enum UnixDatagram {}

    impl UnixListener {
        pub(crate) fn from_std(_: net::UnixListener) -> Result<UnixListener> {
            Err(std::io::ErrorKind::Unsupported.into())
        }

        pub(crate) fn poll_accept(
            &self,
            _: &mut Context<'_>,
        ) -> Poll<Result<(UnixStream, SocketAddr)>> {
            match *self {}
        }
    }

    impl UnixStream {
        pub(crate) fn from_std(_: net::UnixStream) -> Result<UnixStream> {
            Err(std::io::ErrorKind::Unsupported.into())
        }

        pub(crate) fn try_read(&self, _: &mut [u8]) -> Result<usize> {
            match *self {}
        }

        pub(crate) fn try_write(&self, _: &[u8]) -> Result<usize> {
            match *self {}
        }

        pub(crate) fn poll_read_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
            match *self {}
        }

        pub(crate) fn poll_write_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
            match *self {}
        }

        pub(crate) fn local_addr(&self) -> Result<SocketAddr> {
            match *self {}
        }

        pub(crate) fn peer_addr(&self) -> Result<SocketAddr> {
            match *self {}
        }
    }

    impl UnixDatagram {
        pub(crate) fn from_std(_: net::UnixDatagram) -> Result<UnixDatagram> {
            Err(std::io::ErrorKind::Unsupported.into())
        }

        pub(crate) fn try_recv(&self, _: &mut [u8]) -> Result<usize> {
            match *self {}
        }

        pub(crate) fn try_send(&self, _: &[u8]) -> Result<usize> {
            match *self {}
        }

        pub(crate) fn try_recv_from(&self, _: &mut [u8]) -> Result<(usize, SocketAddr)> {
            match *self {}
        }

        pub(crate) fn try_send_to(&self, _: &[u8], _: &str) -> Result<usize> {
            match *self {}
        }

        pub(crate) fn poll_recv_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
            match *self {}
        }

        pub(crate) fn poll_send_ready(&self, _: &mut Context<'_>) -> Poll<Result<()>> {
            match *self {}
        }

        pub(crate) fn local_addr(&self) -> Result<SocketAddr> {
            match *self {}
        }

        pub(crate) fn peer_addr(&self) -> Result<SocketAddr> {
            match *self {}
        }
    }
}
