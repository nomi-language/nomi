//! What a server answers a request with: the head it makes of what the
//! program says, and the body in the framing that goes with it.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::task::Waker;

use nomi_num::Int;
use nomi_rt::Shared;

use crate::ask::{Outside, Turn, Wants};
use crate::connection::{Line, Put, Way};
use crate::http::{canonical_key, format_time, headers, headers_wire, status_text};
use crate::http1::{chunk, has_body, is_framing};
use crate::inbox::Body;
use crate::sniff::content_type;
use crate::streams::locked;

/// How much of a body is held back, so that a short one goes with its length.
const HELD: usize = 2048;

/// How much of a stream is read before the head is sent.
pub(crate) const SNIFFED: usize = 512;

/// How much of a request's body that nobody read is read for the sake of the
/// next request.
const DRAINS: u64 = 256 << 10;

/// Why the program's body is not one the response has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unfit {
    /// The status has none.
    NoBody,
    TooLong,
    /// The same over HTTP/2.
    PastLength,
}

impl Unfit {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Unfit::NoBody => "http: request method or response status code does not allow body",
            Unfit::TooLong => "http: wrote more than the declared Content-Length",
            Unfit::PastLength => "http2: handler wrote more than declared Content-Length",
        }
    }
}

/// What of a request its answer depends on.
#[derive(Clone, Default)]
pub(crate) struct Asked {
    pub(crate) is_head: bool,
    pub(crate) version: (i64, i64),
    /// Its `Connection`.
    pub(crate) connection: String,
    /// How long it says its body is.
    pub(crate) length: i64,
    /// Whether it waited to be asked for its body.
    pub(crate) expects: bool,
}

/// The items of a header that lists them.
pub(crate) fn has_word(list: &str, word: &str) -> bool {
    let mut words = list.split([' ', ',', '\t']);
    words.any(|other| other.eq_ignore_ascii_case(word))
}

#[derive(Default)]
struct Head {
    status: i64,
    headers: Vec<String>,
}

/// An answer on its way to a client, over either version of HTTP.
pub(crate) trait Answers: Send {
    /// The status and the headers it starts with. A status that says that the
    /// answer is still to come goes ahead of it.
    fn begin(&mut self, status: i64, given: Vec<String>);

    /// Takes octets of the body, and answers whether what is held is more
    /// than it holds back.
    fn write(&mut self, octets: &[u8]) -> Result<bool, Unfit>;

    /// How much more of a body there may be, when that is said and nothing
    /// past it is sent.
    fn room(&self) -> Option<i64>;

    /// Whether the head goes once so much of a stream came.
    fn starts(&self, came: usize) -> bool;

    /// What comes after the body, of the names that were announced.
    fn end_with(&mut self, trailers: Vec<String>);

    /// Gives the answer up: nothing more of it is sent, and its client sees that
    /// its body is not whole.
    fn fail(&mut self);

    /// Sends what is held, and the end of the body when this is the last of
    /// it. Answers how that went. `waker` is of whoever waits for it.
    fn send(&mut self, waker: &Waker, now: i64, last: bool) -> Turn<Result<(), String>>;

    /// Is done with the rest of the request.
    fn finish(&mut self, waker: &Waker) -> Turn<()>;

    fn has_head(&self) -> bool;

    /// Sets when a read or a write for it fails, or takes that away with 0.
    fn until(&mut self, way: Way, at: i64);

    /// Leaves the request's body as it is when the answer starts.
    fn allow_full_duplex(&mut self);

    /// Whether the connection serves the next request, once this is sent.
    fn keeps(&self) -> bool;

    /// Whether the client may still send when it does not.
    fn lingers(&self) -> bool;

    /// The lines for the server's log.
    fn take_log(&mut self) -> Vec<String>;
}

pub(crate) struct Response {
    line: Shared<Line>,
    asked: Asked,
    body: Shared<Mutex<Body>>,
    /// Whether the server lets a connection serve more than one request.
    keeps_alive: Shared<AtomicBool>,
    head: Option<Head>,
    head_is_sent: bool,
    /// The body's octets that are not sent.
    held: Vec<u8>,
    written: i64,
    /// How long the body is said to be, or -1.
    length: i64,
    chunked: bool,
    /// The names that are announced, and what they came to.
    announced: Vec<String>,
    trailers: Vec<String>,
    /// How much more of the request's body may be read and dropped.
    drains: u64,
    /// Whether the request's body is left as it is.
    full_duplex: bool,
    /// Whether the connection ends with it.
    closes: bool,
    /// Whether the client may still send when it does.
    lingers: bool,
    out: Vec<u8>,
    put: Option<Put>,
    broken: Option<String>,
    /// The lines for the server's log.
    log: Vec<String>,
}

