//! The sockets of an engine that has none: a module in WebAssembly, or one that
//! is built without the feature `net`. `none_here` is why, and `sockets` answers
//! it before it makes one, so nothing else here is ever reached.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

use nomi_rt::Halt;

use super::{Before, Probes};
use crate::connection::Wire;

/// Why there are none.
pub(super) fn none_here() -> Option<&'static str> {
    Some(match (cfg!(target_family = "wasm"), nomi_wasm::is_on_page()) {
        (true, true) => {
            "a WebAssembly program in a browser has no sockets: it cannot listen for or open connections"
        }
        (true, false) => "a WASI program has no sockets: it cannot listen for or open connections",
        (false, _) => {
            "this build of the engine has no sockets: it cannot listen for or open connections"
        }
    })
}

pub(super) type Called<T> = Result<T, (&'static str, Error)>;

fn none<T>() -> std::io::Result<T> {
    Err(ErrorKind::Unsupported.into())
}

fn socket<T>() -> Called<T> {
    none().map_err(|error| ("socket", error))
}

pub(super) fn reach(
    _: SocketAddr,
    _: Option<SocketAddr>,
    _: Before,
    _: Option<Duration>,
) -> Called<TcpStream> {
    socket()
}

pub(super) fn listen(_: SocketAddr, _: Before) -> Called<TcpListener> {
    socket()
}

pub(super) fn datagrams(_: SocketAddr, _: Before) -> Called<UdpSocket> {
    socket()
}

#[cfg(unix)]
pub(super) fn reach_unix(
    _: &str,
    _: Option<&str>,
    _: Before,
) -> Called<std::os::unix::net::UnixStream> {
    socket()
}

#[cfg(unix)]
pub(super) fn listen_unix(_: &str, _: Before) -> Called<std::os::unix::net::UnixListener> {
    socket()
}

#[cfg(unix)]
pub(super) fn datagrams_unix(_: &str, _: Before) -> Called<std::os::unix::net::UnixDatagram> {
    socket()
}

pub(super) fn shut(_: &Wire, _: Shutdown) -> std::io::Result<()> {
    none()
}

pub(super) fn option(_: &Wire, _: &str, _: bool, _: Option<i32>) -> std::io::Result<Option<u32>> {
    none()
}

pub(super) struct Interface;

pub(super) const PICKED: Interface = Interface;

pub(super) fn interface(_: &str, _: bool) -> Result<Result<Interface, String>, Halt> {
    Err(Halt::unsupported("the network interfaces of this system"))
}

pub(super) fn group(_: &Wire, _: bool, _: IpAddr, _: &Interface) -> std::io::Result<()> {
    none()
}

pub(super) fn send_on(_: &Wire, _: bool, _: &Interface) -> std::io::Result<()> {
    none()
}

pub(super) fn probe(_: &Wire, _: Probes) -> std::io::Result<()> {
    none()
}

pub(super) fn linger(_: &Wire, _: i64) -> std::io::Result<()> {
    none()
}
