//! `http/host`'s `Conn`: two ends in memory, a stream socket or a datagram
//! socket (internal/stdhttp/netconn.go, internal/websocket/pipe.go), or TLS
//! over another connection (`tls`).
//!
//! No read or write of a [`Line`] waits. One that cannot go on fails with
//! `WouldBlock`, and the operation that made it looks again later. A closed
//! line fails with `NotConnected`, which no operating system's error is
//! without a number.

use std::io::{Error, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream, UdpSocket};
#[cfg(unix)]
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use nomi_num::Int;
use nomi_rt::{Halt, Opaque, Shared};

use crate::io_error::{Did, IoError};
use crate::pool::Seat;
use crate::streams::{locked, Input, Reader};
use crate::tls::{Facts, Secure};
use crate::value::Answer;
use crate::writers::{Sink, Writer};
use crate::{argument, Acting, Reply};

/// How a stream over a connection names itself in its errors.
const CONNECTION: &str = "<connection>";

/// Where one end of a connection is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Address {
    /// Nowhere: the peer of a socket that is bound and not connected.
    None,
    Pipe,
    Inet(SocketAddr),
    /// A Unix socket's path, empty when it has none.
    Unix(String),
}

impl Address {
    /// As Go writes it: an IPv4 address that IPv6 carries is one of IPv4.
    pub(crate) fn text(&self) -> String {
        match self {
            Address::None => String::new(),
            Address::Pipe => "pipe".to_owned(),
            Address::Inet(at) => SocketAddr::new(at.ip().to_canonical(), at.port()).to_string(),
            Address::Unix(path) => path.clone(),
        }
    }

    #[cfg(unix)]
    pub(crate) fn unix(at: std::io::Result<std::os::unix::net::SocketAddr>) -> Address {
        let path = at.ok().and_then(|at| at.as_pathname().map(PathBuf::from));
        let path = path.map(|path| path.to_string_lossy().into_owned());
        Address::Unix(path.unwrap_or_default())
    }

    fn inet(at: std::io::Result<SocketAddr>) -> Address {
        at.map_or(Address::None, Address::Inet)
    }
}

/// What carries the bytes of a connection.
pub(crate) enum Wire {
    Pipe(End),
    Tcp(TcpStream),
    Udp(UdpSocket),
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(unix)]
    Datagrams(UnixDatagram),
    Tls(Box<Secure>),
}

/// The bytes on their way from one end of a pipe to the other.
#[derive(Default)]
struct Lane {
    octets: Vec<u8>,
    /// How many of them are read.
    at: usize,
    closed: bool,
    /// Whether a write that waits for its reader has it.
    taken: bool,
}

/// An end of a pipe in memory.
pub(crate) struct End {
    from: Shared<Mutex<Lane>>,
    to: Shared<Mutex<Lane>>,
    /// Whether what is written waits for its reader and its writer does not,
    /// as a socket's does. Without it a write is over when all of it is read.
    buffered: bool,
}

fn blocked<T>() -> std::io::Result<T> {
    Err(ErrorKind::WouldBlock.into())
}

fn closed<T>() -> std::io::Result<T> {
    Err(ErrorKind::NotConnected.into())
}

fn late<T>() -> std::io::Result<T> {
    Err(ErrorKind::TimedOut.into())
}

impl End {
    fn read(&self, into: &mut [u8], is_late: bool) -> std::io::Result<usize> {
        let mut lane = locked(&self.from);
        let left = lane.octets.len() - lane.at;
        if !self.buffered {
            if lane.closed {
                return Ok(0);
            }
            if is_late {
                return late();
            }
        }
        if left > 0 {
            let count = left.min(into.len());
            into[..count].copy_from_slice(&lane.octets[lane.at..lane.at + count]);
            lane.at += count;
            if lane.at == lane.octets.len() {
                lane.octets.clear();
                lane.at = 0;
            }
            return Ok(count);
        }
        match (lane.closed, is_late) {
            (true, _) => Ok(0),
            (_, true) => late(),
            _ => blocked(),
        }
    }

