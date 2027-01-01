//! `http/host`'s client: the connections it keeps, the redirects it follows,
//! and what a program reads of a response.
//!
//! It speaks HTTP/1.1 over TCP or a Unix socket, and over TLS on top of either
//! (`tls`), where it offers HTTP/2 (`http2`) too. Without TLS it speaks HTTP/2
//! when the program lets it speak nothing else. To a proxy it speaks HTTP/1.1
//! alone. A `pool` has its connections between two requests and those that
//! requests share, and `proxy` those that a proxy opens. A body that the server
//! compressed because the client asks for that is decompressed as it is read. A
//! connection that has waited too long for its next request closes when the
//! client is next used.

use std::sync::{Mutex, OnceLock};
use std::thread::{park, park_timeout};
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, Away, Operation, Outside, Turn, Wants};
use crate::connection::{answer, wall_clock, Line, Way, Wire};
use crate::cookie;
use crate::flight::{Arriving, Flight, Flown, Lost, Rest, Shape};
use crate::get::Page;
use crate::http::{canonical_key, is_token};
use crate::http1::{
    asks_for_gzip, chunk, flat, rarely_has_body, request_head, unsendable, with_agent, Encoding,
    Outgoing, Response, INVALID_HOST, UNKNOWN_SCHEME,
};
use crate::http2::{self, Session};
use crate::io_error::{Did, IoError};
use crate::jar::Jar;
use crate::pool::{Found, Limits, Pool, Seat, Ticket};
use crate::proxy::{basic, is_socks, Closed, Proxy, Tunnel};
use crate::reply::{drop_header, has_word, value, values};
use crate::sockets::{dial, Dialing, Refusal};
use crate::streams::{locked, Chunks, Reader, Stage};
use crate::tls::{self, Broke, Shaking, TlsConfig};
use crate::trace::Trace;
use crate::url::{ascii_host, Url};
use crate::value::{Answer, Arg, Tried};
use crate::{argument, fault, Acting, Context, Reply};

/// How long a connection may take to open.
const DIALS: i64 = 30_000_000_000;

/// The most that the head of a response takes unless the program says.
const HEAD: i64 = 10 << 20;

/// How much of a redirect's body is waited for, so that its connection can
/// carry the next request.
const PASSED: usize = 2 << 10;

/// The most that is dropped of a body nobody reads, for the same reason.
const DROPPED: u64 = 256 << 10;

/// How much is held back of a request whose body is there. One that turns out
/// wrong within that never reaches the server.
const HELD: usize = 4096;

/// The name of a response's body in its errors.
const RESPONSE: &str = "<response>";

/// What comes before why a proxy was not reached.
const TO_PROXY: &str = "proxyconnect tcp: ";

/// The name and the fields of an `http.Error`.
type Parts = Vec<String>;

fn parts<const N: usize>(parts: [&str; N]) -> Parts {
    parts.map(str::to_owned).to_vec()
}

fn too_late() -> Parts {
    parts(["Timeout", "request"])
}

/// What a program asks of its client. A time is `None` for none.
struct Options {
    timeout: Option<Duration>,
    /// The most it follows, or `None` to answer a redirect itself.
    redirects: Option<i64>,
    proxy: Proxy,
    /// What a proxy is sent with a CONNECT, and who sees its answer.
    connect_headers: Vec<String>,
    on_connect: Option<Value>,
    unix_socket: String,
    keeps_alive: bool,
    asks_for_gzip: bool,
    idle: usize,
    idle_per_host: usize,
    open_per_host: usize,
    idle_time: Option<Duration>,
    head_time: Option<Duration>,
    asks_within: Duration,
    /// How long a handshake of TLS takes, in nanoseconds, or 0 for any time.
    shakes: i64,
    head: usize,
    /// Whether HTTP/1 and HTTP/2 are offered over TLS, and whether HTTP/2 is
    /// spoken without.
    speaks_http1: bool,
    speaks_http2: bool,
    is_bare_http2: bool,
    http2: http2::Limits,
}

/// `http/host`'s `Client`.
struct Client {
    transport: Shared<Transport>,
    jar: Option<Shared<Jar>>,
}

/// What sends the requests of a client, and of one that differs in its jar.
struct Transport {
    options: Shared<Options>,
    tls: Shared<TlsConfig>,
    pool: Pool,
}

impl Opaque for Client {
    fn type_name(&self) -> &str {
        "http/host.Client"
    }
}

impl Client {
    fn new(options: Shared<Options>, tls: Shared<TlsConfig>) -> Client {
        let pool = Pool::new(Limits {
            keeps_alive: options.keeps_alive,
            idle: options.idle,
            idle_per_place: options.idle_per_host,
            open_per_place: options.open_per_host,
            idle_time: options.idle_time,
        });
        let transport = Transport { options, tls, pool };
        Client {
            transport: Shared::new(transport),
            jar: None,
        }
    }
}

/// The body of a request.
#[derive(Clone)]
enum Content {
    Nothing,
    Octets(Bytes),
    Stream(Shared<Reader>),
}

/// One request, of those a program's request comes to.
#[derive(Clone)]
struct Hop {
    method: String,
    url: Url,
    host: String,
    headers: Vec<String>,
    trailers: Vec<String>,
    content: Content,
    length: i64,
    closes: bool,
}

fn is_https(url: &Url) -> bool {
    url.scheme == "https"
}

/// The host and the port that a connection for a URL goes to.
fn address(url: &Url) -> (String, String) {
    let (host, port) = url.host_and_port();
    let host = match host.contains(':') {
        true => format!("[{host}]"),
        false => host.to_owned(),
    };
    let port = match (port, &*url.scheme) {
        ("", "https") => "443",
        ("", "http") => "80",
        ("", "socks5" | "socks5h") => "1080",
        _ => port,
    };
    (host, port.to_owned())
}

/// The first header of the name, or nothing.
fn first<'a>(headers: &'a [String], name: &str) -> &'a str {
    value(headers, name).unwrap_or_default()
}

impl Hop {
    /// How long its body is said to be.
    fn length(&self) -> i64 {
        match &self.content {
            Content::Nothing => 0,
            Content::Octets(octets) if octets.is_empty() => 0,
            _ if self.length == 0 => -1,
            _ => self.length,
        }
    }

    /// Whether it does no more when it is sent twice.
    fn is_replayable(&self) -> bool {
        let is_safe = matches!(&*self.method, "GET" | "HEAD" | "OPTIONS" | "TRACE");
        let mut names = self
            .headers
            .iter()
            .step_by(2)
            .map(|name| canonical_key(name));
        let has_key = names.any(|n| n == "Idempotency-Key" || n == "X-Idempotency-Key");
        !matches!(self.content, Content::Stream(_)) && (is_safe || has_key)
    }

    /// Why it is not sent, if it is not.
    fn is_wrong(&self) -> Option<Parts> {
        let wrong_url = |why: &str| parts(["InvalidUrl", &self.url.format(), why]);
        if let Err(why) = ascii_host(&self.url.host) {
            return Some(wrong_url(why));
        }
        if ascii_host(&self.host).is_err() {
            return Some(parts(["Protocol", INVALID_HOST]));
        }
        let (headers, trailers) = (borrowed(&self.headers), borrowed(&self.trailers));
        let why = unsendable(&self.url, &self.outgoing(&headers, &trailers));
        why.map(|why| match why.starts_with(UNKNOWN_SCHEME) {
            true => wrong_url(&why),
            false => parts(["Protocol", &why]),
        })
    }

    /// The address that a jar knows it by.
    fn site(&self) -> Url {
        let mut site = self.url.clone();
        if !self.host.is_empty() {
            site.host = self.host.clone();
        }
        site
    }

    /// Takes along what the jar has for it.
    fn with_cookies(mut self, jar: Option<&Jar>) -> Hop {
        let Some(jar) = jar else {
            return self;
        };
        let mut header = first(&self.headers, "Cookie").to_owned();
        let added = jar.cookies(&self.site(), |cookie| cookie.added(""));
        if !added.is_empty() {
            if !header.is_empty() {
                header.push_str("; ");
            }
            header.push_str(&added.join("; "));
            drop_header(&mut self.headers, "Cookie");
            self.headers.extend(["Cookie".to_owned(), header]);
        }
        self
    }

