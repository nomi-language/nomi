//! The debugger over programs built as the compiler marks them.
//! `tests/debugging.rs` holds what a client sees to the Go engine's.

use std::time::Duration;

use nomi_image::{ArithOp, Temp, ValShape};
use nomi_rt::Shared;

use super::*;
use crate::concurrency::tests::{say, sleep, Tasks};
use crate::drive::Pumped;
use crate::run::Outcome;
use crate::schedule::Clock;
use crate::testing::{utf8, Body, Build};
use crate::world::Host;

/// ```nomi
/// fn double(n: Int) -> Int
///   m = n * 2       // 2
///   m               // 3
/// end
/// fn main()
///   x = 1           // 11
///   y = double(x)   // 12
///   io.print("end") // 13
/// end
/// ```
pub(super) fn doubling() -> Shared<Program> {
    let mut b = Build::new();
    let [double, main] = ["double", "main"].map(|n| b.symbol(n));
    b.func(double, 1, false, |f| {
        f.name("n", Temp(1));
        f.statement();
        let two = f.int(2);
        let m = f.arith(ArithOp::Mul, Temp(1), two);
        f.name("m", m);
        f.statement();
        f.ret(m);
    });
    b.func(main, 0, false, |f| {
        f.line = 10;
        f.statement();
        let x = f.int(1);
        f.name("x", x);
        f.statement();
        let y = f.call(double, &[x]);
        f.name("y", y);
        f.statement();
        say(f, "end");
        f.unit();
    });
    b.program()
}

/// Counts down from 1,000 by calls of itself, with one statement.
fn counting() -> Shared<Program> {
    let mut b = Build::new();
    let [count, main] = ["count", "main"].map(|n| b.symbol(n));
    b.func(count, 1, false, |f| {
        f.name("n", Temp(1));
        f.statement();
        let zero = f.int(0);
        let done = f.equal(ValShape::Int, Temp(1), zero);
        let more = f.branch(done);
        f.unit();
        f.otherwise(more);
        let one = f.int(1);
        let left = f.arith(ArithOp::Sub, Temp(1), one);
        f.tail(count, &[left]);
    });
    b.func(main, 0, false, |f| {
        f.line = 10;
        let n = f.int(1_000);
        f.call(count, &[n]);
        f.unit();
    });
    b.program()
}

fn debugger(program: Shared<Program>) -> Debugger {
    Debugger::new(Shared::into_inner(program).unwrap())
}

fn start(debugger: &Debugger) -> DebugSession {
    let host = Host::default();
    DebugSession::start(debugger, Debuggee::Main, 1_000_000, Clock::Moved(0), host)
}

fn stop(session: &mut DebugSession) -> Stop {
    match session.pump(10_000) {
        Debugged::Stopped(stop) => stop,
        Debugged::Ran(ran) => panic!("{ran:?}"),
    }
}

fn end(session: &mut DebugSession) -> (Outcome, String) {
    match session.pump(100_000) {
        Debugged::Ran(Pumped::Over) => {}
        other => panic!("{other:?}"),
    }
    let ran = session.ran().unwrap();
    (ran.outcome, utf8(ran.output.stdout))
}

/// The stack as `name:line`, and the names of the innermost frame.
fn seen(session: &DebugSession, stop: &Stop) -> (String, String) {
    let stack = session.stack(stop.thread);
    let frames: Vec<String> = stack
        .iter()
        .map(|frame| format!("{}:{}", frame.name, frame.pos.line))
        .collect();
    let names = session.variables(stack[0].id).into_iter();
    let names: Vec<String> = names
        .map(|v| format!("{} = {}", v.name, v.value.text()))
        .collect();
    (frames.join(" "), names.join(", "))
}

#[test]
fn steps_go_into_over_and_out_of_a_call_and_names_keep_their_values() {
    let debugger = debugger(doubling());
    assert_eq!(
        debugger.set_breakpoints("", vec![5.into(), 99.into()]),
        [Some(11), None]
    );
    let mut session = start(&debugger);
    let mut lines = Vec::new();
    let mut last = stop(&mut session);
    assert_eq!((last.reason, last.at_line), (Reason::Breakpoint, true));
    for how in [Resume::Over, Resume::In, Resume::Over, Resume::Out] {
        session.go_on(how(last.thread));
        last = stop(&mut session);
        assert_eq!(last.reason, Reason::Step);
        lines.push(seen(&session, &last));
    }
    let lines: Vec<(&str, &str)> = lines.iter().map(|(a, b)| (&**a, &**b)).collect();
    assert_eq!(
        lines,
        [
            ("main:12", "x = 1"),
            ("double:2 main:12", "n = 1"),
            // `n` was read for the last time.
            ("double:3 main:12", "n = 1, m = 2"),
            ("main:13", "x = 1, y = 2"),
        ]
    );
    session.go_on(Resume::Over(last.thread));
    assert_eq!(end(&mut session), (Outcome::Exited(0), "end\n".to_owned()));
}

