use nomi_image::{ArithOp, IterDomain, IterOp, Temp};

use nomi_rt::Shared;

use crate::program::Program;
use crate::run::{run, Outcome};
use crate::schedule::Clock;
use crate::testing::{utf8, Body, Build};

/// What a program prints, and what it exits with and reports.
pub(crate) fn outcome(program: &Shared<Program>) -> (String, Outcome, String) {
    let ran = run(program, 1_000_000, Clock::Virtual);
    (
        utf8(ran.output.stdout),
        ran.outcome,
        utf8(ran.output.stderr),
    )
}

/// A program that ends well after it printed this.
pub(crate) fn printed(program: &Shared<Program>) -> String {
    let (stdout, outcome, stderr) = outcome(program);
    assert_eq!((outcome, &*stderr), (Outcome::Exited(0), ""), "{stdout}");
    stdout
}

/// A program that fails with this report after it printed something.
pub(crate) fn failed(program: &Shared<Program>) -> [String; 2] {
    let (stdout, outcome, stderr) = outcome(program);
    assert_eq!(outcome, Outcome::Exited(1), "{stdout}{stderr}");
    [stdout, stderr]
}

pub(crate) fn say(f: &mut Body<'_>, text: &str) {
    let text = f.text(text);
    f.intrinsic("io.print", &[text]);
}

pub(crate) fn milliseconds(f: &mut Body<'_>, n: i64) -> Temp {
    let n = f.int(n * 1_000_000);
    f.duration(n)
}

pub(crate) fn sleep(f: &mut Body<'_>, ms: i64) {
    let time = milliseconds(f, ms);
    f.intrinsic("timer.sleep", &[time]);
}

/// A program whose `main` runs a `concurrent` block. Each task's body is a
/// function of no parameters, and stands from the line 10 times its number.
pub(crate) struct Tasks {
    b: Build,
    bodies: Vec<nomi_image::SymbolId>,
}

impl Tasks {
    pub(crate) fn new() -> Tasks {
        Tasks::with(Build::new())
    }

    pub(crate) fn with(b: Build) -> Tasks {
        Tasks {
            b,
            bodies: Vec::new(),
        }
    }

    pub(crate) fn body(mut self, body: impl FnOnce(&mut Body<'_>)) -> Tasks {
        let sym = self.b.symbol("task");
        self.b.func(sym, 0, false, |f| {
            f.line = 10 * (self.bodies.len() as i32 + 1);
            body(f);
        });
        self.bodies.push(sym);
        self
    }

    /// The block, whose body has a handle of each task.
    pub(crate) fn main(
        mut self,
        body: impl FnOnce(&mut Body<'_>, Temp, &[Temp]),
    ) -> Shared<Program> {
        let main = self.b.symbol("main");
        self.b.func(main, 0, false, |f| {
            let scope = f.block(1);
            let mut handles = Vec::new();
            for &task in &self.bodies {
                f.line += 1;
                let task = f.function(task, false, &[]);
                handles.push(f.intrinsic("Task.spawn", &[scope, task]));
            }
            f.line += 1;
            body(f, scope, &handles);
            f.run_defer(1);
            say(f, "after");
            f.unit();
        });
        self.b.program()
    }
}

/// A task that sleeps, and says so.
pub(crate) fn sleeper(ms: i64, text: &'static str) -> impl FnOnce(&mut Body<'_>) {
    move |f| {
        sleep(f, ms);
        say(f, text);
        f.unit();
    }
}

#[test]
fn an_await_answers_what_the_task_returned() {
    let answers = |n| {
        move |f: &mut Body<'_>| {
            let n = f.int(n);
            f.ret(n);
        }
    };
    let program = Tasks::new()
        .body(answers(20))
        .body(answers(22))
        .main(|f, _, tasks| {
            let [a, b] = [1, 0].map(|i| f.intrinsic("Task.await", &[tasks[i]]));
            let sum = f.arith(ArithOp::Add, a, b);
            f.show(sum);
        });
    assert_eq!(printed(&program), "42\nafter\n");
}

#[test]
fn tasks_run_in_the_order_they_started_and_wake_in_the_order_of_their_times() {
    let program = Tasks::new()
        .body(sleeper(3, "third"))
        .body(sleeper(1, "first"))
        .body(sleeper(2, "second"))
        .body(sleeper(0, "at once"))
        .main(|f, _, tasks| {
            for &task in tasks {
                f.intrinsic("Task.await", &[task]);
            }
        });
    let order = "at once\nfirst\nsecond\nthird\nafter\n";
    assert_eq!(printed(&program), order);
}

/// A task that would sleep for long, with a cleanup that waits too.
fn cleans_up(b: &mut Build) -> impl FnOnce(&mut Body<'_>) {
    let clean = b.symbol("clean");
    b.func(clean, 0, false, |f| {
        sleep(f, 1);
        say(f, "cleaned");
        f.unit();
    });
    move |f| {
        f.defer(1, false, clean, &[]);
        sleep(f, 1_000_000);
        say(f, "not reached");
        f.unit();
    }
}

#[test]
fn a_task_that_fails_ends_the_block_and_cancels_the_others() {
    let mut tasks = Tasks::new();
    let waits = cleans_up(&mut tasks.b);
    let program = tasks
        .body(waits)
        .body(|f| {
            sleep(f, 2);
            f.unreachable("no");
            f.unit();
        })
        .main(|f, _, tasks| {
            f.intrinsic("Task.await", &[tasks[1]]);
            say(f, "not reached");
        });
    let report = "line 20: unreachable: no\n";
    assert_eq!(failed(&program), ["cleaned\n", report]);
}

#[test]
fn a_failure_that_nothing_reads_fails_the_block_at_its_end() {
    let fails = |f: &mut Body<'_>| {
        f.unreachable("no");
        f.unit();
    };
    let program = Tasks::new().body(fails).main(|f, _, _| {
        sleep(f, 1);
        say(f, "body");
    });
    let report = "line 10: unreachable: no\n";
    assert_eq!(failed(&program), ["body\n", report]);
    // One that is read does not.
    let program = Tasks::new().body(fails).main(|f, _, tasks| {
        let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
        f.show_debug(ended);
    });
    let read = "Failed(Trapped(\"line 10: unreachable: no\"))\nafter\n";
    assert_eq!(printed(&program), read);
}

