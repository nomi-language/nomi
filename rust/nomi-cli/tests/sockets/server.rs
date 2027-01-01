//! `http.serve`: the octets of its answers, the requests it takes and refuses,
//! and its connections.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

use crate::support::{command, nomi, prints, says, soon, text, Peer, Program, Wire};

const SERVER: &str = include_str!("programs/server.nomi");

/// The option of the program's server that a test puts its own after.
const OPTION: &str = "shutdown_timeout: Duration.seconds(30)";

/// The handler of a request that waits for the test (`gate` of the program).
struct Held {
    says: String,
    lets: Sender<&'static str>,
    ended: Receiver<()>,
}

/// The server's program, its address, and the handlers that wait.
struct Server {
    program: Program,
    at: String,
    held: Receiver<Held>,
}

impl Server {
    fn new(name: &str, options: &str) -> Server {
        let (told, held) = channel();
        let told = Mutex::new(told);
        let gate = Peer::new(move |wire, _| {
            let says = wire.line().trim_end().to_owned();
            let (lets, let_go) = channel();
            let (ends, ended) = channel();
            let held = Held { says, lets, ended };
            let _ = told.lock().unwrap().send(held);
            // It goes on with a line, or ends when it is stopped before.
            let mut writes = wire.stream().try_clone().unwrap();
            std::thread::spawn(move || {
                if let Ok(line) = let_go.recv() {
                    let _ = std::io::Write::write_all(&mut writes, format!("{line}\n").as_bytes());
                }
            });
            wire.rest();
            let _ = ends.send(());
        });
        let source = SERVER.replace("GATE", &gate.at);
        let mut program =
            Program::run(name, &source.replace(OPTION, &format!("{OPTION}{options}")));
        let at = program.line();
        Server { program, at, held }
    }

    /// Sends this and answers all that comes back until the server closes.
    fn all(&self, request: &str) -> String {
        Wire::sends(&self.at, request).rest()
    }

    fn held(&self) -> Held {
        soon(&self.held)
    }
}

fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: x\r\n\r\n")
}

/// The answer without the `Date` that the server gives it, which must be there.
fn undated(answer: &str) -> String {
    let (mut kept, mut dates) = (String::new(), 0);
    for line in answer.split_inclusive('\n') {
        match line.strip_prefix("Date: ") {
            Some(date) if date.ends_with(" GMT\r\n") => dates += 1,
            _ => kept.push_str(line),
        }
    }
    assert_eq!(dates, 1, "{answer}");
    kept
}

#[test]
fn an_answer_is_these_octets() {
    let server = Server::new("octets.nomi", "");
    let mut wire = Wire::open(&server.at);
    let plain = "Content-Type: text/plain; charset=utf-8\r\n";
    for (request, want) in [
        (
            get("/a"),
            format!("HTTP/1.1 200 OK\r\nContent-Length: 15\r\n{plain}\r\nGET /a HTTP/1.1"),
        ),
        (
            get("/empty"),
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_owned(),
        ),
        (get("/none"), "HTTP/1.1 204 No Content\r\n\r\n".to_owned()),
    ] {
        wire.send(request);
        let got = wire.message();
        assert_eq!(undated(&(got.head + &got.body)), want);
    }
    // The server gives a date, unless the handler gave one.
    wire.send(get("/long"));
    let got = wire.message();
    assert_eq!(got.values("date"), ["now"]);
    assert_eq!(got.values("x-a"), ["1", "2"]);
}

/// A HEAD is told what a GET is, and has no body. A `Content-Length` of the
/// handler's own is the only one.
#[test]
fn a_length_is_said_once_and_a_head_has_no_body() {
    let server = Server::new("length.nomi", "");
    for (request, body) in [
        (
            "GET /length HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
            "hello",
        ),
        (
            "HEAD /length HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
            "",
        ),
    ] {
        let all = server.all(request);
        let (head, got) = all.split_once("\r\n\r\n").unwrap();
        let lengths = head
            .lines()
            .filter(|l| l.to_lowercase().starts_with("content-length"));
        assert_eq!(lengths.collect::<Vec<_>>(), ["Content-Length: 5"], "{all}");
        assert_eq!(got, body);
    }
    let all = server.all("HEAD /a HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(
        all.contains("\r\nContent-Length: 16\r\n") && all.ends_with("\r\n\r\n"),
        "{all}"
    );
}

