//! `http/host`'s server: connections, the requests that come over them, and the
//! answers a program gives.
//!
//! No thread serves a connection. Each has a [`Bell`], which is woken when
//! what the connection waits for may be there: something of its socket, or its
//! time. Whoever waits in `next` or `shutdown` goes on with those that rang
//! ([`Server::look`]), and hands on the requests that are whole. The answer to a
//! request is written by the task that gives it, which goes on with the
//! connection then. So a client that goes away while its request is being
//! answered is noticed while some task waits in `next`, which `serve` does all
//! the time. It hears there too that the program begins to shut down
//! ([`Context::ending`]), and shuts the server down.
//!
//! Whoever goes on with a connection holds the lock of that one and of no
//! other. The locks of [`State`] and of the bells are held for a moment, with
//! no other taken meanwhile and nothing woken.
//!
//! It speaks HTTP/1.0 and HTTP/1.1, over TLS too (`tls`), whose handshake is
//! a stage of a connection like the others. What a handshake asks the program
//! goes the way of the server's other calls, through the task that waits in
//! `next`, which hands the answer back to the connection.
//!
//! A connection speaks HTTP/2 (`http2`) when its handshake agreed on that, or
//! without TLS when the server takes it and the client starts with it. Such a
//! connection stays at one stage, and its requests come and go. What a request
//! arrives by and is answered through is a trait of each ([`Arrives`],
//! [`Answers`]), and all that a program does is one path over both.
//!
//! An answer is whole once `respond` has come to the end of its body, or once
//! `finish` is given what comes after a body that `produce` began. One that the
//! program leaves before that is given up ([`Answers::fail`]), so that its client
//! does not take it for whole: over HTTP/1.1 the connection closes without the
//! last chunk, and over HTTP/2 the stream is reset. To a client of HTTP/1.0 the
//! end of the connection is the end of a body without a length, so that one
//! cannot tell.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{ErrorKind, Write as _};
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Weak};
use std::task::{Wake, Waker};
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Halt, Handle, Opaque, Shared, Value};
use nomi_zones::civil::Naive;

use crate::ask::{begin, repeat, Away, Operation, Outside, Turn, Waiting as Listed, Wants};
use crate::connection::{answer, deadline, wall_clock, Conn, Line, Put, Way};
use crate::http::{headers_wire, status_text};
use crate::http1::{flat, is_host, read_request, Bad, Decoder, Request};
use crate::http2::{Hosting, Limits, Stream};
use crate::inbox::{Arrives, Body, Inbox};
use crate::io_error::{Did, CLOSED};
use crate::mime::values;
use crate::reply::{drop_header, has_word, Answers, Asked, Response, Unfit, SNIFFED};
use crate::sockets::{Door, Listener};
use crate::streams::{locked, Chunks, Reader, Stage as Makes, CHUNK};
use crate::system::local_time;
use crate::tls::{self, Broke, Shaking, TlsConfig};
use crate::value::{Answer, Tried};
use crate::writers::{Sink, Writer};
use crate::{argument, fault, Acting, Context, Reply};

/// How long a connection stays after an answer that its client may not have
/// read all of.
const LINGERS: Duration = Duration::from_millis(500);

/// How long a connection with no request yet may keep a server from ending.
const NEW: Duration = Duration::from_secs(5);

/// How long a server that cannot take a connection rests.
const REST: Duration = Duration::from_millis(5);

/// The states of a connection, as a program is told of them.
#[derive(Clone, Copy)]
enum Turns {
    New,
    Active,
    Idle,
    Hijacked,
    Closed,
}

/// What a program asks of its server. A time is in nanoseconds, and 0 is
/// none.
struct Rules {
    read: i64,
    read_head: i64,
    write: i64,
    idle: i64,
    /// The octets and the headers of the longest head.
    octets: usize,
    headers: i64,
    /// Whether the server answers `OPTIONS *` itself.
    answers_options: bool,
    /// How long it goes on with its requests once the program shuts down, in
    /// nanoseconds.
    ends_within: i64,
    /// Whether it speaks HTTP/1, HTTP/2 over TLS, and HTTP/2 without.
    speaks: [bool; 3],
    http2: Limits,
}

/// What a server tells its program of.
struct Hooks {
    on_state: Option<Value>,
    on_error: Option<Value>,
    on_shutdown: Option<Value>,
}

/// Where a connection stands.
enum Stage {
    /// Its handshake goes on, unless the program is asked something first.
    Shakes(Box<Shaking>, bool),
    /// It is between two requests, or before the first.
    Waits(Waiting),
    /// The program has its request, or is to take it.
    Serves(Shared<Incoming>),
    /// The server answers it itself.
    Answers(Box<Response>),
    /// It speaks HTTP/2, with these requests on it, and those that the server
    /// answers itself.
    Shares(Shared<Hosting>, Vec<Weak<Incoming>>, Vec<Stream>),
    /// It is on its way out: this is still to be said.
    Leaves(Option<Put>),
    /// Its client is given a moment to read what was said.
    Lingers(Instant),
}

struct Waiting {
    inbox: Inbox,
    /// Whether no request came before.
    is_first: bool,
    /// Whether the next one has begun, and when.
    begun: Option<i64>,
    /// Whether the last one was a POST, after which some clients send an
    /// empty line.
    after_post: bool,
    /// Until when what it waits for has to come, or 0.
    until: i64,
}

/// The connections whose wait may be over, first come first, and those who
/// wait in `next` or `shutdown`, whom everything that is new for them wakes.
#[derive(Default)]
struct Bells {
    rung: Mutex<VecDeque<u64>>,
    waiting: Shared<Listed>,
}

/// What a connection waits with.
struct Bell {
    bells: Shared<Bells>,
    id: u64,
    /// Whether it rang and nobody has gone on with the connection since.
    is_rung: AtomicBool,
}

impl Wake for Bell {
    fn wake(self: Shared<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Shared<Self>) {
        if !self.is_rung.swap(true, Ordering::AcqRel) {
            locked(&self.bells.rung).push_back(self.id);
            self.bells.waiting.wake_all();
        }
    }
}

struct Connection {
    bell: Shared<Bell>,
    held: Mutex<Held>,
}

struct Held {
    line: Shared<Line>,
    since: Instant,
    /// `None` once the server is done with it.
    stage: Option<Stage>,
    /// What its bell is listed for.
    wait: Option<Outside>,
    /// Its time in [`State::times`].
    time: Option<Instant>,
}

/// What came of going on with a connection.
enum Went {
    /// It stands here now, and may go on.
    On(Stage),
    /// It stands here until this is over, or somebody else goes on with it.
    Waits(Stage, Option<Outside>),
    Over,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    Serving,
    /// It takes no more connections, and ends what it has by then.
    Ending(Instant),
    Over,
}

struct State {
    stands: Stands,
    /// By their numbers, which go up.
    connections: BTreeMap<u64, Shared<Connection>>,
    /// The last number of a connection or a request.
    last_id: u64,
    /// When each connection is to be gone on with though nothing came.
    times: BTreeSet<(Instant, u64)>,
    /// The requests no task has taken.
    ready: VecDeque<Shared<Incoming>>,
    /// Those that are taken and not finished.
    taken: BTreeMap<u64, Shared<Incoming>>,
    /// What the program is asked on the task that waits in `next`, and the
    /// connection that waits for the answer, if one does.
    calls: VecDeque<(Wants, Option<u64>)>,
}

/// `http/host`'s `Listener`.
struct Server {
    door: Shared<Door>,
    tls: Option<Shared<TlsConfig>>,
    rules: Rules,
    hooks: Hooks,
    /// Whether a connection may serve more than one request.
    keeps_alive: Shared<AtomicBool>,
    bells: Shared<Bells>,
    state: Mutex<State>,
}

impl Opaque for Server {
    fn type_name(&self) -> &str {
        "http/host.Listener"
    }
}

/// `http/host`'s `Incoming`: a request, and its answer.
struct Incoming {
    server: Weak<Server>,
    id: u64,
    connection: Weak<Connection>,
    line: Shared<Line>,
    request: Request,
    body: Shared<Mutex<dyn Arrives>>,
    answering: Mutex<Answering>,
}

