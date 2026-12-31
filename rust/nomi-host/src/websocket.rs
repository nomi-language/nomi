//! `http/host`'s WebSockets: the frames of RFC 6455 over a connection whose
//! handshake is done, and the closing handshake.
//!
//! One operation reads at a time and one writes, and the others wait for their
//! turn. A ping is answered by whichever is reading. The pings that this end
//! sends of itself go out on the poller's thread, whatever the program does.
//!
//! With permessage-deflate agreed (RFC 7692), a message is sent compressed when
//! that is shorter, and each is compressed by itself, since neither end keeps
//! its window from one to the next.

use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, Weak};
use std::task::Waker;
use std::time::Duration;

use nomi_crypto::compress::{decode, Encoder, Encoding, Failure, Format};
use nomi_num::Int;
use nomi_rt::{Bytes, Halt, Opaque, Shared, Value};

use crate::ask::{begin, Operation, Outside, Turn, Waiting, Wants};
use crate::bytes::xor_repeating;
use crate::connection::{answer, conn, deadline, wall_clock, Line, Put, Way};
use crate::poller;
use crate::random::drawn;
use crate::streams::{locked, CHUNK};
use crate::value::{Answer, Tried};
use crate::{argument, handshake, Acting, Context, Reply};

const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// The first octet of a frame that a message ends with, beside its kind.
const FINAL: u8 = 0x80;

/// The bit there of a compressed message's first frame.
const COMPRESSED: u8 = 0x40;

/// What ends the compressed octets of a message, and is not sent.
const FLUSHED: [u8; 4] = [0, 0, 0xff, 0xff];

const NORMAL: i64 = 1000;
const GOING_AWAY: i64 = 1001;
const PROTOCOL: i64 = 1002;
const NO_STATUS: i64 = 1005;
const ABNORMAL: i64 = 1006;
const INVALID: i64 = 1007;
const TOO_BIG: i64 = 1009;

const SECOND: i64 = 1_000_000_000;

/// How long a close waits for the other end's.
const CLOSES_WITHIN: i64 = 5 * SECOND;

/// The most that a control frame carries.
const CONTROL: usize = 125;

/// What an end requires of the frames that come.
#[derive(Clone, Copy)]
pub(crate) struct Rules {
    /// A client masks what it sends, and a server does not.
    pub(crate) client: bool,
    /// Whether permessage-deflate is agreed.
    pub(crate) deflate: bool,
    /// The longest message, or 0 for any.
    pub(crate) max: i64,
}

#[derive(Debug, PartialEq, Eq)]
struct Frame {
    last: bool,
    kind: u8,
    compressed: bool,
    payload: Vec<u8>,
}

/// What the octets that have come are the start of.
#[derive(Debug, PartialEq, Eq)]
enum Read {
    /// A frame that is not all there.
    More,
    /// This frame, which is so many of them.
    Frame(Frame, usize),
    /// One that breaks the protocol, for this code and reason.
    Bad(i64, String),
}

/// Where the payload of the frame at the start of `octets` is, but for its
/// mask, and that mask.
struct Head {
    at: usize,
    length: u64,
    masked: bool,
}

fn head(octets: &[u8]) -> Option<Head> {
    let second = *octets.get(1)?;
    let (at, length) = match second & 0x7f {
        126 => (4, octets.get(2..4)?),
        127 => (10, octets.get(2..10)?),
        length => {
            return Some(Head {
                at: 2,
                length: length.into(),
                masked: second & 0x80 != 0,
            })
        }
    };
    let length = length.iter().fold(0, |n, &b| n << 8 | u64::from(b));
    let masked = second & 0x80 != 0;
    Some(Head { at, length, masked })
}