    /// Drops the cookies the program gave that a response gives anew.
    fn drop_cookies(&mut self, given: &[cookie::Cookie<'_>]) {
        if first(&self.headers, "Cookie").is_empty() {
            return;
        }
        let own = cookie::sent(values(&self.headers, "Cookie"));
        let is_given = |name: &str| given.iter().any(|cookie| cookie.name == name);
        let (dropped, kept): (Vec<_>, Vec<_>) =
            own.into_iter().partition(|(name, _)| is_given(name));
        if dropped.is_empty() {
            return;
        }
        let mut kept: Vec<String> = kept
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        kept.sort();
        drop_header(&mut self.headers, "Cookie");
        self.headers.extend(["Cookie".to_owned(), kept.join("; ")]);
    }

    fn outgoing<'a>(&'a self, headers: &'a [&'a str], trailers: &'a [&'a str]) -> Outgoing<'a> {
        Outgoing {
            method: &self.method,
            headers,
            trailers,
            length: self.length,
            encoding: Encoding::None,
            closes: self.closes,
        }
    }

    /// The method that a redirect of `status` goes on with, and whether it
    /// leaves the body behind. `own` is the body the program gave.
    fn follow(&self, status: i64, own: &Content) -> Option<(String, bool)> {
        let is_stream = matches!(own, Content::Stream(_));
        match status {
            301..=303 => {
                let same = matches!(&*self.method, "GET" | "HEAD");
                let method = if same { &*self.method } else { "GET" };
                Some((method.to_owned(), true))
            }
            // What was read of a stream cannot be read again.
            307 | 308 if !is_stream => Some((self.method.clone(), false)),
            _ => None,
        }
    }
}

fn borrowed(texts: &[String]) -> Vec<&str> {
    texts.iter().map(String::as_str).collect()
}

/// Whether the headers that say who asks may go to `there` too.
fn shares(here: &Url, there: &Url) -> bool {
    let name = |url: &Url| url.host_and_port().0.to_ascii_lowercase();
    let (here, there) = (name(here), name(there));
    let is_under = || {
        let rest = there.strip_suffix(&here);
        !there.contains([':', '%']) && rest.is_some_and(|rest| rest.ends_with('.'))
    };
    here == there || is_under()
}

/// What a handshake that failed is to a program. With `to_proxy` it was with
/// the proxy, which is said first.
fn unshaken(broke: &Broke, to_proxy: bool) -> Parts {
    let says = || match to_proxy {
        true => format!("{TO_PROXY}{}", broke.text()),
        false => broke.text(),
    };
    match broke {
        Broke::NotTls {
            starts: [b'H', b'T', b'T', b'P', b'/'],
            ..
        } if !to_proxy => {
            let why = "http: server gave HTTP response to HTTPS client";
            parts(["Protocol", why])
        }
        Broke::Verification { .. } | Broke::NotTls { .. } => parts(["Tls", &says()]),
        broke if broke.is_late() => too_late(),
        _ => parts(["Protocol", &says()]),
    }
}

/// `send`: a request, those its redirects ask for, and the response at the
/// end of them.
struct Send {
    client: Shared<Client>,
    /// The program's request, and the one on its way.
    own: Hop,
    hop: Hop,
    /// How often the one on its way was tried again.
    tries: u32,
    /// How many were sent before it.
    before: i64,
    /// Whether a redirect took the body away, and those headers that say who
    /// asks.
    drops: bool,
    strips: bool,
    /// Whether the body is answered as it comes.
    streams: bool,
    most: i64,
    until: Option<Instant>,
    trace: Trace,
    /// The proxy it goes through, and the room for the connection that is
    /// being opened.
    via: Option<Shared<Url>>,
    seat: Option<Seat>,
    stage: At,
}

/// Where it stands.
enum At {
    Starts,
    /// It has no connection yet, and may have waited for one.
    Finds(Option<Ticket>),
    Dials(Away<Result<Wire, Refusal>>),
    /// The handshake, which is with the proxy or with the server.
    Shakes(Box<Shaking>, bool),
    /// The proxy is asked for the connection.
    Tunnels(Box<Tunnel>),
    /// The program looks at the proxy's answer.
    Judges(Shared<Line>, Box<Response>),
    /// The first chunk of the body is to come, which says whether there is one.
    Looks(Shared<Line>, bool, Chunks),
    Flies(Flown, bool),
    /// A server that did not look at the request is given a moment.
    Rests(Instant),
    /// The body of a redirect to this is read.
    Passes(Box<Exchange>, Box<Hop>, usize),
    Reads(Box<Exchange>, Vec<u8>),
    Over,
}

/// Go on, wait, or answer.
enum Go {
    On(At),
    Wait(At, Wants),
    Done(Result<Shared<Exchange>, Parts>),
}

impl Send {
    /// What the program gave to send, and who asks when the URL says that.
    fn headers(&self) -> Vec<String> {
        let mut headers = self.hop.headers.clone();
        if let Some(who) = basic(&self.hop.url) {
            if first(&headers, "Authorization").is_empty() {
                drop_header(&mut headers, "Authorization");
                headers.extend(["Authorization".to_owned(), who]);
            }
        }
        headers
    }

    /// The host that the server is told.
    fn host(&self) -> String {
        match &*self.hop.host {
            "" => self.hop.url.host.clone(),
            host => host.to_owned(),
        }
    }

    /// Why the request is not sent.
    fn unsent(&self, why: &str) -> Go {
        self.trace.event(&["WroteRequest", why]);
        Go::Done(Err(parts(["Protocol", why])))
    }

    /// Until when a body waits to be asked for, when it does.
    fn waits(&self, has_body: bool) -> Option<Instant> {
        let asks = has_body && has_word(first(&self.hop.headers, "Expect"), "100-continue");
        if !asks {
            return None;
        }
        self.trace.event(&["WaitContinue"]);
        Some(Instant::now() + self.client.transport.options.asks_within)
    }

    /// Whether the connection ends with it.
    fn closes(&self) -> bool {
        self.hop.closes || has_word(first(&self.hop.headers, "Connection"), "close")
    }

    /// Sends it over a connection of HTTP/2.
    fn share(&self, session: Shared<Session>, is_old: bool) -> Result<Go, Halt> {
        let (hop, options) = (&self.hop, &self.client.transport.options);
        let headers = self.headers();
        let (headers, trailers) = (borrowed(&headers), borrowed(&hop.trailers));
        let host = self.host();
        let asks = http2::Asks {
            method: &hop.method,
            url: &hop.url,
            host: &host,
            headers: &headers,
            trailers: &trailers,
            length: hop.length(),
            asks_for_gzip: options.asks_for_gzip
                && asks_for_gzip(&hop.outgoing(&headers, &trailers)),
        };
        let body = match &hop.content {
            Content::Stream(from) => Some(from.clone()),
            Content::Octets(octets) if !octets.is_empty() => Some(Reader::held("", octets)),
            // Trailers go after a body of nothing.
            _ => (!trailers.is_empty()).then(|| Reader::held("", &[])),
        };
        if self.closes() {
            session.close_after();
        }
        let trace = self.trace.clone();
        let flight = http2::Flight::new(session, &asks, body.map(Chunks::of), trace)?;
        Ok(match flight {
            Ok(mut flight) => {
                flight.wait_until(self.waits(asks.length != 0));
                Go::On(At::Flies(Flown::Two(Box::new(flight)), is_old))
            }
            Err(why) => self.unsent(&format!("http2: {why}")),
        })
    }

    /// Goes on when the server did not look at the request, for `why`, if it
    /// may be sent again.
    fn again(&mut self, why: String, is_whole: bool) -> Go {
        const MOST: u32 = 7;
        if self.tries >= MOST {
            return Go::Done(Err(parts(["Protocol", &why])));
        }
        if !is_whole && matches!(self.hop.content, Content::Stream(_)) {
            let why = format!(
                "http2: Transport: cannot retry err [{why}] after Request.Body was written; \
                 define Request.GetBody to avoid this error"
            );
            return Go::Done(Err(parts(["Protocol", &why])));
        }
        self.tries += 1;
        Go::On(match self.tries {
            1 => At::Starts,
            tries => At::Rests(Instant::now() + Duration::from_secs(1 << (tries - 2))),
        })
    }

    /// Sends the head over `line`, and starts on the body, of which `begun` is
    /// the start.
    fn fly(
        &self,
        line: Shared<Line>,
        is_old: bool,
        body: Option<(Chunks, Option<Vec<u8>>)>,
    ) -> Result<Go, Halt> {
        let (hop, options) = (&self.hop, &self.client.transport.options);
        let via = self
            .via
            .as_deref()
            .filter(|via| !is_socks(via) && !is_https(&hop.url));
        let headers = self.headers();
        let (headers, trailers) = (borrowed(&headers), borrowed(&hop.trailers));
        let mut out = hop.outgoing(&headers, &trailers);
        out.length = hop.length();
        let mut extra = String::new();
        if options.asks_for_gzip && asks_for_gzip(&out) {
            extra.push_str("Accept-Encoding: gzip\r\n");
        }
        let upgrades = has_word(first(&hop.headers, "Connection"), "upgrade");
        if !options.keeps_alive && !self.closes() && !upgrades {
            extra.push_str("Connection: close\r\n");
        }
        if let Some(who) = via.and_then(basic) {
            extra.push_str(&format!("Proxy-Authorization: {who}\r\n"));
        }
        let has_body = match (&hop.content, &body) {
            (_, Some((_, begun))) => begun.is_some(),
            (Content::Octets(octets), None) => !octets.is_empty(),
            _ => false,
        };
        let first_goes_ahead = out.frame(has_body);
        let host = self.host();
        let mut head = match request_head(&hop.url, &host, &out, via.is_some(), &extra) {
            Ok(head) => {
                self.trace.head(&head);
                head.into_bytes()
            }
            Err(why) => return Ok(self.unsent(&why)),
        };
        let rest = match (&hop.content, body) {
            _ if !has_body => Rest::Nothing,
            (Content::Octets(octets), None) => {
                match out.whole(octets, usize::from(first_goes_ahead)) {
                    Ok(octets) => Rest::Octets(octets),
                    // A long one is sent as far as it goes.
                    Err(why) => match head.len() + octets.len() > HELD {
                        false => return Ok(self.unsent(&why)),
                        true => {
                            let from = Chunks::of(Reader::held("", octets));
                            Rest::Stream(from, Shape::Exactly(out.length, 0))
                        }
                    },
                }
            }
            (_, Some((from, begun))) => {
                let begun = begun.unwrap_or_default();
                let shape = match out.is_chunked() {
                    true => {
                        let (ahead, more) =
                            begun.split_at(begun.len().min(usize::from(first_goes_ahead)));
                        head.extend([chunk(ahead), chunk(more)].concat());
                        Shape::Chunks(out.last())
                    }
                    false => Shape::Exactly(out.length, 0),
                };
                Rest::Stream(from, shape)
            }
            _ => Rest::Nothing,
        };
        let waits = self.waits(has_body);
        let most = options.head;
        let trace = self.trace.clone();
        let flight = Flight::new(line, head, rest, waits, most, hop.closes, trace);
        Ok(Go::On(At::Flies(Flown::One(Box::new(flight)), is_old)))
    }

