//! `std::http`'s client: the octets of its requests, what it makes of answers,
//! and its connections. The expected answers are those of Go's `net/http`.

use std::sync::mpsc::channel;
use std::sync::Mutex;

use nomi_crypto::compress::{encode, Encoding, Format};

use crate::support::{prints, soon, Message, Peer};

/// The value of a field of a request's target.
fn query(request: &Message, name: &str) -> String {
    let target = request.line().split(' ').nth(1).unwrap().to_owned();
    let fields = target.split_once('?').map_or("", |x| x.1);
    let mut found = fields.split('&').filter_map(|x| x.split_once('='));
    found
        .find(|x| x.0 == name)
        .map_or(String::new(), |x| x.1.into())
}

fn path(request: &Message) -> String {
    let target = request.line().split(' ').nth(1).unwrap();
    target.split('?').next().unwrap().to_owned()
}

/// A server with the paths that the ported programs ask for.
fn server() -> Peer {
    Peer::answers(|wire, request| {
        let moved = |to: &str| format!("Location: {to}\r\n");
        let method = request.line().split(' ').next().unwrap().to_owned();
        match &*path(&request) {
            "/hello" => {
                let agent = request.values("user-agent").concat();
                let headers = format!("X-Seen-Agent: {agent}\r\nX-Many: a\r\nX-Many: b\r\n");
                wire.answer(
                    "200 OK",
                    &headers,
                    &format!("hello {}", query(&request, "name")),
                );
            }
            "/echo" => {
                let kind = request.values("content-type").concat();
                wire.answer("200 OK", "", &format!("{method} {kind} {}", request.body));
            }
            "/missing" => wire.answer("404 Not Found", "", "nope\n"),
            "/moved" => wire.answer("302 Found", &moved("/hello?name=moved"), "moved"),
            "/loop" => wire.answer("302 Found", &moved("/loop"), "again"),
            "/post-moved" => wire.answer("303 See Other", &moved("/echo"), ""),
            "/post-kept" => wire.answer("307 Temporary Redirect", &moved("/echo"), ""),
            // No answer comes, and the client goes away.
            "/slow" => drop(wire.rest()),
            "/big" => wire.answer("200 OK", "", &"x".repeat(100)),
            other => panic!("{other}"),
        }
    })
}

fn base(program: &str, peer: &Peer) -> String {
    program.replace("BASE", &format!("http://{}", peer.at))
}

#[test]
fn a_request_is_these_octets() {
    let (told, seen) = channel();
    let told = Mutex::new(told);
    let peer = Peer::answers(move |wire, request| {
        let _ = told.lock().unwrap().send(request);
        wire.answer("200 OK", "", "");
    });
    let program = r#"import
    std::http.{self, Body, Client, Headers, Method, Request}
    std::io.Reader
    std::url.Url
end

fn main()
    base = must Url.parse("BASE")
    _ = http.get(base)
    url = must Url.resolve_text(base, "/a b?c=d#e")
    headers = Headers[("x-b", "2"), ("X-A", "1"), ("X-b", "3")]
    _ = http.fetch(Request{method: Method.Put, url:, headers:, body: Body.Text("hi")})
    stream = Body.Stream(Reader.from_text("stream"))
    _ = http.fetch(Request{method: Method.Post, url:, body: stream, trailers: Headers[("X-Sum", "1")]})
    _ = http.fetch(Request{method: Method.Post, url:, host: Some("other"), close: True})
    _ = Client.head(http.default_client(), url)
end
"#;
    prints("octets_sent.nomi", &base(program, &peer), "");
    let at = &peer.at;
    let ends = "User-Agent: nomi\r\n";
    for (line, headers, body) in [
        ("GET / HTTP/1.1", format!("Host: {at}\r\n{ends}Accept-Encoding: gzip\r\n"), ""),
        (
            "PUT /a%20b?c=d HTTP/1.1",
            format!(
                "Host: {at}\r\n{ends}Content-Length: 2\r\nContent-Type: text/plain; charset=utf-8\r\n\
                 X-A: 1\r\nX-B: 2\r\nX-B: 3\r\nAccept-Encoding: gzip\r\n"
            ),
            "hi",
        ),
        (
            "POST /a%20b?c=d HTTP/1.1",
            format!(
                "Host: {at}\r\n{ends}Transfer-Encoding: chunked\r\nTrailer: X-Sum\r\n\
                 Accept-Encoding: gzip\r\n"
            ),
            "6\r\nstream\r\n0\r\nX-Sum: 1\r\n\r\n",
        ),
        (
            "POST /a%20b?c=d HTTP/1.1",
            format!(
                "Host: other\r\n{ends}Connection: close\r\nContent-Length: 0\r\nAccept-Encoding: gzip\r\n"
            ),
            "",
        ),
        ("HEAD /a%20b?c=d HTTP/1.1", format!("Host: {at}\r\n{ends}"), ""),
    ] {
        let got = soon(&seen);
        assert_eq!(got.head, format!("{line}\r\n{headers}\r\n"));
        assert_eq!(got.body, body);
    }
}

