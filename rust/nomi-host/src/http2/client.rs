//! The client's side: a connection that many requests share, and one of them
//! on its way.

use std::future::Future;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use bytes::Bytes;
use h2::client::{Builder, Connection, ResponseFuture, SendRequest};
use h2::{Reason, RecvStream, SendStream};
use http::header::HeaderMap;
use http::{Request, Uri, Version};
use nomi_rt::{Halt, Shared, Value};
use nomi_text::quote::quote;

use super::{block, code, fields, flow, length, look, Heard, Io, Limits, Pulse};
use crate::ask::{Outside, Turn, Waiting, Wants};
use crate::connection::Line;
use crate::flight::Lost;
use crate::http::{canonical_key, headers, status_text};
use crate::http1::{flat, host_header, is_framing, Framing, Head, Response};
use crate::mime::Block;
use crate::streams::{locked, Chunks, CHUNK};
use crate::trace::Trace;
use crate::url::Url;
use crate::Context;

type Opened = (SendRequest<Bytes>, Connection<Io, Bytes>);

enum Runs {
    /// Its first frames go out.
    Opens(Pin<Box<dyn Future<Output = Result<Opened, h2::Error>> + Send>>),
    Open(SendRequest<Bytes>, Box<Connection<Io, Bytes>>, Pulse),
    Over,
}

/// A connection to a server, which every request to one place shares.
pub(crate) struct Session {
    pub(crate) line: Shared<Line>,
    limits: Limits,
    heard: Shared<Mutex<Heard>>,
    runs: Mutex<Runs>,
    /// How many requests are on it, whether any was before, and since when
    /// there is none.
    open: AtomicUsize,
    was_used: AtomicBool,
    since: Mutex<Instant>,
    /// Whether it ends with the requests that are on it.
    closes: AtomicBool,
    /// Who waits for something of it, and what wakes them.
    waiting: Shared<Waiting>,
    waker: Waker,
    /// Who waits for a connection that has room, when others may join it.
    pub(crate) room: OnceLock<Shared<Waiting>>,
}

/// What became of a request that was to start.
enum Started {
    Sent(ResponseFuture, SendStream<Bytes>),
    Later(Request<()>),
    Lost(Lost),
}

impl Session {
    pub(crate) fn new(line: Shared<Line>, limits: &Limits) -> Result<Session, Halt> {
        let heard = Heard::new();
        let io = Io::new(&line, &heard, limits);
        let waiting = Shared::<Waiting>::default();
        let mut builder = Builder::new();
        builder
            .enable_push(false)
            .header_table_size(limits.table)
            .max_frame_size(limits.frame)
            .initial_connection_window_size(limits.connection)
            .initial_window_size(limits.stream)
            .max_header_list_size(limits.head);
        Ok(Session {
            line,
            limits: limits.clone(),
            heard,
            runs: Mutex::new(Runs::Opens(Box::pin(builder.handshake(io)))),
            open: AtomicUsize::new(0),
            was_used: AtomicBool::new(false),
            since: Mutex::new(Instant::now()),
            closes: AtomicBool::new(false),
            waker: Waker::from(waiting.clone()),
            waiting,
            room: OnceLock::new(),
        })
    }

    /// When it is to be looked at though nothing came.
    fn time(&self) -> Option<Instant> {
        let beats = match &*locked(&self.runs) {
            Runs::Open(_, _, pulse) => pulse.next(&self.limits, &self.heard),
            _ => None,
        };
        [beats, locked(&self.heard).stuck]
            .into_iter()
            .flatten()
            .min()
    }

    /// Goes on with the connection as far as it goes.
    fn go(&self) {
        let mut runs = locked(&self.runs);
        loop {
            match &mut *runs {
                Runs::Opens(opening) => match look(&self.waker, |cx| opening.as_mut().poll(cx)) {
                    Poll::Pending => return,
                    Poll::Ready(Ok((asks, mut connection))) => {
                        let pulse = Pulse {
                            pings: connection.ping_pong(),
                            sent: None,
                        };
                        *runs = Runs::Open(asks, Box::new(connection), pulse);
                        // The others may start their requests.
                        self.waiting.wake_all();
                    }
                    Poll::Ready(Err(_)) => {
                        *runs = Runs::Over;
                        self.waiting.wake_all();
                    }
                },
                Runs::Open(_, connection, pulse) => {
                    if !pulse.beats(&self.waker, &self.limits, &self.heard) {
                        let why = "http2: client connection lost".to_owned();
                        locked(&self.heard).broke = Some((ErrorKind::Other, why));
                    } else if look(&self.waker, |cx| Pin::new(connection).poll(cx)).is_pending() {
                        return;
                    }
                    // Every stream that is left hears of it.
                    *runs = Runs::Over;
                    self.waiting.wake_all();
                }
                Runs::Over => return,
            }
        }
    }

