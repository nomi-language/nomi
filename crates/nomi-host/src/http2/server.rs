//! The server's side: a connection, the requests that come over it, and the
//! answer to each.

use std::future::Future;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use bytes::Bytes;
use h2::server::{Builder, Connection, Handshake, SendResponse};
use h2::{Reason, RecvStream, SendStream};
use nomi_num::Int;
use nomi_rt::{Halt, Shared};

use super::{block, code, fields, flow, length, look, pairs, Heard, Io, Limits, Pulse};
use crate::ask::{Outside, Turn, Waiting, Wants};
use crate::connection::{deadline, wall_clock, Line, Way};
use crate::http::{canonical_key, format_time};
use crate::http1::{flat, has_body, is_framing, lists, remove, Framing, Head, Request};
use crate::inbox::{Arrives, Inbox};
use crate::io_error::{Did, IoError, CLOSED};
use crate::mime::{values, Block};
use crate::reply::{drop_header, names_after, trailing, value, Answers, Unfit};
use crate::sniff::content_type;
use crate::streams::{locked, CHUNK};
use crate::url::Url;

/// How much of a body is held back, so that a short one goes with its length.
const HELD: usize = 4096;

/// How long a client has to say that it speaks HTTP/2.
const GREETS: Duration = Duration::from_secs(10);

enum Runs {
    /// The client is to say that it speaks HTTP/2.
    Greets(Box<Handshake<Io, Bytes>>),
    Open(Box<Connection<Io, Bytes>>, Pulse),
    /// It is over, for this when the server's log is told.
    Over(Option<String>),
}

/// A connection of a server that speaks HTTP/2.
pub(crate) struct Hosting {
    line: Shared<Line>,
    limits: Limits,
    /// How long it stays with no request, and the most headers one has.
    idle: Option<Duration>,
    headers: usize,
    /// Whether the server answers `OPTIONS *` itself.
    answers_options: bool,
    /// Whether a connection may serve more than one request.
    keeps_alive: Shared<AtomicBool>,
    heard: Shared<Mutex<Heard>>,
    began: Instant,
    runs: Mutex<Runs>,
    /// How many requests are on it, and since when there is none.
    open: AtomicUsize,
    since: Mutex<Instant>,
    /// Whether it got busy or idle, each time it did.
    turns: Mutex<Vec<bool>>,
    /// Who waits for something of it, and what wakes them.
    waiting: Shared<Waiting>,
    waker: Waker,
}

/// What a look at a connection found.
pub(crate) struct Looked {
    pub(crate) requests: Vec<(Request, Stream)>,
    /// Whether it got busy or idle since the last look, each time it did.
    pub(crate) turns: Vec<bool>,
    pub(crate) is_over: bool,
    /// What the server's log is told of its end.
    pub(crate) log: Option<String>,
}

impl Hosting {
    /// Serves HTTP/2 on `line`. `idle` is in nanoseconds, and 0 is none.
    pub(crate) fn new(
        line: Shared<Line>,
        limits: &Limits,
        idle: i64,
        headers: i64,
        answers_options: bool,
        keeps_alive: Shared<AtomicBool>,
    ) -> Result<Shared<Hosting>, Halt> {
        let heard = Heard::new();
        let io = Io::new(&line, &heard, limits);
        let waiting = Shared::<Waiting>::default();
        let mut builder = Builder::new();
        builder
            .max_concurrent_streams(limits.streams)
            .header_table_size(limits.table)
            .max_frame_size(limits.frame)
            .initial_connection_window_size(limits.connection)
            .initial_window_size(limits.stream)
            .max_header_list_size(limits.head);
        Ok(Shared::new(Hosting {
            line,
            limits: limits.clone(),
            idle: (idle > 0).then(|| Duration::from_nanos(idle.unsigned_abs())),
            headers: usize::try_from(headers).unwrap_or(usize::MAX),
            answers_options,
            keeps_alive,
            heard,
            began: Instant::now(),
            runs: Mutex::new(Runs::Greets(Box::new(builder.handshake(io)))),
            open: AtomicUsize::new(0),
            since: Mutex::new(Instant::now()),
            turns: Mutex::default(),
            waker: Waker::from(waiting.clone()),
            waiting,
        }))
    }

    /// Lists whoever is to look at it after this. What it waits for then ends
    /// at [`Hosting::time`] too.
    pub(crate) fn list(&self, waker: &Waker) -> Outside {
        self.waiting.list(waker)
    }

