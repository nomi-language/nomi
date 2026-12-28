//! `http/host`'s sockets, as `std::net` and `std::udp` open them: streams over
//! TCP and Unix sockets, their listeners, and datagrams
//! (internal/stdhttp/netconn.go, datagram.go and sockopt.go).
//!
//! What waits for the operating system waits on a thread of its own: finding
//! a name's addresses and connecting. An accept, a receive and a send look
//! again until they are done. `tls` does the handshake of a connection that
//! is dialed or accepted with a configuration, before the program has it.
//!
//! These are the sockets of Rust's standard library, and `rustix` sets the
//! sizes of their buffers on a Unix system. Nothing here sets TCP's probes and
//! its lingering, or `SO_REUSEPORT`, connects from a chosen address, or looks
//! up more than the addresses of a name. What asks for one of these is
//! unsupported.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::net::{SocketAddrV6, UdpSocket};
#[cfg(unix)]
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, later, watch, Away, Operation, Turn};
use crate::connection::{answer, conn, parts, wall_clock, words, Address, Conn, Line, Way, Wire};
use crate::http::split_address;
use crate::streams::locked;
use crate::system::process_id;
use crate::tls::{Shaking, TlsConfig};
use crate::value::{Answer, Tried};
use crate::{argument, Acting, Context, Reply};

/// The name and the fields of a `net.Error`.
pub(crate) type Parts = Vec<String>;

fn invalid(address: &str, why: &str) -> Parts {
    vec!["InvalidAddress".into(), address.into(), why.into()]
}

/// A name the resolver has nothing for.
fn unknown(name: &str, why: &str) -> Parts {
    let [none, yes, no] = ["", "true", "false"].map(str::to_owned);
    vec!["Dns".into(), name.into(), why.into(), none, yes, no]
}

/// Why a socket is not opened.
pub(crate) struct Refusal {
    pub(crate) parts: Parts,
    /// All of it as Go says it.
    pub(crate) text: String,
}

/// An operation of the operating system on an address, for its errors.
#[derive(Clone)]
struct Doing<'a> {
    operation: &'static str,
    /// The address as the program gave it.
    address: &'a str,
    network: &'a str,
}

impl Doing<'_> {
    /// The parts of an error that `call` on `at` came to.
    fn failed(&self, at: &str, call: &str, error: &Error) -> Refusal {
        // Go names the call for what the system answers.
        let verb = match self.operation {
            "bind" => "listen",
            operation => operation,
        };
        let text = format!("{verb} {} {at}: {call}: {}", self.network, words(error));
        let parts = parts(self.operation, self.address, error, || text.clone());
        Refusal { parts, text }
    }

    /// The refusal of an address that stands for none.
    fn unresolved(&self, parts: Parts) -> Refusal {
        let what = match &parts[..] {
            [kind, address, why] if kind == "InvalidAddress" => format!("address {address}: {why}"),
            [_, name, why, ..] => format!("lookup {name}: {why}"),
            _ => String::new(),
        };
        let text = format!("{} {}: {what}", self.operation, self.network);
        Refusal { parts, text }
    }
}

/// The port of a service, which is a number or has a name.
fn port(network: &str, service: &str) -> Result<u16, Parts> {
    let digits = service.strip_prefix(['+', '-']).unwrap_or(service);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        let named = named_port(network, service);
        return named.ok_or_else(|| unknown(&format!("{network}/{service}"), "unknown port"));
    }
    let number = match digits {
        // Nothing is port 0, and so is a sign alone.
        "" => Some(0),
        digits => digits.parse().ok(),
    };
    let number = number.filter(|&number| number == 0 || !service.starts_with('-'));
    number.ok_or_else(|| invalid(service, "invalid port"))
}

fn named_port(network: &str, service: &str) -> Option<u16> {
    /// The ones Go knows without the system's list.
    const KNOWN: &[(&str, u16)] = &[
        ("ftp", 21),
        ("ftps", 990),
        ("gopher", 70),
        ("http", 80),
        ("https", 443),
        ("imap2", 143),
        ("imap3", 220),
        ("imaps", 993),
        ("pop3", 110),
        ("pop3s", 995),
        ("smtp", 25),
        ("submissions", 465),
        ("ssh", 22),
        ("telnet", 23),
    ];
    let name = service.to_ascii_lowercase();
    let known = KNOWN.iter().find(|known| known.0 == name);
    match known {
        Some(known) if network == "tcp" => return Some(known.1),
        _ if name == "domain" => return Some(53),
        _ => {}
    }
    let list = std::fs::read("/etc/services").unwrap_or_default();
    String::from_utf8_lossy(&list).lines().find_map(|line| {
        let mut words = line.split('#').next()?.split_whitespace();
        let first = words.next()?;
        let (number, of) = words.next()?.split_once('/')?;
        let is_it = of == network && (first == name || words.any(|other| other == name));
        number.parse().ok().filter(|_| is_it)
    })
}

/// What an address is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    /// One that this end has.
    Here,
    /// One that this end reaches.
    There,
}

/// The addresses of a host. Without a name it is any of this machine's.
fn addresses(host: &str) -> Result<Vec<IpAddr>, Parts> {
    let missing = || unknown(host, "no such host");
    if let Ok(ip) = host.parse() {
        return Ok(vec![ip]);
    }
    if host.is_empty() {
        return Err(missing());
    }
    let mut found = Vec::new();
    for at in (host, 0).to_socket_addrs().map_err(|_| missing())? {
        if !found.contains(&at.ip()) {
            found.push(at.ip());
        }
    }
    match found.is_empty() {
        true => Err(missing()),
        false => Ok(found),
    }
}