struct Answering {
    /// Over HTTP/2 it is the request's `body` too.
    response: Shared<Mutex<dyn Answers>>,
    /// Whether the program has begun its answer.
    wrote: bool,
    /// Whether that answer came to its end.
    is_whole: bool,
    finished: bool,
    /// Whether the server gave it up.
    gone: bool,
    /// Whether its client is gone.
    is_left: bool,
    /// What stops the call that answers it.
    call: Option<Handle>,
}

impl Opaque for Incoming {
    fn type_name(&self) -> &str {
        "http/host.Incoming"
    }
}

impl Incoming {
    /// Stops the call that answers it when its client is gone.
    fn watch(&self, cx: &mut dyn Context) {
        if !locked(&self.body).is_left() {
            return;
        }
        let mut answering = locked(&self.answering);
        answering.is_left = true;
        if let Some(call) = answering.call.take() {
            cx.stop(&call);
        }
    }
}

/// The name of a request's body in its errors.
const REQUEST: &str = "<request>";

/// A request's body as the program reads it.
struct Reads(Shared<Incoming>);

impl Makes for Reads {
    fn next(
        &mut self,
        cx: &mut dyn Context,
        _: Option<&Value>,
    ) -> Result<Turn<Did<Option<Vec<u8>>>>, Halt> {
        let turn = locked(&self.0.body).chunk(REQUEST, &cx.waker());
        if let Turn::Done(Err(_)) = turn {
            self.0.watch(cx);
        }
        Ok(turn)
    }
}

/// Makes the server stop `call`, which the engine gave a handle for, when the
/// client of the request goes away, or no longer when it is `None`.
pub fn stop_with(incoming: &Value, call: Option<Handle>) -> Result<(), Halt> {
    let incoming: Shared<Incoming> = argument(std::slice::from_ref(incoming), 0)?;
    let mut answering = locked(&incoming.answering);
    answering.call = call;
    if std::mem::take(&mut answering.is_left) {
        // Whoever goes on with the connection stops it.
        drop(answering);
        if let Some(connection) = incoming.connection.upgrade() {
            connection.bell.wake_by_ref();
        }
    }
    Ok(())
}

/// The time so many nanoseconds from now, or 0 for none.
fn from_now(time: i64) -> i64 {
    match time {
        ..=0 => 0,
        time => wall_clock().saturating_add(time),
    }
}

/// The octets of an answer to a request that is not one.
fn refusal(status: i64, title: &str, why: &str) -> Vec<u8> {
    let headers = "Content-Type: text/plain; charset=utf-8\r\nConnection: close";
    format!("HTTP/1.1 {status} {title}\r\n{headers}\r\n\r\n{why}").into_bytes()
}

/// A refusal that says what the status does.
fn bad(status: i64, why: &str) -> Vec<u8> {
    let title = format!("{}{why}", status_text(status));
    refusal(status, &title, &format!("{status} {title}"))
}

/// What came of the octets of a connection.
enum Came {
    Nothing,
    Request(Request),
    /// The connection ends, for this when something is said.
    End(Option<Vec<u8>>),
    TooLarge,
}

impl Server {
    /// Has the program asked this by whoever waits in `next`.
    fn ask(&self, wants: Wants, connection: Option<u64>) {
        locked(&self.state).calls.push_back((wants, connection));
        self.bells.waiting.wake_all();
    }

    fn call(&self, function: &Option<Value>, args: impl FnOnce() -> Vec<Value>) {
        if let Some(function) = function {
            self.ask(Wants::Call(function.clone(), args()), None);
        }
    }

    fn tell(&self, line: &Line, turns: Turns) {
        self.call(&self.hooks.on_state, || {
            vec![line.remote.text().answer(), (turns as i64).answer()]
        });
    }

    fn stands(&self) -> Stands {
        locked(&self.state).stands
    }