#[test]
fn a_response_has_its_status_its_headers_and_its_body() {
    let program = base(include_str!("programs/client_requests.nomi"), &server());
    let want = "200 OK\nhello ann\nnomi-test\na,b\nHTTP/1.1\nPOST application/json \"hi\"\n\
                POST application/x-www-form-urlencoded a=1+2\n404 Not Found True\n";
    prints("client_requests.nomi", &program, want);
}

#[test]
fn a_request_fails_as_its_options_say() {
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let closed = format!("http://{}", door.local_addr().unwrap());
    drop(door);
    let program = include_str!("programs/client_errors.nomi").replace("CLOSED", &closed);
    let want = "200 OK hello moved Some(/hello)\n302 Found Some(/hello)\ntoo many 4\n\
                timeout True\ntoo large 10\nconnect\nstreamed Ok(100)\n";
    prints("client_errors.nomi", &base(&program, &server()), want);
}

/// A 303 is followed with a GET that has no body, and a 307 with the same
/// request.
#[test]
fn a_function_of_the_program_decides_on_a_redirect() {
    let peer = server();
    let program = base(include_str!("programs/client_redirects.nomi"), &peer);
    let want = format!(
        "to GET /hello after 1\nhello moved\nto GET /echo after 1\nGET  \n\
         to POST /echo after 1\nPOST text/plain; charset=utf-8 x\n302\n\
         the redirect to http://{}/loop was refused: too deep\n",
        peer.at
    );
    prints("client_redirects.nomi", &program, &want);
}

/// What a client sends to the first server is not for another one.
#[test]
fn a_redirect_to_another_host_takes_no_secret_along() {
    let (told, seen) = channel();
    let told = Mutex::new(told);
    let peer = Peer::answers(move |wire, request| {
        let of = |name| request.values(name).concat();
        let _ = told
            .lock()
            .unwrap()
            .send((of("authorization"), of("cookie"), of("x-a")));
        match query(&request, "to") {
            to if to.is_empty() => wire.answer("200 OK", "", ""),
            to => wire.answer("302 Found", &format!("Location: {to}\r\n"), ""),
        }
    });
    let port = peer.at.rsplit(':').next().unwrap();
    let program = r#"import
    std::http.{self, Headers, Request}
    std::url.Url
end

fn main()
    headers = Headers[("Authorization", "Bearer a"), ("Cookie", "b=c"), ("X-A", "1")]
    _ = must http.fetch(Request{url: must Url.parse("BASE/?to=/here"), headers:})
    _ = must http.fetch(Request{url: must Url.parse("BASE/?to=http://localhost:PORT/"), headers:})
end
"#;
    let program = base(program, &peer).replace("PORT", port);
    prints("secrets.nomi", &program, "");
    let all = ("Bearer a".to_owned(), "b=c".to_owned(), "1".to_owned());
    for want in [
        &all,
        &all,
        &all,
        &(String::new(), String::new(), "1".to_owned()),
    ] {
        assert_eq!(&soon(&seen), want);
    }
}