    /// Writes `octets`. `waits` is whether an earlier call put them there and
    /// they were not all read.
    fn write(&self, octets: &[u8], waits: &mut bool, is_late: bool) -> std::io::Result<usize> {
        let mut lane = locked(&self.to);
        if *waits && lane.octets.is_empty() {
            lane.taken = false;
            *waits = false;
            return Ok(octets.len());
        }
        if lane.closed {
            return closed();
        }
        if is_late {
            return late();
        }
        if self.buffered {
            lane.octets.extend_from_slice(octets);
            return Ok(octets.len());
        }
        if !lane.taken {
            lane.octets.extend_from_slice(octets);
            lane.taken = true;
            *waits = true;
        }
        blocked()
    }

    /// Takes back what nobody has read.
    fn withdraw(&self) {
        let mut lane = locked(&self.to);
        lane.octets.clear();
        lane.at = 0;
        lane.taken = false;
    }
}

/// Neither way goes on without one end. What a buffer holds can still be read.
impl Drop for End {
    fn drop(&mut self) {
        for lane in [&self.from, &self.to] {
            locked(lane).closed = true;
        }
    }
}

/// Two ends in memory.
fn pipe(buffered: bool) -> [Wire; 2] {
    let lanes: [Shared<Mutex<Lane>>; 2] = Default::default();
    [(0, 1), (1, 0)].map(|(from, to)| {
        Wire::Pipe(End {
            from: lanes[from].clone(),
            to: lanes[to].clone(),
            buffered,
        })
    })
}

impl Wire {
    fn read(&self, into: &mut [u8], is_late: bool) -> std::io::Result<usize> {
        // A datagram of nothing is no end.
        let whole = |count| match count {
            0 => blocked(),
            count => Ok(count),
        };
        match self {
            Wire::Pipe(end) => end.read(into, is_late),
            Wire::Tls(secure) => secure.read(into, is_late),
            _ if is_late => late(),
            Wire::Tcp(socket) => (&*socket).read(into),
            Wire::Udp(socket) => socket.recv(into).and_then(whole),
            #[cfg(unix)]
            Wire::Unix(socket) => (&*socket).read(into),
            #[cfg(unix)]
            Wire::Datagrams(socket) => socket.recv(into).and_then(whole),
        }
    }

    fn write(&self, octets: &[u8], waits: &mut bool, is_late: bool) -> std::io::Result<usize> {
        match self {
            Wire::Pipe(end) => end.write(octets, waits, is_late),
            Wire::Tls(secure) => secure.write(octets, waits, is_late),
            _ if is_late => late(),
            Wire::Tcp(socket) => (&*socket).write(octets),
            Wire::Udp(socket) => socket.send(octets),
            #[cfg(unix)]
            Wire::Unix(socket) => (&*socket).write(octets),
            #[cfg(unix)]
            Wire::Datagrams(socket) => socket.send(octets),
        }
    }

    pub(crate) fn shut(&self, how: Shutdown) {
        // There is nobody to tell.
        let _ = match self {
            Wire::Tcp(socket) => socket.shutdown(how),
            #[cfg(unix)]
            Wire::Unix(socket) => socket.shutdown(how),
            // The end of what TLS sends is its own to say, and it has none
            // for what it reads.
            Wire::Tls(secure) if how == Shutdown::Write => {
                secure.shut();
                Ok(())
            }
            Wire::Tls(secure) => secure.under().on(|wire| {
                wire.shut(how);
                Ok(())
            }),
            _ => Ok(()),
        };
    }

    /// Octets that both ends of TLS make out of its secrets.
    pub(crate) fn export(
        &self,
        label: &[u8],
        context: Option<&[u8]>,
        count: usize,
    ) -> std::io::Result<Vec<u8>> {
        match self {
            Wire::Tls(secure) => secure.export(label, context, count),
            _ => Err(ErrorKind::Unsupported.into()),
        }
    }

    fn ends(&self) -> (Address, Address) {
        match self {
            Wire::Pipe(_) => (Address::Pipe, Address::Pipe),
            Wire::Tcp(socket) => (
                Address::inet(socket.local_addr()),
                Address::inet(socket.peer_addr()),
            ),
            Wire::Udp(socket) => (
                Address::inet(socket.local_addr()),
                Address::inet(socket.peer_addr()),
            ),
            #[cfg(unix)]
            Wire::Unix(socket) => (
                Address::unix(socket.local_addr()),
                Address::unix(socket.peer_addr()),
            ),
            #[cfg(unix)]
            Wire::Datagrams(socket) => (
                Address::unix(socket.local_addr()),
                match socket.peer_addr() {
                    Err(_) => Address::None,
                    peer => Address::unix(peer),
                },
            ),
            Wire::Tls(secure) => {
                let under = secure.under();
                (under.local.clone(), under.remote.clone())
            }
        }
    }
}

