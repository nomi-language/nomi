use nomi_image::{ArithOp, Ctl, IterDomain, IterOp, MakeKind, Temp, ValShape};

use crate::concurrency::tests::{printed, say, sleep};
use crate::testing::{operands, Body, Build};

/// A Vector of one Int, which only the temporary holds.
fn one(f: &mut Body<'_>, n: i64) -> Temp {
    let n = f.int(n);
    f.collection(MakeKind::Vector, &[n])
}

/// `xs` with an Int after its last, in place when it can be.
fn push(f: &mut Body<'_>, xs: Temp, n: i64) -> Temp {
    let n = f.int(n);
    f.intrinsic("Vector.push", &[xs, n])
}

#[test]
fn a_value_that_the_next_pass_reads_stays() {
    let mut b = Build::new();
    let count = b.symbol("count");
    let id = b.func(count, 2, false, |f| {
        let (xs, n) = (Temp(1), Temp(2));
        let left = f.temp();
        f.set(left, n);
        let top = f.again();
        let zero = f.int(0);
        let more = f.less(zero, left);
        let done = f.branch(more);
        let longer = push(f, xs, 9);
        f.show(longer);
        let one = f.int(1);
        let less = f.arith(ArithOp::Sub, left, one);
        f.set(left, less);
        f.jump(top);
        f.otherwise(done);
        f.ret(xs);
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let (xs, three) = (one(f, 1), f.int(3));
        let xs = f.call(count, &[xs, three]);
        f.show(xs);
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, id);
    // The Vector is the cell 1 and the count is the cell 3.
    assert_eq!(marked[0], "2! 3");
    assert_eq!(marked[1], "c 3 4 4!");
    assert!(marked[2].starts_with("1 c "), "{marked:?}");
    assert_eq!(marked[3], "1!");
    let pass = "Vector[1, 9]\n".repeat(3);
    assert_eq!(printed(&program), format!("{pass}Vector[1]\n"));
}

#[test]
fn a_value_that_one_branch_reads_is_given_away_there() {
    let mut b = Build::new();
    let either = b.symbol("either");
    let id = b.func(either, 2, false, |f| {
        let (xs, which) = (Temp(1), Temp(2));
        let other = f.branch(which);
        let longer = push(f, xs, 2);
        f.ret(longer);
        f.otherwise(other);
        let twice = push(f, xs, 3);
        let both = f.intrinsic("Vector.concat", &[xs, twice]);
        f.ret(both);
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        for which in [true, false] {
            let (xs, which) = (one(f, 1), f.bool(which));
            let answer = f.call(either, &[xs, which]);
            f.show(answer);
        }
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, id);
    assert_eq!(marked, ["2!", "1! c 3 3!", "1 c 4 1! 4! 5 5!"]);
    assert_eq!(printed(&program), "Vector[1, 2]\nVector[1, 1, 3]\n");
}

#[test]
fn a_value_read_twice_in_one_step_goes_with_the_later_read() {
    let mut b = Build::new();
    let double = b.symbol("double");
    let id = b.func(double, 1, false, |f| {
        let both = f.intrinsic("Vector.concat", &[Temp(1), Temp(1)]);
        f.ret(both);
    });
    let ty = b.symbol("m.Pair");
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let xs = one(f, 1);
        let twice = f.call(double, &[xs]);
        f.show(twice);
        let pair = f.structure(ty, &["left", "right"], &[twice, twice]);
        let left = f.field(pair, "left");
        let left = push(f, left, 2);
        f.show(left);
        f.show_debug(pair);
        f.unit();
    });
    let program = b.program();
    assert_eq!(operands(&program, id), ["1 1! 2 2!"]);
    let pair = "Pair{left: Vector[1, 1], right: Vector[1, 1]}";
    let want = format!("Vector[1, 1]\nVector[1, 1, 2]\n{pair}\n");
    assert_eq!(printed(&program), want);
}