    /// Tells the program of errors, or standard error when it does not ask.
    fn log(&self, lines: Vec<String>) {
        for line in lines {
            if self.hooks.on_error.is_some() {
                self.call(&self.hooks.on_error, || vec![line.answer()]);
                continue;
            }
            // Without a function for it, a line goes to standard error.
            let Naive { date, time } = local_time().wall();
            let day = format!("{}/{:02}/{:02}", date.year, date.month, date.day);
            let clock = format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second);
            // One that is closed hears nothing.
            let _ = writeln!(std::io::stderr(), "{day} {clock} {line}");
        }
    }

    /// Takes the connections that have come. Answers when to try again after one
    /// that could not be taken.
    fn accept(&self) -> Result<Option<Instant>, Halt> {
        loop {
            let wire = match self.door.accept() {
                Ok(wire) => wire,
                Err(error) => match error.kind() {
                    ErrorKind::ConnectionAborted | ErrorKind::Interrupted => continue,
                    // One that ends has closed its door.
                    ErrorKind::WouldBlock | ErrorKind::NotConnected => return Ok(None),
                    // The process may have no more files.
                    _ => return Ok(Some(Instant::now() + REST)),
                },
            };
            let line = Line::new(wire, None);
            self.tell(&line, Turns::New);
            let stage = match &self.tls {
                Some(config) => self.shake(&line, config)?,
                None => self.first(),
            };
            let mut state = locked(&self.state);
            if state.stands == Stands::Over {
                drop(state);
                line.close();
                self.tell(&line, Turns::Closed);
                continue;
            }
            let id = state.number();
            let connection = Shared::new(Connection {
                bell: Shared::new(Bell {
                    bells: self.bells.clone(),
                    id,
                    is_rung: AtomicBool::new(false),
                }),
                held: Mutex::new(Held {
                    line,
                    since: Instant::now(),
                    stage: Some(stage),
                    wait: None,
                    time: None,
                }),
            });
            state.connections.insert(id, connection.clone());
            drop(state);
            connection.bell.wake_by_ref();
        }
    }

    /// Serves HTTP/2 on a connection.
    fn host(&self, line: &Shared<Line>) -> Result<Stage, Halt> {
        let rules = &self.rules;
        let hosting = Hosting::new(
            line.clone(),
            &rules.http2,
            rules.idle,
            rules.headers,
            rules.answers_options,
            self.keeps_alive.clone(),
        )?;
        Ok(Stage::Shares(hosting, Vec::new(), Vec::new()))
    }

    /// Hands a request to the program.
    fn give(
        self: &Shared<Server>,
        connection: &Shared<Connection>,
        line: &Shared<Line>,
        request: Request,
        body: Shared<Mutex<dyn Arrives>>,
        response: Shared<Mutex<dyn Answers>>,
    ) -> Shared<Incoming> {
        let incoming = Shared::new(Incoming {
            server: Shared::downgrade(self),
            id: locked(&self.state).number(),
            connection: Shared::downgrade(connection),
            line: line.clone(),
            request,
            body,
            answering: Mutex::new(Answering {
                response,
                wrote: false,
                is_whole: false,
                finished: false,
                gone: false,
                is_left: false,
                call: None,
            }),
        });
        locked(&self.state).ready.push_back(incoming.clone());
        self.bells.waiting.wake_all();
        incoming
    }

    /// Waits for the first request of a connection.
    fn first(&self) -> Stage {
        Stage::Waits(Waiting {
            inbox: Inbox::default(),
            is_first: true,
            begun: Some(wall_clock()),
            after_post: false,
            until: from_now(self.rules.read_head),
        })
    }

    /// Starts the handshake of a connection, which has the least of the times
    /// that a request has.
    fn shake(&self, line: &Shared<Line>, config: &Shared<TlsConfig>) -> Result<Stage, Halt> {
        let times = [self.rules.read_head, self.rules.read, self.rules.write];
        let time = times.into_iter().filter(|&time| time > 0).min();
        let until = from_now(time.unwrap_or(0));
        line.until(Way::Read, until);
        line.until(Way::Write, until);
        let [http1, http2, _] = self.rules.speaks;
        let protocols = config.http_protocols(http1, http2);
        let shaking = Shaking::server(line.clone(), config, protocols)?;
        Ok(Stage::Shakes(Box::new(shaking), false))
    }

    /// Where a connection goes whose handshake failed.
    fn unshaken(&self, line: &Shared<Line>, broke: &Broke) -> Went {
        const HTTP: [&[u8; 5]; 5] = [b"GET /", b"HEAD ", b"POST ", b"PUT /", b"OPTIO"];
        let is_http = matches!(broke, Broke::NotTls { starts, .. } if HTTP.contains(&starts));
        let why = match is_http {
            true => "client sent an HTTP request to an HTTPS server".to_owned(),
            false => broke.text(),
        };
        let from = line.remote.text();
        self.log(vec![format!(
            "http: TLS handshake error from {from}: {why}"
        )]);
        if !is_http {
            return Went::Over;
        }
        let says = "Client sent an HTTP request to an HTTPS server.";
        let says = format!("HTTP/1.0 400 Bad Request\r\n\r\n{says}\n");
        Went::On(Stage::Leaves(Some(Put::new(line, says.into_bytes()))))
    }

    /// Reads the next request of a connection as far as it has come.
    fn read(&self, line: &Line, waiting: &mut Waiting) -> Came {
        let filled = waiting.inbox.fill(line);
        let inbox = &mut waiting.inbox;
        let Ok(is_more) = filled else {
            return Came::End(None);
        };
        // What came with the last request is there already.
        let mut is_more = is_more;
        if waiting.begun.is_none() {
            if inbox.held.len() >= 4 {
                waiting.begun = Some(wall_clock());
                waiting.until = from_now(self.rules.read_head);
                is_more = true;
            } else if inbox.ended {
                return Came::End(None);
            }
        }
        let is_late = waiting.until != 0 && wall_clock() >= waiting.until;
        if waiting.begun.is_none() && is_late {
            return Came::End(None);
        }
        if waiting.begun.is_none() || !is_more && !is_late {
            return Came::Nothing;
        }
        if waiting.after_post && (inbox.held.len() >= 4 || inbox.ended) {
            let starts = inbox.held.iter().take(4);
            let count = starts.take_while(|b| matches!(b, b'\r' | b'\n')).count();
            inbox.held.drain(..count);
            waiting.after_post = false;
        }
        let most = self.rules.octets;
        // The time ends what there is of it as the client does.
        match read_request(&inbox.held, inbox.ended || is_late, self.rules.headers) {
            Ok(Some((_, count))) if count > most => Came::TooLarge,
            Ok(Some((request, count))) => {
                inbox.held.drain(..count);
                Came::Request(request)
            }
            Ok(None) | Err(Bad::Ended(_)) if inbox.held.len() >= most => Came::TooLarge,
            Ok(None) => Came::Nothing,
            Err(Bad::Ended(_)) if inbox.held.is_empty() || is_late => Came::End(None),
            Err(Bad::TooLarge(_)) => Came::TooLarge,
            Err(Bad::Encoding(_)) => Came::End(Some(refusal(
                501,
                status_text(501),
                "Unsupported transfer encoding",
            ))),
            Err(_) => Came::End(Some(bad(400, ""))),
        }
    }

    /// Whether a request is how a client starts to speak HTTP/2, to a server
    /// that takes that without TLS.
    fn starts_http2(&self, line: &Line, waiting: &Waiting, request: &Request) -> bool {
        self.rules.speaks[2]
            && line.tls.is_none()
            && waiting.is_first
            && Server::is_preface(request)
            && request.head.headers.is_empty()
            && request.hosts.is_empty()
    }

    fn is_preface(request: &Request) -> bool {
        request.method == "PRI" && request.head.version == (2, 0) && request.target == "*"
    }

    /// Why a request that is read is not served.
    fn refuses(request: &Request, hosts: &[String]) -> Option<Vec<u8>> {
        let is_preface = Server::is_preface(request);
        if request.head.version.0 != 1 && !is_preface {
            return Some(bad(505, ": unsupported protocol version"));
        }
        let needs = request.head.version >= (1, 1) && !is_preface && request.method != "CONNECT";
        match hosts {
            [] if needs => Some(bad(400, ": missing required Host header")),
            [host] if !is_host(host) => Some(bad(400, ": malformed Host header")),
            _ => {
                let mut names = request.head.headers.iter().map(|header| &header.0);
                let is_wrong = names.any(|name| !crate::http::is_token(name));
                is_wrong.then(|| bad(400, ": invalid header name"))
            }
        }
    }

    /// Where a connection goes from a request that is whole.
    fn take(
        self: &Shared<Server>,
        connection: &Shared<Connection>,
        line: &Shared<Line>,
        waiting: &mut Waiting,
        request: Request,
    ) -> Result<Stage, Halt> {
        if let Some(why) = Server::refuses(&request, &request.hosts) {
            return Ok(Stage::Leaves(Some(Put::new(line, why))));
        }
        let head = &request.head;
        let first = |name| values(&head.headers, name).next().unwrap_or_default();
        let expect = first("Expect");
        let continues = has_word(expect, "100-continue");
        let expects = continues && head.version >= (1, 1) && head.length != 0;
        let asked = Asked {
            is_head: request.method == "HEAD",
            version: head.version,
            connection: match head.closes && head.version >= (1, 1) {
                true => "close",
                false => first("Connection"),
            }
            .to_owned(),
            length: head.length,
            expects,
        };
        let invites = expects.then_some(&b"HTTP/1.1 100 Continue\r\n\r\n"[..]);
        let framing = Decoder::new(head.body, self.rules.headers);
        let inbox = std::mem::take(&mut waiting.inbox);
        let body = Shared::new(Mutex::new(Body::new(line, inbox, framing, invites)));
        let started = waiting.begun.unwrap_or_default();
        line.until(
            Way::Read,
            match self.rules.read {
                ..=0 => 0,
                time => started.saturating_add(time),
            },
        );
        line.until(Way::Write, from_now(self.rules.write));
        let mut response = Response::new(line, &body, asked, self.keeps_alive.clone());
        if !expect.is_empty() && !continues {
            let closes = ["Connection", "close"].map(str::to_owned).to_vec();
            response.begin(417, closes);
            return Ok(Stage::Answers(Box::new(response)));
        }
        let is_options = request.method == "OPTIONS" && request.target == "*";
        if self.rules.answers_options && is_options {
            let nothing = ["Content-Length", "0"].map(str::to_owned).to_vec();
            response.begin(200, nothing);
            return Ok(Stage::Answers(Box::new(response)));
        }
        let response = Shared::new(Mutex::new(response));
        let incoming = self.give(connection, line, request, body, response);
        Ok(Stage::Serves(incoming))
    }

    /// Goes on with a connection until it has to wait. `answer` is what the
    /// program answered to it.
    fn go_on(
        self: &Shared<Server>,
        cx: &mut dyn Context,
        connection: &Shared<Connection>,
        mut answer: Option<&Value>,
    ) -> Result<(), Halt> {
        let mut held = locked(&connection.held);
        // What comes after this rings again.
        connection.bell.is_rung.store(false, Ordering::Release);
        held.wait = None;
        loop {
            let Some(stage) = held.stage.take() else {
                return Ok(());
            };
            match self.go(cx, connection, &mut held, stage, answer.take())? {
                Went::On(stage) => held.stage = Some(stage),
                Went::Waits(stage, wait) => {
                    held.stage = Some(stage);
                    held.wait = wait;
                    break;
                }
                Went::Over => {
                    self.close(connection, &mut held);
                    return Ok(());
                }
            }
        }
        let mut until = held.wait.as_ref().and_then(|wait| wait.until);
        if self.stands() != Stands::Serving {
            match held.may_end() {
                Some(at) if Instant::now() >= at => {
                    self.close(connection, &mut held);
                    return Ok(());
                }
                Some(at) => until = Some(until.map_or(at, |until| until.min(at))),
                None => {}
            }
        }
        self.wait_until(connection, &mut held, until);
        Ok(())
    }

    /// Has a connection gone on with at this time.
    fn wait_until(&self, connection: &Connection, held: &mut Held, until: Option<Instant>) {
        let id = connection.bell.id;
        let was = std::mem::replace(&mut held.time, until);
        if was == until {
            return;
        }
        let mut state = locked(&self.state);
        if let Some(was) = was {
            state.times.remove(&(was, id));
        }
        let Some(until) = until else { return };
        state.times.insert((until, id));
        let is_first = state.times.first() == Some(&(until, id));
        drop(state);
        if is_first {
            self.bells.waiting.wake_all();
        }
    }

    /// Goes on with one connection by a step.
    fn go(
        self: &Shared<Server>,
        cx: &mut dyn Context,
        connection: &Shared<Connection>,
        held: &mut Held,
        stage: Stage,
        answer: Option<&Value>,
    ) -> Result<Went, Halt> {
        let line = held.line.clone();
        let waker = &Waker::from(connection.bell.clone());
        Ok(match stage {
            Stage::Shakes(shaking, true) if answer.is_none() => {
                Went::Waits(Stage::Shakes(shaking, true), None)
            }
            Stage::Shakes(mut shaking, _) => match shaking.go(cx, waker, answer)? {
                Turn::Wait(Wants::Outside(wait)) if !shaking.asks() => {
                    Went::Waits(Stage::Shakes(shaking, false), Some(wait))
                }
                Turn::Wait(wants) => {
                    self.ask(wants, Some(connection.bell.id));
                    Went::Waits(Stage::Shakes(shaking, true), None)
                }
                Turn::Done(Ok(line)) => {
                    line.until(Way::Read, 0);
                    line.until(Way::Write, 0);
                    let is_http2 = line.tls.as_ref().is_some_and(|facts| facts.is_http2());
                    held.line = line;
                    match is_http2 {
                        true => Went::On(self.host(&held.line)?),
                        false if self.rules.speaks[0] => Went::On(self.first()),
                        false => Went::Over,
                    }
                }
                Turn::Done(Err(broke)) => self.unshaken(&line, &broke),
            },
            Stage::Waits(mut waiting) => {
                let came = self.read(&line, &mut waiting);
                match &came {
                    Came::Request(request) if self.starts_http2(&line, &waiting, request) => {
                        let start = b"PRI * HTTP/2.0\r\n\r\n";
                        line.unread(&[&start[..], &waiting.inbox.held].concat());
                        return Ok(Went::On(self.host(&line)?));
                    }
                    Came::Nothing => {}
                    _ if !self.rules.speaks[0] => return Ok(Went::Over),
                    _ => {}
                }
                if !matches!(came, Came::Nothing) && waiting.begun.is_some() {
                    let is_empty = matches!(came, Came::End(None)) && waiting.inbox.held.is_empty();
                    if !is_empty {
                        self.tell(&line, Turns::Active);
                    }
                }
                match came {
                    Came::Nothing => {
                        let wait = line.wait(Way::Read, waker).by(deadline(waiting.until));
                        Went::Waits(Stage::Waits(waiting), Some(wait))
                    }
                    Came::End(None) => Went::Over,
                    _ if self.stands() != Stands::Serving => Went::Over,
                    Came::End(why) => Went::On(Stage::Leaves(why.map(|why| Put::new(&line, why)))),
                    Came::TooLarge => {
                        let title = status_text(431);
                        let why = refusal(431, title, &format!("431 {title}"));
                        let mut put = Put::new(&line, why);
                        // It is short, and the client may read it only now.
                        let _ = put.go();
                        Went::On(Server::linger(&line))
                    }
                    Came::Request(request) => {
                        Went::On(self.take(connection, &line, &mut waiting, request)?)
                    }
                }
            }
            Stage::Serves(incoming) => {
                incoming.watch(cx);
                let wait = locked(&incoming.body).wait_left(waker);
                Went::Waits(Stage::Serves(incoming), wait)
            }
            Stage::Answers(mut response) => {
                let sent = match response.send(waker, cx.now(), true) {
                    Turn::Done(_) => response.finish(waker),
                    Turn::Wait(wants) => Turn::Wait(wants),
                };
                match sent {
                    Turn::Wait(wants) => {
                        Went::Waits(Stage::Answers(response), wants.outside().ok())
                    }
                    Turn::Done(()) => self.after(held, &*response, Inbox::default(), false),
                }
            }
            Stage::Shares(hosting, mut requests, mut own) => {
                let wait = hosting.list(waker);
                let looked = hosting.look(waker, &mut own);
                for (request, mut stream) in looked.requests {
                    stream.until(Way::Read, from_now(self.rules.read));
                    stream.until(Way::Write, from_now(self.rules.write));
                    let stream = Shared::new(Mutex::new(stream));
                    let incoming = self.give(connection, &line, request, stream.clone(), stream);
                    requests.push(Shared::downgrade(&incoming));
                }
                for is_busy in looked.turns {
                    self.tell(&line, if is_busy { Turns::Active } else { Turns::Idle });
                }
                requests.retain(|incoming| match incoming.upgrade() {
                    Some(incoming) => {
                        incoming.watch(cx);
                        true
                    }
                    None => false,
                });
                if !looked.is_over {
                    let wait = wait.by(hosting.time());
                    return Ok(Went::Waits(
                        Stage::Shares(hosting, requests, own),
                        Some(wait),
                    ));
                }
                match looked.log {
                    // Its client was told why.
                    Some(why) => {
                        self.log(vec![why]);
                        Went::On(Server::linger(&line))
                    }
                    None => Went::Over,
                }
            }
            Stage::Leaves(None) => Went::Over,
            Stage::Leaves(Some(mut put)) => match put.go() {
                Some(_) => Went::Over,
                None => {
                    let wait = put.wait(waker);
                    Went::Waits(Stage::Leaves(Some(put)), Some(wait))
                }
            },
            Stage::Lingers(until) if Instant::now() >= until => Went::Over,
            Stage::Lingers(until) => {
                Went::Waits(Stage::Lingers(until), Some(Outside::at(Some(until))))
            }
        })
    }

    /// Says that nothing more is sent, and leaves a client the time to read
    /// what was.
    fn linger(line: &Line) -> Stage {
        // One that is closed has nothing to read.
        let _ = line.on(|wire| {
            wire.shut(Shutdown::Write);
            Ok(())
        });
        Stage::Lingers(Instant::now() + LINGERS)
    }

    /// Where a connection goes when a request of it is answered.
    fn after(
        &self,
        held: &mut Held,
        response: &dyn Answers,
        inbox: Inbox,
        after_post: bool,
    ) -> Went {
        let line = &held.line;
        line.until(Way::Read, 0);
        line.until(Way::Write, 0);
        if !response.keeps() {
            return match response.lingers() {
                true => Went::On(Server::linger(line)),
                false => Went::Over,
            };
        }
        self.tell(line, Turns::Idle);
        held.since = Instant::now();
        if !self.keeps_alive.load(Ordering::Relaxed) {
            return Went::Over;
        }
        Went::On(Stage::Waits(Waiting {
            inbox,
            is_first: false,
            begun: None,
            after_post,
            until: from_now(self.rules.idle),
        }))
    }

    /// Goes on with one connection that rang or whose time is over, and answers
    /// whether there was any.
    fn look(self: &Shared<Server>, cx: &mut dyn Context) -> Result<bool, Halt> {
        let rang = locked(&self.bells.rung).pop_front();
        let connection = {
            let state = locked(&self.state);
            let now = Instant::now();
            let late = || Some(state.times.first().filter(|(at, _)| *at <= now)?.1);
            let Some(id) = rang.or_else(late) else {
                return Ok(false);
            };
            state.connections.get(&id).cloned()
        };
        // One that is over may have rung.
        if let Some(connection) = connection {
            self.go_on(cx, &connection, None)?;
        }
        Ok(true)
    }

    /// Whether whoever waits has nothing to do, and until when.
    fn is_quiet(&self) -> Option<Outside> {
        let is_silent = locked(&self.bells.rung).is_empty();
        let state = locked(&self.state);
        let has_none = state.calls.is_empty() && state.ready.is_empty();
        let is_quiet = is_silent && has_none && state.stands != Stands::Over;
        is_quiet.then(|| Outside::at(state.times.first().map(|time| time.0)))
    }

    /// Is done with a connection.
    fn close(&self, connection: &Connection, held: &mut Held) {
        held.line.close();
        self.tell(&held.line, Turns::Closed);
        // Without its last connection a server that ends is over, and the program
        // is told nothing more.
        self.release(connection, held);
    }

    /// Takes a connection out of the server's hands.
    fn hand_over(&self, connection: &Connection) {
        let mut held = locked(&connection.held);
        if held.stage.is_some() {
            self.release(connection, &mut held);
            self.tell(&held.line, Turns::Hijacked);
        }
    }

    /// Has no more to do with a connection.
    fn release(&self, connection: &Connection, held: &mut Held) {
        (held.stage, held.wait) = (None, None);
        self.wait_until(connection, held, None);
        let mut state = locked(&self.state);
        let last = state.connections.remove(&connection.bell.id);
        let is_ending = state.stands != Stands::Serving;
        drop(state);
        drop(last);
        if is_ending {
            self.bells.waiting.wake_all();
        }
    }

    /// Goes on with a connection whose request is answered.
    fn answered(
        self: &Shared<Server>,
        cx: &mut dyn Context,
        incoming: &Incoming,
    ) -> Result<(), Halt> {
        let response = locked(&incoming.answering).response.clone();
        let lines = locked(&response).take_log();
        self.log(lines);
        let taken = locked(&self.state).taken.remove(&incoming.id);
        drop(taken);
        if let Some(connection) = incoming.connection.upgrade() {
            let mut held = locked(&connection.held);
            if let Some(Stage::Serves(_)) = &held.stage {
                let inbox = locked(&incoming.body).rest();
                let after_post = incoming.request.method == "POST";
                let went = self.after(&mut held, &*locked(&response), inbox, after_post);
                match went {
                    Went::On(stage) | Went::Waits(stage, _) => {
                        held.stage = Some(stage);
                        drop(held);
                        self.go_on(cx, &connection, None)?;
                    }
                    Went::Over => self.close(&connection, &mut held),
                }
            }
        }
        if self.stands() != Stands::Serving {
            self.bells.waiting.wake_all();
        }
        Ok(())
    }

    /// The connections there are.
    fn all(&self) -> Vec<Shared<Connection>> {
        locked(&self.state).connections.values().cloned().collect()
    }

    /// Whether the server is over, which it is once it ends and has nothing
    /// left or its time is over. What it has then is given up.
    fn end(&self) -> bool {
        {
            let state = locked(&self.state);
            let Stands::Ending(until) = state.stands else {
                return state.stands == Stands::Over;
            };
            let is_done = state.connections.is_empty() && state.taken.is_empty();
            if !is_done && Instant::now() < until {
                return false;
            }
        }
        self.give_up();
        for connection in self.all() {
            let mut held = locked(&connection.held);
            if held.stage.is_some() {
                self.close(&connection, &mut held);
            }
        }
        // The last of what the program is told is there by now.
        locked(&self.state).stands = Stands::Over;
        self.give_up();
        self.bells.waiting.wake_all();
        true
    }

    /// Has nothing more to do with the requests it has.
    fn give_up(&self) {
        let (taken, ready) = {
            let mut state = locked(&self.state);
            (
                std::mem::take(&mut state.taken),
                std::mem::take(&mut state.ready),
            )
        };
        for incoming in taken.into_values().chain(ready) {
            locked(&incoming.answering).gone = true;
        }
    }

    fn shutdown(&self, timeout: i64) {
        let timeout = Duration::from_nanos(timeout.max(0).unsigned_abs());
        let until = Instant::now().checked_add(timeout);
        // A time that far off is never.
        let until = until.unwrap_or_else(|| Instant::now() + Duration::from_secs(1 << 32));
        {
            let mut state = locked(&self.state);
            if state.stands != Stands::Serving {
                return;
            }
            state.stands = Stands::Ending(until);
            // It is there before anybody finds the server over.
            if let Some(function) = &self.hooks.on_shutdown {
                let wants = Wants::Call(function.clone(), Vec::new());
                state.calls.push_back((wants, None));
            }
        }
        self.keeps_alive.store(false, Ordering::Relaxed);
        self.door.close();
        for connection in self.all() {
            if let Some(Stage::Shares(hosting, ..)) = &locked(&connection.held).stage {
                hosting.wind_down();
            }
            // One with nothing to do ends.
            connection.bell.wake_by_ref();
        }
        self.bells.waiting.wake_all();
    }
}

