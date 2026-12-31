//! The records of DNS that `net.lookup_…` asks for: the names of an address, the
//! canonical name of a host, and its TXT, NS, MX and SRV records
//! (`net/dnsclient_unix.go`, `dnsconfig_unix.go` and `lookup.go` in Go's
//! library, which internal/stdhttp/netconn.go calls).
//!
//! It asks the servers of `/etc/resolv.conf` over UDP, and over TCP when an
//! answer is too long for a datagram, one name of the search list after another.
//! `/etc/hosts` comes before them for a name of an address and a canonical one.
//! macOS has more than these two files say, such as a server for one domain
//! alone. Go asks the system for an address's names there, and the files are
//! what is read here.
//!
//! Everything here waits, so it runs on a thread of its own.

use std::io::{Error, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::{system, Before, Parts};
use crate::random::drawn;
use crate::system::words;

/// The longest datagram asked for (https://dnsflagday.net/2020/).
const LONGEST: usize = 1232;

/// The class of the internet.
const INTERNET: u16 = 1;

/// The kinds of record, by their numbers.
mod kind {
    pub(super) const A: u16 = 1;
    pub(super) const NS: u16 = 2;
    pub(super) const CNAME: u16 = 5;
    pub(super) const PTR: u16 = 12;
    pub(super) const MX: u16 = 15;
    pub(super) const TXT: u16 = 16;
    pub(super) const AAAA: u16 = 28;
    pub(super) const SRV: u16 = 33;
    /// What tells of the message itself.
    pub(super) const OPT: u16 = 41;
}

const NO_HOST: &str = "no such host";
const MALFORMED: &str = "cannot unmarshal DNS message";
const BAD_NAMES: &str = "DNS response contained records which contain invalid names";

/// Why there is no answer: Go's `DNSError` without the name.
#[derive(Clone, Debug, PartialEq)]
struct Failure {
    why: String,
    server: String,
    not_found: bool,
    timeout: bool,
}

impl Failure {
    fn new(why: impl Into<String>, server: &str) -> Failure {
        let why = why.into();
        Failure {
            not_found: why == NO_HOST,
            why,
            server: server.to_owned(),
            timeout: false,
        }
    }

    fn of(self, name: &str) -> Parts {
        let [not_found, timeout] = [self.not_found, self.timeout].map(|is| is.to_string());
        let mut parts = vec!["Dns".to_owned(), name.to_owned()];
        parts.extend([self.why, self.server, not_found, timeout]);
        parts
    }
}

/// A server that answers questions.
struct Server {
    /// Its address as an error shows it.
    text: String,
    at: SocketAddr,
}

/// What `/etc/resolv.conf` says.
struct Config {
    servers: Vec<Server>,
    /// What a name may be short of, each with a dot at its end.
    search: Vec<String>,
    /// How many dots a name has that is tried by itself first.
    dots: usize,
    timeout: Duration,
    attempts: usize,
    rotate: bool,
    over_tcp: bool,
    trust: bool,
}

fn rooted(name: &str) -> String {
    match name.strip_suffix('.') {
        Some(_) => name.to_owned(),
        None => format!("{name}."),
    }
}

/// An address that may name the interface it is on.
fn address(text: &str) -> Option<(IpAddr, &str)> {
    let (ip, zone) = text.split_once('%').unwrap_or((text, ""));
    let ip: IpAddr = ip.parse().ok()?;
    let is_wrong = text.contains('%') && (zone.is_empty() || ip.is_ipv4());
    (!is_wrong).then_some((ip, zone))
}

impl Server {
    fn read(text: &str) -> Option<Server> {
        let (ip, zone) = address(text)?;
        let at = match ip {
            IpAddr::V4(ip) => SocketAddr::from((ip, 53)),
            IpAddr::V6(ip) => {
                let scope = zone.parse().ok();
                let scope = scope.or_else(|| nix::net::if_::if_nametoindex(zone).ok());
                SocketAddrV6::new(ip, 53, 0, scope.unwrap_or(0)).into()
            }
        };
        let text = match ip {
            IpAddr::V4(_) => format!("{text}:53"),
            IpAddr::V6(_) => format!("[{text}]:53"),
        };
        Some(Server { text, at })
    }
}

/// The number that a text starts with.
fn count(text: &str) -> usize {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    // One this long is more than any limit.
    text[..digits]
        .parse()
        .unwrap_or(if digits == 0 { 0 } else { 1 << 24 })
}

impl Config {
    fn read(text: &str, machine: &str) -> Config {
        let mut config = Config {
            servers: Vec::new(),
            search: Vec::new(),
            dots: 1,
            timeout: Duration::from_secs(5),
            attempts: 2,
            rotate: false,
            over_tcp: false,
            trust: false,
        };
        for line in text.lines().filter(|line| !line.starts_with([';', '#'])) {
            let mut words = line.split([' ', '\r', '\t', '\n']);
            let mut words = words.by_ref().filter(|word| !word.is_empty());
            match words.next() {
                Some("nameserver") if config.servers.len() < 3 => {
                    config.servers.extend(words.next().and_then(Server::read));
                }
                Some("domain") => {
                    if let Some(name) = words.next() {
                        config.search = vec![rooted(name)];
                    }
                }
                Some("search") => {
                    config.search = words.map(rooted).filter(|name| name != ".").collect();
                }
                Some("options") => words.for_each(|word| config.set(word)),
                _ => {}
            }
        }
        if config.servers.is_empty() {
            config.servers = ["127.0.0.1", "::1"]
                .map(Server::read)
                .into_iter()
                .flatten()
                .collect();
        }
        if config.search.is_empty() {
            let domain = machine.split_once('.').map(|(_, domain)| domain);
            let domain = domain.filter(|domain| !domain.is_empty());
            config.search.extend(domain.map(rooted));
        }
        config
    }

    fn set(&mut self, option: &str) {
        match option.split_once(':') {
            Some(("ndots", number)) => self.dots = count(number).min(15),
            Some(("timeout", number)) => {
                self.timeout = Duration::from_secs(count(number).max(1) as u64);
            }
            Some(("attempts", number)) => self.attempts = count(number).max(1),
            _ => match option {
                "rotate" => self.rotate = true,
                "use-vc" | "usevc" | "tcp" => self.over_tcp = true,
                "trust-ad" => self.trust = true,
                _ => {}
            },
        }
    }

    fn of_the_system() -> Config {
        let text = std::fs::read("/etc/resolv.conf").unwrap_or_default();
        let machine = rustix::system::uname();
        let machine = machine.nodename().to_string_lossy();
        Config::read(&String::from_utf8_lossy(&text), &machine)
    }

    /// The names to ask for, one after another, when a program asks for `name`.
    fn names(&self, name: &str) -> Vec<String> {
        // What Tor has is never asked for (RFC 7686).
        let may = |name: &String| {
            let name = name.strip_suffix('.').unwrap_or(name);
            !name.is_empty() && !name.to_ascii_lowercase().ends_with(".onion")
        };
        if name.ends_with('.') {
            return Some(name.to_owned()).filter(may).into_iter().collect();
        }
        let whole = rooted(name);
        let ends = self.search.iter().map(|end| format!("{whole}{end}"));
        let mut names: Vec<String> = ends.filter(|name| name.len() <= 254).collect();
        let is_first = name.matches('.').count() >= self.dots;
        names.insert(if is_first { 0 } else { names.len() }, whole);
        names.retain(may);
        names
    }
}

/// Whether a text is a name of a domain, as Go's `isDomainName` has it.
fn is_domain(name: &str) -> bool {
    if name == "." {
        return true;
    }
    let is_rooted = name.ends_with('.');
    let whole = name.strip_suffix('.').unwrap_or(name);
    if whole.is_empty() || name.len() > 253 + usize::from(is_rooted) {
        return false;
    }
    let fits = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    whole.split('.').all(|label| {
        let edge = |at: Option<&u8>| at.is_some_and(|&b| b != b'-');
        let octets = label.as_bytes();
        edge(octets.first()) && edge(octets.last()) && octets.len() <= 63 && label.bytes().all(fits)
    }) && whole.bytes().any(|b| !b.is_ascii_digit() && b != b'.')
}

/// A question, and an OPT record that says how long an answer may be. `None`
/// when it cannot be written.
fn question(id: u16, name: &str, kind: u16, trust: bool) -> Option<Vec<u8>> {
    // It wants recursion, and says whether it trusts what the server checked.
    let flags: u16 = 0x0100 | if trust { 0x0020 } else { 0 };
    let mut octets = Vec::with_capacity(name.len() + 29);
    for word in [id, flags, 1, 0, 0, 1] {
        octets.extend(word.to_be_bytes());
    }
    for label in name.strip_suffix('.')?.split('.').filter(|_| name != ".") {
        let length = u8::try_from(label.len()).ok();
        octets.push(length.filter(|length| (1..64).contains(length))?);
        octets.extend(label.as_bytes());
    }
    octets.push(0);
    for word in [kind, INTERNET] {
        octets.extend(word.to_be_bytes());
    }
    octets.push(0);
    for word in [kind::OPT, LONGEST as u16, 0, 0, 0] {
        octets.extend(word.to_be_bytes());
    }
    Some(octets)
}

/// Reads a message from an octet on.
#[derive(Clone, Copy)]
struct Cursor<'a> {
    octets: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let taken = self.octets.get(self.at..self.at.checked_add(count)?)?;
        self.at += count;
        Some(taken)
    }

    fn octet(&mut self) -> Option<u8> {
        self.take(1).map(|octets| octets[0])
    }

    fn word(&mut self) -> Option<u16> {
        let octets = self.take(2)?;
        Some(u16::from_be_bytes([octets[0], octets[1]]))
    }

    /// A name with a dot after each of its parts, which may go on somewhere
    /// else in the message.
    fn name(&mut self) -> Option<String> {
        let mut name = Vec::new();
        // Where it is read, which is not here any more after a first jump.
        let mut from = *self;
        let mut jumps = 0;
        loop {
            let length = usize::from(from.octet()?);
            match length >> 6 {
                0 if length == 0 => break,
                0 => {
                    let label = from.take(length)?;
                    if label.contains(&b'.') || name.len() + length >= 255 {
                        return None;
                    }
                    name.extend_from_slice(label);
                    name.push(b'.');
                }
                3 => {
                    let low = usize::from(from.octet()?);
                    if jumps == 0 {
                        self.at = from.at;
                    }
                    jumps += 1;
                    if jumps > 10 {
                        return None;
                    }
                    from.at = (length & 0x3f) << 8 | low;
                }
                _ => return None,
            }
        }
        if jumps == 0 {
            self.at = from.at;
        }
        if name.is_empty() {
            name.push(b'.');
        }
        Some(String::from_utf8_lossy(&name).into_owned())
    }
}

