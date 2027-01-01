//! A program with a region and the same one without, side by side.

use nomi_image::{ArithOp, BlockId, FuncId, IterDomain, IterOp, MakeKind, Temp, ValShape};
use nomi_rt::{Halt, Value};

use crate::limit;
use crate::testing::{stepped, Body, Build};

/// A function to run, the one that has the calls, the block that they end and
/// the functions that they call.
type Written = (FuncId, FuncId, BlockId, Vec<FuncId>);

/// How a run ended, every stack it had but for the repeats, and whether it was
/// ever in a region.
fn run(write: impl Fn(&mut Build) -> Written, inlined: bool) -> (String, Vec<String>, bool) {
    let mut b = Build::new();
    let (start, home, at, bodies) = write(&mut b);
    if inlined {
        b.inline(home, at, &bodies);
    }
    let program = b.program();
    let (mut stacks, mut within) = (Vec::new(), false);
    let ended = stepped(&program, start, Vec::new(), |run| {
        let stack = format!("{:?}", limit::called(&program, &run.stack));
        if !stacks.contains(&stack) {
            stacks.push(stack);
        }
        within |= run.stack.nomi().is_some_and(|at| at.region.is_some());
    });
    let ended = match ended {
        Ok(value) => format!("{value:?}"),
        Err(Halt::Fault(fault)) => fault.to_string(),
        Err(halt) => panic!("{halt:?}"),
    };
    (ended, stacks, within)
}

/// Runs both programs and checks that they come to the same places. Answers
/// how they end.
fn both(write: impl Fn(&mut Build) -> Written) -> String {
    let (ended, stacks, within) = run(&write, false);
    assert!(!within);
    let (other, others, within) = run(&write, true);
    assert!(within);
    assert_eq!(others, stacks);
    assert_eq!(other, ended);
    ended
}

fn viewed(f: &mut Body<'_>, items: &[Temp]) -> Temp {
    let items = f.list(items);
    f.iter(IterOp::View, IterDomain::List, &[items])
}

