//! HTTP/2, for `client.rs` and `server.rs` (Go's net/http/internal/http2).
//!
//! The `h2` crate keeps the protocol: its frames, the headers they compress,
//! how much of a body may be on its way, and what a peer may not do. It is
//! written over tokio's traits for a stream, and needs none of tokio's
//! runtime: whoever waits for something of a connection asks `h2` how far that
//! is, with a waker that does nothing, and looks again a moment later, as this
//! crate does with everything that waits. So no thread and no executor is
//! behind a connection, and one that nobody waits on does not go on. A PING
//! that comes in between is answered when the connection is next used.
//!
//! One connection carries many requests. Each of them moves the whole
//! connection along before it looks at its own stream and after it has
//! written to it.
//!
//! # Where it differs from Go
//!
//! - `on_error_count` is told nothing, and `max_encoder_header_table_size`
//!   changes nothing. `h2` has neither.
//! - An error that comes of a GOAWAY names its code, without the last stream
//!   and the text that came with it.
//! - A client sends a head that is over what the server says it takes, and has
//!   the server's answer: status 431 from this one, and the end of the
//!   connection from Go's. Go's client refuses to send it.
//! - The head of a response that is over the client's limit is an error of its
//!   stream, with the code PROTOCOL_ERROR.
//! - A request with a header about the connection, which HTTP/2 has none of,
//!   has its stream reset. Go answers it with status 400.
//! - A connection of a client that no request is on is not read, so a server
//!   that pings it may take it for gone. The next request opens another.
//! - The headers after the body of a request are sent when the body is empty
//!   too. Go drops them, and leaves the server waiting for the body.
//! - An answer with status 204 says no length.

use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use bytes::Bytes;
use h2::{Ping, PingPong, Reason, SendStream};
use http::header::{HeaderMap, HeaderName, HeaderValue};
use nomi_rt::Shared;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::connection::Line;
use crate::flight::failure;
use crate::http::canonical_key;
use crate::mime::Block;
use crate::streams::locked;

mod client;
mod server;

pub(crate) use client::{Asks, Flight, Session};
pub(crate) use server::{Hosting, Stream};

/// What a program asks of HTTP/2, where 0 or what HTTP/2 cannot use is Go's
/// own.
#[derive(Clone)]
pub(crate) struct Limits {
    /// How many requests a client may have going at once.
    streams: u32,
    /// The size of the table that a peer compresses its headers with.
    table: u32,
    frame: u32,
    /// How much of a body may come before it is read, of all of a connection's
    /// and of one.
    connection: u32,
    stream: u32,
    /// The most that a head takes.
    head: u32,
    /// How long a connection is quiet before it is pinged, and how long it has
    /// to answer.
    quiet: Option<Duration>,
    pong: Duration,
    /// How long a connection may take no octet.
    stuck: Option<Duration>,
    /// Whether a client that has as many requests going as the server lets it
    /// waits, and opens no other connection.
    is_strict: bool,
}

impl Limits {
    /// `numbers` and `flags` are `http2_numbers` and `http2_flags` of
    /// std/http.nomi. `head` is the most that a head takes in HTTP/1.
    pub(crate) fn of(numbers: &[i64], flags: &[bool], is_server: bool, head: i64) -> Limits {
        const MOST: i64 = i32::MAX as i64;
        let within = |at: usize, least: i64, most: i64, other: i64| {
            let given = numbers.get(at).copied().unwrap_or_default();
            let given = if given < least || given > most {
                other
            } else {
                given
            };
            u32::try_from(given).unwrap_or(u32::MAX)
        };
        let time = |at: usize| {
            let given = numbers.get(at).copied().unwrap_or_default();
            (given > 0).then(|| Duration::from_nanos(given.unsigned_abs()))
        };
        let (connection, stream) = match is_server {
            true => (1 << 20, 1 << 20),
            false => (1 << 30, 4 << 20),
        };
        Limits {
            streams: within(0, 1, MOST, 250),
            table: within(1, 1, MOST, 4096),
            frame: within(3, 1 << 14, (1 << 24) - 1, 1 << 20),
            connection: within(4, (1 << 16) - 1, MOST, connection),
            stream: within(5, 1, MOST, stream),
            // Ten headers have 32 octets each that HTTP/1 does not count.
            head: u32::try_from(head.saturating_add(320)).unwrap_or(u32::MAX),
            quiet: time(6),
            pong: time(7).unwrap_or(Duration::from_secs(15)),
            stuck: time(8),
            is_strict: flags.first() == Some(&true),
        }
    }
}