/// One record of a message, whose octets are from `at` on.
struct Record {
    name: String,
    kind: u16,
    life: u32,
    at: usize,
    length: usize,
}

/// A record that a program asked for.
trait Data: Sized {
    const KIND: u16;
    fn read(message: &mut Cursor, length: usize) -> Option<Self>;
}

/// The name that a PTR, an NS or a CNAME record holds.
struct Named<const KIND: u16>(String);

impl<const KIND: u16> Data for Named<KIND> {
    const KIND: u16 = KIND;
    fn read(message: &mut Cursor, _: usize) -> Option<Self> {
        message.name().map(Named)
    }
}

struct Exchanger {
    preference: u16,
    host: String,
}

impl Data for Exchanger {
    const KIND: u16 = kind::MX;
    fn read(message: &mut Cursor, _: usize) -> Option<Self> {
        Some(Exchanger {
            preference: message.word()?,
            host: message.name()?,
        })
    }
}

struct Service {
    priority: u16,
    weight: u16,
    port: u16,
    target: String,
}

impl Data for Service {
    const KIND: u16 = kind::SRV;
    fn read(message: &mut Cursor, _: usize) -> Option<Self> {
        Some(Service {
            priority: message.word()?,
            weight: message.word()?,
            port: message.word()?,
            target: message.name()?,
        })
    }
}