/// The frame `octets` start with. `held` is how much of a message came before
/// it, or `None` between two messages.
fn read_frame(octets: &[u8], rules: Rules, held: Option<usize>) -> Read {
    let bad = |why: &str| Read::Bad(PROTOCOL, why.to_owned());
    let &[first, second, ..] = octets else {
        return Read::More;
    };
    let (last, kind) = (first & FINAL != 0, first & 0x0f);
    let compressed = first & COMPRESSED != 0;
    if first & 0x30 != 0 || compressed && !rules.deflate {
        return bad("reserved bits set with no extension agreed");
    }
    if compressed && kind != TEXT && kind != BINARY {
        return bad("RSV1 set on a frame that does not start a message");
    }
    let control = kind & 8 != 0;
    if !matches!(kind, CONTINUATION | TEXT | BINARY | CLOSE | PING | PONG) {
        return Read::Bad(PROTOCOL, format!("unknown opcode {kind}"));
    }
    if control && !last {
        return bad("a fragmented control frame");
    }
    if control && usize::from(second & 0x7f) > CONTROL {
        return bad("a control frame over 125 bytes");
    }
    match (second & 0x80 != 0, rules.client) {
        (true, true) => return bad("a masked frame from the server"),
        (false, false) => return bad("an unmasked frame from the client"),
        _ => {}
    }
    let Some(head) = head(octets) else {
        return Read::More;
    };
    if head.length >> 63 != 0 {
        return bad("a frame length with its top bit set");
    }
    if !control {
        match (kind, held) {
            (CONTINUATION, None) => return bad("a continuation frame with no message to continue"),
            (TEXT | BINARY, Some(_)) => {
                return bad("a new message began before the last one ended")
            }
            _ => {}
        }
        let whole = head.length.saturating_add(held.unwrap_or(0) as u64);
        if rules.max > 0 && whole > rules.max.unsigned_abs() {
            return Read::Bad(TOO_BIG, format!("a message over {} bytes", rules.max));
        }
    }
    let Some((payload, used)) = payload(octets, &head) else {
        return Read::More;
    };
    let frame = Frame {
        last,
        kind,
        compressed,
        payload,
    };
    Read::Frame(frame, used)
}

/// The payload after `head`, and where it ends.
fn payload(octets: &[u8], head: &Head) -> Option<(Vec<u8>, usize)> {
    let start = head.at + if head.masked { 4 } else { 0 };
    let end = usize::try_from(head.length).ok()?.checked_add(start)?;
    let payload = octets.get(start..end)?;
    Some(match head.masked {
        true => (
            xor_repeating(payload, &octets[head.at..start]).to_vec(),
            end,
        ),
        false => (payload.to_vec(), end),
    })
}

/// A message's octets as they are sent compressed, when that is shorter.
fn deflated(payload: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = Encoder::new(&Encoding {
        format: Format::Deflate,
        level: -1,
        name: "",
        comment: "",
        modified: 0,
        os: 0,
        dictionary: None,
    });
    let mut packed = encoder.write(payload);
    packed.extend(encoder.flush());
    let packed = packed.strip_suffix(&FLUSHED)?;
    (packed.len() < payload.len()).then(|| packed.to_vec())
}

/// A compressed message's octets, of which there are at most `max`, or any
/// number when that is 0. Otherwise the code and the reason to end with.
fn inflated(payload: &[u8], max: i64) -> Result<Vec<u8>, (i64, String)> {
    // An empty last block ends what has no end of its own.
    let whole = [payload, &FLUSHED, &[1, 0, 0, 0xff, 0xff]].concat();
    let most = if max > 0 { max } else { i64::MAX };
    decode(Format::Deflate, &whole, most, None).map_err(|failure| match failure {
        Failure::TooLarge => (
            TOO_BIG,
            format!("a message over {max} bytes once decompressed"),
        ),
        _ => (
            INVALID,
            "a compressed message that does not decompress".to_owned(),
        ),
    })
}

/// One frame with its last bit set, masked with `mask` when there is one.
/// `kind` has [`COMPRESSED`] too when that is what the payload is.
fn write_frame(kind: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut out = vec![FINAL | kind];
    let bit = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        length @ 0..=125 => out.push(bit | length as u8),
        length @ 126..=0xffff => {
            out.push(bit | 126);
            out.extend((length as u16).to_be_bytes());
        }
        length => {
            out.push(bit | 127);
            out.extend((length as u64).to_be_bytes());
        }
    }
    match mask {
        Some(mask) => {
            out.extend(mask);
            out.extend(&xor_repeating(payload, &mask)[..]);
        }
        None => out.extend(payload),
    }
    out
}

