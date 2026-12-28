use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use nomi_host::Standard;
use nomi_image::Temp;
use nomi_rt::Shared;

use super::Pumped;
use crate::concurrency::tests::{background, milliseconds, printed, say, sleep, sleeper, Tasks};
use crate::program::Program;
use crate::run::{run_on, Outcome, Session};
use crate::schedule::{Clock, Pace};
use crate::testing::{utf8, Body, Build};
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
    let written = Arc::new(Mutex::new(Vec::new()));
    let to = written.clone();
    let host = Host {
        output: Some(Box::new(move |on, text| {
            assert_eq!(on, Standard::Output);
            to.lock().unwrap().extend_from_slice(text);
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
    assert_eq!(ran.output.stdout, b"");
    let written = written.lock().unwrap().clone();
    (utf8(written), time)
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
        Tasks::with(b).body(from("a")).body(from("b")).main(awaits)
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

fn awaits(f: &mut Body<'_>, _: Temp, tasks: &[Temp]) {
    for task in tasks {
        f.intrinsic("Task.await", &[*task]);
    }
}

fn workers(workers: usize) -> Pace {
    Pace {
        workers,
        ..Clock::Real.into()
    }
}

/// Input that comes when the program has written something.
struct Later(mpsc::Receiver<()>);

impl std::io::Read for Later {
    fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
        // It ends once the program can write no more.
        if self.0.recv().is_err() {
            return Ok(0);
        }
        to[..2].copy_from_slice(b"x\n");
        Ok(2)
    }
}

/// More tasks wait for input than there are workers, and none has any before
/// another task has written, which sleeps first.
#[test]
fn a_task_that_waits_for_input_does_not_hold_up_the_others() {
    let reads = |f: &mut Body<'_>| {
        f.intrinsic("io.read_line", &[]);
        say(f, "read");
        f.unit();
    };
    let program = Tasks::new()
        .body(reads)
        .body(reads)
        .body(reads)
        .body(sleeper(20, "slept"))
        .main(awaits);
    let (sends, comes) = mpsc::channel();
    let written = Arc::new(Mutex::new(Vec::new()));
    let to = written.clone();
    let host = Host {
        input: Box::new(Later(comes)),
        output: Some(Box::new(move |_, text| {
            to.lock().unwrap().extend_from_slice(text);
            let _ = sends.send(());
        })),
        ..Host::default()
    };
    let ran = run_on(&program, 1_000_000, workers(2), host);
    assert_eq!(ran.outcome, Outcome::Exited(0));
    let written = written.lock().unwrap().clone();
    assert_eq!(written, b"slept\nread\nread\nread\nafter\n");
}

/// Eight tasks count down, and name themselves with each number. The workers
/// mix their lines, and leave each line whole and each task's in order.
#[test]
fn what_one_task_writes_stays_in_order() {
    const LINES: i64 = 200;
    let mut b = Build::new();
    let says = b.symbol("says");
    b.func(says, 2, false, |f| {
        let zero = f.int(0);
        let done = f.equal(nomi_image::ValShape::Int, Temp(1), zero);
        let more = f.branch(done);
        f.unit();
        f.otherwise(more);
        f.show(Temp(2));
        let one = f.int(1);
        let next = f.arith(nomi_image::ArithOp::Sub, Temp(1), one);
        let line = f.arith(nomi_image::ArithOp::Add, Temp(2), one);
        f.tail(says, &[next, line]);
    });
    let mut tasks = Tasks::with(b);
    for task in 1..=8 {
        tasks = tasks.body(move |f| {
            let (n, from) = (f.int(LINES), f.int(task * 1_000));
            f.tail(says, &[n, from]);
        });
    }
    let program = tasks.main(awaits);
    for shuffled in [None, Some(1), Some(2), Some(3)] {
        let pace = Pace {
            shuffled,
            ..workers(8)
        };
        let ran = run_on(&program, 1_000_000, pace, Host::default());
        assert_eq!(ran.outcome, Outcome::Exited(0));
        let mut next = [0; 9];
        let printed = utf8(ran.output.stdout);
        for line in printed.lines().filter(|&line| line != "after") {
            let line: i64 = line.parse().unwrap();
            let next = &mut next[(line / 1_000) as usize];
            assert_eq!(line % 1_000, *next, "{shuffled:?}");
            *next += 1;
        }
        assert_eq!(next[1..], [LINES; 8], "{shuffled:?}");
    }
}

#[test]
fn a_shuffle_is_the_same_for_the_same_seed() {
    let printed = |seed| {
        let mut tasks = Tasks::new();
        for name in ["a", "b", "c", "d", "e", "f"] {
            tasks = tasks.body(move |f| {
                say(f, name);
                f.unit();
            });
        }
        let pace = Pace {
            shuffled: Some(seed),
            ..Clock::Virtual.into()
        };
        let program = tasks.main(awaits);
        run_on(&program, 1_000_000, pace, Host::default())
            .output
            .stdout
    };
    assert_eq!(printed(7), printed(7));
    let orders: std::collections::HashSet<_> = (0..20).map(printed).collect();
    assert!(orders.len() > 5, "{orders:?}");
}

/// What nothing ends fails by the machine's clock and several workers too.
#[test]
fn workers_find_that_every_task_waits_for_good() {
    let program = Tasks::new()
        .body(|f| {
            let time = milliseconds(f, 1);
            f.intrinsic("timer.sleep", &[time]);
            f.unit();
        })
        .main(|f, _, _| {
            let slot = f.intrinsic("actors/host.Slot.new", &[]);
            f.intrinsic("actors/host.Slot.wait?", &[slot]);
        });
    let ran = run_on(&program, 1_000_000, workers(4), Host::default());
    let want = run_on(&program, 1_000_000, Clock::Virtual, Host::default());
    assert_eq!(ran.outcome, Outcome::Exited(1));
    assert_eq!(ran.output.stderr, want.output.stderr);
}

/// A worker that breaks down ends the program, and the caller is told.
#[test]
fn a_worker_that_panics_ends_the_program() {
    let host = Host {
        output: Some(Box::new(|_, text| assert_ne!(text, b"bad\n"))),
        ..Host::default()
    };
    let program = Tasks::new().body(sleeper(1, "bad")).main(awaits);
    let ran = run_on(&program, 1_000_000, workers(4), host);
    assert!(matches!(ran.outcome, Outcome::MachineError(_)));
}