    /// Whether it takes another request now.
    pub(crate) fn stands(&self) -> bool {
        self.go();
        let is_open = match &mut *locked(&self.runs) {
            Runs::Opens(_) => true,
            Runs::Open(asks, ..) => {
                let ready = look(&self.waker, |cx| asks.poll_ready(cx));
                !matches!(ready, Poll::Ready(Err(_)))
            }
            Runs::Over => false,
        };
        is_open && !self.closes.load(Ordering::Relaxed)
    }

    /// Whether it may have one more request at once, or that one is to wait.
    pub(crate) fn has_room(&self) -> bool {
        if self.limits.is_strict {
            return true;
        }
        let most = match &*locked(&self.runs) {
            Runs::Open(_, connection, _) => connection.max_concurrent_send_streams(),
            // What a server is taken to allow that has said nothing.
            _ => 100,
        };
        self.open.load(Ordering::Relaxed) < most
    }

    /// How long no request is on it, if none is.
    pub(crate) fn idle(&self) -> Option<Duration> {
        let is_idle = self.open.load(Ordering::Relaxed) == 0;
        is_idle.then(|| locked(&self.since).elapsed())
    }

    /// Whether a request has gone over it.
    pub(crate) fn was_used(&self) -> bool {
        self.was_used.load(Ordering::Relaxed)
    }

    /// Lets it take no request after those it has.
    pub(crate) fn close_after(&self) {
        self.closes.store(true, Ordering::Relaxed);
    }

    fn start(&self, request: Request<()>, ends: bool) -> Started {
        let mut runs = locked(&self.runs);
        let asks = match &*runs {
            Runs::Opens(_) => return Started::Later(request),
            Runs::Open(asks, ..) => asks,
            Runs::Over => {
                drop(runs);
                return Started::Lost(self.unusable());
            }
        };
        // Each request has its own, since one waits for the last of its own
        // to have left.
        let mut asks = asks.clone();
        match look(&self.waker, |cx| asks.poll_ready(cx)) {
            Poll::Pending => return Started::Later(request),
            Poll::Ready(Err(_)) => {
                drop(runs);
                return Started::Lost(self.unusable());
            }
            Poll::Ready(Ok(())) => {}
        }
        let started = asks.send_request(request, ends);
        if let Runs::Open(held, ..) = &mut *runs {
            *held = asks;
        }
        self.was_used.store(true, Ordering::Relaxed);
        match started {
            Ok((response, to)) => Started::Sent(response, to),
            Err(error) => Started::Lost(Lost::Failed(error.to_string())),
        }
    }

    /// Why a request did not start on a connection that is over. Another one
    /// may do, unless this was new.
    fn unusable(&self) -> Lost {
        let broke = locked(&self.heard).broke.clone();
        match broke {
            Some((_, why)) if !self.was_used() => Lost::Failed(why),
            _ => Lost::Unsent("http2: client conn not usable".to_owned()),
        }
    }

    /// What `error` of the stream `id` is, and whether the server did not look
    /// at the request.
    fn says(&self, error: &h2::Error, id: u32) -> (ErrorKind, String, bool) {
        let what = error.reason().map(code).unwrap_or_default();
        let graceful = || "http2: Transport received Server's graceful shutdown GOAWAY".to_owned();
        let (text, is_refused) = if error.is_reset() {
            let whose = if error.is_remote() {
                "; received from peer"
            } else {
                ""
            };
            let why = format!("stream error: stream ID {id}; {what}{whose}");
            (why, error.reason() == Some(Reason::REFUSED_STREAM))
        } else if error.is_go_away() && error.is_remote() {
            match error.reason() == Some(Reason::NO_ERROR) || id != 1 {
                true => (graceful(), true),
                false => {
                    let why =
                        format!("http2: Transport received GOAWAY from server ErrCode:{what}");
                    (why, false)
                }
            }
        } else if error.is_go_away() {
            (format!("connection error: {what}"), false)
        } else {
            let broke = locked(&self.heard).broke.clone();
            let (kind, why) = broke.unwrap_or_else(|| (ErrorKind::Other, error.to_string()));
            return (kind, why, false);
        };
        (ErrorKind::Other, text, is_refused)
    }
}