/// The addresses that `host:port` stands for, best first.
fn resolve(network: &str, address: &str, whose: For) -> Result<Vec<SocketAddr>, Parts> {
    let (host, service) = split_address(address).map_err(|why| invalid(address, why))?;
    let port = port(network, service)?;
    let mut ips = match (host, whose) {
        ("", For::Here) => vec![Ipv6Addr::UNSPECIFIED.into()],
        ("", For::There) => vec![Ipv4Addr::LOCALHOST.into()],
        _ => addresses(host)?,
    };
    match whose {
        For::Here => {
            ips.sort_by_key(|ip| !ip.is_ipv4());
            ips.truncate(1);
        }
        For::There => {
            for ip in ips.iter_mut().filter(|ip| ip.is_unspecified()) {
                *ip = Ipv4Addr::LOCALHOST.into();
            }
        }
    }
    Ok(ips
        .into_iter()
        .map(|ip| SocketAddr::new(ip, port))
        .collect())
}

/// A socket that is open, and the file that goes when it closes.
type Opened = (Wire, Option<PathBuf>);

#[cfg(unix)]
fn stream(socket: UnixStream) -> std::io::Result<Wire> {
    socket.set_nonblocking(true)?;
    Ok(Wire::Unix(socket))
}

fn tcp(socket: TcpStream) -> std::io::Result<Wire> {
    socket.set_nonblocking(true)?;
    // Go sends what is written at once.
    socket.set_nodelay(true)?;
    Ok(Wire::Tcp(socket))
}

/// Connects a stream, within so many nanoseconds when that is not 0.
pub(crate) fn dial(network: &str, address: &str, within: i64) -> Result<Wire, Refusal> {
    let doing = Doing {
        operation: "dial",
        address,
        network,
    };
    #[cfg(unix)]
    if network == "unix" {
        let connected = UnixStream::connect(address).and_then(stream);
        return connected.map_err(|error| doing.failed(address, "connect", &error));
    }
    if network != "tcp" {
        let why = format!("{} has no Unix sockets", std::env::consts::OS);
        return Err(doing.unresolved(vec!["Unsupported".into(), "dial".into(), why]));
    }
    let start = Instant::now();
    let mut last = None;
    let found = resolve(network, address, For::There);
    for at in found.map_err(|parts| doing.unresolved(parts))? {
        let connected = match within {
            0 => TcpStream::connect(at),
            _ => {
                let left = Duration::from_nanos(within.max(0).unsigned_abs());
                match left.checked_sub(start.elapsed()) {
                    Some(left) if !left.is_zero() => TcpStream::connect_timeout(&at, left),
                    _ => Err(ErrorKind::TimedOut.into()),
                }
            }
        };
        match connected.and_then(tcp) {
            Ok(wire) => return Ok(wire),
            // Go answers why the first could not be reached.
            Err(error) if last.is_none() => {
                last = Some(doing.failed(&at.to_string(), "connect", &error));
            }
            Err(_) => {}
        }
    }
    Err(last.unwrap_or_else(|| doing.unresolved(unknown(address, "no such host"))))
}