impl State {
    fn number(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

impl Held {
    /// When a server that ends may end it, or `None` while it has a request.
    fn may_end(&self) -> Option<Instant> {
        let is_new = match self.stage.as_ref()? {
            Stage::Waits(waiting) => waiting.is_first,
            Stage::Shakes(..) => true,
            Stage::Shares(hosting, ..) if hosting.is_new() => true,
            Stage::Shares(hosting, ..) if !hosting.serves() => false,
            _ => return None,
        };
        Some(if is_new { self.since + NEW } else { self.since })
    }
}

/// `next`, and the connection whose question the program is answering.
struct Next(Shared<Server>, Option<u64>);

impl Next {
    /// What there is for whoever waits.
    fn take(&mut self) -> Option<Turn<Value>> {
        let mut state = locked(&self.0.state);
        if let Some((wants, id)) = state.calls.pop_front() {
            self.1 = id;
            return Some(Turn::Wait(wants));
        }
        if state.stands == Stands::Over {
            return Some(Turn::Done(None::<()>.answer()));
        }
        let incoming = state.ready.pop_front()?;
        state.taken.insert(incoming.id, incoming.clone());
        Some(Turn::Done(Some(incoming).answer()))
    }
}

impl Operation for Next {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        let server = self.0.clone();
        server.accept()?;
        if let Some((id, answer)) = self.1.take().zip(answer) {
            let connection = locked(&server.state).connections.get(&id).cloned();
            if let Some(connection) = connection {
                server.go_on(cx, &connection, Some(answer))?;
            }
        }
        loop {
            if let Some(turn) = self.take() {
                return Ok(turn);
            }
            if server.look(cx)? {
                continue;
            }
            let waker = &cx.waker();
            let wait = server.bells.waiting.list(waker).or(server.door.list(waker));
            let ending = cx.ending();
            let wait = wait.or(ending.list(waker));
            if ending.has_begun() && server.stands() == Stands::Serving {
                server.shutdown(server.rules.ends_within);
                continue;
            }
            let again = match server.stands() {
                Stands::Serving => server.accept()?,
                Stands::Ending(until) if !server.end() => Some(until),
                _ => continue,
            };
            if let Some(times) = server.is_quiet() {
                return Ok(Turn::Wait(Wants::Outside(wait.or(times).by(again))));
            }
        }
    }
}

/// Ends a server, once what it has is over or `timeout` nanoseconds are.
fn shutdown(cx: &mut dyn Context, server: Shared<Server>, timeout: i64) -> Result<Reply, Halt> {
    server.shutdown(timeout);
    repeat(cx, move |cx| loop {
        while server.look(cx)? {}
        let wait = server.bells.waiting.list(&cx.waker());
        if server.end() {
            return Ok(Turn::Done(Value::Unit));
        }
        let Stands::Ending(until) = server.stands() else {
            continue;
        };
        let (is_silent, first) = {
            let is_silent = locked(&server.bells.rung).is_empty();
            let first = locked(&server.state).times.first().map(|time| time.0);
            (is_silent, first)
        };
        if is_silent {
            return Ok(Turn::Wait(Wants::Outside(wait.by(Some(until)).by(first))));
        }
    })
}

fn numbers(a: &[Value], at: usize) -> Result<Vec<i64>, Halt> {
    let numbers: Vec<&Int> = argument(a, at)?;
    Ok(numbers.into_iter().map(Int::saturated).collect())
}

fn listen(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let address = argument::<&str>(a, 0)?.to_owned();
    let given: Option<Shared<Listener>> = argument(a, 1)?;
    let config = a.get(17).map(|_| argument(a, 17)).transpose()?;
    let tls = config.or_else(|| given.as_ref()?.tls.clone());
    let (times, limits) = (numbers(a, 2)?, numbers(a, 3)?);
    let flags: Vec<bool> = argument(a, 4)?;
    let protocols: Vec<bool> = match argument(a, 6)? {
        true => argument(a, 5)?,
        false => vec![true, true],
    };
    let speaks = [0, 1, 2].map(|at| protocols.get(at) == Some(&true));
    let speaks = if speaks == [false; 3] {
        [true, false, false]
    } else {
        speaks
    };
    let hook = |at| {
        let is_set = argument::<bool>(a, at + 1)?;
        let function = is_set.then(|| argument::<&Value>(a, at)).transpose()?;
        Ok::<_, Halt>(function.cloned())
    };
    let mut hooks = Some(Hooks {
        on_state: hook(9)?,
        on_error: hook(11)?,
        on_shutdown: hook(13)?,
    });
    let time = |at: usize| times.get(at).copied().unwrap_or_default();
    let or = |time: i64, other: i64| if time == 0 { other } else { time };
    let limit = |at: usize| limits.get(at).copied().filter(|&limit| limit > 0);
    let read = time(0);
    let read_head = match (read, time(1)) {
        (1.., 0) => read,
        (1.., head) => head.min(read),
        (_, head) => head,
    };
    let head = limit(0).unwrap_or(1 << 20);
    let octets = head.saturating_add(4096);
    let mut rules = Some(Rules {
        read,
        read_head,
        write: time(2),
        idle: or(time(3), read),
        octets: usize::try_from(octets).unwrap_or(usize::MAX),
        headers: limit(1).unwrap_or(500),
        answers_options: flags.get(1) == Some(&true),
        ends_within: time(4),
        speaks,
        http2: Limits::of(&numbers(a, 7)?, &argument::<Vec<bool>>(a, 8)?, true, head),
    });
    let keeps_alive = Shared::new(AtomicBool::new(flags.first() == Some(&true)));
    let of = address.clone();
    let away = Away::start(move || match given {
        Some(given) => Ok(given.door.clone()),
        None => Door::open("tcp", &of).map(Shared::new),
    })?;
    repeat(cx, move |cx| {
        let opened = match away.turn(cx)? {
            Turn::Done(opened) => opened,
            Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
        };
        let over = || Halt::malformed("a server that is open already");
        let opened = match opened {
            Ok(door) => Ok(Shared::new(Server {
                door,
                tls: tls.clone(),
                rules: rules.take().ok_or_else(over)?,
                hooks: hooks.take().ok_or_else(over)?,
                keeps_alive: keeps_alive.clone(),
                bells: Shared::default(),
                state: Mutex::new(State {
                    stands: Stands::Serving,
                    connections: BTreeMap::new(),
                    last_id: 0,
                    times: BTreeSet::new(),
                    ready: VecDeque::new(),
                    taken: BTreeMap::new(),
                    calls: VecDeque::new(),
                }),
            })),
            Err(why) => Err(vec!["Listen".to_owned(), address.clone(), why.text]),
        };
        Ok(Turn::Done(Tried(opened).answer()))
    })
}

/// Goes on with the connections that can, as whoever waits in `next` does.
#[cfg(test)]
pub(crate) fn look_once(cx: &mut dyn Context, server: &Value) {
    let server: Shared<Server> = argument(std::slice::from_ref(server), 0).unwrap();
    server.accept().unwrap();
    while server.look(cx).unwrap() {}
}

fn server(a: &[Value]) -> Result<Shared<Server>, Halt> {
    argument(a, 0)
}

fn incoming(a: &[Value]) -> Result<Shared<Incoming>, Halt> {
    argument(a, 0)
}

/// The name and the fields of an `http.Error`.
fn failure(kind: &str, why: &str) -> Value {
    Tried::<(), _>(Err(vec![kind.to_owned(), why.to_owned()])).answer()
}

const ALREADY: &str = "the response was already written";

impl Answering {
    /// Starts the answer, with a limit on how long it takes to write.
    fn begin(
        &mut self,
        status: i64,
        headers: Vec<String>,
        write_timeout: i64,
        full_duplex: bool,
    ) -> Result<(), Halt> {
        if !(100..1000).contains(&status) {
            return Err(fault(format!("invalid WriteHeader code {status}")));
        }
        let mut response = locked(&self.response);
        if write_timeout > 0 {
            response.until(Way::Write, from_now(write_timeout));
        }
        if full_duplex {
            response.allow_full_duplex();
        }
        self.wrote = true;
        response.begin(status, headers);
        Ok(())
    }