/// A request as a program made it.
pub(crate) struct Asks<'a> {
    pub(crate) method: &'a str,
    pub(crate) url: &'a Url,
    pub(crate) host: &'a str,
    pub(crate) headers: &'a [&'a str],
    pub(crate) trailers: &'a [&'a str],
    /// -1 is a length nobody knows.
    pub(crate) length: i64,
    pub(crate) asks_for_gzip: bool,
}

/// The names that a program sends after a body, or why it cannot.
fn trailer_names(trailers: &[&str]) -> Result<Option<String>, String> {
    let given = headers(trailers);
    if let Some(name) = given.keys().find(|name| is_framing(name)) {
        return Err(format!("invalid Trailer key {}", quote(name.as_bytes())));
    }
    let names: Vec<&str> = given.keys().map(String::as_str).collect();
    Ok((!names.is_empty()).then(|| names.join(",")))
}

impl Asks<'_> {
    /// Why a header about the connection is not one HTTP/2 can leave out.
    fn is_wrong(&self) -> Option<String> {
        let given = headers(self.headers);
        let wrong = |name: &str, allowed: &[&str], most: usize| {
            let values = given.get(name)?;
            let is_fine = values.len() <= most
                && (values[0].is_empty()
                    || allowed
                        .iter()
                        .any(|word| word.eq_ignore_ascii_case(values[0])));
            let list: Vec<String> = values.iter().map(|v| quote(v.as_bytes())).collect();
            let list = list.join(" ");
            (!is_fine).then(|| format!("invalid {name} request header: [{list}]"))
        };
        wrong("Upgrade", &["chunked"], usize::MAX)
            .or_else(|| wrong("Transfer-Encoding", &["chunked"], 1))
            .or_else(|| wrong("Connection", &["close", "keep-alive"], 1))
    }

    /// The request as HTTP/2 has it, or why it cannot be sent.
    fn request(&self, trace: &Trace) -> Result<Result<Request<()>, String>, Halt> {
        if let Some(why) = self.is_wrong() {
            return Ok(Err(why));
        }
        let host = match host_header(self.host)? {
            Ok(host) => host,
            Err(_) => return Ok(Err("invalid Host header".to_owned())),
        };
        let scheme = &self.url.scheme;
        let mut path = self.url.request_uri();
        let is_path = |path: &str| path.starts_with('/') || path == "*";
        if !is_path(&path) {
            if let Some(rest) = path.strip_prefix(&format!("{scheme}://{host}")) {
                path = rest.to_owned();
            }
        }
        let is_tunnel = self.method == "CONNECT";
        if !is_tunnel && !is_path(&path) {
            let path = quote(path.as_bytes());
            return Ok(Err(format!("invalid request :path {path}")));
        }
        let mut sent: Vec<(String, String)> = Vec::new();
        let mut send = |name: &str, value: &str| {
            sent.push((name.to_ascii_lowercase(), value.to_owned()));
        };
        match trailer_names(self.trailers) {
            Ok(Some(names)) => send("trailer", &names),
            Ok(None) => {}
            Err(why) => return Ok(Err(why)),
        }
        let mut has_agent = false;
        for pair in self.headers.as_chunks::<2>().0 {
            match &*canonical_key(pair[0]) {
                "Host" | "Content-Length" => {}
                "Connection" | "Proxy-Connection" | "Transfer-Encoding" | "Upgrade"
                | "Keep-Alive" => {}
                // The first alone, and an empty one is how a program sends
                // none.
                "User-Agent" => {
                    if !std::mem::replace(&mut has_agent, true) && !pair[1].is_empty() {
                        send(pair[0], pair[1]);
                    }
                }
                // They compress better one by one.
                "Cookie" => {
                    let crumbs = pair[1].split(';').enumerate();
                    let crumbs = crumbs.map(|(at, crumb)| match at {
                        0 => crumb,
                        _ => crumb.trim_start_matches(' '),
                    });
                    crumbs.filter(|crumb| !crumb.is_empty()).for_each(|crumb| {
                        send("cookie", crumb);
                    });
                }
                _ => send(pair[0], pair[1]),
            }
        }
        let says_none = matches!(self.method, "POST" | "PUT" | "PATCH");
        if self.length > 0 || self.length == 0 && says_none {
            send("content-length", &self.length.to_string());
        }
        if self.asks_for_gzip {
            send("accept-encoding", "gzip");
        }
        let mut uri = Uri::builder().authority(&*host);
        if !is_tunnel {
            uri = uri.scheme(&**scheme).path_and_query(&*path);
        }
        let mut request = Request::new(());
        *request.uri_mut() = match uri.build() {
            Ok(uri) => uri,
            Err(why) => return Ok(Err(why.to_string())),
        };
        *request.method_mut() = match http::Method::from_bytes(self.method.as_bytes()) {
            Ok(method) => method,
            Err(why) => return Ok(Err(why.to_string())),
        };
        *request.version_mut() = Version::HTTP_2;
        *request.headers_mut() = fields(sent.iter().map(|(name, value)| (&**name, &**value)));
        if trace.is_on() {
            trace.event(&["WroteHeader", ":authority", &host]);
            trace.event(&["WroteHeader", ":method", self.method]);
            if !is_tunnel {
                trace.event(&["WroteHeader", ":path", &path]);
                trace.event(&["WroteHeader", ":scheme", scheme]);
            }
            for (name, value) in &sent {
                trace.event(&["WroteHeader", name, value]);
            }
            trace.event(&["WroteHeaders"]);
        }
        Ok(Ok(request))
    }
}

