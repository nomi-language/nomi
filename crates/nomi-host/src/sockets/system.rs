//! The operating system's sockets, made and set by `socket2`: what is set of
//! one before it has an address, and the options of one that is open, some of
//! which every one has.

use std::io::Error;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

use nomi_rt::Halt;
use socket2::{SockAddr, SockRef, Socket, TcpKeepalive, Type};

use super::{Before, Probes};
use crate::connection::Wire;
use crate::poller::{listener, stream, UnixListener, UnixStream};

/// Why there are none here, on a system that has none.
pub(super) fn none_here() -> Option<&'static str> {
    None
}

/// How many connections wait to be accepted.
const BACKLOG: i32 = 128;

/// The call that failed, and how.
pub(super) type Called<T> = Result<T, (&'static str, Error)>;

fn during<T>(call: &'static str, done: std::io::Result<T>) -> Called<T> {
    done.map_err(|error| (call, error))
}

/// Every address of this machine's in the family of `at`.
fn any_of(at: &SocketAddr) -> IpAddr {
    match at {
        SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    }
}

/// A socket without an address.
fn made(at: &SockAddr, kind: Type, before: Before) -> Called<Socket> {
    let socket = during("socket", Socket::new(at.domain(), kind, None))?;
    let set = || {
        if at.is_ipv6() {
            socket.set_only_v6(before.only_v6)?;
        }
        if kind == Type::DGRAM && !at.is_unix() {
            socket.set_broadcast(true)?;
        }
        if before.reuse_address {
            socket.set_reuse_address(true)?;
        }
        if before.reuse_port {
            #[cfg(unix)]
            socket.set_reuse_port(true)?;
        }
        Ok(())
    };
    during("setsockopt", set())?;
    Ok(socket)
}

/// Connects a stream to an address, from one of this machine's when it is
/// given one.
fn connected(
    to: &SockAddr,
    from: Option<&SockAddr>,
    before: Before,
    left: Option<Duration>,
) -> Called<Socket> {
    let socket = made(to, Type::STREAM, before)?;
    if let Some(from) = from {
        during("bind", socket.bind(from))?;
    }
    let done = match left {
        Some(left) => socket.connect_timeout(to, left),
        None => socket.connect(to),
    };
    during("connect", done)?;
    Ok(socket)
}

pub(super) fn reach(
    to: SocketAddr,
    from: Option<SocketAddr>,
    before: Before,
    left: Option<Duration>,
) -> Called<TcpStream> {
    // An address that is any of this machine's is one of the other's family.
    let from = from.map(|from| match from.ip().is_unspecified() {
        true => SocketAddr::new(any_of(&to), from.port()),
        false => from,
    });
    let from = from.map(SockAddr::from);
    connected(&to.into(), from.as_ref(), before, left).map(TcpStream::from)
}

pub(super) fn reach_unix(to: &str, from: Option<&str>, before: Before) -> Called<UnixStream> {
    let at = |path| during("connect", SockAddr::unix(path));
    let own = from.map(at).transpose()?;
    let socket = connected(&at(to)?, own.as_ref(), before, None)?;
    during("connect", stream(socket, [from, Some(to)]))
}

/// A socket that is bound, and listens when it is one for streams.
fn bound(at: &SockAddr, kind: Type, before: Before) -> Called<Socket> {
    let socket = made(at, kind, before)?;
    during("bind", socket.bind(at))?;
    if kind == Type::STREAM {
        during("listen", socket.listen(BACKLOG))?;
    }
    Ok(socket)
}

pub(super) fn listen(at: SocketAddr, before: Before) -> Called<TcpListener> {
    bound(&at.into(), Type::STREAM, before.listening()).map(TcpListener::from)
}

pub(super) fn listen_unix(path: &str, before: Before) -> Called<UnixListener> {
    let at = during("bind", SockAddr::unix(path))?;
    let socket = bound(&at, Type::STREAM, before.listening())?;
    during("bind", listener(socket, path))
}

pub(super) fn datagrams(at: SocketAddr, before: Before) -> Called<UdpSocket> {
    let (at, before) = match at.ip() {
        // More than one socket takes what is sent to a group.
        ip if ip.is_multicast() => {
            let shared = Before {
                reuse_address: true,
                reuse_port: before.reuse_port || cfg!(not(target_os = "linux")),
                ..before
            };
            (SocketAddr::new(any_of(&at), at.port()), shared)
        }
        _ => (at, before),
    };
    bound(&at.into(), Type::DGRAM, before).map(UdpSocket::from)
}

#[cfg(unix)]
pub(super) fn datagrams_unix(at: &str, before: Before) -> Called<std::os::unix::net::UnixDatagram> {
    let at = during("bind", SockAddr::unix(at))?;
    bound(&at, Type::DGRAM, before).map(Into::into)
}

/// The socket that carries a connection, for its options.
fn socket_of(wire: &Wire) -> Option<SockRef<'_>> {
    Some(match wire {
        Wire::Pipe(_) | Wire::Tls(_) => return None,
        Wire::Tcp(socket) => SockRef::from(socket),
        Wire::Udp(socket) => SockRef::from(socket),
        Wire::Unix(socket) => SockRef::from(socket),
        #[cfg(unix)]
        Wire::Datagrams(socket) => SockRef::from(socket),
    })
}

