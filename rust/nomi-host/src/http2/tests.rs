//! The client and the server of `http/host` with each other, over loopback.

use nomi_rt::{Bytes, Handle, Value};

use crate::streams::Reader;
use crate::testing::{is_shut, shown, Caller};
use crate::tls::tests::{asks, made, own};
use crate::value::Answer;
use crate::{argument, server};

/// HTTP/1, HTTP/2 over TLS, and HTTP/2 without.
type Speaks = Option<[bool; 3]>;

const BARE: Speaks = Some([false, false, true]);
const ALL: Speaks = Some([true, true, true]);

fn words(words: &[&str]) -> Value {
    words.to_vec().answer()
}

fn one(value: &Value) -> &[Value] {
    std::slice::from_ref(value)
}

/// What a server is told of its limits: the octets and the headers of a head.
fn listens(cx: &mut Caller, speaks: Speaks, limits: [i64; 2], tls: Option<Value>) -> Value {
    let mut args = vec![
        "127.0.0.1:0".answer(),
        None::<()>.answer(),
        vec![0_i64; 4].answer(),
        limits.to_vec().answer(),
        vec![true, true, true].answer(),
        speaks.unwrap_or_default().to_vec().answer(),
        speaks.is_some().answer(),
        Vec::<i64>::new().answer(),
        Vec::<bool>::new().answer(),
    ];
    for _ in 0..4 {
        args.extend([Value::Unit, false.answer()]);
    }
    args.extend(tls);
    cx.must("http/host.listen", &args)
}

fn address(cx: &mut Caller, server: &Value) -> String {
    let at = cx.call("http/host.address", one(server));
    at.as_str().unwrap().to_string()
}

/// A client with this much room for the head of a response, or the default.
fn client(cx: &mut Caller, speaks: Speaks, head: i64) -> Value {
    let int = |n: i64| n.answer();
    let mut args = vec![int(20_000_000_000), int(10), int(1), "".answer()];
    args.extend(["".answer(), int(0), true.answer(), true.answer()]);
    args.extend([100, 2, 0, 0, 0, 1_000_000_000, head, 0, 0].map(int));
    args.push(true.answer());
    args.push(speaks.unwrap_or_default().to_vec().answer());
    args.push(speaks.is_some().answer());
    args.extend([Vec::<i64>::new().answer(), Vec::<bool>::new().answer()]);
    args.extend([words(&[]), Value::Unit, false.answer()]);
    args.extend([Value::Unit, false.answer()]);
    cx.call("http/host.new_client", &args)
}

struct Asking<'a> {
    method: &'a str,
    headers: &'a [&'a str],
    trailers: &'a [&'a str],
    body: &'a [u8],
    /// Whether the body goes as it comes, and the response's is read so.
    streams: bool,
}

const GET: Asking = Asking {
    method: "GET",
    headers: &[],
    trailers: &[],
    body: &[],
    streams: false,
};

fn send(cx: &mut Caller, client: &Value, url: &str, asking: &Asking) -> Value {
    let kind = match (asking.streams, asking.body) {
        (_, []) => 0_i64,
        (false, _) => 1,
        (true, _) => 2,
    };
    let args = [
        client.clone(),
        asking.method.answer(),
        url.answer(),
        words(asking.headers),
        kind.answer(),
        Bytes::from(asking.body).answer(),
        Some(Reader::held("", asking.body)).answer(),
        (-1_i64).answer(),
        "".answer(),
        false.answer(),
        words(asking.trailers),
        asking.streams.answer(),
        (-1_i64).answer(),
        None::<()>.answer(),
    ];
    cx.call("http/host.send", &args)
}

fn sent(cx: &mut Caller, client: &Value, url: &str, asking: &Asking) -> Value {
    let sent = send(cx, client, url, asking);
    match crate::io_error::answered(&sent) {
        Ok(Ok(exchange)) => exchange.clone(),
        _ => panic!("{}", shown(&sent)),
    }
}

