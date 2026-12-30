//! `http/host`'s server: connections, the requests that come over them, and
//! the answers a program gives (internal/stdhttp/server.go and Go's
//! net/http/server.go).
//!
//! No thread serves a connection. Whoever waits in `next` or `shutdown` looks
//! at each of them in turn, takes what has come and hands on the requests
//! that are whole ([`Server::look`]). The answer to a request is written by
//! the task that gives it. So a client that goes away while its request is
//! being answered is noticed while some task waits in `next`, which `serve`
//! does all the time.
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

use std::collections::VecDeque;
use std::io::Write as _;
use std::net::Shutdown;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Weak};
use std::time::{Duration, Instant};

use nomi_num::Int;
use nomi_rt::{Halt, Handle, Opaque, Shared, Value};
use nomi_zones::civil::Naive;

use crate::ask::{begin, later, watch, Away, Operation, Turn, Wants};
use crate::connection::{answer, wall_clock, Conn, Line, Put, Way};
use crate::http::{headers_wire, status_text};
use crate::http1::{flat, is_host, read_request, text, Bad, Decoder, Request};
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

/// What Go calls the states of a connection.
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

struct Connection {
    id: u64,
    line: Shared<Line>,
    since: Instant,
    stage: Stage,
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
    connections: Vec<Connection>,
    last_id: u64,
    /// The requests no task has taken.
    ready: VecDeque<Shared<Incoming>>,
    /// Those that are taken and not finished.
    taken: Vec<Shared<Incoming>>,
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
    /// Whoever locks a request's answer too locks this first.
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
    finished: bool,
    /// Whether the server gave it up.
    gone: bool,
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
        if let Some(call) = locked(&self.answering).call.take() {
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
        let turn = locked(&self.0.body).chunk(REQUEST);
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
    locked(&incoming.answering).call = call;
    Ok(())
}

/// The time so many nanoseconds from now, or 0 for none.
fn from_now(time: i64) -> i64 {
    match time {
        ..=0 => 0,
        time => wall_clock().saturating_add(time),
    }
}

impl State {
    fn call(&mut self, function: &Option<Value>, args: Vec<Value>) {
        if let Some(function) = function {
            let call = Wants::Call(function.clone(), args);
            self.calls.push_back((call, None));
        }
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
    fn tell(&self, state: &mut State, line: &Line, turns: Turns) {
        let turns = (turns as i64).answer();
        state.call(
            &self.hooks.on_state,
            vec![line.remote.text().answer(), turns],
        );
    }

    /// Tells the program of errors, or standard error when it does not ask.
    fn log(&self, state: &mut State, lines: Vec<String>) {
        for line in lines {
            if self.hooks.on_error.is_some() {
                state.call(&self.hooks.on_error, vec![line.answer()]);
                continue;
            }
            // Go's logger writes the process's own.
            let Naive { date, time } = local_time().wall();
            let day = format!("{}/{:02}/{:02}", date.year, date.month, date.day);
            let clock = format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second);
            // One that is closed hears nothing.
            let _ = writeln!(std::io::stderr(), "{day} {clock} {line}");
        }
    }

    /// Takes the connections that have come.
    fn accept(&self, state: &mut State) -> Result<(), Halt> {
        while state.stands == Stands::Serving {
            let Ok(wire) = self.door.accept() else {
                break;
            };
            let line = Line::new(wire, None);
            self.tell(state, &line, Turns::New);
            state.last_id += 1;
            state.connections.push(Connection {
                id: state.last_id,
                since: Instant::now(),
                stage: match &self.tls {
                    Some(config) => self.shake(&line, config)?,
                    None => self.first(),
                },
                line,
            });
        }
        Ok(())
    }

    /// Serves HTTP/2 on a connection.
    fn host(&self, line: &Shared<Line>) -> Stage {
        let rules = &self.rules;
        let hosting = Hosting::new(
            line.clone(),
            &rules.http2,
            rules.idle,
            rules.headers,
            rules.answers_options,
            self.keeps_alive.clone(),
        );
        Stage::Shares(hosting, Vec::new(), Vec::new())
    }