/// What a handler flushes is a chunk that the client has before the handler goes
/// on, and trailers come after the last.
#[test]
fn a_produced_body_is_chunks_that_come_as_they_are_flushed() {
    let server = Server::new("chunks.nomi", "");
    let mut wire = Wire::sends(&server.at, get("/chunks"));
    let head = wire.head();
    assert!(
        head.contains("\r\nTransfer-Encoding: chunked\r\n"),
        "{head}"
    );
    assert!(head.contains("\r\nTrailer: X-Sum\r\n"), "{head}");
    assert!(!head.contains("Content-Length"), "{head}");
    assert_eq!(text(&wire.octets(8)), "3\r\none\r\n");
    let held = server.held();
    assert_eq!(held.says, "one was sent");
    held.lets.send("go").unwrap();
    let last = "5\r\nthree\r\n0\r\nX-Sum: 8\r\n\r\n";
    assert_eq!(text(&wire.octets(last.len())), last);
    // The connection has another request.
    wire.send(get("/a"));
    assert_eq!(wire.message().body, "GET /a HTTP/1.1");

    // HTTP/1.0 has no chunks: the body goes on until the connection closes.
    let mut old = Wire::sends(&server.at, "GET /chunks HTTP/1.0\r\n\r\n");
    let head = old.head();
    assert!(
        !head.contains("Transfer-Encoding") && !head.contains("Content-Length"),
        "{head}"
    );
    server.held().lets.send("go").unwrap();
    assert_eq!(old.rest(), "onethree");
}