/// `start` calls `op` over `[1, 2, 3]` with the function `lambda` of these
/// parameters, which captures what `before` makes.
fn over(
    (op, params): (IterOp, u32),
    lambda: impl Fn(&mut Body<'_>),
    before: impl Fn(&mut Body<'_>) -> Vec<Temp>,
    after: impl Fn(&mut Body<'_>, Temp),
) -> impl Fn(&mut Build) -> Written {
    move |b| {
        let [body, start] = ["lambda", "start"].map(|name| b.symbol(name));
        let lambda = b.func(body, params, false, |f| {
            f.line = 20;
            lambda(f);
        });
        let start = b.func(start, 0, false, |f| {
            let captures = before(f);
            let items = [1, 2, 3].map(|n| f.int(n));
            let items = viewed(f, &items);
            let function = f.function(body, false, &captures);
            f.line = 10;
            let args = match op {
                IterOp::Reduce => vec![items, f.int(0), function],
                _ => vec![items, function],
            };
            let answer = f.iter(op, IterDomain::Seq, &args);
            f.again();
            f.line = 11;
            after(f, answer);
        });
        (start, start, BlockId(0), vec![lambda])
    }
}

#[test]
fn a_region_reads_what_its_lambda_captures() {
    let ended = both(over(
        (IterOp::Reduce, 3),
        |f| {
            let scaled = f.arith(ArithOp::Mul, Temp(2), Temp(3));
            f.line += 1;
            let total = f.arith(ArithOp::Add, Temp(1), scaled);
            f.ret(total);
        },
        |f| vec![f.int(10)],
        |f, answer| f.ret(answer),
    ));
    assert_eq!(ended, "60");
}

#[test]
fn a_fault_in_a_region_is_on_the_line_of_the_lambda() {
    let ended = both(over(
        (IterOp::Each, 1),
        |f| {
            f.line = 23;
            f.unreachable("here");
            f.unit();
        },
        |_| Vec::new(),
        |f, _| f.unit(),
    ));
    assert_eq!(ended, "line 23: unreachable: here");
}

/// The List is read by the lambda and after the loop, so the region takes it
/// at no read, and not where the run stops after one either.
#[test]
fn a_try_leaves_the_region_and_not_its_function() {
    let ended = both(over(
        (IterOp::GroupBy, 2),
        |f| {
            let two = f.int(2);
            let is_two = f.equal(ValShape::Int, Temp(1), two);
            let other = f.branch(is_two);
            let none = f.option(None);
            f.attempt(none, "none");
            let never = f.list(&[Temp(2)]);
            f.ret(never);
            f.otherwise(other);
            let some = f.option(Some(Temp(1)));
            f.attempt(some, "some");
            f.ret(some);
        },
        |f| {
            let one = f.int(1);
            vec![f.list(&[one])]
        },
        |f, groups| {
            let count = f.intrinsic("Map.size", &[groups]);
            f.ret(count);
        },
    ));
    assert_eq!(ended, "3");
}

#[test]
fn what_a_region_defers_runs_for_each_element() {
    let write = |b: &mut Build| {
        let says = b.symbol("says");
        b.func(says, 1, false, |f| {
            f.line = 30;
            let sum = f.arith(ArithOp::Add, Temp(1), Temp(1));
            f.ret(sum);
        });
        let lambda = move |f: &mut Body<'_>| {
            f.defer(1, false, says, &[Temp(1)]);
            f.line += 1;
            f.ret(Temp(1));
        };
        let none = |_: &mut Body<'_>| Vec::new();
        over((IterOp::Each, 1), lambda, none, |f, _| f.unit())(b)
    };
    both(write);
    let (_, stacks, _) = run(write, true);
    let deferred = stacks.iter().filter(|stack| stack.contains("says"));
    assert!(deferred.count() > 0);
}

/// The call replaces the region's frame, which stands on cells of its
/// function, and not those.
#[test]
fn a_tail_call_replaces_the_frame_of_a_region() {
    let ended = both(|b: &mut Build| {
        let adds = b.symbol("adds");
        b.func(adds, 3, false, |f| {
            f.line = 30;
            let sum = f.arith(ArithOp::Add, Temp(1), Temp(2));
            let sum = f.arith(ArithOp::Add, sum, Temp(3));
            f.ret(sum);
        });
        let lambda = move |f: &mut Body<'_>| f.tail(adds, &[Temp(2), Temp(1), Temp(3)]);
        let before = |f: &mut Body<'_>| vec![f.int(100)];
        let after = |f: &mut Body<'_>, answer| f.ret(answer);
        over((IterOp::Reduce, 3), lambda, before, after)(b)
    });
    assert_eq!(ended, "306");
}

/// `xs.map(fn x -> x * 2).reduce(0, fn total, x -> ys.reduce(total, ..))`
#[test]
fn a_region_holds_another_and_a_stage_has_its_own() {
    let write = |inner: bool| {
        move |b: &mut Build| {
            let [twice, adds, outer, start] =
                ["twice", "adds", "outer", "start"].map(|name| b.symbol(name));
            let twice_id = b.func(twice, 1, false, |f| {
                f.line = 20;
                let two = f.int(2);
                let twice = f.arith(ArithOp::Mul, Temp(1), two);
                f.ret(twice);
            });
            let adds_id = b.func(adds, 3, false, |f| {
                f.line = 30;
                let more = f.arith(ArithOp::Mul, Temp(2), Temp(3));
                let sum = f.arith(ArithOp::Add, Temp(1), more);
                f.ret(sum);
            });
            // (total, x, ys)
            let outer_id = b.func(outer, 3, false, |f| {
                f.line = 40;
                let adds = f.function(adds, false, &[Temp(2)]);
                let ys = f.iter(IterOp::View, IterDomain::List, &[Temp(3)]);
                let sum = f.iter(IterOp::Reduce, IterDomain::Seq, &[ys, Temp(1), adds]);
                f.again();
                f.line = 41;
                f.ret(sum);
            });
            if inner {
                b.inline(outer_id, BlockId(0), &[adds_id]);
            }
            let start = b.func(start, 0, false, |f| {
                let [xs, ys] = [[1, 2], [3, 4]].map(|items| {
                    let items = items.map(|n| f.int(n));
                    f.list(&items)
                });
                let zero = f.int(0);
                let xs = f.iter(IterOp::View, IterDomain::List, &[xs]);
                let twice = f.function(twice, false, &[]);
                let mapped = f.iter(IterOp::Map, IterDomain::Seq, &[xs, twice]);
                let outer = f.function(outer, false, &[ys]);
                let sum = f.iter(IterOp::Reduce, IterDomain::Seq, &[mapped, zero, outer]);
                f.again();
                let pair = f.collection(MakeKind::Tuple, &[sum, ys]);
                f.ret(pair);
            });
            (start, start, BlockId(0), vec![twice_id, outer_id])
        }
    };
    let alone = both(write(false));
    let (nested, stacks, _) = run(write(true), true);
    assert_eq!(nested, alone);
    assert_eq!(stacks, run(write(false), false).1);
}

#[test]
fn a_region_frees_what_it_made_before_the_next_element() {
    let mut b = Build::new();
    let lambda = |f: &mut Body<'_>| {
        // The List is only looked at, so it stays in its cell to the end.
        let made = f.list(&[Temp(1)]);
        f.equal(ValShape::Iface, made, made);
        f.unit();
    };
    let write = over((IterOp::Each, 1), lambda, |_| Vec::new(), |f, _| f.unit());
    let (start, home, at, bodies) = write(&mut b);
    b.inline(home, at, &bodies);
    let program = b.program();
    let mut left = false;
    let answer = stepped(&program, start, Vec::new(), |run| {
        let seen = run.stack.seen();
        let is_over = seen
            .iter()
            .filter(|seen| matches!(seen, crate::frame::Seen::Nomi(..)));
        if is_over.count() == 1 {
            let cells = run.stack.cells(0);
            let lists = cells
                .iter()
                .flatten()
                .filter(|x| matches!(x, Value::List(_)));
            left |= lists.count() > 1;
        }
    });
    assert!(answer.is_ok() && !left);
}

/// The compiler makes no such image.
#[test]
fn a_region_is_not_called_outside_its_function() {
    let mut b = Build::new();
    let other = b.symbol("other");
    let write = over(
        (IterOp::Each, 1),
        |f| f.unit(),
        |_| Vec::new(),
        |f, _| f.unit(),
    );
    let (_, home, at, bodies) = write(&mut b);
    b.inline(home, at, &bodies);
    let lambda = b.symbol_of(bodies[0]);
    let other = b.func(other, 0, false, |f| {
        let one = f.int(1);
        let items = viewed(f, &[one]);
        let function = f.function(lambda, false, &[]);
        f.iter(IterOp::Each, IterDomain::Seq, &[items, function]);
        f.unit();
    });
    match stepped(&b.program(), other, Vec::new(), |_| {}) {
        Err(halt) => {
            let said = format!("{halt:?}");
            assert!(
                said.contains("a region is called outside its function"),
                "{said}"
            );
        }
        Ok(answer) => panic!("want a refusal, got {answer:?}"),
    }
}