#[test]
fn a_canceled_task_runs_its_cleanup_whole() {
    let mut tasks = Tasks::new();
    let waits = cleans_up(&mut tasks.b);
    let program = tasks.body(waits).main(|f, _, tasks| {
        sleep(f, 1);
        f.intrinsic("Task.cancel", &[tasks[0]]);
        let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
        f.show_debug(ended);
    });
    assert_eq!(printed(&program), "cleaned\nCanceled\nafter\n");
}

/// When a task is canceled whose block ends as it always does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Canceled {
    /// Just before the end, with no safe point between.
    Before,
    /// In a wait of the first deferred call to run.
    During,
}

/// What a program prints that cancels a task whose block runs these calls as it
/// ends, those marked only on an error. The block is a function's body, or one inside it (`within`).
fn cancels_as_it_ends(
    b: Build,
    deferred: &[(bool, nomi_image::SymbolId)],
    canceled: Canceled,
    within: bool,
) -> String {
    let mut tasks = Tasks::with(b);
    let [queue, make, turn] = ["queue", "make", "turn"].map(|n| tasks.b.symbol(n));
    let make = tasks.b.func(make, 0, false, |f| {
        let size = f.int(1);
        let made = f.intrinsic("streams/host.Queue.new", &[size]);
        f.ret(made);
    });
    // It holds the handle of the task, which cancels itself by it.
    tasks.b.once(queue, make);
    tasks.b.func(turn, 0, false, |f| {
        let queue = f.once(queue);
        let own = f.intrinsic("streams/host.Queue.take", &[queue]);
        let own = f.elem(own, 0);
        for (id, &(on_error, call)) in deferred.iter().enumerate() {
            f.defer(id as i64, on_error, call, &[]);
        }
        if canceled == Canceled::Before {
            f.intrinsic("Task.cancel", &[own]);
        }
        if within {
            for id in (0..deferred.len()).rev() {
                f.run_defer(id as i64);
            }
            say(f, "not reached");
        }
        f.unit();
    });
    let program = tasks
        .body(|f| {
            f.call(turn, &[]);
            say(f, "not reached");
            f.unit();
        })
        .main(|f, _, tasks| {
            let queue = f.once(queue);
            f.intrinsic("streams/host.Queue.put?", &[queue, tasks[0]]);
            // As `Task.with_timeout` does.
            let time = milliseconds(f, 1);
            f.intrinsic("Task.ended_within?", &[tasks[0], time]);
            f.intrinsic("Task.cancel", &[tasks[0]]);
            let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
            f.show_debug(ended);
        });
    printed(&program)
}

