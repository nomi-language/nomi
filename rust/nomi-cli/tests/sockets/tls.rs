//! TLS: a server and a client end to end, and peers that break it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use nomi_crypto::base64;

use crate::support::{prints, says, text, Peer, Program, Wire, OWN};

/// The certificate of `own.pem` as its octets.
fn certificate() -> Vec<u8> {
    let start = OWN.split_once("-----BEGIN CERTIFICATE-----").unwrap().1;
    let lines = start.split_once("-----END").unwrap().0;
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    base64::decode(alphabet, lines.replace(['\r', '\n'], "").as_bytes()).unwrap()
}

/// HTTPS, TCP and TLS over TCP, an upgrade to TLS, and the options of a socket.
#[test]
fn a_server_and_a_client_speak_over_tls() {
    let got = says("tls.nomi", include_str!("programs/tls.nomi"));
    for line in [
        "subject CN=localhost [localhost]",
        "https 200 secure /hi HTTP/2",
        "default roots True",
        "tcp echo ping",
        "addresses True True",
        "upgraded echo starttls 1",
        "bad pem True",
        "accept deadline Err(True)",
        "tuned False",
        "tls echo pong",
        "state TLS 1.3 Some(echo/1) True 1",
        "hostname True False",
        "refused True",
        "plain state False TLS 1.2",
    ] {
        assert!(got.lines().any(|x| x == line), "{line}\n{got}");
    }
    assert!(
        got.contains("refused Err(connection refused by 127.0.0.1:"),
        "{got}"
    );
}

/// Both ends compute the same, over TLS 1.3 and 1.2. An export with no context is
/// that with an empty one in 1.3 (RFC 8446), and another in 1.2.
#[test]
fn the_two_ends_compute_the_same_channel_bindings() {
    let got = says(
        "bindings.nomi",
        include_str!("programs/channel_bindings.nomi"),
    );
    let lines: Vec<Vec<&str>> = got.lines().map(|line| line.split('|').collect()).collect();
    let sum: Vec<String> = nomi_crypto::sha256(&certificate())
        .iter()
        .map(|octet| format!("{octet:02x}"))
        .collect();
    for (at, version) in [(0, "TLS 1.3"), (2, "TLS 1.2")] {
        let [server, client] = [&lines[at], &lines[at + 1]];
        assert_eq!(
            (server[..2].to_vec(), client[..2].to_vec()),
            (vec![version, "server"], vec![version, "client"])
        );
        assert_eq!(server[2..], client[2..], "{version}");
        assert_eq!(server[2], sum.concat(), "{version}");
        assert_eq!((server[4].len(), server[5].len()), (32, 32), "{version}");
        assert_eq!(server[4] == server[5], at == 0, "{version}");
    }
    assert_eq!(lines[0][3].len(), 64);
    let refused = "error: tls-exporter needs TLS 1.3, and the connection is TLS 1.2";
    assert_eq!(lines[2][3], refused);
    let plain = ["plain error: the connection is not TLS"];
    assert_eq!(lines[4..], [plain, plain]);
}

/// The end that reads a record which was changed says so to the other, whose
/// next read is told of it.
#[test]
fn a_record_that_was_changed_fails_at_both_ends() {
    let to = Arc::new(OnceLock::<String>::new());
    let changes = Arc::new(AtomicBool::new(false));
    let (there, changed) = (to.clone(), changes.clone());
    let middle = Peer::new(move |near, _| {
        let near = near.stream();
        let far = TcpStream::connect(there.wait()).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| passes(&far, near, None));
            passes(near, &far, Some(&changed));
        });
    });
    let gate = Peer::new(move |wire, _| {
        changes.store(true, Ordering::SeqCst);
        wire.send("go\n");
    });
    let program = include_str!("programs/tls_changed.nomi")
        .replace("MIDDLE", &middle.at)
        .replace("GATE", &gate.at);
    let mut program = Program::run("tls_changed.nomi", &program);
    to.set(program.line()).unwrap();
    let ran = program.end();
    let want = "Ok(Some(one))\n\
                Err(<connection>: corrupt data: a TLS record is not valid: bad record MAC)\n\
                Err(<connection>: reset by the other end)\n";
    assert_eq!(text(&ran.stdout), want, "{}", text(&ran.stderr));
}

/// Passes on what comes from one end to the other until it is over, with the last
/// octet of each read changed once `changes` says so.
fn passes(mut from: &TcpStream, mut to: &TcpStream, changes: Option<&AtomicBool>) {
    let mut octets = [0; 4096];
    while let Ok(count @ 1..) = from.read(&mut octets) {
        if changes.is_some_and(|changes| changes.load(Ordering::SeqCst)) {
            octets[count - 1] ^= 0xff;
        }
        if to.write_all(&octets[..count]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(std::net::Shutdown::Write);
}

#[test]
fn a_peer_that_does_not_shake_hands_is_an_error() {
    let plain = Peer::new(|wire, _| {
        wire.answer("400 Bad Request", "", "what");
        wire.rest();
    });
    // It has read the whole hello, so the close is no reset.
    let closes = Peer::new(|wire, _| {
        let head = wire.octets(5);
        wire.octets(u16::from_be_bytes([head[3], head[4]]).into());
    });
    let silent = Peer::new(|wire, _| drop(wire.rest()));
    let program = include_str!("programs/tls_peers.nomi")
        .replace("PLAIN", &plain.at)
        .replace("CLOSES", &closes.at)
        .replace("SILENT", &silent.at);
    let want = format!(
        "plain Err(the peer does not speak TLS: first record does not look like a TLS handshake)\n\
        closes Err(dial {}: EOF)\n\
        silent Err(timed out during the request)\n\
        https Err(http: server gave HTTP response to HTTPS client)\n",
        closes.at
    );
    prints("tls_peers.nomi", &program, &want);
}

#[test]
fn a_server_tells_a_client_that_speaks_no_tls() {
    let mut program = Program::run("tls_server.nomi", include_str!("programs/tls_server.nomi"));
    let at = program.line();
    let all = Wire::sends(&at, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").rest();
    assert_eq!(
        all,
        "HTTP/1.0 400 Bad Request\r\n\r\nClient sent an HTTP request to an HTTPS server.\n"
    );
    let said = program.line();
    assert!(
        said.contains("client sent an HTTP request to an HTTPS server"),
        "{said}"
    );
    // One that sends no whole hello is let go in the time a head has.
    let mut wire = Wire::sends(&at, [0x16, 3, 1, 2]);
    assert_eq!(wire.rest(), "");
    let said = program.line();
    assert!(said.contains("TLS handshake error"), "{said}");
}

/// Both requests go through one tunnel, and the proxy sees only their octets.
#[test]
fn a_client_speaks_tls_through_the_tunnel_of_a_proxy() {
    let proxy = Peer::new(|wire, _| {
        let head = wire.head();
        let to = head
            .strip_prefix("CONNECT ")
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert!(
            head.contains("\r\nProxy-Authorization: Basic YW5uOnB3\r\n"),
            "{head}"
        );
        let far = TcpStream::connect(to).unwrap();
        wire.send("HTTP/1.1 200 Connection established\r\n\r\n");
        let near = wire.stream();
        std::thread::scope(|scope| {
            scope.spawn(|| passes(&far, near, None));
            passes(near, &far, None);
        });
    });
    let program = include_str!("programs/tunnel.nomi").replace("PROXY", &proxy.at);
    prints("tunnel.nomi", &program, "HTTP/2.0 /a\nHTTP/2.0 /b\n");
    assert_eq!(proxy.taken(), 1);
}