#[test]
fn a_stopped_program_stays_so_and_a_frame_is_of_one_stop() {
    let debugger = debugger(doubling());
    debugger.set_breakpoints("", vec![3.into()]);
    let mut session = start(&debugger);
    let first = stop(&mut session);
    let frame = session.stack(first.thread)[0].id;
    assert_eq!(stop(&mut session).pos, first.pos);
    assert_eq!(session.variables(frame).len(), 2);
    session.go_on(Resume::Out(first.thread));
    stop(&mut session);
    assert!(session.variables(frame).is_empty());
    session.stop();
    // The debugger runs the program again.
    let mut again = start(&debugger);
    assert_eq!(stop(&mut again).pos.line, 3);
}

#[test]
fn breakpoints_change_and_decide_while_the_program_runs() {
    let debugger = debugger(counting());
    let mut session = start(&debugger);
    assert!(matches!(session.pump(100), Debugged::Ran(Pumped::Quota)));
    let at = |n: &'static str| Breakpoint {
        line: 2,
        decides: Some(Shared::new(move |at: &Arrival<'_>| Hit {
            stops: at.names[0].value.text() == n,
            text: format!("n is {n}"),
        })),
    };
    debugger.set_breakpoints("", vec![at("500"), at("400")]);
    for n in ["500", "400"] {
        let stop = stop(&mut session);
        assert_eq!(stop.text, format!("n is {n}"));
        assert_eq!(seen(&session, &stop).1, format!("n = {n}"));
        session.go_on(Resume::Continue);
    }
    assert_eq!(end(&mut session).0, Outcome::Exited(0));
}

#[test]
fn a_function_breakpoint_stops_at_each_call() {
    let debugger = debugger(counting());
    let named = debugger.set_function_breakpoints(vec!["count".into(), "cuont".into()]);
    assert_eq!(named[0].functions, ["count"]);
    assert_eq!(named[1].similar, ["count"]);
    let mut session = start(&debugger);
    for n in ["n = 1000", "n = 999"] {
        let stop = stop(&mut session);
        assert_eq!((stop.at_line, &*stop.functions), (false, &[0][..]));
        assert_eq!(seen(&session, &stop).1, n);
        session.go_on(Resume::Continue);
    }
    debugger.set_function_breakpoints(Vec::new());
    end(&mut session);
}

#[test]
fn a_pause_stops_at_the_next_statement() {
    let debugger = debugger(counting());
    let mut session = start(&debugger);
    session.pump(100);
    // From another thread, as a client's request comes.
    let other = debugger.clone();
    std::thread::spawn(move || other.pause()).join().unwrap();
    let stop = stop(&mut session);
    assert_eq!(stop.reason, Reason::Pause);
    assert!(seen(&session, &stop).0.starts_with("count:2 main:10"));
    session.go_on(Resume::Continue);
    end(&mut session);
}

#[test]
fn a_pause_stops_what_waits_and_shows_every_task() {
    let program = Tasks::new()
        .body(|f| {
            sleep(f, 5);
            f.unit();
        })
        .main(|f, _, tasks| {
            f.intrinsic("Task.await", &[tasks[0]]);
        });
    let debugger = debugger(program);
    let mut session = start(&debugger);
    let rest = match session.pump(10_000) {
        Debugged::Ran(Pumped::Idle(rest)) => rest,
        other => panic!("{other:?}"),
    };
    assert_eq!(rest, Some(Duration::from_millis(5)));
    debugger.pause();
    let stop = stop(&mut session);
    assert_eq!((stop.reason, stop.thread), (Reason::Pause, 1));
    let threads = session.threads();
    assert_eq!(threads.len(), 2);
    assert!(threads[1].name.starts_with("task at "));
    let stacks = threads.iter().map(|thread| {
        let stack = session.stack(thread.id).into_iter();
        stack.map(|f| f.name).collect::<Vec<_>>()
    });
    let stacks: Vec<_> = stacks.collect();
    assert_eq!(stacks[0], ["Task.await", "main"]);
    assert_eq!(stacks[1], ["timer.sleep", "task"]);
    session.go_on(Resume::Continue);
    session.advance(Duration::from_millis(5));
    end(&mut session);
}