#[test]
fn a_form_in_parts_is_read_by_another_server() {
    let peer = Peer::answers(|wire, request| {
        let kind = request.values("content-type").concat();
        let boundary = kind
            .strip_prefix("multipart/form-data; boundary=")
            .expect(&kind);
        wire.answer(
            "200 OK",
            "",
            &request.body.replace(boundary, "B").replace("\r\n", "|"),
        );
    });
    let program = base(include_str!("programs/client_form.nomi"), &peer);
    let want = "--B|Content-Disposition: form-data; name=\"name\"||ann|\
                --B|Content-Disposition: form-data; name=\"doc\"; filename=\"a.txt\"|\
                Content-Type: text/plain||hello|--B--|\n";
    prints("client_form.nomi", &program, want);
}

fn zeros(count: usize) -> Vec<u8> {
    let encoding = Encoding {
        format: Format::Gzip,
        level: 9,
        name: "",
        comment: "",
        modified: 0,
        os: 255,
        dictionary: None,
    };
    encode(&encoding, &vec![0; count])
}

/// `max_body` counts what a body decompresses to, so a few octets that become
/// many are refused.
#[test]
fn a_body_is_limited_by_its_size_once_decompressed() {
    let (mega, past) = (zeros(1 << 20), zeros((64 << 20) + 1));
    assert!(past.len() < 100_000, "{}", past.len());
    let peer = Peer::answers(move |wire, request| {
        assert_eq!(request.values("accept-encoding"), ["gzip"]);
        let (body, zipped) = match &*path(&request) {
            "/mega" => (&mega[..], "Content-Encoding: gzip\r\n"),
            "/past" => (&past[..], "Content-Encoding: gzip\r\n"),
            _ => (&[0; 2000][..], ""),
        };
        let length = body.len();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n{zipped}\r\n");
        // A client that has enough closes before it has read it all.
        let _ = std::io::Write::write_all(&mut wire.stream(), &[head.as_bytes(), body].concat());
    });
    let want = "the body is larger than 1000 bytes\nthe body is larger than 1000 bytes\n\
                the body is larger than 67108864 bytes\n200 OK Ok(1048576)\n\
                200 OK Ok(1048576)\n200 OK Ok(67108865)\nstreamed Ok(1048576)\n";
    let program = base(include_str!("programs/client_sizes.nomi"), &peer);
    prints("client_sizes.nomi", &program, want);
}

/// A fetch is timed until its body is read, and a stream until its head is.
#[test]
fn a_timeout_ends_with_the_head_of_a_stream() {
    let peer = Peer::answers(|wire, request| {
        if path(&request) == "/body" {
            wire.send("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nfirst,\r\n");
            std::thread::sleep(std::time::Duration::from_millis(900));
            let _ = std::io::Write::write_all(&mut wire.stream(), b"4\r\nlast\r\n0\r\n\r\n");
        }
        wire.rest();
    });
    let program = base(include_str!("programs/client_times.nomi"), &peer);
    let want = "stream: Ok(first,last)\nno headers: Err(True)\nfetch: Err(True)\n";
    prints("client_times.nomi", &program, want);
}

/// The server answers "/number" with the number of the connection.
#[test]
fn a_connection_is_used_again_once_its_answer_was_read() {
    let peer = Peer::new(|wire, number| loop {
        let request = wire.message();
        let number = number.to_string();
        if request.head.is_empty() {
            return;
        }
        match &*path(&request) {
            "/number" => wire.answer("200 OK", "", &number),
            // More than a client reads past to keep the connection.
            "/long" => wire.send("HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\nx"),
            "/closes" => wire.answer("200 OK", "Connection: close\r\n", &number),
            _ => {
                wire.answer("200 OK", "", &number);
                return wire.stream().shutdown(std::net::Shutdown::Both).unwrap();
            }
        }
    });
    let program = base(include_str!("programs/connections.nomi"), &peer);
    let want = "one 0\nthe same 0\nstreamed 0\nafter it 0\nhalf -\nafter half 1\ncloses 1\n\
                after it 2\nleaves 2\nafter it 3\nafter close_idle 4\nnot kept 5 6\n";
    prints("connections.nomi", &program, want);
    assert_eq!(peer.taken(), 7);
}

