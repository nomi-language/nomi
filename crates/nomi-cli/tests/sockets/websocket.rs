//! WebSockets: the frames that either end writes, what it makes of those that
//! come (RFC 6455, and RFC 7692 for the compressed ones), and the handshake.

use std::sync::mpsc::channel;
use std::sync::Mutex;

use nomi_crypto::base64;
use sha1::{Digest, Sha1};

use crate::support::{prints, soon, text, Peer, Program, Wire};

const SERVER: &str = include_str!("programs/frames.nomi");

const FINAL: u8 = 0x80;
const COMPRESSED: u8 = 0x40;
const CONTINUATION: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// The example of RFC 6455, section 1.3.
const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// "Hello" compressed, in the examples of RFC 7692, section 7.2.3.
const HELLO: [u8; 7] = [0xf2, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00];
const STORED: [u8; 11] = [0, 5, 0, 0xfa, 0xff, b'H', b'e', b'l', b'l', b'o', 0];

const OFFER: &str = "Sec-WebSocket-Extensions: permessage-deflate; client_max_window_bits\r\n";
const DEFLATE: &str = "permessage-deflate; server_no_context_takeover; client_no_context_takeover";

#[derive(Debug, PartialEq)]
struct Frame {
    /// Its first octet: whether it is the last, and its kind.
    first: u8,
    masked: bool,
    payload: Vec<u8>,
}

impl Frame {
    /// The code of a close frame.
    fn code(&self) -> u16 {
        match self.payload[..] {
            [a, b, ..] => u16::from_be_bytes([a, b]),
            _ => 1005,
        }
    }
}

fn frame(first: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let bit = if mask.is_some() { 0x80 } else { 0 };
    let mut octets = vec![first];
    match payload.len() {
        length @ 0..=125 => octets.push(bit | length as u8),
        length @ 126..=0xffff => {
            octets.push(bit | 126);
            octets.extend((length as u16).to_be_bytes());
        }
        length => {
            octets.push(bit | 127);
            octets.extend((length as u64).to_be_bytes());
        }
    }
    let mask = mask.inspect(|mask| octets.extend(mask)).unwrap_or_default();
    octets.extend(payload.iter().zip(mask.iter().cycle()).map(|(a, b)| a ^ b));
    octets
}

impl Wire {
    fn frame(&mut self) -> Frame {
        let head = self.octets(2);
        let masked = head[1] & 0x80 != 0;
        let length = match head[1] & 0x7f {
            126 => u16::from_be_bytes(self.octets(2).try_into().unwrap()).into(),
            127 => u64::from_be_bytes(self.octets(8).try_into().unwrap()),
            length => length.into(),
        };
        let mask = if masked { self.octets(4) } else { vec![0; 4] };
        let payload = self.octets(length as usize);
        let payload = payload.iter().zip(mask.iter().cycle());
        Frame {
            first: head[0],
            masked,
            payload: payload.map(|(a, b)| a ^ b).collect(),
        }
    }

    /// Sends a frame as a client does, whose frames are masked.
    fn sends_frame(&mut self, first: u8, payload: &[u8]) {
        self.send(frame(first, payload, Some([0x37, 0xfa, 0x21, 0x3d])));
    }

    /// The code of the close frame that comes after any others, and that nothing
    /// comes after it.
    fn closes(&mut self) -> u16 {
        loop {
            let got = self.frame();
            if got.first == FINAL | CLOSE {
                assert_eq!(self.rest(), "", "nothing comes after a close frame");
                return got.code();
            }
        }
    }
}

/// A connection to a path of the server whose handshake is done, and the head of
/// the server's answer.
fn shakes(at: &str, path: &str, headers: &str) -> (Wire, String) {
    let mut wire = Wire::sends(
        at,
        format!(
            "GET {path} HTTP/1.1\r\nHost: {at}\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {KEY}\r\n{headers}\r\n"
        ),
    );
    let head = wire.head();
    (wire, head)
}

fn server(name: &str) -> (Program, String) {
    let mut program = Program::run(name, SERVER);
    let at = program.line();
    (program, at)
}