/// `main` awaits a task that fails in a function it calls.
fn failing() -> Shared<Program> {
    let mut b = Build::new();
    let fails = b.symbol("fails");
    b.func(fails, 0, false, |f| {
        f.line = 30;
        f.statement();
        f.unreachable("no");
    });
    Tasks::with(b)
        .body(move |f: &mut Body<'_>| {
            f.call(fails, &[]);
            f.unit();
        })
        .main(|f, _, tasks| {
            f.intrinsic("Task.await", &[tasks[0]]);
        })
}

#[test]
fn a_fault_stops_once_where_it_starts_and_again_where_the_task_is_awaited() {
    let debugger = debugger(failing());
    debugger.set_exceptions(Exceptions {
        task_failures: true,
        ..Exceptions::default()
    });
    let mut session = start(&debugger);
    let first = stop(&mut session);
    assert_eq!(first.reason, Reason::Fault);
    assert_eq!(seen(&session, &first).0, "fails:31 task:10");
    session.go_on(Resume::Continue);
    let second = stop(&mut session);
    assert_eq!((second.reason, second.thread), (Reason::TaskFailure, 1));
    assert_eq!(seen(&session, &second).0.split(':').next(), Some("main"));
    session.go_on(Resume::Continue);
    assert_eq!(end(&mut session).0, Outcome::Exited(1));
}

#[test]
fn failures_do_not_stop_a_program_that_is_not_to() {
    let debugger = debugger(failing());
    debugger.set_exceptions(Exceptions {
        faults: false,
        ..Exceptions::default()
    });
    assert_eq!(end(&mut start(&debugger)).0, Outcome::Exited(1));
}

#[test]
fn a_program_that_is_not_debugged_has_no_step_for_it() {
    let steps = |program: &Program| {
        let functions = 0..program.image.funcs.len() as u32;
        let codes = functions.map(|f| crate::link::Code::link(program, FuncId(f)).unwrap());
        let steps: Vec<Step> = codes
            .flat_map(|code| code.blocks)
            .flat_map(|block| block.steps)
            .collect();
        let of_the_debugger = |step: &&Step| matches!(step.link, Link::Mark(_) | Link::Leaves(_));
        steps.iter().filter(of_the_debugger).count()
    };
    assert_eq!(steps(&doubling()), 0);
    // `main` has three statements and `double` two.
    assert_eq!(steps(&debugger(doubling()).0.program), 5);
}

#[test]
fn a_call_starts_again_with_its_arguments() {
    let debugger = debugger(doubling());
    debugger.set_breakpoints("", vec![3.into()]);
    let mut session = start(&debugger);
    let first = stop(&mut session);
    let frame = |session: &DebugSession, at: usize| session.stack(first.thread)[at].id;
    let inner = frame(&session, 0);
    // `n` was read for the last time.
    assert_eq!(session.restart(inner).as_deref(), Ok("double"));
    let again = stop(&mut session);
    assert_eq!(again.reason, Reason::Restart);
    assert_eq!(
        seen(&session, &again),
        ("double:2 main:12".into(), "n = 1".into())
    );
    assert_eq!(
        session.restart(inner).unwrap_err(),
        "no such frame; the program resumed"
    );
    let outer = frame(&session, 1);
    assert_eq!(session.restart(outer).as_deref(), Ok("main"));
    let again = stop(&mut session);
    assert_eq!(seen(&session, &again), ("main:11".into(), String::new()));
    debugger.set_breakpoints("", Vec::new());
    session.go_on(Resume::Continue);
    assert_eq!(end(&mut session), (Outcome::Exited(0), "end\n".to_owned()));
}

#[test]
fn a_step_goes_into_a_target_of_its_statement_only() {
    let debugger = debugger(doubling());
    debugger.set_breakpoints("", vec![12.into()]);
    let mut session = start(&debugger);
    let first = stop(&mut session);
    let frame = session.stack(first.thread)[0].id;
    let targets = session.targets(frame);
    let labels: Vec<&str> = targets.iter().map(|target| &*target.label).collect();
    assert_eq!(labels, ["double"]);
    assert!(session.go_on(Resume::Into(targets[0].id)));
    let entered = stop(&mut session);
    assert_eq!(seen(&session, &entered).0, "double:2 main:12");
    assert!(!session.go_on(Resume::Into(targets[0].id)));
    assert!(session.stopped().is_some());
}

#[test]
fn a_name_is_read_without_the_compiler() {
    let debugger = debugger(doubling());
    debugger.set_breakpoints("", vec![13.into()]);
    let mut session = start(&debugger);
    let stop = stop(&mut session);
    let frame = session.stack(stop.thread)[0].id;
    let read = |path: &str| session.read(frame, path).map(|value| value.text());
    assert_eq!(read(" y ").as_deref(), Some("2"));
    for path in ["z", "y.x", "y + 1", "", "y."] {
        assert_eq!(read(path), None, "{path}");
    }
}