/// A datagram socket that sends to one address and receives from it.
fn dial_datagrams(network: &str, address: &str) -> Result<Opened, Parts> {
    let doing = Doing {
        operation: "dial",
        address,
        network,
    };
    #[cfg(unix)]
    if network == "unixgram" {
        let connected = UnixDatagram::unbound().and_then(|socket| {
            socket.connect(address)?;
            socket.set_nonblocking(true)?;
            Ok((Wire::Datagrams(socket), None))
        });
        return connected.map_err(|error| doing.failed(address, "connect", &error).parts);
    }
    let mut last = unknown(address, "no such host");
    for at in resolve(network, address, For::There)? {
        let any: IpAddr = match at {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        let connected = UdpSocket::bind((any, 0)).and_then(|socket| {
            socket.connect(at)?;
            socket.set_nonblocking(true)?;
            Ok((Wire::Udp(socket), None))
        });
        match connected {
            Ok(opened) => return Ok(opened),
            Err(error) => last = doing.failed(&at.to_string(), "connect", &error).parts,
        }
    }
    Err(last)
}

fn bind_datagrams(network: &str, address: &str) -> Result<Opened, Parts> {
    let doing = Doing {
        operation: "bind",
        address,
        network,
    };
    #[cfg(unix)]
    if network == "unixgram" {
        let bound = UnixDatagram::bind(address).and_then(|socket| {
            socket.set_nonblocking(true)?;
            Ok((Wire::Datagrams(socket), Some(PathBuf::from(address))))
        });
        return bound.map_err(|error| doing.failed(address, "bind", &error).parts);
    }
    let at = resolve(network, address, For::Here)?[0];
    let bound = UdpSocket::bind(at).and_then(|socket| {
        socket.set_nonblocking(true)?;
        Ok((Wire::Udp(socket), None))
    });
    bound.map_err(|error| doing.failed(&at.to_string(), "bind", &error).parts)
}

enum Socket {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(UnixListener),
}

/// `http/host`'s `TcpListener`: a door, and what TLS those who come through it
/// speak. Two may share a door.
pub(crate) struct Listener {
    pub(crate) door: Shared<Door>,
    pub(crate) tls: Option<Shared<TlsConfig>>,
}

/// A socket that listens.
pub(crate) struct Door {
    /// `None` once it is closed.
    socket: Mutex<Option<Socket>>,
    pub(crate) address: Address,
    /// When an accept fails, or 0.
    until: AtomicI64,
    file: Option<PathBuf>,
}

impl Opaque for Listener {
    fn type_name(&self) -> &str {
        "http/host.TcpListener"
    }
}

impl Door {
    pub(crate) fn open(network: &str, address: &str) -> Result<Door, Refusal> {
        let doing = Doing {
            operation: "listen",
            address,
            network,
        };
        let over = |socket, address, file| Door {
            socket: Mutex::new(Some(socket)),
            address,
            until: AtomicI64::new(0),
            file,
        };
        #[cfg(unix)]
        if network == "unix" {
            let opened = UnixListener::bind(address).and_then(|socket| {
                socket.set_nonblocking(true)?;
                let file = Some(PathBuf::from(address));
                Ok(over(
                    Socket::Unix(socket),
                    Address::Unix(address.into()),
                    file,
                ))
            });
            return opened.map_err(|error| doing.failed(address, "bind", &error));
        }
        let found = resolve(network, address, For::Here);
        let mut at = found.map_err(|parts| doing.unresolved(parts))?[0];
        // Go shows no address where none was given.
        let shown = match address.strip_prefix(':') {
            Some(_) => format!(":{}", at.port()),
            None => at.to_string(),
        };
        if at.ip().is_unspecified() {
            // Go listens for both families.
            at.set_ip(Ipv6Addr::UNSPECIFIED.into());
        }
        let opened = TcpListener::bind(at).and_then(|socket| {
            socket.set_nonblocking(true)?;
            let address = Address::Inet(socket.local_addr()?);
            Ok(over(Socket::Tcp(socket), address, None))
        });
        opened.map_err(|error| doing.failed(&shown, "bind", &error))
    }

    /// The next connection. It fails with `WouldBlock` when none has come,
    /// and with `NotConnected` once this is closed.
    pub(crate) fn accept(&self) -> std::io::Result<Wire> {
        match &*locked(&self.socket) {
            None => Err(ErrorKind::NotConnected.into()),
            Some(Socket::Tcp(socket)) => tcp(socket.accept()?.0),
            #[cfg(unix)]
            Some(Socket::Unix(socket)) => stream(socket.accept()?.0),
        }
    }

    pub(crate) fn close(&self) {
        let socket = locked(&self.socket).take();
        if let (Some(_), Some(file)) = (socket, &self.file) {
            // It may be gone.
            let _ = std::fs::remove_file(file);
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.close();
    }
}

/// Opens something on a thread of its own, and answers what it is.
fn open<T: Send + 'static, A: Answer>(
    cx: &mut dyn Context,
    work: impl FnOnce() -> Result<T, Parts> + Send + 'static,
    then: impl Fn(T) -> A + Send + 'static,
) -> Result<Reply, Halt> {
    let away = Away::start(work)?;
    watch(cx, move |_| {
        let opened = away.came()?;
        Ok(opened.map(|opened| Tried(opened.map(&then)).answer()))
    })
}

fn held((wire, file): Opened) -> Shared<Conn> {
    Conn::over(Line::new(wire, file))
}

/// `net_accept`: the next connection, and its handshake when the listener has
/// TLS. One whose handshake fails is closed, and the next one is waited for.
struct Accepts {
    listener: Shared<Listener>,
    shaking: Option<Shaking>,
}

impl Operation for Accepts {
    fn go(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Value>, Halt> {
        let done = |accepted: Result<Shared<Conn>, Parts>| Ok(Turn::Done(Tried(accepted).answer()));
        let door = &self.listener.door;
        loop {
            if let Some(shaking) = &mut self.shaking {
                match shaking.go(cx, answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(Ok(line)) => return done(Ok(Conn::over(line))),
                    Turn::Done(Err(_)) => shaking.under().close(),
                }
                self.shaking = None;
                continue;
            }
            let until = door.until.load(Ordering::Relaxed);
            match (door.accept(), &self.listener.tls) {
                (Ok(wire), None) => return done(Ok(Conn::of(wire))),
                (Ok(wire), Some(config)) => {
                    let protocols = config.protocols();
                    let shaking = Shaking::server(Line::new(wire, None), config, protocols)?;
                    self.shaking = Some(shaking);
                }
                (Err(error), _) => match error.kind() {
                    ErrorKind::WouldBlock if until == 0 || wall_clock() < until => {
                        return Ok(Turn::Wait(later()));
                    }
                    ErrorKind::WouldBlock => {
                        return done(Err(vec!["Timeout".to_owned(), door.address.text()]));
                    }
                    // One that went before it was accepted.
                    ErrorKind::ConnectionAborted | ErrorKind::Interrupted => {}
                    _ => {
                        // Go's listener closes at an error of an accept.
                        door.close();
                        return done(Err(vec!["Closed".to_owned()]));
                    }
                },
            }
        }
    }
}

/// `tls_dial`: a connection, and then its handshake, within one time.
struct Dials {
    address: String,
    config: Shared<TlsConfig>,
    /// When it fails, or 0.
    until: i64,
    away: Away<Result<Wire, Refusal>>,
    shaking: Option<Shaking>,
}

impl Operation for Dials {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let done = |dialed: Result<Shared<Conn>, Parts>| Ok(Turn::Done(Tried(dialed).answer()));
        let shaking = match &mut self.shaking {
            Some(shaking) => shaking,
            None => match self.away.came()? {
                None => return Ok(Turn::Wait(later())),
                Some(Err(refusal)) => return done(Err(refusal.parts)),
                Some(Ok(wire)) => {
                    let line = Line::new(wire, None);
                    line.until(Way::Read, self.until);
                    line.until(Way::Write, self.until);
                    // Go takes what is before the last colon for the host.
                    let host = self.address.rsplit_once(':');
                    let host = host.map_or(&*self.address, |(host, _)| host);
                    let protocols = self.config.protocols();
                    let shaking = Shaking::client(line, &self.config, host, protocols)?;
                    self.shaking.insert(shaking)
                }
            },
        };
        match shaking.go(cx, answer)? {
            Turn::Wait(wants) => Ok(Turn::Wait(wants)),
            Turn::Done(Ok(line)) => {
                line.until(Way::Read, 0);
                line.until(Way::Write, 0);
                done(Ok(Conn::over(line)))
            }
            Turn::Done(Err(broke)) => {
                shaking.under().close();
                done(Err(broke.net_parts("dial", &self.address)))
            }
        }
    }
}

/// The longest datagram asked for, which no system sends more than.
const LONGEST: usize = 1 << 20;

/// A datagram and where it is from.
fn receive_from(wire: &Wire, into: &mut [u8]) -> std::io::Result<(usize, Address)> {
    match wire {
        Wire::Udp(socket) => {
            let (count, from) = socket.recv_from(into)?;
            Ok((count, Address::Inet(from)))
        }
        #[cfg(unix)]
        Wire::Datagrams(socket) => {
            let (count, from) = socket.recv_from(into)?;
            Ok((count, Address::unix(Ok(from))))
        }
        _ => Err(ErrorKind::Unsupported.into()),
    }
}

fn has_datagrams(line: &Line) -> bool {
    line.on(|wire| {
        Ok(match wire {
            Wire::Pipe(_) | Wire::Tcp(_) | Wire::Tls(_) => false,
            #[cfg(unix)]
            Wire::Unix(_) => false,
            _ => true,
        })
    })
    // One that is closed says so itself.
    .unwrap_or(true)
}

fn no_datagrams(operation: &str) -> Parts {
    let why = "the connection is not a datagram socket";
    vec!["Unsupported".into(), operation.into(), why.into()]
}

/// An address as `udp.Address` reads it.
fn address_parts(address: &Address) -> Parts {
    match address {
        Address::None | Address::Pipe => Vec::new(),
        Address::Inet(at) => {
            let ip = at.ip().to_canonical().to_string();
            vec!["Ip".into(), ip, at.port().to_string()]
        }
        Address::Unix(path) => vec!["Unix".into(), path.clone()],
    }
}

fn receive(cx: &mut dyn Context, line: Shared<Line>, max: i64) -> Result<Reply, Halt> {
    let failed = |parts: Parts| (Bytes::from(&[][..]), false, parts).answer();
    if !has_datagrams(&line) {
        return answer(failed(no_datagrams("receive")));
    }
    let max = usize::try_from(max.max(0)).unwrap_or(LONGEST).min(LONGEST);
    // One more octet says that it is longer.
    let mut octets = vec![0; max + 1];
    watch(cx, move |_| {
        let local = line.local.text();
        if line.is_late(Way::Read) {
            return Ok(Some(failed(vec!["Timeout".into(), local])));
        }
        Ok(Some(
            match line.on(|wire| receive_from(wire, &mut octets)) {
                Ok((count, from)) if count > max => {
                    failed(vec!["Truncated".into(), from.text(), max.to_string()])
                }
                Ok((count, from)) => {
                    let data = Bytes::from(&octets[..count]);
                    (data, true, address_parts(&from)).answer()
                }
                Err(error) => match error.kind() {
                    ErrorKind::WouldBlock | ErrorKind::Interrupted => return Ok(None),
                    _ => failed(parts("receive", &local, &error, || {
                        line.says("read", &error)
                    })),
                },
            },
        ))
    })
}

/// Where a datagram goes.
enum To {
    /// To the address the socket is connected to.
    Peer,
    Inet(SocketAddr),
    #[cfg(unix)]
    Unix(String),
}

fn send_to(wire: &Wire, octets: &[u8], to: &To) -> std::io::Result<()> {
    let sent = match (wire, to) {
        (Wire::Udp(socket), To::Peer) => socket.send(octets),
        (Wire::Udp(socket), To::Inet(at)) => {
            let at = match (socket.local_addr()?, at) {
                (SocketAddr::V6(_), SocketAddr::V4(at)) => {
                    SocketAddrV6::new(at.ip().to_ipv6_mapped(), at.port(), 0, 0).into()
                }
                _ => *at,
            };
            socket.send_to(octets, at)
        }
        #[cfg(unix)]
        (Wire::Datagrams(socket), To::Peer) => socket.send(octets),
        #[cfg(unix)]
        (Wire::Datagrams(socket), To::Unix(path)) => socket.send_to(octets, path),
        _ => return Err(ErrorKind::Unsupported.into()),
    };
    sent.map(drop)
}

fn send(
    cx: &mut dyn Context,
    line: Shared<Line>,
    octets: Vec<u8>,
    unix: bool,
    address: &str,
) -> Result<Reply, Halt> {
    let refused = |parts: Parts| answer(Tried::<(), _>(Err(parts)));
    if !has_datagrams(&line) {
        return refused(no_datagrams("send"));
    }
    let is_unix = matches!(line.local, Address::Unix(_));
    let to_peer = address.is_empty() && !unix;
    if !to_peer && unix != is_unix {
        let why = "a socket sends only to an address of its own family";
        return refused(invalid(address, why));
    }
    let shown = match to_peer {
        true => line.remote.text(),
        false => address.to_owned(),
    };
    if !to_peer && line.remote != Address::None {
        let text = line.says("write", &ErrorKind::NotConnected.into());
        let what = "use of WriteTo with pre-connected connection";
        let text = text.replace("use of closed network connection", what);
        return refused(vec!["Other".into(), "send".into(), shown, text]);
    }
    // Finding the address of a name waits, and that of a number does not.
    let given = address.to_owned();
    let is_v4 = matches!(line.local, Address::Inet(SocketAddr::V4(_)));
    let mut to = None;
    let away = Away::start(move || match (to_peer, unix) {
        (true, _) => Ok(To::Peer),
        #[cfg(unix)]
        (_, true) => Ok(To::Unix(given)),
        _ => {
            let found = resolve("udp", &given, For::There)?;
            let fits = found.iter().find(|at| at.is_ipv4() || !is_v4);
            let wrong = || invalid(&found[0].ip().to_string(), "non-IPv4 address");
            fits.copied().map(To::Inet).ok_or_else(wrong)
        }
    })?;
    watch(cx, move |_| {
        if to.is_none() {
            to = away.came()?;
        }
        let to = match &to {
            None => return Ok(None),
            Some(Ok(to)) => to,
            Some(Err(parts)) => return Ok(Some(Tried::<(), _>(Err(parts.clone())).answer())),
        };
        let sent = match line.is_late(Way::Write) {
            true => Err(ErrorKind::TimedOut.into()),
            false => line.on(|wire| send_to(wire, &octets, to)),
        };
        let sent = match sent {
            Ok(()) => Ok(()),
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::Interrupted => return Ok(None),
                _ => Err(parts("send", &shown, &error, || line.says("write", &error))),
            },
        };
        Ok(Some(Tried(sent).answer()))
    })
}

