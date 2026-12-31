use super::*;
use crate::ask::Wants;
use crate::testing::{shown, Caller};

/// The certificate of a test server, and its key.
pub(crate) fn made(cx: &mut Caller) -> [String; 2] {
    let made = cx.call("http/host.test_certificate", &[]);
    let texts: Vec<&str> = argument(std::slice::from_ref(&made), 0).unwrap();
    [texts[0].to_owned(), texts[1].to_owned()]
}

/// Those two as a `Certificate`.
pub(crate) fn own(cx: &mut Caller, [text, key]: [&str; 2]) -> Value {
    cx.must(
        "http/host.certificate_from_pem",
        &[text.answer(), key.answer()],
    )
}

/// The arguments of `tls_config` for a client that trusts these roots, or for
/// a server of TLS 1.2 or later.
pub(crate) fn asks(is_server: bool, roots: &str, name: &str) -> Vec<Value> {
    let nothing = || Vec::<&str>::new().answer();
    let none = || Vec::<i64>::new().answer();
    vec![
        is_server.answer(),
        1_i64.answer(),
        roots.answer(),
        nothing(),
        name.answer(),
        false.answer(),
        nothing(),
        12_i64.answer(),
        13_i64.answer(),
        none(),
        false.answer(),
        nothing(),
        false.answer(),
        true.answer(),
        0_i64.answer(),
        0_i64.answer(),
        0_i64.answer(),
        Value::Unit,
        false.answer(),
        Value::Unit,
        false.answer(),
        Value::Unit,
        false.answer(),
    ]
}

/// Goes on with two calls by turns until both are over, and gives what they
/// ask of a function this answer.
fn both(cx: &mut Caller, replies: [Reply; 2], told: &str) -> [Value; 2] {
    let mut replies = replies.map(Some);
    let mut values = [Value::Unit, Value::Unit];
    // A test that never ends is one that fails.
    for turn in 0..20_000 {
        let at = turn % 2;
        match replies[at].take() {
            None if replies[1 - at].is_none() => return values,
            None => {}
            Some(Reply::Value(value)) => values[at] = value,
            Some(Reply::Ask(ask)) => {
                let answer = match ask.wants() {
                    Wants::Call(..) => told.answer(),
                    _ => Value::Unit,
                };
                replies[at] = Some(ask.answer(cx, &answer).unwrap());
            }
        }
    }
    panic!("the two go on and on")
}

/// The two sides of a handshake over a pipe with these configurations.
fn meets(cx: &mut Caller, client: &[Value], server: &[Value], told: &str) -> [Value; 2] {
    let [text, key] = made(cx);
    let own = own(cx, [&text, &key]);
    let client = cx.must("http/host.tls_config", client);
    let server = cx.must("http/host.tls_config", server);
    let server = cx.call("http/host.tls_with_certificate", &[server, own]);
    shakes(cx, [client, server], told)
}

fn shakes(cx: &mut Caller, [client, server]: [Value; 2], told: &str) -> [Value; 2] {
    let ends = cx.call("http/host.pipe", &[]);
    let ends: Vec<&Value> = argument(std::slice::from_ref(&ends), 0).unwrap();
    let replies = [
        cx.begin("http/host.tls_client", &[ends[0].clone(), client]),
        cx.begin("http/host.tls_server", &[ends[1].clone(), server]),
    ];
    both(cx, replies, told)
}

/// A client and a server that trust each other.
fn trusting(cx: &mut Caller) -> [Value; 2] {
    let [text, key] = made(cx);
    let own = own(cx, [&text, &key]);
    let client = cx.must("http/host.tls_config", &asks(false, &text, "localhost"));
    let server = cx.must("http/host.tls_config", &asks(true, &text, ""));
    let server = cx.call("http/host.tls_with_certificate", &[server, own]);
    let ends = shakes(cx, [client, server], "");
    ends.map(|end| match crate::io_error::answered(&end) {
        Ok(Ok(end)) => end.clone(),
        _ => panic!("{}", shown(&end)),
    })
}

#[test]
fn a_handshake_gives_both_ends_one_secret_and_carries_octets() {
    let mut cx = Caller::default();
    let ends = trusting(&mut cx);
    let [ours, theirs] = [0, 1].map(|at| {
        let one = std::slice::from_ref(&ends[at]);
        let state = shown(&cx.call("http/host.tls_state_parts", one));
        assert!(state.contains("[\"13\", \"true\", \"false\""), "{state}");
        let asks = [ends[at].clone(), "EXPERIMENTAL-x".answer()];
        let context = [Bytes::from(&b"c"[..]).answer(), true.answer()];
        let asks = [&asks[..], &context[..], &[32_i64.answer()][..]].concat();
        shown(&cx.must("http/host.tls_export_keying_material", &asks))
    });
    assert_eq!(ours, theirs);
    let [from, to] = &ends;
    let writer = cx.call("http/host.conn_writer", std::slice::from_ref(from));
    let reader = cx.call("http/host.conn_reader", std::slice::from_ref(to));
    // It is more than one record holds.
    let long = "0123456789".repeat(5000);
    let line = format!("{long}\n");
    let replies = [
        cx.begin("io.Writer.write_text", &[writer, line.answer()]),
        cx.begin("io.Reader.read_line", &[reader]),
    ];
    let [wrote, read] = both(&mut cx, replies, "");
    assert_eq!(shown(&wrote), "Ok(<Unit>)");
    assert!(shown(&read) == shown(&Tried::<_, ()>(Ok(Some(long))).answer()));
}