/// The time deadlines are of, in nanoseconds since 1970. It is the clock's,
/// whatever time the program is told.
pub(crate) fn wall_clock() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        i64::try_from(since.as_nanos()).unwrap_or(i64::MAX)
    })
}

/// A connection as everything that reads or writes it shares it.
pub(crate) struct Line {
    /// `None` once it is closed.
    wire: Mutex<Option<Wire>>,
    /// What was read past the end of what came before, and comes first.
    ahead: Mutex<Vec<u8>>,
    /// The times that a read and a write fail after, or 0.
    until: [AtomicI64; 2],
    pub(crate) local: Address,
    pub(crate) remote: Address,
    /// The Unix socket's file that goes with it.
    file: Option<PathBuf>,
    /// What its handshake came to, when TLS carries it.
    pub(crate) tls: Option<Facts>,
    /// Its place among those a client may open.
    pub(crate) seat: OnceLock<Seat>,
}

/// Which way a deadline is of.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    Read,
    Write,
}

impl Line {
    pub(crate) fn new(wire: Wire, file: Option<PathBuf>) -> Shared<Line> {
        Line::with(wire, file, None)
    }

    pub(crate) fn secured(secure: Secure, facts: Facts) -> Shared<Line> {
        Line::with(Wire::Tls(Box::new(secure)), None, Some(facts))
    }

    fn with(wire: Wire, file: Option<PathBuf>, tls: Option<Facts>) -> Shared<Line> {
        let (local, remote) = wire.ends();
        Shared::new(Line {
            wire: Mutex::new(Some(wire)),
            ahead: Mutex::default(),
            until: Default::default(),
            local,
            remote,
            file,
            tls,
            seat: OnceLock::new(),
        })
    }

    /// Puts back what was read of it.
    pub(crate) fn unread(&self, octets: &[u8]) {
        locked(&self.ahead).splice(0..0, octets.iter().copied());
    }

    /// Does something with the wire, or fails when it is closed.
    pub(crate) fn on<T>(
        &self,
        act: impl FnOnce(&Wire) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        match &*locked(&self.wire) {
            Some(wire) => act(wire),
            None => closed(),
        }
    }

    /// Does something with the socket, which TLS may be over.
    pub(crate) fn socket<T>(
        &self,
        act: impl FnOnce(&Wire) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        self.on(|wire| match wire {
            Wire::Tls(secure) => secure.under().socket(act),
            wire => act(wire),
        })
    }

    /// When a read or a write fails, or 0.
    pub(crate) fn until_of(&self, way: Way) -> i64 {
        self.until[way as usize].load(Ordering::Relaxed)
    }

    pub(crate) fn is_late(&self, way: Way) -> bool {
        let at = self.until_of(way);
        at != 0 && wall_clock() >= at
    }

    /// Sets when a read or a write fails, or takes that away with 0.
    pub(crate) fn until(&self, way: Way, at: i64) {
        self.until[way as usize].store(at, Ordering::Relaxed);
    }

    pub(crate) fn read(&self, into: &mut [u8]) -> std::io::Result<usize> {
        let mut ahead = locked(&self.ahead);
        if !ahead.is_empty() {
            let count = ahead.len().min(into.len());
            into[..count].copy_from_slice(&ahead[..count]);
            ahead.drain(..count);
            return Ok(count);
        }
        self.on(|wire| wire.read(into, self.is_late(Way::Read)))
    }

    /// What Go says of an error of a read or a write (`way`).
    pub(crate) fn says(&self, way: &str, error: &Error) -> String {
        let network = match (&self.local, &self.remote) {
            (Address::Unix(_), _) | (_, Address::Unix(_)) => "unix",
            (Address::Pipe, _) => {
                return match error.kind() {
                    ErrorKind::NotConnected => "io: read/write on closed pipe".to_owned(),
                    _ => words(error),
                }
            }
            _ => "tcp",
        };
        let what = match (error.kind(), error.raw_os_error()) {
            (ErrorKind::NotConnected, None) => "use of closed network connection".to_owned(),
            (ErrorKind::TimedOut, None) => "i/o timeout".to_owned(),
            _ => format!("{way}: {}", words(error)),
        };
        let ends = format!("{}->{}", self.local.text(), self.remote.text());
        format!("{way} {network} {ends}: {what}")
    }