/// The strings of a TXT record, one after another.
struct Text(String);

impl Data for Text {
    const KIND: u16 = kind::TXT;
    fn read(message: &mut Cursor, length: usize) -> Option<Self> {
        let mut own = Cursor {
            octets: message.octets.get(..message.at + length)?,
            at: message.at,
        };
        let mut text = Vec::new();
        while own.at < own.octets.len() {
            let length = own.octet()?;
            text.extend_from_slice(own.take(length.into())?);
        }
        // A String is UTF-8, and a server may answer anything.
        Some(Text(String::from_utf8_lossy(&text).into_owned()))
    }
}

/// An answer of a server.
struct Message {
    octets: Vec<u8>,
    server: String,
    id: u16,
    flags: u16,
    /// What it says it answers.
    question: Option<(String, u16, u16)>,
    /// Whether it says so of one question, as it should.
    is_single: bool,
    records: Vec<Record>,
    /// Whether what comes after the records cannot be read.
    is_broken: bool,
    /// What it says of itself: whether there is anything, and the high bits of
    /// its code.
    more: bool,
    code: u16,
}

impl Message {
    /// `None` when it is no message at all.
    fn read(octets: &[u8], server: &str) -> Option<Message> {
        let mut from = Cursor { octets, at: 0 };
        let [id, flags, questions, answers, authorities, additional] = {
            let mut words = [0; 6];
            for word in &mut words {
                *word = from.word()?;
            }
            words
        };
        let mut message = Message {
            octets: octets.to_vec(),
            server: server.to_owned(),
            id,
            flags,
            question: None,
            is_single: questions == 1,
            records: Vec::new(),
            is_broken: false,
            more: false,
            code: flags & 0xf,
        };
        if questions > 0 {
            message.question = Some((from.name()?, from.word()?, from.word()?));
        }
        if questions != 1 {
            return Some(message);
        }
        let mut next = || {
            let name = from.name()?;
            let kind = from.word()?;
            from.word()?;
            let life = u32::from(from.word()?) << 16 | u32::from(from.word()?);
            let length = from.word()?.into();
            let at = from.at;
            Some((
                from.take(length).is_some(),
                Record {
                    name,
                    kind,
                    life,
                    at,
                    length,
                },
            ))
        };
        for _ in 0..answers {
            let whole = next().map(|(whole, record)| {
                message.records.push(record);
                whole
            });
            if whole != Some(true) {
                message.is_broken = true;
                return Some(message);
            }
        }
        for _ in 0..authorities {
            if !next().is_some_and(|(whole, _)| whole) {
                return Some(message);
            }
        }
        for _ in 0..additional {
            let Some((whole, record)) = next() else { break };
            message.more = true;
            if record.kind == kind::OPT {
                // This has the version 0 of EDNS.
                if record.life & 0x00ff_0000 == 0 {
                    message.code |= (record.life >> 24 << 4) as u16;
                }
                break;
            }
            if !whole {
                break;
            }
        }
        Some(message)
    }

    fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    /// Whether it answers this question.
    fn answers(&self, id: u16, name: &str, kind: u16) -> bool {
        let asked = self.question.as_ref();
        let is_it = asked.is_some_and(|(of, its, class)| {
            of.eq_ignore_ascii_case(name) && *its == kind && *class == INTERNET
        });
        self.has(0x8000) && self.id == id && is_it
    }