    /// When it is to be looked at though nothing came.
    pub(crate) fn time(&self) -> Option<Instant> {
        let goes = match &*locked(&self.runs) {
            Runs::Greets(_) => self.began.checked_add(GREETS),
            Runs::Open(_, pulse) => {
                let idle = self.idle.filter(|_| !self.is_busy());
                let ends = idle.and_then(|idle| locked(&self.since).checked_add(idle));
                let beats = pulse.next(&self.limits, &self.heard);
                [ends, beats].into_iter().flatten().min()
            }
            Runs::Over(_) => None,
        };
        [goes, locked(&self.heard).stuck]
            .into_iter()
            .flatten()
            .min()
    }

    /// Goes on with it, and takes the requests that have come. `own` are those
    /// that the server answers itself. `waker` is of whoever is listed for that.
    pub(crate) fn look(self: &Shared<Hosting>, waker: &Waker, own: &mut Vec<Stream>) -> Looked {
        let mut requests = Vec::new();
        let (is_over, log) = {
            let mut runs = locked(&self.runs);
            self.greet(&mut runs);
            while let Runs::Open(connection, pulse) = &mut *runs {
                if !pulse.beats(&self.waker, &self.limits, &self.heard) {
                    let why = "timeout waiting for PING response".to_owned();
                    *runs = Runs::Over(Some(why));
                    break;
                }
                match look(&self.waker, |cx| connection.poll_accept(cx)) {
                    Poll::Pending => {
                        let since = locked(&self.since).elapsed();
                        let is_late = self.idle.is_some_and(|idle| since >= idle);
                        if !is_late || self.is_busy() {
                            break;
                        }
                        // It ends once that is sent.
                        *locked(&self.since) = Instant::now();
                        connection.abrupt_shutdown(Reason::NO_ERROR);
                    }
                    Poll::Ready(Some(Ok((request, to)))) => {
                        requests.extend(self.take(request, to, own));
                    }
                    Poll::Ready(Some(Err(error))) => *runs = self.ended(Err(error)),
                    Poll::Ready(None) => *runs = self.ended(Ok(())),
                }
            }
            match &mut *runs {
                Runs::Over(log) => (true, log.take()),
                _ => (false, None),
            }
        };
        own.retain_mut(|stream| {
            !is_over && matches!(stream.send(waker, wall_clock(), true), Turn::Wait(_))
        });
        Looked {
            requests,
            turns: std::mem::take(&mut *locked(&self.turns)),
            is_over,
            log,
        }
    }

    fn greet(&self, runs: &mut Runs) {
        let Runs::Greets(greeting) = runs else {
            return;
        };
        match look(&self.waker, |cx| Pin::new(greeting).poll(cx)) {
            Poll::Pending if self.began.elapsed() < GREETS => {}
            Poll::Ready(Ok(mut connection)) => {
                locked(&self.turns).extend([true, false]);
                *locked(&self.since) = Instant::now();
                let pulse = Pulse {
                    pings: connection.ping_pong(),
                    sent: None,
                };
                *runs = Runs::Open(Box::new(connection), pulse);
            }
            Poll::Pending | Poll::Ready(Err(_)) => *runs = Runs::Over(None),
        }
    }

    fn ended(&self, how: Result<(), h2::Error>) -> Runs {
        let error = how.err().filter(|error| error.is_library());
        Runs::Over(error.map(|error| {
            let what = error.reason().map(code).unwrap_or_default();
            let from = self.line.remote.text();
            format!("http2: server connection error from {from}: connection error: {what}")
        }))
    }

    /// Goes on with it without a look at what has come.
    fn go(&self) {
        let mut runs = locked(&self.runs);
        if let Runs::Open(connection, _) = &mut *runs {
            if let Poll::Ready(how) = look(&self.waker, |cx| connection.poll_closed(cx)) {
                *runs = self.ended(how);
                drop(runs);
                self.waiting.wake_all();
            }
        }
    }

    fn is_over(&self) -> bool {
        matches!(*locked(&self.runs), Runs::Over(_))
    }

    /// Lets its client start no request, and ends it after those it has.
    pub(crate) fn wind_down(&self) {
        if let Runs::Open(connection, _) = &mut *locked(&self.runs) {
            connection.graceful_shutdown();
        }
        self.go();
    }