/// One request on its way over a connection that others share, and the
/// response that comes back. Both go on at once.
pub(crate) struct Flight {
    session: Shared<Session>,
    /// The request before it has started, and whether that is all of it.
    request: Option<(Request<()>, bool)>,
    is_head: bool,
    id: u32,
    response: Option<ResponseFuture>,
    to: Option<SendStream<Bytes>>,
    from: Option<RecvStream>,
    /// The body that is still to be sent, and those of its octets that the
    /// server has no room for yet.
    rest: Option<Chunks>,
    held: Bytes,
    trailers: Option<HeaderMap>,
    /// How long the body is said to be, or -1, and how much of it came.
    length: i64,
    came: usize,
    /// Until when the body waits for the server to ask for it.
    waits: Option<Instant>,
    /// Whether what `rest` waits for is the program's to answer.
    asks: bool,
    failed: Option<String>,
    lost: Option<Lost>,
    /// When all of it was sent, or it was given up.
    pub(crate) sent_at: Option<Instant>,
    /// Whether the server knows that this was all.
    has_ended: bool,
    /// The response's octets that came and are not read, and how it broke.
    read: Bytes,
    is_read: bool,
    broke: Option<(ErrorKind, String)>,
    after: Block,
    trace: Trace,
    /// What it waits for, from before it last went on.
    wait: Option<Outside>,
}

impl Flight {
    /// Starts `asks` over `session`, with a body when there is one. Answers why
    /// it cannot be sent when that is so.
    pub(crate) fn new(
        session: Shared<Session>,
        asks: &Asks<'_>,
        body: Option<Chunks>,
        trace: Trace,
    ) -> Result<Result<Flight, String>, Halt> {
        let request = match asks.request(&trace)? {
            Ok(request) => request,
            Err(why) => return Ok(Err(why)),
        };
        let (pairs, _) = asks.trailers.as_chunks::<2>();
        let after = pairs.iter().map(|pair| (pair[0], pair[1]));
        let trailers = fields(after);
        session.open.fetch_add(1, Ordering::Relaxed);
        Ok(Ok(Flight {
            session,
            request: Some((request, body.is_none())),
            is_head: asks.method == "HEAD",
            id: 0,
            response: None,
            to: None,
            from: None,
            rest: body,
            held: Bytes::new(),
            trailers: (!trailers.is_empty()).then_some(trailers),
            length: asks.length,
            came: 0,
            waits: None,
            asks: false,
            failed: None,
            lost: None,
            sent_at: None,
            has_ended: false,
            read: Bytes::new(),
            is_read: false,
            broke: None,
            after: Block::new(),
            trace,
            wait: None,
        }))
    }

    /// Sends the body once the server asks for it, or at `until`.
    pub(crate) fn wait_until(&mut self, until: Option<Instant>) {
        self.waits = until;
    }

    pub(crate) fn line(&self) -> &Shared<Line> {
        &self.session.line
    }

    /// Sends as much as goes. Answers what the program has to do first, when
    /// it makes the body. `answer` is what the caller waited for.
    pub(crate) fn send(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        self.wait = Some(self.session.waiting.list(&cx.waker()));
        self.session.go();
        let wants = self.push(cx, answer)?;
        self.session.go();
        Ok(wants)
    }