    /// Nothing comes after this but `trailers`.
    fn end(&mut self, trailers: Vec<String>) {
        self.is_whole = true;
        locked(&self.response).end_with(trailers);
    }
}

/// The headers a program gives, without its own Content-Length when the
/// server says one, and with the names of the trailers.
fn announced(given: Vec<&str>, length: Option<i64>, trailers: &[&str]) -> Vec<String> {
    let mut headers: Vec<String> = given.into_iter().map(str::to_owned).collect();
    if let Some(length) = length {
        drop_header(&mut headers, "Content-Length");
        headers.extend(["Content-Length".to_owned(), length.to_string()]);
    }
    for name in trailers {
        headers.extend(["Trailer".to_owned(), (*name).to_owned()]);
    }
    headers
}

fn owned(texts: Vec<&str>) -> Vec<String> {
    texts.into_iter().map(str::to_owned).collect()
}

/// `respond`, once the answer has begun.
struct Respond {
    incoming: Shared<Incoming>,
    trailers: Vec<String>,
    /// The body that comes from a reader.
    from: Option<Chunks>,
    /// How much of it came.
    came: usize,
    /// Whether what is held is on its way.
    sends: bool,
}

impl Operation for Respond {
    fn go(&mut self, cx: &mut dyn Context, mut given: Option<&Value>) -> Result<Turn<Value>, Halt> {
        loop {
            if self.sends {
                let now = cx.now();
                let answering = locked(&self.incoming.answering);
                if answering.gone {
                    return Ok(Turn::Done(failure("Protocol", "http: Handler timeout")));
                }
                let sent = locked(&answering.response).send(&cx.waker(), now, false);
                match sent {
                    Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                    Turn::Done(Err(why)) => return Ok(Turn::Done(failure("Protocol", &why))),
                    Turn::Done(Ok(())) => self.sends = false,
                }
                given = None;
            }
            let octets = match &mut self.from {
                None => None,
                Some(from) => {
                    let left = SNIFFED.saturating_sub(self.came);
                    let max = if left == 0 { CHUNK } else { left };
                    match from.next(cx, max, given.take())? {
                        Turn::Wait(wants) => return Ok(Turn::Wait(wants)),
                        Turn::Done(Ok(octets)) => octets,
                        Turn::Done(Err(_)) => {
                            // `finish` gives up an answer that did not end.
                            let why = "http: the response's body could not be read";
                            return Ok(Turn::Done(failure("Protocol", why)));
                        }
                    }
                }
            };
            let Some(mut octets) = octets else {
                self.end();
                return Ok(Turn::Done(Tried::<_, ()>(Ok(())).answer()));
            };
            self.came += octets.len();
            let answering = locked(&self.incoming.answering);
            let mut response = locked(&answering.response);
            let mut unfit = None;
            // Past what is read first, it sends what there is room for.
            let room = response
                .room()
                .map(|room| usize::try_from(room).unwrap_or(0));
            if let Some(room) = room {
                if octets.len() > room {
                    octets.truncate(room);
                    unfit = Some(Unfit::TooLong);
                }
            }
            let is_much = response.write(&octets);
            let is_much = match (is_much, unfit) {
                (Ok(is_much), None) => is_much,
                (Err(unfit), _) | (_, Some(unfit)) => {
                    drop(response);
                    drop(answering);
                    self.end();
                    return Ok(Turn::Done(failure("Protocol", unfit.text())));
                }
            };
            self.sends = is_much || response.starts(self.came);
        }
    }
}

impl Respond {
    fn end(&mut self) {
        let trailers = std::mem::take(&mut self.trailers);
        locked(&self.incoming.answering).end(trailers);
    }
}

fn respond(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let incoming = incoming(a)?;
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let (status, kind, length) = (int(1)?, int(4)?, int(7)?);
    let trailers: Vec<&str> = argument(a, 3)?;
    let data: &[u8] = argument(a, 5)?;
    let mut answering = locked(&incoming.answering);
    if answering.gone {
        return answer(Tried::<(), _>(Err(vec!["Canceled"])));
    }
    if answering.wrote {
        return answer(failure("Protocol", ALREADY));
    }
    let length = match (length, kind) {
        (0.., _) => Some(length),
        (_, 1) => Some(data.len() as i64),
        _ => None,
    };
    let names: Vec<&str> = trailers.iter().step_by(2).copied().collect();
    let headers = announced(argument(a, 2)?, length, &names);
    answering.begin(status, headers, int(8)?, argument(a, 9)?)?;
    let mut sends = false;
    if kind == 1 {
        let wrote = locked(&answering.response).write(data);
        match wrote {
            Ok(is_much) => sends = is_much,
            Err(unfit) => {
                answering.end(owned(trailers));
                return answer(failure("Protocol", unfit.text()));
            }
        }
    }
    drop(answering);
    let from = (kind == 2).then(|| argument(a, 6)).transpose()?;
    begin(
        cx,
        Respond {
            incoming,
            trailers: owned(trailers),
            from: from.map(Chunks::of),
            came: 0,
            sends,
        },
    )
}

/// What a program writes an answer to, which sends each write at once.
struct Produces(Shared<Incoming>);

impl Sink for Produces {
    fn write(&mut self, _: i64, octets: &[u8]) -> Did<()> {
        let mut answering = locked(&self.0.answering);
        if answering.gone || answering.finished {
            return Err(CLOSED);
        }
        let wrote = locked(&answering.response).write(octets);
        wrote.map(drop).map_err(|_| {
            // What does not fit is left out, as `respond` leaves it.
            answering.end(Vec::new());
            CLOSED
        })
    }