    /// Whether a client has said that it speaks HTTP/2.
    pub(crate) fn is_new(&self) -> bool {
        matches!(*locked(&self.runs), Runs::Greets(_))
    }

    fn is_busy(&self) -> bool {
        self.open.load(Ordering::Relaxed) > 0
    }

    /// Whether a request is on it, or some of an answer is still to be sent.
    pub(crate) fn serves(&self) -> bool {
        let sends = match &*locked(&self.runs) {
            Runs::Open(connection, _) => connection.has_streams(),
            _ => false,
        };
        sends || self.is_busy()
    }

    /// The program's request that `request` is, unless the server answers it
    /// itself.
    fn take(
        self: &Shared<Hosting>,
        request: http::Request<RecvStream>,
        mut to: SendResponse<Bytes>,
        own: &mut Vec<Stream>,
    ) -> Option<(Request, Stream)> {
        let (parts, from) = request.into_parts();
        let read = block(&parts.headers);
        let mut is_bad = read.is_err();
        let mut headers = read.unwrap_or_default();
        let has_ended = from.is_end_stream();
        let is_tunnel = parts.method == http::Method::CONNECT;
        let host = parts.uri.authority().map(|host| host.as_str());
        let own_host = || {
            values(&headers, "Host")
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let host = host.map_or_else(own_host, str::to_owned);
        let target = match (is_tunnel, parts.uri.path_and_query()) {
            (false, Some(path)) => path.as_str().to_owned(),
            _ => host.clone(),
        };
        let is_path = target.starts_with('/') || target == "*";
        let lengths: Vec<&str> = values(&headers, "Content-Length").collect();
        is_bad |= !is_tunnel && is_path && Url::parse(&target, true).is_err();
        let is_wrong = host.contains('@')
            || !is_tunnel && !is_path
            || lengths.windows(2).any(|two| two[0] != two[1]);
        if is_wrong {
            to.send_reset(Reason::PROTOCOL_ERROR);
            return None;
        }
        if lengths.len() > 1 {
            let one = remove(&mut headers, "Content-Length").swap_remove(0);
            headers.push(("Content-Length".to_owned(), one));
        }
        let says_length = headers.iter().any(|(name, _)| name == "Content-Length");
        let length = match length(&headers) {
            Some(length) => length,
            None if has_ended || says_length => 0,
            None => -1,
        };
        let expects = lists(values(&headers, "Expect"), "100-continue");
        if expects {
            remove(&mut headers, "Expect");
        }
        let crumbs = remove(&mut headers, "Cookie");
        if !crumbs.is_empty() {
            headers.push(("Cookie".to_owned(), crumbs.join("; ")));
        }
        let names = remove(&mut headers, "Trailer");
        let names = names.iter().flat_map(|list| list.split(','));
        let names = names.map(|name| canonical_key(name.trim_matches([' ', '\t'])));
        let method = parts.method.as_str().to_owned();
        if self.open.fetch_add(1, Ordering::Relaxed) == 0 {
            locked(&self.turns).push(true);
        }
        let mut stream = Stream {
            hosting: self.clone(),
            from: Some(from),
            read: Bytes::new(),
            is_read: has_ended,
            is_absent: has_ended,
            broke: false,
            expects,
            names: names.filter(|name| !is_framing(name)).collect(),
            after: Block::new(),
            to: To::Answer(to),
            is_head: method == "HEAD",
            head: None,
            head_is_sent: false,
            held: Vec::new(),
            out: Bytes::new(),
            written: 0,
            length: 0,
            announced: Vec::new(),
            trailers: Vec::new(),
            until: [0; 2],
            lost: None,
            is_counted: true,
        };
        let refusal = if headers.len() > self.headers {
            let why = "<h1>HTTP Error 431</h1><p>Request Header Field(s) Too Large</p>";
            Some((431, why))
        } else {
            is_bad.then_some((400, "400 Bad Request"))
        };
        if let Some((status, why)) = refusal {
            stream.begin(status, Vec::new());
            // It has a body, and no length to be longer than.
            let _ = stream.write(why.as_bytes());
            own.push(stream);
            return None;
        }
        if self.answers_options && method == "OPTIONS" && target == "*" {
            stream.begin(200, vec!["Content-Length".to_owned(), "0".to_owned()]);
            own.push(stream);
            return None;
        }
        let request = Request {
            method,
            target,
            host,
            hosts: Vec::new(),
            head: Head {
                version: (2, 0),
                headers,
                length,
                chunked: false,
                closes: false,
                body: Framing::None,
            },
        };
        Some((request, stream))
    }
}

/// Where an answer goes.
enum To {
    /// Its head is still to be sent.
    Answer(SendResponse<Bytes>),
    Body(SendStream<Bytes>),
    /// All of it is sent.
    Over,
}

/// A request that came over HTTP/2, its body as it comes and its answer.
pub(crate) struct Stream {
    hosting: Shared<Hosting>,
    from: Option<RecvStream>,
    /// Octets of the body that came and are not read.
    read: Bytes,
    is_read: bool,
    /// Whether the request has no body.
    is_absent: bool,
    broke: bool,
    /// Whether its client waits to be asked for the body.
    expects: bool,
    /// The names that may come after the body, and what came.
    names: Vec<String>,
    after: Block,
    to: To,
    is_head: bool,
    head: Option<(i64, Vec<String>)>,
    head_is_sent: bool,
    /// The octets of the answer that are held back, and those on their way.
    held: Vec<u8>,
    out: Bytes,
    written: i64,
    /// How long the answer was said to be, or 0.
    length: i64,
    announced: Vec<String>,
    trailers: Vec<String>,
    /// The times that a read and a write fail after, or 0.
    until: [i64; 2],
    /// Why nothing more is sent.
    lost: Option<&'static str>,
    /// Whether it counts for its connection.
    is_counted: bool,
}

impl Stream {
    /// Is done with it, so that its connection has one request less.
    fn leave(&mut self) {
        (self.from, self.to) = (None, To::Over);
        let hosting = &self.hosting;
        hosting.go();
        if !std::mem::take(&mut self.is_counted) {
            return;
        }
        if hosting.open.fetch_sub(1, Ordering::Relaxed) == 1 {
            *locked(&hosting.since) = Instant::now();
            locked(&hosting.turns).push(false);
            if !hosting.keeps_alive.load(Ordering::Relaxed) {
                hosting.wind_down();
            }
            hosting.waiting.wake_all();
        }
    }