/// Whether a close frame may carry the code.
fn is_code(code: i64) -> bool {
    matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
}

fn close_payload(code: i64, reason: &str) -> Vec<u8> {
    let mut end = reason.len().min(CONTROL - 2);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = (code as u16).to_be_bytes().to_vec();
    out.extend(&reason.as_bytes()[..end]);
    out
}

/// The name and the fields of a `websocket.Error`.
type Parts = Vec<String>;

fn ended_with(kind: &str, code: i64, reason: &str) -> Parts {
    vec![kind.to_owned(), code.to_string(), reason.to_owned()]
}

fn invalid(why: String) -> Result<Reply, Halt> {
    let parts = vec!["Invalid".to_owned(), format!("websocket: {why}")];
    answer(Tried::<(), _>(Err(parts)))
}

/// How a connection ended: cleanly, or with this.
type Ended = Result<(), Parts>;

#[derive(Default)]
struct State {
    /// What has come and is of no frame that was read.
    came: Vec<u8>,
    is_read: bool,
    is_written: bool,
    /// The last frame this end sends is on its way or gone.
    says_no_more: bool,
    ended: Option<Ended>,
}

/// Either end of a WebSocket.
pub(crate) struct Socket {
    line: Shared<Line>,
    rules: Rules,
    /// How long a read waits for a frame, or 0.
    idle: i64,
    id: i64,
    protocol: String,
    state: Mutex<State>,
    /// Who waits for a turn, or for the end.
    turns: Shared<Waiting>,
}

impl Opaque for Socket {
    fn type_name(&self) -> &str {
        "http/host.Handle"
    }
}

/// What a program sets of a WebSocket, beside its rules, in nanoseconds.
#[derive(Clone, Copy)]
pub(crate) struct Times {
    pub(crate) ping: i64,
    pub(crate) idle: i64,
}

impl Socket {
    pub(crate) fn over(
        line: Shared<Line>,
        rules: Rules,
        times: Times,
        protocol: String,
    ) -> Result<Shared<Socket>, Halt> {
        static LAST: AtomicI64 = AtomicI64::new(0);
        line.until(Way::Read, 0);
        line.until(Way::Write, 0);
        let socket = Shared::new(Socket {
            line,
            rules,
            idle: times.idle.max(0),
            id: LAST.fetch_add(1, Ordering::Relaxed) + 1,
            protocol,
            state: Mutex::default(),
            turns: Shared::default(),
        });
        if times.ping > 0 {
            let every = Duration::from_nanos(times.ping.unsigned_abs());
            let pinged = Shared::downgrade(&socket);
            let failed = |error| Halt::unsupported(format!("nothing to ping on: {error}"));
            poller::every(every, move || Ping::of(&pinged)).map_err(failed)?;
        }
        Ok(socket)
    }

    fn ended(&self) -> Option<Ended> {
        locked(&self.state).ended.clone()
    }

    /// Closes the connection, for this unless it has ended before.
    fn tear_down(&self, ended: Ended) {
        locked(&self.state).ended.get_or_insert(ended);
        self.line.close();
        self.turns.wake_all();
    }

    /// The end that a failed read or write of the connection is.
    fn failure(&self, way: &str, error: &Error) -> Parts {
        let why = match error.kind() {
            ErrorKind::UnexpectedEof => "the connection ended with no close frame".to_owned(),
            _ => self.line.says(way, error),
        };
        ended_with("Closed", ABNORMAL, &why)
    }

    /// Reads what has come of the connection.
    fn fill(&self) -> std::io::Result<()> {
        let mut chunk = vec![0; CHUNK];
        match self.line.read(&mut chunk)? {
            0 => Err(ErrorKind::UnexpectedEof.into()),
            count => {
                locked(&self.state).came.extend(&chunk[..count]);
                Ok(())
            }
        }
    }

    /// A wait for a turn, unless `is_free` says that it may be had by now.
    fn wait(&self, waker: &Waker, is_free: impl FnOnce(&State) -> bool) -> Outside {
        let wait = self.turns.list(waker);
        let state = locked(&self.state);
        if is_free(&state) || state.ended.is_some() {
            drop(state);
            waker.wake_by_ref();
        }
        wait
    }