    pub(crate) fn close(&self) {
        let wire = locked(&self.wire).take();
        if let (Some(_), Some(file)) = (wire, &self.file) {
            // It may be gone.
            let _ = std::fs::remove_file(file);
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.close();
    }
}

/// A write of a line in progress.
pub(crate) struct Put {
    line: Shared<Line>,
    octets: Vec<u8>,
    at: usize,
    waits: bool,
}

impl Put {
    pub(crate) fn new(line: &Shared<Line>, octets: Vec<u8>) -> Put {
        Put {
            line: line.clone(),
            octets,
            at: 0,
            waits: false,
        }
    }

    /// Goes on with it, and answers how it ended, or `None` when it has not.
    pub(crate) fn go(&mut self) -> Option<std::io::Result<()>> {
        while self.at < self.octets.len() {
            let is_late = self.line.is_late(Way::Write);
            let rest = &self.octets[self.at..];
            let waits = &mut self.waits;
            match self.line.on(|wire| wire.write(rest, waits, is_late)) {
                Ok(count) => self.at += count,
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted => {}
                    ErrorKind::WouldBlock => return None,
                    _ => return Some(Err(error)),
                },
            }
        }
        Some(Ok(()))
    }
}

impl Drop for Put {
    fn drop(&mut self) {
        if self.waits {
            // A closed end has taken it back already.
            let _ = self.line.on(|wire| {
                if let Wire::Pipe(end) = wire {
                    end.withdraw();
                }
                Ok(())
            });
        }
    }
}

/// The reading side of a line, for a [`Reader`].
struct Incoming(Shared<Line>);

impl Read for Incoming {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(into)
    }
}

impl Input for Incoming {}

/// The writing side of a line, for a [`Writer`].
struct Outgoing {
    line: Shared<Line>,
    put: Option<Put>,
}

impl Sink for Outgoing {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        self.put = Some(Put::new(&self.line, octets.to_vec()));
        Ok(())
    }

    fn written(&mut self) -> Option<Did<()>> {
        let written = match &mut self.put {
            Some(put) => put.go()?,
            None => Ok(()),
        };
        self.put = None;
        Some(written.map_err(|error| IoError::of("write", CONNECTION, &error)))
    }

    /// The end of a writer is not the end of the connection.
    fn commit(&mut self) -> Did<()> {
        Ok(())
    }
}

/// A connection, which has one reader and one writer.
pub(crate) struct Conn {
    pub(crate) line: Shared<Line>,
    reader: Shared<Reader>,
    writer: Shared<Writer>,
}

impl Opaque for Conn {
    fn type_name(&self) -> &str {
        "http/host.Conn"
    }
}

impl Conn {
    pub(crate) fn over(line: Shared<Line>) -> Shared<Conn> {
        let outgoing = Outgoing {
            line: line.clone(),
            put: None,
        };
        Shared::new(Conn {
            reader: Reader::over(CONNECTION, Box::new(Incoming(line.clone()))),
            writer: Writer::over(Box::new(outgoing), false),
            line,
        })
    }

    pub(crate) fn of(wire: Wire) -> Shared<Conn> {
        Conn::over(Line::new(wire, None))
    }
}