/// The request that is next, which a test knows there is.
fn next(cx: &mut Caller, server: &Value) -> Value {
    let next = cx.call("http/host.next", one(server));
    let request: Option<&Value> = argument(one(&next), 0).unwrap();
    request.expect("a request").clone()
}

/// Answers a request, and gives what `respond` said.
fn respond(cx: &mut Caller, request: &Value, status: i64, headers: &[&str], body: &[u8]) -> String {
    respond_with(cx, request, status, headers, &[], body, false)
}

fn respond_with(
    cx: &mut Caller,
    request: &Value,
    status: i64,
    headers: &[&str],
    trailers: &[&str],
    body: &[u8],
    streams: bool,
) -> String {
    let args = [
        request.clone(),
        status.answer(),
        words(headers),
        words(trailers),
        if streams { 2_i64 } else { 1 }.answer(),
        Bytes::from(body).answer(),
        Reader::held("", body).answer(),
        (-1_i64).answer(),
        0_i64.answer(),
        false.answer(),
    ];
    let said = cx.call("http/host.respond", &args);
    cx.call("http/host.finish", &[request.clone(), None::<()>.answer()]);
    shown(&said)
}

/// What a request is, by these functions.
fn facts(cx: &mut Caller, of: &Value, names: &[&str]) -> Vec<String> {
    let name = |name: &&str| shown(&cx.call(&format!("http/host.{name}"), one(of)));
    names.iter().map(name).collect()
}

fn read_all(cx: &mut Caller, from: &str, of: &Value) -> Vec<u8> {
    let reader = cx.call(from, one(of));
    let read = cx.must("io.Reader.read_all", &[reader]);
    argument::<&[u8]>(one(&read), 0).unwrap().to_vec()
}

/// Looks at the server until `is_so`.
fn until(cx: &mut Caller, server: &Value, mut is_so: impl FnMut(&mut Caller) -> bool) {
    for _ in 0..50_000 {
        server::look_once(cx, server);
        if is_so(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_micros(100));
    }
    panic!("it never comes to that")
}

#[test]
fn a_request_and_its_response_cross_with_headers_and_trailers() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/a?b=c", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let asking = Asking {
            method: "POST",
            headers: &[
                "X-A",
                "1",
                "X-A",
                "2",
                "Cookie",
                "a=1; b=2",
                "Connection",
                "close",
            ],
            trailers: &["X-After", "yes"],
            body: b"hello",
            streams: true,
        };
        let exchange = sent(&mut cx, &client, &url, &asking);
        let names = ["status", "protocol", "content_length", "body_bytes"];
        assert_eq!(
            facts(&mut cx, &exchange, &names[..3]),
            ["201", "[2, 0]", "6"]
        );
        assert_eq!(
            read_all(&mut cx, "http/host.body_reader", &exchange),
            b"thanks"
        );
        let names = ["trailers", "transfer_encoding", "closes?"];
        let got = facts(&mut cx, &exchange, &names);
        assert_eq!(got, ["[\"X-Sum\", \"6\"]", "[]", "false"]);
        shown(&cx.call("http/host.headers", one(&exchange)))
    });
    let request = next(&mut cx, &server);
    let names = [
        "in_method",
        "in_target",
        "in_protocol",
        "in_headers",
        "in_content_length",
        "in_close?",
    ];
    let got = facts(&mut cx, &request, &names);
    let headers = "[\"Accept-Encoding\", \"gzip\", \"Cookie\", \"a=1; b=2\", \
                   \"User-Agent\", \"nomi\", \"X-A\", \"1\", \"X-A\", \"2\"]";
    let want = ["\"POST\"", "\"/a?b=c\"", "[2, 0]", headers, "-1", "false"];
    assert_eq!(got, want);
    assert_eq!(facts(&mut cx, &request, &["in_trailers"]), ["[]"]);
    assert_eq!(read_all(&mut cx, "http/host.in_body", &request), b"hello");
    let after = facts(&mut cx, &request, &["in_trailers"]);
    assert_eq!(after, ["[\"X-After\", \"yes\"]"]);
    let (given, after) = (["X-B", "1", "Connection", "keep-alive"], ["X-Sum", "6"]);
    let said = respond_with(&mut cx, &request, 201, &given, &after, b"thanks", true);
    assert_eq!(said, "Ok(<Unit>)");
    let headers = {
        until(&mut cx, &server, |_| there.is_finished());
        there.join().unwrap()
    };
    assert!(headers.contains("\"X-B\", \"1\""), "{headers}");
    assert!(headers.contains("\"Content-Type\", \"text/plain; charset=utf-8\""));
    assert!(headers.contains("\"Date\", "), "{headers}");
    assert!(!headers.contains("Connection"), "{headers}");
    assert!(!headers.contains("Trailer"), "{headers}");
}