    /// What whoever is listed as `wait` waits for, since a read or a write of
    /// it cannot go on.
    fn wait(&self, wait: Outside, way: Way) -> Wants {
        let until = deadline(self.until[way as usize]);
        Wants::Outside(wait.by(self.hosting.time()).by(until))
    }

    fn is_late(&self, way: Way) -> bool {
        let at = self.until[way as usize];
        at != 0 && wall_clock() >= at
    }

    /// Whether the client or the connection is gone.
    fn is_gone(&mut self) -> bool {
        let gone = match &mut self.to {
            To::Answer(to) => look(&self.hosting.waker, |cx| to.poll_reset(cx)),
            To::Body(to) => look(&self.hosting.waker, |cx| to.poll_reset(cx)),
            To::Over => return false,
        };
        gone.is_ready()
    }

    /// Up to so many octets of the body, or none at its end.
    fn next(&mut self) -> std::io::Result<Vec<u8>> {
        if std::mem::take(&mut self.expects) {
            if let (To::Answer(to), Ok(ahead)) = (&mut self.to, informs(100, &[])) {
                // One whose client is gone has nobody to ask.
                let _ = to.send_informational(ahead);
            }
        }
        self.hosting.go();
        let is_late = self.is_late(Way::Read);
        loop {
            let Some(from) = self.from.as_mut().filter(|_| !self.is_read) else {
                return Ok(Vec::new());
            };
            if !self.read.is_empty() {
                let count = self.read.len().min(CHUNK);
                // A stream that is over needs no more room.
                let _ = from.flow_control().release_capacity(count);
                return Ok(self.read.split_to(count).to_vec());
            }
            if self.broke {
                return Err(Error::other("http2: stream closed"));
            }
            match look(&self.hosting.waker, |cx| from.poll_data(cx)) {
                Poll::Pending if is_late => {
                    return Err(ErrorKind::TimedOut.into());
                }
                Poll::Pending => return Err(ErrorKind::WouldBlock.into()),
                Poll::Ready(Some(Ok(octets))) => self.read = octets,
                Poll::Ready(Some(Err(_))) => self.broke = true,
                Poll::Ready(None) => match look(&self.hosting.waker, |cx| from.poll_trailers(cx)) {
                    Poll::Pending => return Err(ErrorKind::WouldBlock.into()),
                    Poll::Ready(Ok(after)) => {
                        let after = after.as_ref().map(block).transpose().map_err(|why| {
                            self.broke = true;
                            Error::new(ErrorKind::InvalidData, why)
                        })?;
                        self.after = after.unwrap_or_default();
                        self.after.retain(|(name, _)| self.names.contains(name));
                        self.is_read = true;
                    }
                    Poll::Ready(Err(_)) => self.broke = true,
                },
            }
        }
    }