    /// What is wrong with it for one who asked for a kind of record.
    fn check(&self, kind: u16) -> Result<(), &'static str> {
        const NO_NAME: u16 = 3;
        let [authoritative, recursive] = [0x0400, 0x0080].map(|flag| self.has(flag));
        let is_empty = self.records.is_empty();
        match self.code {
            NO_NAME => Err(NO_HOST),
            _ if is_empty && self.is_broken => Err(MALFORMED),
            0 if !authoritative && !recursive && is_empty && !self.more => Err("lame referral"),
            0 if self.records.iter().any(|one| one.kind == kind) => Ok(()),
            0 if self.is_broken => Err(MALFORMED),
            0 => Err(NO_HOST),
            _ => Err("server misbehaving"),
        }
    }

    /// Its records of one kind, each with the name it is of.
    fn all<T: Data>(&self) -> Result<Vec<(String, T)>, Failure> {
        let own = self.records.iter().filter(|one| one.kind == T::KIND);
        let read = own.map(|one| {
            let mut from = Cursor {
                octets: &self.octets,
                at: one.at,
            };
            Some((one.name.clone(), T::read(&mut from, one.length)?))
        });
        let all: Option<Vec<_>> = read.collect();
        let whole = all.filter(|_| !self.is_broken);
        whole.ok_or_else(|| Failure::new(MALFORMED, &self.server))
    }
}

/// Says why a server could not be asked, as Go's `net.OpError` does.
fn unreached(error: &Error, doing: &str, server: &Server) -> Failure {
    let is_late = matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut);
    let why = match error.kind() {
        ErrorKind::UnexpectedEof => "EOF".to_owned(),
        _ if is_late => format!("{doing}: i/o timeout"),
        _ => {
            let call = doing.split(' ').next().unwrap_or_default();
            let call = if call == "dial" { "connect" } else { call };
            format!("{doing}: {call}: {}", words(error))
        }
    };
    Failure {
        timeout: is_late,
        ..Failure::new(why, &server.text)
    }
}

/// How long there is until a time, which is not over.
fn left(until: Instant) -> std::io::Result<Duration> {
    let left = until.saturating_duration_since(Instant::now());
    match left.is_zero() {
        true => Err(ErrorKind::TimedOut.into()),
        false => Ok(left),
    }
}

/// Reads as many octets as there is room for.
fn fill(from: &mut TcpStream, mut room: &mut [u8], until: Instant) -> std::io::Result<()> {
    while !room.is_empty() {
        from.set_read_timeout(Some(left(until)?))?;
        match from.read(room) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(count) => room = &mut room[count..],
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Asks a server one question.
struct Asking<'a> {
    server: &'a Server,
    name: &'a str,
    kind: u16,
    id: u16,
    octets: Vec<u8>,
    timeout: Duration,
}

impl Asking<'_> {
    fn over_udp(&self) -> Result<Message, Failure> {
        let until = Instant::now() + self.timeout;
        let any: IpAddr = match self.server.at {
            SocketAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
            SocketAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
        };
        let mut doing = format!("dial udp {}", self.server.text);
        let mut ask = || {
            let socket = UdpSocket::bind((any, 0))?;
            socket.connect(self.server.at)?;
            let ends = format!("udp {}->{}", socket.local_addr()?, self.server.text);
            doing = format!("write {ends}");
            socket.send(&self.octets)?;
            doing = format!("read {ends}");
            let mut octets = [0; LONGEST];
            loop {
                socket.set_read_timeout(Some(left(until)?))?;
                let count = match socket.recv(&mut octets) {
                    Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                    count => count?,
                };
                // One that answers something else may be from anybody.
                let message = Message::read(&octets[..count], &self.server.text);
                let own = message.filter(|own| own.answers(self.id, self.name, self.kind));
                if let Some(own) = own {
                    return Ok(own);
                }
            }
        };
        let asked = ask();
        asked.map_err(|error| unreached(&error, &doing, self.server))
    }

    fn over_tcp(&self) -> Result<Message, Failure> {
        let until = Instant::now() + self.timeout;
        let server = &self.server.text;
        let mut doing = format!("dial tcp {server}");
        let mut ask = || {
            let how = Before::default();
            let reached = system::reach(self.server.at, None, how, Some(self.timeout));
            let mut socket = reached.map_err(|(_, error)| error)?;
            let ends = format!("tcp {}->{server}", socket.local_addr()?);
            doing = format!("write {ends}");
            socket.set_write_timeout(Some(left(until)?))?;
            let length = (self.octets.len() as u16).to_be_bytes();
            socket.write_all(&[&length[..], &self.octets].concat())?;
            doing = format!("read {ends}");
            let mut length = [0; 2];
            fill(&mut socket, &mut length, until)?;
            let mut octets = vec![0; u16::from_be_bytes(length).into()];
            fill(&mut socket, &mut octets, until)?;
            Ok(octets)
        };
        let octets = ask().map_err(|error| unreached(&error, &doing, self.server))?;
        let message = Message::read(&octets, server);
        let message = message.filter(|message| message.question.is_some());
        let message = message.ok_or_else(|| Failure::new(MALFORMED, server))?;
        match message.answers(self.id, self.name, self.kind) {
            true => Ok(message),
            false => Err(Failure::new("invalid DNS response", server)),
        }
    }
}

impl Config {
    fn ask(&self, server: &Server, name: &str, kind: u16) -> Result<Message, Failure> {
        let id = drawn().map(u16::from_be_bytes).ok();
        let written = id.and_then(|id| Some((id, question(id, name, kind, self.trust)?)));
        let unwritten = || Failure::new("cannot marshal DNS message", &server.text);
        let (id, octets) = written.ok_or_else(unwritten)?;
        let asking = Asking {
            server,
            name,
            kind,
            id,
            octets,
            timeout: self.timeout,
        };
        const CUT: u16 = 0x0200;
        let mut message = match self.over_tcp {
            true => asking.over_tcp()?,
            false => asking.over_udp()?,
        };
        if message.is_single && !self.over_tcp && message.has(CUT) {
            message = asking.over_tcp()?;
        }
        match message.is_single {
            true => Ok(message),
            false => Err(Failure::new("invalid DNS response", &server.text)),
        }
    }