#[test]
fn a_connection_is_kept_as_its_version_and_its_headers_say() {
    let server = Server::new("kept.nomi", "");
    let two = |first: &str| {
        server.all(&format!(
            "{first}{}",
            "GET /b HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
        ))
    };
    let answers =
        |all: &str| all.matches("HTTP/1.1 200 OK").count() + all.matches("HTTP/1.0 200 OK").count();
    // Requests that are sent at once are answered in order.
    let all = two(&get("/a").repeat(3));
    assert_eq!(answers(&all), 4, "{all}");
    let places = ["GET /a", "GET /b"].map(|x| all.find(x).unwrap());
    assert!(places.is_sorted(), "{all}");
    assert!(all.contains("\r\nConnection: close\r\n"), "{all}");

    let all = two("GET /a HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert_eq!(answers(&all), 1, "{all}");
    let all = two("GET /a HTTP/1.0\r\n\r\n");
    assert_eq!(answers(&all), 1, "{all}");
    assert!(!all.contains("keep-alive"), "{all}");
    let all = two("GET /a HTTP/1.0\r\nConnection: keep-alive\r\n\r\n");
    assert_eq!(answers(&all), 2, "{all}");
    assert!(all.contains("\r\nConnection: keep-alive\r\n"), "{all}");
    // The handler ends it.
    let all = two(&get("/closes"));
    assert_eq!(answers(&all), 1, "{all}");
    assert!(all.contains("\r\nConnection: close\r\n"), "{all}");
}

/// A client that asks first is told to go on when the handler reads the body,
/// and is not when it does not.
#[test]
fn a_client_that_expects_100_is_told_to_go_on_once_the_body_is_read() {
    let server = Server::new("expect.nomi", "");
    let ask = |path: &str| {
        format!(
            "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n"
        )
    };
    let mut wire = Wire::sends(&server.at, ask("/echo"));
    assert_eq!(wire.head(), "HTTP/1.1 100 Continue\r\n\r\n");
    wire.send("hello");
    assert_eq!(wire.message().body, "hello");

    let mut wire = Wire::sends(&server.at, ask("/a"));
    let got = wire.message();
    assert_eq!(got.line(), "HTTP/1.1 200 OK");
    assert_eq!(got.values("connection"), ["close"], "{got:?}");
    assert_eq!(wire.rest(), "");

    let other = ask("/a").replace("100-continue", "more");
    let all = server.all(&other);
    assert!(
        all.starts_with("HTTP/1.1 417 Expectation Failed\r\n"),
        "{all}"
    );
}

#[test]
fn a_request_that_breaks_a_rule_is_refused_and_ends_its_connection() {
    let server = Server::new("refused.nomi", ", max_header_bytes: 1000");
    let long = |octets: usize| {
        format!(
            "GET / HTTP/1.1\r\nHost: x\r\nX-Long: {}\r\n\r\n",
            "x".repeat(octets)
        )
    };
    let request = |headers: &str| format!("POST /echo HTTP/1.1\r\n{headers}\r\n");
    let bad = "400 Bad Request";
    for (request, status) in [
        (
            "GET / HTTP/1.1\r\n\r\n".to_owned(),
            "400 Bad Request: missing required Host header",
        ),
        (
            "GET / HTTP/1.1\r\nHost: x\r\nHost: y\r\n\r\n".to_owned(),
            bad,
        ),
        (
            "GET / HTTP/1.1\r\nHost: a b\r\n\r\n".to_owned(),
            "400 Bad Request: malformed Host header",
        ),
        (
            "GET / HTTP/3.0\r\nHost: x\r\n\r\n".to_owned(),
            "505 HTTP Version Not Supported: unsupported protocol version",
        ),
        ("nonsense\r\n\r\n".to_owned(), bad),
        (
            "GET / HTTP/1.1\r\nHost: x\r\nno colon\r\n\r\n".to_owned(),
            bad,
        ),
        (
            "GET / HTTP/1.1\r\nHost: x\r\nA : b\r\n\r\n".to_owned(),
            "400 Bad Request: invalid header name",
        ),
        (
            request("Host: x\r\nContent-Length: 1\r\nContent-Length: 2\r\n"),
            bad,
        ),
        (request("Host: x\r\nContent-Length: -1\r\n"), bad),
        (
            request("Host: x\r\nTransfer-Encoding: gzip\r\n"),
            "501 Not Implemented",
        ),
        (
            request("Host: x\r\nTransfer-Encoding: chunked, chunked\r\n"),
            "501 Not Implemented",
        ),
        // The limit is of the request line and the headers, and 4096 more.
        (long(6000), "431 Request Header Fields Too Large"),
    ] {
        let all = server.all(&request);
        assert!(
            all.starts_with(&format!("HTTP/1.1 {status}")),
            "{request:.200}\n{all}"
        );
        assert!(
            all.contains("\r\nConnection: close\r\n"),
            "{request:.200}\n{all}"
        );
        assert_eq!(all.matches("HTTP/1.1").count(), 1, "{all}");
    }
    let mut wire = Wire::sends(&server.at, long(4000));
    assert_eq!(wire.message().line(), "HTTP/1.1 200 OK");
}

/// A handler has the parts of a request as Strings. What is not UTF-8 has no
/// handler, and the server answers the requests after it.
#[test]
fn a_request_that_is_not_utf_8_is_refused() {
    let server = Server::new("not_utf8.nomi", "");
    let asks = |target: &[u8], header: &[u8]| {
        [
            b"GET ",
            target,
            b" HTTP/1.1\r\nHost: x\r\n",
            header,
            b"\r\n",
        ]
        .concat()
    };
    for request in [
        asks(b"/%ff", b""),
        asks(b"/%c3%28?a=1", b""),
        asks(b"http://x/a/%80", b""),
        asks(b"/\xff", b""),
        asks(b"/?a=\xff", b""),
        asks(b"/", b"X-A: a\xffb\r\n"),
        asks(b"/", b"Cookie: a=\xff\r\n"),
        asks(b"/", b"User-Agent: \xe9\r\n"),
        asks(b"/", b"X-\xff: a\r\n"),
    ] {
        let mut wire = Wire::sends(&server.at, &request);
        let got = wire.rest();
        let want = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain; charset=utf-8\r\n\
                    Connection: close\r\n\r\n400 Bad Request";
        assert_eq!(got, want, "{}", text(&request));
        let mut wire = Wire::sends(&server.at, get("/a"));
        assert_eq!(wire.message().body, "GET /a HTTP/1.1");
    }
    // A query crosses as it was sent, and text that is UTF-8 is read.
    for target in ["/a?b=%ff", "/%61", "/a?\u{e9}"] {
        let mut wire = Wire::sends(&server.at, get(target));
        assert_eq!(wire.message().body, "GET /a HTTP/1.1", "{target}");
    }
    // The body is the program's to read, so what follows one that is not text
    // is a mistake of the body.
    let head = "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\nTrailer: X-T\r\n";
    let sent = [head.as_bytes(), b"\r\n1\r\na\r\n0\r\nX-T: \xff\r\n\r\n"].concat();
    let got = Wire::sends(&server.at, sent).message();
    assert_eq!(got.line(), "HTTP/1.1 400 Bad Request", "{got:?}");
    let mut wire = Wire::sends(&server.at, get("/a"));
    assert_eq!(wire.message().body, "GET /a HTTP/1.1");
}

/// A request over HTTP/2 is answered on its own stream, and its connection goes
/// on with the next.
#[test]
fn a_request_over_http2_that_is_not_utf_8_is_refused() {
    let speaks = ", protocols: Some(http.Protocols{unencrypted_http2: True})";
    let server = Server::new("not_utf8_http2.nomi", speaks);
    // The headers of a GET over http, in HPACK (RFC 7541): two fields of its
    // table, then a path, a host and a header in full.
    let asks = |stream: u8, path: &[u8], value: &[u8]| {
        let sized = |text: &[u8]| [&[text.len() as u8], text].concat();
        let block = [
            &[0x82, 0x86, 0x04][..],
            &sized(path),
            &[0x01],
            &sized(b"x"),
            &[0x00],
            &sized(b"x-a"),
            &sized(value),
        ]
        .concat();
        // It ends the headers, and the stream.
        let frame = [0, 0, block.len() as u8, 1, 5, 0, 0, 0, stream];
        [&frame[..], &block].concat()
    };
    let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\x04\0\0\0\0\0";
    let mut wire = Wire::sends(&server.at, preface);
    for (stream, path, value, status, body) in [
        (1, &b"/%ff"[..], &b"a"[..], 0x8c, "400 Bad Request"),
        (3, b"/a", b"\xff", 0x8c, "400 Bad Request"),
        (5, b"/a", b"a", 0x88, "GET /a HTTP/2.0"),
    ] {
        wire.send(asks(stream, path, value));
        let (mut first, mut got) = (None, Vec::new());
        loop {
            let frame = wire.octets(9);
            let length = usize::from(frame[1]) << 8 | usize::from(frame[2]);
            let held = wire.octets(length);
            if frame[8] != stream {
                continue;
            }
            match frame[3] {
                0 => got.extend(held),
                1 => first = first.or(held.iter().find(|&&field| field >= 0x80).copied()),
                kind => panic!("a frame of kind {kind} for stream {stream}"),
            }
            if frame[4] & 1 == 1 {
                break;
            }
        }
        // A status that is in the table is one octet.
        assert_eq!((first, text(&got).as_str()), (Some(status), body));
    }
}

/// Chunks are read whatever the octets come in, and one that is wrong ends the
/// connection, since where the next request begins is not known.
#[test]
fn a_chunked_request_is_read_to_its_end() {
    let server = Server::new("chunked.nomi", "");
    let head = "POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n";
    let mut wire = Wire::sends(&server.at, head);
    for piece in [
        "3;a",
        "=b\r\non",
        "e\r",
        "\n2\r\nis\r\n0\r\nX-T: 1\r",
        "\n\r\n",
    ] {
        wire.send(piece);
    }
    assert_eq!(wire.message().body, "oneis");
    wire.send(get("/a"));
    assert_eq!(wire.message().body, "GET /a HTTP/1.1");

    let mut wire = Wire::sends(&server.at, format!("{head}zz\r\n{}", get("/b")));
    let got = wire.message();
    assert_eq!(got.line(), "HTTP/1.1 400 Bad Request", "{got:?}");
    assert_eq!(wire.rest(), "", "what comes after is no request");
    // A body that is cut short is not one that ends there.
    let mut wire = Wire::sends(
        &server.at,
        "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 9\r\n\r\nhalf",
    );
    wire.finish();
    let all = wire.rest();
    assert!(!all.contains(" 200 OK\r\n"), "{all}");
}

/// The rest of a body that no handler read is read past, so the next request is
/// found, up to 256 KiB. A longer one ends the connection after the answer.
#[test]
fn a_body_that_is_not_read_does_not_become_a_request() {
    let server = Server::new("unread.nomi", "");
    let post = |length: usize| {
        format!(
            "POST /a HTTP/1.1\r\nHost: x\r\nContent-Length: {length}\r\n\r\n{}",
            "x".repeat(length)
        )
    };
    let mut wire = Wire::sends(&server.at, post(1000));
    assert_eq!(wire.message().body, "POST /a HTTP/1.1");
    wire.send(get("/b"));
    assert_eq!(wire.message().body, "GET /b HTTP/1.1");

    let mut wire = Wire::open(&server.at);
    wire.send("POST /a HTTP/1.1\r\nHost: x\r\nContent-Length: 1000000\r\n\r\n");
    let got = wire.message();
    assert_eq!(got.values("connection"), ["close"], "{got:?}");
    assert_eq!(wire.rest(), "");
}

/// A handler that answers before it reads finds the body closed.
#[test]
fn a_body_is_closed_once_the_answer_has_begun() {
    let mut server = Server::new("late.nomi", "");
    let mut wire = Wire::sends(
        &server.at,
        "POST /late HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello",
    );
    assert_eq!(wire.message().body, "8\r\nanswered\r\n0\r\n\r\n");
    let said = server.program.line();
    assert!(
        said.starts_with("read Err(") && said.contains("closed"),
        "{said}"
    );
}

/// A slow client is given the time of the server's options and no more.
#[test]
fn a_client_that_is_slow_is_let_go() {
    let short = "Some(Duration.milliseconds(100))";
    let ends = |name: &str, option: &str, sent: &str| {
        let server = Server::new(name, &format!(", {option}: {short}"));
        server.all(sent)
    };
    assert_eq!(
        ends(
            "slow_head.nomi",
            "read_header_timeout",
            "GET / HTTP/1.1\r\n"
        ),
        ""
    );
    // In the middle of a line it is told so.
    let all = ends("slow_line.nomi", "read_header_timeout", "GET / HT");
    assert!(all.starts_with("HTTP/1.1 400 Bad Request\r\n"), "{all}");
    assert_eq!(ends("slow_none.nomi", "read_timeout", ""), "");
    let all = ends("slow_idle.nomi", "idle_timeout", &get("/a"));
    assert_eq!(all.matches("HTTP/1.1 200 OK").count(), 1, "{all}");
    let half = "POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 9\r\n\r\nhalf";
    let all = ends("slow_body.nomi", "read_timeout", half);
    assert!(!all.contains(" 200 OK\r\n"), "{all}");
    assert!(all.contains("\r\nConnection: close\r\n"), "{all}");
}

/// A client that goes away stops the handler of its request.
#[test]
fn a_handler_is_stopped_when_its_client_goes_away() {
    let server = Server::new("goes.nomi", "");
    let wire = Wire::sends(&server.at, get("/gate"));
    let held = server.held();
    assert_eq!(held.says, "/gate");
    drop(wire);
    soon(&held.ended);
    // The others are served.
    let mut wire = Wire::sends(&server.at, get("/gate"));
    server.held().lets.send("open").unwrap();
    assert_eq!(wire.message().body, "open");
}

/// SIGTERM ends the server: it takes no connection, closes those that are idle,
/// and answers the request that is in flight before the program ends.
#[cfg(unix)]
#[test]
fn a_shutdown_answers_what_is_in_flight() {
    let server = Server::new("drain.nomi", "");
    let mut idle = Wire::sends(&server.at, get("/a"));
    idle.message();
    let mut busy = Wire::sends(&server.at, get("/gate"));
    let held = server.held();
    server.program.signal("TERM");
    assert_eq!(idle.rest(), "", "an idle connection is closed");
    let refused = std::iter::repeat_with(|| std::net::TcpStream::connect(&server.at));
    let started = std::time::Instant::now();
    assert!(refused
        .take_while(|_| started.elapsed() < crate::support::BOUND)
        .any(|x| x.is_err()));
    held.lets.send("finished").unwrap();
    let got = busy.message();
    assert_eq!((got.line(), &*got.body), ("HTTP/1.1 200 OK", "finished"));
    assert_eq!(busy.rest(), "");
    let ran = server.program.end();
    assert_eq!(ran.status.code(), Some(128 + 15), "{ran:?}");
    assert_eq!(text(&ran.stderr), "");
}

#[test]
fn a_server_answers_with_a_handler() {
    let want = "200 hello nomi\n201 POST hi\n200 data: one\ndata: two\n\n\
                500 Internal Server Error\n\n404 no /nope\ncookie ann\n200 nobody\n";
    let ran = nomi(
        "run",
        "handlers.nomi",
        include_str!("programs/handlers.nomi"),
    );
    assert_eq!(text(&ran.stdout), want);
    let said = text(&ran.stderr);
    assert!(
        said.contains("todo") || said.contains("not implemented"),
        "{said}"
    );
}

/// No cancel stopped such a handler, so its client hears that it trapped, with
/// `request_timeout` and without, and so does whoever reads standard error.
#[test]
fn a_handler_that_awaits_a_canceled_task_is_a_500_and_the_server_goes_on() {
    let source = include_str!("programs/canceled_await.nomi");
    let ran = Program::run("canceled_await.nomi", source).end();
    let want = "500 Internal Server Error\n\n200 on\n".repeat(2);
    assert_eq!(text(&ran.stdout), want);
    let trap = "nomi: background task trapped: task canceled: \
                the handler of an HTTP request awaited a task that was canceled";
    let said = text(&ran.stderr);
    let traps: Vec<&str> = said.lines().collect();
    assert!(
        traps.len() == 2 && traps.iter().all(|line| line.starts_with(trap)),
        "{said}"
    );
    assert!(ran.status.success());
}

/// The body of an answer that fails does not look whole: over HTTP/1.1 the
/// connection closes before the last chunk, and over HTTP/2 the stream is reset.
#[test]
fn a_body_that_fails_does_not_look_whole() {
    let server = Server::new("fails.nomi", "");
    for path in ["/errs", "/traps"] {
        let all = server.all(&get(path));
        assert!(
            all.contains("\r\nTransfer-Encoding: chunked\r\n")
                && all.ends_with("\r\n\r\n3\r\none\r\n"),
            "{path}: {all}"
        );
    }
    let mut wire = Wire::sends(&server.at, get("/a"));
    assert_eq!(wire.message().body, "GET /a HTTP/1.1");

    let each = |version: &str| {
        format!(
            "{version} /errs: a body that fails\n{version} /errs/at/once: no answer\n\
             {version} /none: \n{version} /stream: a body that fails\n{version} /: begun and whole\n"
        )
    };
    let source = include_str!("programs/failed_bodies.nomi");
    let ran = Program::run("failed_bodies.nomi", source).end();
    let want = ["1.1", "h2c", "h2"].map(each).concat();
    assert_eq!(
        (text(&ran.stdout), text(&ran.stderr)),
        (want, String::new())
    );
}

/// Past `request_timeout` a handler is stopped and its client told, on a server
/// of the program and on one of a test. Writing the answer is not counted.
#[test]
fn a_handler_that_is_late_is_a_503_and_the_server_goes_on() {
    let each = |name: &str| {
        format!(
            "{name} /slow 503 Service Unavailable|\n{name} /fast 200 fast\n\
             {name} /long 200 first |last|\n"
        )
    };
    let want = each("serve") + &each("with_server") + "socket True\n";
    prints(
        "late_handler.nomi",
        include_str!("programs/request_timeout.nomi"),
        &want,
    );
}

#[test]
fn a_file_server_answers_from_the_files_of_a_sandbox() {
    let got = says("files.nomi", include_str!("programs/files.nomi"));
    for line in [
        "200 text/plain; charset=utf-8 - hello",
        "206 text/plain; charset=utf-8 - ell",
        "301 text/html; charset=utf-8 /docs/ <a href=\"/docs/\">Moved Permanently</a>",
        "200 text/html; charset=utf-8 - <p>docs</p>",
        "<a href='./x.png'>x.png</a>",
        "<a href='./y%20z.txt'>y z.txt</a>",
        "404 text/plain; charset=utf-8 - 404 page not found",
    ] {
        assert!(got.contains(line), "{line}\n{got}");
    }
}

/// The octets of a picture are no text, and reach a client as they are.
#[test]
fn a_file_server_answers_with_the_octets_of_a_file() {
    let picture = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xfe\x80";
    let command = command(
        "run",
        "pictures.nomi",
        include_str!("programs/pictures.nomi"),
    );
    let files = command.get_current_dir().unwrap();
    std::fs::write(files.join("a.png"), picture).unwrap();
    let mut program = Program::start(command);
    let mut wire = Wire::open(&program.line());
    for (headers, status, octets) in [
        ("", "200 OK", &picture[..]),
        (
            "Range: bytes=16-18\r\n",
            "206 Partial Content",
            b"\xff\xfe\x80",
        ),
        ("", "200 OK", picture),
    ] {
        wire.send(format!("GET /a.png HTTP/1.1\r\nHost: x\r\n{headers}\r\n"));
        let head = wire.head();
        for line in [
            format!("HTTP/1.1 {status}"),
            format!("Content-Length: {}", octets.len()),
            "Content-Type: image/png".to_owned(),
        ] {
            assert!(head.lines().any(|got| got == line), "{line}\n{head}");
        }
        assert_eq!(wire.octets(octets.len()), octets, "{head}");
    }
}

/// A body one octet over the limit is refused, and no more than that octet is
/// read past it.
#[test]
fn a_form_is_read_up_to_a_limit() {
    let want = "at True\nover Err(the body is larger than 10485760 bytes)\nraised True\n\
                huge Err(the body is larger than 10485760 bytes)\nleft 9514239\n\
                multipart Err(the body is larger than 33554432 bytes)\n";
    prints("forms.nomi", include_str!("programs/forms.nomi"), want);
    let want = "/ 123: 200 123\n/ 1234: 413 the body is larger than 5 bytes\n\n\
                /small 1: 200 1\n/small 12: 413 the body is larger than 3 bytes\n\n";
    prints(
        "max_body.nomi",
        include_str!("programs/max_body.nomi"),
        want,
    );
}

/// What a server, a client and a tracer tell the program, they tell the task
/// that waits for them.
#[test]
fn the_functions_that_a_program_gives_are_called() {
    let want = "served localhost True True True\nresponse tls Some(True)\n\
                traced True True\nrefused Err(True)\n\
                hello seen Ok(Some(hello localhost True))\nshutdown seen True\n\
                upgrade HTTP/1.1 101 Switching Protocols\nover it upgraded ping\n\
                key log True\nwrap wrapped\n";
    let ran = nomi("run", "hooks.nomi", include_str!("programs/hooks.nomi"));
    assert_eq!(text(&ran.stdout), want, "{}", text(&ran.stderr));
}

/// `shutdown` waits for a connection that was taken over too.
#[test]
fn a_shutdown_waits_for_the_handler_of_a_websocket() {
    let want = "the handler returns\nechoed True\n";
    prints(
        "socket_shutdown.nomi",
        include_str!("programs/socket_shutdown.nomi"),
        want,
    );
}

#[test]
fn the_target_of_a_request_is_its_url() {
    let want = "hash host=served.example path=/x query=Some(q=#%zz) fragment=None\n\
                slashes host=served.example path=//elsewhere.example/x query=None fragment=None\n\
                connect host=tunnel.example:443 path= query=None fragment=None\n";
    prints("targets.nomi", include_str!("programs/targets.nomi"), want);
}

#[test]
fn a_proxy_forwards_a_request_and_streams_the_answer() {
    let backend = Peer::answers(|wire, request| {
        let (line, of) = (request.line().to_owned(), |name| {
            request.values(name).join(",")
        });
        let (from, host) = (of("x-forwarded-for"), of("x-forwarded-host"));
        let body = format!("{line} for={from} host={host} kept={}", of("keep-alive"));
        wire.answer("200 OK", "Connection: close\r\n", &body);
        let _ = wire.stream().shutdown(std::net::Shutdown::Both);
    });
    let program =
        include_str!("programs/proxy.nomi").replace("BACKEND", &format!("http://{}", backend.at));
    let got = says("proxy.nomi", &program);
    let start = "https GET /base/items?x=1 HTTP/1.1 for=127.0.0.1 host=127.0.0.1:";
    assert!(got.starts_with(start), "{got}");
    assert!(
        got.contains(" kept= None\ncert Some([localhost])\n"),
        "{got}"
    );

    // The second line is sent once the first has come through the proxy.
    let (told, first) = channel();
    let (told, first) = (Mutex::new(told), Mutex::new(first));
    let backend = Peer::answers(move |wire, _| {
        wire.send(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: 8\r\n\r\none\n",
        );
        soon(&first.lock().unwrap());
        wire.send("two\n");
    });
    let unblock = Peer::answers(move |wire, _| {
        told.lock().unwrap().send(()).unwrap();
        wire.answer("200 OK", "", "");
    });
    let program = include_str!("programs/proxy_streams.nomi")
        .replace("BACKEND", &format!("http://{}", backend.at))
        .replace("UNBLOCK", &format!("http://{}", unblock.at));
    let want = "first Ok(Some(one))\nsecond Ok(Some(two))\nlogged True\n\
                broken Ok(502 Bad Gateway)\nh2c Ok(v2)\nh2 Ok(v2)\nafter close Ok(v2)\n\
                h1 Ok(v1)\n";
    prints("proxy_streams.nomi", &program, want);
}
