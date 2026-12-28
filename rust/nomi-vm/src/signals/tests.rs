//! Each test sends signals to a process of its own: this test binary again,
//! which runs one of the programs here as `nomi-engine run` does.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{ChildStderr, Command, ExitStatus, Stdio};
use std::time::Duration;

use nomi_image::Temp;
use nomi_rt::Shared;

use crate::concurrency::tests::{say, sleep};
use crate::program::Program;
use crate::run::{run_on, Outcome};
use crate::schedule::Clock;
use crate::testing::{Body, Build};
use crate::world::Host;

/// Names the program that a child process runs.
const CHILD: &str = "NOMI_TEST_SIGNALS_CHILD";

/// Longer than any test waits.
const FOREVER: i64 = 600_000;

/// A program whose boot defers a cleanup, with this task on its scope. The
/// task's or `main`'s first line is `ready`.
fn program(
    cleanup: impl FnOnce(&mut Body<'_>),
    task: impl FnOnce(&mut Body<'_>),
    main: impl FnOnce(&mut Body<'_>, Temp),
) -> Shared<Program> {
    let mut b = Build::new();
    let [app, boot, close, background, start] =
        ["m.App", "boot", "close", "background", "main"].map(|n| b.symbol(n));
    b.func(close, 0, false, cleanup);
    b.func(background, 0, false, task);
    b.func(boot, 1, false, |f| {
        f.defer(1, false, close, &[]);
        let scope = f.field(Temp(1), "scope");
        let app = f.structure(app, &["scope"], &[scope]);
        let ok = f.ok(app);
        f.ret(ok);
    });
    b.boot(boot);
    b.func(start, 0, false, |f| {
        let scope = f.app_field("$scope");
        let task = f.function(background, false, &[]);
        let task = f.intrinsic("Task.spawn", &[scope, task]);
        main(f, task);
        f.unit();
    });
    b.program()
}

fn cleaned(f: &mut Body<'_>) {
    say(f, "cleaned");
    f.unit();
}

/// A queue of the arrivals of SIGHUP, each a list of `Some(1)`.
fn hang_ups(f: &mut Body<'_>) -> Temp {
    let one = f.int(1);
    let value = f.option(Some(one));
    let name = f.text("SIGHUP");
    let [values, names] = [value, name].map(|one| f.list(&[one]));
    f.intrinsic("signals/host.subscribe", &[values, names])
}

fn take(f: &mut Body<'_>, queue: Temp) {
    let taken = f.intrinsic("streams/host.Queue.take", &[queue]);
    f.show(taken);
}

fn named(name: &str) -> Shared<Program> {
    let sleeps = |f: &mut Body<'_>, _: Temp| {
        say(f, "ready");
        sleep(f, FOREVER);
        say(f, "not reached");
    };
    let nothing = |f: &mut Body<'_>| f.unit();
    match name {
        "sleeps" => program(cleaned, nothing, sleeps),
        "cleans up for long" => {
            let cleanup = |f: &mut Body<'_>| {
                say(f, "cleaning");
                sleep(f, FOREVER);
                cleaned(f);
            };
            program(cleanup, nothing, sleeps)
        }
        "fails to clean up" => {
            let cleanup = |f: &mut Body<'_>| {
                f.line = 7;
                f.unreachable("closed");
                f.unit();
            };
            program(cleanup, nothing, sleeps)
        }
        "returns" => program(cleaned, nothing, |f, _| {
            say(f, "ready");
            sleep(f, 300);
        }),
        "fails when stopped" => {
            let task = |f: &mut Body<'_>| {
                sleep(f, 600);
                f.unit();
            };
            program(cleaned, task, |f, _| {
                say(f, "ready");
                sleep(f, 300);
                f.unreachable("lost");
            })
        }
        // The task that subscribed ends before `main` does.
        "takes two" => {
            let takes = |f: &mut Body<'_>| {
                let queue = hang_ups(f);
                say(f, "ready");
                take(f, queue);
                take(f, queue);
                f.unit();
            };
            program(cleaned, takes, |f, task| {
                f.intrinsic("Task.await", &[task]);
                say(f, "over");
                sleep(f, FOREVER);
            })
        }
        "is slow to take" => program(cleaned, nothing, |f, _| {
            let queue = hang_ups(f);
            say(f, "ready");
            sleep(f, 500);
            take(f, queue);
            f.intrinsic("streams/host.Queue.close", &[queue]);
            take(f, queue);
        }),
        "takes to the end" => {
            let takes = |f: &mut Body<'_>| {
                let queue = hang_ups(f);
                say(f, "ready");
                take(f, queue);
                sleep(f, 500);
                say(f, "ended");
                f.unit();
            };
            program(cleaned, takes, |f, _| sleep(f, FOREVER))
        }
        other => panic!("no program {other}"),
    }
}