/// A call that waits between the two things it says.
fn waits_between(b: &mut Build, name: &str) -> nomi_image::SymbolId {
    let sym = b.symbol(name);
    b.func(sym, 0, false, |f| {
        say(f, &format!("{name} starts"));
        sleep(f, 2);
        say(f, &format!("{name} ends"));
        f.unit();
    });
    sym
}

#[test]
fn a_cancel_waits_for_the_deferred_calls_of_a_block_that_ends() {
    for canceled in [Canceled::Before, Canceled::During] {
        for within in [false, true] {
            let mut b = Build::new();
            let one = waits_between(&mut b, "one");
            let out = cancels_as_it_ends(b, &[(false, one)], canceled, within);
            let whole = "one starts\none ends\nCanceled\nafter\n";
            assert_eq!(out, whole, "{canceled:?} {within}");

            // The cancel is an error exit for the call before.
            for on_error in [false, true] {
                let mut b = Build::new();
                let both = ["one", "two"].map(|name| waits_between(&mut b, name));
                let deferred = [(on_error, both[0]), (false, both[1])];
                let out = cancels_as_it_ends(b, &deferred, canceled, within);
                let whole = "two starts\ntwo ends\none starts\none ends\nCanceled\nafter\n";
                assert_eq!(out, whole, "{canceled:?} {within} {on_error}");
            }
        }
    }
}

#[test]
fn a_block_in_a_deferred_call_lets_its_tasks_finish_after_a_cancel() {
    for within in [false, true] {
        let mut b = Build::new();
        let [slow, clean] = ["slow", "clean"].map(|n| b.symbol(n));
        b.func(slow, 0, false, sleeper(5, "done"));
        b.func(clean, 0, false, |f| {
            let scope = f.block(1);
            let task = f.function(slow, false, &[]);
            f.intrinsic("vm.task_start", &[scope, task]);
            f.run_defer(1);
            say(f, "cleaned");
            f.unit();
        });
        let out = cancels_as_it_ends(b, &[(false, clean)], Canceled::During, within);
        assert_eq!(out, "done\ncleaned\nCanceled\nafter\n");
    }
}

#[test]
fn a_deferred_call_that_fails_after_a_cancel_fails_the_task() {
    for within in [false, true] {
        let mut b = Build::new();
        let clean = b.symbol("clean");
        b.func(clean, 0, false, |f| {
            sleep(f, 2);
            f.unreachable("no");
            f.unit();
        });
        let out = cancels_as_it_ends(b, &[(false, clean)], Canceled::During, within);
        assert!(out.starts_with("Failed(Trapped("), "{out}");
    }
}

/// The end of a block is a deferred call to the engine, and none in the
/// language.
#[test]
fn a_cancel_ends_a_block_that_waits_for_a_task_that_never_ends() {
    let mut tasks = Tasks::new();
    let [clean, never] = ["clean", "never"].map(|n| tasks.b.symbol(n));
    tasks.b.func(clean, 0, false, |f| {
        say(f, "stopped");
        f.unit();
    });
    tasks.b.func(never, 0, false, |f| {
        f.defer(1, false, clean, &[]);
        let size = f.int(0);
        let queue = f.intrinsic("streams/host.Queue.new", &[size]);
        f.intrinsic("streams/host.Queue.take", &[queue]);
        f.unit();
    });
    let program = tasks
        .body(|f| {
            let scope = f.block(1);
            let task = f.function(never, false, &[]);
            f.intrinsic("vm.task_start", &[scope, task]);
            say(f, "waits");
            f.run_defer(1);
            say(f, "not reached");
            f.unit();
        })
        .main(|f, _, tasks| {
            sleep(f, 1);
            f.intrinsic("Task.cancel", &[tasks[0]]);
            let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
            f.show_debug(ended);
        });
    let out = "waits\nstopped\nCanceled\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_block_waits_for_a_discarded_task_and_cancels_another() {
    for (starts, out) in [
        ("vm.task_start", "done\nafter\n"),
        ("Task.spawn", "after\n"),
    ] {
        let mut b = Build::new();
        let slow = b.symbol("slow");
        b.func(slow, 0, false, sleeper(5, "done"));
        let main = b.symbol("main");
        b.func(main, 0, false, |f| {
            let scope = f.block(1);
            let task = f.function(slow, false, &[]);
            f.intrinsic(starts, &[scope, task]);
            f.run_defer(1);
            say(f, "after");
            f.unit();
        });
        assert_eq!(printed(&b.program()), out);
    }
}

