use std::sync::{Arc, Mutex};
use std::time::Duration;

use nomi_host::Standard;
use nomi_image::Temp;
use nomi_rt::Shared;

use super::Pumped;
use crate::concurrency::tests::{background, printed, say, sleep, sleeper, Tasks};
use crate::program::Program;
use crate::run::{Outcome, Session};
use crate::schedule::Clock;
use crate::testing::{Body, Build};
use crate::world::Host;

/// Two tasks that say what they do between sleeps, one that takes many steps,
/// and one that is canceled before its time.
fn program() -> Shared<Program> {
    let mut b = Build::new();
    let count = b.symbol("count");
    b.func(count, 1, false, |f| {
        let zero = f.int(0);
        let done = f.equal(nomi_image::ValShape::Int, Temp(1), zero);
        let more = f.branch(done);
        say(f, "counted");
        f.unit();
        f.otherwise(more);
        let one = f.int(1);
        let left = f.arith(nomi_image::ArithOp::Sub, Temp(1), one);
        f.tail(count, &[left]);
    });
    let twice = |first: &'static str, ms: i64| {
        move |f: &mut Body<'_>| {
            for _ in 0..2 {
                sleep(f, ms);
                say(f, first);
            }
            f.unit();
        }
    };
    let tasks = Tasks::with(b)
        .body(twice("slow", 7))
        .body(twice("fast", 2))
        .body(move |f| {
            let n = f.int(1_000);
            f.tail(count, &[n]);
        })
        .body(sleeper(1_000_000, "not reached"));
    tasks.main(|f, _, tasks| {
        for task in &tasks[..3] {
            f.intrinsic("Task.await", &[*task]);
        }
        f.intrinsic("Task.cancel", &[tasks[3]]);
    })
}

/// Drives a program with pumps of `quota` steps, and moves its clock when it
/// is idle. Answers what it wrote and how long it took by that clock.
fn pumped(program: Shared<Program>, quota: u64) -> (String, Duration) {
    let written = Arc::new(Mutex::new(String::new()));
    let to = written.clone();
    let host = Host {
        output: Some(Box::new(move |on, text| {
            assert_eq!(on, Standard::Output);
            to.lock().unwrap().push_str(text);
        })),
        ..Host::default()
    };
    let mut session = Session::start(program, 1_000_000, Clock::Moved(0), host);
    let mut time = Duration::ZERO;
    loop {
        match session.pump(quota) {
            Pumped::Over => break,
            Pumped::Quota => {}
            Pumped::Idle(rest) => {
                let rest = rest.unwrap();
                assert!(rest > Duration::ZERO);
                // Half of it does not wake anything.
                session.advance(rest / 2);
                assert_eq!(session.pump(quota), Pumped::Idle(Some(rest - rest / 2)));
                session.advance(rest - rest / 2);
                time += rest;
            }
        }
    }
    let ran = session.ran().unwrap();
    assert_eq!(ran.outcome, Outcome::Exited(0));
    // The sink took it all.
    assert_eq!(ran.output.stdout, "");
    let written = written.lock().unwrap().clone();
    (written, time)
}

#[test]
fn small_pumps_and_a_moved_clock_give_the_same_transcript() {
    let want = printed(&program());
    assert_eq!(want, "counted\nfast\nfast\nslow\nslow\nafter\n");
    for quota in [1, 7, 1_000, u64::MAX] {
        assert_eq!(
            pumped(program(), quota),
            (want.clone(), Duration::from_millis(14)),
            "{quota}"
        );
    }
}

/// How pumps cut the turns of two tasks that both could go on does not show.
#[test]
fn a_pump_does_not_change_whose_turn_it_is() {
    let program = || {
        let mut b = Build::new();
        let says = b.symbol("says");
        // `says(n, name)` says the name now and then, and calls itself.
        b.func(says, 2, false, |f| {
            for left in [900, 600, 300, 0] {
                let left = f.int(left);
                let here = f.equal(nomi_image::ValShape::Int, Temp(1), left);
                let more = f.branch(here);
                f.intrinsic("io.print", &[Temp(2)]);
                let one = f.int(1);
                let next = f.arith(nomi_image::ArithOp::Sub, Temp(1), one);
                f.tail(says, &[next, Temp(2)]);
                f.otherwise(more);
            }
            let zero = f.int(0);
            let below = f.less(Temp(1), zero);
            let more = f.branch(below);
            f.unit();
            f.otherwise(more);
            let one = f.int(1);
            let next = f.arith(nomi_image::ArithOp::Sub, Temp(1), one);
            f.tail(says, &[next, Temp(2)]);
        });
        let from = |name: &'static str| {
            move |f: &mut Body<'_>| {
                let (n, name) = (f.int(1_000), f.text(name));
                f.tail(says, &[n, name]);
            }
        };
        Tasks::with(b)
            .body(from("a"))
            .body(from("b"))
            .main(|f, _, tasks| {
                for task in tasks {
                    f.intrinsic("Task.await", &[*task]);
                }
            })
    };
    let want = printed(&program());
    assert!(want.starts_with("a\nb\na\nb\n"), "{want}");
    assert_eq!(pumped(program(), 3).0, want);
}

#[test]
fn a_program_that_is_stopped_runs_no_more() {
    let mut session = Session::start(
        background(Build::new(), sleeper(5, "not reached")),
        1_000,
        Clock::Moved(0),
        Host::default(),
    );
    let rest = Some(Duration::from_millis(5));
    assert_eq!(session.pump(u64::MAX), Pumped::Idle(rest));
    session.stop();
    session.advance(Duration::from_millis(5));
    assert_eq!(session.pump(u64::MAX), Pumped::Over);
    assert!(session.ran().is_none());
}

#[test]
fn what_is_no_image_starts_no_session() {
    let loaded = Session::load(b"no image", 1, Clock::Moved(0), Host::default());
    assert!(matches!(loaded.err(), Some(Outcome::MachineError(_))));
}