    /// Takes the turn to read, when no other has it.
    fn reads(&self) -> bool {
        !std::mem::replace(&mut locked(&self.state).is_read, true)
    }

    fn sending(
        self: &Shared<Socket>,
        kind: u8,
        payload: &[u8],
        within: i64,
    ) -> Result<Sending, Halt> {
        let mask = self.rules.client.then(drawn).transpose()?;
        Ok(Sending {
            socket: self.clone(),
            octets: write_frame(kind, payload, mask),
            last: kind == CLOSE,
            within,
            put: None,
        })
    }
}

/// A ping that a socket sends of itself. In WebAssembly nothing would send it
/// (`poller::every`).
#[cfg_attr(target_family = "wasm", allow(dead_code))]
struct Ping {
    sending: Sending,
    wait: Option<Outside>,
}

impl Ping {
    fn of(socket: &Weak<Socket>) -> Option<Ping> {
        let sending = socket.upgrade()?.sending(PING, &[], 0).ok()?;
        let wait = None;
        Some(Ping { sending, wait })
    }
}

#[cfg(not(target_family = "wasm"))]
impl poller::Task for Ping {
    fn go(&mut self, waker: &Waker) -> Option<bool> {
        self.wait = None;
        let Some(sent) = self.sending.go() else {
            self.wait = Some(self.sending.wait(waker));
            return None;
        };
        if let Sent::Failed(error) = &sent {
            let socket = &self.sending.socket;
            socket.tear_down(Err(socket.failure("write", error)));
        }
        Some(matches!(sent, Sent::Yes))
    }
}

/// A frame on its way out, once it is its turn.
struct Sending {
    socket: Shared<Socket>,
    octets: Vec<u8>,
    /// It is a close frame.
    last: bool,
    /// How long it may take, or 0.
    within: i64,
    put: Option<Put>,
}

enum Sent {
    Yes,
    /// The last frame went before it.
    TooLate,
    Failed(Error),
}

impl Sending {
    fn go(&mut self) -> Option<Sent> {
        let put = match &mut self.put {
            Some(put) => put,
            None => {
                let mut state = locked(&self.socket.state);
                if state.is_written {
                    return None;
                }
                if state.ended.is_some() || state.says_no_more {
                    return Some(Sent::TooLate);
                }
                state.is_written = true;
                state.says_no_more = self.last;
                let until = match self.within {
                    0 => 0,
                    within => wall_clock().saturating_add(within),
                };
                self.socket.line.until(Way::Write, until);
                let octets = std::mem::take(&mut self.octets);
                self.put.insert(Put::new(&self.socket.line, octets))
            }
        };
        let sent = put.go()?;
        self.end();
        Some(sent.map_or_else(Sent::Failed, |()| Sent::Yes))
    }

    /// Leaves the turn to the next.
    fn end(&mut self) {
        if self.put.take().is_some() {
            locked(&self.socket.state).is_written = false;
            self.socket.turns.wake_all();
        }
    }

    /// What it waits for when it has not gone.
    fn wait(&self, waker: &Waker) -> Outside {
        match &self.put {
            Some(put) => put.wait(waker),
            None => self.socket.wait(waker, |state| !state.is_written),
        }
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.end();
    }
}

/// A turn to read, which ends with this.
struct Reads(Shared<Socket>);

impl Drop for Reads {
    fn drop(&mut self) {
        locked(&self.0.state).is_read = false;
        self.0.turns.wake_all();
    }
}

/// The start of a message.
struct Message {
    /// Of its first frame.
    kind: u8,
    compressed: bool,
    octets: Vec<u8>,
}

/// `ws_receive` in progress.
struct Receiving {
    socket: Shared<Socket>,
    turn: Option<Reads>,
    /// A frame that is sent before it goes on, and how the connection then
    /// ends when it does.
    sending: Option<(Sending, Option<Ended>)>,
    message: Option<Message>,
    /// Whether the wait for a frame has yet to start.
    waits: bool,
}