#[test]
fn requests_share_a_connection_and_go_on_at_once() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, ALL, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        sent(&mut cx, &client, &url, &GET);
        // The second is answered while the first is still read.
        let asking = Asking {
            streams: true,
            ..GET
        };
        let one = sent(&mut cx, &client, &url, &asking);
        let two = sent(&mut cx, &client, &url, &GET);
        assert_eq!(facts(&mut cx, &two, &["body_bytes"]), ["[50]"]);
        assert_eq!(read_all(&mut cx, "http/host.body_reader", &one), b"1");
    });
    let mut peers = Vec::new();
    let first = next(&mut cx, &server);
    peers.push(facts(&mut cx, &first, &["in_remote"]));
    respond(&mut cx, &first, 200, &[], b"");
    let one = next(&mut cx, &server);
    peers.push(facts(&mut cx, &one, &["in_remote"]));
    let writer = {
        let args = [
            one.clone(),
            200_i64.answer(),
            words(&[]),
            words(&[]),
            0_i64.answer(),
            false.answer(),
        ];
        cx.call("http/host.produce", &args)
    };
    cx.must("io.Writer.write_text", &[writer.clone(), "1".answer()]);
    cx.must("io.Writer.flush", &[writer]);
    let two = next(&mut cx, &server);
    peers.push(facts(&mut cx, &two, &["in_remote"]));
    respond(&mut cx, &two, 200, &[], b"2");
    cx.call("http/host.finish", &[one, Some(words(&[])).answer()]);
    until(&mut cx, &server, |_| there.is_finished());
    there.join().unwrap();
    assert!(peers.iter().all(|peer| *peer == peers[0]), "{peers:?}");
}

#[test]
fn a_body_longer_than_any_window_crosses_both_ways() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let long: Vec<u8> = (0..9_000_000_u32).map(|n| (n % 251) as u8).collect();
    let body = long.clone();
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let asking = Asking {
            method: "PUT",
            headers: &["Accept-Encoding", "identity"],
            body: &body,
            ..GET
        };
        let exchange = sent(&mut cx, &client, &url, &asking);
        read_all(&mut cx, "http/host.body_reader", &exchange) == body
    });
    let request = next(&mut cx, &server);
    let length = facts(&mut cx, &request, &["in_content_length"]);
    assert_eq!(length, ["9000000"]);
    let read = read_all(&mut cx, "http/host.in_body", &request);
    assert!(read == long);
    assert_eq!(respond(&mut cx, &request, 200, &[], &read), "Ok(<Unit>)");
    until(&mut cx, &server, |_| there.is_finished());
    assert!(there.join().unwrap());
}

