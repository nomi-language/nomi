use nomi_image::{ArithOp, Ctl, IterDomain, IterOp, MakeKind, Temp, ValShape};
use nomi_rt::Shared;

use crate::concurrency::tests::{failed, printed, say, sleep};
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
    // The branch asks the comparison itself.
    assert_eq!(marked[1], "c 3");
    assert!(marked[2].starts_with("1 c "), "{marked:?}");
    assert_eq!(marked[3], "1!");
    let pass = "Vector[1, 9]\n".repeat(3);
    assert_eq!(printed(&program), format!("{pass}Vector[1]\n"));
}

/// Nothing is changed in place when no step takes a value out of its cell.
#[test]
fn a_program_that_copies_takes_no_value() {
    let mut b = Build::new();
    let main = b.symbol("main");
    let id = b.func(main, 0, false, |f| {
        let xs = one(f, 1);
        let longer = push(f, xs, 9);
        f.show(longer);
        f.unit();
    });
    let mut program = b.program();
    assert!(operands(&program, id).concat().contains('!'));
    Shared::get_mut(&mut program).unwrap().copies = true;
    assert!(!operands(&program, id).concat().contains('!'));
    assert_eq!(printed(&program), "Vector[1, 9]\n");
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

/// `{..p, xs: Vector.push(p.xs, 9)}` in the function `grow`, with what
/// `before` does ahead of the push and `after` ahead of the update. Both are
/// given the record.
fn grows(
    b: &mut Build,
    before: impl FnOnce(&mut Body<'_>, Temp),
    after: impl FnOnce(&mut Body<'_>, Temp),
) -> [nomi_image::SymbolId; 2] {
    let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
    b.func(grow, 1, false, |f| {
        let p = Temp(1);
        let xs = f.field(p, "xs");
        before(f, p);
        let longer = push(f, xs, 9);
        after(f, p);
        let answer = f.update(p, &["xs"], &[longer]);
        f.ret(answer);
    });
    [ty, grow]
}

/// The linked code of the first function `b` defines, and what a `main`
/// prints that grows a `P` twice: one that nothing else holds, and one that
/// it shows again afterwards.
fn grown(mut b: Build, [ty, grow]: [nomi_image::SymbolId; 2]) -> (String, String) {
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        for held in [false, true] {
            let (xs, n) = (one(f, 1), f.int(5));
            let p = f.structure(ty, &["n", "xs"], &[n, xs]);
            let longer = f.call(grow, &[p]);
            f.show_debug(longer);
            if held {
                f.show_debug(p);
            }
        }
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, nomi_image::FuncId(0));
    (marked.join("; "), printed(&program))
}

const GROWN: &str = "P{n: 5, xs: Vector[1, 9]}\n";
const KEPT: &str = "P{n: 5, xs: Vector[1]}\n";

#[test]
fn an_update_computed_from_the_field_it_replaces_takes_the_field() {
    let mut b = Build::new();
    let names = grows(&mut b, |_, _| {}, |_, _| {});
    let (marked, printed) = grown(b, names);
    assert_eq!(marked, "takes 1 2 2! c 3 1! 3! 4 4!");
    assert_eq!(printed, format!("{GROWN}{GROWN}{KEPT}"));
}

#[test]
fn a_field_is_taken_after_what_reads_the_record_before() {
    let mut b = Build::new();
    let names = grows(&mut b, |f, p| f.show_debug(p), |_, _| {});
    let (marked, printed) = grown(b, names);
    assert!(marked.starts_with("1 "), "{marked}");
    assert!(marked.contains("takes 1 "), "{marked}");
    assert_eq!(printed, format!("{KEPT}{GROWN}{KEPT}{GROWN}{KEPT}"));
}

#[test]
fn a_field_stays_when_the_whole_record_is_read_before_the_update() {
    type Reads = fn(&mut Body<'_>, Temp);
    let reads: [Reads; 3] = [
        |f, p| f.show_debug(p),
        |f, p| {
            f.list(&[p]);
        },
        |f, p| {
            f.field(p, "xs");
        },
    ];
    for (i, read) in reads.into_iter().enumerate() {
        let mut b = Build::new();
        let names = grows(&mut b, |_, _| {}, read);
        let (marked, printed) = grown(b, names);
        // The third reads the field a second time, and that one takes it.
        assert!(marked.starts_with("1 2 "), "{marked}");
        assert_eq!(marked.contains("takes"), i == 2, "{marked}");
        let shown = if i == 0 { KEPT } else { "" };
        assert_eq!(printed, format!("{shown}{GROWN}{shown}{GROWN}{KEPT}"));
    }
}

#[test]
fn a_field_that_no_update_replaces_is_read_beside_the_one_taken() {
    let mut b = Build::new();
    let read = |f: &mut Body<'_>, p| {
        let n = f.field(p, "n");
        f.show(n);
    };
    let names = grows(&mut b, |_, _| {}, read);
    let (marked, printed) = grown(b, names);
    assert!(marked.starts_with("takes 1 "), "{marked}");
    assert_eq!(printed, format!("5\n{GROWN}5\n{GROWN}{KEPT}"));
}

#[test]
fn a_field_that_is_read_after_the_update_stays() {
    let mut b = Build::new();
    let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
    b.func(grow, 1, false, |f| {
        let p = Temp(1);
        let xs = f.field(p, "xs");
        let longer = push(f, xs, 9);
        let answer = f.update(p, &["xs"], &[longer]);
        let had = f.field(p, "xs");
        f.show(had);
        f.ret(answer);
    });
    let (marked, printed) = grown(b, [ty, grow]);
    assert!(!marked.contains("takes"), "{marked}");
    let had = "Vector[1]\n";
    assert_eq!(printed, format!("{had}{GROWN}{had}{GROWN}{KEPT}"));
}

/// The update is on one path. The other reads the field again.
#[test]
fn a_field_stays_when_one_path_reads_it_again() {
    for again in [false, true] {
        let mut b = Build::new();
        let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
        b.func(grow, 1, false, |f| {
            let p = Temp(1);
            let xs = f.field(p, "xs");
            let longer = push(f, xs, 9);
            let (n, five) = (f.field(p, "n"), f.int(5));
            let same = f.equal(ValShape::Int, n, five);
            let other = f.branch(same);
            let answer = f.update(p, &["xs"], &[longer]);
            f.ret(answer);
            f.otherwise(other);
            let answer = if again { f.field(p, "xs") } else { longer };
            f.ret(answer);
        });
        let (marked, printed) = grown(b, [ty, grow]);
        assert_eq!(marked.starts_with("takes 1 "), !again, "{marked}");
        assert_eq!(printed, format!("{GROWN}{GROWN}{KEPT}"));
    }
}

/// Each pass of a loop updates the record that the last one made.
#[test]
fn a_loop_takes_the_field_in_each_pass() {
    let mut b = Build::new();
    let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
    b.func(grow, 1, false, |f| {
        let p = f.temp();
        f.set(p, Temp(1));
        let left = f.temp();
        let two = f.int(2);
        f.set(left, two);
        let top = f.again();
        let zero = f.int(0);
        let more = f.less(zero, left);
        let done = f.branch(more);
        let xs = f.field(p, "xs");
        let longer = push(f, xs, 9);
        let next = f.update(p, &["xs"], &[longer]);
        f.set(p, next);
        let one = f.int(1);
        let less = f.arith(ArithOp::Sub, left, one);
        f.set(left, less);
        f.jump(top);
        f.otherwise(done);
        f.ret(p);
    });
    let (marked, printed) = grown(b, [ty, grow]);
    assert!(marked.contains("takes"), "{marked}");
    let grown = "P{n: 5, xs: Vector[1, 9, 9]}\n";
    assert_eq!(printed, format!("{grown}{grown}{KEPT}"));
}

/// A deferred call and a closure hold the record before the field would be
/// taken, so it is not, and the call that computes the new value fails.
#[test]
fn a_fault_between_the_two_leaves_what_others_hold_whole() {
    let mut b = Build::new();
    let [shows, fails] = ["shows", "fails"].map(|n| b.symbol(n));
    b.func(shows, 1, false, |f| {
        f.show_debug(Temp(1));
        f.unit();
    });
    b.func(fails, 1, false, |f| {
        f.line = 3;
        f.show(Temp(1));
        f.unreachable("no");
        f.unit();
    });
    let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
    let id = b.func(grow, 1, false, |f| {
        let p = Temp(1);
        f.defer(1, false, shows, &[p]);
        let closure = f.function(shows, false, &[p]);
        let xs = f.field(p, "xs");
        let longer = push(f, xs, 9);
        f.indirect(closure, &[]);
        let longer = f.call(fails, &[longer]);
        let answer = f.update(p, &["xs"], &[longer]);
        f.ret(answer);
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let (xs, n) = (one(f, 1), f.int(5));
        let p = f.structure(ty, &["n", "xs"], &[n, xs]);
        f.call(grow, &[p]);
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, id);
    assert!(marked[0].contains("takes 1 "), "{marked:?}");
    let [stdout, stderr] = failed(&program);
    assert_eq!(stdout, format!("{KEPT}Vector[1, 9]\n{KEPT}"));
    assert!(stderr.contains("unreachable: no"), "{stderr}");
}

/// Two tasks grow one record, and each waits between the read and the
/// update while the other and `main` run.
#[test]
fn a_task_that_waits_between_the_two_shows_others_the_whole_record() {
    let mut b = Build::new();
    let slow = b.symbol("slow");
    b.func(slow, 1, false, |f| {
        sleep(f, 2);
        f.ret(Temp(1));
    });
    let [ty, grow] = ["m.P", "grow"].map(|n| b.symbol(n));
    let id = b.func(grow, 1, false, |f| {
        let p = Temp(1);
        let xs = f.field(p, "xs");
        let longer = push(f, xs, 9);
        let longer = f.call(slow, &[longer]);
        let answer = f.update(p, &["xs"], &[longer]);
        f.show_debug(answer);
        f.unit();
    });
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        let scope = f.block(1);
        let (xs, n) = (one(f, 1), f.int(5));
        let p = f.structure(ty, &["n", "xs"], &[n, xs]);
        let body = f.function(grow, false, &[p]);
        let tasks = [0; 2].map(|_| f.intrinsic("Task.spawn", &[scope, body]));
        sleep(f, 1);
        f.show_debug(p);
        for task in tasks {
            f.intrinsic("Task.outcome", &[task]);
        }
        f.show_debug(p);
        f.run_defer(1);
        f.unit();
    });
    let program = b.program();
    let marked = operands(&program, id);
    assert!(marked[0].starts_with("takes 1 "), "{marked:?}");
    assert_eq!(printed(&program), format!("{KEPT}{GROWN}{GROWN}{KEPT}"));
}

/// A `case` whose arms answer into one temporary ends with a step that fails.
/// The temporary has no value there, and nothing reads it.
#[test]
fn nothing_is_read_after_a_step_that_fails() {
    let mut b = Build::new();
    let mut picks = |name, fails: bool| {
        let sym = b.symbol(name);
        b.func(sym, 1, false, |f| {
            let answer = f.temp();
            let other = f.branch(Temp(1));
            // Written twice, so it has a cell.
            for n in [1, 2] {
                let n = f.int(n);
                f.set(answer, n);
            }
            let after = f.again();
            f.ret(answer);
            f.otherwise(other);
            if fails {
                f.unreachable("no arm");
            }
            f.jump(after);
        })
    };
    let (fails, goes_on) = (picks("fails", true), picks("goes_on", false));
    let program = b.program();
    assert!(!program.code(fails).unwrap().reads_unwritten);
    assert!(program.code(goes_on).unwrap().reads_unwritten);
}

/// A comparison is the branch's own only when the branch alone reads what it
/// answers and no impl can take part in it.
#[test]
fn a_branch_asks_the_comparison_that_only_it_reads() {
    let mut b = Build::new();
    let mut picks = |name, shape, again: bool| {
        let sym = b.symbol(name);
        b.func(sym, 2, false, |f| {
            let same = f.equal(shape, Temp(1), Temp(2));
            let other = f.branch(same);
            if again {
                f.show(same);
            }
            say(f, "same");
            f.unit();
            f.otherwise(other);
            say(f, "different");
            f.unit();
        });
        sym
    };
    let asked = picks("asked", ValShape::String, false);
    let read_twice = picks("read_twice", ValShape::String, true);
    let walks = picks("walks", ValShape::Container, false);
    let ids = [0, 1, 2].map(nomi_image::FuncId);
    let main = b.symbol("main");
    b.func(main, 0, false, |f| {
        for (x, y) in [("a", "a"), ("a", "b")] {
            for picks in [asked, read_twice] {
                let args = [f.text(x), f.text(y)];
                f.call(picks, &args);
            }
        }
        for n in [1, 2] {
            let args = [one(f, 1), one(f, n)];
            f.call(walks, &args);
        }
        f.unit();
    });
    let program = b.program();
    let first = ids.map(|id| operands(&program, id)[0].clone());
    assert_eq!(first, ["1! 2!", "1! 2! 3 3", "1! 2! 3 3!"]);
    let said = "same\nTrue\nsame\ndifferent\ndifferent\nsame\ndifferent\n";
    assert_eq!(printed(&program), said);
}
