//! Datagrams, and streams over Unix sockets.

#[cfg(unix)]
use crate::support::{says, short_dir};

/// An echo of `udp.serve`, a socket that is connected, each option of a socket,
/// a receive that is stopped, and the file of a Unix socket.
#[cfg(unix)]
#[test]
fn datagrams_and_a_unix_stream_cross() {
    let program = include_str!("programs/datagrams.nomi");
    let got = says(
        "datagrams.nomi",
        &program.replace("DIR", &short_dir("datagrams")),
    );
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
        "unix buffers ok set_ttl: a Unix socket has no ttl option",
        "unix buffer sizes Ok(True) Ok(True)",
        "unix echo ping True True",
        "unix file Ok(False)",
        "unix refused True",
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
    assert_eq!(lines[2..], ["notify READY=1 True", "wrong family True"]);
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 0);
}

/// A machine with no route for a group cannot join one, and then this checks the
/// rest.
#[cfg(unix)]
#[test]
fn a_datagram_to_a_group_comes_back() {
    let own = if cfg!(target_os = "macos") {
        "lo0"
    } else {
        "lo"
    };
    let program = include_str!("programs/multicast.nomi").replace("IFACE", own);
    let got = says("multicast.nomi", &program);
    let mut lines: Vec<&str> = got.lines().collect();
    if lines[0].starts_with("no group:") || !lines[0].starts_with("multicast ok Ok(") {
        println!("no route for a group here: {got}");
    } else {
        assert_eq!(lines[..2], ["multicast ok Ok(hello group)", "left ok"]);
    }
    lines.retain(|line| {
        !line.starts_with("multicast")
            && !line.starts_with("left")
            && !line.starts_with("no group:")
    });
    let group = "not a group invalid address 10.0.0.1: not a multicast address";
    assert_eq!(lines, [group, "interface ok ok", "no interface True"]);
}