    /// Sends the head. `last` is whether what is held is the whole body.
    fn start(&mut self, now: i64, last: bool) -> Result<(), ()> {
        let (status, mut given) = self.head.clone().unwrap_or((200, Vec::new()));
        self.head_is_sent = true;
        let said = value(&given, "Content-Length").map(str::parse::<i64>);
        // An answer of no content has no length to say.
        let said = said
            .and_then(Result::ok)
            .filter(|&said| said >= 0 && status != 204);
        drop_header(&mut given, "Content-Length");
        self.length = said.unwrap_or(0);
        let counts = !self.is_head || !self.held.is_empty();
        let whole = (last && has_body(status) && counts).then_some(self.held.len() as i64);
        let mut add = |name: &str, value: String| given.extend([name.to_owned(), value]);
        if let Some(length) = said.or(whole) {
            add("Content-Length", length.to_string());
        }
        let has = |name| value(&given, name).is_some();
        let is_coded = value(&given, "Content-Encoding").is_some_and(|coding| !coding.is_empty());
        let sniffs = !is_coded && !has("Content-Type") && has_body(status);
        let dates = !has("Date");
        if sniffs && !self.held.is_empty() {
            let sniffed = content_type(&self.held);
            given.extend(["Content-Type".to_owned(), sniffed.to_owned()]);
        }
        if dates {
            given.extend(["Date".to_owned(), format_time(&Int::from(now))]);
        }
        self.announced = names_after(&given);
        if value(&given, "Connection") == Some("close") {
            self.hosting.wind_down();
        }
        let ends = self.is_head || last && self.held.is_empty() && !self.has_trailers();
        let answer = informs(status, &given)?;
        let To::Answer(to) = &mut self.to else {
            return Err(());
        };
        let to = to.send_response(answer, ends).map_err(drop)?;
        self.to = if ends { To::Over } else { To::Body(to) };
        Ok(())
    }

    /// What comes after the body.
    fn trailing(&self) -> Vec<String> {
        let empty = Vec::new();
        let given = self.head.as_ref().map_or(&empty, |head| &head.1);
        trailing(&self.announced, &self.trailers, given)
    }

    fn has_trailers(&self) -> bool {
        !self.trailing().is_empty()
    }

    /// Tells the client that the rest does not come.
    fn reset(&mut self) {
        match &mut self.to {
            To::Answer(to) => to.send_reset(Reason::INTERNAL_ERROR),
            To::Body(to) => to.send_reset(Reason::INTERNAL_ERROR),
            To::Over => {}
        }
    }

    fn push(&mut self, now: i64, last: bool) -> Option<Result<(), ()>> {
        if self.lost.is_some() || self.is_gone() {
            return Some(Err(()));
        }
        if self.is_late(Way::Write) {
            self.reset();
            return Some(Err(()));
        }
        if self.head.is_none() {
            if !last {
                return Some(Ok(()));
            }
            self.begin(200, Vec::new());
        }
        if !self.head_is_sent && self.start(now, last).is_err() {
            return Some(Err(()));
        }
        let held = std::mem::take(&mut self.held);
        let trailers = if last { self.trailing() } else { Vec::new() };
        let To::Body(to) = &mut self.to else {
            return Some(Ok(()));
        };
        if !held.is_empty() {
            self.out = [&self.out[..], &held].concat().into();
        }
        match flow(&self.hosting.waker, to, &mut self.out) {
            Poll::Pending => return None,
            Poll::Ready(Err(())) => return Some(Err(())),
            Poll::Ready(Ok(())) => {}
        }
        if last {
            // A client that is gone has no use for the end.
            let _ = match trailers.is_empty() {
                true => to.send_data(Bytes::new(), true),
                false => to.send_trailers(fields(pairs(&trailers))),
            };
            self.to = To::Over;
        }
        Some(Ok(()))
    }
}

/// The head of an answer as HTTP/2 has it.
fn informs(status: i64, given: &[String]) -> Result<http::Response<()>, ()> {
    let mut answer = http::Response::new(());
    let status = u16::try_from(status).map_err(drop)?;
    *answer.status_mut() = http::StatusCode::from_u16(status).map_err(drop)?;
    *answer.headers_mut() = fields(pairs(given));
    Ok(answer)
}

impl Answers for Stream {
    fn begin(&mut self, status: i64, mut given: Vec<String>) {
        if !(100..200).contains(&status) {
            self.head = Some((status, given));
            return;
        }
        self.expects &= status != 100;
        for name in ["Content-Length", "Transfer-Encoding"] {
            drop_header(&mut given, name);
        }
        if let (To::Answer(to), Ok(ahead)) = (&mut self.to, informs(status, &given)) {
            // The answer itself finds out that its client is gone.
            let _ = to.send_informational(ahead);
        }
    }