#[test]
fn the_two_ends_agree_on_the_version_over_tls() {
    let mut cx = Caller::default();
    let [text, key] = made(&mut cx);
    let certificate = own(&mut cx, [&text, &key]);
    let config = cx.must("http/host.tls_config", &asks(true, &text, ""));
    let config = cx.call("http/host.tls_with_certificate", &[config, certificate]);
    for (serves, speaks, version) in [
        (None, None, "[2, 0]"),
        (Some([true, false, false]), None, "[1, 1]"),
        (None, Some([true, false, false]), "[1, 1]"),
        (
            Some([false, true, false]),
            Some([false, true, false]),
            "[2, 0]",
        ),
    ] {
        let server = listens(&mut cx, serves, [0, 0], Some(config.clone()));
        let at = address(&mut cx, &server);
        let port = at.rsplit(':').next().unwrap();
        let url = format!("https://localhost:{port}/");
        let roots = text.clone();
        let there = std::thread::spawn(move || {
            let mut cx = Caller::default();
            let trusts = cx.must("http/host.tls_config", &asks(false, &roots, ""));
            let client = client(&mut cx, speaks, 0);
            let client = cx.call("http/host.with_tls", &[client, trusts]);
            let exchange = sent(&mut cx, &client, &url, &GET);
            facts(&mut cx, &exchange, &["protocol", "body_bytes"])
        });
        let request = next(&mut cx, &server);
        assert_eq!(facts(&mut cx, &request, &["in_protocol"]), [version]);
        assert_eq!(respond(&mut cx, &request, 200, &[], b"a"), "Ok(<Unit>)");
        until(&mut cx, &server, |_| there.is_finished());
        assert_eq!(there.join().unwrap(), [version, "[97]"]);
    }
}

#[test]
fn a_response_that_is_given_up_stops_the_call_for_it() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let asking = Asking {
            streams: true,
            ..GET
        };
        let exchange = sent(&mut cx, &client, &url, &asking);
        cx.call("http/host.close_body", one(&exchange));
        // Its connection goes on.
        let exchange = sent(&mut cx, &client, &url, &GET);
        facts(&mut cx, &exchange, &["status"])
    });
    let request = next(&mut cx, &server);
    // Any handle does for a caller that only counts.
    crate::stop_with(&request, Some(Handle::new(Reader::held("", &[])))).unwrap();
    let args = [
        request.clone(),
        200_i64.answer(),
        words(&[]),
        words(&[]),
        0_i64.answer(),
        false.answer(),
    ];
    let writer = cx.call("http/host.produce", &args);
    cx.must("io.Writer.write_text", &[writer.clone(), "1".answer()]);
    cx.must("io.Writer.flush", one(&writer));
    until(&mut cx, &server, |cx| cx.stopped > 0);
    cx.must("io.Writer.write_text", &[writer.clone(), "2".answer()]);
    let wrote = cx.call("io.Writer.flush", &[writer]);
    assert_eq!(shown(&wrote), "Err(Closed())");
    cx.call("http/host.finish", &[request, None::<()>.answer()]);
    let second = next(&mut cx, &server);
    respond(&mut cx, &second, 204, &[], b"");
    until(&mut cx, &server, |_| there.is_finished());
    assert_eq!(there.join().unwrap(), ["204"]);
}

#[test]
fn a_head_that_is_too_long_is_refused_by_either_end() {
    let long = "x".repeat(5000);
    let mut cx = Caller::default();
    let many: Vec<String> = (0..40).map(|n| format!("X-{n}")).collect();
    let many: Vec<&str> = many.iter().flat_map(|name| [name.as_str(), "1"]).collect();
    for headers in [&["X-A", &long][..], &many] {
        let server = listens(&mut cx, BARE, [2000, 30], None);
        let url = format!("http://{}/", address(&mut cx, &server));
        let given: Vec<String> = headers.iter().map(|&text| text.to_owned()).collect();
        let there = std::thread::spawn(move || {
            let mut cx = Caller::default();
            let client = client(&mut cx, BARE, 0);
            let given: Vec<&str> = given.iter().map(String::as_str).collect();
            let asking = Asking {
                headers: &given,
                ..GET
            };
            let exchange = sent(&mut cx, &client, &url, &asking);
            facts(&mut cx, &exchange, &["status"])
        });
        until(&mut cx, &server, |_| there.is_finished());
        assert_eq!(there.join().unwrap(), ["431"]);
    }
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 2000);
        shown(&send(&mut cx, &client, &url, &GET))
    });
    let request = next(&mut cx, &server);
    respond(&mut cx, &request, 200, &["X-A", &long], b"");
    until(&mut cx, &server, |_| there.is_finished());
    let why = there.join().unwrap();
    assert!(
        why.starts_with("Err([\"Protocol\", \"stream error"),
        "{why}"
    );
}