#[test]
fn the_end_of_one_side_is_the_end_the_other_reads() {
    let mut cx = Caller::default();
    let [from, to] = trusting(&mut cx);
    cx.call("http/host.conn_close_write", std::slice::from_ref(&from));
    let reader = cx.call("http/host.conn_reader", std::slice::from_ref(&to));
    let read = cx.call("io.Reader.read_all", &[reader]);
    assert_eq!(shown(&read), "Ok([])");
    // The other way is still open.
    let writer = cx.call("http/host.conn_writer", &[to]);
    let reader = cx.call("http/host.conn_reader", &[from]);
    let replies = [
        cx.begin("io.Writer.write_text", &[writer, "hi\n".answer()]),
        cx.begin("io.Reader.read_line", &[reader]),
    ];
    let [_, line] = both(&mut cx, replies, "");
    assert!(shown(&line).contains("\"hi\""), "{}", shown(&line));
}

#[test]
fn a_server_that_is_not_trusted_or_not_the_one_meant_is_refused() {
    let mut cx = Caller::default();
    let [text, _] = made(&mut cx);
    // Each call makes another certificate, which these roots do not hold.
    let client = asks(false, &text, "localhost");
    let server = asks(true, &text, "");
    let [ours, theirs] = meets(&mut cx, &client, &server, "").map(|end| shown(&end));
    let why = "\"Verification\", \"x509: certificate signed by unknown authority";
    assert!(ours.contains(why), "{ours}");
    let alert = "Err([\"Handshake\", \"remote error: tls: bad certificate\"])";
    assert_eq!(theirs, alert);

    let [text, key] = made(&mut cx);
    let own = own(&mut cx, [&text, &key]);
    let client = asks(false, &text, "example.com");
    let client = cx.must("http/host.tls_config", &client);
    let server = cx.must("http/host.tls_config", &server);
    let server = cx.call("http/host.tls_with_certificate", &[server, own]);
    let [ours, theirs] = shakes(&mut cx, [client, server], "").map(|end| shown(&end));
    assert!(ours.contains("certificate is valid for"), "{ours}");
    assert!(ours.contains("not example.com"), "{ours}");
    assert_eq!(theirs, alert);
}

#[test]
fn the_program_has_the_last_word_on_a_connection() {
    let mut cx = Caller::default();
    let mut client = asks(false, "", "");
    client[1] = 0_i64.answer();
    client[5] = true.answer();
    client[20] = true.answer();
    // TLS 1.2 tells the other side.
    client[8] = 12_i64.answer();
    let server = asks(true, &made(&mut cx)[0], "");
    let [ours, theirs] = meets(&mut cx, &client, &server, "not you").map(|end| shown(&end));
    assert_eq!(ours, "Err([\"Handshake\", \"not you\"])");
    assert!(theirs.contains("remote error: tls: bad certificate"));
    let [ours, theirs] = meets(&mut cx, &client, &server, "").map(|end| shown(&end));
    assert!(ours.starts_with("Ok(") && theirs.starts_with("Ok("));
}

#[test]
fn a_peer_that_speaks_no_tls_is_told_apart() {
    let mut cx = Caller::default();
    let config = asks(false, &made(&mut cx)[0], "localhost");
    let config = cx.must("http/host.tls_config", &config);
    let ends = cx.call("http/host.ws_pipe", &[]);
    let ends: Vec<&Value> = argument(std::slice::from_ref(&ends), 0).unwrap();
    let writer = cx.call("http/host.conn_writer", &[ends[1].clone()]);
    cx.must("io.Writer.write_text", &[writer, "hello there".answer()]);
    let got = cx.call("http/host.tls_client", &[ends[0].clone(), config]);
    let why = "Err([\"NotTls\", \"first record does not look like a TLS handshake\"])";
    assert_eq!(shown(&got), why);
}

#[test]
fn a_certificate_or_a_configuration_that_is_wrong_says_why() {
    let mut cx = Caller::default();
    let ([text, key], [_, other]) = (made(&mut cx), made(&mut cx));
    for (text, key, why) in [
        (
            "x",
            &*key,
            "tls: failed to find any PEM data in certificate input",
        ),
        (&text, "x", "tls: failed to find any PEM data in key input"),
        (&text, &other, "tls: private key does not match public key"),
    ] {
        let pair = [text.answer(), key.answer()];
        let got = shown(&cx.call("http/host.certificate_from_pem", &pair));
        assert_eq!(got, format!("Err([\"Certificate\", {why:?}])"));
    }
    let got = shown(&cx.call("http/host.tls_config", &asks(false, "x", "")));
    assert!(
        got.contains("the roots' PEM text holds no certificate"),
        "{got}"
    );
    let mut nameless = asks(false, &text, "");
    let mut wrong = |config: &[Value], why: &str| {
        let config = cx.must("http/host.tls_config", config);
        let ends = cx.call("http/host.pipe", &[]);
        let ends: Vec<&Value> = argument(std::slice::from_ref(&ends), 0).unwrap();
        let got = cx.call("http/host.tls_client", &[ends[0].clone(), config]);
        assert_eq!(shown(&got), format!("Err([\"Handshake\", {why:?}])"));
    };
    let why = "tls: either ServerName or InsecureSkipVerify must be specified in the tls.Config";
    wrong(&nameless, why);
    nameless[4] = "x".answer();
    nameless[7] = 13_i64.answer();
    nameless[8] = 12_i64.answer();
    let why = "tls: no supported versions satisfy MinVersion and MaxVersion";
    wrong(&nameless, why);
}