#[test]
fn a_task_that_never_waits_is_stopped() {
    let mut tasks = Tasks::new();
    let spin = tasks.b.symbol("spin");
    tasks.b.func(spin, 0, false, |f| f.tail(spin, &[]));
    let program = tasks
        .body(|f| {
            f.tail(spin, &[]);
        })
        .main(|f, _, tasks| {
            f.intrinsic("Task.cancel", &[tasks[0]]);
            let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
            f.show_debug(ended);
        });
    assert_eq!(printed(&program), "Canceled\nafter\n");
}

#[test]
fn a_walk_that_calls_no_function_is_stopped() {
    let walks = |f: &mut Body<'_>| {
        let (start, stop) = (f.int(0), f.int(1_000_000_000_000));
        let range = f.range(start, stop, false);
        let seven = f.int(7);
        let chunks = f.iter(IterOp::Chunks, IterDomain::IntRange, &[range, seven]);
        let last = f.iter(IterOp::Last, IterDomain::Seq, &[chunks]);
        f.ret(last);
    };
    let program = Tasks::new().body(walks).main(|f, _, tasks| {
        sleep(f, 0);
        f.intrinsic("Task.cancel", &[tasks[0]]);
        let ended = f.intrinsic("Task.outcome", &[tasks[0]]);
        f.show_debug(ended);
    });
    assert_eq!(printed(&program), "Canceled\nafter\n");
}

#[test]
fn a_time_that_is_over_comes_before_a_task_that_could_run() {
    for (ms, out) in [(0, "False\nafter\n"), (1, "True\nafter\n")] {
        let program = Tasks::new().body(|f| f.unit()).main(|f, _, tasks| {
            let time = milliseconds(f, ms);
            let ended = f.intrinsic("Task.ended_within?", &[tasks[0], time]);
            f.show(ended);
        });
        assert_eq!(printed(&program), out);
    }
}

#[test]
fn main_is_told_that_it_awaits_a_canceled_task() {
    let program = Tasks::new()
        .body(sleeper(5, "not reached"))
        .main(|f, _, tasks| {
            f.line = 7;
            f.intrinsic("Task.cancel", &[tasks[0]]);
            f.intrinsic("Task.await", &[tasks[0]]);
        });
    let report = format!("line 7: {}\n", super::AWAITED_CANCELED);
    assert_eq!(failed(&program), ["", &report]);
}

#[test]
fn a_binding_that_one_task_computes_is_awaited_by_another() {
    let mut tasks = Tasks::new();
    let [value, make] = ["value", "make"].map(|n| tasks.b.symbol(n));
    let make = tasks.b.func(make, 0, false, |f| {
        say(f, "computing");
        sleep(f, 1);
        let n = f.int(21);
        f.ret(n);
    });
    tasks.b.once(value, make);
    let reads = |f: &mut Body<'_>| {
        let value = f.once(value);
        f.ret(value);
    };
    let program = tasks.body(reads).body(reads).main(|f, _, tasks| {
        for &task in tasks {
            let value = f.intrinsic("Task.await", &[task]);
            f.show(value);
        }
    });
    assert_eq!(printed(&program), "computing\n21\n21\nafter\n");
}