    /// Starts over a connection that is open.
    fn over(&self, line: Shared<Line>, is_old: bool) -> Result<Go, Halt> {
        let Content::Stream(from) = &self.hop.content else {
            return self.fly(line, is_old, None);
        };
        let from = Chunks::of(from.clone());
        // Whether there is a body is looked at where there is rarely one.
        if rarely_has_body(&self.hop.method) && self.hop.length() < 0 {
            return Ok(Go::On(At::Looks(line, is_old, from)));
        }
        self.fly(line, is_old, Some((from, Some(Vec::new()))))
    }

    fn failed(&self, refusal: Refusal) -> Result<Parts, Halt> {
        Ok(match &refusal.parts[..] {
            [kind, ..] if kind == "Timeout" => too_late(),
            [kind, name, why, ..] if kind == "Dns" => parts(["Dns", name, why]),
            _ if self.via.is_some() => parts(["Protocol", &format!("{TO_PROXY}{}", refusal.text)]),
            _ => parts(["Connect", &self.hop.url.host, &refusal.text]),
        })
    }

    /// Which connections can carry it.
    fn place(&self) -> Result<String, Halt> {
        let scheme = &self.hop.url.scheme;
        let (host, port) = address(&self.hop.url);
        let mut there = format!("{scheme}://{host}:{port}");
        if self.upgrades() && is_https(&self.hop.url) {
            // It is not to share a connection of HTTP/2.
            there.push_str("|h1");
        }
        Ok(match &self.via {
            None => there,
            // One to a proxy that speaks HTTP carries a request to anywhere.
            Some(via) if !is_socks(via) && !is_https(&self.hop.url) => {
                format!("{}|{scheme}", via.format())
            }
            Some(via) => format!("{}|{there}", via.format()),
        })
    }

    /// Whether it asks for a WebSocket, which takes a connection of HTTP/1.
    fn upgrades(&self) -> bool {
        let headers = &self.hop.headers;
        has_word(first(headers, "Connection"), "upgrade")
            && first(headers, "Upgrade").eq_ignore_ascii_case("websocket")
    }

    /// Where its connection goes first.
    fn there(&self) -> &Url {
        self.via.as_deref().unwrap_or(&self.hop.url)
    }

    /// Goes on over a connection to the proxy, or to the server when there is
    /// none.
    fn reached(&mut self, line: Shared<Line>) -> Result<Go, Halt> {
        let Some(via) = self.via.clone() else {
            return self.ready(line);
        };
        let (host, port) = address(&self.hop.url);
        if is_socks(&via) {
            let tunnel = Tunnel::socks(line, &via, &host, &port);
            return Ok(Go::On(At::Tunnels(Box::new(tunnel))));
        }
        if !is_https(&self.hop.url) {
            return self.ready(line);
        }
        let options = &self.client.transport.options;
        let headers = &options.connect_headers;
        let to = format!("{host}:{port}");
        Ok(match Tunnel::http(line, &via, &to, headers, options.head) {
            Ok(tunnel) => Go::On(At::Tunnels(Box::new(tunnel))),
            Err(why) => Go::Done(Err(parts(["Protocol", &why]))),
        })
    }

    /// Goes on over a connection that the proxy opened to the server.
    fn through(&mut self, line: Shared<Line>) -> Result<Go, Halt> {
        match is_https(&self.hop.url) {
            true => Ok(Go::On(self.shake(line, false)?)),
            false => self.ready(line),
        }
    }

    /// Goes on over a new connection to the server.
    fn ready(&mut self, line: Shared<Line>) -> Result<Go, Halt> {
        if let Some(seat) = self.seat.take() {
            // It is new, so it has none.
            let _ = line.seat.set(seat);
        }
        let options = &self.client.transport.options;
        let is_http2 = match &line.tls {
            Some(facts) => facts.is_http2(),
            None => options.is_bare_http2,
        };
        if is_http2 {
            let session = Shared::new(Session::new(line, &options.http2)?);
            let pool = &self.client.transport.pool;
            return self.join(pool.share(&self.place()?, session));
        }
        self.trace.event(&["GotConnection", "false", "false", "0"]);
        self.over(line, false)
    }

    /// Goes on over a connection of HTTP/2.
    fn join(&self, session: Shared<Session>) -> Result<Go, Halt> {
        let is_old = session.was_used();
        let idle = session.idle().filter(|_| is_old);
        let time = idle.unwrap_or_default().as_nanos().to_string();
        let (is_reused, was_idle) = (is_old.to_string(), idle.is_some().to_string());
        self.trace
            .event(&["GotConnection", &is_reused, &was_idle, &time]);
        self.share(session, is_old)
    }

    /// Goes on when the proxy answered `response`, which the program has seen.
    fn judged(&mut self, line: Shared<Line>, response: &Response) -> Result<Go, Halt> {
        if response.status == 200 {
            return self.through(line);
        }
        line.close();
        let why = response
            .said
            .split_once(' ')
            .map_or("unknown status code", |(_, why)| why);
        Ok(Go::Done(Err(parts(["Protocol", why]))))
    }

    /// The handshake over a connection that is open, `first` with the end that
    /// it was dialed to.
    fn shake(&self, line: Shared<Line>, first: bool) -> Result<At, Halt> {
        let client = &self.client.transport;
        if client.options.shakes > 0 {
            let until = wall_clock().saturating_add(client.options.shakes);
            line.until(Way::Read, until);
            line.until(Way::Write, until);
        }
        let (host, _) = address(if first { self.there() } else { &self.hop.url });
        self.trace.event(&["TlsStart"]);
        let protocols = match first && self.via.is_some() {
            true => client.tls.http_protocols(true, false),
            // A WebSocket names none.
            false if self.upgrades() => Vec::new(),
            false => {
                let options = &client.options;
                client
                    .tls
                    .http_protocols(options.speaks_http1, options.speaks_http2)
            }
        };
        let shaking = Shaking::client(line, &client.tls, &host, protocols)?;
        Ok(At::Shakes(Box::new(shaking), first))
    }

    /// What comes after the head of a response.
    fn arrived(&mut self, flight: Flown, response: Response, place: String) -> Result<Go, Halt> {
        let (status, head) = (response.status, &response.head);
        let mut headers = flat(&head.headers);
        let is_zipped = {
            let (sent, trailers) = (borrowed(&self.hop.headers), borrowed(&self.hop.trailers));
            let asked = self.client.transport.options.asks_for_gzip
                && asks_for_gzip(&self.hop.outgoing(&sent, &trailers));
            let encoding = first(&headers, "Content-Encoding");
            asked && head.length != 0 && encoding.eq_ignore_ascii_case("gzip")
        };
        if is_zipped {
            drop_header(&mut headers, "Content-Encoding");
            drop_header(&mut headers, "Content-Length");
        }
        let exchange = Exchange {
            status,
            said: response.said.clone(),
            version: head.version,
            length: if is_zipped { -1 } else { head.length },
            is_zipped,
            chunked: head.chunked,
            closes: head.closes,
            url: self.hop.url.format(),
            read: OnceLock::new(),
            tls: tls::state(flight.line()),
            client: self.client.transport.clone(),
            trace: self.trace.clone(),
            place,
            arriving: Mutex::new(Some(flight.arrive(&response, is_zipped))),
            trailers: Mutex::default(),
            headers,
        };
        // One with no body is done with its connection.
        let is_over = locked(&exchange.arriving)
            .as_ref()
            .is_some_and(Arriving::is_over);
        if is_over {
            exchange.end();
        }
        let jar = self.client.jar.clone();
        let given = match &jar {
            Some(_) => cookie::given(values(&exchange.headers, "Set-Cookie")),
            None => Vec::new(),
        };
        if let Some(jar) = &jar {
            jar.set(&self.hop.site(), &given);
        }
        let location = first(&exchange.headers, "Location").to_owned();
        let next = match self.hop.follow(status, &self.own.content) {
            Some((method, drops)) if !location.is_empty() => {
                self.drops |= drops;
                self.own.drop_cookies(&given);
                match self.next(method, &location)? {
                    Ok(next) => Some(next),
                    Err(why) => {
                        exchange.end();
                        return Ok(Go::Done(Err(why)));
                    }
                }
            }
            _ => None,
        };
        let Some(next) = next.filter(|_| self.client.transport.options.redirects.is_some()) else {
            return Ok(match self.streams {
                true => Go::Done(Ok(Shared::new(exchange))),
                false => Go::On(At::Reads(Box::new(exchange), Vec::new())),
            });
        };
        let left = if exchange.length > PASSED as i64 {
            0
        } else {
            PASSED
        };
        Ok(Go::On(At::Passes(Box::new(exchange), Box::new(next), left)))
    }