/// A program that folds `[1, 2, 3]` into a Vector, with a function that
/// answers `ctl` and nothing else for the 2.
fn folds(ctl: Ctl, signaled: bool) -> Build {
    let mut b = Build::new();
    let adds = b.symbol("adds");
    b.func(adds, 2, false, |f| {
        let (state, item) = (Temp(1), Temp(2));
        let two = f.int(2);
        let is_two = f.equal(ValShape::Int, item, two);
        let others = f.branch(is_two);
        f.answer(ctl, None);
        f.otherwise(others);
        let longer = f.intrinsic("Vector.push", &[state, item]);
        f.ret(longer);
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let items = [1, 2, 3].map(|n| f.int(n));
        let items = f.list(&items);
        let items = f.iter(IterOp::View, IterDomain::List, &[items]);
        let (state, adds) = (one(f, 0), f.function(adds, false, &[]));
        let args = [items, state, adds];
        let made = match signaled {
            true => f.signaled(IterOp::Reduce, &args),
            false => f.iter(IterOp::Reduce, IterDomain::Seq, &args),
        };
        f.show(made);
        f.unit();
    });
    b
}

#[test]
fn a_reduce_goes_on_with_its_state_after_a_continue_or_a_break() {
    for (ctl, want) in [
        (Ctl::Skip, "Vector[0, 1, 3]\n"),
        (Ctl::Stop, "Vector[0, 1]\n"),
    ] {
        assert_eq!(printed(&folds(ctl, true).program()), want);
    }
}

#[test]
#[should_panic(expected = "a signal where none can come")]
fn a_reduce_that_gave_its_state_away_refuses_a_signal() {
    printed(&folds(Ctl::Skip, false).program());
}

#[test]
fn a_closure_holds_its_own_captures() {
    let mut b = Build::new();
    let longer = b.symbol("longer");
    b.func(longer, 1, false, |f| {
        let xs = push(f, Temp(1), 2);
        f.ret(xs);
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let xs = one(f, 1);
        let closure = f.function(longer, false, &[xs]);
        let mine = push(f, xs, 3);
        // The second call reads the capture that the first changed.
        for _ in 0..2 {
            let theirs = f.indirect(closure, &[]);
            f.show(theirs);
        }
        f.show(mine);
        f.unit();
    });
    let want = "Vector[1, 2]\nVector[1, 2]\nVector[1, 3]\n";
    assert_eq!(printed(&b.program()), want);
}

#[test]
fn a_deferred_call_holds_its_own_arguments() {
    let mut b = Build::new();
    let shows = b.symbol("shows");
    b.func(shows, 1, false, |f| {
        f.show(Temp(1));
        f.unit();
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let xs = one(f, 1);
        f.defer(1, false, shows, &[xs]);
        let longer = push(f, xs, 2);
        f.show(longer);
        f.run_defer(1);
        f.unit();
    });
    assert_eq!(printed(&b.program()), "Vector[1, 2]\nVector[1]\n");
}

#[test]
fn the_cleanup_of_a_canceled_task_has_its_values() {
    let mut b = Build::new();
    let [shows, waits] = ["shows", "waits"].map(|n| b.symbol(n));
    b.func(shows, 1, false, |f| {
        sleep(f, 1);
        f.show(Temp(1));
        f.unit();
    });
    let id = b.func(waits, 1, false, |f| {
        let xs = Temp(1);
        f.defer(1, false, shows, &[xs]);
        let longer = push(f, xs, 2);
        f.defer(2, false, shows, &[longer]);
        sleep(f, 1_000);
        // The cancel comes in the sleep, so nothing takes this one.
        let more = push(f, longer, 3);
        f.show(more);
        f.unit();
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let scope = f.block(1);
        let xs = one(f, 1);
        let body = f.function(waits, false, &[xs]);
        let task = f.intrinsic("Task.spawn", &[scope, body]);
        sleep(f, 1);
        f.intrinsic("Task.cancel", &[task]);
        f.intrinsic("Task.outcome", &[task]);
        f.show(xs);
        f.run_defer(1);
        say(f, "after");
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, id);
    assert!(marked[0].starts_with("1 1! c 2 2 "), "{marked:?}");
    let want = "Vector[1, 2]\nVector[1]\nVector[1]\nafter\n";
    assert_eq!(printed(&program), want);
}
