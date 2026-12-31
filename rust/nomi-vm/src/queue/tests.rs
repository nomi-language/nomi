//! Queues, the tasks that serve them, and the slots of calls. `Task.map`,
//! `Stream` and `Actor` are Nomi code of std over these, and the programs here
//! use them in the same way.

use nomi_image::{SymbolId, Temp};
use nomi_rt::Shared;

use crate::concurrency::tests::{failed, milliseconds, outcome, printed, say, sleep};
use crate::program::Program;
use crate::run::Outcome;
use crate::testing::{Body, Build};

const PUT: &str = "streams/host.Queue.put?";
const TAKE: &str = "streams/host.Queue.take";
const CLOSE: &str = "streams/host.Queue.close";
const SEND: &str = "actors/host.Inbox.put?";
const NEXT: &str = "actors/host.Inbox.take";
const ANSWER: &str = "actors/host.Slot.answer?";
const WAIT: &str = "actors/host.Slot.wait?";
const VALUE: &str = "actors/host.Slot.value";

/// Defines a function whose parameters `body` has.
fn function<const N: usize>(
    b: &mut Build,
    name: &str,
    body: impl FnOnce(&mut Body<'_>, [Temp; N]),
) -> SymbolId {
    let sym = b.symbol(name);
    let params = std::array::from_fn(|i| Temp(i as u32 + 1));
    b.func(sym, N as u32, false, |f| body(f, params));
    sym
}

/// A program whose `main` runs a `concurrent` block.
fn block(mut b: Build, body: impl FnOnce(&mut Body<'_>, Temp)) -> Shared<Program> {
    function(&mut b, "main", |f, []| {
        let scope = f.block(1);
        body(f, scope);
        f.run_defer(1);
        say(f, "after");
        f.unit();
    });
    b.program()
}

/// Starts a task that calls a function with these.
fn spawn(f: &mut Body<'_>, scope: Temp, body: SymbolId, with: &[Temp]) -> Temp {
    let body = f.function(body, false, with);
    f.intrinsic("Task.spawn", &[scope, body])
}

/// Starts a task that serves a queue, and answers whether it did.
fn serve(f: &mut Body<'_>, on: [Temp; 2], body: SymbolId, ended: SymbolId, with: &[Temp]) -> Temp {
    let [body, ended] = [body, ended].map(|sym| f.function(sym, false, with));
    let [scope, queue] = on;
    f.intrinsic(
        "ConcurrentScope.start_serving?",
        &[scope, queue, body, ended],
    )
}

fn queue(f: &mut Body<'_>, size: i64) -> Temp {
    let size = f.int(size);
    f.intrinsic("streams/host.Queue.new", &[size])
}

/// An inbox whose `take` answers "closed" when it is.
fn inbox(f: &mut Body<'_>, size: i64) -> Temp {
    let (size, closed) = (f.int(size), f.text("closed"));
    f.intrinsic("actors/host.Inbox.new", &[size, closed])
}

fn slot(f: &mut Body<'_>) -> Temp {
    f.intrinsic("actors/host.Slot.new", &[])
}

fn put(f: &mut Body<'_>, queue: Temp, n: i64) -> Temp {
    let n = f.int(n);
    f.intrinsic(PUT, &[queue, n])
}

fn takes(f: &mut Body<'_>, queue: Temp, times: usize) {
    for _ in 0..times {
        let value = f.intrinsic(TAKE, &[queue]);
        f.show(value);
    }
}

/// Says that a served task has ended.
fn ended<const N: usize>(b: &mut Build) -> SymbolId {
    function::<N>(b, "ended", |f, _| {
        say(f, "ended");
        f.unit();
    })
}

#[test]
fn a_queue_of_no_size_hands_each_value_to_a_take() {
    let mut b = Build::new();
    let producer = function(&mut b, "producer", |f, [queue]| {
        for n in 1..=3 {
            put(f, queue, n);
            say(f, &format!("put {n}"));
        }
        f.intrinsic(CLOSE, &[queue]);
        f.unit();
    });
    let program = block(b, |f, scope| {
        let queue = queue(f, 0);
        spawn(f, scope, producer, &[queue]);
        sleep(f, 1);
        say(f, "reads");
        takes(f, queue, 4);
    });
    let out = "reads\n[1]\nput 1\nput 2\n[2]\n[3]\nput 3\n[]\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn the_tasks_that_run_and_have_run_are_counted() {
    let mut b = Build::new();
    let waits = function(&mut b, "waits", |f, [queue]| {
        let value = f.intrinsic(TAKE, &[queue]);
        f.ret(value);
    });
    let program = block(b, |f, scope| {
        let queue = queue(f, 0);
        let tasks = [(); 3].map(|()| spawn(f, scope, waits, &[queue]));
        let counts = f.intrinsic("system/host.runtime", &[]);
        f.show(counts);
        put(f, queue, 1);
        put(f, queue, 2);
        f.intrinsic("Task.await", &tasks[..1]);
        f.intrinsic("Task.await", &tasks[1..2]);
        let counts = f.intrinsic("system/host.runtime", &[]);
        f.show(counts);
        f.intrinsic(CLOSE, &[queue]);
    });
    assert_eq!(printed(&program), "(3, 3, 0, 0)\n(1, 3, 0, 0)\nafter\n");
}

#[test]
fn a_put_waits_for_room_and_the_values_keep_their_order() {
    let mut b = Build::new();
    let producer = function(&mut b, "producer", |f, [queue]| {
        for n in 1..=4 {
            put(f, queue, n);
            say(f, &format!("put {n}"));
        }
        f.intrinsic(CLOSE, &[queue]);
        f.unit();
    });
    let program = block(b, |f, scope| {
        let queue = queue(f, 2);
        spawn(f, scope, producer, &[queue]);
        sleep(f, 1);
        takes(f, queue, 1);
        sleep(f, 1);
        takes(f, queue, 4);
    });
    let out = "put 1\nput 2\n[1]\nput 3\n[2]\n[3]\n[4]\nput 4\n[]\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_reader_that_leaves_its_block_ends_the_producer() {
    let mut b = Build::new();
    let produce = function(&mut b, "produce", |f, [queue]| {
        for n in 1..=2 {
            let open = put(f, queue, n);
            f.show(open);
        }
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let program = block(b, |f, scope| {
        let queue = queue(f, 0);
        serve(f, [scope, queue], produce, ended, &[queue]);
        takes(f, queue, 1);
        say(f, "leaves");
    });
    let out = "True\n[1]\nleaves\nFalse\nended\nafter\n";
    assert_eq!(printed(&program), out);
}

/// `Task.map` over calls that take so many milliseconds each, two at a time:
/// a reader starts the calls, and the walk reads their answers. A time below 0
/// is of a call that then fails.
fn mapped(times: &[i64], ordered: bool) -> Shared<Program> {
    let mut b = Build::new();
    let clean = function(&mut b, "clean", |f, []| {
        say(f, "stopped");
        f.unit();
    });
    let calls: Vec<SymbolId> = times
        .iter()
        .map(|&ms| {
            function(&mut b, "call", |f, [ended]| {
                f.line = 10;
                say(f, &format!("starts {ms}"));
                f.defer(1, true, clean, &[]);
                sleep(f, ms.abs());
                if ms < 0 {
                    f.unreachable("no");
                }
                let answer = f.int(ms);
                f.intrinsic(PUT, &[ended, answer]);
                f.ret(answer);
            })
        })
        .collect();
    let reader = function(&mut b, "reader", |f, [scope, handles, slots, ended]| {
        put(f, slots, 0);
        for &call in &calls {
            let task = spawn(f, scope, call, &[ended]);
            f.intrinsic(PUT, &[handles, task]);
            put(f, slots, 0);
        }
        f.intrinsic(CLOSE, &[handles]);
        f.unit();
    });
    let first = function(&mut b, "first", |f, [list]| {
        let first = f.elem(list, 0);
        f.ret(first);
    });
    block(b, |f, scope| {
        let [handles, ended] = [0; 2].map(|_| queue(f, times.len() as i64));
        let slots = queue(f, 2);
        spawn(f, scope, reader, &[scope, handles, slots, ended]);
        for _ in times {
            let answer = match ordered {
                true => {
                    let task = f.intrinsic(TAKE, &[handles]);
                    let task = f.call(first, &[task]);
                    f.intrinsic("Task.await", &[task])
                }
                false => {
                    let answer = f.intrinsic(TAKE, &[ended]);
                    f.call(first, &[answer])
                }
            };
            f.show(answer);
            f.intrinsic(TAKE, &[slots]);
        }
    })
}

#[test]
fn a_map_runs_two_calls_at_once_and_answers_in_order() {
    let out = "starts 5\nstarts 1\n5\n1\nstarts 3\nstarts 2\n3\n2\nafter\n";
    assert_eq!(printed(&mapped(&[5, 1, 3, 2], true)), out);
}

#[test]
fn an_unordered_map_answers_as_the_calls_end() {
    let out = "starts 5\nstarts 1\n1\nstarts 3\n3\nstarts 2\n5\n2\nafter\n";
    assert_eq!(printed(&mapped(&[5, 1, 3, 2], false)), out);
}

#[test]
fn a_call_that_fails_ends_the_map_and_stops_the_others() {
    let out = "starts -1\nstarts 9\nstopped\nstopped\n";
    let [stdout, stderr] = failed(&mapped(&[-1, 9, 4], true));
    assert_eq!(stderr, "line 10: unreachable: no\n");
    assert_eq!(stdout, out);
}

#[test]
fn an_actor_takes_the_messages_of_several_senders_as_they_come() {
    let mut b = Build::new();
    let actor = function(&mut b, "actor", |f, [inbox]| {
        for _ in 0..7 {
            let message = f.intrinsic(NEXT, &[inbox]);
            f.show(message);
        }
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let senders: Vec<SymbolId> = [("a", 3), ("b", 1), ("c", 2)]
        .into_iter()
        .map(|(name, ms)| {
            function(&mut b, "sender", |f, [inbox]| {
                sleep(f, ms);
                for n in 1..=2 {
                    let message = f.text(&format!("{name}{n}"));
                    f.intrinsic(SEND, &[inbox, message]);
                    sleep(f, 3);
                }
                f.unit();
            })
        })
        .collect();
    let program = block(b, |f, scope| {
        let inbox = inbox(f, 1);
        serve(f, [scope, inbox], actor, ended, &[inbox]);
        let tasks: Vec<Temp> = senders
            .iter()
            .map(|&sender| spawn(f, scope, sender, &[inbox]))
            .collect();
        for task in tasks {
            f.intrinsic("Task.await", &[task]);
        }
    });
    let out = "b1\nc1\na1\nb2\nc2\na2\nclosed\nended\nafter\n";
    assert_eq!(printed(&program), out);
}

/// A caller that puts its slot in an inbox and prints its answer.
fn caller(b: &mut Build) -> SymbolId {
    function(b, "caller", |f, [inbox]| {
        let slot = slot(f);
        f.intrinsic(SEND, &[inbox, slot]);
        for name in [WAIT, VALUE] {
            let answer = f.intrinsic(name, &[slot]);
            f.show(answer);
        }
        f.unit();
    })
}

#[test]
fn a_caller_waits_until_a_later_message_brings_its_answer() {
    let mut b = Build::new();
    let caller = caller(&mut b);
    let actor = function(&mut b, "actor", |f, [inbox]| {
        let call = f.intrinsic(NEXT, &[inbox]);
        say(f, "not yet");
        let change = f.intrinsic(NEXT, &[inbox]);
        say(f, "changed");
        let read = f.intrinsic(ANSWER, &[call, change]);
        f.show(read);
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let program = block(b, |f, scope| {
        let inbox = inbox(f, 1);
        serve(f, [scope, inbox], actor, ended, &[inbox]);
        let caller = spawn(f, scope, caller, &[inbox]);
        sleep(f, 5);
        let change = f.text("the change");
        f.intrinsic(SEND, &[inbox, change]);
        f.intrinsic("Task.await", &[caller]);
    });
    let out = "not yet\nchanged\nTrue\nended\nTrue\nthe change\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn an_actor_that_stops_refuses_the_callers_that_wait() {
    let mut b = Build::new();
    let caller = caller(&mut b);
    let actor = function(&mut b, "actor", |f, [inbox]| {
        let calls = [0; 2].map(|_| f.intrinsic(NEXT, &[inbox]));
        let last = f.intrinsic(NEXT, &[inbox]);
        f.show(last);
        for call in calls {
            let why = f.text("Stopped");
            f.intrinsic("actors/host.Slot.refuse", &[call, why]);
        }
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let program = block(b, |f, scope| {
        let inbox = inbox(f, 1);
        serve(f, [scope, inbox], actor, ended, &[inbox]);
        let callers = [0; 2].map(|_| spawn(f, scope, caller, &[inbox]));
        sleep(f, 1);
        f.intrinsic("actors/host.Inbox.close", &[inbox]);
        for caller in callers {
            f.intrinsic("Task.await", &[caller]);
        }
        let late = f.text("late");
        let open = f.intrinsic(SEND, &[inbox, late]);
        f.show(open);
    });
    let out = "closed\nended\nFalse\nStopped\nFalse\nStopped\nFalse\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_cancel_ends_each_kind_of_wait_and_takes_nothing() {
    for (wait, puts) in [
        (TAKE, false),
        (PUT, true),
        (NEXT, false),
        (SEND, true),
        (WAIT, false),
    ] {
        let mut b = Build::new();
        let clean = function(&mut b, "clean", |f, []| {
            sleep(f, 1);
            say(f, "cleaned");
            f.unit();
        });
        let waiter = function(&mut b, "waiter", |f, [on]| {
            f.defer(1, false, clean, &[]);
            match puts {
                true => {
                    let value = f.text("lost");
                    f.intrinsic(wait, &[on, value]);
                }
                false => {
                    f.intrinsic(wait, &[on]);
                }
            }
            say(f, "not reached");
            f.unit();
        });
        let program = block(b, |f, scope| {
            let on = match wait {
                TAKE | PUT => queue(f, 1),
                NEXT | SEND => inbox(f, 1),
                _ => slot(f),
            };
            let kept = f.text("kept");
            if puts {
                f.intrinsic(wait, &[on, kept]);
            }
            let task = spawn(f, scope, waiter, &[on]);
            sleep(f, 1);
            f.intrinsic("Task.cancel", &[task]);
            // The wait is over at once, though its task still cleans up.
            if [TAKE, NEXT].contains(&wait) {
                let put = if wait == TAKE { PUT } else { SEND };
                f.intrinsic(put, &[on, kept]);
            }
            let ended = f.intrinsic("Task.outcome", &[task]);
            f.show_debug(ended);
            if wait != WAIT {
                f.intrinsic(CLOSE, &[on]);
                takes(f, on, 2);
            }
        });
        let left = match wait {
            TAKE | PUT => "[kept]\n[]\n",
            NEXT | SEND => "kept\nclosed\n",
            _ => "",
        };
        let out = format!("cleaned\nCanceled\n{left}after\n");
        assert_eq!(printed(&program), out, "{wait}");
    }
}

#[test]
fn a_caller_that_leaves_stops_the_step_that_runs_for_it() {
    let mut b = Build::new();
    let clean = function(&mut b, "clean", |f, []| {
        say(f, "stopped");
        f.unit();
    });
    let long = function(&mut b, "long", |f, []| {
        f.defer(1, false, clean, &[]);
        sleep(f, 1_000);
        say(f, "not reached");
        f.unit();
    });
    let fails = function(&mut b, "fails", |f, []| {
        f.line = 5;
        f.unreachable("no");
        f.unit();
    });
    let answers = function(&mut b, "answers", |f, []| {
        let n = f.int(7);
        f.ret(n);
    });
    let actor = function(&mut b, "actor", |f, [left]| {
        let mut run = |slot, step| {
            let step = f.function(step, false, &[]);
            let ended = f.intrinsic("Slot.run", &[slot, step]);
            f.show_debug(ended);
        };
        // The second call finds that the caller has left.
        run(left, long);
        run(left, answers);
        let slot = slot(f);
        for step in [fails, answers] {
            let step = f.function(step, false, &[]);
            let ended = f.intrinsic("Slot.run", &[slot, step]);
            f.show_debug(ended);
        }
        f.unit();
    });
    let program = block(b, |f, scope| {
        let slot = slot(f);
        let actor = spawn(f, scope, actor, &[slot]);
        sleep(f, 1);
        let left = f.intrinsic("actors/host.Slot.withdraw?", &[slot]);
        f.show(left);
        f.intrinsic("Task.await", &[actor]);
    });
    let failure = "Failed(Trapped(\"line 5: unreachable: no\"))";
    let out = format!("False\nstopped\nCanceled\nCanceled\n{failure}\nCompleted(7)\nafter\n");
    assert_eq!(printed(&program), out);
}

#[test]
fn a_message_sent_for_later_comes_at_its_time_and_past_the_size() {
    let program = block(Build::new(), |f, _| {
        let inbox = inbox(f, 0);
        for (ms, text) in [(2, "late"), (1, "soon"), (1, "next"), (0, "now")] {
            let (time, text) = (milliseconds(f, ms), f.text(text));
            f.intrinsic("actors/host.Inbox.put_after", &[inbox, time, text]);
        }
        for _ in 0..4 {
            let message = f.intrinsic(NEXT, &[inbox]);
            f.show(message);
        }
        for ms in [1, 0] {
            let (time, text) = (milliseconds(f, ms), f.text("dropped"));
            f.intrinsic("actors/host.Inbox.put_after", &[inbox, time, text]);
            f.intrinsic("actors/host.Inbox.close", &[inbox]);
        }
        sleep(f, 2);
        let message = f.intrinsic(NEXT, &[inbox]);
        f.show(message);
    });
    assert_eq!(printed(&program), "now\nsoon\nnext\nlate\nclosed\nafter\n");
}

/// It waits for no room, and is for the actor even once it takes no more.
#[test]
fn what_is_handed_back_comes_before_a_message_that_waits_for_room() {
    let mut b = Build::new();
    let sender = function(&mut b, "sender", |f, [inbox]| {
        let message = f.text("waited");
        f.intrinsic(SEND, &[inbox, message]);
        f.unit();
    });
    let program = block(b, |f, scope| {
        let inbox = inbox(f, 1);
        let say = |f: &mut Body<'_>, how: &str, text: &str| {
            let message = f.text(text);
            f.intrinsic(how, &[inbox, message]);
        };
        let hand_back = "actors/host.Inbox.hand_back";
        say(f, SEND, "first");
        let sender = spawn(f, scope, sender, &[inbox]);
        sleep(f, 1);
        say(f, hand_back, "back");
        takes(f, inbox, 3);
        f.intrinsic("Task.await", &[sender]);
        say(f, SEND, "last");
        f.intrinsic("actors/host.Inbox.close", &[inbox]);
        say(f, hand_back, "back later");
        takes(f, inbox, 3);
    });
    let out = "first\nback\nwaited\nlast\nback later\nclosed\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_call_that_no_actor_answers_is_reported() {
    let mut b = Build::new();
    let actor = function(&mut b, "actor", |f, [inbox]| {
        for _ in 0..2 {
            f.intrinsic(NEXT, &[inbox]);
        }
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let program = block(b, |f, scope| {
        let (inbox, slot) = (inbox(f, 1), slot(f));
        f.line = 3;
        serve(f, [scope, inbox], actor, ended, &[inbox]);
        f.intrinsic(SEND, &[inbox, slot]);
        f.line = 4;
        f.intrinsic(WAIT, &[slot]);
    });
    let report = "line 4: every task is waiting, so none can run again:\n  \
                  main waits for an actor to answer a call\n  \
                  the task spawned at :3 waits for a message to its actor\n";
    assert_eq!(failed(&program), ["ended\n", report]);
}

#[test]
fn the_programs_actors_end_after_its_tasks_the_last_started_first() {
    let mut b = Build::new();
    let actor = function(&mut b, "actor", |f, [inbox, name]| {
        for _ in 0..2 {
            let message = f.intrinsic(NEXT, &[inbox]);
            f.show_debug(message);
        }
        f.show(name);
        f.unit();
    });
    let ended = ended::<2>(&mut b);
    let sender = function(&mut b, "sender", |f, [inbox]| {
        sleep(f, 10);
        let message = f.text("sent");
        f.intrinsic(SEND, &[inbox, message]);
        f.unit();
    });
    function(&mut b, "main", |f, []| {
        let scope = f.intrinsic("startup.program_scope", &[]);
        for name in ["first", "last"] {
            let (inbox, name) = (inbox(f, 1), f.text(name));
            serve(f, [scope, inbox], actor, ended, &[inbox, name]);
            spawn(f, scope, sender, &[inbox]);
        }
        say(f, "main");
        f.unit();
    });
    let [sent, closed] = ["\"sent\"\n\"sent\"\n", "\"closed\"\n"];
    let out = format!("main\n{sent}{closed}last\nended\n{closed}first\nended\n");
    assert_eq!(printed(&b.program()), out);
}

#[test]
fn an_actors_own_tasks_end_with_it_and_it_starts_none_after() {
    let mut b = Build::new();
    let clean = function(&mut b, "clean", |f, []| {
        say(f, "helper canceled");
        f.unit();
    });
    let helper = function(&mut b, "helper", |f, []| {
        f.defer(1, true, clean, &[]);
        sleep(f, 1_000);
        f.unit();
    });
    let actor = function(&mut b, "actor", |f, [inbox]| {
        f.intrinsic(NEXT, &[inbox]);
        say(f, "closed");
        f.unit();
    });
    let ended = ended::<1>(&mut b);
    let program = block(b, |f, scope| {
        let inbox = inbox(f, 1);
        serve(f, [scope, inbox], actor, ended, &[inbox]);
        let own = f.intrinsic("concurrency.ConcurrentScope.of_actor", &[inbox]);
        spawn(f, own, helper, &[]);
        sleep(f, 1);
        f.intrinsic("actors/host.Inbox.close", &[inbox]);
        sleep(f, 1);
        let late = spawn(f, own, helper, &[]);
        let late = f.intrinsic("Task.outcome", &[late]);
        f.show_debug(late);
    });
    let out = "closed\nended\nhelper canceled\nCanceled\nafter\n";
    assert_eq!(printed(&program), out);
}

#[test]
fn a_queue_of_a_size_below_none_fails() {
    let program = block(Build::new(), |f, _| {
        f.line = 6;
        queue(f, -1);
    });
    let report = "line 6: Queue.new: a capacity of -1 values\n";
    assert_eq!(failed(&program), ["", report]);
}

#[test]
fn the_monotonic_clock_counts_the_time_that_passed() {
    let program = block(Build::new(), |f, _| {
        sleep(f, 3);
        let now = f.intrinsic("instant.Monotonic.now", &[]);
        f.show_debug(now);
    });
    let (stdout, ended, _) = outcome(&program);
    assert_eq!(ended, Outcome::Exited(0));
    assert_eq!(stdout, "Monotonic(3000000)\nafter\n");
}