impl Response {
    pub(crate) fn new(
        line: &Shared<Line>,
        body: &Shared<Mutex<Body>>,
        asked: Asked,
        keeps_alive: Shared<AtomicBool>,
    ) -> Response {
        Response {
            line: line.clone(),
            asked,
            body: body.clone(),
            keeps_alive,
            head: None,
            head_is_sent: false,
            held: Vec::new(),
            written: 0,
            length: -1,
            chunked: false,
            announced: Vec::new(),
            trailers: Vec::new(),
            drains: DRAINS,
            full_duplex: false,
            closes: false,
            lingers: false,
            out: Vec::new(),
            put: None,
            broken: None,
            log: Vec::new(),
        }
    }

    fn is_new(&self) -> bool {
        self.asked.version >= (1, 1)
    }

    fn status(&self) -> i64 {
        self.head.as_ref().map_or(200, |head| head.status)
    }

    /// Moves the body's octets on to what goes out.
    fn frame(&mut self, last: bool) {
        let held = std::mem::take(&mut self.held);
        if self.head_is_sent && !self.asked.is_head {
            match self.chunked {
                true => self.out.extend(chunk(&held)),
                false => self.out.extend(held),
            }
        }
        if last && self.chunked {
            // It ends once.
            self.chunked = false;
            let trailers = self.final_trailers();
            self.out.extend(format!("0\r\n{trailers}\r\n").bytes());
        }
    }

    /// Reads what is left of the request before the answer's head goes, since
    /// a client may read nothing until it has sent all of it.
    fn settle(&mut self) -> Option<()> {
        let mut body = locked(&self.body);
        self.closes |= self.ends_connection();
        if self.asked.expects && !body.is_read() {
            self.closes = true;
        }
        if self.asked.length == 0 || self.closes || self.full_duplex || body.is_read() {
            return Some(());
        }
        if body.left().is_some_and(|left| left >= DRAINS) || !body.drain(&mut self.drains)? {
            self.closes = true;
            self.lingers = true;
        } else {
            body.close();
        }
        Some(())
    }

    fn header(&self, name: &str) -> Option<&str> {
        value(&self.head.as_ref()?.headers, name)
    }

    /// Whether a client of HTTP/1.0 asked to keep the connection.
    fn is_kept(&self) -> bool {
        self.asked.version == (1, 0) && has_word(&self.asked.connection, "keep-alive")
    }

    /// Whether the answer says how long it is, in one way or another.
    fn has_length(&self) -> bool {
        self.asked.is_head || self.length != -1 || !has_body(self.status())
    }

    /// Whether the connection ends for what the request or the headers say.
    fn ends_connection(&self) -> bool {
        let wants = has_word(&self.asked.connection, "close");
        let keeps = self.is_kept() && self.has_length();
        (!keeps && (!self.is_new() || wants))
            || self.header("Connection") == Some("close")
            || !self.keeps_alive.load(Ordering::Relaxed)
    }