#[test]
fn a_body_waits_to_be_asked_for() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let asking = Asking {
            method: "POST",
            headers: &["Expect", "100-continue"],
            body: b"hello",
            ..GET
        };
        let exchange = sent(&mut cx, &client, &url, &asking);
        facts(&mut cx, &exchange, &["status"])
    });
    let request = next(&mut cx, &server);
    let headers = facts(&mut cx, &request, &["in_headers"]);
    assert!(!headers[0].contains("Expect"), "{headers:?}");
    let args = [request.clone(), 101_i64.answer(), words(&[])];
    let upgraded = shown(&cx.call("http/host.upgrade", &args));
    assert_eq!(upgraded, "Err([\"Protocol\", \"feature not supported\"])");
    let began = std::time::Instant::now();
    assert_eq!(read_all(&mut cx, "http/host.in_body", &request), b"hello");
    // Less than the client waits when nobody asks.
    assert!(began.elapsed().as_millis() < 900);
    respond(&mut cx, &request, 200, &[], b"");
    until(&mut cx, &server, |_| there.is_finished());
    assert_eq!(there.join().unwrap(), ["200"]);
}

#[test]
fn an_answer_is_what_its_status_and_its_length_allow() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let url = format!("http://{}/", address(&mut cx, &server));
    let there = std::thread::spawn(move || {
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let names = ["status", "content_length", "body_bytes"];
        let head = Asking {
            method: "HEAD",
            ..GET
        };
        [head, GET, GET].map(|asking| {
            let exchange = sent(&mut cx, &client, &url, &asking);
            facts(&mut cx, &exchange, &names)
        })
    });
    let request = next(&mut cx, &server);
    assert_eq!(respond(&mut cx, &request, 200, &[], b"abc"), "Ok(<Unit>)");
    let request = next(&mut cx, &server);
    let said = respond(&mut cx, &request, 204, &[], b"abc");
    assert!(said.contains("does not allow body"), "{said}");
    let request = next(&mut cx, &server);
    // It says nothing at all.
    cx.call("http/host.finish", &[request, None::<()>.answer()]);
    until(&mut cx, &server, |_| there.is_finished());
    let [head, none, silent] = there.join().unwrap();
    assert_eq!(head, ["200", "3", "[]"]);
    assert_eq!(none, ["204", "0", "[]"]);
    assert_eq!((&*silent[0], &*silent[1]), ("500", "22"));
}

#[test]
fn a_server_that_ends_answers_what_it_has() {
    let mut cx = Caller::default();
    let server = listens(&mut cx, BARE, [0, 0], None);
    let at = address(&mut cx, &server);
    let there = std::thread::spawn(move || {
        let url = format!("http://{at}/");
        let mut cx = Caller::default();
        let client = client(&mut cx, BARE, 0);
        let exchange = sent(&mut cx, &client, &url, &GET);
        let first = facts(&mut cx, &exchange, &["status"]).remove(0);
        assert!(is_shut(&at), "it takes no connection");
        [first, shown(&send(&mut cx, &client, &url, &GET))]
    });
    let request = next(&mut cx, &server);
    let ends = cx.begin(
        "http/host.shutdown",
        &[server.clone(), 10_000_000_000_i64.answer()],
    );
    assert_eq!(respond(&mut cx, &request, 200, &[], b"a"), "Ok(<Unit>)");
    cx.finish(ends);
    let next = cx.call("http/host.next", one(&server));
    assert_eq!(shown(&next), "None()");
    let [first, second] = there.join().unwrap();
    assert_eq!(first, "200");
    assert!(second.starts_with("Err([\"Connect\""), "{second}");
}