/// A connection is closed, and not used again, when the task that waits for its
/// answer is canceled.
#[test]
fn a_request_that_is_canceled_closes_its_connection() {
    let ((asked, was_asked), (closed, was_closed)) = (channel(), channel());
    let (asked, was_asked, closed) = (Mutex::new(asked), Mutex::new(was_asked), Mutex::new(closed));
    let peer = Peer::answers(move |wire, request| {
        let path = path(&request);
        if path.starts_with("/wait-for-") {
            assert_eq!(
                path,
                format!("/wait-for-{}", soon(&was_asked.lock().unwrap()))
            );
            return wire.answer("200 OK", "", "");
        }
        if path == "/half" {
            wire.send("HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf");
        }
        asked.lock().unwrap().send(path[1..].to_owned()).unwrap();
        assert_eq!(wire.rest(), "");
        closed.lock().unwrap().send(path).unwrap();
    });
    let program = base(include_str!("programs/canceled_client.nomi"), &peer);
    let want = "canceled\ncanceled\nlimited True\nlate Err(True)\n";
    prints("canceled_client.nomi", &program, want);
    for want in ["/silent", "/half", "/silent", "/silent"] {
        assert_eq!(soon(&was_closed), want);
    }
}

/// The body waits for a 100, and stays unsent when the server refuses it.
#[test]
fn a_client_that_expects_100_waits_with_its_body() {
    let peer = Peer::new(|wire, _| {
        let head = wire.head();
        assert!(head.contains("\r\nExpect: 100-continue\r\n"), "{head}");
        if head.starts_with("POST /go ") {
            wire.send("HTTP/1.1 100 Continue\r\n\r\n");
            assert_eq!(wire.octets(5), b"hello");
            return wire.answer("200 OK", "Connection: close\r\n", "read");
        }
        wire.answer(
            "417 Expectation Failed",
            "Connection: close\r\n",
            "not read",
        );
        assert_eq!(wire.rest(), "", "the body was sent");
    });
    let want = "go 200 OK read\nno 417 Expectation Failed not read\n";
    prints(
        "expects.nomi",
        &base(include_str!("programs/expects.nomi"), &peer),
        want,
    );
}

#[test]
fn an_answer_that_is_odd_is_read_and_one_that_is_wrong_is_an_error() {
    let peer = Peer::new(|wire, _| {
        let request = wire.message();
        let ok = |rest: &str| format!("HTTP/1.1 200 OK\r\n{rest}");
        let chunked = |rest: &str| ok(&format!("Transfer-Encoding: chunked\r\n{rest}"));
        wire.send(match &path(&request)[1..] {
            "hints" => format!(
                "HTTP/1.1 103 Early Hints\r\nLink: a\r\n\r\nHTTP/1.1 102 Processing\r\n\r\n{}",
                ok("Content-Length: 1\r\n\r\na")
            ),
            "old" => "HTTP/1.0 200 OK\r\n\r\nto the end".into(),
            "chunks" => chunked("\r\n1;x=y\r\na\r\n00A\r\n0123456789\r\n0\r\n\r\n"),
            "trailers" => chunked("Trailer: X-T\r\n\r\n1\r\na\r\n0\r\nX-T: 1\r\n\r\n"),
            "zero" => ok("Content-Length: 0\r\n\r\n"),
            "nocontent" => "HTTP/1.1 204 No Content\r\n\r\n".into(),
            "reason" => "HTTP/1.1 299\r\nContent-Length: 0\r\n\r\n".into(),
            "folded" => ok("X-A: 1\r\n 2\r\nContent-Length: 1\r\n\r\na"),
            "bad-chunk" => chunked("\r\nxyz\r\na\r\n0\r\n\r\n"),
            "cut-chunk" => chunked("\r\n5\r\nab"),
            "lengths" => ok("Content-Length: 1\r\nContent-Length: 2\r\n\r\nab"),
            "negative" => ok("Content-Length: -1\r\n\r\n"),
            "status" => "HTTP/1.1 20 OK\r\n\r\n".into(),
            "junk" => "SSH-2.0-OpenSSH\r\n\r\n".into(),
            "head" => ok(&format!("X-Long: {}\r\n\r\n", "x".repeat(3000))),
            _ => String::new(),
        });
    });
    let program = base(include_str!("programs/framing.nomi"), &peer);
    let want = "hints: 200 OK HTTP/1.1 Ok(a) Headers([])\n\
        old: 200 OK HTTP/1.0 Ok(to the end) Headers([])\n\
        chunks: 200 OK HTTP/1.1 Ok(a0123456789) Headers([])\n\
        trailers: 200 OK HTTP/1.1 Ok(a) Headers([(\"X-T\", \"1\")])\n\
        zero: 200 OK HTTP/1.1 Ok() Headers([])\n\
        nocontent: 204 No Content HTTP/1.1 Ok() Headers([])\n\
        reason: 299 HTTP/1.1 Ok() Headers([])\n\
        folded: 200 OK HTTP/1.1 Ok(a) Headers([])\n\
        bad-chunk: Err Protocol{reason: \"invalid byte in chunk length\"}\n\
        cut-chunk: Err Protocol{reason: \"unexpected EOF\"}\n\
        lengths: Err Protocol{reason: \"net/http: HTTP/1.x transport connection broken: http: message cannot contain multiple Content-Length headers; got [\\\"1\\\" \\\"2\\\"]\"}\n\
        negative: Err Protocol{reason: \"net/http: HTTP/1.x transport connection broken: bad Content-Length \\\"-1\\\"\"}\n\
        status: Err Protocol{reason: \"net/http: HTTP/1.x transport connection broken: malformed HTTP status code \\\"20\\\"\"}\n\
        junk: Err Protocol{reason: \"net/http: HTTP/1.x transport connection broken: malformed HTTP response \\\"SSH-2.0-OpenSSH\\\"\"}\n\
        head: Err Protocol{reason: \"net/http: HTTP/1.x transport connection broken: net/http: server response headers exceeded 2000 bytes; aborted\"}\n\
        empty: Err Protocol{reason: \"EOF\"}\n\
        a stream that is cut Err(<response>: the data ends early)\n";
    prints("framing.nomi", &program, want);
}