fn is_v6(line: &Line) -> bool {
    matches!(&line.local, Address::Inet(at) if at.ip().to_canonical().is_ipv6())
}

/// Reads the size of a socket's buffer, or sets it. `None` is a system that
/// this engine does neither on.
#[cfg(unix)]
fn buffer(wire: &Wire, name: &str, set: Option<u32>) -> std::io::Result<Option<u32>> {
    use rustix::net::sockopt;
    use std::os::fd::AsFd;

    let socket = match wire {
        Wire::Pipe(_) | Wire::Tls(_) => return Ok(None),
        Wire::Tcp(socket) => socket.as_fd(),
        Wire::Udp(socket) => socket.as_fd(),
        Wire::Unix(socket) => socket.as_fd(),
        Wire::Datagrams(socket) => socket.as_fd(),
    };
    let reads = name == "read_buffer";
    let Some(value) = set else {
        let size = match reads {
            true => sockopt::socket_recv_buffer_size(socket)?,
            false => sockopt::socket_send_buffer_size(socket)?,
        };
        return Ok(Some(u32::try_from(size).unwrap_or(u32::MAX)));
    };
    // Linux takes a size below 0 for the largest there is, and others refuse it,
    // as `rustix` does.
    let size = match cfg!(target_os = "linux") {
        true => value.min(i32::MAX as u32),
        false => value,
    };
    match reads {
        true => sockopt::set_socket_recv_buffer_size(socket, size as usize)?,
        false => sockopt::set_socket_send_buffer_size(socket, size as usize)?,
    }
    Ok(Some(value))
}