/// Ends one half of a stream. What carries no stream has none.
pub(super) fn shut(wire: &Wire, how: Shutdown) -> std::io::Result<()> {
    match wire {
        Wire::Udp(_) => Ok(()),
        #[cfg(unix)]
        Wire::Datagrams(_) => Ok(()),
        wire => socket_of(wire).map_or(Ok(()), |socket| socket.shutdown(how)),
    }
}

/// Sets an option, or reads it: `None` for a wire that has none.
pub(super) fn option(
    wire: &Wire,
    name: &str,
    is_v6: bool,
    set: Option<i32>,
) -> std::io::Result<Option<u32>> {
    let Some(socket) = socket_of(wire) else {
        return Ok(None);
    };
    let Some(value) = set else {
        let count = |size: usize| u32::try_from(size).unwrap_or(u32::MAX);
        return Ok(Some(match (name, is_v6) {
            ("read_buffer", _) => count(socket.recv_buffer_size()?),
            ("write_buffer", _) => count(socket.send_buffer_size()?),
            ("broadcast", _) => socket.broadcast()?.into(),
            ("ttl", false) => socket.ttl_v4()?,
            ("ttl", true) => socket.unicast_hops_v6()?,
            ("multicast_ttl", false) => socket.multicast_ttl_v4()?,
            ("multicast_ttl", true) => socket.multicast_hops_v6()?,
            ("multicast_loopback", false) => socket.multicast_loop_v4()?.into(),
            ("multicast_loopback", true) => socket.multicast_loop_v6()?.into(),
            _ => return Ok(None),
        }));
    };
    // The system refuses what it takes for less than 0.
    let (number, size, on) = (value as u32, value as usize, value != 0);
    match (name, is_v6) {
        ("read_buffer", _) => socket.set_recv_buffer_size(size)?,
        ("write_buffer", _) => socket.set_send_buffer_size(size)?,
        ("broadcast", _) => socket.set_broadcast(on)?,
        ("ttl", false) => socket.set_ttl_v4(number)?,
        ("ttl", true) => socket.set_unicast_hops_v6(number)?,
        ("multicast_ttl", false) => socket.set_multicast_ttl_v4(number)?,
        ("multicast_ttl", true) => socket.set_multicast_hops_v6(number)?,
        ("multicast_loopback", false) => socket.set_multicast_loop_v4(on)?,
        ("multicast_loopback", true) => socket.set_multicast_loop_v6(on)?,
        _ => return Ok(None),
    }
    Ok(Some(number))
}