    /// What it waits for, when nothing has come since it was last sent on.
    pub(crate) fn wait(&mut self) -> Outside {
        let wait = self.wait.take().unwrap_or_else(|| Outside::at(None));
        wait.by(self.session.time()).by(self.waits)
    }

    fn is_sent(&mut self, has_ended: bool) {
        self.has_ended = has_ended;
        self.sent_at = Some(Instant::now());
        self.held.clear();
        self.rest = None;
        self.trace.event(&["WroteRequest", ""]);
    }

    fn push(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Option<Wants>, Halt> {
        // Only the body waits for more than time.
        let mut answer = answer.filter(|_| std::mem::take(&mut self.asks));
        if let Some((request, ends)) = self.request.take() {
            match self.session.start(request, ends) {
                Started::Later(request) => self.request = Some((request, ends)),
                Started::Lost(lost) => self.lost = Some(lost),
                Started::Sent(response, to) => {
                    self.id = to.stream_id().as_u32();
                    self.response = Some(response);
                    self.to = Some(to);
                    if ends {
                        self.is_sent(true);
                    }
                }
            }
        }
        while self.failed.is_none() && self.sent_at.is_none() {
            let Some(to) = &mut self.to else {
                return Ok(None);
            };
            match flow(&self.session.waker, to, &mut self.held) {
                Poll::Pending => return Ok(None),
                Poll::Ready(Ok(())) => {}
                // The response says why, if there is any reason.
                Poll::Ready(Err(())) => {
                    self.is_sent(true);
                    break;
                }
            }
            if self.waits.is_some_and(|until| Instant::now() < until) {
                return Ok(None);
            }
            self.waits = None;
            let came = match &mut self.rest {
                None => Ok(None),
                Some(from) => match from.next(cx, CHUNK, answer.take())? {
                    Turn::Wait(wants) => match wants.outside() {
                        Ok(body) => {
                            self.wait = self.wait.take().map(|wait| wait.or(body));
                            return Ok(None);
                        }
                        Err(wants) => {
                            self.asks = true;
                            return Ok(Some(wants));
                        }
                    },
                    Turn::Done(came) => came,
                },
            };
            match came {
                Ok(Some(octets)) => {
                    self.came += octets.len();
                    let most = usize::try_from(self.length).unwrap_or(usize::MAX);
                    if self.came > most {
                        let why = "http2: request body larger than specified content length";
                        self.fails(why.to_owned());
                    } else {
                        self.held = octets.into();
                    }
                }
                Ok(None) => {
                    // One that is over has no use for the end.
                    let _ = match self.trailers.take() {
                        Some(trailers) => to.send_trailers(trailers),
                        None => to.send_data(Bytes::new(), true),
                    };
                    self.is_sent(true);
                }
                Err(error) => {
                    let why = error.says()?;
                    self.fails(why);
                }
            }
        }
        Ok(None)
    }

    fn fails(&mut self, why: String) {
        self.trace.event(&["WroteRequest", &why]);
        self.failed = Some(why);
    }

    fn lose(&self, error: &h2::Error) -> Lost {
        match self.session.says(error, self.id) {
            (_, why, true) => Lost::Refused(why),
            (_, why, false) => Lost::Failed(why),
        }
    }

    /// The response's head, once it has come.
    pub(crate) fn head(&mut self) -> Result<Option<Response>, Lost> {
        if let Some(lost) = self.lost.take() {
            return Err(lost);
        }
        let unanswered = |failed: &Option<String>| match failed {
            Some(why) => Err(Lost::Failed(why.clone())),
            None => Ok(None),
        };
        let Some(response) = &mut self.response else {
            return unanswered(&self.failed);
        };
        while let Poll::Ready(Some(ahead)) =
            look(&self.session.waker, |cx| response.poll_informational(cx))
        {
            let ahead = match ahead {
                Ok(ahead) => ahead,
                Err(error) => return Err(self.lose(&error)),
            };
            let status = ahead.status().as_u16();
            if status == 100 {
                self.waits = None;
                self.trace.event(&["Continue"]);
            }
            if self.trace.is_on() {
                let given = flat(&block(ahead.headers()).map_err(Lost::Failed)?);
                let mut event = vec!["Informational".to_owned(), status.to_string()];
                event.extend(given);
                self.trace.with(|| vec![event]);
            }
        }
        let came = match look(&self.session.waker, |cx| Pin::new(response).poll(cx)) {
            Poll::Pending => return unanswered(&self.failed),
            Poll::Ready(Ok(came)) => came,
            Poll::Ready(Err(error)) => return Err(self.lose(&error)),
        };
        (self.response, self.wait) = (None, None);
        self.trace.event(&["FirstResponseByte"]);
        let (parts, from) = came.into_parts();
        let ends = from.is_end_stream();
        let mut given = block(&parts.headers).map_err(Lost::Failed)?;
        given.retain(|(name, _)| name != "Trailer");
        let has_none = !given.iter().any(|(name, _)| name == "Content-Length");
        let length = match length(&given) {
            Some(length) => length,
            None if has_none && ends && !self.is_head => 0,
            None => -1,
        };
        self.from = Some(from);
        self.is_read = ends || self.is_head;
        let status = i64::from(parts.status.as_u16());
        self.waits = None;
        if status > 299 && self.sent_at.is_none() {
            // Such a server does not care for the rest.
            self.is_sent(false);
        }
        Ok(Some(Response {
            status,
            said: format!("{status} {}", status_text(status)),
            head: Head {
                version: (2, 0),
                headers: given,
                length,
                chunked: false,
                closes: false,
                body: Framing::None,
            },
        }))
    }

    /// The next octets of the response's body, or none at the end, while the
    /// rest of the request goes on.
    pub(crate) fn came(
        &mut self,
        cx: &mut dyn Context,
        answer: Option<&Value>,
    ) -> Result<Turn<std::io::Result<Vec<u8>>>, Halt> {
        let wants = self.send(cx, answer)?;
        Ok(match self.next() {
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                Turn::Wait(wants.unwrap_or_else(|| Wants::Outside(self.wait())))
            }
            // The program's body is asked for again with the next octets.
            got => {
                (self.asks, self.wait) = (false, None);
                Turn::Done(got)
            }
        })
    }