impl Receiving {
    /// Ends the connection with a close frame that says why.
    fn fail(&mut self, code: i64, reason: &str) -> Result<(), Halt> {
        self.close_with(code, reason, ended_with("Protocol", code, reason))
    }

    fn close_with(&mut self, code: i64, reason: &str, ended: Parts) -> Result<(), Halt> {
        let payload = close_payload(code, reason);
        let close = self.socket.sending(CLOSE, &payload, SECOND)?;
        self.sending = Some((close, Some(Err(ended))));
        Ok(())
    }

    /// The other end's close frame, which is answered with the same code.
    fn closed(&mut self, payload: &[u8]) -> Result<(), Halt> {
        let (code, reason) = match payload {
            [] => (NO_STATUS, ""),
            [_] => return self.fail(PROTOCOL, "a close frame of one byte"),
            [high, low, reason @ ..] => {
                let code = i64::from(u16::from_be_bytes([*high, *low]));
                if !is_code(code) {
                    return self.fail(PROTOCOL, &format!("close code {code} is not allowed"));
                }
                match std::str::from_utf8(reason) {
                    Ok(reason) => (code, reason),
                    Err(_) => return self.fail(INVALID, "a close reason that is not UTF-8"),
                }
            }
        };
        let echo = &payload[..payload.len().min(2)];
        let ended = match code {
            NORMAL | GOING_AWAY | NO_STATUS => Ok(()),
            _ => Err(ended_with("Closed", code, reason)),
        };
        let close = self.socket.sending(CLOSE, echo, 0)?;
        self.sending = Some((close, Some(ended)));
        Ok(())
    }

    /// Takes a frame, and answers the message it ends.
    fn take(&mut self, frame: Frame) -> Result<Option<Bytes>, Halt> {
        match frame.kind {
            PING => {
                let pong = self.socket.sending(PONG, &frame.payload, 0)?;
                self.sending = Some((pong, None));
                return Ok(None);
            }
            PONG => return Ok(None),
            CLOSE => {
                self.closed(&frame.payload)?;
                return Ok(None);
            }
            _ => {}
        }
        let mut message = self.message.take().unwrap_or(Message {
            kind: frame.kind,
            compressed: frame.compressed,
            octets: Vec::new(),
        });
        message.octets.extend(frame.payload);
        if !frame.last {
            self.message = Some(message);
            return Ok(None);
        }
        let octets = match message.compressed {
            true => inflated(&message.octets, self.socket.rules.max),
            false => Ok(message.octets),
        };
        let octets = match octets {
            Ok(octets) => octets,
            Err((code, why)) => {
                self.fail(code, &why)?;
                return Ok(None);
            }
        };
        if message.kind == TEXT && std::str::from_utf8(&octets).is_err() {
            self.fail(INVALID, "a text message that is not UTF-8")?;
            return Ok(None);
        }
        Ok(Some(Bytes::from(
            &[&[message.kind], &octets[..]].concat()[..],
        )))
    }
}

type Received = Tried<Option<Bytes>, Parts>;

