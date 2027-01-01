//! `http/host`'s sockets, as `std::net` and `std::udp` open them: streams over
//! TCP and Unix sockets, their listeners, and datagrams.
//!
//! What waits for the operating system waits on a thread of its own: finding
//! a name's addresses and connecting. An accept, a receive and a send wait for
//! the `poller`. `tls` does the handshake of a connection that
//! is dialed or accepted with a configuration, before the program has it.
//!
//! `system` makes them and has their options. A module in WebAssembly has no
//! sockets, nor has an engine without the feature `net`. `resolver` asks DNS for
//! the records of a name. Windows says which servers there are in no file, so
//! there only the addresses of a name are looked up. Nothing here speaks
//! Multipath TCP. What asks for one of these is unsupported.

#[cfg(all(unix, feature = "net"))]
mod inherited;
#[cfg(all(unix, feature = "net"))]
mod resolver;
#[cfg_attr(
    any(target_family = "wasm", not(feature = "net")),
    path = "sockets/none.rs"
)]
mod system;

use std::io::{Error, ErrorKind};
use std::net::SocketAddrV6;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use std::task::{self, Poll, Waker};
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, repeat, Away, Operation, Outside, Turn, Waiting, Wants};
use crate::asked::Asked;
use crate::connection::{answer, conn, deadline, parts, wall_clock};
use crate::connection::{Address, Conn, Line, Way, Wire};
use crate::http::split_address;
#[cfg(unix)]
use crate::poller::UnixDatagram;
use crate::poller::{enter, watched, TcpListener, TcpStream, UdpSocket, UnixListener};
use crate::streams::locked;
use crate::system::words;
use crate::tls::{Shaking, TlsConfig};
use crate::trace::Trace;
use crate::value::{Answer, Tried};
use crate::{argument, Acting, Context, Reply};

/// The name and the fields of a `net.Error`.
pub(crate) type Parts = Vec<String>;

fn invalid(address: &str, why: &str) -> Parts {
    vec!["InvalidAddress".into(), address.into(), why.into()]
}

/// A name the resolver has nothing for.
fn unknown(name: &str, why: &str) -> Parts {
    unresolved(name, why, true)
}

/// A name that no server was asked for. `known` says that there is none such.
fn unresolved(name: &str, why: &str, known: bool) -> Parts {
    let [none, no] = ["", "false"].map(str::to_owned);
    vec![
        "Dns".into(),
        name.into(),
        why.into(),
        none,
        known.to_string(),
        no,
    ]
}

/// What is set of a socket before it has an address. A program says it too where
/// there are no sockets to set it of.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    /// Whether it may have an address that one lately had.
    reuse_address: bool,
    /// Whether another may have the same address and port.
    reuse_port: bool,
    /// Whether one of IPv6 has no part in IPv4.
    only_v6: bool,
}

impl Before {
    /// Of a socket that listens. On Windows two could share the address with
    /// `reuse_address`.
    fn listening(self) -> Before {
        Before {
            reuse_address: !cfg!(windows),
            ..self
        }
    }
}

/// How the system asks an idle TCP connection whether its other end is there:
/// two times in nanoseconds and how often it asks before it gives up. 0 is
/// the default, and a number below 0 what the system does. A program says it
/// too where there is no connection to ask on.
#[derive(Clone, Copy, Debug)]
struct Probes {
    on: bool,
    idle: i64,
    interval: i64,
    count: i64,
}

impl Probes {
    /// Those a connection has that asked for none.
    const USUAL: Probes = Probes {
        on: true,
        idle: 0,
        interval: 0,
        count: 0,
    };

    /// The four arguments from `at`.
    fn read(a: &[Value], at: usize) -> Result<Probes, Halt> {
        Ok(Probes {
            on: argument(a, at)?,
            idle: number(a, at + 1)?,
            interval: number(a, at + 2)?,
            count: number(a, at + 3)?,
        })
    }
}

/// How a stream is dialed.
pub(crate) struct Dialing {
    /// How long it may take, in nanoseconds, or 0.
    pub(crate) within: i64,
    /// The address of this machine's it is from, or none.
    from: String,
    before: Before,
    probes: Probes,
    trace: Trace,
}

impl Dialing {
    pub(crate) fn traced(within: i64, trace: Trace) -> Dialing {
        Dialing {
            trace,
            ..Dialing::within(within)
        }
    }

    pub(crate) fn within(within: i64) -> Dialing {
        Dialing {
            within,
            from: String::new(),
            before: Before::default(),
            probes: Probes::USUAL,
            trace: Trace::default(),
        }
    }
}

