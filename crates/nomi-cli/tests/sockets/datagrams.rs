//! Datagrams, and streams over Unix sockets.

use crate::support::{prints, says, short_dir};

/// An echo of `udp.serve`, a socket that is connected, each option of a socket,
/// and a receive that is stopped.
#[test]
fn datagrams_cross() {
    let got = says("datagrams.nomi", include_str!("programs/datagrams.nomi"));
    for line in [
        "udp echo ping True",
        "dialed connected True",
        "then next",
        "deadline Err(True)",
        "broadcast ok Ok(False) ok Ok(True)",
        "multicast ok Ok(3) ok Ok(False)",
        "ttl ok Ok(9)",
        "buffers ok ok",
        "buffer sizes Ok(True) Ok(True)",
        "after stop after",
        "closed Err(the connection is closed)",
    ] {
        assert!(got.lines().any(|x| x == line), "{line}\n{got}");
    }
    let starts = |with: &str| got.lines().any(|x| x.starts_with(with));
    assert!(
        starts("truncated Err(a datagram ") && got.contains(" is longer than 4 bytes)"),
        "{got}"
    );
    assert!(
        starts("in use Err(") && got.contains(" is already in use)"),
        "{got}"
    );
    // The receive ends with its socket's answer or with the cancel.
    assert!(
        starts("stopped Canceled") || starts("stopped Completed(Unit)"),
        "{got}"
    );
}

/// A connection over a Unix socket, its buffers, and the file that goes with its
/// listener.
#[test]
fn a_unix_stream_crosses() {
    let program = include_str!("programs/unix_stream.nomi");
    let want = "unix buffers ok\nunix buffer sizes Ok(True) Ok(True)\n\
                unix echo ping True True\nunix file Ok(False)\nunix refused True\n";
    let program = program.replace("DIR", &short_dir("stream"));
    prints("unix_stream.nomi", &program, want);
}

/// A socket with no path of its own sends as systemd's notify socket is sent to,
/// and the file of each goes when it closes.
#[cfg(unix)]
#[test]
fn two_unix_sockets_send_datagrams() {
    let dir = short_dir("pair");
    let program = include_str!("programs/unix_datagrams.nomi").replace("DIR", &dir);
    let got = says("unix_datagrams.nomi", &program);
    let lines: Vec<&str> = got.lines().collect();
    assert_eq!(lines[0], format!("unixgram ready {dir}/a.sock"));
    assert!(
        lines[1].starts_with("in use Err(") && lines[1].ends_with(" is already in use)"),
        "{got}"
    );
    let ttl = "ttl Err(set_ttl: a Unix socket has no ttl option)";
    assert_eq!(
        lines[2..],
        ["notify READY=1 True", "wrong family True", ttl]
    );
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
}

#[cfg(windows)]
#[test]
fn a_unix_socket_takes_no_datagrams_on_windows() {
    let why = "Windows has no Unix datagram sockets";
    let program = include_str!("programs/no_unix_datagrams.nomi");
    let program = program.replace("DIR", &short_dir("datagrams"));
    let want = format!("bind Err(bind: {why})\ndial Err(dial: {why})\n");
    prints("no_unix_datagrams.nomi", &program, &want);
}

/// A machine with no route for a group cannot join one, and then this checks the
/// rest.
#[test]
fn a_datagram_to_a_group_comes_back() {
    let got = says("multicast.nomi", include_str!("programs/multicast.nomi"));
    let mut lines: Vec<&str> = got.lines().collect();
    let refused = "not a group invalid address 10.0.0.1: not a multicast address";
    assert_eq!(lines.pop(), Some(refused));
    match lines[0].starts_with("multicast ok Ok(") {
        true => assert_eq!(lines, ["multicast ok Ok(hello group)", "left ok"]),
        false => println!("no route for a group here: {got}"),
    }
}

/// No safe call on Windows lists the network interfaces by their names.
#[cfg(unix)]
#[test]
fn a_group_is_sent_to_on_an_interface_by_its_name() {
    let own = if cfg!(target_os = "macos") {
        "lo0"
    } else {
        "lo"
    };
    let program = include_str!("programs/multicast_interface.nomi").replace("IFACE", own);
    let want = "interface ok ok\nno interface True\n";
    prints("multicast_interface.nomi", &program, want);
}