impl Operation for Receiving {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let waits = |wait| Ok(Turn::Wait(Wants::Outside(wait)));
        loop {
            if let Some((sending, ended)) = &mut self.sending {
                // The connection ends the same when it could not be sent.
                if sending.go().is_none() {
                    return waits(sending.wait(&cx.waker()));
                }
                if let Some(ended) = ended.take() {
                    self.socket.tear_down(ended);
                }
                self.sending = None;
            }
            if let Some(ended) = self.socket.ended() {
                return Ok(Turn::Done(Tried(ended.map(|()| None::<Bytes>)).answer()));
            }
            if self.turn.is_none() {
                if !self.socket.reads() {
                    return waits(self.socket.wait(&cx.waker(), |state| !state.is_read));
                }
                self.turn = Some(Reads(self.socket.clone()));
            }
            if std::mem::take(&mut self.waits) {
                let until = match self.socket.idle {
                    0 => 0,
                    idle => wall_clock().saturating_add(idle),
                };
                self.socket.line.until(Way::Read, until);
            }
            let read = {
                let came = &mut locked(&self.socket.state).came;
                let held = self.message.as_ref().map(|message| message.octets.len());
                let read = read_frame(came, self.socket.rules, held);
                if let Read::Frame(_, used) = read {
                    came.drain(..used);
                }
                read
            };
            match read {
                Read::Bad(code, why) => self.fail(code, &why)?,
                Read::Frame(frame, _) => {
                    self.waits = true;
                    if let Some(message) = self.take(frame)? {
                        let received: Received = Tried(Ok(Some(message)));
                        return Ok(Turn::Done(received.answer()));
                    }
                }
                Read::More => match self.socket.fill() {
                    Ok(()) => {}
                    Err(error) => match error.kind() {
                        ErrorKind::Interrupted => {}
                        ErrorKind::WouldBlock => {
                            return waits(self.socket.line.wait(Way::Read, &cx.waker()));
                        }
                        ErrorKind::TimedOut if self.socket.idle > 0 => {
                            let ended = vec!["Timeout".to_owned()];
                            self.close_with(GOING_AWAY, "idle timeout", ended)?;
                        }
                        _ => {
                            let ended = self.socket.failure("read", &error);
                            self.socket.tear_down(Err(ended));
                        }
                    },
                },
            }
        }
    }
}

/// `ws_send` or `ws_ping` in progress.
struct Giving(Sending);

impl Operation for Giving {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let Some(sent) = self.0.go() else {
            return Ok(Turn::Wait(Wants::Outside(self.0.wait(&cx.waker()))));
        };
        let sent = match sent {
            Sent::Yes => Ok(()),
            Sent::TooLate => Err(ended_with("Closed", ABNORMAL, "the connection is closed")),
            Sent::Failed(error) => {
                let ended = self.0.socket.failure("write", &error);
                self.0.socket.tear_down(Err(ended.clone()));
                Err(ended)
            }
        };
        Ok(Turn::Done(Tried(sent).answer()))
    }
}

/// `ws_close` in progress. Its close frame goes first.
struct Closing {
    socket: Shared<Socket>,
    sending: Option<Sending>,
    /// The turn to read for the other end's, or `None` when another reads.
    turn: Option<Reads>,
    /// When it waits no longer.
    until: i64,
}

impl Closing {
    /// Reads frames until the other end's close frame or no more come.
    fn drain(&self) -> Option<()> {
        loop {
            let closes = {
                let came = &mut locked(&self.socket.state).came;
                match head(came).and_then(|head| payload(came, &head)) {
                    None => None,
                    Some((_, used)) => {
                        let first = came[0];
                        came.drain(..used);
                        Some(first & 0x0f == CLOSE)
                    }
                }
            };
            match closes {
                Some(true) => return Some(()),
                Some(false) => {}
                None => match self.socket.fill() {
                    Ok(()) => {}
                    Err(error) => match error.kind() {
                        ErrorKind::Interrupted => {}
                        ErrorKind::WouldBlock => return None,
                        _ => return Some(()),
                    },
                },
            }
        }
    }
}

impl Operation for Closing {
    fn go(&mut self, cx: &mut dyn Context, _: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let done = || Ok(Turn::Done(Tried::<(), Parts>(Ok(())).answer()));
        if let Some(sending) = &mut self.sending {
            let Some(sent) = sending.go() else {
                return Ok(Turn::Wait(Wants::Outside(sending.wait(&cx.waker()))));
            };
            self.sending = None;
            self.until = wall_clock().saturating_add(CLOSES_WITHIN);
            match sent {
                Sent::Failed(error) => {
                    let ended = self.socket.failure("write", &error);
                    self.socket.tear_down(Err(ended));
                }
                Sent::TooLate => {}
                Sent::Yes if self.socket.reads() => {
                    self.turn = Some(Reads(self.socket.clone()));
                    self.socket.line.until(Way::Read, self.until);
                }
                Sent::Yes => {}
            }
        }
        if self.socket.ended().is_some() {
            return done();
        }
        let is_over = match self.turn {
            Some(_) => self.drain().is_some(),
            None => wall_clock() >= self.until,
        };
        if !is_over {
            let waker = &cx.waker();
            return Ok(Turn::Wait(Wants::Outside(match self.turn {
                Some(_) => self.socket.line.wait(Way::Read, waker),
                None => {
                    let ends = self.socket.wait(waker, |_| false);
                    ends.by(deadline(self.until))
                }
            })));
        }
        self.socket.tear_down(Ok(()));
        done()
    }
}