/// What a connection was last heard to say, and how it broke.
struct Heard {
    at: Instant,
    broke: Option<(ErrorKind, String)>,
}

impl Heard {
    fn new() -> Shared<Mutex<Heard>> {
        Shared::new(Mutex::new(Heard {
            at: Instant::now(),
            broke: None,
        }))
    }
}

/// A connection as `h2` reads and writes it.
struct Io {
    line: Shared<Line>,
    heard: Shared<Mutex<Heard>>,
    /// Whether a write has begun that is not over.
    waits: bool,
    /// Since when it takes nothing, and how long it may.
    since: Option<Instant>,
    stuck: Option<Duration>,
}

impl Io {
    fn new(line: &Shared<Line>, heard: &Shared<Mutex<Heard>>, limits: &Limits) -> Io {
        Io {
            line: line.clone(),
            heard: heard.clone(),
            waits: false,
            since: None,
            stuck: limits.stuck,
        }
    }

    fn broke(&self, way: &str, error: Error) -> Poll<std::io::Result<usize>> {
        let mut heard = locked(&self.heard);
        if heard.broke.is_none() {
            heard.broke = Some((error.kind(), failure(&self.line, way, &error)));
        }
        Poll::Ready(Err(error))
    }
}

impl AsyncRead for Io {
    fn poll_read(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let read = self.line.read(into.initialize_unfilled());
        match read {
            Ok(count) => {
                let mut heard = locked(&self.heard);
                heard.at = Instant::now();
                if count == 0 && heard.broke.is_none() {
                    heard.broke = Some((ErrorKind::UnexpectedEof, "unexpected EOF".to_owned()));
                }
                into.advance(count);
                Poll::Ready(Ok(()))
            }
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::Interrupted => Poll::Pending,
                _ => self.broke("read", error).map_ok(drop),
            },
        }
    }
}

impl AsyncWrite for Io {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        octets: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let mut waits = self.waits;
        let wrote = self.line.write(octets, &mut waits, false);
        self.waits = waits;
        match wrote {
            Ok(count) => {
                self.since = None;
                Poll::Ready(Ok(count))
            }
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::Interrupted => {
                    let since = *self.since.get_or_insert_with(Instant::now);
                    match self.stuck.is_some_and(|most| since.elapsed() >= most) {
                        true => self.broke("write", ErrorKind::TimedOut.into()),
                        false => Poll::Pending,
                    }
                }
                _ => self.broke("write", error),
            },
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        // One that is closed has nobody to tell.
        let _ = self.line.on(|wire| {
            wire.shut(std::net::Shutdown::Write);
            Ok(())
        });
        Poll::Ready(Ok(()))
    }
}