#[test]
fn a_cancel_ends_the_wait_for_a_binding_that_another_task_computes() {
    let mut tasks = Tasks::new();
    let [value, make] = ["value", "make"].map(|n| tasks.b.symbol(n));
    let make = tasks.b.func(make, 0, false, |f| {
        say(f, "computing");
        sleep(f, 10);
        say(f, "computed");
        let n = f.int(21);
        f.ret(n);
    });
    tasks.b.once(value, make);
    let reads = |f: &mut Body<'_>| {
        let value = f.once(value);
        say(f, "read");
        f.ret(value);
    };
    let program = tasks.body(reads).body(reads).main(|f, _, tasks| {
        sleep(f, 1);
        f.intrinsic("Task.cancel", &[tasks[1]]);
        let ended = f.intrinsic("Task.outcome", &[tasks[1]]);
        f.show_debug(ended);
        let kept = [f.intrinsic("Task.await", &[tasks[0]]), f.once(value)];
        for value in kept {
            f.show(value);
        }
    });
    let out = "computing\nCanceled\ncomputed\nread\n21\n21\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_binding_whose_own_task_reads_it_is_a_cycle() {
    let mut b = Build::new();
    let [value, make, reads, main] = ["value", "make", "reads", "main"].map(|n| b.symbol(n));
    b.func(reads, 0, false, |f| {
        f.line = 4;
        let value = f.once(value);
        f.ret(value);
    });
    let make = b.func(make, 0, false, |f| {
        let scope = f.block(1);
        let task = f.function(reads, false, &[]);
        let task = f.intrinsic("Task.spawn", &[scope, task]);
        let value = f.intrinsic("Task.await", &[task]);
        f.run_defer(1);
        f.ret(value);
    });
    b.once(value, make);
    b.func(main, 0, false, |f| {
        f.once(value);
        f.unit();
    });
    let report = "line 4: cyclic 'once' binding: 'value' depends on itself\n";
    assert_eq!(failed(&b.program()), ["", report]);
}

#[test]
fn tasks_that_wait_for_each_other_are_reported() {
    let mut tasks = Tasks::new();
    let names = ["left", "right", "make_left", "make_right"];
    let [left, right, make_left, make_right] = names.map(|n| tasks.b.symbol(n));
    for (binding, make, other, line) in [(left, make_left, right, 3), (right, make_right, left, 5)]
    {
        let make = tasks.b.func(make, 0, false, |f| {
            f.line = line;
            sleep(f, 1);
            let value = f.once(other);
            f.ret(value);
        });
        tasks.b.once(binding, make);
    }
    let reads = |binding| {
        move |f: &mut Body<'_>| {
            let value = f.once(binding);
            f.ret(value);
        }
    };
    let program = tasks
        .body(reads(left))
        .body(reads(right))
        .main(|f, _, tasks| {
            f.intrinsic("Task.await", &[tasks[0]]);
        });
    // The report ends the block, which cancels the two.
    let report = "line 4: every task is waiting, so none can run again:\n  \
                  main waits for a task to end at :4\n  \
                  the task spawned at :2 waits for a once value another task is computing at :3\n  \
                  the task spawned at :3 waits for a once value another task is computing at :5\n";
    assert_eq!(failed(&program), ["", report]);
}

/// A program whose `main` starts a task on the program's scope and ends.
pub(crate) fn background(b: Build, body: impl FnOnce(&mut Body<'_>)) -> Shared<Program> {
    let mut b = b;
    let [task, main] = ["task", "main"].map(|n| b.symbol(n));
    b.func(task, 0, false, body);
    b.func(main, 0, false, |f| {
        let scope = f.intrinsic("startup.program_scope", &[]);
        let task = f.function(task, false, &[]);
        f.intrinsic("vm.task_start", &[scope, task]);
        say(f, "main");
        f.unit();
    });
    b.program()
}

#[test]
fn the_programs_tasks_have_five_seconds_after_main() {
    let program = background(Build::new(), sleeper(4_900, "done"));
    assert_eq!(printed(&program), "main\ndone\n");
    // One that takes longer is canceled, and still cleans up.
    let mut b = Build::new();
    let waits = cleans_up(&mut b);
    assert_eq!(printed(&background(b, waits)), "main\ncleaned\n");
}

#[test]
fn a_failure_on_the_programs_scope_is_reported_and_the_program_goes_on() {
    let program = background(Build::new(), |f| {
        f.line = 9;
        f.unreachable("no");
        f.unit();
    });
    let report = "nomi: background task trapped: line 9: unreachable: no\n";
    assert_eq!(
        outcome(&program),
        ("main\n".into(), Outcome::Exited(0), report.into())
    );
}