fn socket(a: &[Value]) -> Result<Shared<Socket>, Halt> {
    argument(a, 0)
}

fn number(a: &[Value], at: usize) -> Result<i64, Halt> {
    Ok(argument::<&Int>(a, at)?.saturated())
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.ws_open" => |_, a| {
            let rules = Rules {
                client: argument(a, 1)?,
                deflate: argument(a, 2)?,
                max: number(a, 3)?,
            };
            let times = Times {
                ping: number(a, 4)?,
                idle: number(a, 5)?,
            };
            let line = conn(a)?.line.clone();
            answer(Socket::over(line, rules, times, String::new())?)
        },
        "http/host.ws_connect" => handshake::connect,
        "http/host.ws_protocol" => |_, a| answer(&*socket(a)?.protocol),
        "http/host.ws_id" => |_, a| answer(socket(a)?.id),
        "http/host.ws_receive" => |cx, a| {
            let receiving = Receiving {
                socket: socket(a)?,
                turn: None,
                sending: None,
                message: None,
                waits: true,
            };
            begin(cx, receiving)
        },
        "http/host.ws_send" => |cx, a| {
            let (is_text, data) = (argument(a, 1)?, argument::<&[u8]>(a, 2)?);
            if is_text && std::str::from_utf8(data).is_err() {
                return invalid("a text message must be UTF-8".into());
            }
            let kind = if is_text { TEXT } else { BINARY };
            let socket = socket(a)?;
            let packed = socket.rules.deflate.then(|| deflated(data)).flatten();
            let sending = match &packed {
                Some(packed) => socket.sending(kind | COMPRESSED, packed, 0)?,
                None => socket.sending(kind, data, 0)?,
            };
            begin(cx, Giving(sending))
        },
        "http/host.ws_ping" => |cx, a| {
            let data = argument::<&[u8]>(a, 1)?;
            if data.len() > CONTROL {
                return invalid("a ping payload over 125 bytes".into());
            }
            let sending = socket(a)?.sending(PING, data, 0)?;
            begin(cx, Giving(sending))
        },
        "http/host.ws_close" => |cx, a| {
            let (code, reason) = (number(a, 1)?, argument::<&str>(a, 2)?);
            if !is_code(code) || code == 1004 {
                return invalid(format!("close code {code} cannot be sent"));
            }
            if reason.len() > CONTROL - 2 {
                return invalid("a close reason over 123 bytes".into());
            }
            let socket = socket(a)?;
            let payload = close_payload(code, reason);
            let closing = Closing {
                sending: Some(socket.sending(CLOSE, &payload, CLOSES_WITHIN)?),
                socket,
                turn: None,
                until: 0,
            };
            begin(cx, closing)
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{shown, Caller};

    fn rules(client: bool, max: i64) -> Rules {
        Rules {
            client,
            deflate: false,
            max,
        }
    }

    #[test]
    fn a_frame_is_read_as_it_was_written() {
        for length in [0, 1, 125, 126, 0xffff, 0x10000] {
            let payload = vec![7; length];
            for mask in [None, Some([1, 2, 3, 4])] {
                let octets = write_frame(BINARY, &payload, mask);
                let rules = rules(mask.is_none(), 0);
                let cut = &octets[..octets.len() - 1];
                assert_eq!(read_frame(cut, rules, None), Read::More);
                let frame = Frame {
                    last: true,
                    kind: BINARY,
                    compressed: false,
                    payload: payload.clone(),
                };
                let whole = Read::Frame(frame, octets.len());
                assert_eq!(read_frame(&octets, rules, None), whole);
            }
        }
    }

    /// Two open ends in memory. The client takes messages of 4 bytes at most.
    fn sockets(cx: &mut Caller) -> [Value; 2] {
        ends(cx, 4, false)
    }

    fn ends(cx: &mut Caller, most: i64, deflate: bool) -> [Value; 2] {
        let ends = cx.call("http/host.ws_pipe", &[]);
        let ends: Vec<&Value> = crate::value::Arg::read(&ends).expect("a list");
        [(0, true, most), (1, false, 0)].map(|(at, client, max)| {
            let none = 0i64.answer();
            let args = [
                ends[at].clone(),
                client.answer(),
                deflate.answer(),
                max.answer(),
                none.clone(),
                none,
            ];
            cx.call("http/host.ws_open", &args)
        })
    }

    fn receive(cx: &mut Caller, socket: &Value) -> String {
        shown(&cx.call("http/host.ws_receive", std::slice::from_ref(socket)))
    }

    #[test]
    fn a_message_crosses_and_a_close_ends_both() {
        let mut cx = Caller::default();
        let [client, server] = sockets(&mut cx);
        let data = |octets: &[u8]| Bytes::from(octets).answer();
        cx.must("http/host.ws_ping", &[client.clone(), data(b"p")]);
        cx.must(
            "http/host.ws_send",
            &[client.clone(), true.answer(), data(b"hi")],
        );
        // The kind of a message is before it.
        assert_eq!(receive(&mut cx, &server), "Ok(Some([1, 104, 105]))");
        let close = [client.clone(), 1000i64.answer(), "bye".answer()];
        let closing = cx.begin("http/host.ws_close", &close);
        assert_eq!(receive(&mut cx, &server), "Ok(None())");
        assert_eq!(shown(&cx.finish(closing)), "Ok(<Unit>)");
        assert_eq!(receive(&mut cx, &client), "Ok(None())");
        let late = cx.call(
            "http/host.ws_send",
            &[client, false.answer(), data(b"late")],
        );
        assert!(shown(&late).contains("the connection is closed"));
    }

    #[test]
    fn a_compressed_message_crosses_both_ways() {
        let mut cx = Caller::default();
        let [client, server] = ends(&mut cx, 0, true);
        let long = b"again and ".repeat(9000);
        for (from, to) in [(&client, &server), (&server, &client)] {
            // The last three are not shorter compressed.
            for data in [&long[..], &[0; 40], b"abc", b"", &[1, 2, 3, 4, 5, 6, 7, 8]] {
                let sent = Bytes::from(data).answer();
                let args = [from.clone(), false.answer(), sent];
                let sending = cx.begin("http/host.ws_send", &args);
                let got = receive(&mut cx, to);
                assert_eq!(shown(&cx.finish(sending)), "Ok(<Unit>)");
                let want = Bytes::from(&[&[BINARY], data].concat()[..]).answer();
                assert!(got == format!("Ok(Some({}))", shown(&want)), "{got:.200}");
            }
        }
        assert!(deflated(&long).is_some_and(|packed| packed.len() < 1000));
        assert_eq!(deflated(b"abc"), None);
    }

    /// The example of RFC 7692, section 7.2.3.1.
    #[test]
    fn a_compressed_message_is_read_as_the_rfc_has_it() {
        let hello = [0xf2, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00];
        assert_eq!(inflated(&hello, 5).as_deref(), Ok(&b"Hello"[..]));
        let too_big = inflated(&hello, 4).unwrap_err();
        assert_eq!(too_big.0, TOO_BIG);
        assert_eq!(too_big.1, "a message over 4 bytes once decompressed");
        assert_eq!(inflated(&[0xff], 0).unwrap_err().0, INVALID);
    }

    #[test]
    fn a_message_over_the_limit_ends_both() {
        let mut cx = Caller::default();
        let [client, server] = sockets(&mut cx);
        let long = Bytes::from(&b"12345"[..]).answer();
        cx.must("http/host.ws_send", &[server.clone(), true.answer(), long]);
        let ended = receive(&mut cx, &client);
        assert!(ended.contains("a message over 4 bytes"), "{ended}");
        let ended = receive(&mut cx, &server);
        assert!(
            ended.contains("Closed") && ended.contains("1009"),
            "{ended}"
        );
    }
}