#[cfg(not(unix))]
fn buffer(_: &Wire, _: &str, _: Option<u32>) -> std::io::Result<Option<u32>> {
    Ok(None)
}

/// Reads an option of a socket, or sets it.
fn option(line: &Line, name: &str, set: Option<u32>) -> Result<Result<u32, Parts>, Halt> {
    let operation = match set {
        Some(_) => format!("set_{name}"),
        None => name.to_owned(),
    };
    let lacks = |why: String| Ok(Err(vec!["Unsupported".to_owned(), operation.clone(), why]));
    let is_buffer = match name {
        "read_buffer" | "write_buffer" => true,
        "broadcast" | "ttl" | "multicast_ttl" | "multicast_loopback" => false,
        _ => return Err(crate::fault(format!("net: no socket option {name}"))),
    };
    let missing = || Err(Halt::unsupported(format!("the socket option {name}")));
    match &line.local {
        Address::Pipe => return lacks("the connection is not a socket".into()),
        _ if is_buffer => {}
        Address::Unix(_) => return lacks(format!("a Unix socket has no {name} option")),
        _ if is_v6(line) && name != "broadcast" => return missing(),
        _ => {}
    }
    let got = line.socket(|wire| {
        if is_buffer {
            return buffer(wire, name, set);
        }
        let on = set.map(|value| value != 0);
        let read = |value: bool| u32::from(value);
        Ok(Some(match (wire, name) {
            (Wire::Tcp(socket), "ttl") => match set {
                Some(value) => socket.set_ttl(value).map(|()| value)?,
                None => socket.ttl()?,
            },
            (Wire::Udp(socket), "ttl") => match set {
                Some(value) => socket.set_ttl(value).map(|()| value)?,
                None => socket.ttl()?,
            },
            (Wire::Udp(socket), "multicast_ttl") => match set {
                Some(value) => socket.set_multicast_ttl_v4(value).map(|()| value)?,
                None => socket.multicast_ttl_v4()?,
            },
            (Wire::Udp(socket), "multicast_loopback") => match on {
                Some(on) => socket.set_multicast_loop_v4(on).map(|()| read(on))?,
                None => read(socket.multicast_loop_v4()?),
            },
            (Wire::Udp(socket), "broadcast") => match on {
                Some(on) => socket.set_broadcast(on).map(|()| read(on))?,
                None => read(socket.broadcast()?),
            },
            _ => return Ok(None),
        }))
    });
    match got {
        Ok(Some(value)) => Ok(Ok(value)),
        Ok(None) => missing(),
        Err(error) => {
            // A dialed Unix socket is bound to no address of its own.
            let address = match line.local.text() {
                own if own.is_empty() => line.remote.text(),
                own => own,
            };
            Ok(Err(parts(&operation, &address, &error, || words(&error))))
        }
    }
}