    /// The request that a redirect to `location` asks for.
    fn next(&mut self, method: String, location: &str) -> Result<Result<Hop, Parts>, Halt> {
        let (own, last) = (&self.own, &self.hop);
        let to = match Url::parse(location, false) {
            Ok(to) => to,
            Err(why) => {
                let at = nomi_text::quote::quote(location.as_bytes());
                let why = format!("failed to parse Location header {at}: parse {at}: {why}");
                return Ok(Err(parts(["Protocol", &why])));
            }
        };
        let url = last.url.resolve(&to).in_ascii();
        let has_own_host = !last.host.is_empty() && last.host != last.url.host;
        let host = match has_own_host && to.scheme.is_empty() {
            true => last.host.clone(),
            false => String::new(),
        };
        self.strips |= own.url.host != url.host && !shares(&own.url, &url);
        let mut headers = own.headers.clone();
        let who = [
            "Authorization",
            "Www-Authenticate",
            "Cookie",
            "Cookie2",
            "Proxy-Authorization",
            "Proxy-Authenticate",
        ];
        let what = [
            "Content-Encoding",
            "Content-Language",
            "Content-Location",
            "Content-Type",
        ];
        let who = who.iter().filter(|_| self.strips);
        for name in who.chain(what.iter().filter(|_| self.drops)) {
            drop_header(&mut headers, name);
        }
        let is_less = last.url.scheme == "https" && url.scheme == "http";
        if !is_less && first(&headers, "Referer").is_empty() {
            let mut from = last.url.clone();
            from.user = None;
            drop_header(&mut headers, "Referer");
            headers.extend(["Referer".to_owned(), from.format()]);
        }
        Ok(Ok(Hop {
            method,
            url,
            host,
            headers,
            trailers: Vec::new(),
            content: match self.drops {
                true => Content::Nothing,
                false => own.content.clone(),
            },
            length: if self.drops { 0 } else { own.length },
            closes: false,
        }))
    }

    fn step(&mut self, cx: &mut dyn Context, at: At, answer: Option<&Value>) -> Result<Go, Halt> {
        let waker = &cx.waker();
        Ok(match at {
            At::Starts => {
                if let Some(why) = self.hop.is_wrong() {
                    return Ok(Go::Done(Err(why)));
                }
                let options = &self.client.transport.options;
                self.via = None;
                if options.unix_socket.is_empty() {
                    let (host, port) = address(&self.hop.url);
                    let bare = host.trim_start_matches('[').trim_end_matches(']');
                    match options.proxy.of(&self.hop.url, bare, &port) {
                        Ok(via) => self.via = via,
                        Err(why) => return Ok(Go::Done(Err(parts(["Protocol", &why])))),
                    }
                }
                let (host, port) = address(self.there());
                self.trace
                    .event(&["GetConnection", &format!("{host}:{port}")]);
                Go::On(At::Finds(None))
            }
            At::Finds(ticket) => {
                let pool = &self.client.transport.pool;
                let wait = pool.wait(waker);
                match pool.find(&self.place()?, ticket) {
                    Found::Idle(line, idle) => {
                        let idle = idle.as_nanos().to_string();
                        self.trace.event(&["GotConnection", "true", "true", &idle]);
                        return self.over(line, true);
                    }
                    Found::Shared(session) => return self.join(session),
                    Found::Full(ticket) => {
                        return Ok(Go::Wait(At::Finds(Some(ticket)), Wants::Outside(wait)))
                    }
                    Found::Room(seat) => self.seat = seat,
                }
                let (host, port) = address(self.there());
                let (network, address) = match &*self.client.transport.options.unix_socket {
                    "" => ("tcp", format!("{host}:{port}")),
                    path => ("unix", path.to_owned()),
                };
                let how = Dialing::traced(DIALS, self.trace.clone());
                Go::On(At::Dials(Away::start(move || {
                    dial(network, &address, &how)
                })?))
            }
            At::Dials(away) => match away.turn(cx)? {
                Turn::Wait(wants) => Go::Wait(At::Dials(away), wants),
                Turn::Done(Ok(wire)) if is_https(self.there()) => {
                    Go::On(self.shake(Line::new(wire, None), true)?)
                }
                Turn::Done(Ok(wire)) => self.reached(Line::new(wire, None))?,
                Turn::Done(Err(refusal)) => Go::Done(Err(self.failed(refusal)?)),
            },
            At::Shakes(mut shaking, first) => match shaking.go(cx, waker, answer)? {
                Turn::Wait(wants) => Go::Wait(At::Shakes(shaking, first), wants),
                Turn::Done(Ok(line)) => {
                    line.until(Way::Read, 0);
                    line.until(Way::Write, 0);
                    self.trace.with(|| tls::shaken(Ok(&line)));
                    match first {
                        true => self.reached(line)?,
                        false => self.ready(line)?,
                    }
                }
                Turn::Done(Err(broke)) => {
                    shaking.under().close();
                    self.trace.with(|| {
                        tls::shaken(Err(&match broke.is_late() {
                            true => "net/http: TLS handshake timeout".to_owned(),
                            false => broke.text(),
                        }))
                    });
                    let to_proxy = first && self.via.is_some();
                    Go::Done(Err(unshaken(&broke, to_proxy)))
                }
            },
            At::Tunnels(mut tunnel) => match tunnel.go() {
                None => {
                    let wait = tunnel.wait(waker);
                    Go::Wait(At::Tunnels(tunnel), Wants::Outside(wait))
                }
                Some(Ok(None)) => self.through(tunnel.line)?,
                Some(Ok(Some(response))) => {
                    let line = tunnel.line;
                    let options = &self.client.transport.options;
                    let (Some(looks), Some(via)) = (&options.on_connect, &self.via) else {
                        return self.judged(line, &response);
                    };
                    let args = vec![
                        via.format().answer(),
                        response.status.answer(),
                        flat(&response.head.headers).answer(),
                    ];
                    let call = Wants::Call(looks.clone(), args);
                    Go::Wait(At::Judges(line, Box::new(response)), call)
                }
                Some(Err(closed)) => {
                    tunnel.line.close();
                    Go::Done(Err(match closed {
                        Closed::Late => too_late(),
                        Closed::Said(why) => parts(["Protocol", &why]),
                    }))
                }
            },
            At::Judges(line, response) => {
                let reason = answer.and_then(<&str>::read);
                match reason.ok_or_else(|| Halt::malformed("a verdict that is no String"))? {
                    "" => self.judged(line, &response)?,
                    reason => {
                        line.close();
                        Go::Done(Err(parts(["Protocol", reason])))
                    }
                }
            }
            At::Looks(line, is_old, mut from) => match from.next(cx, 1 << 16, answer)? {
                Turn::Wait(wants) => Go::Wait(At::Looks(line, is_old, from), wants),
                Turn::Done(Ok(begun)) => self.fly(line, is_old, Some((from, begun)))?,
                Turn::Done(Err(error)) => {
                    let mut go = self.fly(line, is_old, Some((from, Some(Vec::new()))))?;
                    if let Go::On(At::Flies(Flown::One(flight), _)) = &mut go {
                        flight.rest = Rest::Broken(error);
                    }
                    go
                }
            },
            At::Flies(mut flight, is_old) => {
                let wants = flight.send(cx, answer)?;
                match flight.head(&self.hop.method) {
                    Ok(Some(response)) => {
                        let place = self.place()?;
                        return self.arrived(flight, response, place);
                    }
                    Err(Lost::Early(_)) if is_old && self.hop.is_replayable() => {
                        return Ok(Go::On(At::Starts));
                    }
                    Err(Lost::Unsent(why)) => return Ok(self.again(why, true)),
                    Err(Lost::Refused(why)) => return Ok(self.again(why, false)),
                    Err(Lost::Early(why) | Lost::Failed(why)) => {
                        return Ok(Go::Done(Err(parts(["Protocol", &why]))));
                    }
                    Ok(None) => {}
                }
                let time = self.client.transport.options.head_time;
                let until = time.zip(flight.sent_at());
                let until = until.and_then(|(time, at)| at.checked_add(time));
                if until.is_some_and(|until| Instant::now() >= until) {
                    return Ok(Go::Done(Err(too_late())));
                }
                let wants = wants.unwrap_or_else(|| Wants::Outside(flight.wait(waker).by(until)));
                Go::Wait(At::Flies(flight, is_old), wants)
            }
            At::Rests(until) if Instant::now() < until => {
                Go::Wait(At::Rests(until), Wants::Outside(Outside::at(Some(until))))
            }
            At::Rests(_) => Go::On(At::Starts),
            At::Passes(exchange, next, left) => {
                let more = match left {
                    0 => Turn::Done(Ok(Vec::new())),
                    _ => exchange.more(cx, answer)?,
                };
                match more {
                    Turn::Wait(wants) => Go::Wait(At::Passes(exchange, next, left), wants),
                    Turn::Done(Ok(octets)) if !octets.is_empty() && octets.len() < left => {
                        let left = left - octets.len();
                        Go::On(At::Passes(exchange, next, left))
                    }
                    Turn::Done(_) => {
                        exchange.end();
                        self.before += 1;
                        let most = self.client.transport.options.redirects.unwrap_or_default();
                        if self.before > most {
                            let sent = self.before.to_string();
                            return Ok(Go::Done(Err(parts(["TooManyRedirects", &sent]))));
                        }
                        self.hop = next.with_cookies(self.client.jar.as_deref());
                        self.tries = 0;
                        Go::On(At::Starts)
                    }
                }
            }
            At::Reads(exchange, mut read) => match exchange.more(cx, answer)? {
                Turn::Wait(wants) => Go::Wait(At::Reads(exchange, read), wants),
                Turn::Done(Err(error)) => {
                    let arriving = locked(&exchange.arriving);
                    let why = arriving.as_ref().map(|arriving| arriving.says(&error));
                    Go::Done(Err(parts(["Protocol", &why.unwrap_or_default()])))
                }
                Turn::Done(Ok(octets)) if octets.is_empty() => {
                    exchange.end();
                    // It is read this once.
                    let _ = exchange.read.set(Bytes::from(&read[..]));
                    Go::Done(Ok(Shared::new(*exchange)))
                }
                Turn::Done(Ok(octets)) => {
                    read.extend(octets);
                    let most = usize::try_from(self.most).unwrap_or(usize::MAX);
                    if read.len() > most {
                        let why = parts(["BodyTooLarge", &self.most.to_string()]);
                        return Ok(Go::Done(Err(why)));
                    }
                    Go::On(At::Reads(exchange, read))
                }
            },
            At::Over => return Err(Halt::malformed("a request that is over")),
        })
    }
}