    fn next(&mut self) -> std::io::Result<Vec<u8>> {
        loop {
            if let Some((kind, why)) = &self.broke {
                return Err(Error::new(*kind, why.clone()));
            }
            let from = match &mut self.from {
                Some(from) if !self.is_read => from,
                _ => return Ok(Vec::new()),
            };
            if !self.read.is_empty() {
                let count = self.read.len().min(CHUNK);
                // A stream that is over needs no more room.
                let _ = from.flow_control().release_capacity(count);
                return Ok(self.read.split_to(count).to_vec());
            }
            let error = match look(&self.session.waker, |cx| from.poll_data(cx)) {
                Poll::Pending => return Err(ErrorKind::WouldBlock.into()),
                Poll::Ready(Some(Ok(octets))) => {
                    self.read = octets;
                    continue;
                }
                Poll::Ready(Some(Err(error))) => error,
                Poll::Ready(None) => match look(&self.session.waker, |cx| from.poll_trailers(cx)) {
                    Poll::Pending => return Err(ErrorKind::WouldBlock.into()),
                    Poll::Ready(Ok(after)) => {
                        match after.as_ref().map(block).transpose() {
                            Ok(after) => {
                                self.after = after.unwrap_or_default();
                                self.is_read = true;
                            }
                            Err(why) => self.broke = Some((ErrorKind::InvalidData, why)),
                        }
                        continue;
                    }
                    Poll::Ready(Err(error)) => error,
                },
            };
            let (kind, why, _) = self.session.says(&error, self.id);
            self.broke = Some((kind, why));
        }
    }

    /// Whether all of the request and all of the response are through.
    pub(crate) fn is_over(&self) -> bool {
        self.sent_at.is_some() && self.is_read
    }

    /// What came after the body, once that is read.
    pub(crate) fn trailers(&self) -> Vec<String> {
        flat(&self.after)
    }
}

/// A request that is given up is one the server is told of.
impl Drop for Flight {
    fn drop(&mut self) {
        if let Some(to) = self.to.as_mut().filter(|_| !self.has_ended) {
            to.send_reset(match self.is_read {
                true => Reason::NO_ERROR,
                false => Reason::CANCEL,
            });
        }
        (self.to, self.response, self.from) = (None, None, None);
        let session = &self.session;
        session.go();
        *locked(&session.since) = Instant::now();
        let is_last = session.open.fetch_sub(1, Ordering::Relaxed) == 1;
        if let Some(room) = session.room.get() {
            room.wake_all();
        }
        if is_last && session.closes.load(Ordering::Relaxed) {
            session.line.close();
        }
    }
}