/// The operating system's words for an error, as Go has them.
pub(crate) fn words(error: &Error) -> String {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `error` as the name and the fields of a `net.Error`. `text` says it whole,
/// for one that no variant is.
pub(crate) fn parts(
    operation: &str,
    address: &str,
    error: &Error,
    text: impl FnOnce() -> String,
) -> Vec<String> {
    let of = |kind: &str| vec![kind.to_owned(), address.to_owned()];
    match error.kind() {
        ErrorKind::NotConnected if error.raw_os_error().is_none() => vec!["Closed".to_owned()],
        ErrorKind::ConnectionRefused => of("Refused"),
        ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable => of("Unreachable"),
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe => {
            of("Reset")
        }
        ErrorKind::AddrInUse => of("AddressInUse"),
        ErrorKind::TimedOut => of("Timeout"),
        _ => vec![
            "Other".to_owned(),
            operation.to_owned(),
            address.to_owned(),
            text(),
        ],
    }
}

pub(crate) fn conn(a: &[nomi_rt::Value]) -> Result<Shared<Conn>, Halt> {
    argument(a, 0)
}

pub(crate) fn answer(value: impl Answer) -> Result<Reply, Halt> {
    Ok(Reply::Value(value.answer()))
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.pipe" => |_, _| answer(pipe(false).map(Conn::of).to_vec()),
        "http/host.ws_pipe" => |_, _| answer(pipe(true).map(Conn::of).to_vec()),
        "http/host.conn_reader" => |_, a| answer(conn(a)?.reader.clone()),
        "http/host.conn_writer" => |_, a| answer(conn(a)?.writer.clone()),
        "http/host.conn_close" => |_, a| {
            conn(a)?.line.close();
            answer(())
        },
        "http/host.conn_close_read" => |_, a| shut(a, Shutdown::Read),
        "http/host.conn_close_write" => |_, a| shut(a, Shutdown::Write),
        "http/host.conn_local" => |_, a| answer(conn(a)?.line.local.text()),
        "http/host.conn_remote" => |_, a| answer(conn(a)?.line.remote.text()),
        "http/host.conn_deadline" => |_, a| {
            let (line, which) = (&conn(a)?.line, argument::<&Int>(a, 1)?.saturated());
            let at = argument::<&Int>(a, 2)?.saturated();
            if which != 2 {
                line.until(Way::Read, at);
            }
            if which != 1 {
                line.until(Way::Write, at);
            }
            answer(())
        },
        _ => return None,
    })
}

fn shut(a: &[nomi_rt::Value], how: Shutdown) -> Result<Reply, Halt> {
    // One that is closed has no halves.
    let _ = conn(a)?.line.on(|wire| {
        wire.shut(how);
        Ok(())
    });
    answer(())
}

#[cfg(test)]
mod tests {
    use nomi_rt::{Bytes, Value};

    use crate::testing::{shown, Caller};
    use crate::value::{Answer, Arg};
    use crate::Reply;

    /// The two ends `name` answers, each with its reader and its writer.
    fn ends(cx: &mut Caller, name: &str) -> [[Value; 3]; 2] {
        let ends = cx.call(name, &[]);
        let ends: Vec<&Value> = Arg::read(&ends).expect("a list");
        [0, 1].map(|at| {
            let end = ends[at].clone();
            let reader = cx.call("http/host.conn_reader", std::slice::from_ref(&end));
            let writer = cx.call("http/host.conn_writer", std::slice::from_ref(&end));
            [end, reader, writer]
        })
    }

    fn read(cx: &mut Caller, reader: &Value) -> String {
        shown(&cx.call("io.read_up_to", &[reader.clone(), 16i64.answer()]))
    }

    #[test]
    fn a_write_to_a_pipe_is_over_when_it_is_read() {
        let mut cx = Caller::default();
        let [[end, _, writer], [_, reader, _]] = ends(&mut cx, "http/host.pipe");
        let data = Bytes::from(&b"ab"[..]).answer();
        let waits = cx.begin("io.Writer.write", &[writer.clone(), data.clone()]);
        assert!(matches!(waits, Reply::Ask(_)), "nobody has read it");
        assert_eq!(read(&mut cx, &reader), "Ok(Some([97, 98]))");
        assert_eq!(shown(&cx.finish(waits)), "Ok(<Unit>)");
        cx.call("http/host.conn_close", &[end]);
        assert_eq!(read(&mut cx, &reader), "Ok(None())");
        let failed = shown(&cx.call("io.Writer.write", &[writer, data]));
        assert!(failed.starts_with("Err("), "{failed}");
    }

    #[test]
    fn a_buffered_pipe_holds_what_was_written_past_its_end() {
        let mut cx = Caller::default();
        let [[end, _, writer], [_, reader, _]] = ends(&mut cx, "http/host.ws_pipe");
        cx.must("io.Writer.write_text", &[writer, "ab".answer()]);
        cx.call("http/host.conn_close", &[end]);
        assert_eq!(read(&mut cx, &reader), "Ok(Some([97, 98]))");
        assert_eq!(read(&mut cx, &reader), "Ok(None())");
    }

    #[test]
    fn a_read_fails_at_its_deadline() {
        let mut cx = Caller::default();
        let [[end, reader, _], _there] = ends(&mut cx, "http/host.pipe");
        cx.call(
            "http/host.conn_deadline",
            &[end, 0i64.answer(), 1i64.answer()],
        );
        let failed = read(&mut cx, &reader);
        assert!(failed.contains("TimedOut"), "{failed}");
    }
}