    fn written(&mut self, cx: &mut dyn Context) -> Turn<Did<()>> {
        let answering = locked(&self.0.answering);
        let sent = locked(&answering.response).send(&cx.waker(), wall_clock(), false);
        match sent {
            // A connection that failed is closed.
            Turn::Done(sent) => Turn::Done(sent.map_err(|_| CLOSED)),
            Turn::Wait(wants) => Turn::Wait(wants),
        }
    }

    /// The end of the writer is not the end of the answer.
    fn commit(&mut self) -> Did<()> {
        Ok(())
    }
}

fn produce(a: &[Value]) -> Result<Reply, Halt> {
    let incoming = incoming(a)?;
    let int = |at| Ok::<_, Halt>(argument::<&Int>(a, at)?.saturated());
    let names: Vec<&str> = argument(a, 3)?;
    let mut answering = locked(&incoming.answering);
    if !answering.gone && !answering.wrote {
        let headers = announced(argument(a, 2)?, None, &names);
        answering.begin(int(1)?, headers, int(4)?, argument(a, 5)?)?;
    }
    drop(answering);
    answer(Writer::over(Box::new(Produces(incoming)), true))
}

/// The program is done with a request. An answer that it began and did not end is
/// given up, since what came of the body would look whole.
fn finish(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let incoming = incoming(a)?;
    let trailers: Option<Vec<&str>> = argument(a, 1)?;
    let mut answering = locked(&incoming.answering);
    if answering.finished {
        return answer(());
    }
    answering.finished = true;
    if answering.gone {
        return answer(());
    }
    if !answering.wrote {
        let headers = [
            ["Content-Type", "text/plain; charset=utf-8"],
            ["X-Content-Type-Options", "nosniff"],
        ];
        let headers = owned(headers.concat());
        answering.begin(500, headers, 0, false)?;
        let why = format!("{}\n", status_text(500));
        // It has a body, and no length to be longer than.
        let _ = locked(&answering.response).write(why.as_bytes());
        answering.end(Vec::new());
    }
    match trailers {
        Some(trailers) => answering.end(owned(trailers)),
        None if !answering.is_whole => locked(&answering.response).fail(),
        None => {}
    }
    drop(answering);
    repeat(cx, move |cx| {
        let answering = locked(&incoming.answering);
        let mut response = locked(&answering.response);
        // One whose connection the program took has nothing to send.
        if !answering.gone && response.has_head() {
            let waker = &cx.waker();
            if let Turn::Wait(wants) = response.send(waker, cx.now(), true) {
                return Ok(Turn::Wait(wants));
            }
            if let Turn::Wait(wants) = response.finish(waker) {
                return Ok(Turn::Wait(wants));
            }
        }
        drop(response);
        drop(answering);
        if let Some(server) = incoming.server.upgrade() {
            server.answered(cx, &incoming)?;
        }
        Ok(Turn::Done(Value::Unit))
    })
}

fn upgrade(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let incoming = incoming(a)?;
    let status = argument::<&Int>(a, 1)?.saturated();
    let headers: Vec<&str> = argument(a, 2)?;
    let mut answering = locked(&incoming.answering);
    if answering.gone || answering.wrote {
        return answer(failure("Protocol", ALREADY));
    }
    if incoming.request.head.version.0 > 1 {
        // The connection has other requests.
        return answer(failure("Protocol", "feature not supported"));
    }
    answering.wrote = true;
    drop(answering);
    let connection = incoming.connection.upgrade();
    if let Some((server, connection)) = incoming.server.upgrade().zip(connection) {
        server.hand_over(&connection);
    }
    let line = incoming.line.clone();
    line.until(Way::Read, 0);
    line.until(Way::Write, 0);
    line.unread(&locked(&incoming.body).rest().held);
    let lines = headers_wire(headers, Vec::new());
    let head = format!(
        "HTTP/1.1 {status:03} {}\r\n{lines}\r\n",
        status_text(status)
    );
    let mut put = Put::new(&line, head.into_bytes());
    repeat(cx, move |cx| {
        Ok(match put.go() {
            None => Turn::Wait(Wants::Outside(put.wait(&cx.waker()))),
            Some(Ok(())) => {
                let conn = Conn::over(line.clone());
                Turn::Done(Tried::<_, ()>(Ok(conn)).answer())
            }
            Some(Err(error)) => {
                line.close();
                Turn::Done(failure("Protocol", &line.says("write", &error)))
            }
        })
    })
}

pub(crate) fn acting(name: &str) -> Option<Acting> {
    Some(match name {
        "http/host.listen" | "http/host.listen_tls" => listen,
        "http/host.address" => |_, a| answer(server(a)?.door.address.text()),
        "http/host.next" => |cx, a| begin(cx, Next(server(a)?, None)),
        "http/host.shutdown" => |cx, a| {
            let timeout = argument::<&Int>(a, 1)?.saturated();
            shutdown(cx, server(a)?, timeout)
        },
        "http/host.close_connections" => |_, a| {
            for connection in server(a)?.all() {
                locked(&connection.held).line.close();
            }
            answer(())
        },
        "http/host.in_method" => |_, a| answer(&*incoming(a)?.request.method),
        "http/host.in_host" => |_, a| answer(&*incoming(a)?.request.host),
        "http/host.in_remote" => |_, a| answer(incoming(a)?.line.remote.text()),
        "http/host.in_target" => |_, a| answer(&*incoming(a)?.request.target),
        "http/host.in_protocol" => |_, a| {
            let (major, minor) = incoming(a)?.request.head.version;
            answer(vec![major, minor])
        },
        "http/host.in_headers" => |_, a| answer(flat(&incoming(a)?.request.head.headers)),
        "http/host.in_trailers" => |_, a| {
            let incoming = incoming(a)?;
            let trailers = locked(&incoming.body).trailers();
            answer(trailers)
        },
        "http/host.in_content_length" => |_, a| answer(incoming(a)?.request.head.length),
        "http/host.in_transfer_encoding" => |_, a| {
            let chunked = incoming(a)?.request.head.chunked;
            answer(chunked.then_some("chunked").into_iter().collect::<Vec<_>>())
        },
        "http/host.in_close?" => |_, a| answer(incoming(a)?.request.head.closes),
        "http/host.in_body" => |_, a| answer(Reader::through(REQUEST, Reads(incoming(a)?))),
        "http/host.in_local" => |_, a| answer(incoming(a)?.line.local.text()),
        "http/host.in_tls" => |_, a| answer(tls::state(&incoming(a)?.line)),
        "http/host.extend_read_deadline" => |_, a| {
            let incoming = incoming(a)?;
            let answering = locked(&incoming.answering);
            if answering.gone {
                return answer(Tried::<(), _>(Err("the request is finished")));
            }
            let by = argument::<&Int>(a, 1)?.saturated();
            locked(&answering.response).until(Way::Read, from_now(by));
            answer(Tried::<_, ()>(Ok(())))
        },
        "http/host.upgrade" => upgrade,
        "http/host.respond" => respond,
        "http/host.produce" => |_, a| produce(a),
        "http/host.finish" => finish,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use super::*;
    use crate::testing::{is_shut, shown, Caller};

    const SECOND: i64 = 1_000_000_000;

    /// A server with a limit on the time a head takes, and its address.
    fn serves(caller: &mut Caller, read_head: i64) -> (Value, String) {
        let (none, no) = (Vec::<i64>::new, Value::Unit);
        let args = [
            "127.0.0.1:0".answer(),
            None::<()>.answer(),
            vec![0, read_head, 0, 0].answer(),
            none().answer(),
            vec![true, true, true].answer(),
            none().answer(),
            false.answer(),
            none().answer(),
            none().answer(),
            no.clone(),
            false.answer(),
            no.clone(),
            false.answer(),
            no,
            false.answer(),
        ];
        let server = caller.must("http/host.listen", &args);
        let at = caller.call("http/host.address", std::slice::from_ref(&server));
        (server, at.as_str().unwrap().to_string())
    }

    /// The request that is next, which a test knows there is.
    fn next(caller: &mut Caller, server: &Value) -> Value {
        let next = caller.call("http/host.next", std::slice::from_ref(server));
        let request: Option<&Value> = argument(std::slice::from_ref(&next), 0).unwrap();
        request.expect("a request").clone()
    }

    fn look_all(caller: &mut Caller, server: &Shared<Server>) {
        look_once(caller, &server.clone().answer());
    }

    fn respond(caller: &mut Caller, request: &Value, text: &str) -> Value {
        let nothing = Vec::<&str>::new;
        let reader = Reader::held("", &[]).answer();
        let args = [
            request.clone(),
            200_i64.answer(),
            nothing().answer(),
            nothing().answer(),
            1_i64.answer(),
            nomi_rt::Bytes::from(text.as_bytes()).answer(),
            reader,
            (-1_i64).answer(),
            0_i64.answer(),
            false.answer(),
        ];
        let said = caller.call("http/host.respond", &args);
        caller.call("http/host.finish", &[request.clone(), None::<()>.answer()]);
        said
    }

    /// Everything the server sends until it ends the connection, while it is
    /// asked for a next request.
    fn rest(caller: &mut Caller, server: &Value, mut client: TcpStream) -> String {
        let server: Shared<Server> = argument(std::slice::from_ref(server), 0).unwrap();
        client.set_nonblocking(true).unwrap();
        let (mut got, mut chunk) = (Vec::new(), [0; 1024]);
        for _ in 0..100_000 {
            look_all(caller, &server);
            match client.read(&mut chunk) {
                Ok(0) => return String::from_utf8(got).unwrap(),
                Ok(count) => got.extend_from_slice(&chunk[..count]),
                Err(_) => std::thread::sleep(Duration::from_micros(100)),
            }
        }
        panic!("the connection stays open")
    }

    #[test]
    fn a_connection_serves_one_request_after_another() {
        let mut caller = Caller::default();
        let (server, at) = serves(&mut caller, 0);
        let mut client = TcpStream::connect(at).unwrap();
        let two = "POST /a HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\nhi\
                   GET /b HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n";
        client.write_all(two.as_bytes()).unwrap();
        for target in ["/a", "/b"] {
            let request = next(&mut caller, &server);
            let got = caller.call("http/host.in_target", std::slice::from_ref(&request));
            assert_eq!(got.as_str().map(|s| &**s), Some(target));
            assert_eq!(shown(&respond(&mut caller, &request, target)), "Ok(<Unit>)");
        }
        let got = rest(&mut caller, &server, client);
        let bodies: Vec<&str> = got.split("\r\n\r\n").collect();
        assert_eq!(bodies.len(), 3, "{got}");
        assert!(bodies[1].starts_with("/aHTTP/1.1 200 OK\r\n"), "{got}");
        assert!(bodies[1].ends_with("Connection: close"), "{got}");
        assert_eq!(bodies[2], "/b");
    }

    /// A body that was read to its end is closed like any other, and one that
    /// never was has nothing to close.
    #[test]
    fn a_body_is_closed_once_its_request_is_answered() {
        let mut caller = Caller::default();
        let (server, at) = serves(&mut caller, 0);
        let mut client = TcpStream::connect(at).unwrap();
        let end = shown(&Tried::<_, &str>(Ok("")).answer());
        for (request, body, then) in [
            ("GET / HTTP/1.1\r\nHost: x\r\n\r\n", "", &*end),
            (
                "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 2\r\n\r\nhi",
                "hi",
                "Err(Closed())",
            ),
        ] {
            client.write_all(request.as_bytes()).unwrap();
            let request = next(&mut caller, &server);
            let reader = [caller.call("http/host.in_body", std::slice::from_ref(&request))];
            let read =
                |caller: &mut Caller| shown(&caller.call("io.Reader.read_all_text", &reader));
            let all = shown(&Tried::<_, &str>(Ok(body)).answer());
            assert_eq!([read(&mut caller), read(&mut caller)], [all, end.clone()]);
            respond(&mut caller, &request, "");
            assert_eq!([read(&mut caller), read(&mut caller)], [then, then]);
        }
    }

    #[test]
    fn a_client_that_leaves_stops_the_call_for_its_request() {
        let mut caller = Caller::default();
        let (server, at) = serves(&mut caller, 0);
        let mut client = TcpStream::connect(at).unwrap();
        client
            .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let request = next(&mut caller, &server);
        // Any handle does for a caller that only counts.
        let call = Handle::new(Reader::held("", &[]));
        stop_with(&request, Some(call)).unwrap();
        let held: Shared<Server> = argument(std::slice::from_ref(&server), 0).unwrap();
        look_all(&mut caller, &held);
        assert_eq!(caller.stopped, 0);
        drop(client);
        for _ in 0..10_000 {
            look_all(&mut caller, &held);
            if caller.stopped > 0 {
                break;
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        look_all(&mut caller, &held);
        assert_eq!(caller.stopped, 1);
    }

    /// What an idle connection costs is counted: nobody goes on with one until
    /// something comes, and then with that one alone.
    #[test]
    fn an_idle_connection_is_left_alone() {
        let mut caller = Caller::default();
        let (server, at) = serves(&mut caller, 0);
        let held: Shared<Server> = argument(std::slice::from_ref(&server), 0).unwrap();
        let ask = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n";
        let mut clients = Vec::new();
        for _ in 0..3 {
            let mut client = TcpStream::connect(&at).unwrap();
            client.write_all(ask).unwrap();
            let request = next(&mut caller, &server);
            assert_eq!(shown(&respond(&mut caller, &request, "")), "Ok(<Unit>)");
            clients.push(client);
        }
        look_all(&mut caller, &held);
        for _ in 0..100 {
            assert!(!held.look(&mut caller).unwrap(), "nothing came");
        }
        for connection in held.all() {
            assert_eq!(locked(&connection.held).line.waiting(Way::Read), 1);
        }
        clients[1].write_all(ask).unwrap();
        let rung = || locked(&held.bells.rung).iter().copied().collect::<Vec<_>>();
        for _ in 0..10_000 {
            if !rung().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        assert_eq!(rung(), [held.all()[1].bell.id]);
        next(&mut caller, &server);
        // Whoever waits in `next` is listed for as long as it waits.
        let waits = caller.begin("http/host.next", std::slice::from_ref(&server));
        assert_eq!(held.bells.waiting.count(), 1);
        drop(waits);
        assert_eq!(held.bells.waiting.count(), 0);
    }

    #[test]
    fn a_head_that_does_not_come_in_time_ends_the_connection() {
        let mut caller = Caller::default();
        let (server, at) = serves(&mut caller, SECOND / 100);
        let mut client = TcpStream::connect(at).unwrap();
        client.write_all(b"GET / HTTP/1.1\r\n").unwrap();
        assert_eq!(rest(&mut caller, &server, client), "");
    }

    #[test]
    fn a_server_ends_once_its_requests_are_answered_or_the_time_is_over() {
        for answers in [true, false] {
            let mut caller = Caller::default();
            let (server, at) = serves(&mut caller, 0);
            let mut client = TcpStream::connect(&at).unwrap();
            client
                .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
                .unwrap();
            let request = next(&mut caller, &server);
            let time = if answers { 60 * SECOND } else { SECOND / 50 };
            if answers {
                let held: Shared<Server> = argument(std::slice::from_ref(&server), 0).unwrap();
                held.shutdown(time);
                assert!(!held.end(), "a request is being answered");
                assert_eq!(shown(&respond(&mut caller, &request, "")), "Ok(<Unit>)");
            }
            caller.call("http/host.shutdown", &[server.clone(), time.answer()]);
            let next = caller.call("http/host.next", std::slice::from_ref(&server));
            assert_eq!(shown(&next), "None()");
            let late = shown(&respond(&mut caller, &request, ""));
            assert_eq!(late.contains("already written"), answers, "{late}");
            assert_eq!(late.contains("Canceled"), !answers, "{late}");
            assert!(is_shut(&at), "it takes no connection");
        }
    }
}
