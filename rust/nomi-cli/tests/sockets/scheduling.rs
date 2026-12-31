//! Tasks: the order in which a program's scope ends, tasks that compute beside
//! ones that wait, a wait on a socket that is canceled, and many connections
//! that wait at once.

use crate::support::{command, nomi, prints, text, Peer, Program, Wire};

/// The tasks go first, then the actors, the one that started last first, and an
/// actor's own just before it. What fails is reported, and the rest goes on.
#[test]
fn the_programs_scope_ends_its_tasks_and_then_its_actors() {
    let ran = nomi("run", "drain.nomi", include_str!("programs/drain.nomi"));
    let want = "main\ntask Ok(0)\nworker 99\nlate link answers Ok(7)\n\
                late actor answers Err(the actor has stopped)\nlate link\nlink 2\nlink 1\npool 99\n\
                boot's defer\n";
    assert_eq!(text(&ran.stdout), want, "{}", text(&ran.stderr));
    assert!(text(&ran.stderr).contains("a task fails"), "{ran:?}");
    assert_eq!(ran.status.code(), Some(0));
}

/// The tasks have five seconds after main, and the actors five more between them.
#[test]
fn work_that_does_not_end_is_canceled() {
    let want = "main\nthe task is canceled\nlate\nstuck is canceled\n";
    prints(
        "drain_stuck.nomi",
        include_str!("programs/drain_stuck.nomi"),
        want,
    );
}

/// More tasks compute, and never wait, than a machine has processors.
#[test]
fn a_server_answers_beside_tasks_that_compute() {
    let mut program = Program::run("busy.nomi", include_str!("programs/busy.nomi"));
    let at = program.line();
    for _ in 0..20 {
        let mut wire = Wire::sends(&at, "GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        assert_eq!(wire.message().body, "answered");
    }
}

#[test]
fn a_task_that_waits_on_a_socket_is_canceled_there() {
    let silent = Peer::new(|wire, _| {
        // The connection closes with the program.
        let mut octets = [0];
        let _ = std::io::Read::read(&mut wire.stream(), &mut octets);
        std::thread::park_timeout(crate::support::BOUND);
    });
    let program = include_str!("programs/parked.nomi").replace("SILENT", &silent.at);
    let want = "accept: cleaned up\naccept: True\nread: cleaned up\nread: True\n\
                Ok(Some(line))\nwrite: cleaned up\nwrite: True\n";
    prints("parked.nomi", &program, want);
}

/// Each connection sends half a request and waits, and then all of them are
/// answered, the last one first.
#[test]
fn many_connections_that_wait_are_each_answered() {
    let mut program = Program::start(command(
        "run",
        "many.nomi",
        include_str!("programs/busy.nomi")
            .replace("1..64", "1..2")
            .as_str(),
    ));
    let at = program.line();
    let half = "GET / HTTP/1.1\r\nHost: x\r\n";
    let mut wires: Vec<Wire> = (0..500).map(|_| Wire::sends(&at, half)).collect();
    for round in 0..2 {
        for wire in wires.iter_mut().rev() {
            wire.send(if round == 0 {
                "\r\n".into()
            } else {
                format!("{half}\r\n")
            });
            assert_eq!(wire.message().body, "answered");
        }
    }
    assert_eq!(wires.len(), 500);
}

/// A wait that begins as another ends is no deadlock, however often it happens.
#[test]
fn values_that_change_hands_at_speed_are_no_deadlock() {
    let want = "199990000\nOk(20000)\n";
    prints("relay.nomi", include_str!("programs/relay.nomi"), want);
}

/// Each stream has each signal it asked for. They end when the program is asked
/// to stop, one that begins then has none, and a job on an interval of an hour
/// does not hold the program up.
#[cfg(unix)]
#[test]
fn a_signal_reaches_each_stream_of_it() {
    let mut program = Program::run(
        "signal_streams.nomi",
        include_str!("programs/signal_streams.nomi"),
    );
    let mut lines = vec![program.line(), program.line(), program.line()];
    lines.sort();
    assert_eq!(lines, ["job", "none None", "ready"]);
    program.signal("USR1");
    assert_eq!(program.line(), "first Some(User1)");
    assert_eq!(program.line(), "second Some(User1)");
    program.signal("WINCH");
    assert_eq!(program.line(), "first Some(WindowChange)");
    program.signal("HUP");
    assert_eq!(program.line(), "first Some(Hangup)");
    program.signal("USR2");
    assert_eq!(program.line(), "first Some(User2)");
    program.signal("TERM");
    let ran = program.end();
    let said = text(&ran.stdout);
    let mut lines: Vec<&str> = said.lines().collect();
    lines.sort();
    assert_eq!(lines, ["first None", "job is over", "late None"], "{ran:?}");
    assert_eq!(ran.status.code(), Some(128 + 15));
}

/// The report names each task and what it waits for. A wait that has a time is
/// over at it.
#[test]
fn waits_that_nothing_can_end_are_a_deadlock() {
    let ran = nomi("run", "stuck.nomi", include_str!("programs/stuck.nomi"));
    assert_eq!(text(&ran.stdout), "Err(TimedOut)\n");
    assert_eq!(ran.status.code(), Some(1));
    let said = text(&ran.stderr);
    let mut lines = said.lines();
    assert_eq!(
        lines.next(),
        Some("line 39: every task is waiting, so none can run again:")
    );
    assert_eq!(lines.next(), Some("  main waits for a stream's next value"));
    for wait in [
        "waits for a once value another task is computing at ",
        "waits for an actor to answer a call",
        "waits for a message to its actor",
        "waits for room in a stream's buffer",
        "waits for a stream's next value",
    ] {
        assert!(
            lines.clone().any(|line| line.contains(wait)),
            "{wait}: {said}"
        );
    }
}

/// A capture holds what its tasks print and read, until its call returns. A
/// `once` whose task is canceled is computed again, and reads the application
/// that boot made.
#[test]
fn a_capture_and_a_once_hold_in_the_tasks_that_run_in_them() {
    let want = "inner\n    > i\nOk(Some(\"i\"))\nouter\n    > o\nOk(Some(\"o\"))\n\
                late\n[]\nslow begins\nCanceled\nslow begins\n7 7\nreplaced booted\n";
    prints("within.nomi", include_str!("programs/within.nomi"), want);
}