impl Send {
    /// The program's request `own`, which has not started. Its body is
    /// answered whole.
    fn new(
        client: Shared<Client>,
        own: Hop,
        within: Option<Duration>,
        trace: Trace,
    ) -> Result<Send, Halt> {
        let jar = client.jar.clone();
        Ok(Send {
            client,
            hop: own.clone().with_cookies(jar.as_deref()),
            own,
            tries: 0,
            before: 0,
            drops: false,
            strips: false,
            streams: false,
            most: i64::MAX,
            until: within.and_then(|time| Instant::now().checked_add(time)),
            trace,
            via: None,
            seat: None,
            stage: At::Starts,
        })
    }

    /// Goes on until there is a response, or why there is none, or it has to
    /// wait.
    fn turn(
        &mut self,
        cx: &mut dyn Context,
        mut answer: Option<&Value>,
    ) -> Result<Turn<Result<Shared<Exchange>, Parts>>, Halt> {
        loop {
            if self.until.is_some_and(|until| Instant::now() >= until) {
                self.stage = At::Over;
                return Ok(Turn::Done(Err(too_late())));
            }
            let at = std::mem::replace(&mut self.stage, At::Over);
            match self.step(cx, at, answer.take())? {
                Go::On(at) => self.stage = at,
                Go::Wait(at, wants) => {
                    self.stage = at;
                    return Ok(Turn::Wait(match wants {
                        Wants::Outside(wait) => Wants::Outside(wait.by(self.until)),
                        wants => wants,
                    }));
                }
                Go::Done(done) => return Ok(Turn::Done(done)),
            }
        }
    }
}

impl Operation for Send {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        Ok(match self.turn(cx, answer)? {
            Turn::Done(done) => Turn::Done(Tried(done).answer()),
            Turn::Wait(wants) => Turn::Wait(wants),
        })
    }
}

/// `http/host`'s `Exchange`: a response, and its body as it comes or as it
/// was read.
struct Exchange {
    status: i64,
    /// The status as the server said it, its reason too.
    said: String,
    version: (i64, i64),
    headers: Vec<String>,
    /// How long its body is, or -1 when that is not known.
    length: i64,
    /// Whether its body came compressed, which its headers do not say.
    is_zipped: bool,
    chunked: bool,
    closes: bool,
    /// Where the last request went.
    url: String,
    read: OnceLock<Bytes>,
    /// What is known of its connection, when that is TLS.
    tls: Option<Vec<Vec<String>>>,
    client: Shared<Transport>,
    trace: Trace,
    place: String,
    /// `None` when its body is over.
    arriving: Mutex<Option<Arriving>>,
    trailers: Mutex<Vec<String>>,
}

impl Opaque for Exchange {
    fn type_name(&self) -> &str {
        "http/host.Exchange"
    }
}

impl Exchange {
    /// The next octets of its body, or none at the end.
    fn more(
        &self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<std::io::Result<Vec<u8>>>, Halt> {
        match &mut *locked(&self.arriving) {
            None => Ok(Turn::Done(Ok(Vec::new()))),
            Some(arriving) => arriving.next(cx, answer),
        }
    }

    /// Ends its body, and keeps the connection when it can carry another
    /// request.
    fn end(&self) {
        let Some(mut arriving) = locked(&self.arriving).take() else {
            return;
        };
        if self.length <= DROPPED as i64 {
            arriving.drain(DROPPED);
        }
        // Trailers that are no text are dropped.
        *locked(&self.trailers) = arriving.trailers();
        if let Some(line) = arriving.home() {
            match self.client.pool.keep(&self.place, line) {
                Ok(()) => self.trace.event(&["PutIdleConnection", ""]),
                Err(Some(why)) => self.trace.event(&["PutIdleConnection", why]),
                Err(None) => {}
            }
        }
    }
}

/// The body of a response as the program reads it.
struct Reads(Shared<Exchange>);

impl Stage for Reads {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        Ok(match self.0.more(cx, answer)? {
            Turn::Wait(wants) => Turn::Wait(wants),
            Turn::Done(Ok(octets)) if octets.is_empty() => {
                self.0.end();
                Turn::Done(Ok(None))
            }
            Turn::Done(Ok(octets)) => Turn::Done(Ok(Some(octets))),
            Turn::Done(Err(error)) => Turn::Done(Err(IoError::of("read", RESPONSE, &error))),
        })
    }
}

/// A program that closes the reader is done with the response.
impl Drop for Reads {
    fn drop(&mut self) {
        self.0.end();
    }
}

fn owned(texts: Vec<&str>) -> Vec<String> {
    texts.into_iter().map(str::to_owned).collect()
}

fn new_client(a: &[Value]) -> Result<Reply, Halt> {
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let time = |at| Ok::<_, Halt>(Some(int(at)?).filter(|&n| n > 0).map(nanoseconds));
    let count = |at| Ok::<_, Halt>(usize::try_from(int(at)?).unwrap_or(0));
    // Without a word from the program it is HTTP/1, and HTTP/2 when that is
    // wanted too.
    let protocols: Vec<bool> = match argument(a, 19)? {
        true => argument(a, 18)?,
        false => vec![true, argument(a, 17)?],
    };
    let speaks = |at: usize| protocols.get(at) == Some(&true);
    let numbers: Vec<&Int> = argument(a, 20)?;
    let numbers: Vec<i64> = numbers.into_iter().map(Int::saturated).collect();
    let flags: Vec<bool> = argument(a, 21)?;
    let head = match int(14)? {
        0 => HEAD,
        head => head,
    };
    let options = Options {
        timeout: time(0)?,
        redirects: Some(int(1)?).filter(|&n| n >= 0),
        proxy: match int(2)? {
            0 => Proxy::Environment,
            2 => {
                let url: &str = argument(a, 3)?;
                let at = nomi_text::quote::quote(url.as_bytes());
                let wrong =
                    |why| fault(format!("http: the proxy URL is invalid: parse {at}: {why}"));
                let proxy = Url::parse(url, false).map_err(wrong)?;
                Proxy::Given(Shared::new(proxy.in_ascii()))
            }
            _ => Proxy::None,
        },
        connect_headers: owned(with_agent(argument(a, 22)?)),
        on_connect: match argument(a, 24)? {
            true => Some(argument::<&Value>(a, 23)?.clone()),
            false => None,
        },
        unix_socket: argument::<&str>(a, 4)?.to_owned(),
        keeps_alive: argument(a, 6)?,
        asks_for_gzip: argument(a, 7)?,
        idle: count(8)?,
        idle_per_host: match int(9)? {
            0 => 2,
            _ => count(9)?,
        },
        open_per_host: count(10)?,
        idle_time: time(11)?,
        head_time: time(12)?,
        asks_within: nanoseconds(int(13)?),
        shakes: int(5)?,
        head: usize::try_from(head).unwrap_or(0),
        speaks_http1: speaks(0),
        speaks_http2: speaks(1),
        is_bare_http2: speaks(2) && !speaks(0),
        http2: http2::Limits::of(&numbers, &flags, false, head),
    };
    answer(Shared::new(Client::new(
        Shared::new(options),
        TlsConfig::usual(),
    )))
}