/// A stand-in for a proxy and for a WebSocket's server, which refuses each
/// request, and what it was told of the client.
fn refuses() -> (Peer, std::sync::mpsc::Receiver<String>) {
    let (told, seen) = channel();
    let told = Mutex::new(told);
    let peer = Peer::new(move |wire, _| {
        let request = wire.message();
        let method = request.line().split(' ').next().unwrap();
        let _ = told
            .lock()
            .unwrap()
            .send(format!("{method} {}", agent(&request)));
        wire.answer("403 Forbidden", "Connection: close\r\n", "");
    });
    (peer, seen)
}

fn agent(request: &Message) -> String {
    match &request.values("user-agent")[..] {
        [] => "none".into(),
        agents => format!("{:?}", agents.join(",")),
    }
}

/// A request that names no `User-Agent` has that of nomi, wherever it goes, and
/// one that names an empty one has none.
#[test]
fn a_request_names_nomi_or_nothing() {
    let backend = Peer::answers(|wire, request| match &*path(&request) {
        "/moved" => wire.answer("302 Found", "Location: /ua\r\n", ""),
        _ => wire.answer("200 OK", "", &agent(&request)),
    });
    let ((proxy, asked), (socket, shook)) = (refuses(), refuses());
    let program = include_str!("programs/client_agents.nomi")
        .replace("BACKEND", &format!("http://{}", backend.at))
        .replace("PROXY", &proxy.at)
        .replace("WEBSOCKET", &socket.at);
    let want = "default \"nomi\"\nset \"probe/2\"\nempty none\nredirect default \"nomi\"\n\
                redirect empty none\nh2 default v2 Some(nomi)\nh2 empty v2 None\n\
                h2c default v2 Some(nomi)\ndump_outgoing True\ndump False\n\
                proxied none none\nproxied default \"nomi\"\n";
    prints("client_agents.nomi", &program, want);
    assert_eq!(
        [soon(&asked), soon(&asked)],
        ["CONNECT \"nomi\"", "CONNECT none"]
    );
    assert_eq!([soon(&shook), soon(&shook)], ["GET \"nomi\"", "GET none"]);
}

/// A server of a Unix socket, whose file goes with it, and a client whose every
/// request goes there.
#[cfg(unix)]
#[test]
fn a_server_and_a_client_speak_over_a_unix_socket() {
    let dir = crate::support::short_dir("http");
    let program = include_str!("programs/unix_http.nomi").replace("DIR", &dir);
    let want = "address True\nunix host=docker path=/v1.43/info\nno socket True\nfile Ok(False)\n";
    prints("unix_http.nomi", &program, want);
}