#[test]
fn a_server_takes_a_handshake_or_says_what_is_wrong() {
    let (mut program, at) = server("handshakes.nomi");
    let (mut wire, head) = shakes(&at, "/chat", "Sec-WebSocket-Protocol: v0, v1, v2\r\n");
    assert!(
        head.starts_with("HTTP/1.1 101 Switching Protocols\r\n"),
        "{head}"
    );
    for line in [
        "Upgrade: websocket".to_owned(),
        "Connection: Upgrade".to_owned(),
        format!("Sec-Websocket-Accept: {ACCEPT}"),
        // The one that the server would rather have.
        "Sec-Websocket-Protocol: v2".to_owned(),
        "X-A: 1".to_owned(),
    ] {
        let line = format!("\r\n{line}\r\n").to_lowercase();
        assert!(head.to_lowercase().contains(&line), "{line} in {head}");
    }
    assert!(!head.contains("Extensions"), "{head}");
    wire.sends_frame(FINAL | CLOSE, &1000_u16.to_be_bytes());
    assert_eq!(wire.closes(), 1000);
    assert_eq!(program.line(), "ended ok");

    let host = format!("Host: {at}\r\n");
    let asks = format!("{host}Upgrade: websocket\r\nConnection: Upgrade\r\n");
    let key = format!("Sec-WebSocket-Key: {KEY}\r\n");
    let version = "Sec-WebSocket-Version: 13\r\n";
    for (request, status, header) in [
        (
            format!("GET / HTTP/1.1\r\n{host}{version}{key}"),
            426,
            "Upgrade: websocket",
        ),
        (
            format!("GET / HTTP/1.1\r\n{asks}Sec-WebSocket-Version: 8\r\n{key}"),
            426,
            "Sec-Websocket-Version: 13",
        ),
        (
            format!("GET / HTTP/1.1\r\n{asks}{version}Sec-WebSocket-Key: c2hvcnQ=\r\n"),
            400,
            "",
        ),
        (format!("GET / HTTP/1.1\r\n{asks}{version}"), 400, ""),
        (format!("POST / HTTP/1.1\r\n{asks}{version}{key}"), 405, ""),
        (
            format!("GET / HTTP/1.1\r\n{asks}{version}{key}Origin: http://elsewhere\r\n"),
            403,
            "",
        ),
    ] {
        let head = Wire::sends(&at, format!("{request}\r\n")).head();
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "{request}\n{head}"
        );
        assert!(
            head.to_lowercase().contains(&header.to_lowercase()),
            "{request}\n{head}"
        );
    }
}