    fn write(&mut self, octets: &[u8]) -> Result<bool, Unfit> {
        if self.head.is_none() {
            self.begin(200, Vec::new());
        }
        if self.head.as_ref().is_some_and(|head| !has_body(head.0)) {
            return Err(Unfit::NoBody);
        }
        self.written += octets.len() as i64;
        if self.length != 0 && self.written > self.length {
            return Err(Unfit::PastLength);
        }
        self.held.extend_from_slice(octets);
        Ok(self.held.len() > HELD)
    }

    /// None of what is too much is sent.
    fn room(&self) -> Option<i64> {
        None
    }

    fn starts(&self, _: usize) -> bool {
        false
    }

    fn end_with(&mut self, trailers: Vec<String>) {
        if !trailers.is_empty() {
            self.trailers = trailers;
        }
    }

    fn fail(&mut self) {
        self.reset();
        self.lost = Some("http2: stream closed");
    }

    fn send(&mut self, waker: &Waker, now: i64, last: bool) -> Turn<Result<(), String>> {
        let wait = self.hosting.list(waker);
        self.hosting.go();
        let sent = self.push(now, last);
        if sent == Some(Err(())) && self.lost.is_none() {
            self.lost = Some(match self.hosting.is_over() {
                true => "client disconnected",
                false => "http2: stream closed",
            });
        }
        self.hosting.go();
        match sent {
            Some(sent) => Turn::Done(sent.map_err(|()| self.lost.unwrap_or_default().to_owned())),
            None => Turn::Wait(self.wait(wait, Way::Write)),
        }
    }

    /// The client is told that nothing reads what is left of its body.
    fn finish(&mut self, _: &Waker) -> Turn<()> {
        self.leave();
        Turn::Done(())
    }

    fn has_head(&self) -> bool {
        self.head.is_some()
    }

    fn until(&mut self, way: Way, at: i64) {
        if std::mem::replace(&mut self.until[way as usize], at) != at {
            self.hosting.waiting.wake_all();
        }
    }

    /// It always can.
    fn allow_full_duplex(&mut self) {}

    fn keeps(&self) -> bool {
        true
    }

    fn lingers(&self) -> bool {
        false
    }

    fn take_log(&mut self) -> Vec<String> {
        Vec::new()
    }
}

impl Arrives for Stream {
    fn chunk(&mut self, name: &str, waker: &Waker) -> Turn<Did<Option<Vec<u8>>>> {
        if self.from.is_none() && !self.is_absent {
            return Turn::Done(Err(CLOSED));
        }
        let wait = self.hosting.list(waker);
        Turn::Done(match self.next() {
            Ok(octets) => Ok((!octets.is_empty()).then_some(octets)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                return Turn::Wait(self.wait(wait, Way::Read))
            }
            Err(error) => Err(IoError::of("read", name, &error)),
        })
    }

    fn trailers(&self) -> Vec<String> {
        flat(&self.after)
    }

    fn is_left(&mut self) -> bool {
        self.is_gone()
    }

    /// Whoever is listed with the connection hears of it.
    fn wait_left(&mut self, _: &Waker) -> Option<Outside> {
        None
    }

    /// Nothing follows it on the connection, which others share.
    fn rest(&mut self) -> Inbox {
        Inbox::default()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.leave();
    }
}