    /// Asks one server after another for the records of a name with a dot at its
    /// end.
    fn try_name(&self, name: &str, kind: u16) -> Result<Message, Failure> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let first = match self.rotate {
            true => NEXT.fetch_add(1, Ordering::Relaxed),
            false => 0,
        };
        let mut last = Failure::new(NO_HOST, "");
        for _ in 0..self.attempts {
            for at in 0..self.servers.len() {
                let server = &self.servers[(first % self.servers.len() + at) % self.servers.len()];
                let answered = self.ask(server, name, kind).and_then(|message| {
                    let wrong = |why| Failure::new(why, &server.text);
                    message.check(kind).map_err(wrong).map(|()| message)
                });
                match answered {
                    // Another server has no more of a name that does not exist.
                    Err(why) if why.not_found => return Err(why),
                    Err(why) => last = why,
                    answered => return answered,
                }
            }
        }
        Err(last)
    }

    /// The records of a name as a program gives it.
    fn look_up(&self, name: &str, kind: u16) -> Result<Message, Failure> {
        if !is_domain(name) {
            return Err(Failure::new(NO_HOST, ""));
        }
        let mut last = Failure::new(MALFORMED, "");
        for name in self.names(name) {
            match self.try_name(&name, kind) {
                Err(why) => last = why,
                answered => return answered,
            }
        }
        Err(last)
    }

    /// The name that an address of a host is of, or that a CNAME says.
    fn canonical(&self, host: &str) -> Result<String, Failure> {
        if !is_domain(host) {
            return Err(Failure::new(NO_HOST, ""));
        }
        let mut last = None;
        for name in self.names(host) {
            let ask = |kind| self.try_name(&name, kind);
            let answers = std::thread::scope(|scope| {
                // None waits for the others.
                let kinds = [kind::A, kind::AAAA, kind::CNAME];
                kinds
                    .map(|kind| scope.spawn(move || ask(kind)))
                    .map(|asked| {
                        asked
                            .join()
                            .unwrap_or_else(|_| Err(Failure::new(MALFORMED, "")))
                    })
            });
            let mut found = None;
            for answer in answers {
                match answer {
                    Ok(message) if found.is_none() => found = own_name(&message),
                    Ok(_) => {}
                    Err(why) => {
                        if last.is_none() || name.strip_suffix('.') == Some(host) {
                            last = Some(why);
                        }
                    }
                }
            }
            if let Some(found) = found {
                return Ok(found);
            }
        }
        last.map_or(Ok(String::new()), Err)
    }
}

/// The canonical name that an answer to a question for one of three kinds has.
fn own_name(message: &Message) -> Option<String> {
    message.records.iter().find_map(|one| match one.kind {
        kind::A | kind::AAAA => Some(one.name.clone()),
        kind::CNAME => {
            let mut from = Cursor {
                octets: &message.octets,
                at: one.at,
            };
            from.name()
        }
        _ => None,
    })
}

/// The name that a CNAME record has for a host, which is what macOS answers when
/// there is one.
fn alias(config: &Config, host: &str) -> Option<String> {
    let message = config.look_up(host, kind::CNAME).ok()?;
    let first = message.records.first()?;
    let own = (first.kind == kind::CNAME).then(|| own_name(&message));
    own.flatten()
}

/// A number below `limit`, which is more than 0.
fn below(limit: usize) -> usize {
    let drawn = drawn().map(usize::from_le_bytes).unwrap_or(0);
    drawn % limit
}

/// The most preferred first, and those that are as preferred in any order.
fn sort_exchangers(all: &mut [Exchanger]) {
    for at in 0..all.len() {
        all.swap(at, below(at + 1));
    }
    all.sort_by_key(|one| one.preference);
}

/// By priority, and among those of one by chance, in which more weight has a
/// better one (RFC 2782).
fn sort_services(all: &mut [Service]) {
    all.sort_by_key(|one| (one.priority, one.weight));
    for mut left in all.chunk_by_mut(|one, next| one.priority == next.priority) {
        let mut sum: usize = left.iter().map(|one| usize::from(one.weight)).sum();
        while sum > 0 && left.len() > 1 {
            let mut chance = below(sum);
            let picked = left.iter().position(|one| {
                let weight = usize::from(one.weight);
                let is_it = chance < weight;
                chance = chance.saturating_sub(weight);
                is_it
            });
            left.swap(0, picked.unwrap_or(0));
            sum -= usize::from(left[0].weight);
            left = &mut left[1..];
        }
    }
}

/// A name that has a dot in it with one at its end.
fn absolute(name: &str) -> String {
    match name.contains('.') {
        true => rooted(name),
        false => name.to_owned(),
    }
}

/// The addresses and the names of `/etc/hosts`, line by line.
fn hosts(text: &str) -> impl Iterator<Item = ((IpAddr, &str), Vec<&str>)> {
    text.lines().filter_map(|line| {
        let line = line.split('#').next()?;
        let mut words = line
            .split([' ', '\r', '\t'])
            .filter(|word| !word.is_empty());
        let at = address(words.next()?)?;
        let names: Vec<&str> = words.collect();
        (!names.is_empty()).then_some((at, names))
    })
}

fn hosts_file() -> String {
    let text = std::fs::read("/etc/hosts").unwrap_or_default();
    String::from_utf8_lossy(&text).into_owned()
}