/// Cases in the way of Autobahn's: the frames of a client, the messages that come
/// back, the code that the server closes with (0 when it does not), and what its
/// program is told.
#[test]
fn a_server_echoes_what_is_right_and_closes_on_what_is_not() {
    let (mut program, at) = server("cases.nomi");
    let last = |kind: u8| FINAL | kind;
    let text = |text: &str| (last(TEXT), text.as_bytes().to_vec());
    let code = |code: u16| (last(CLOSE), code.to_be_bytes().to_vec());
    let stars = |count: usize| "*".repeat(count);
    let (long, longer, longest) = (stars(125), stars(126), stars(65536));
    let broke = 1002;
    type Case<'a> = (&'a str, Vec<(u8, Vec<u8>)>, Vec<&'a str>, u16);
    let cases: Vec<Case> = vec![
        ("an empty text", vec![text("")], vec![""], 0),
        ("125", vec![text(&long)], vec![&long], 0),
        ("126", vec![text(&longer)], vec![&longer], 0),
        ("65536", vec![text(&longest)], vec![&longest], 0),
        (
            "a ping over 125",
            vec![(last(PING), vec![1; 126])],
            vec![],
            broke,
        ),
        (
            "rsv1",
            vec![(last(TEXT) | 0x40, b"x".into())],
            vec![],
            broke,
        ),
        (
            "rsv2 after a message",
            vec![text("ok"), (last(TEXT) | 0x20, b"x".into())],
            vec!["ok"],
            broke,
        ),
        ("kind 3", vec![(last(3), vec![])], vec![], broke),
        ("kind 11", vec![(last(11), vec![])], vec![], broke),
        (
            "a ping in two",
            vec![(PING, b"a".into()), (last(CONTINUATION), b"b".into())],
            vec![],
            broke,
        ),
        (
            "three fragments",
            vec![
                (TEXT, b"a".into()),
                (CONTINUATION, b"b".into()),
                (last(CONTINUATION), b"c".into()),
            ],
            vec!["abc"],
            0,
        ),
        (
            "a character in two",
            vec![(TEXT, vec![0xe2]), (last(CONTINUATION), vec![0x82, 0xac])],
            vec!["\u{20ac}"],
            0,
        ),
        (
            "a continuation of nothing",
            vec![(last(CONTINUATION), b"x".into())],
            vec![],
            broke,
        ),
        (
            "a text within a text",
            vec![(TEXT, b"a".into()), text("b")],
            vec![],
            broke,
        ),
        (
            "no UTF-8",
            vec![(last(TEXT), b"\xce\xba\xed\xa0\x80ed".into())],
            vec![],
            1007,
        ),
        (
            "no UTF-8 in two",
            vec![(TEXT, vec![0xce]), (last(CONTINUATION), b"x".into())],
            vec![],
            1007,
        ),
        ("1000", vec![code(1000)], vec![], 1000),
        ("no code", vec![(last(CLOSE), vec![])], vec![], 1005),
        ("half a code", vec![(last(CLOSE), vec![3])], vec![], broke),
        (
            "a reason that is no UTF-8",
            vec![(last(CLOSE), vec![3, 0xe8, 0xff])],
            vec![],
            1007,
        ),
        ("999", vec![code(999)], vec![], broke),
        ("1004", vec![code(1004)], vec![], broke),
        ("1005", vec![code(1005)], vec![], broke),
        ("2999", vec![code(2999)], vec![], broke),
        (
            "4000",
            vec![(last(CLOSE), b"\x0f\xa0ok".into())],
            vec![],
            4000,
        ),
        ("11 of 10", vec![text(&stars(11))], vec![], 1009),
        (
            "12 of 10 in two",
            vec![
                (TEXT, b"123456".into()),
                (last(CONTINUATION), b"789012".into()),
            ],
            vec![],
            1009,
        ),
        ("10 of 10", vec![text("0123456789")], vec!["0123456789"], 0),
    ];
    assert_eq!(cases.len(), 28);
    for (name, frames, messages, closes) in cases {
        let path = if name.contains(" of 10") {
            "/small"
        } else {
            "/"
        };
        let (mut wire, _) = shakes(&at, path, "");
        for (first, payload) in &frames {
            wire.sends_frame(*first, payload);
        }
        for want in messages {
            let want = Frame {
                first: last(TEXT),
                masked: false,
                payload: want.into(),
            };
            assert!(wire.frame() == want, "{name}");
        }
        if closes == 0 {
            wire.sends_frame(last(CLOSE), &1001_u16.to_be_bytes());
        }
        let code = if closes == 0 { 1001 } else { closes };
        assert_eq!(wire.closes(), code, "{name}");
        let said = program.line();
        match code {
            1000 | 1001 | 1005 => assert_eq!(said, "ended ok", "{name}"),
            code => assert!(
                said.starts_with(&format!("ended websocket closed with {code}")),
                "{name}: {said}"
            ),
        }
    }
}

/// A server's frame that is not masked is right, and a client's is not (RFC
/// 6455, section 5.1).
#[test]
fn a_frame_of_a_client_that_is_not_masked_ends_the_connection() {
    let (mut program, at) = server("unmasked.nomi");
    let (mut wire, _) = shakes(&at, "/", "");
    wire.send(frame(FINAL | TEXT, b"x", None));
    assert_eq!(wire.closes(), 1002);
    assert!(program
        .line()
        .starts_with("ended websocket closed with 1002"));
}