/// Joins a multicast group, or leaves it.
fn group(line: &Line, join: bool, group: &str, interface: &str) -> Result<Result<(), Parts>, Halt> {
    let operation = if join { "join_group" } else { "leave_group" };
    let Some(ip) = group.parse().ok().filter(IpAddr::is_multicast) else {
        return Ok(Err(invalid(group, "not a multicast address")));
    };
    let lacks = |why: &str| {
        Ok(Err(vec![
            "Unsupported".into(),
            operation.into(),
            why.into(),
        ]))
    };
    match &line.local {
        Address::Pipe => return lacks("the connection is not a socket"),
        Address::Unix(_) => return lacks("a Unix socket has no multicast"),
        _ if !interface.is_empty() => return Err(Halt::unsupported(NO_INTERFACE)),
        _ => {}
    }
    let done = line.on(|wire| match (wire, ip, join) {
        (Wire::Udp(s), IpAddr::V4(ip), true) => s.join_multicast_v4(&ip, &Ipv4Addr::UNSPECIFIED),
        (Wire::Udp(s), IpAddr::V4(ip), false) => s.leave_multicast_v4(&ip, &Ipv4Addr::UNSPECIFIED),
        (Wire::Udp(s), IpAddr::V6(ip), true) => s.join_multicast_v6(&ip, 0),
        (Wire::Udp(s), IpAddr::V6(ip), false) => s.leave_multicast_v6(&ip, 0),
        _ => Err(ErrorKind::Unsupported.into()),
    });
    Ok(done.map_err(|error| parts(operation, group, &error, || words(&error))))
}

const NO_INTERFACE: &str = "the network interface of a multicast socket";

/// The sockets a service manager starts a program with, which are none unless
/// it says otherwise (`inheritedSockets` in netconn.go).
fn inherited() -> Result<Reply, Halt> {
    let variable = |name| std::env::var(name).unwrap_or_default();
    let wrong = |why: String| {
        let parts = ["Other", "inherit", "LISTEN_FDS", &why].map(str::to_owned);
        answer(Tried::<(), _>(Err(parts.to_vec())))
    };
    let none = || answer(Tried::<_, ()>(Ok(Vec::<()>::new())));
    let id = variable("LISTEN_PID");
    if id.is_empty() {
        return none();
    }
    let Ok(of) = id.parse::<u32>() else {
        return wrong(format!("LISTEN_PID is not a process id: {id}"));
    };
    if of != process_id() {
        return none();
    }
    let count = variable("LISTEN_FDS");
    match count.parse::<u32>() {
        Err(_) => wrong(format!("LISTEN_FDS is not a count: {count}")),
        Ok(0) => none(),
        Ok(_) => Err(Halt::unsupported("a socket the program was started with")),
    }
}

/// The answer of `net.lookup_…`.
fn look_up(kind: &str, name: &str) -> Result<Vec<String>, Parts> {
    match kind {
        "port" => Ok(vec![port("tcp", name)?.to_string()]),
        _ => {
            let found = addresses(name)?;
            Ok(found
                .iter()
                .map(|ip| ip.to_canonical().to_string())
                .collect())
        }
    }
}

fn number(a: &[Value], at: usize) -> Result<i64, Halt> {
    Ok(argument::<&Int>(a, at)?.saturated())
}

fn text(a: &[Value], at: usize) -> Result<String, Halt> {
    argument::<&str>(a, at).map(str::to_owned)
}

/// Whether the arguments from `at` ask for the probes of TCP that Go sends
/// unless it is told otherwise: on, an idle time, an interval and a count.
/// There is no other way for a program to tell that they are not sent.
fn usual_probes(a: &[Value], at: usize) -> Result<(), Halt> {
    let is_usual = argument::<bool>(a, at)?
        && number(a, at + 1)? == 0
        && number(a, at + 2)? == 0
        && number(a, at + 3)? == 0;
    match is_usual {
        true => Ok(()),
        false => Err(Halt::unsupported(PROBES)),
    }
}

/// Fails when an option that a socket would have to be told of is on.
fn off(a: &[Value], at: usize, name: &str) -> Result<(), Halt> {
    match argument(a, at)? {
        true => Err(Halt::unsupported(name)),
        false => Ok(()),
    }
}

