use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use nomi_host::FileSystem;

use super::*;
use crate::concurrency::tests::{say, sleep};
use crate::program::Program;
use crate::run::{run_on, Outcome, Ran};
use crate::schedule::Clock;
use crate::suite::{run_unit, Unit};
use crate::testing::{utf8, Body, Build};
use crate::world::Host;

/// How a program goes on once it is ready.
#[derive(Clone, Copy, Debug)]
enum Goes {
    Waiting,
    Computing,
}

/// Writes a body that defers a cleanup, says that it is ready and goes on for
/// good.
fn endless(b: &mut Build, goes: Goes) -> impl FnOnce(&mut Body<'_>) {
    let [turn, clean] = ["turn", "clean"].map(|n| b.symbol(n));
    b.func(turn, 0, false, |f| f.tail(turn, &[]));
    b.func(clean, 0, false, |f| {
        say(f, "cleaned");
        f.unit();
    });
    move |f| {
        f.defer(9, false, clean, &[]);
        say(f, "ready");
        match goes {
            Goes::Waiting => sleep(f, 600_000),
            Goes::Computing => _ = f.call(turn, &[]),
        }
        say(f, "not reached");
        f.unit();
    }
}

/// A program whose boot defers a cleanup too.
fn program(goes: Goes) -> Shared<Program> {
    let mut b = Build::new();
    let main = endless(&mut b, goes);
    let [app, boot, close, start] = ["m.App", "boot", "close", "main"].map(|n| b.symbol(n));
    b.func(close, 0, false, |f| {
        say(f, "closed");
        f.unit();
    });
    b.func(boot, 1, false, |f| {
        f.defer(1, false, close, &[]);
        let name = f.text("app");
        let app = f.structure(app, &["name"], &[name]);
        let ok = f.ok(app);
        f.ret(ok);
    });
    b.boot(boot);
    b.func(start, 0, false, main);
    b.program()
}

/// Runs a program that `stopper` stops as soon as it has printed something.
fn stopped_when_ready(program: &Shared<Program>) -> (Outcome, String) {
    let stopper = Stopper::default();
    let (tell, told) = channel();
    let printed = Shared::new(Mutex::new(Vec::new()));
    let to = printed.clone();
    let host = Host {
        output: Some(Box::new(move |_, octets| {
            locked(&to).extend_from_slice(octets);
            let _ = tell.send(());
        })),
        stopper: stopper.clone(),
        ..Host::default()
    };
    let outcome = std::thread::scope(|scope| {
        let ran = scope.spawn(|| run_on(program, u64::MAX, Clock::Real, host).outcome);
        told.recv().unwrap();
        stopper.stop();
        ran.join().unwrap()
    });
    let printed = std::mem::take(&mut *locked(&printed));
    (outcome, utf8(printed))
}

#[test]
fn a_run_that_waits_or_computes_is_stopped_and_cleans_up() {
    for goes in [Goes::Waiting, Goes::Computing] {
        let (outcome, printed) = stopped_when_ready(&program(goes));
        assert_eq!(outcome, Outcome::Stopped, "{goes:?}");
        assert_eq!(printed, "ready\ncleaned\nclosed\n", "{goes:?}");
    }
}

#[test]
fn a_run_that_starts_after_the_stop_does_not_get_to_wait() {
    let stopper = Stopper::default();
    stopper.stop();
    let host = Host {
        stopper,
        ..Host::default()
    };
    let began = Instant::now();
    let ran = run_on(&program(Goes::Waiting), u64::MAX, Clock::Real, host);
    assert_eq!(ran.outcome, Outcome::Stopped);
    assert!(began.elapsed() < Duration::from_secs(60));
}

/// The stop comes between two programs, and the first keeps what it came to.
#[test]
fn a_run_that_is_over_is_not_stopped() {
    let mut b = Build::new();
    let main = b.symbol("main");
    b.func(main, 0, false, |f| f.unit());
    let stopper = Stopper::default();
    let host = Host {
        stopper: stopper.clone(),
        ..Host::default()
    };
    let ran = run_on(&b.program(), 1_000, Clock::Real, host);
    stopper.stop();
    assert_eq!(ran.outcome, Outcome::Exited(0));
    assert!(stopper.is_stopped());
}

/// No test after the one that was stopped runs, and there is no report.
#[test]
fn tests_are_stopped_in_the_one_that_goes_on() {
    for goes in [Goes::Waiting, Goes::Computing] {
        let mut b = Build::new();
        let body = endless(&mut b, goes);
        for (name, body) in [("goes on", Some(body)), ("after", None)] {
            let test = b.symbol(name);
            b.func(test, 0, false, |f| match body {
                Some(body) => body(f),
                None => f.unit(),
            });
            b.test(name, test, None);
        }
        let stopper = Stopper::default();
        let unit = Unit {
            program: b.program(),
            main: false,
            label: String::new(),
            files: FileSystem::disk(None),
            display: None,
            stopper: stopper.clone(),
        };
        let ran = std::thread::scope(|scope| {
            let ran = scope.spawn(|| run_unit(&unit, None, None, u64::MAX, Clock::Real));
            std::thread::sleep(Duration::from_millis(100));
            stopper.stop();
            ran.join().unwrap()
        });
        let Err(Ran { outcome, .. }) = ran else {
            panic!("{goes:?}: the tests ended");
        };
        assert_eq!(outcome, Outcome::Stopped, "{goes:?}");
    }
}