fn nanoseconds(time: i64) -> Duration {
    Duration::from_nanos(time.max(0).unsigned_abs())
}

/// The one client of a program that makes none, with std's own options.
fn default_client() -> Shared<Client> {
    static CLIENT: OnceLock<Shared<Client>> = OnceLock::new();
    let options = || Options {
        timeout: Some(Duration::from_secs(30)),
        redirects: Some(10),
        proxy: Proxy::Environment,
        connect_headers: owned(with_agent(Vec::new())),
        on_connect: None,
        unix_socket: String::new(),
        keeps_alive: true,
        asks_for_gzip: true,
        idle: 100,
        idle_per_host: 2,
        open_per_host: 0,
        idle_time: Some(Duration::from_secs(90)),
        head_time: None,
        asks_within: Duration::from_secs(1),
        shakes: 10_000_000_000,
        head: HEAD as usize,
        speaks_http1: true,
        speaks_http2: true,
        is_bare_http2: false,
        http2: http2::Limits::of(&[], &[], false, HEAD),
    };
    let made =
        CLIENT.get_or_init(|| Shared::new(Client::new(Shared::new(options()), TlsConfig::usual())));
    made.clone()
}

/// The URL that a request names.
fn asked(target: &str) -> Result<Url, Parts> {
    let url = Url::parse(target, false);
    let mut url = url.map_err(|why| parts(["InvalidUrl", target, &why]))?;
    if url.host.ends_with(':') {
        url.host.pop();
    }
    Ok(url.in_ascii())
}

/// Asks for `url` with GET and std's own options, and waits here for the
/// response at the end of its redirects.
pub(crate) fn get(
    cx: &mut dyn Context,
    url: &str,
    within: Duration,
) -> Result<Result<Page, Parts>, Halt> {
    let own = Hop {
        method: "GET".to_owned(),
        url: match asked(url) {
            Ok(url) => url,
            Err(why) => return Ok(Err(why)),
        },
        host: String::new(),
        headers: owned(with_agent(Vec::new())),
        trailers: Vec::new(),
        content: Content::Nothing,
        length: 0,
        closes: false,
    };
    let mut send = Send::new(default_client(), own, Some(within), Trace(None))?;
    let mut answer = None;
    loop {
        match send.turn(cx, answer)? {
            Turn::Wait(wants) => match wants.outside() {
                Ok(wait) => match wait.until {
                    Some(at) => park_timeout(at.saturating_duration_since(Instant::now())),
                    None => park(),
                },
                Err(_) => return Err(Halt::malformed("a request with no program asks for one")),
            },
            Turn::Done(done) => {
                return Ok(done.map(|exchange| Page {
                    code: u16::try_from(exchange.status).unwrap_or(0),
                    status: exchange.said.clone(),
                    url: exchange.url.clone(),
                    body: exchange.read.get().map_or(Vec::new(), |x| x.to_vec()),
                }))
            }
        }
        answer = Some(&Value::Unit);
    }
}

fn send(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let client: Shared<Client> = argument(a, 0)?;
    let (method, target): (&str, &str) = (argument(a, 1)?, argument(a, 2)?);
    let refused = |why| answer(Tried::<(), _>(Err(why)));
    let method = if method.is_empty() { "GET" } else { method };
    if !is_token(method) {
        let method = nomi_text::quote::quote(method.as_bytes());
        let why = format!("net/http: invalid method {method}");
        return refused(parts(["InvalidRequest", &why]));
    }
    let url = match asked(target) {
        Ok(url) => url,
        Err(why) => return refused(why),
    };
    let kind = int(4)?;
    let input: Option<Shared<Reader>> = argument(a, 6)?;
    let data: &[u8] = argument(a, 5)?;
    let given = int(7)?;
    let (content, length) = match (kind, input) {
        (1, _) => (Content::Octets(Bytes::from(data)), data.len() as i64),
        (2, Some(from)) => (Content::Stream(from), -1),
        _ => (Content::Nothing, 0),
    };
    let own = Hop {
        method: method.to_owned(),
        url,
        host: argument::<&str>(a, 8)?.to_owned(),
        headers: owned(with_agent(argument(a, 3)?)),
        trailers: owned(argument(a, 10)?),
        content,
        length: if given >= 0 { given } else { length },
        closes: argument(a, 9)?,
    };
    let most = match int(12)? {
        ..=-1 => i64::MAX,
        most => most,
    };
    let within = client.transport.options.timeout;
    let send = Send {
        streams: argument(a, 11)?,
        most,
        ..Send::new(client, own, within, Trace(argument(a, 13)?))?
    };
    begin(cx, send)
}