    /// Writes the head. `last` is whether what is held is the whole body.
    fn start(&mut self, now: i64, last: bool) {
        self.head_is_sent = true;
        let status = self.status();
        let given = self
            .head
            .as_ref()
            .map_or_else(Vec::new, |head| head.headers.clone());
        let all = |name| {
            let (pairs, _) = given.as_chunks::<2>();
            let named = pairs.iter().filter(move |pair| is(&pair[0], name));
            named.map(|pair| pair[1].as_str())
        };
        let encoding = all("Transfer-Encoding").next().unwrap_or_default();
        let has_length = all("Content-Length").next().is_some();
        // What the server adds, in the order it adds it in.
        let mut added: BTreeMap<u8, (&str, String)> = BTreeMap::new();
        let mut dropped: Vec<&str> = Vec::new();
        let is_whole = last && all("Trailer").next().is_none() && encoding.is_empty();
        let counts = !self.asked.is_head || !self.held.is_empty();
        if is_whole && has_body(status) && !has_length && counts {
            self.length = self.held.len() as i64;
            added.insert(1, ("Content-Length", self.length.to_string()));
        }
        // Whether it ends the connection may have changed with that length.
        let is_asked = !self.asked.expects || locked(&self.body).is_read();
        if is_asked && !self.lingers {
            self.closes = self.ends_connection();
        }
        if self.is_kept() && self.has_length() && all("Connection").next().is_none() {
            added.insert(3, ("Connection", "keep-alive".to_owned()));
        }
        if has_body(status) {
            let coded = all("Content-Encoding")
                .next()
                .is_some_and(|c| !c.is_empty());
            let is_plain = !coded && encoding.is_empty() && !self.held.is_empty();
            if is_plain && all("Content-Type").next().is_none() {
                let sniffed = content_type(&self.held[..self.held.len().min(HELD)]);
                added.insert(2, ("Content-Type", sniffed.to_owned()));
            }
        } else {
            dropped.extend(["Content-Length", "Transfer-Encoding"]);
            if status == 304 {
                dropped.push("Content-Type");
            }
        }
        if all("Date").next().is_none() {
            added.insert(0, ("Date", format_time(&Int::from(now))));
        }
        let mut known = self.length != -1;
        if known && !encoding.is_empty() && encoding != "identity" {
            let coding = nomi_text::quote::quote(encoding.as_bytes());
            self.log.push(format!(
                "http: WriteHeader called with both Transfer-Encoding of {coding} and a Content-Length of {}",
                self.length
            ));
            dropped.push("Content-Length");
            known = false;
        }
        if self.asked.is_head || !has_body(status) || known {
            dropped.push("Transfer-Encoding");
        } else if self.is_new() && encoding != "identity" {
            self.chunked = true;
            added.insert(4, ("Transfer-Encoding", "chunked".to_owned()));
            dropped.push("Content-Length");
            if encoding == "chunked" {
                dropped.push("Transfer-Encoding");
            }
        } else {
            self.closes = true;
            dropped.push("Transfer-Encoding");
        }
        let connection = all("Connection").next().unwrap_or_default();
        let says = self.keeps_alive.load(Ordering::Relaxed) && has_word(connection, "close");
        if self.closes && !says && status != 101 {
            dropped.push("Connection");
            added.remove(&3);
            if self.is_new() {
                added.insert(3, ("Connection", "close".to_owned()));
            }
        }
        let mut head = status_line(self.is_new(), status) + &wire(&given, &dropped);
        for (name, value) in added.values() {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        self.announced = names_after(&given);
        self.out.extend(format!("{head}\r\n").bytes());
    }

    /// What it waits for: that what goes out goes, or that the rest of the
    /// request comes.
    fn wait(&self, waker: &Waker) -> Outside {
        match &self.put {
            Some(put) => put.wait(waker),
            None => locked(&self.body).wait(waker),
        }
    }

    /// Goes on as [`Answers::send`], and answers `None` when it has to wait.
    fn go(&mut self, now: i64, last: bool) -> Option<Result<(), String>> {
        loop {
            if let Some(why) = &self.broken {
                return Some(Err(why.clone()));
            }
            if let Some(put) = &mut self.put {
                let done = put.go()?;
                self.put = None;
                if let Err(error) = done {
                    self.broken = Some(self.line.says("write", &error));
                    self.closes = true;
                    self.line.close();
                }
                continue;
            }
            if self.head.is_none() && last {
                self.begin(200, Vec::new());
            }
            if self.head.is_some() && !self.head_is_sent {
                self.settle()?;
                self.start(now, last);
            }
            self.frame(last);
            if self.out.is_empty() {
                return Some(Ok(()));
            }
            let out = std::mem::take(&mut self.out);
            self.put = Some(Put::new(&self.line, out));
        }
    }

    /// The lines of the trailers that were announced.
    fn final_trailers(&self) -> String {
        let empty = Vec::new();
        let head = self.head.as_ref().map_or(&empty, |head| &head.headers);
        wire(&trailing(&self.announced, &self.trailers, head), &[])
    }
}

impl Answers for Response {
    fn begin(&mut self, status: i64, given: Vec<String>) {
        let has_begun = status == 100 || status >= 200;
        if has_begun {
            locked(&self.body).uninvite();
        }
        let mut given = given;
        if (100..200).contains(&status) && status != 101 {
            let lines = wire(&given, &["Content-Length", "Transfer-Encoding"]);
            let status = status_line(self.is_new(), status);
            self.out.extend(format!("{status}{lines}\r\n").bytes());
            return;
        }
        let said = value(&given, "Content-Length").map(str::to_owned);
        match said.as_deref().map(|said| said.parse::<i64>()) {
            Some(Ok(length @ 0..)) => self.length = length,
            Some(_) if said.as_deref() != Some("") => {
                let said = nomi_text::quote::quote(said.unwrap_or_default().as_bytes());
                let line = format!("http: invalid Content-Length of {said}");
                self.log.push(line);
                drop_header(&mut given, "Content-Length");
            }
            _ => {}
        }
        self.head = Some(Head {
            status,
            headers: given,
        });
    }

    fn write(&mut self, octets: &[u8]) -> Result<bool, Unfit> {
        if self.head.is_none() {
            self.begin(200, Vec::new());
        }
        if octets.is_empty() {
            return Ok(false);
        }
        if !has_body(self.status()) {
            return Err(Unfit::NoBody);
        }
        self.written += octets.len() as i64;
        if self.length != -1 && self.written > self.length {
            return Err(Unfit::TooLong);
        }
        self.held.extend_from_slice(octets);
        Ok(self.held.len() > HELD)
    }