/// The name of an address in the tree of DNS that has them.
fn reversed(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, c, d] = ip.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa.")
        }
        IpAddr::V6(ip) => {
            let octets = ip.octets().into_iter().rev();
            let digits = octets.map(|octet| format!("{:x}.{:x}.", octet & 0xf, octet >> 4));
            digits.collect::<String>() + "ip6.arpa."
        }
    }
}

/// Whether what Go asks here is macOS and not the files.
const ASKS_THE_SYSTEM: bool = cfg!(target_os = "macos");

/// What has names that are none is refused, with all it has.
fn well_named(all: Vec<String>, name: &str) -> Result<Vec<String>, Parts> {
    match all.iter().all(|one| is_domain(one)) {
        true => Ok(all),
        false => Err(Failure::new(BAD_NAMES, "").of(name)),
    }
}

/// The names that an address has.
fn names_of(config: &Config, hosts_file: &str, given: &str) -> Result<Vec<String>, Parts> {
    let wrong = match ASKS_THE_SYSTEM {
        true => "invalid address",
        false => "unrecognized address",
    };
    let at = address(given).ok_or_else(|| Failure::new(wrong, "").of(given))?;
    let own = hosts(hosts_file).filter(|(its, _)| *its == at);
    let mut names: Vec<String> = own.flat_map(|(_, names)| names).map(absolute).collect();
    if names.is_empty() {
        let name = reversed(at.0);
        let found = config.look_up(&name, kind::PTR);
        let found = found.and_then(|found| found.all::<Named<{ kind::PTR }>>());
        let failed = |why: Failure| match ASKS_THE_SYSTEM {
            true => Failure {
                server: String::new(),
                ..why
            }
            .of(given),
            false => why.of(&name),
        };
        names.extend(found.map_err(failed)?.into_iter().map(|(_, own)| own.0));
    }
    if ASKS_THE_SYSTEM {
        names.truncate(1);
    }
    well_named(names, given)
}

/// The canonical name of a host.
fn canonical_name(config: &Config, hosts_file: &str, host: &str) -> Result<String, Parts> {
    let own = match ASKS_THE_SYSTEM {
        true => alias(config, host),
        false => {
            let is_it = |name: &str| absolute(name).eq_ignore_ascii_case(&absolute(host));
            let mut lines = hosts(hosts_file);
            let line = lines.find(|(_, names)| names.iter().any(|name| is_it(name)));
            line.map(|(_, names)| absolute(names[0]).to_ascii_lowercase())
        }
    };
    let name = match own {
        Some(own) => own,
        None => config.canonical(host).map_err(|why| why.of(host))?,
    };
    well_named(vec![name.clone()], host).map(|_| name)
}

/// The answer of `net.lookup_…` for one of the kinds of this module, as Go's
/// adapter lists it.
pub(super) fn look_up(kind: &str, name: &str) -> Result<Vec<String>, Parts> {
    look_up_with(&Config::of_the_system(), &hosts_file(), kind, name)
}