/// Joins a multicast group on an interface, or leaves it.
pub(super) fn group(wire: &Wire, join: bool, group: IpAddr, on: &Interface) -> std::io::Result<()> {
    let Some(socket) = socket_of(wire) else {
        return Ok(());
    };
    match (group, join) {
        (IpAddr::V4(group), true) => socket.join_multicast_v4(&group, &on.address),
        (IpAddr::V4(group), false) => socket.leave_multicast_v4(&group, &on.address),
        (IpAddr::V6(group), true) => socket.join_multicast_v6(&group, on.number),
        (IpAddr::V6(group), false) => socket.leave_multicast_v6(&group, on.number),
    }
}

/// Sends what goes to a group out of an interface.
pub(super) fn send_on(wire: &Wire, is_v6: bool, on: &Interface) -> std::io::Result<()> {
    match (socket_of(wire), is_v6) {
        (None, _) => Ok(()),
        (Some(socket), false) => socket.set_multicast_if_v4(&on.address),
        (Some(socket), true) => socket.set_multicast_if_v6(on.number),
    }
}

/// A network interface, by what names it to an option of IPv4 and to one of
/// IPv6.
pub(super) struct Interface {
    address: Ipv4Addr,
    number: u32,
}

/// The one the system picks.
pub(super) const PICKED: Interface = Interface {
    address: Ipv4Addr::UNSPECIFIED,
    number: 0,
};

/// The interface with a name, or why an option has none.
#[cfg(unix)]
pub(super) fn interface(name: &str, is_v6: bool) -> Result<Result<Interface, String>, Halt> {
    let Ok(number) = nix::net::if_::if_nametoindex(name) else {
        return Ok(Err("route ip+net: no such network interface".to_owned()));
    };
    if is_v6 {
        return Ok(Ok(Interface { number, ..PICKED }));
    }
    let every = match nix::ifaddrs::getifaddrs() {
        Ok(every) => every,
        Err(error) => return Ok(Err(format!("route ip+net: {}", error.desc()))),
    };
    let mut its = every.filter(|one| one.interface_name == name);
    let address = its.find_map(|one| Some(one.address?.as_sockaddr_in()?.ip()));
    Ok(match address {
        Some(address) => Ok(Interface { address, number }),
        None => Err(format!("the interface {name} has no IPv4 address")),
    })
}

#[cfg(not(unix))]
pub(super) fn interface(_: &str, _: bool) -> Result<Result<Interface, String>, Halt> {
    Err(Halt::unsupported("the network interfaces of this system"))
}

/// Has the system ask now and then whether the other end is there.
pub(super) fn probe(wire: &Wire, probes: Probes) -> std::io::Result<()> {
    let Some(socket) = socket_of(wire) else {
        return Ok(());
    };
    // The default when it is 0, and what the system has when it is below.
    let time = |nanos: i64| match nanos {
        0 => Some(Duration::from_secs(15)),
        ..0 => None,
        _ => Some(Duration::from_secs(
            nanos.unsigned_abs().div_ceil(1_000_000_000),
        )),
    };
    let count = match probes.count {
        0 => Some(9),
        count => u32::try_from(count).ok(),
    };
    let mut set = TcpKeepalive::new();
    if let Some(idle) = time(probes.idle) {
        set = set.with_time(idle);
    }
    if let Some(interval) = time(probes.interval) {
        set = set.with_interval(interval);
    }
    if let Some(count) = count {
        set = set.with_retries(count);
    }
    socket.set_tcp_keepalive(&set)?;
    socket.set_keepalive(probes.on)
}

/// How long a stream that is closed goes on sending what is left, or the
/// system's own way.
pub(super) fn linger(wire: &Wire, seconds: i64) -> std::io::Result<()> {
    let seconds = u64::try_from(seconds).ok();
    let time = seconds.map(|seconds| Duration::from_secs(seconds.min(i32::MAX as u64)));
    socket_of(wire).map_or(Ok(()), |socket| socket.set_linger(time))
}
