//! A server on a socket that its process was started with, as a service manager
//! starts one. What a program is told of such sockets is held where they are
//! read (`nomi-host/src/sockets/inherited.rs`).

#![cfg(unix)]

use std::net::TcpListener;
use std::os::fd::OwnedFd;
use std::process::{Command, Stdio};

use crate::support::{command, text, Program, Wire};

#[test]
fn a_server_serves_on_the_listener_it_was_started_with() {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = door.local_addr().unwrap().to_string();
    let run = command(
        "run",
        "inherited.nomi",
        include_str!("programs/inherited.nomi"),
    );
    // A shell puts the socket where it belongs and becomes the command, whose
    // number it has.
    let script = r#"exec 3<&0 0</dev/null; LISTEN_PID=$$ exec "$0" "$@""#;
    let mut shell = Command::new("/bin/sh");
    shell
        .args(["-c", script])
        .arg(run.get_program())
        .args(run.get_args());
    shell.envs(
        run.get_envs()
            .filter_map(|(name, value)| Some((name, value?))),
    );
    shell.envs([("LISTEN_FDS", "1"), ("LISTEN_FDNAMES", "web")]);
    shell.current_dir(run.get_current_dir().unwrap());
    shell.stdin(Stdio::from(OwnedFd::from(door)));
    let program = Program::start(shell);

    let mut wire = Wire::sends(&at, "GET /hello HTTP/1.1\r\nHost: x\r\n\r\n");
    assert_eq!(wire.message().body, "inherited /hello");
    // A stop ends it as it ends a server of its own socket.
    program.signal("TERM");
    let ran = program.end();
    assert_eq!(ran.status.code(), Some(128 + 15), "{ran:?}");
    assert_eq!(text(&ran.stdout) + &text(&ran.stderr), "");
    assert_eq!(wire.rest(), "");
}