#[test]
fn a_ping_is_answered_within_a_message() {
    let (mut program, at) = server("pings.nomi");
    let (mut wire, _) = shakes(&at, "/", "");
    wire.sends_frame(TEXT, b"frag");
    wire.sends_frame(FINAL | PING, b"are you there");
    let pong = wire.frame();
    assert_eq!(
        (pong.first, &*pong.payload),
        (FINAL | PONG, &b"are you there"[..])
    );
    wire.sends_frame(CONTINUATION, b"ment");
    wire.sends_frame(FINAL | PONG, b"unasked");
    wire.sends_frame(FINAL | CONTINUATION, b"ed");
    assert_eq!(wire.frame().payload, b"fragmented");
    // The peer goes away with no close frame.
    wire.finish();
    assert!(program
        .line()
        .starts_with("ended websocket closed with 1006"));

    // The server pings every 10 ms, and the answers keep the connection past its
    // idle time of 500 ms.
    let (mut wire, _) = shakes(&at, "/pings", "");
    for _ in 0..100 {
        let ping = wire.frame();
        assert_eq!(ping.first, FINAL | PING);
        wire.sends_frame(FINAL | PONG, &ping.payload);
    }
    drop(wire);
    assert!(program
        .line()
        .starts_with("ended websocket closed with 1006"));
    let (mut wire, _) = shakes(&at, "/idle", "");
    assert_eq!(wire.closes(), 1001);
    assert_eq!(program.line(), "ended websocket idle timeout");
}

/// A close of the server's waits for the client's, and a message that was on its
/// way does not hold it up.
#[test]
fn a_close_waits_for_that_of_the_other_end() {
    let (mut program, at) = server("leaves.nomi");
    let (mut wire, _) = shakes(&at, "/leaves", "");
    let close = wire.frame();
    assert_eq!(
        (close.first, close.code(), &close.payload[2..]),
        (FINAL | CLOSE, 4000, &b"done"[..])
    );
    wire.sends_frame(FINAL | TEXT, b"on its way");
    wire.sends_frame(FINAL | CLOSE, &4000_u16.to_be_bytes());
    assert_eq!(wire.rest(), "");
    assert_eq!(program.line(), "closed ok");

    // The task that receives takes the client's.
    let (mut wire, _) = shakes(&at, "/two", "");
    assert_eq!(wire.frame().first, FINAL | PING);
    assert_eq!(wire.frame().code(), 1001);
    wire.sends_frame(FINAL | CLOSE, &1001_u16.to_be_bytes());
    assert_eq!(wire.rest(), "");
    assert_eq!(program.line(), "closed ok, received Ok(None)");
}

#[test]
fn tasks_that_send_at_once_send_whole_frames() {
    let (_program, at) = server("burst.nomi");
    let (mut wire, _) = shakes(&at, "/burst", "");
    let mut next = [0; 8];
    for _ in 0..400 {
        let got = wire.frame();
        assert_eq!(got.first, FINAL | TEXT);
        let got = text(&got.payload);
        let parts: Vec<&str> = got.split('-').collect();
        let [sender, n]: [usize; 2] = [0, 1].map(|at| parts[at].parse().unwrap());
        assert_eq!(parts[2], "x".repeat(200 + n * 37));
        // Those of one task keep their order.
        assert_eq!(n, next[sender]);
        next[sender] += 1;
    }
    assert_eq!(next, [50; 8]);
}

#[test]
fn a_server_agrees_to_compress_or_does_not() {
    let (_program, at) = server("offers.nomi");
    let takes = |path: &str, offer: &str| {
        let header = format!("Sec-WebSocket-Extensions: {offer}\r\n");
        let (_, head) = shakes(&at, path, &header);
        let found = head.lines().find_map(|line| line.split_once("xtensions: "));
        found.map(|x| x.1.to_owned())
    };
    for (offer, agrees) in [
        ("permessage-deflate; client_max_window_bits", true),
        (DEFLATE, true),
        (
            "permessage-deflate; server_max_window_bits=10, permessage-deflate",
            true,
        ),
        ("permessage-deflate; server_max_window_bits=10", false),
        (
            "permessage-deflate; server_max_window_bits=15; client_max_window_bits=12",
            true,
        ),
        ("permessage-deflate; mystery", false),
        (
            "permessage-deflate; server_no_context_takeover; server_no_context_takeover",
            false,
        ),
        ("x-webkit-deflate-frame", false),
    ] {
        let want = agrees.then(|| DEFLATE.to_owned());
        assert_eq!(takes("/packed", offer), want, "{offer}");
        assert_eq!(takes("/", offer), None, "{offer}");
    }
}