/// Not a test of its own: what a child process runs.
#[test]
fn child() {
    let Ok(name) = std::env::var(CHILD) else {
        return;
    };
    let host = Host {
        // The test harness writes to the standard output.
        output: Some(Box::new(|_, octets| {
            std::io::stderr().write_all(octets).unwrap();
        })),
        stops_on_signals: true,
        ..Host::default()
    };
    match run_on(&named(&name), u64::MAX, Clock::Real, host).outcome {
        Outcome::Exited(status) => std::process::exit(status),
        other => panic!("{other:?}"),
    }
}

struct Child {
    process: std::process::Child,
    output: BufReader<ChildStderr>,
}

impl Child {
    /// Starts a program and waits until it is ready.
    fn start(name: &str) -> Child {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "signals::tests::child", "--nocapture"])
            .env(CHILD, name)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stderr.take().unwrap());
        let mut child = Child { process, output };
        child.says("ready");
        child
    }

    fn says(&mut self, want: &str) {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        assert_eq!(line, format!("{want}\n"));
    }

    fn send(&self, signal: &str) {
        let id = self.process.id().to_string();
        let kill = Command::new("kill").args([signal, &id]).status();
        assert!(kill.unwrap().success());
    }

    /// The rest of what it writes, and how it ended.
    fn end(mut self) -> (String, ExitStatus) {
        let mut rest = String::new();
        self.output.read_to_string(&mut rest).unwrap();
        (rest, self.process.wait().unwrap())
    }

    /// The rest, and the status it exited with.
    fn exits(self) -> (String, Option<i32>) {
        let (rest, status) = self.end();
        (rest, status.code())
    }
}

fn soon() {
    std::thread::sleep(Duration::from_millis(100));
}

#[test]
fn a_stop_runs_the_boots_cleanup_and_ends_with_the_signals_status() {
    for (signal, status) in [("-INT", 130), ("-TERM", 143)] {
        let child = Child::start("sleeps");
        child.send(signal);
        assert_eq!(child.exits(), ("cleaned\n".to_owned(), Some(status)));
    }
}

#[test]
fn a_second_stop_ends_the_process_at_once() {
    let mut child = Child::start("cleans up for long");
    child.send("-INT");
    child.says("cleaning");
    child.send("-TERM");
    assert_eq!(child.exits(), (String::new(), Some(130)));
}

#[test]
fn a_cleanup_that_fails_is_reported_and_the_status_is_the_signals() {
    let child = Child::start("fails to clean up");
    child.send("-TERM");
    let (report, status) = child.exits();
    assert_eq!(status, Some(143));
    assert!(report.starts_with("nomi: line "), "{report}");
    assert!(
        report.ends_with("line 7: unreachable: closed\n"),
        "{report}"
    );
}

#[test]
fn a_program_that_no_signal_stops_ends_as_it_does() {
    let child = Child::start("returns");
    assert_eq!(child.exits(), ("cleaned\n".to_owned(), Some(0)));
}

/// The drain waits for a task longer than `main` goes on.
#[test]
fn what_main_fails_with_during_the_drain_is_not_reported() {
    let child = Child::start("fails when stopped");
    child.send("-TERM");
    assert_eq!(child.exits(), ("cleaned\n".to_owned(), Some(143)));
}

/// Once nothing wants a signal it ends the process again, which is not an exit.
#[test]
fn each_arrival_is_a_value_until_its_task_has_ended() {
    let mut child = Child::start("takes two");
    for _ in 0..2 {
        child.send("-HUP");
        child.says("[Some(1)]");
    }
    child.says("over");
    child.send("-HUP");
    let (rest, status) = child.end();
    assert_eq!((&*rest, status.signal()), ("", Some(1)));
}

#[test]
fn arrivals_that_nothing_takes_are_one_value() {
    let child = Child::start("is slow to take");
    for _ in 0..3 {
        child.send("-HUP");
        std::thread::sleep(Duration::from_millis(20));
    }
    let rest = "[Some(1)]\n[]\ncleaned\n".to_owned();
    assert_eq!(child.exits(), (rest, Some(0)));
}

#[test]
fn a_shutdown_closes_the_queue_and_drops_what_comes_after() {
    let mut child = Child::start("takes to the end");
    child.send("-TERM");
    child.says("[]");
    soon();
    child.send("-HUP");
    let rest = "ended\ncleaned\n".to_owned();
    assert_eq!(child.exits(), (rest, Some(143)));
}