/// ```nomi
/// fn main()
///   line = io.read_line() // 11
///   timer.sleep(5)        // 12
///   io.print("a")         // 13
///   io.print("b")         // 14
/// end
/// ```
fn reaching_outside() -> Shared<Program> {
    let mut b = Build::new();
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        f.line = 10;
        f.statement();
        let line = f.intrinsic("io.read_line", &[]);
        f.name("line", line);
        f.statement();
        sleep(f, 5);
        for text in ["a", "b"] {
            f.statement();
            say(f, text);
        }
        f.unit();
    });
    b.program()
}

/// A session that is stopped at line 14, five milliseconds after its start.
fn at_line_14(debugger: &Debugger) -> (DebugSession, Stop) {
    debugger.set_breakpoints("", vec![14.into()]);
    let host = Host {
        input: Box::new(&b"one\ntwo\n"[..]),
        ..Host::default()
    };
    let clock = Clock::Moved(0);
    let mut session = DebugSession::start(debugger, Debuggee::Main, 1_000_000, clock, host);
    let slept = session.pump(10_000);
    assert!(matches!(slept, Debugged::Ran(Pumped::Idle(Some(_)))));
    session.advance(Duration::from_millis(5));
    let last = stop(&mut session);
    (session, last)
}

#[test]
fn what_a_program_does_outside_happens_once() {
    let debugger = debugger(reaching_outside());
    let (mut session, last) = at_line_14(&debugger);
    let names = seen(&session, &last).1;
    assert_eq!(names, r#"line = Ok(Some("one"))"#);
    let crossings = || debugger.0.travel.names();
    let made = ["io.read_line", "timer.sleep", "io.print"];
    assert_eq!(crossings(), made);
    for line in [13, 12, 11] {
        session.step_back(last.thread).unwrap();
        // The sleep is over at once.
        assert_eq!(stop(&mut session).pos.line, line);
    }
    let why = session.step_back(last.thread).unwrap_err();
    assert!(why.starts_with("there is no history"), "{why}");
    session.go_on(Resume::Continue);
    let again = stop(&mut session);
    assert_eq!((again.pos.line, seen(&session, &again).1), (14, names));
    assert_eq!(crossings(), made);
    session.go_on(Resume::Continue);
    assert_eq!(end(&mut session).1, "a\nb\n");
}

#[test]
fn a_replay_that_differs_stops_and_the_program_goes_on_live() {
    let debugger = debugger(reaching_outside());
    let (mut session, last) = at_line_14(&debugger);
    debugger.0.travel.rename(1, "fs/host.read_text");
    session.step_back(last.thread).unwrap();
    let diverged = stop(&mut session);
    assert_eq!((diverged.reason, diverged.pos.line), (Reason::Diverged, 12));
    let what = "Internal error: the replay called timer.sleep at statement 2 (:12), where the \
                recording has fs/host.read_text at statement 2.";
    assert!(diverged.text.starts_with(what), "{}", diverged.text);
    assert!(session.no_way_back().unwrap().contains("diverged"));
    assert!(session.step_back(last.thread).is_err());
    session.go_on(Resume::Continue);
    let slept = session.pump(10_000);
    assert!(matches!(slept, Debugged::Ran(Pumped::Idle(Some(_)))));
}

#[test]
fn a_breakpoint_counts_anew_in_each_run_and_logs_once() {
    let debugger = debugger(counting());
    let arrivals: Shared<Mutex<Vec<(u64, bool)>>> = Shared::default();
    let told = arrivals.clone();
    let third = Breakpoint {
        line: 2,
        decides: Some(Shared::new(move |at: &Arrival<'_>| {
            let mut told = locked(&told);
            told.push((at.run, at.replays));
            let before = told.iter().filter(|(run, _)| *run == at.run).count();
            Hit {
                stops: before % 3 == 0,
                text: String::new(),
            }
        })),
    };
    debugger.set_breakpoints("", vec![third]);
    let mut session = start(&debugger);
    for n in ["n = 998", "n = 995"] {
        let stop = stop(&mut session);
        assert_eq!(seen(&session, &stop).1, n);
        session.go_on(Resume::Continue);
    }
    let last = stop(&mut session);
    assert_eq!(seen(&session, &last).1, "n = 992");
    session.reverse_continue(last.thread).unwrap();
    let back = stop(&mut session);
    assert_eq!(back.reason, Reason::Breakpoint);
    assert_eq!(seen(&session, &back).1, "n = 995");
    let live = locked(&arrivals).iter().filter(|(_, r)| !r).count();
    assert_eq!(live, 9);
}