#[test]
fn a_compressed_message_is_read_and_answered() {
    let (mut program, at) = server("packed.nomi");
    let (mut wire, _) = shakes(&at, "/packed", OFFER);
    let first = FINAL | COMPRESSED | TEXT;
    // Whole, in two frames, and not compressed within.
    wire.sends_frame(first, &HELLO);
    wire.sends_frame(COMPRESSED | TEXT, &HELLO[..3]);
    wire.sends_frame(FINAL | CONTINUATION, &HELLO[3..]);
    wire.sends_frame(first, &STORED);
    for _ in 0..3 {
        // It is as long compressed, so it comes as it is.
        let got = wire.frame();
        assert_eq!((got.first, &*got.payload), (FINAL | TEXT, &b"Hello"[..]));
    }
    // One that is shorter compressed comes back so.
    let long = "all work and no play ".repeat(500);
    wire.sends_frame(FINAL | TEXT, long.as_bytes());
    let got = wire.frame();
    assert_eq!(got.first, first);
    assert!(got.payload.len() < 200, "{}", got.payload.len());
    wire.sends_frame(first, &got.payload);
    assert_eq!(wire.frame().payload, got.payload);

    // The bit is an error where it means nothing.
    for (path, frames) in [
        ("/", vec![(first, &HELLO[..])]),
        (
            "/packed",
            vec![
                (COMPRESSED | TEXT, &HELLO[..3]),
                (FINAL | COMPRESSED, &HELLO[3..]),
            ],
        ),
        ("/packed", vec![(FINAL | COMPRESSED | PING, &[][..])]),
    ] {
        let (mut wire, _) = shakes(&at, path, OFFER);
        for (first, payload) in frames {
            wire.sends_frame(first, payload);
        }
        assert_eq!(wire.closes(), 1002);
        assert!(program
            .line()
            .starts_with("ended websocket closed with 1002"));
    }
}

/// 64 MiB of zeros in about 64 KiB, for a server that takes 1 MiB.
#[test]
fn a_message_that_becomes_too_long_is_refused() {
    let (mut program, at) = server("bomb.nomi");
    let (mut wire, _) = shakes(&at, "/packed-mega", OFFER);
    let bomb = deflated(&vec![0; 64 << 20]);
    assert!(bomb.len() < 1 << 20);
    wire.sends_frame(FINAL | COMPRESSED | BINARY, &bomb);
    assert_eq!(wire.closes(), 1009);
    let want = "ended websocket closed with 1009: a message over 1048576 bytes once decompressed";
    assert_eq!(program.line(), want);
}

/// The octets of a compressed message, without the four that end it.
fn deflated(data: &[u8]) -> Vec<u8> {
    use nomi_crypto::compress::{Encoder, Encoding, Format};
    let mut encoder = Encoder::new(&Encoding {
        format: Format::Deflate,
        level: 9,
        name: "",
        comment: "",
        modified: 0,
        os: 255,
        dictionary: None,
    });
    let mut octets = encoder.write(data);
    octets.extend(encoder.flush());
    assert!(octets.ends_with(&[0, 0, 0xff, 0xff]));
    octets.truncate(octets.len() - 4);
    octets
}

fn accept(head: &str) -> String {
    let key = head
        .lines()
        .find_map(|line| line.strip_prefix("Sec-Websocket-Key: "));
    let key = key.unwrap_or_else(|| panic!("no key in {head}"));
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let octets = base64::decode(alphabet, key.as_bytes()).unwrap();
    assert_eq!(octets.len(), 16, "{key}");
    let sum = Sha1::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"));
    base64::encode(alphabet, &sum, true)
}