/// Asks how far something is. Whoever asks looks again.
fn look<T>(poll: impl FnOnce(&mut Context<'_>) -> Poll<T>) -> Poll<T> {
    poll(&mut Context::from_waker(Waker::noop()))
}

/// The pings that a quiet connection is sent.
#[derive(Default)]
struct Pulse {
    pings: Option<PingPong>,
    sent: Option<Instant>,
}

impl Pulse {
    /// Pings the connection when it is time, and answers whether it still
    /// answers.
    fn beats(&mut self, limits: &Limits, heard: &Mutex<Heard>) -> bool {
        let (Some(quiet), Some(pings)) = (limits.quiet, &mut self.pings) else {
            return true;
        };
        if self.sent.is_some() && look(|cx| pings.poll_pong(cx)).is_ready() {
            self.sent = None;
        }
        match self.sent {
            Some(sent) => sent.elapsed() < limits.pong,
            None => {
                let is_quiet = locked(heard).at.elapsed() >= quiet;
                if is_quiet && pings.send_ping(Ping::opaque()).is_ok() {
                    self.sent = Some(Instant::now());
                }
                true
            }
        }
    }
}

/// Go's name for an error of HTTP/2.
fn code(reason: Reason) -> String {
    const NAMES: [&str; 14] = [
        "NO_ERROR",
        "PROTOCOL_ERROR",
        "INTERNAL_ERROR",
        "FLOW_CONTROL_ERROR",
        "SETTINGS_TIMEOUT",
        "STREAM_CLOSED",
        "FRAME_SIZE_ERROR",
        "REFUSED_STREAM",
        "CANCEL",
        "COMPRESSION_ERROR",
        "CONNECT_ERROR",
        "ENHANCE_YOUR_CALM",
        "INADEQUATE_SECURITY",
        "HTTP_1_1_REQUIRED",
    ];
    let number = u32::from(reason);
    let named = NAMES.get(number as usize).map(|&name| name.to_owned());
    named.unwrap_or_else(|| format!("unknown error code 0x{number:x}"))
}

/// Gives `to` as much of `held` as the peer takes, and answers whether that is
/// all of it, or an error when the stream takes no more.
fn flow(to: &mut SendStream<Bytes>, held: &mut Bytes) -> Poll<Result<(), ()>> {
    while !held.is_empty() {
        to.reserve_capacity(held.len());
        // It is told of once, and there may be some that is not new.
        if let Poll::Ready(None | Some(Err(_))) = look(|cx| to.poll_capacity(cx)) {
            return Poll::Ready(Err(()));
        }
        let count = to.capacity().min(held.len());
        if count == 0 {
            return Poll::Pending;
        }
        if to.send_data(held.split_to(count), false).is_err() {
            return Poll::Ready(Err(()));
        }
    }
    Poll::Ready(Ok(()))
}

/// Headers, names and values, as HTTP/2 has them. One that no message may have
/// is left out, and one about the connection, which HTTP/2 has none of.
fn fields<'a>(headers: impl IntoIterator<Item = (&'a str, &'a str)>) -> HeaderMap {
    let mut fields = HeaderMap::new();
    for (name, value) in headers {
        let is_own = matches!(
            &*canonical_key(name),
            "Connection" | "Proxy-Connection" | "Transfer-Encoding" | "Upgrade" | "Keep-Alive"
        );
        let name = HeaderName::from_bytes(name.as_bytes());
        let value = HeaderValue::from_bytes(value.as_bytes());
        if let (false, Ok(name), Ok(value)) = (is_own, name, value) {
            // A map this full takes no more.
            let _ = fields.try_append(name, value);
        }
    }
    fields
}

fn pairs(flat: &[String]) -> impl Iterator<Item = (&str, &str)> {
    flat.chunks_exact(2).map(|pair| (&*pair[0], &*pair[1]))
}

/// The headers that came, by the names that programs know.
fn block(fields: &HeaderMap) -> Block {
    let named = |(name, value): (&HeaderName, &HeaderValue)| {
        (canonical_key(name.as_str()), value.as_bytes().to_vec())
    };
    fields.iter().map(named).collect()
}

/// How long a message says its body is, when it says so once.
fn length(headers: &Block) -> Option<i64> {
    let mut said = crate::mime::values(headers, "Content-Length");
    let one = said.next().filter(|_| said.next().is_none())?;
    let one = std::str::from_utf8(one).ok()?;
    let is_number = one.bytes().all(|b| b.is_ascii_digit());
    one.parse().ok().filter(|_| is_number)
}

#[cfg(test)]
mod tests;