    /// Hands a request to the program.
    fn give(
        self: &Shared<Server>,
        state: &mut State,
        (id, line): (u64, &Shared<Line>),
        request: Request,
        body: Shared<Mutex<dyn Arrives>>,
        response: Shared<Mutex<dyn Answers>>,
    ) -> Shared<Incoming> {
        let incoming = Shared::new(Incoming {
            server: Shared::downgrade(self),
            id,
            line: line.clone(),
            request,
            body,
            answering: Mutex::new(Answering {
                response,
                wrote: false,
                finished: false,
                gone: false,
                call: None,
            }),
        });
        state.ready.push_back(incoming.clone());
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
    fn unshaken(&self, state: &mut State, line: &Shared<Line>, broke: &Broke) -> Option<Stage> {
        const HTTP: [&[u8; 5]; 5] = [b"GET /", b"HEAD ", b"POST ", b"PUT /", b"OPTIO"];
        let is_http = matches!(broke, Broke::NotTls { starts, .. } if HTTP.contains(&starts));
        let why = match is_http {
            true => "client sent an HTTP request to an HTTPS server".to_owned(),
            false => broke.text(),
        };
        let from = line.remote.text();
        self.log(
            state,
            vec![format!("http: TLS handshake error from {from}: {why}")],
        );
        is_http.then(|| {
            let says = "Client sent an HTTP request to an HTTPS server.";
            let says = format!("HTTP/1.0 400 Bad Request\r\n\r\n{says}\n");
            Stage::Leaves(Some(Put::new(line, says.into_bytes())))
        })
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
        request.method == "PRI" && request.head.version == (2, 0) && request.target == b"*"
    }

    /// Why a request that is read is not served.
    fn refuses(request: &Request, hosts: &[Vec<u8>]) -> Option<Vec<u8>> {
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
        state: &mut State,
        (id, line): (u64, &Shared<Line>),
        waiting: &mut Waiting,
        request: Request,
    ) -> Result<Stage, Halt> {
        if let Some(why) = Server::refuses(&request, &request.hosts) {
            return Ok(Stage::Leaves(Some(Put::new(line, why))));
        }
        let head = &request.head;
        let first = |name| match values(&head.headers, name).next() {
            Some(value) => text(value),
            None => Ok(String::new()),
        };
        let expect = first("Expect")?;
        let continues = has_word(&expect, "100-continue");
        let expects = continues && head.version >= (1, 1) && head.length != 0;
        let asked = Asked {
            is_head: request.method == "HEAD",
            version: head.version,
            connection: match head.closes && head.version >= (1, 1) {
                true => "close".to_owned(),
                false => first("Connection")?,
            },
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
        let is_options = request.method == "OPTIONS" && request.target == b"*";
        if self.rules.answers_options && is_options {
            let nothing = ["Content-Length", "0"].map(str::to_owned).to_vec();
            response.begin(200, nothing);
            return Ok(Stage::Answers(Box::new(response)));
        }
        let response = Shared::new(Mutex::new(response));
        let incoming = self.give(state, (id, line), request, body, response);
        Ok(Stage::Serves(incoming))
    }

    /// Goes on with one connection, and answers where it stands then, or
    /// `None` when it is over.
    fn go(
        self: &Shared<Server>,
        cx: &mut dyn Context,
        state: &mut State,
        connection: &mut Connection,
        stage: Stage,
        answer: Option<&Value>,
    ) -> Result<Option<Stage>, Halt> {
        let line = connection.line.clone();
        Ok(match stage {
            Stage::Shakes(shaking, true) if answer.is_none() => Some(Stage::Shakes(shaking, true)),
            Stage::Shakes(mut shaking, _) => match shaking.go(cx, answer)? {
                Turn::Wait(Wants::Time(_)) => Some(Stage::Shakes(shaking, false)),
                Turn::Wait(wants) => {
                    state.calls.push_back((wants, Some(connection.id)));
                    Some(Stage::Shakes(shaking, true))
                }
                Turn::Done(Ok(line)) => {
                    line.until(Way::Read, 0);
                    line.until(Way::Write, 0);
                    let is_http2 = line.tls.as_ref().is_some_and(|facts| facts.is_http2());
                    connection.line = line;
                    match is_http2 {
                        true => Some(self.host(&connection.line)),
                        false => self.rules.speaks[0].then(|| self.first()),
                    }
                }
                Turn::Done(Err(broke)) => self.unshaken(state, &line, &broke),
            },
            Stage::Waits(mut waiting) => {
                let came = self.read(&line, &mut waiting);
                match &came {
                    Came::Request(request) if self.starts_http2(&line, &waiting, request) => {
                        let start = b"PRI * HTTP/2.0\r\n\r\n";
                        line.unread(&[&start[..], &waiting.inbox.held].concat());
                        return Ok(Some(self.host(&line)));
                    }
                    Came::Nothing => {}
                    _ if !self.rules.speaks[0] => return Ok(None),
                    _ => {}
                }
                if !matches!(came, Came::Nothing) && waiting.begun.is_some() {
                    let is_empty = matches!(came, Came::End(None)) && waiting.inbox.held.is_empty();
                    if !is_empty {
                        self.tell(state, &line, Turns::Active);
                    }
                }
                let ends = state.stands != Stands::Serving;
                match came {
                    Came::Nothing => Some(Stage::Waits(waiting)),
                    Came::End(None) => None,
                    _ if ends => None,
                    Came::End(why) => Some(Stage::Leaves(why.map(|why| Put::new(&line, why)))),
                    Came::TooLarge => {
                        let title = status_text(431);
                        let why = refusal(431, title, &format!("431 {title}"));
                        let mut put = Put::new(&line, why);
                        // It is short, and the client may read it only now.
                        let _ = put.go();
                        Some(Server::linger(&line))
                    }
                    Came::Request(request) => {
                        Some(self.take(state, (connection.id, &line), &mut waiting, request)?)
                    }
                }
            }
            Stage::Serves(incoming) => {
                incoming.watch(cx);
                Some(Stage::Serves(incoming))
            }
            Stage::Answers(mut response) => match response.send(cx.now(), true) {
                None => Some(Stage::Answers(response)),
                Some(_) => match response.finish() {
                    None => Some(Stage::Answers(response)),
                    Some(()) => self.after(state, connection, &*response, Inbox::default(), false),
                },
            },
            Stage::Shares(hosting, mut requests, mut own) => {
                let looked = hosting.look(&mut own);
                for (request, mut stream) in looked.requests {
                    stream.until(Way::Read, from_now(self.rules.read));
                    stream.until(Way::Write, from_now(self.rules.write));
                    let stream = Shared::new(Mutex::new(stream));
                    let at = (connection.id, &line);
                    let incoming = self.give(state, at, request, stream.clone(), stream);
                    requests.push(Shared::downgrade(&incoming));
                }
                for is_busy in looked.turns {
                    self.tell(
                        state,
                        &line,
                        if is_busy { Turns::Active } else { Turns::Idle },
                    );
                }
                requests.retain(|incoming| match incoming.upgrade() {
                    Some(incoming) => {
                        incoming.watch(cx);
                        true
                    }
                    None => false,
                });
                match looked.is_over {
                    false => Some(Stage::Shares(hosting, requests, own)),
                    // Its client was told why.
                    true => looked.log.map(|why| {
                        self.log(state, vec![why]);
                        Server::linger(&line)
                    }),
                }
            }
            Stage::Leaves(mut put) => match put.as_mut().map(|put| put.go().is_none()) {
                Some(true) => Some(Stage::Leaves(put)),
                _ => None,
            },
            Stage::Lingers(until) => (Instant::now() < until).then_some(Stage::Lingers(until)),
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
        state: &mut State,
        connection: &mut Connection,
        response: &dyn Answers,
        inbox: Inbox,
        after_post: bool,
    ) -> Option<Stage> {
        let line = &connection.line;
        line.until(Way::Read, 0);
        line.until(Way::Write, 0);
        if !response.keeps() {
            return response.lingers().then(|| Server::linger(line));
        }
        self.tell(state, line, Turns::Idle);
        connection.since = Instant::now();
        let waits = self.keeps_alive.load(Ordering::Relaxed);
        waits.then(|| {
            Stage::Waits(Waiting {
                inbox,
                is_first: false,
                begun: None,
                after_post,
                until: from_now(self.rules.idle),
            })
        })
    }

    /// Looks at every connection once, and goes on with those that can.
    /// `answered` is what the program answered to one of them.
    fn look(
        self: &Shared<Server>,
        cx: &mut dyn Context,
        answered: Option<(u64, &Value)>,
    ) -> Result<(), Halt> {
        let mut state = locked(&self.state);
        self.accept(&mut state)?;
        for mut connection in std::mem::take(&mut state.connections) {
            let stage = std::mem::replace(&mut connection.stage, Stage::Leaves(None));
            let answer = answered.filter(|(id, _)| *id == connection.id);
            let answer = answer.map(|(_, answer)| answer);
            match self.go(cx, &mut state, &mut connection, stage, answer)? {
                Some(stage) => {
                    connection.stage = stage;
                    state.connections.push(connection);
                }
                None => self.close(&mut state, &connection),
            }
        }
        Ok(())
    }

    fn close(&self, state: &mut State, connection: &Connection) {
        connection.line.close();
        self.tell(state, &connection.line, Turns::Closed);
    }

    /// Takes a connection out of the server's hands.
    fn hand_over(&self, id: u64) {
        let mut state = locked(&self.state);
        let at = state.connections.iter().position(|c| c.id == id);
        if let Some(at) = at {
            let connection = state.connections.remove(at);
            self.tell(&mut state, &connection.line, Turns::Hijacked);
        }
    }

    /// Goes on with a connection whose request is answered.
    fn answered(&self, incoming: &Incoming) {
        let mut state = locked(&self.state);
        let response = locked(&incoming.answering).response.clone();
        let lines = locked(&response).take_log();
        self.log(&mut state, lines);
        let is_it = |other: &Shared<Incoming>| std::ptr::eq(&**other, incoming);
        state.taken.retain(|other| !is_it(other));
        let at = state.connections.iter().position(|c| c.id == incoming.id);
        let Some(at) = at else { return };
        if let Stage::Shares(..) = &state.connections[at].stage {
            return;
        }
        let mut connection = state.connections.remove(at);
        let inbox = locked(&incoming.body).rest();
        let after_post = incoming.request.method == "POST";
        let response = locked(&response);
        match self.after(&mut state, &mut connection, &*response, inbox, after_post) {
            Some(stage) => {
                connection.stage = stage;
                state.connections.push(connection);
            }
            None => self.close(&mut state, &connection),
        }
    }

    /// Ends what the server has left, and answers whether it is over.
    fn end(&self) -> bool {
        let mut state = locked(&self.state);
        let Stands::Ending(until) = state.stands else {
            return state.stands == Stands::Over;
        };
        let is_late = Instant::now() >= until;
        for connection in std::mem::take(&mut state.connections) {
            let is_idle = match &connection.stage {
                Stage::Waits(waiting) => !waiting.is_first || connection.since.elapsed() > NEW,
                Stage::Shakes(..) => connection.since.elapsed() > NEW,
                Stage::Shares(hosting, ..) if hosting.is_new() => connection.since.elapsed() > NEW,
                Stage::Shares(hosting, ..) => !hosting.serves(),
                _ => false,
            };
            match is_idle || is_late {
                true => self.close(&mut state, &connection),
                false => state.connections.push(connection),
            }
        }
        let is_done = state.connections.is_empty() && state.taken.is_empty();
        if !is_done && !is_late {
            return false;
        }
        state.stands = Stands::Over;
        let state = &mut *state;
        for incoming in state.taken.drain(..).chain(state.ready.drain(..)) {
            locked(&incoming.answering).gone = true;
        }
        true
    }

    fn shutdown(&self, timeout: i64) {
        let mut state = locked(&self.state);
        if state.stands != Stands::Serving {
            return;
        }
        let timeout = Duration::from_nanos(timeout.max(0).unsigned_abs());
        let until = Instant::now().checked_add(timeout);
        // A time that far off is never.
        let until = until.unwrap_or_else(|| Instant::now() + Duration::from_secs(1 << 32));
        state.stands = Stands::Ending(until);
        self.keeps_alive.store(false, Ordering::Relaxed);
        self.door.close();
        for connection in &state.connections {
            if let Stage::Shares(hosting, ..) = &connection.stage {
                hosting.wind_down();
            }
        }
        state.call(&self.hooks.on_shutdown, Vec::new());
    }
}

/// `next`, and the connection whose question the program is answering.
struct Next(Shared<Server>, Option<u64>);

impl Operation for Next {
    fn go(&mut self, cx: &mut dyn Context, answer: Option<&Value>) -> Result<Turn<Value>, Halt> {
        self.0.look(cx, self.1.take().zip(answer))?;
        let mut state = locked(&self.0.state);
        if let Some((wants, id)) = state.calls.pop_front() {
            self.1 = id;
            return Ok(Turn::Wait(wants));
        }
        if state.stands == Stands::Over {
            return Ok(Turn::Done(None::<()>.answer()));
        }
        Ok(match state.ready.pop_front() {
            Some(incoming) => {
                state.taken.push(incoming.clone());
                Turn::Done(Some(incoming).answer())
            }
            None => Turn::Wait(later()),
        })
    }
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
        speaks,
        http2: Limits::of(&numbers(a, 7)?, &argument::<Vec<bool>>(a, 8)?, true, head),
    });
    let keeps_alive = Shared::new(AtomicBool::new(flags.first() == Some(&true)));
    let of = address.clone();
    let away = Away::start(move || match given {
        Some(given) => Ok(given.door.clone()),
        None => Door::open("tcp", &of).map(Shared::new),
    })?;
    watch(cx, move |_| {
        let Some(opened) = away.came()? else {
            return Ok(None);
        };
        let over = || Halt::malformed("a server that is open already");
        let opened = match opened {
            Ok(door) => Ok(Shared::new(Server {
                door,
                tls: tls.clone(),
                rules: rules.take().ok_or_else(over)?,
                hooks: hooks.take().ok_or_else(over)?,
                keeps_alive: keeps_alive.clone(),
                state: Mutex::new(State {
                    stands: Stands::Serving,
                    connections: Vec::new(),
                    last_id: 0,
                    ready: VecDeque::new(),
                    taken: Vec::new(),
                    calls: VecDeque::new(),
                }),
            })),
            Err(why) => Err(vec!["Listen".to_owned(), address.clone(), why.text]),
        };
        Ok(Some(Tried(opened).answer()))
    })
}

/// One look at a server's connections, as whoever waits in `next` takes.
#[cfg(test)]
pub(crate) fn look_once(cx: &mut dyn Context, server: &Value) {
    let server: Shared<Server> = argument(std::slice::from_ref(server), 0).unwrap();
    server.look(cx, None).unwrap();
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
                let sent = locked(&answering.response).send(now, false);
                match sent {
                    None => return Ok(Turn::Wait(later())),
                    Some(Err(why)) => return Ok(Turn::Done(failure("Protocol", &why))),
                    Some(Ok(())) => self.sends = false,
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
                            // std::http answers nobody what went wrong here.
                            self.end();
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
            // Past what Go reads first, it sends what there is room for.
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
        let answering = locked(&self.incoming.answering);
        locked(&answering.response).end_with(trailers);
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
        let mut response = locked(&answering.response);
        match response.write(data) {
            Ok(is_much) => sends = is_much,
            Err(unfit) => {
                response.end_with(owned(trailers));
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
        let answering = locked(&self.0.answering);
        if answering.gone || answering.finished {
            return Err(CLOSED);
        }
        let wrote = locked(&answering.response).write(octets);
        wrote.map(drop).map_err(|_| CLOSED)
    }

    fn written(&mut self) -> Option<Did<()>> {
        let answering = locked(&self.0.answering);
        let sent = locked(&answering.response).send(wall_clock(), false)?;
        // A connection that failed is closed.
        Some(sent.map_err(|_| CLOSED))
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

fn finish(cx: &mut dyn Context, a: &[Value]) -> Result<Reply, Halt> {
    let incoming = incoming(a)?;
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
    }
    locked(&answering.response).end_with(owned(argument(a, 1)?));
    drop(answering);
    watch(cx, move |cx| {
        let answering = locked(&incoming.answering);
        let mut response = locked(&answering.response);
        // One whose connection the program took has nothing to send.
        let is_over = answering.gone || !response.has_head();
        if !is_over && response.send(cx.now(), true).is_none() {
            return Ok(None);
        }
        if !is_over && response.finish().is_none() {
            return Ok(None);
        }
        drop(response);
        drop(answering);
        if let Some(server) = incoming.server.upgrade() {
            server.answered(&incoming);
        }
        Ok(Some(Value::Unit))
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
    if let Some(server) = incoming.server.upgrade() {
        server.hand_over(incoming.id);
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
    watch(cx, move |_| {
        Ok(match put.go() {
            None => None,
            Some(Ok(())) => {
                let conn = Conn::over(line.clone());
                Some(Tried::<_, ()>(Ok(conn)).answer())
            }
            Some(Err(error)) => {
                line.close();
                Some(failure("Protocol", &line.says("write", &error)))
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
            let server = server(a)?;
            server.shutdown(argument::<&Int>(a, 1)?.saturated());
            watch(cx, move |cx| {
                server.look(cx, None)?;
                Ok(server.end().then_some(Value::Unit))
            })
        },
        "http/host.close_connections" => |_, a| {
            let server = server(a)?;
            for connection in &locked(&server.state).connections {
                connection.line.close();
            }
            answer(())
        },
        "http/host.in_method" => |_, a| answer(&*incoming(a)?.request.method),
        "http/host.in_host" => |_, a| answer(text(&incoming(a)?.request.host)?),
        "http/host.in_remote" => |_, a| answer(incoming(a)?.line.remote.text()),
        "http/host.in_target" => |_, a| answer(text(&incoming(a)?.request.target)?),
        "http/host.in_protocol" => |_, a| {
            let (major, minor) = incoming(a)?.request.head.version;
            answer(vec![major, minor])
        },
        "http/host.in_headers" => |_, a| answer(flat(&incoming(a)?.request.head.headers)?),
        "http/host.in_trailers" => |_, a| {
            let incoming = incoming(a)?;
            let trailers = locked(&incoming.body).trailers()?;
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
    use crate::testing::{shown, Caller};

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
        caller.call("http/host.finish", &[request.clone(), nothing().answer()]);
        said
    }

    /// Everything the server sends until it ends the connection, while it is
    /// asked for a next request.
    fn rest(caller: &mut Caller, server: &Value, mut client: TcpStream) -> String {
        let server: Shared<Server> = argument(std::slice::from_ref(server), 0).unwrap();
        client.set_nonblocking(true).unwrap();
        let (mut got, mut chunk) = (Vec::new(), [0; 1024]);
        for _ in 0..100_000 {
            server.look(caller, None).unwrap();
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

    /// As Go's `http.body` and `http.NoBody`: a body that was read to its end
    /// is closed like any other, and one that never was has nothing to close.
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
        held.look(&mut caller, None).unwrap();
        assert_eq!(caller.stopped, 0);
        drop(client);
        for _ in 0..10_000 {
            held.look(&mut caller, None).unwrap();
            if caller.stopped > 0 {
                break;
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        held.look(&mut caller, None).unwrap();
        assert_eq!(caller.stopped, 1);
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
            assert!(TcpStream::connect(&at).is_err(), "it takes no connection");
        }
    }
}