fn exchange(a: &[Value]) -> Result<Shared<Exchange>, Halt> {
    argument(a, 0)
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.new_client" => |_, a| new_client(a),
        "http/host.with_tls" => |_, a| {
            let client: Shared<Client> = argument(a, 0)?;
            let options = client.transport.options.clone();
            answer(Shared::new(Client {
                jar: client.jar.clone(),
                ..Client::new(options, argument(a, 1)?)
            }))
        },
        "http/host.with_jar" => |_, a| {
            let client: Shared<Client> = argument(a, 0)?;
            answer(Shared::new(Client {
                transport: client.transport.clone(),
                jar: Some(argument(a, 1)?),
            }))
        },
        "http/host.default_client" => |_, _| answer(default_client()),
        "http/host.close_idle" => |_, a| {
            let client: Shared<Client> = argument(a, 0)?;
            client.transport.pool.close();
            answer(())
        },
        "http/host.send" => send,
        "http/host.status" => |_, a| answer(exchange(a)?.status),
        "http/host.protocol" => |_, a| {
            let (major, minor) = exchange(a)?.version;
            answer(vec![major, minor])
        },
        "http/host.headers" => |_, a| answer(exchange(a)?.headers.clone()),
        "http/host.trailers" => |_, a| answer(locked(&exchange(a)?.trailers).clone()),
        "http/host.body_bytes" => |_, a| {
            let read = exchange(a)?.read.get().cloned();
            answer(read.unwrap_or_else(|| Bytes::from(&[][..])))
        },
        "http/host.body_reader" => |_, a| {
            let exchange = exchange(a)?;
            answer(match exchange.read.get() {
                Some(read) => Reader::held(RESPONSE, read),
                None => Reader::through(RESPONSE, Reads(exchange)),
            })
        },
        "http/host.close_body" => |_, a| {
            exchange(a)?.end();
            answer(())
        },
        "http/host.content_length" => |_, a| answer(exchange(a)?.length),
        "http/host.transfer_encoding" => |_, a| {
            let chunked = exchange(a)?.chunked;
            answer(chunked.then_some("chunked").into_iter().collect::<Vec<_>>())
        },
        "http/host.closes?" => |_, a| answer(exchange(a)?.closes),
        "http/host.uncompressed?" => |_, a| answer(exchange(a)?.is_zipped),
        "http/host.final_url" => |_, a| answer(&*exchange(a)?.url),
        "http/host.exchange_tls" => |_, a| answer(exchange(a)?.tls.clone()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    use super::*;
    use crate::testing::{shown, Caller};

    /// A server of one connection that gives each request the next of these
    /// answers and then closes, and the heads it was sent.
    fn serves<T: AsRef<[u8]>>(answers: &[T]) -> (String, JoinHandle<Vec<String>>) {
        let answers: Vec<Vec<u8>> = answers.iter().map(|a| a.as_ref().to_vec()).collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap().to_string();
        let heads = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let answers = answers.iter().map(|answer| {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut octet = [0];
                    stream.read_exact(&mut octet).unwrap();
                    head.extend(octet);
                }
                stream.write_all(answer).unwrap();
                String::from_utf8(head).unwrap()
            });
            answers.collect()
        });
        (at, heads)
    }

    #[test]
    fn a_page_is_got_for_no_program() {
        let within = Duration::from_secs(10);
        let (at, heads) = serves(&[
            "HTTP/1.1 302 Found\r\nLocation: /there\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 404 Not Here\r\nContent-Length: 2\r\n\r\nno",
        ]);
        let page =
            crate::get(&format!("http://{at}/here"), within).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (page.code, &*page.status, &*page.body),
            (404, "404 Not Here", &b"no"[..])
        );
        let heads = heads.join().unwrap();
        assert!(heads[0].starts_with("GET /here HTTP/1.1\r\n"), "{heads:?}");
        assert!(heads[1].starts_with("GET /there HTTP/1.1\r\n"), "{heads:?}");
        assert!(crate::get("nothing", within).is_err());
        let silent = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = silent.local_addr().unwrap();
        let late = crate::get(&format!("http://{at}/"), Duration::from_millis(50));
        assert_eq!(late.err().as_deref(), Some("no answer within 0 seconds"));
    }

    fn get(caller: &mut Caller, url: &str, most: i64) -> Value {
        ask(caller, url, most, false)
    }

    fn ask(caller: &mut Caller, url: &str, most: i64, streams: bool) -> Value {
        let client = caller.call("http/host.default_client", &[]);
        ask_of(caller, client, url, Vec::new(), most, streams)
    }

    /// A client with this proxy, if any, and at most so many connections to a
    /// place.
    fn made(caller: &mut Caller, proxy: Option<&str>, most: i64) -> Value {
        let int = |n: i64| n.answer();
        let none = Vec::<&str>::new;
        let mut args = vec![int(5_000_000_000), int(10)];
        args.extend([
            int(if proxy.is_some() { 2 } else { 1 }),
            proxy.unwrap_or("").answer(),
        ]);
        args.extend(["".answer(), int(0), true.answer(), true.answer()]);
        args.extend([int(100), int(2), int(most)]);
        args.extend([0, 0, 1_000_000_000, 0, 0, 0].map(int));
        args.extend([true.answer(), Vec::<bool>::new().answer(), false.answer()]);
        args.extend([Vec::<i64>::new().answer(), Vec::<bool>::new().answer()]);
        args.extend([none().answer(), ().answer(), false.answer()]);
        args.extend([().answer(), false.answer()]);
        caller.call("http/host.new_client", &args)
    }

    fn ask_of(
        caller: &mut Caller,
        client: Value,
        url: &str,
        headers: Vec<&str>,
        most: i64,
        streams: bool,
    ) -> Value {
        let args = args_of(client, url, headers, most, streams, None);
        caller.call("http/host.send", &args)
    }

    fn args_of(
        client: Value,
        url: &str,
        headers: Vec<&str>,
        most: i64,
        streams: bool,
        tracer: Option<Value>,
    ) -> [Value; 14] {
        let nothing = Vec::<&str>::new;
        [
            client,
            "".answer(),
            url.answer(),
            headers.answer(),
            0_i64.answer(),
            Bytes::from(&[][..]).answer(),
            None::<()>.answer(),
            (-1_i64).answer(),
            "".answer(),
            false.answer(),
            nothing().answer(),
            streams.answer(),
            most.answer(),
            tracer.answer(),
        ]
    }

    #[test]
    fn a_tracer_is_told_of_each_step() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        let hint = format!("HTTP/1.1 103 Early Hints\r\nX-A: 1\r\n\r\n{ok}");
        let (at, _) = serves(&[ok, &hint]);
        let mut caller = Caller::default();
        let client = made(&mut caller, None, 0);
        let mut events = Vec::new();
        for _ in 0..2 {
            let tracer = caller.call("http/host.new_tracer", &[]);
            let headers = vec!["X-B", "2", "X-B", "1"];
            let url = format!("http://{at}/");
            let args = args_of(
                client.clone(),
                &url,
                headers,
                -1,
                false,
                Some(tracer.clone()),
            );
            exchange_of(&caller.call("http/host.send", &args));
            events.push(shown(&caller.call("http/host.tracer_events", &[tracer])));
        }
        let head = format!(
            "[[\"WroteHeader\", \"Host\", \"{at}\"]], \
             [[\"WroteHeader\", \"User-Agent\", \"nomi\"]], \
             [[\"WroteHeader\", \"X-B\", \"2\", \"1\"]], \
             [[\"WroteHeader\", \"Accept-Encoding\", \"gzip\"]], \
             [[\"WroteHeaders\"]], [[\"WroteRequest\", \"\"]], [[\"FirstResponseByte\"]]"
        );
        let first = format!(
            "[[[\"GetConnection\", \"{at}\"]], [[\"ConnectStart\", \"tcp\", \"{at}\"]], \
             [[\"ConnectDone\", \"tcp\", \"{at}\", \"\"]], \
             [[\"GotConnection\", \"false\", \"false\", \"0\"]], {head}, \
             [[\"PutIdleConnection\", \"\"]]]"
        );
        assert_eq!(events[0], first);
        let got = "[[\"GotConnection\", \"true\", \"true\", \"";
        assert!(events[1].contains(got), "{}", events[1]);
        assert!(!events[1].contains("Connect\""), "{}", events[1]);
        let hinted = "[[\"Informational\", \"103\", \"X-A\", \"1\"]]";
        assert!(events[1].contains(hinted), "{}", events[1]);
    }

    #[test]
    fn a_proxy_is_sent_the_whole_url_or_a_connect() {
        let mut caller = Caller::default();
        let (at, heads) = serves(&["HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"]);
        let client = made(&mut caller, Some(&format!("http://ann:pw@{at}")), 0);
        let sent = ask_of(
            &mut caller,
            client,
            "http://a.test/x?y",
            Vec::new(),
            -1,
            false,
        );
        exchange_of(&sent);
        let head = heads.join().unwrap().remove(0);
        assert!(head.starts_with("GET http://a.test/x?y HTTP/1.1\r\nHost: a.test\r\n"));
        assert!(
            head.contains("\r\nProxy-Authorization: Basic YW5uOnB3\r\n"),
            "{head}"
        );
        let (at, heads) = serves(&["HTTP/1.1 407 Not You\r\n\r\n"]);
        let client = made(&mut caller, Some(&format!("http://{at}")), 0);
        let sent = ask_of(
            &mut caller,
            client,
            "https://a.test/",
            Vec::new(),
            -1,
            false,
        );
        assert_eq!(shown(&sent), "Err([\"Protocol\", \"Not You\"])");
        let head = heads.join().unwrap().remove(0);
        let want = "CONNECT a.test:443 HTTP/1.1\r\nHost: a.test:443\r\nUser-Agent: nomi\r\n\r\n";
        assert_eq!(head, want);
    }

    #[test]
    fn a_request_waits_when_a_place_has_its_connections() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let (at, heads) = serves(&[ok, ok, ok]);
        let url = format!("http://{at}/");
        let mut caller = Caller::default();
        let client = made(&mut caller, None, 1);
        let first = ask_of(&mut caller, client.clone(), &url, Vec::new(), -1, true);
        let first = exchange_of(&first);
        let ask = |caller: &mut Caller| {
            let args = args_of(client.clone(), &url, Vec::new(), -1, false, None);
            caller.begin("http/host.send", &args)
        };
        let waits = [ask(&mut caller), ask(&mut caller)];
        for reply in &waits {
            assert!(matches!(reply, Reply::Ask(_)));
        }
        caller.call("http/host.close_body", &[first]);
        // They have the one connection in turn, as they came.
        for reply in waits {
            exchange_of(&caller.finish(reply));
        }
        assert_eq!(heads.join().unwrap().len(), 3);
    }

    #[test]
    fn a_redirect_is_followed_over_the_same_connection() {
        let (at, heads) = serves(&[
            "HTTP/1.1 302 Found\r\nLocation: /b\r\nContent-Length: 3\r\n\r\nold",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\nX-T: 1\r\n\r\n",
        ]);
        let mut caller = Caller::default();
        let exchange = get(&mut caller, &format!("http://{at}/a"), -1);
        let args = &[exchange_of(&exchange)];
        let mut says = |name: &str| shown(&caller.call(name, args));
        assert_eq!(says("http/host.status"), "200");
        assert_eq!(says("http/host.body_bytes"), "[104, 105]");
        assert_eq!(says("http/host.trailers"), "[\"X-T\", \"1\"]");
        assert!(says("http/host.final_url").contains("/b"));
        let heads = heads.join().unwrap();
        assert!(heads[0].starts_with("GET /a HTTP/1.1\r\n"), "{heads:?}");
        assert!(heads[1].contains(&format!("Referer: http://{at}/a\r\n")));
    }

    #[test]
    fn a_jar_keeps_what_a_response_gives() {
        let (at, heads) = serves(&[
            "HTTP/1.1 302 Found\r\nLocation: /b\r\nSet-Cookie: a=2\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
        ]);
        let mut caller = Caller::default();
        let jar = caller.call("http/host.new_jar", &[]);
        let client = caller.call("http/host.default_client", &[]);
        let client = caller.call("http/host.with_jar", &[client, jar.clone()]);
        let url = format!("http://{at}/");
        let own = vec!["Cookie", "z=1; a=1; c=1"];
        exchange_of(&ask_of(&mut caller, client, &url, own, -1, false));
        let heads = heads.join().unwrap();
        assert!(
            heads[0].contains("\r\nCookie: z=1; a=1; c=1\r\n"),
            "{heads:?}"
        );
        assert!(
            heads[1].contains("\r\nCookie: c=1; z=1; a=2\r\n"),
            "{heads:?}"
        );
        let kept = caller.call("http/host.jar_cookies", &[jar, url.answer()]);
        assert!(shown(&kept).starts_with("[[\"a\", \"2\""));
    }

    #[test]
    fn a_host_outside_ascii_is_asked_for_in_punycode() {
        let moved = "HTTP/1.1 302 Found\r\nLocation: http://b\u{fc}cher.test/b\r\n\
                     Content-Length: 0\r\n\r\n";
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        let (at, heads) = serves(&[moved, ok, ok]);
        let mut caller = Caller::default();
        let client = made(&mut caller, Some(&format!("http://{at}")), 0);
        for url in [
            "http://M\u{dc}NCHEN.test/",
            "http://m%C3%BCnchen.test:8080/",
        ] {
            let sent = ask_of(&mut caller, client.clone(), url, Vec::new(), -1, false);
            exchange_of(&sent);
        }
        let heads = heads.join().unwrap();
        for (head, want) in heads.iter().zip([
            "GET http://xn--mnchen-3ya.test/ HTTP/1.1\r\nHost: xn--mnchen-3ya.test\r\n",
            "GET http://xn--bcher-kva.test/b HTTP/1.1\r\nHost: xn--bcher-kva.test\r\n",
            "GET http://xn--mnchen-3ya.test:8080/ HTTP/1.1\r\nHost: xn--mnchen-3ya.test:8080\r\n",
        ]) {
            assert!(head.starts_with(want), "{head}");
        }
    }

    /// The server's name in a handshake is the one that a proxy is asked for.
    #[test]
    fn tls_names_a_host_outside_ascii_in_punycode() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let hello = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut seen = Vec::new();
            let mut octet = [0];
            while !seen.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut octet).unwrap();
                seen.extend(octet);
            }
            stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
            // A record's head, whose last two octets are its length.
            let mut record = [0; 5];
            stream.read_exact(&mut record).unwrap();
            let mut hello = vec![0; usize::from(u16::from_be_bytes([record[3], record[4]]))];
            stream.read_exact(&mut hello).unwrap();
            (String::from_utf8(seen).unwrap(), hello)
        });
        let mut caller = Caller::default();
        let client = made(&mut caller, Some(&format!("http://{at}")), 0);
        let url = "https://m\u{fc}nchen.test/";
        ask_of(&mut caller, client, url, Vec::new(), -1, false);
        let (head, hello) = hello.join().unwrap();
        assert!(
            head.starts_with("CONNECT xn--mnchen-3ya.test:443 "),
            "{head}"
        );
        let name = b"xn--mnchen-3ya.test";
        assert!(hello.windows(name.len()).any(|at| at == name));
    }

    #[test]
    fn a_host_that_has_no_punycode_is_an_error() {
        let mut caller = Caller::default();
        let url = "http://a\u{fffd}b.test/";
        let moved = format!("HTTP/1.1 302 Found\r\nLocation: {url}\r\nContent-Length: 0\r\n\r\n");
        let (at, _) = serves(&[moved]);
        for asked in [url, &format!("http://{at}/")] {
            let client = made(&mut caller, None, 0);
            let sent = shown(&ask_of(&mut caller, client, asked, Vec::new(), -1, false));
            let want = "Err([\"InvalidUrl\", \"http://a%EF%BF%BDb.test/\", ";
            assert!(sent.starts_with(want), "{sent}");
        }
    }

    #[test]
    fn an_error_after_a_redirect_names_where_it_led() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = door.local_addr().unwrap().to_string();
        drop(door);
        assert!(crate::testing::is_shut(&closed));
        for (to, want) in [
            (
                format!("http://{closed}/"),
                format!("[\"Connect\", {closed:?}, "),
            ),
            (
                "ftp://x/".to_owned(),
                "[\"InvalidUrl\", \"ftp://x/\", ".to_owned(),
            ),
        ] {
            let moved =
                format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n");
            let (at, _) = serves(&[moved]);
            let mut caller = Caller::default();
            let client = made(&mut caller, None, 0);
            let url = format!("http://{at}/");
            let sent = shown(&ask_of(&mut caller, client, &url, Vec::new(), -1, false));
            assert!(sent.starts_with(&format!("Err({want}")), "{sent}");
        }
    }

    fn exchange_of(sent: &Value) -> Value {
        match crate::io_error::answered(sent) {
            Ok(Ok(exchange)) => exchange.clone(),
            _ => panic!("{}", shown(sent)),
        }
    }

    #[test]
    fn a_response_that_breaks_a_rule_is_an_error() {
        let mut caller = Caller::default();
        let (at, _) = serves(&["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"]);
        let sent = shown(&get(&mut caller, &format!("http://{at}/"), 4));
        assert_eq!(sent, "Err([\"BodyTooLarge\", \"4\"])");
        let (at, _) = serves(&["HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhe"]);
        let sent = shown(&get(&mut caller, &format!("http://{at}/"), -1));
        assert_eq!(sent, "Err([\"Protocol\", \"unexpected EOF\"])");
        let sent = shown(&get(&mut caller, "ftp://x/", -1));
        assert!(sent.contains("unsupported protocol scheme"), "{sent}");
    }

    /// A response of these octets, said to be gzip.
    fn zipped(body: &[u8]) -> Vec<u8> {
        let length = body.len();
        let head = "HTTP/1.1 200 OK\r\nContent-Encoding: GZIP\r\nX-A: 1\r\nContent-Length:";
        [format!("{head} {length}\r\n\r\n").as_bytes(), body].concat()
    }

    fn gzip(text: &[u8]) -> Vec<u8> {
        use nomi_crypto::compress::{encode, Encoding, Format};
        let encoding = Encoding {
            format: Format::Gzip,
            level: -1,
            name: "",
            comment: "",
            modified: 0,
            os: 255,
            dictionary: None,
        };
        encode(&encoding, text)
    }

    #[test]
    fn a_gzip_body_is_decompressed_whole_or_as_it_is_read() {
        let mut caller = Caller::default();
        let text = b"some text, and some text".repeat(5000);
        let long = shown(&Bytes::from(&text[..]).answer());
        for streams in [false, true] {
            let (at, heads) = serves(&[zipped(&gzip(&text)), zipped(&gzip(b"b"))]);
            let url = format!("http://{at}/");
            for want in [long.as_str(), "[98]"] {
                let args = &[exchange_of(&ask(&mut caller, &url, -1, streams))];
                let mut says = |name: &str| caller.call(name, args);
                assert_eq!(shown(&says("http/host.headers")), "[\"X-A\", \"1\"]");
                assert_eq!(shown(&says("http/host.content_length")), "-1");
                assert_eq!(shown(&says("http/host.uncompressed?")), "true");
                let reader = says("http/host.body_reader");
                let read = caller.must("io.Reader.read_all", &[reader]);
                assert!(shown(&read) == want);
            }
            // Both came over the one connection.
            let heads = heads.join().unwrap();
            assert!(heads[1].contains("Accept-Encoding: gzip\r\n"), "{heads:?}");
        }
    }

    #[test]
    fn a_gzip_body_that_is_not_one_is_an_error() {
        let mut caller = Caller::default();
        let whole = gzip(b"some text");
        let mut wrong = whole.clone();
        let sum = wrong.len() - 5;
        wrong[sum] ^= 1;
        for (body, says) in [
            (&b"text that is no gzip"[..], "gzip: invalid header"),
            (&wrong, "gzip: invalid checksum"),
            (&whole[..whole.len() - 1], "unexpected EOF"),
        ] {
            let (at, _) = serves(&[zipped(body)]);
            let sent = shown(&get(&mut caller, &format!("http://{at}/"), -1));
            assert_eq!(sent, format!("Err([\"Protocol\", {says:?}])"));
        }
        // As a stream it has the names of `io.Error`.
        for (body, says) in [
            (
                &b"text that is no gzip"[..],
                "Err(Other(\"read\", \"<response>\", \"unknown\"))",
            ),
            (&whole[..5], "Err(Truncated(\"<response>\"))"),
        ] {
            let (at, _) = serves(&[zipped(body)]);
            let sent = ask(&mut caller, &format!("http://{at}/"), -1, true);
            let reader = caller.call("http/host.body_reader", &[exchange_of(&sent)]);
            for _ in 0..2 {
                let read = caller.call("io.Reader.read_all", std::slice::from_ref(&reader));
                assert_eq!(shown(&read), says);
            }
        }
        // What it decompresses to is what is counted.
        let (at, _) = serves(&[zipped(&gzip(&[7; 100_000]))]);
        let sent = shown(&get(&mut caller, &format!("http://{at}/"), 99_999));
        assert_eq!(sent, "Err([\"BodyTooLarge\", \"99999\"])");
    }

    #[test]
    fn only_a_host_under_the_first_is_told_who_asks() {
        let url = |text: &str| Url::parse(text, false).unwrap();
        let says = |here, there| shares(&url(here), &url(there));
        assert!(says("http://a.b/", "http://x.a.b:80/"));
        assert!(says("http://a.b:1/", "http://A.b:2/"));
        assert!(!says("http://a.b/", "http://xa.b/"));
        assert!(!says("http://x.a.b/", "http://a.b/"));
    }
}