/// Why a socket is not opened.
pub(crate) struct Refusal {
    pub(crate) parts: Parts,
    /// All of it as one text.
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
        // A program asks to listen, and `bind` is the system's word.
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

/// Refuses on a system that has no sockets. What starts here has asked for
/// one, whether there are any or not.
fn exist(operation: &str, address: &str) -> Result<(), Refusal> {
    let asked = match operation {
        "dial" => Asked::Connect,
        _ => Asked::Listen,
    };
    asked.note();
    system::none_here().map_or(Ok(()), |why| {
        let text = why.to_owned();
        let parts = vec![
            "Other".into(),
            operation.into(),
            address.into(),
            text.clone(),
        ];
        Err(Refusal { parts, text })
    })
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
    /// The ones that are known without the system's list.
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

/// What a tracer is told of a lookup that is over.
fn looked_up(found: &Result<Vec<IpAddr>, Parts>) -> Vec<String> {
    // It was not done for another request too.
    let mut event = vec!["DnsDone".to_owned(), "false".to_owned()];
    match found {
        Ok(found) => {
            event.push(String::new());
            event.extend(found.iter().map(IpAddr::to_string));
        }
        Err(parts) => event.push(match &parts[..] {
            [_, name, why, ..] => format!("lookup {name}: {why}"),
            _ => String::new(),
        }),
    }
    event
}

/// The addresses that `host:port` stands for, best first.
fn resolve(network: &str, address: &str, whose: For) -> Result<Vec<SocketAddr>, Parts> {
    resolve_traced(network, address, whose, &Trace::default())
}

fn resolve_traced(
    network: &str,
    address: &str,
    whose: For,
    trace: &Trace,
) -> Result<Vec<SocketAddr>, Parts> {
    let (host, service) = split_address(address).map_err(|why| invalid(address, why))?;
    let port = port(network, service)?;
    let mut ips = match (host, whose) {
        ("", For::Here) => vec![Ipv6Addr::UNSPECIFIED.into()],
        ("", For::There) => vec![Ipv4Addr::LOCALHOST.into()],
        _ => {
            let is_looked_up = !host.is_empty() && host.parse::<IpAddr>().is_err();
            let trace = trace.clone().filter(is_looked_up);
            trace.event(&["DnsStart", host]);
            let found = addresses(host);
            trace.with(|| vec![looked_up(&found)]);
            found?
        }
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

fn tcp(socket: TcpStream, probes: Probes) -> std::io::Result<Wire> {
    // What is written is sent at once.
    socket.set_nodelay(true)?;
    let wire = Wire::Tcp(socket);
    if probes.on {
        // It is one without them that has none.
        let _ = system::probe(&wire, probes);
    }
    Ok(wire)
}

/// Where a stream is dialed from. An address that stands for none is refused
/// by its own name.
fn dialed_from(network: &str, from: &str) -> Result<Option<SocketAddr>, Refusal> {
    if from.is_empty() || network != "tcp" {
        return Ok(None);
    }
    let doing = Doing {
        operation: "dial",
        address: from,
        network,
    };
    let found = resolve(network, from, For::Here);
    found
        .map(|found| found.first().copied())
        .map_err(|parts| doing.unresolved(parts))
}

/// Connects a stream.
pub(crate) fn dial(network: &str, address: &str, how: &Dialing) -> Result<Wire, Refusal> {
    exist("dial", address)?;
    let from = dialed_from(network, &how.from)?;
    let doing = Doing {
        operation: "dial",
        address,
        network,
    };
    if network == "unix" {
        let from = Some(&*how.from).filter(|from| !from.is_empty());
        how.trace.event(&["ConnectStart", network, address]);
        let reached = system::reach_unix(address, from, how.before)
            .map(Wire::Unix)
            .map_err(|(call, error)| doing.failed(address, call, &error));
        let why = reached.as_ref().err().map_or("", |refusal| &refusal.text);
        how.trace.event(&["ConnectDone", network, address, why]);
        return reached;
    }
    let start = Instant::now();
    let mut last = None;
    let found = resolve_traced(network, address, For::There, &how.trace);
    let mut found = found.map_err(|parts| doing.unresolved(parts))?;
    if let Some(from) = from.filter(|from| !from.ip().is_unspecified()) {
        let is_v4 = |at: &SocketAddr| at.ip().to_canonical().is_ipv4();
        found.retain(|at| is_v4(at) == is_v4(&from));
        if found.is_empty() {
            let why = "no suitable address found";
            return Err(doing.unresolved(invalid(&from.to_string(), why)));
        }
    }
    for at in found {
        let left = Duration::from_nanos(how.within.max(0).unsigned_abs());
        let left = left.checked_sub(start.elapsed()).unwrap_or_default();
        let there = at.to_string();
        how.trace.event(&["ConnectStart", network, &there]);
        let connected = match how.within {
            0 => system::reach(at, from, how.before, None),
            _ if left.is_zero() => Err(("connect", ErrorKind::TimedOut.into())),
            _ => system::reach(at, from, how.before, Some(left)),
        };
        let connected = connected.and_then(|socket| {
            let socket = watched(socket, TcpStream::from_std);
            let wire = socket.and_then(|socket| tcp(socket, how.probes));
            wire.map_err(|error| ("connect", error))
        });
        let connected = connected.map_err(|(call, error)| {
            let at = match from {
                Some(from) => format!("{from}->{there}"),
                None => there.clone(),
            };
            doing.failed(&at, call, &error)
        });
        let why = connected.as_ref().err().map_or("", |refusal| &refusal.text);
        how.trace.event(&["ConnectDone", network, &there, why]);
        match connected {
            Ok(wire) => return Ok(wire),
            // The answer says why the first could not be reached.
            Err(refusal) => last = last.or(Some(refusal)),
        }
    }
    Err(last.unwrap_or_else(|| doing.unresolved(unknown(address, "no such host"))))
}

/// A datagram socket that sends to one address and receives from it.
fn dial_datagrams(network: &str, address: &str) -> Result<Opened, Parts> {
    exist("dial", address).map_err(|why| why.parts)?;
    let doing = Doing {
        operation: "dial",
        address,
        network,
    };
    #[cfg(unix)]
    if network == "unixgram" {
        let connected = std::os::unix::net::UnixDatagram::unbound().and_then(|socket| {
            socket.connect(address)?;
            let socket = watched(socket, UnixDatagram::from_std)?;
            Ok((Wire::Datagrams(socket), None))
        });
        return connected.map_err(|error| doing.failed(address, "connect", &error).parts);
    }
    #[cfg(windows)]
    if network == "unixgram" {
        return Err(lacks("dial", NO_UNIX_DATAGRAMS));
    }
    let mut last = unknown(address, "no such host");
    for at in resolve(network, address, For::There)? {
        let any: IpAddr = match at {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        let connected = system::datagrams((any, 0).into(), Before::default());
        let connected = connected.and_then(|socket| {
            let done = socket
                .connect(at)
                .and_then(|()| watched(socket, UdpSocket::from_std));
            Ok((Wire::Udp(done.map_err(|error| ("connect", error))?), None))
        });
        match connected {
            Ok(opened) => return Ok(opened),
            Err((call, error)) => last = doing.failed(&at.to_string(), call, &error).parts,
        }
    }
    Err(last)
}

fn bind_datagrams(network: &str, address: &str, before: Before) -> Result<Opened, Parts> {
    exist("bind", address).map_err(|why| why.parts)?;
    let doing = Doing {
        operation: "bind",
        address,
        network,
    };
    #[cfg(unix)]
    if network == "unixgram" {
        let bound = system::datagrams_unix(address, before).and_then(|socket| {
            let done = watched(socket, UnixDatagram::from_std);
            let socket = done.map_err(|error| ("bind", error))?;
            Ok((Wire::Datagrams(socket), Some(PathBuf::from(address))))
        });
        return bound.map_err(|(call, error)| doing.failed(address, call, &error).parts);
    }
    #[cfg(windows)]
    if network == "unixgram" {
        return Err(lacks("bind", NO_UNIX_DATAGRAMS));
    }
    let at = resolve(network, address, For::Here)?[0];
    let before = Before {
        // One at an address of IPv6 is of IPv6 alone, and one at any address
        // of both.
        only_v6: !address.starts_with(':'),
        ..before
    };
    let bound = system::datagrams(at, before).and_then(|socket| {
        let done = watched(socket, UdpSocket::from_std);
        Ok((Wire::Udp(done.map_err(|error| ("bind", error))?), None))
    });
    bound.map_err(|(call, error)| doing.failed(&at.to_string(), call, &error).parts)
}

enum Socket {
    Tcp(TcpListener),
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
    /// Who waits for a connection.
    waiting: Shared<Waiting>,
    file: Option<PathBuf>,
    /// Those of the connections it accepts.
    probes: Probes,
}

impl Opaque for Listener {
    fn type_name(&self) -> &str {
        "http/host.TcpListener"
    }
}

impl Door {
    pub(crate) fn open(network: &str, address: &str) -> Result<Door, Refusal> {
        Door::with(network, address, Before::default(), Probes::USUAL)
    }

    fn over(socket: Socket, address: Address, file: Option<PathBuf>, probes: Probes) -> Door {
        Door {
            socket: Mutex::new(Some(socket)),
            address,
            until: AtomicI64::new(0),
            waiting: Shared::default(),
            file,
            probes,
        }
    }

    fn with(network: &str, address: &str, before: Before, probes: Probes) -> Result<Door, Refusal> {
        exist("listen", address)?;
        let doing = Doing {
            operation: "listen",
            address,
            network,
        };
        let over = |socket, address, file| Door::over(socket, address, file, probes);
        if network == "unix" {
            let opened = system::listen_unix(address, before).map(|socket| {
                let file = Some(PathBuf::from(address));
                over(Socket::Unix(socket), Address::Unix(address.into()), file)
            });
            return opened.map_err(|(call, error)| doing.failed(address, call, &error));
        }
        let found = resolve(network, address, For::Here);
        let mut at = found.map_err(|parts| doing.unresolved(parts))?[0];
        // No address is shown where none was given.
        let shown = match address.strip_prefix(':') {
            Some(_) => format!(":{}", at.port()),
            None => at.to_string(),
        };
        if at.ip().is_unspecified() {
            // It listens for both families.
            at.set_ip(Ipv6Addr::UNSPECIFIED.into());
        }
        let opened = system::listen(at, before).and_then(|socket| {
            let done = socket.local_addr().and_then(|at| {
                let socket = watched(socket, TcpListener::from_std)?;
                Ok(over(Socket::Tcp(socket), Address::Inet(at), None))
            });
            done.map_err(|error| ("bind", error))
        });
        opened.map_err(|(call, error)| doing.failed(&shown, call, &error))
    }

    /// The next connection. It fails with `WouldBlock` when none has come,
    /// and with `NotConnected` once this is closed.
    pub(crate) fn accept(&self) -> std::io::Result<Wire> {
        let waker = Waker::from(self.waiting.clone());
        let mut cx = task::Context::from_waker(&waker);
        let _poller = enter()?;
        let accepted = match &*locked(&self.socket) {
            None => return Err(ErrorKind::NotConnected.into()),
            Some(Socket::Tcp(socket)) => socket
                .poll_accept(&mut cx)
                .map_ok(|(socket, _)| tcp(socket, self.probes)),
            Some(Socket::Unix(socket)) => socket
                .poll_accept(&mut cx)
                .map_ok(|(socket, _)| Ok(Wire::Unix(socket))),
        };
        match accepted {
            Poll::Ready(accepted) => accepted?,
            Poll::Pending => Err(ErrorKind::WouldBlock.into()),
        }
    }

    /// Lists a task that is to accept after this, and waits when nothing has
    /// come then: for a connection, for the time an accept fails at, or for
    /// the end of this.
    fn wait(&self, waker: &Waker) -> Outside {
        let wait = self.list(waker);
        wait.by(deadline(self.until.load(Ordering::Acquire)))
    }

    /// The same for one that no accept's time matters to.
    pub(crate) fn list(&self, waker: &Waker) -> Outside {
        self.waiting.list(waker)
    }

    /// Sets when an accept fails, or takes that away with 0.
    fn until(&self, at: i64) {
        self.until.store(at, Ordering::Release);
        self.waiting.wake_all();
    }

    pub(crate) fn close(&self) {
        let socket = locked(&self.socket).take();
        self.waiting.wake_all();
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
    repeat(cx, move |cx| {
        Ok(match away.turn(cx)? {
            Turn::Done(opened) => Turn::Done(Tried(opened.map(&then)).answer()),
            Turn::Wait(wants) => Turn::Wait(wants),
        })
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
                let waker = cx.waker();
                match shaking.go(cx, &waker, answer.take())? {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(Ok(line)) => return done(Ok(Conn::over(line))),
                    Turn::Done(Err(_)) => shaking.under().close(),
                }
                self.shaking = None;
                continue;
            }
            let wait = door.wait(&cx.waker());
            let until = door.until.load(Ordering::Acquire);
            match (door.accept(), &self.listener.tls) {
                (Ok(wire), None) => return done(Ok(Conn::of(wire))),
                (Ok(wire), Some(config)) => {
                    let protocols = config.protocols();
                    let shaking = Shaking::server(Line::new(wire, None), config, protocols)?;
                    self.shaking = Some(shaking);
                }
                (Err(error), _) => match error.kind() {
                    ErrorKind::WouldBlock if until == 0 || wall_clock() < until => {
                        return Ok(Turn::Wait(Wants::Outside(wait)));
                    }
                    ErrorKind::WouldBlock => {
                        return done(Err(vec!["Timeout".to_owned(), door.address.text()]));
                    }
                    // One that went before it was accepted.
                    ErrorKind::ConnectionAborted | ErrorKind::Interrupted => {}
                    _ => {
                        // An error of an accept closes the listener.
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
            None => match self.away.turn(cx)? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Err(refusal)) => return done(Err(refusal.parts)),
                Turn::Done(Ok(wire)) => {
                    let line = Line::new(wire, None);
                    line.until(Way::Read, self.until);
                    line.until(Way::Write, self.until);
                    // What is before the last colon is the host.
                    let host = self.address.rsplit_once(':');
                    let host = host.map_or(&*self.address, |(host, _)| host);
                    let protocols = self.config.protocols();
                    let shaking = Shaking::client(line, &self.config, host, protocols)?;
                    self.shaking.insert(shaking)
                }
            },
        };
        let waker = cx.waker();
        match shaking.go(cx, &waker, answer)? {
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
            let (count, from) = socket.try_recv_from(into)?;
            Ok((count, Address::Inet(from)))
        }
        #[cfg(unix)]
        Wire::Datagrams(socket) => {
            let (count, from) = socket.try_recv_from(into)?;
            Ok((count, Address::unix(from.as_pathname())))
        }
        _ => Err(ErrorKind::Unsupported.into()),
    }
}

/// Whether a datagram was longer than the room for it, which Windows says
/// without who sent it. Elsewhere the room is filled.
fn is_cut(error: &Error) -> bool {
    const WSAEMSGSIZE: i32 = 10040;
    cfg!(windows) && error.raw_os_error() == Some(WSAEMSGSIZE)
}

fn has_datagrams(line: &Line) -> bool {
    line.on(|wire| {
        let is_stream = matches!(
            wire,
            Wire::Pipe(_) | Wire::Tcp(_) | Wire::Tls(_) | Wire::Unix(_)
        );
        Ok(!is_stream)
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
    repeat(cx, move |cx| {
        let local = line.local.text();
        if line.is_late(Way::Read) {
            return Ok(Turn::Done(failed(vec!["Timeout".into(), local])));
        }
        Ok(Turn::Done(
            match line.on(|wire| receive_from(wire, &mut octets)) {
                Ok((count, from)) if count > max => {
                    failed(vec!["Truncated".into(), from.text(), max.to_string()])
                }
                Ok((count, from)) => {
                    let data = Bytes::from(&octets[..count]);
                    (data, true, address_parts(&from)).answer()
                }
                Err(error) if is_cut(&error) => {
                    failed(vec!["Truncated".into(), String::new(), max.to_string()])
                }
                Err(error) => match error.kind() {
                    ErrorKind::WouldBlock | ErrorKind::Interrupted => {
                        let wait = line.wait(Way::Read, &cx.waker());
                        return Ok(Turn::Wait(Wants::Outside(wait)));
                    }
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
        (Wire::Udp(socket), To::Peer) => socket.try_send(octets),
        (Wire::Udp(socket), To::Inet(at)) => {
            let at = match (socket.local_addr()?, at) {
                (SocketAddr::V6(_), SocketAddr::V4(at)) => {
                    SocketAddrV6::new(at.ip().to_ipv6_mapped(), at.port(), 0, 0).into()
                }
                _ => *at,
            };
            socket.try_send_to(octets, at)
        }
        #[cfg(unix)]
        (Wire::Datagrams(socket), To::Peer) => socket.try_send(octets),
        #[cfg(unix)]
        (Wire::Datagrams(socket), To::Unix(path)) => socket.try_send_to(octets, path),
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
    repeat(cx, move |cx| {
        let to = match &to {
            Some(to) => to,
            None => match away.turn(cx)? {
                Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                Turn::Done(Ok(found)) => &*to.insert(found),
                Turn::Done(Err(parts)) => {
                    return Ok(Turn::Done(Tried::<(), _>(Err(parts)).answer()))
                }
            },
        };
        let sent = match line.is_late(Way::Write) {
            true => Err(ErrorKind::TimedOut.into()),
            false => line.on(|wire| send_to(wire, &octets, to)),
        };
        let sent = match sent {
            Ok(()) => Ok(()),
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::Interrupted => {
                    let wait = line.wait(Way::Write, &cx.waker());
                    return Ok(Turn::Wait(Wants::Outside(wait)));
                }
                _ => Err(parts("send", &shown, &error, || line.says("write", &error))),
            },
        };
        Ok(Turn::Done(Tried(sent).answer()))
    })
}

/// Ends one half of a stream's socket.
pub(crate) fn shut(wire: &Wire, how: Shutdown) -> std::io::Result<()> {
    system::shut(wire, how)
}

fn is_v6(line: &Line) -> bool {
    matches!(&line.local, Address::Inet(at) if at.ip().to_canonical().is_ipv6())
}

/// What names a socket in an error of it. A dialed Unix socket is bound to no
/// address of its own.
fn socket_address(line: &Line) -> String {
    match line.local.text() {
        own if own.is_empty() => line.remote.text(),
        own => own,
    }
}

/// Something a socket does not have.
fn lacks(operation: &str, why: impl Into<String>) -> Parts {
    vec!["Unsupported".into(), operation.into(), why.into()]
}

#[cfg(windows)]
const NO_UNIX_DATAGRAMS: &str = "Windows has no Unix datagram sockets";

const NO_SOCKET: &str = "the connection is not a socket";

/// Reads an option of a socket, or sets it.
fn option(line: &Line, name: &str, set: Option<i32>) -> Result<Result<u32, Parts>, Halt> {
    let operation = match set {
        Some(_) => format!("set_{name}"),
        None => name.to_owned(),
    };
    let is_buffer = match name {
        "read_buffer" | "write_buffer" => true,
        "broadcast" | "ttl" | "multicast_ttl" | "multicast_loopback" => false,
        _ => return Err(crate::fault(format!("net: no socket option {name}"))),
    };
    Ok(match &line.local {
        Address::Pipe => Err(lacks(&operation, NO_SOCKET)),
        Address::Unix(_) if !is_buffer => {
            let why = format!("a Unix socket has no {name} option");
            Err(lacks(&operation, why))
        }
        _ => match line.socket(|wire| system::option(wire, name, is_v6(line), set)) {
            Ok(value) => value.ok_or_else(|| lacks(&operation, NO_SOCKET)),
            Err(error) => {
                let at = socket_address(line);
                Err(parts(&operation, &at, &error, || words(&error)))
            }
        },
    })
}

/// What an operation of a multicast socket is on: the interface with a name, or
/// the one the system picks.
fn interface(
    operation: &str,
    address: &str,
    name: &str,
    is_v6: bool,
) -> Result<Result<system::Interface, Parts>, Halt> {
    if name.is_empty() {
        return Ok(Ok(system::PICKED));
    }
    let failed = |why| vec!["Other".into(), operation.into(), address.into(), why];
    Ok(system::interface(name, is_v6)?.map_err(failed))
}

/// Joins a multicast group, or leaves it.
fn group(line: &Line, join: bool, group: &str, on: &str) -> Result<Result<(), Parts>, Halt> {
    let operation = if join { "join_group" } else { "leave_group" };
    let Some(ip) = group.parse().ok().filter(IpAddr::is_multicast) else {
        return Ok(Err(invalid(group, "not a multicast address")));
    };
    let on = match interface(operation, group, on, ip.is_ipv6())? {
        Ok(on) => on,
        Err(parts) => return Ok(Err(parts)),
    };
    Ok(match &line.local {
        Address::Pipe => Err(lacks(operation, NO_SOCKET)),
        Address::Unix(_) => Err(lacks(operation, "a Unix socket has no multicast")),
        _ => {
            let done = line.socket(|wire| system::group(wire, join, ip, &on));
            done.map_err(|error| parts(operation, group, &error, || words(&error)))
        }
    })
}

/// Has what a socket sends to a group go out of an interface.
fn multicast_interface(line: &Line, on: &str) -> Result<Result<(), Parts>, Halt> {
    const OPERATION: &str = "set_multicast_interface";
    if line.local == Address::Pipe {
        return Ok(Err(lacks(OPERATION, NO_SOCKET)));
    }
    let (at, is_v6) = (socket_address(line), is_v6(line));
    let on = match interface(OPERATION, &at, on, is_v6)? {
        Ok(on) => on,
        Err(parts) => return Ok(Err(parts)),
    };
    if let Address::Unix(_) = &line.local {
        return Ok(Err(lacks(OPERATION, "a Unix socket has no multicast")));
    }
    let done = line.socket(|wire| system::send_on(wire, is_v6, &on));
    Ok(done.map_err(|error| parts(OPERATION, &at, &error, || words(&error))))
}

/// The sockets a service manager started the program with, which Windows has no
/// way to do and an engine without sockets does not take.
#[cfg(all(unix, feature = "net"))]
fn inherited<K: inherited::Kind + Answer>(a: &[Value]) -> Result<Reply, Halt> {
    if let Err(why) = exist("inherit", "") {
        return answer(Tried::<(), _>(Err(why.parts)));
    }
    let found = inherited::all::<K>(argument(a, 0)?);
    let wrong = |why: String| ["Other", "inherit", "LISTEN_FDS", &why].map(str::to_owned);
    answer(Tried(found.map_err(|why| wrong(why).to_vec())))
}

// It is called as the one of Unix is, which makes what `K` says.
#[cfg(not(all(unix, feature = "net")))]
#[allow(clippy::extra_unused_type_parameters)]
fn inherited<K>(_: &[Value]) -> Result<Reply, Halt> {
    let none = exist("inherit", "").map(|()| Vec::<()>::new());
    answer(Tried(none.map_err(|why| why.parts)))
}

/// The answer of `net.lookup_…`.
fn look_up(kind: &str, name: &str) -> Result<Vec<String>, Parts> {
    Asked::Connect.note();
    match kind {
        "port" => Ok(vec![port("tcp", name)?.to_string()]),
        _ if system::none_here().is_some() && name.parse::<IpAddr>().is_err() => {
            let why = match cfg!(target_family = "wasm") {
                true => "a WebAssembly program has no name server to ask",
                false => "this build of the engine has no name server to ask",
            };
            Err(unresolved(name, why, false))
        }
        #[cfg(all(unix, feature = "net"))]
        "address" | "cname" | "txt" | "ns" | "mx" | "srv" => resolver::look_up(kind, name),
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

/// Only Linux has it, so that elsewhere it is asked for in vain.
fn no_multipath(a: &[Value], at: usize) -> Result<(), Halt> {
    match argument::<bool>(a, at)? && cfg!(target_os = "linux") {
        true => Err(Halt::unsupported("Multipath TCP")),
        false => Ok(()),
    }
}

/// The two arguments from `at`.
fn before(a: &[Value], at: usize) -> Result<Before, Halt> {
    let before = Before {
        reuse_address: argument(a, at)?,
        reuse_port: argument(a, at + 1)?,
        only_v6: false,
    };
    match before.reuse_port && cfg!(not(unix)) {
        true => Err(Halt::unsupported("SO_REUSEPORT on this operating system")),
        false => Ok(before),
    }
}

fn listener(door: Door, tls: Option<Shared<TlsConfig>>) -> Shared<Listener> {
    let door = Shared::new(door);
    Shared::new(Listener { door, tls })
}

/// Does something with a connection's socket when TCP carries it. There is
/// nobody to tell when it fails.
fn on_tcp(a: &[Value], act: impl FnOnce(&Wire) -> std::io::Result<()>) -> Result<Reply, Halt> {
    let _ = conn(a)?.line.socket(|wire| match wire {
        Wire::Tcp(_) => act(wire),
        _ => Ok(()),
    });
    answer(())
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.dial_with" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            // Which address of a name is tried when is not told apart.
            number(a, 4)?;
            if network == "tcp" {
                no_multipath(a, 9)?;
            }
            let how = Dialing {
                within: number(a, 2)?,
                from: text(a, 3)?,
                probes: Probes::read(a, 5)?,
                before: before(a, 10)?,
                trace: Trace::default(),
            };
            open(
                cx,
                move || dial(&network, &address, &how).map_err(|why| why.parts),
                Conn::of,
            )
        },
        "http/host.net_listen_with" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            if network == "tcp" {
                no_multipath(a, 6)?;
            }
            let (probes, before) = (Probes::read(a, 2)?, before(a, 7)?);
            open(
                cx,
                move || {
                    let opened = Door::with(&network, &address, before, probes);
                    opened.map_err(|why| why.parts)
                },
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
            let (address, within, idle) = (text(a, 0)?, number(a, 1)?, number(a, 2)?);
            let how = Dialing {
                from: text(a, 3)?,
                probes: Probes {
                    on: idle >= 0,
                    idle,
                    ..Probes::USUAL
                },
                ..Dialing::within(within)
            };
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
                    away: Away::start(move || dial("tcp", &to, &how))?,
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
            listener.door.until(number(a, 1)?);
            answer(())
        },
        "http/host.net_accept" => |cx, a| {
            let listener = argument(a, 0)?;
            let shaking = None;
            begin(cx, Accepts { listener, shaking })
        },
        "http/host.conn_no_delay" => |_, a| {
            let on = argument(a, 1)?;
            on_tcp(a, |wire| match wire {
                Wire::Tcp(socket) => socket.set_nodelay(on),
                _ => Ok(()),
            })
        },
        "http/host.conn_linger" => |_, a| {
            let seconds = number(a, 1)?;
            on_tcp(a, |wire| system::linger(wire, seconds))
        },
        "http/host.conn_keep_alive" => |_, a| {
            let probes = Probes::read(a, 1)?;
            on_tcp(a, |wire| system::probe(wire, probes))
        },
        "http/host.conn_multipath?" => |_, a| {
            conn(a)?;
            answer(false)
        },
        "http/host.inherited_listeners" => |_, a| inherited::<Shared<Listener>>(a),
        "http/host.inherited_sockets" => |_, a| inherited::<Shared<Conn>>(a),
        "http/host.socket_set" => |_, a| {
            // An option is a C int.
            let value = number(a, 2)?.clamp(i32::MIN.into(), i32::MAX.into()) as i32;
            let set = option(&conn(a)?.line, argument(a, 1)?, Some(value))?;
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
        "http/host.socket_multicast_interface" => |_, a| {
            let set = multicast_interface(&conn(a)?.line, argument(a, 1)?)?;
            answer(Tried(set))
        },
        "http/host.udp_bind" => |cx, a| {
            let (network, address) = (text(a, 0)?, text(a, 1)?);
            let before = before(a, 2)?;
            open(cx, move || bind_datagrams(&network, &address, before), held)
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
                "address" | "cname" | "txt" | "ns" | "mx" | "srv"
                    if cfg!(any(unix, target_family = "wasm")) => {}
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

    fn listens(cx: &mut Caller) -> Value {
        let [zero, ..] = numbers([0]);
        let (on, off) = (true.answer(), false.answer());
        let mut args = vec!["tcp".answer(), "127.0.0.1:0".answer(), on.clone()];
        args.extend([zero.clone(), zero.clone(), zero]);
        args.extend([off.clone(), on, off]);
        cx.must("http/host.net_listen_with", &args)
    }

    fn dials(cx: &mut Caller, address: &Value) -> Value {
        let [zero, ..] = numbers([0]);
        let (on, off) = (true.answer(), false.answer());
        let mut args = vec!["tcp".answer(), address.clone(), zero.clone()];
        args.extend(["".answer(), zero.clone(), on]);
        args.extend([zero.clone(), zero.clone(), zero]);
        args.extend([off.clone(), off.clone(), off]);
        cx.must("http/host.dial_with", &args)
    }

    /// Starts an operation that waits, so that `count` says 1. The first event
    /// of a new socket may wake one for nothing, and then it starts again.
    fn waits(cx: &mut Caller, key: &str, args: &[Value], count: impl Fn() -> usize) -> Reply {
        for _ in 0..100 {
            let reply = cx.begin(key, args);
            assert!(matches!(&reply, Reply::Ask(ask) if matches!(ask.wants(), Wants::Outside(_))));
            if count() == 1 {
                return reply;
            }
        }
        panic!("{key} is woken again and again");
    }

    /// Whoever waits for a socket is listed there until the wait is given up,
    /// as a canceled task's is, and what comes after it is there for the next.
    #[test]
    fn a_wait_that_is_given_up_leaves_the_socket() {
        let mut cx = Caller::default();
        let listener = listens(&mut cx);
        let one = std::slice::from_ref(&listener);
        let door = argument::<Shared<Listener>>(one, 0).unwrap().door.clone();
        let accepts = waits(&mut cx, "http/host.net_accept", one, || {
            door.waiting.count()
        });
        drop(accepts);
        assert_eq!(door.waiting.count(), 0);

        let address = cx.call("http/host.net_listener_address", one);
        let there = dials(&mut cx, &address);
        let here = [cx.must("http/host.net_accept", one)];
        assert_eq!(door.waiting.count(), 0);
        let line = conn(&here).unwrap().line.clone();
        let reader = [cx.call("http/host.conn_reader", &here)];
        let reads = waits(&mut cx, "io.Reader.read_line", &reader, || {
            line.waiting(Way::Read)
        });
        drop(reads);
        assert_eq!(line.waiting(Way::Read), 0);

        let writer = cx.call("http/host.conn_writer", &[there]);
        cx.must("io.Writer.write_text", &[writer, "hi\n".answer()]);
        let got = cx.must("io.Reader.read_line", &reader);
        assert_eq!(shown(&got), shown(&Some("hi").answer()));
        assert_eq!(line.waiting(Way::Read), 0);
    }

    /// Nothing comes in either of these, so only the close and the deadline can
    /// end the wait (`Caller::finish` fails when nothing does).
    #[test]
    fn a_wait_ends_with_its_socket_and_at_its_deadline() {
        let mut cx = Caller::default();
        let listener = listens(&mut cx);
        let one = std::slice::from_ref(&listener);
        let address = cx.call("http/host.net_listener_address", one);
        let there = dials(&mut cx, &address);
        let reader = [cx.call("http/host.conn_reader", std::slice::from_ref(&there))];
        let reads = cx.begin("io.Reader.read_line", &reader);
        let soon = wall_clock() + 50_000_000;
        let deadline = [there.clone(), 0_i64.answer(), soon.answer()];
        cx.call("http/host.conn_deadline", &deadline);
        let late = shown(&cx.finish(reads));
        assert!(late.contains("TimedOut"), "{late}");

        cx.must("http/host.net_accept", one);
        let accepts = cx.begin("http/host.net_accept", one);
        cx.call("http/host.net_listener_close", one);
        let closed = shown(&cx.finish(accepts));
        assert!(closed.contains("Closed"), "{closed}");
    }

    #[test]
    fn a_stream_over_tcp_carries_both_ways() {
        let mut cx = Caller::default();
        let listener = listens(&mut cx);
        let one = std::slice::from_ref(&listener);
        let address = cx.call("http/host.net_listener_address", one);
        let there = dials(&mut cx, &address);
        let here = cx.must("http/host.net_accept", one);
        for (from, to) in [(&there, &here), (&here, &there)] {
            let writer = cx.call("http/host.conn_writer", std::slice::from_ref(from));
            cx.must("io.Writer.write_text", &[writer, "hi\n".answer()]);
            let reader = cx.call("http/host.conn_reader", std::slice::from_ref(to));
            let line = cx.must("io.Reader.read_line", &[reader]);
            assert_eq!(shown(&line), shown(&Some("hi").answer()));
        }
        let remote = cx.call("http/host.conn_remote", std::slice::from_ref(&there));
        assert_eq!(shown(&remote), shown(&address));
        // The end of what the other sent stays, until this end is closed.
        let reader = [cx.call("http/host.conn_reader", std::slice::from_ref(&there))];
        cx.call("http/host.conn_close", &[here]);
        for _ in 0..2 {
            let line = cx.must("io.Reader.read_line", &reader);
            assert_eq!(shown(&line), shown(&None::<&str>.answer()));
        }
        cx.call("http/host.conn_close", &[there]);
        let closed = shown(&cx.call("io.Reader.read_line", &reader));
        assert_eq!(closed, "Err(Closed())");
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
        let (one, _other) = std::os::unix::net::UnixStream::pair().unwrap();
        let one = watched(one, crate::poller::UnixStream::from_std).unwrap();
        let stream = held((Wire::Unix(one), None));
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

    /// A bound socket for datagrams.
    fn datagrams(cx: &mut Caller, at: &str, reuse: bool) -> Value {
        let args = ["udp".answer(), at.answer(), reuse.answer(), reuse.answer()];
        cx.must("http/host.udp_bind", &args)
    }

    #[test]
    fn a_socket_has_the_options_of_its_family() {
        let mut cx = Caller::default();
        for at in ["127.0.0.1:0", "[::1]:0"] {
            let socket = datagrams(&mut cx, at, false);
            for (name, value) in [
                ("ttl", 9_i64),
                ("multicast_ttl", 3),
                ("multicast_loopback", 0),
            ] {
                let at = [socket.clone(), name.answer()];
                let set = [&at[..], &[value.answer()]].concat();
                cx.must("http/host.socket_set", &set);
                let got = cx.must("http/host.socket_get", &at);
                assert_eq!(i64::read(&got).unwrap(), value, "{name}");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_group_is_sent_to_on_the_interface_that_was_named() {
        let mut cx = Caller::default();
        let name = if cfg!(target_os = "macos") {
            "lo0"
        } else {
            "lo"
        };
        let socket = datagrams(&mut cx, "127.0.0.1:0", false);
        let on = |name: &str| [socket.clone(), name.answer()];
        cx.must("http/host.socket_multicast_interface", &on(name));
        cx.must("http/host.socket_multicast_interface", &on(""));
        let refused = shown(&cx.call("http/host.socket_multicast_interface", &on("none")));
        assert!(refused.contains("no such network interface"), "{refused}");
        let six = datagrams(&mut cx, "[::1]:0", false);
        let on = [six, name.answer()];
        cx.must("http/host.socket_multicast_interface", &on);
    }

    #[cfg(unix)]
    #[test]
    fn two_sockets_have_one_port_when_both_may() {
        let mut cx = Caller::default();
        let first = datagrams(&mut cx, "127.0.0.1:0", true);
        let at = cx.call("http/host.conn_local", std::slice::from_ref(&first));
        let _second = datagrams(&mut cx, <&str>::read(&at).unwrap(), true);
        let args = ["udp".answer(), at, false.answer(), false.answer()];
        let refused = shown(&cx.call("http/host.udp_bind", &args));
        assert!(refused.contains("AddressInUse"), "{refused}");
    }

    #[test]
    fn a_stream_is_dialed_from_an_address_that_was_chosen() {
        let door = Door::open("tcp", "127.0.0.1:0").unwrap_or_else(|why| panic!("{}", why.text));
        let from = |from: &str| Dialing {
            from: from.into(),
            probes: Probes {
                idle: 1,
                count: 2,
                ..Probes::USUAL
            },
            ..Dialing::within(1_000_000_000)
        };
        let to = door.address.text();
        let wire = dial("tcp", &to, &from("127.0.0.1:0"));
        let wire = wire.unwrap_or_else(|why| panic!("{}", why.text));
        let Wire::Tcp(socket) = &wire else {
            panic!("a stream over TCP");
        };
        assert!(socket.local_addr().unwrap().ip().is_loopback());
        system::linger(&wire, 3).unwrap();
        system::linger(&wire, -1).unwrap();
        let refused = dial("tcp", &to, &from("[::1]:0")).err().unwrap();
        assert_eq!(
            refused.parts,
            ["InvalidAddress", "[::1]:0", "no suitable address found"]
        );
    }
}