const FROM: &str = "a connection from an address of the program's choice";
const PROBES: &str = "the keep-alive probes of a TCP socket";
const MULTIPATH: &str = "Multipath TCP";
const REUSE_ADDRESS: &str = "SO_REUSEADDR on a socket that does not listen";
const REUSE_PORT: &str = "SO_REUSEPORT";

fn listener(door: Door, tls: Option<Shared<TlsConfig>>) -> Shared<Listener> {
    let door = Shared::new(door);
    Shared::new(Listener { door, tls })
}

fn is_tcp(a: &[Value]) -> Result<bool, Halt> {
    let is_tcp = |wire: &Wire| Ok(matches!(wire, Wire::Tcp(_)));
    Ok(conn(a)?.line.socket(is_tcp).unwrap_or(false))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.dial_with" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            let within = number(a, 2)?;
            if !text(a, 3)?.is_empty() {
                return Err(Halt::unsupported(FROM));
            }
            // Which address of a name is tried when is not told apart.
            number(a, 4)?;
            if network == "tcp" {
                usual_probes(a, 5)?;
                off(a, 9, MULTIPATH)?;
            }
            // Without a local address there is none to reuse.
            open(
                cx,
                move || dial(&network, &address, within).map_err(|why| why.parts),
                Conn::of,
            )
        },
        "http/host.net_listen_with" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            if network == "tcp" {
                usual_probes(a, 2)?;
                off(a, 6, MULTIPATH)?;
            }
            // Every listener for TCP has SO_REUSEADDR.
            off(a, 8, REUSE_PORT)?;
            open(
                cx,
                move || Door::open(&network, &address).map_err(|why| why.parts),
                |door| listener(door, None),
            )
        },
        "http/host.tls_listen" => |cx, a| {
            let (address, tls) = (text(a, 0)?, Some(argument(a, 1)?));
            let work = move || Door::open("tcp", &address).map_err(|why| why.parts);
            open(cx, work, move |door| listener(door, tls.clone()))
        },
        "http/host.tls_wrap_listener" => |_, a| {
            let door = argument::<Shared<Listener>>(a, 0)?.door.clone();
            let tls = Some(argument(a, 1)?);
            answer(Shared::new(Listener { door, tls }))
        },
        "http/host.tls_dial" => |cx, a| {
            let (address, within) = (text(a, 0)?, number(a, 1)?);
            if number(a, 2)? != 0 {
                return Err(Halt::unsupported(PROBES));
            }
            if !text(a, 3)?.is_empty() {
                return Err(Halt::unsupported(FROM));
            }
            let to = address.clone();
            begin(
                cx,
                Dials {
                    address,
                    config: argument(a, 4)?,
                    until: match within {
                        ..=0 => 0,
                        within => wall_clock().saturating_add(within),
                    },
                    away: Away::start(move || dial("tcp", &to, within))?,
                    shaking: None,
                },
            )
        },
        "http/host.net_listener_address" => |_, a| {
            let listener: Shared<Listener> = argument(a, 0)?;
            answer(listener.door.address.text())
        },
        "http/host.net_listener_close" => |_, a| {
            argument::<Shared<Listener>>(a, 0)?.door.close();
            answer(())
        },
        "http/host.net_listener_deadline" => |_, a| {
            let listener: Shared<Listener> = argument(a, 0)?;
            let until = &listener.door.until;
            until.store(number(a, 1)?, Ordering::Relaxed);
            answer(())
        },
        "http/host.net_accept" => |cx, a| {
            let listener = argument(a, 0)?;
            let shaking = None;
            begin(cx, Accepts { listener, shaking })
        },
        "http/host.conn_no_delay" => |_, a| {
            let on = argument(a, 1)?;
            // One that is no TCP connection has no such option.
            let _ = conn(a)?.line.socket(|wire| match wire {
                Wire::Tcp(socket) => socket.set_nodelay(on),
                _ => Ok(()),
            });
            answer(())
        },
        "http/host.conn_linger" => |_, a| match is_tcp(a)? && number(a, 1)? >= 0 {
            true => Err(Halt::unsupported("how long a TCP socket lingers")),
            false => answer(()),
        },
        "http/host.conn_keep_alive" => |_, a| {
            if is_tcp(a)? {
                usual_probes(a, 1)?;
            }
            answer(())
        },
        "http/host.conn_multipath?" => |_, a| {
            conn(a)?;
            answer(false)
        },
        "http/host.inherited_listeners" | "http/host.inherited_sockets" => |_, _| inherited(),
        "http/host.socket_set" => |_, a| {
            // An option is a C int.
            let value = number(a, 2)?.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
            let set = option(&conn(a)?.line, argument(a, 1)?, Some(value as u32))?;
            answer(Tried(set.map(drop)))
        },
        "http/host.socket_get" => |_, a| {
            let got = option(&conn(a)?.line, argument(a, 1)?, None)?;
            answer(Tried(got.map(i64::from)))
        },
        "http/host.socket_group" => |_, a| {
            let (join, to, interface) = (argument(a, 1)?, argument(a, 2)?, argument(a, 3)?);
            answer(Tried(group(&conn(a)?.line, join, to, interface)?))
        },
        "http/host.socket_multicast_interface" => |_, _| Err(Halt::unsupported(NO_INTERFACE)),
        "http/host.udp_bind" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            off(a, 2, REUSE_ADDRESS)?;
            off(a, 3, REUSE_PORT)?;
            open(cx, move || bind_datagrams(&network, &address), held)
        },
        "http/host.udp_dial" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            open(cx, move || dial_datagrams(&network, &address), held)
        },
        "http/host.udp_receive" => |cx, a| receive(cx, conn(a)?.line.clone(), number(a, 1)?),
        "http/host.udp_send" => |cx, a| {
            let octets = argument::<&[u8]>(a, 1)?.to_vec();
            let (unix, address) = (argument(a, 2)?, argument(a, 3)?);
            send(cx, conn(a)?.line.clone(), octets, unix, address)
        },
        "http/host.udp_address" => |_, a| {
            let line = &conn(a)?.line;
            answer(address_parts(match argument(a, 1)? {
                true => &line.remote,
                false => &line.local,
            }))
        },
        "http/host.lookup" => |cx, a| {
            let (kind, name) = (text(a, 0)?, text(a, 1)?);
            match &*kind {
                "host" | "ip" | "port" => {}
                "address" | "cname" | "txt" | "ns" | "mx" | "srv" => {
                    return Err(Halt::unsupported(format!("a DNS lookup of kind {kind}")))
                }
                _ => return Err(crate::fault(format!("net: no lookup of kind {kind}"))),
            }
            open(cx, move || look_up(&kind, &name), |found| found)
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};
    use crate::value::Arg;

    fn numbers<const N: usize>(numbers: [i64; N]) -> [Value; N] {
        numbers.map(Answer::answer)
    }

    #[test]
    fn a_stream_over_tcp_carries_both_ways() {
        let mut cx = Caller::default();
        let [zero, ..] = numbers([0]);
        let (on, off) = (true.answer(), false.answer());
        let mut args = vec!["tcp".answer(), "127.0.0.1:0".answer(), on.clone()];
        args.extend([zero.clone(), zero.clone(), zero.clone()]);
        args.extend([off.clone(), on.clone(), off.clone()]);
        let listener = cx.must("http/host.net_listen_with", &args);
        let one = std::slice::from_ref(&listener);
        let address = cx.call("http/host.net_listener_address", one);
        let mut args = vec!["tcp".answer(), address.clone(), zero.clone()];
        args.extend(["".answer(), zero.clone(), on]);
        args.extend([zero.clone(), zero.clone(), zero, off.clone(), off]);
        let there = cx.must("http/host.dial_with", &args);
        let here = cx.must("http/host.net_accept", one);
        for (from, to) in [(&there, &here), (&here, &there)] {
            let writer = cx.call("http/host.conn_writer", std::slice::from_ref(from));
            cx.must("io.Writer.write_text", &[writer, "hi\n".answer()]);
            let reader = cx.call("http/host.conn_reader", std::slice::from_ref(to));
            let line = cx.must("io.Reader.read_line", &[reader]);
            assert_eq!(shown(&line), shown(&Some("hi").answer()));
        }
        let remote = cx.call("http/host.conn_remote", &[there]);
        assert_eq!(shown(&remote), shown(&address));
        cx.call("http/host.net_listener_close", one);
        assert!(shown(&cx.call("http/host.net_accept", one)).contains("Closed"));
    }

    #[test]
    fn a_datagram_says_where_it_is_from() {
        let mut cx = Caller::default();
        let args = ["udp".answer(), "127.0.0.1:0".answer()];
        let args = [&args[..], &[false.answer(), false.answer()]].concat();
        let [here, there] = [(); 2].map(|()| cx.must("http/host.udp_bind", &args));
        let [to, from] = [&here, &there].map(|conn| {
            let local = cx.call("http/host.conn_local", std::slice::from_ref(conn));
            <&str>::read(&local).expect("a String").to_owned()
        });
        let data = Bytes::from(&b"hello"[..]).answer();
        let send = [there, data, false.answer(), to.answer()];
        cx.must("http/host.udp_send", &send);
        let got = shown(&cx.call("http/host.udp_receive", &[here, 9i64.answer()]));
        let port = from.rsplit(':').next().expect("a port");
        assert!(got.contains("([104, 101, 108, 108, 111], true"), "{got}");
        assert!(got.contains(port), "{got}");
    }

    #[cfg(unix)]
    #[test]
    fn a_sockets_buffers_have_the_size_that_was_set() {
        let mut cx = Caller::default();
        let args = ["udp".answer(), "127.0.0.1:0".answer()];
        let args = [&args[..], &[false.answer(), false.answer()]].concat();
        let datagrams = cx.must("http/host.udp_bind", &args);
        let (stream, _other) = UnixStream::pair().unwrap();
        let stream = held((Wire::Unix(stream), None));
        for socket in [datagrams, stream.answer()] {
            for name in ["read_buffer", "write_buffer"] {
                let at = [socket.clone(), name.answer()];
                let set = |size: i64| [&at[..], &[size.answer()]].concat();
                let mut sizes = [20_000, 40_000].map(|size| {
                    cx.must("http/host.socket_set", &set(size));
                    let got = cx.must("http/host.socket_get", &at);
                    i64::read(&got).expect("an Int")
                });
                // Linux doubles a size for what it keeps beside the octets.
                if cfg!(target_os = "linux") {
                    sizes = sizes.map(|size| size / 2);
                }
                assert_eq!(sizes, [20_000, 40_000]);
                if cfg!(target_os = "macos") {
                    let refused = shown(&cx.call("http/host.socket_set", &set(-1)));
                    assert!(refused.contains(&format!("set_{name}")), "{refused}");
                    assert!(refused.contains("invalid argument"), "{refused}");
                }
            }
        }
    }
}