    fn room(&self) -> Option<i64> {
        (self.length != -1 && self.head_is_sent).then_some(self.length - self.written)
    }

    /// That much of a stream is read before the head is sent.
    fn starts(&self, came: usize) -> bool {
        came >= SNIFFED && !self.head_is_sent
    }

    fn end_with(&mut self, trailers: Vec<String>) {
        if !trailers.is_empty() {
            self.trailers = trailers;
        }
    }

    /// The connection closes before the chunk that ends the body, or before as
    /// much came as the head said.
    fn fail(&mut self) {
        self.broken = Some("http: the response was given up".to_owned());
        self.closes = true;
    }

    fn send(&mut self, waker: &Waker, now: i64, last: bool) -> Turn<Result<(), String>> {
        match self.go(now, last) {
            Some(sent) => Turn::Done(sent),
            None => Turn::Wait(Wants::Outside(self.wait(waker))),
        }
    }

    fn finish(&mut self, waker: &Waker) -> Turn<()> {
        let mut body = locked(&self.body);
        if body.is_read() || self.closes {
            return Turn::Done(());
        }
        match body.drain(&mut self.drains) {
            None => return Turn::Wait(Wants::Outside(body.wait(waker))),
            Some(true) => {}
            Some(false) => {
                self.closes = true;
                self.lingers = true;
            }
        }
        Turn::Done(())
    }

    fn has_head(&self) -> bool {
        self.head.is_some()
    }

    fn until(&mut self, way: Way, at: i64) {
        self.line.until(way, at);
    }

    fn allow_full_duplex(&mut self) {
        self.full_duplex = true;
    }

    fn keeps(&self) -> bool {
        let is_short = self.length != -1 && self.length != self.written;
        let is_out_of_step = is_short && !self.asked.is_head && has_body(self.status());
        !self.closes && self.broken.is_none() && !is_out_of_step
    }

    fn lingers(&self) -> bool {
        self.lingers
    }

    fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

pub(crate) fn is(name: &str, other: &str) -> bool {
    canonical_key(name) == other
}

/// The first header of the name.
pub(crate) fn value<'a>(flat: &'a [String], name: &str) -> Option<&'a str> {
    let (pairs, _) = flat.as_chunks::<2>();
    pairs
        .iter()
        .find(|pair| is(&pair[0], name))
        .map(|pair| pair[1].as_str())
}

/// The values of every header of the name.
pub(crate) fn values<'a>(flat: &'a [String], name: &'a str) -> impl Iterator<Item = &'a str> {
    let (pairs, _) = flat.as_chunks::<2>();
    let named = pairs.iter().filter(move |pair| is(&pair[0], name));
    named.map(|pair| pair[1].as_str())
}

pub(crate) fn drop_header(flat: &mut Vec<String>, name: &str) {
    let (pairs, _) = flat.as_chunks::<2>();
    let kept = pairs.iter().filter(|pair| !is(&pair[0], name));
    *flat = kept.flatten().cloned().collect();
}

/// The names that headers say come after the body.
pub(crate) fn names_after(headers: &[String]) -> Vec<String> {
    values(headers, "Trailer")
        .flat_map(|list| list.split(','))
        .map(|name| canonical_key(name.trim_matches([' ', '\t'])))
        .filter(|name| !name.is_empty() && !is_framing(name))
        .collect()
}

/// What comes after the body, of the names that were announced: what the
/// program gave as `trailers`, or as a header.
pub(crate) fn trailing(announced: &[String], trailers: &[String], given: &[String]) -> Vec<String> {
    let flat: Vec<&str> = trailers.iter().map(String::as_str).collect();
    // The last of a name is the one it has.
    let last = headers(&flat);
    let mut out = Vec::new();
    for name in announced {
        match last.get(name).and_then(|values| values.last()) {
            Some(value) => out.extend([name.clone(), (*value).to_owned()]),
            None => out.extend(values(given, name).flat_map(|v| [name.clone(), v.to_owned()])),
        }
    }
    out
}

fn wire(flat: &[String], except: &[&str]) -> String {
    headers_wire(flat.iter().map(String::as_str).collect(), except.to_vec())
}

fn status_line(is_new: bool, status: i64) -> String {
    let version = if is_new { "1.1" } else { "1.0" };
    match status_text(status) {
        "" => format!("HTTP/{version} {status:03} status code {status}\r\n"),
        text => format!("HTTP/{version} {status} {text}\r\n"),
    }
}