fn look_up_with(
    config: &Config,
    hosts: &str,
    kind: &str,
    name: &str,
) -> Result<Vec<String>, Parts> {
    fn all<T: Data>(config: &Config, name: &str) -> Result<Vec<(String, T)>, Parts> {
        let found = config.look_up(name, T::KIND);
        found
            .and_then(|found| found.all())
            .map_err(|why| why.of(name))
    }
    match kind {
        "address" => names_of(config, hosts, name),
        "cname" => canonical_name(config, hosts, name).map(|name| vec![name]),
        "txt" => {
            let found = all::<Text>(config, name)?;
            Ok(found.into_iter().map(|(_, text)| text.0).collect())
        }
        "ns" => {
            let found = all::<Named<{ kind::NS }>>(config, name)?;
            well_named(found.into_iter().map(|(_, own)| own.0).collect(), name)
        }
        "mx" => {
            let found = all::<Exchanger>(config, name)?;
            let mut found: Vec<Exchanger> = found.into_iter().map(|(_, one)| one).collect();
            sort_exchangers(&mut found);
            // One may be named by an address, with a dot after it.
            let is_address = |host: &str| {
                let host = host.strip_suffix('.').unwrap_or(host);
                host.parse::<IpAddr>().is_ok()
            };
            let hosts = found.iter().map(|one| one.host.clone());
            well_named(hosts.filter(|host| !is_address(host)).collect(), name)?;
            let flat = found.into_iter();
            Ok(flat
                .flat_map(|one| [one.host, one.preference.to_string()])
                .collect())
        }
        // The service, the protocol and the domain.
        _ => {
            let words: Vec<&str> = name.split_whitespace().collect();
            let (target, domain) = match words[..] {
                [service, protocol, domain] => (format!("_{service}._{protocol}.{domain}"), domain),
                _ => (String::new(), ""),
            };
            let found = config.look_up(&target, kind::SRV);
            let found = found.map_err(|why| why.of(&target))?;
            let found = found.all::<Service>().map_err(|why| why.of(domain))?;
            let own = found
                .first()
                .map_or(String::new(), |(name, _)| name.clone());
            let mut found: Vec<Service> = found.into_iter().map(|(_, one)| one).collect();
            sort_services(&mut found);
            if !own.is_empty() && !is_domain(&own) {
                return Err(Failure::new("SRV header name is invalid", "").of(domain));
            }
            well_named(found.iter().map(|one| one.target.clone()).collect(), domain)?;
            let mut flat = vec![own];
            for one in found {
                let numbers = [one.port, one.priority, one.weight];
                flat.push(one.target);
                flat.extend(numbers.map(|number| number.to_string()));
            }
            Ok(flat)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// The octets of a name.
    fn wire(name: &str) -> Vec<u8> {
        let labels = name.split('.').filter(|label| !label.is_empty());
        let mut octets: Vec<u8> = labels
            .flat_map(|label| [&[label.len() as u8], label.as_bytes()].concat())
            .collect();
        octets.push(0);
        octets
    }

    fn numbers(all: &[u16]) -> Vec<u8> {
        all.iter().flat_map(|number| number.to_be_bytes()).collect()
    }

    /// A record of the name that was asked for, which is at the 12th octet.
    fn record(kind: u16, data: &[u8]) -> Vec<u8> {
        let head = numbers(&[0xc00c, kind, INTERNET, 0, 60, data.len() as u16]);
        [&head[..], data].concat()
    }

    /// What a server of the tests answers: flags and records.
    type Said = (u16, Vec<Vec<u8>>);

    const FINE: u16 = 0x8180;

    fn answered(asked: &[u8], (flags, records): Said) -> Vec<u8> {
        // All of the question but the OPT record.
        let own = &asked[12..asked.len() - 11];
        let id = u16::from_be_bytes([asked[0], asked[1]]);
        let head = numbers(&[id, flags, 1, records.len() as u16, 0, 0]);
        [&head[..], own, &records.concat()].concat()
    }

    /// A server on this machine that answers each question with what `say` has
    /// for its name and its kind, over both protocols, for as long as the test.
    fn server(say: fn(&str, u16, bool) -> Said) -> Server {
        // A port that is free for one protocol may be taken for the other.
        let both = || {
            let udp = UdpSocket::bind("127.0.0.1:0").ok()?;
            let tcp = TcpListener::bind(udp.local_addr().ok()?).ok()?;
            Some((udp, tcp))
        };
        let (udp, tcp) = (0..100).find_map(|_| both()).unwrap();
        let at = udp.local_addr().unwrap();
        let answer = move |asked: &[u8], over_tcp| {
            let mut from = Cursor {
                octets: asked,
                at: 12,
            };
            let (name, kind) = (from.name().unwrap(), from.word().unwrap());
            answered(asked, say(&name, kind, over_tcp))
        };
        std::thread::spawn(move || {
            let mut octets = [0; 512];
            while let Ok((count, from)) = udp.recv_from(&mut octets) {
                let answer = answer(&octets[..count], false);
                // One that somebody else made comes first.
                let mut forged = answer.clone();
                forged[0] ^= 1;
                for octets in [&forged, &answer] {
                    udp.send_to(octets, from).unwrap();
                }
            }
        });
        std::thread::spawn(move || {
            for mut socket in tcp.incoming().flatten() {
                let mut length = [0; 2];
                socket.read_exact(&mut length).unwrap();
                let mut asked = vec![0; u16::from_be_bytes(length).into()];
                socket.read_exact(&mut asked).unwrap();
                let answer = answer(&asked, true);
                let length = numbers(&[answer.len() as u16]);
                socket.write_all(&[length, answer].concat()).unwrap();
            }
        });
        Server {
            text: at.to_string(),
            at,
        }
    }

    fn config(servers: Vec<Server>) -> Config {
        let mut config = Config::read("search lan.test\noptions attempts:1", "machine");
        config.servers = servers;
        config
    }

    fn zone(name: &str, kind: u16, over_tcp: bool) -> Said {
        let exchanger = |preference: u16, host: &str| {
            let data = [numbers(&[preference]), wire(host)].concat();
            record(kind::MX, &data)
        };
        let service = |priority: u16, target: &str| {
            let data = [numbers(&[priority, 5, 8080]), wire(target)].concat();
            record(kind::SRV, &data)
        };
        let records = match (name, kind) {
            ("example.test.", kind::MX) => {
                vec![exchanger(20, "second.test"), exchanger(10, "first.test")]
            }
            // A name that goes on where the question's is.
            ("example.test.", kind::NS) => vec![record(kind, b"\x02ns\xc0\x0c")],
            ("example.test.", kind::TXT) => {
                vec![record(kind, b"\x03one\x04 two"), record(kind, b"\x00")]
            }
            ("_http._tcp.example.test.", kind::SRV) => {
                vec![service(2, "b.test"), service(1, "a.test")]
            }
            ("alias.test.", kind::A) => vec![
                record(kind::CNAME, &wire("host.test")),
                [
                    wire("host.test"),
                    numbers(&[kind::A, INTERNET, 0, 60, 4]),
                    vec![127, 0, 0, 9],
                ]
                .concat(),
            ],
            ("alias.test.", kind::CNAME) => vec![record(kind, &wire("host.test"))],
            ("7.2.0.192.in-addr.arpa.", kind::PTR) => vec![record(kind, &wire("seven.test"))],
            ("short.lan.test.", kind::TXT) => vec![record(kind, b"\x05found")],
            ("long.test.", kind::TXT) if over_tcp => {
                let text = [&[250][..], &[b'x'; 250]].concat();
                vec![record(kind, &text.repeat(20))]
            }
            // It is cut.
            ("long.test.", kind::TXT) => return (FINE | 0x0200, vec![]),
            ("wrong.test.", kind::MX) => vec![exchanger(1, "not a name")],
            ("address.test.", kind::MX) => vec![exchanger(1, "192.0.2.1")],
            ("broken.test.", kind::TXT) => vec![record(kind, b"\x09one")],
            ("fails.test.", _) => return (FINE | 2, vec![]),
            ("empty.test.", _) => vec![],
            _ => return (FINE | 3, vec![]),
        };
        (FINE, records)
    }

    fn ask(kind: &str, name: &str) -> Result<Vec<String>, Parts> {
        look_up_with(&config(vec![server(zone)]), "", kind, name)
    }

    #[test]
    fn a_server_answers_each_kind_of_record() {
        let found = |kind: &str, name: &str| ask(kind, name).unwrap();
        assert_eq!(
            found("mx", "example.test"),
            ["first.test.", "10", "second.test.", "20"]
        );
        assert_eq!(found("ns", "example.test"), ["ns.example.test."]);
        assert_eq!(found("txt", "example.test"), ["one two", ""]);
        assert_eq!(
            found("srv", "http tcp example.test"),
            [
                "_http._tcp.example.test.",
                "a.test.",
                "8080",
                "1",
                "5",
                "b.test.",
                "8080",
                "2",
                "5"
            ]
        );
        assert_eq!(found("cname", "alias.test"), ["host.test."]);
        assert_eq!(found("address", "192.0.2.7"), ["seven.test."]);
    }

    #[test]
    fn a_name_is_looked_for_in_the_search_list() {
        assert_eq!(ask("txt", "short").unwrap(), ["found"]);
        let config = config(Vec::new());
        assert_eq!(config.names("a"), ["a.lan.test.", "a."]);
        assert_eq!(config.names("a.b"), ["a.b.", "a.b.lan.test."]);
        assert_eq!(config.names("a."), ["a."]);
        assert_eq!(config.names("a.onion"), ["a.onion.lan.test."]);
    }

    #[test]
    fn an_answer_that_is_cut_is_asked_for_again_over_tcp() {
        assert_eq!(ask("txt", "long.test").unwrap(), ["x".repeat(5000)]);
    }

    #[test]
    fn what_a_server_does_not_have_is_an_error() {
        let refused = |kind: &str, name: &str| {
            let parts = ask(kind, name).unwrap_err();
            // The server has another port each time.
            [parts[1].clone(), parts[2].clone(), parts[4].clone()].join("|")
        };
        assert_eq!(refused("mx", "none.test"), "none.test|no such host|true");
        assert_eq!(refused("mx", "empty.test"), "empty.test|no such host|true");
        assert_eq!(refused("ns", "no name"), "no name|no such host|true");
        assert_eq!(
            refused("ns", "fails.test."),
            "fails.test.|server misbehaving|false"
        );
        assert_eq!(
            refused("txt", "broken.test"),
            format!("broken.test|{MALFORMED}|false")
        );
        assert_eq!(
            refused("mx", "wrong.test"),
            format!("wrong.test|{BAD_NAMES}|false")
        );
        assert_eq!(ask("mx", "address.test").unwrap(), ["192.0.2.1.", "1"]);
        assert_eq!(
            refused("srv", "a b none.test"),
            "_a._b.none.test|no such host|true"
        );
        assert!(refused("address", "nowhere").starts_with("nowhere|"));
    }

    #[test]
    fn a_server_that_does_not_answer_is_passed_over() {
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = silent.local_addr().unwrap();
        let silent_one = || Server {
            text: at.to_string(),
            at,
        };
        let mut config = config(vec![silent_one(), server(zone)]);
        config.timeout = Duration::from_millis(50);
        let found = look_up_with(&config, "", "ns", "example.test");
        assert_eq!(found.unwrap(), ["ns.example.test."]);
        config.servers = vec![silent_one()];
        let late = look_up_with(&config, "", "ns", "example.test").unwrap_err();
        assert_eq!(late[5], "true", "{late:?}");
    }

    #[test]
    fn the_hosts_file_has_names_of_addresses() {
        let hosts = "# mine\n127.0.0.1 localhost # own\n192.0.2.1\tBox.test box\n::1 localhost";
        let config = config(vec![server(zone)]);
        let found = |kind: &str, name: &str| look_up_with(&config, hosts, kind, name).unwrap();
        assert_eq!(found("address", "::1"), ["localhost"]);
        assert_eq!(found("address", "192.0.2.1")[0], "Box.test.");
        if !ASKS_THE_SYSTEM {
            assert_eq!(found("cname", "BOX"), ["box.test."]);
        }
    }

    #[test]
    fn a_configuration_is_read_as_go_reads_it() {
        let text = "; none\nnameserver 192.0.2.1\nnameserver name\nnameserver ::1\n\
            domain a.test\nsearch b.test. c.test\noptions ndots:3 timeout:0 rotate use-vc";
        let config = Config::read(text, "machine");
        let servers: Vec<&str> = config.servers.iter().map(|one| &*one.text).collect();
        assert_eq!(servers, ["192.0.2.1:53", "[::1]:53"]);
        assert_eq!(config.search, ["b.test.", "c.test."]);
        assert_eq!((config.dots, config.timeout.as_secs()), (3, 1));
        assert!(config.rotate && config.over_tcp && !config.trust);
        let none = Config::read("", "box.example.test");
        assert_eq!(none.search, ["example.test."]);
        assert_eq!(none.servers[0].text, "127.0.0.1:53");
    }
}