#[test]
fn a_client_shakes_hands_and_masks_its_frames() {
    assert_eq!(accept(&format!("Sec-Websocket-Key: {KEY}")), ACCEPT);
    let (told, seen) = channel();
    let told = Mutex::new(told);
    let peer = Peer::new(move |wire, _| {
        let head = wire.head();
        let _ = told.lock().unwrap().send(head.clone());
        let path = head.split(' ').nth(1).unwrap();
        let switches = |more: &str| {
            let accept = accept(&head);
            format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n{more}\r\n"
            )
        };
        match path {
            "/greets?x=1" => {
                // A frame comes with the answer to the handshake.
                let mut octets = switches("Sec-WebSocket-Protocol: chat\r\n").into_bytes();
                octets.extend(frame(FINAL | TEXT, b"welcome", None));
                octets.extend(frame(FINAL | PING, b"p", None));
                octets.extend(frame(FINAL | CLOSE, &1001_u16.to_be_bytes(), None));
                wire.send(octets);
                let frames = [wire.frame(), wire.frame(), wire.frame()];
                let got = frames
                    .each_ref()
                    .map(|f| (f.first, f.masked, text(&f.payload)));
                assert_eq!(got[0], (FINAL | TEXT, true, "masked".into()));
                assert_eq!(got[1], (FINAL | PONG, true, "p".into()));
                assert_eq!(
                    (got[2].0, got[2].1, frames[2].code()),
                    (FINAL | CLOSE, true, 1001)
                );
                assert_eq!(wire.rest(), "");
            }
            "/packs" => {
                assert!(
                    head.contains("\r\nSec-Websocket-Extensions: permessage-deflate; "),
                    "{head}"
                );
                wire.send(switches(&format!(
                    "Sec-WebSocket-Extensions: {DEFLATE}\r\n"
                )));
                let got = wire.frame();
                assert_eq!((got.first, got.masked), (FINAL | COMPRESSED | TEXT, true));
                assert!(got.payload.len() < 100);
                wire.send(frame(FINAL | COMPRESSED | TEXT, &HELLO, None));
                let close = wire.frame();
                assert_eq!((close.first, close.code()), (FINAL | CLOSE, 1000));
                wire.send(frame(FINAL | CLOSE, &close.payload, None));
                assert_eq!(wire.rest(), "");
            }
            "/forbidden" => wire.answer("403 Forbidden", "", "go away"),
            "/accept" => wire.send(switches("").replace("Accept: ", "Accept: x")),
            "/protocol" => wire.send(switches("Sec-WebSocket-Protocol: other\r\n")),
            "/extension" => wire.send(switches(&format!(
                "Sec-WebSocket-Extensions: {DEFLATE}\r\n"
            ))),
            "/no-upgrade" => wire.send(switches("").replace("Upgrade: websocket\r\n", "")),
            _ => {}
        }
    });
    let program = include_str!("programs/frames_client.nomi").replace("HOST", &peer.at);
    let want = format!(
        "protocol Some(chat)\n\
        first Ok(Some(Text(\"welcome\")))\n\
        sent ok\n\
        ended Ok(None)\n\
        again Ok(None)\n\
        late websocket closed with 1006: the connection is closed\n\
        closed ok\n\
        packed ok\n\
        came Ok(Some(Text(\"Hello\")))\n\
        not a code websocket: websocket: close code 1005 cannot be sent\n\
        too long websocket: websocket: a ping payload over 125 bytes\n\
        closed ok\n\
        forbidden: Err(websocket handshake refused (403 Forbidden): 403 Forbidden: go away)\n\
        accept: Err(websocket handshake refused (101 Switching Protocols): the response's Sec-WebSocket-Accept does not match the key)\n\
        protocol: Err(websocket handshake refused (101 Switching Protocols): the server chose a subprotocol that was not offered: other)\n\
        extension: Err(websocket handshake refused (101 Switching Protocols): the server chose an extension that was not offered: permessage-deflate; server_no_context_takeover; client_no_context_takeover)\n\
        no-upgrade: Err(websocket handshake refused (101 Switching Protocols): the response does not upgrade to websocket)\n\
        drops: Err(websocket: websocket {}: unexpected EOF)\n",
        peer.at
    );
    prints("frames_client.nomi", &program, &want);
    let head = soon(&seen);
    for line in [
        "GET /greets?x=1 HTTP/1.1".to_owned(),
        format!("Host: {}", peer.at),
        "Authorization: Bearer t".to_owned(),
        "Upgrade: websocket".to_owned(),
        "Connection: Upgrade".to_owned(),
        "Sec-Websocket-Version: 13".to_owned(),
        "Sec-Websocket-Protocol: v2, chat".to_owned(),
    ] {
        assert!(head.lines().any(|x| x == line), "{line} in {head}");
    }
    assert!(!head.contains("not this"), "{head}");
}

/// Over TLS and through middleware, with pings and two tasks that send at once.
#[test]
fn a_websocket_goes_through_tls_and_middleware() {
    let want = "protocol Some(chat)\nechoed twice True True\nafter close True\n\
                send after close True\nplain to a TLS server True\n";
    prints(
        "websocket.nomi",
        include_str!("programs/websocket.nomi"),
        want,
    );
}
