---
title: No Runtime Errors, and What That Means
description: What a Nomi program cannot do wrong while it runs, how a run can still stop, and how that compares with other languages.
---

The failures that end programs in most languages do not compile in Nomi. A
program stops only where its source says it may, or at a limit such as running
out of memory. This page collects those rules in one place.

## What the compiler rules out

Each of these fails to compile, or gives a value instead of stopping:

- **No null.** A value that may be missing is an
  [`Option`](/tour/pattern-matching/#optiont-and-resultt-e), and the program must say
  what happens when it is.
- **No missed case.** A [`case`](/tour/pattern-matching/) covers every value its
  subject can take.
- **No division by zero.** `/` and `Int.remainder` take a divisor that the
  compiler knows is not zero
  ([Dividing by a variable](/tour/scalars-and-strings/#dividing-by-a-variable)).
- **No index past the end.** A lookup that can miss, such as `Vector.get` or
  `Map.get`, returns an `Option` ([Collections](/tour/collections/)). A slice stops at
  the collection's ends.
- **No integer overflow.** An `Int` holds a whole number of any size.
- **No value that breaks its type's rule.** A type can carry a rule, such as a
  `Port` that is between 1 and 65535. A literal is checked when the program
  is compiled, and any other value goes through a check that returns an
  `Option`. A function that takes a `Port` never has to check it again
  ([Validated Types & Subtypes](/tour/validated-types-and-subtypes/#subtypes)).
- **No error dropped by accident.** A function that can fail returns a
  [`Result`](/tour/pattern-matching/#optiont-and-resultt-e), and a `Result` that
  nothing uses does not compile.
- **No shared memory that changes.** Values never change, so two tasks cannot
  race to write one.
- **No hang or crash from calling an actor that has stopped.** The call
  returns an `Err`
  ([When a call goes wrong](/tour/shared-state/#when-a-call-goes-wrong)).

The compiler follows the checks in your code, so a check is usually all it needs:

```nomi-run
fn main()
    dbg average(17, 4)
    dbg average(17, 0)
    dbg divisors(12)
end

fn average(total: Int, count: Int) -> Option<Int>
    if count == 0 then return None
    Some(total / count)
end

fn divisors(n: Int) -> List<Int>
    1..=n
    |> Iter.filter(fn d -> Int.remainder(n, d) == 0)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 2: average(17, 4) = Some(4)
dbg line 3: average(17, 0) = None
dbg line 4: divisors(12) = [1, 2, 3, 4, 6, 12]
-->

`divisors` needs no check. Its `d` comes from `1..=n`, so the compiler knows it
is not zero.

Without the check, `average` does not compile:

```nomi-run error
fn main()
    dbg average(17, 4)
end

fn average(total: Int, count: Int) -> Int
    total / count
end
```
<!-- expect
main.nomi:6:13: `/` divides by a NonZeroInt; `count` is an Int
main.nomi:6:13: help: check it first (`if count == 0 then ...`) or take a NonZeroInt
-->

## Where a run can still stop

A **trap** stops the task it happens in, with a message that names the line. No
code in that task can catch it. In `main` it ends the program with status 1. In a
spawned task, it is how the task ended, and the code that waits for the task
decides what to do. An [actor](/tour/shared-state/) goes on after a function that
traps, with the state it had before.

### Where your code says so

A program traps where it asks to:

- at a [`must`](/tour/pattern-matching/#calls-that-cannot-fail) on a `None` or an
  `Err`;
- at an [`unreachable`](/tour/functions-and-lambdas/#code-that-cannot-be-reached) or a
  [`todo`](/tour/functions-and-lambdas/#unwritten-code) that it reaches;
- at a `Task.await` of a task that trapped or was canceled. `Task.outcome` waits
  the same way and returns how the task ended as a value
  ([When a task fails](/tour/tasks/#it-traps)).

```nomi-run error
fn main()
    dbg must half(10)
    dbg must half(3)
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("${n} is odd")
    end
end
```
<!-- expect
dbg line 2: must half(10) = 5
line 3: `half(3)` failed: 3 is odd
-->

Write `must` where you know a fact the types cannot see, such as a key that came
from the map itself. Each of these places is a word in the source, so you can
search for them.

### Limits

A run also stops at a limit. The two you are most likely to meet are memory and
depth: a program may make 100,000 nested calls, and a
[tail call](/tour/iteration-and-loops/#recursion-and-tail-calls) does not count as
one. A third is a loop over an iterator that never ends, which is a compile error
when the whole pipeline is written in one place, and stops the run when it isn't.
A fourth is a deadlock: when every task of a program waits for another, the run
stops and says what each one waits for
([Deadlock](/spec/concurrency/#deadlock)).

```nomi-run error
fn main()
    dbg depth(1_000)
    dbg depth(200_000)
end

fn depth(n: Int) -> Int
    if n == 0 then 0 else 1 + depth(n - 1)
end
```
<!-- expect
dbg line 2: depth(1_000) = 1000
line 7: stack overflow: more than 100000 nested calls
-->

The spec [lists every limit](/spec/failure/#traps-option-and-result). A program
that never finishes runs until something outside stops it.

## How that compares

Other languages draw these lines in other places:

| | Nomi | Elm | Gleam | Rust | Go |
| --- | --- | --- | --- | --- | --- |
| Divide by zero | Does not compile | Gives `0` | Gives `0` | Panics | Panics |
| Index past the end | `Option` | `Maybe` | No indexing | Panics | Panics |
| Integer overflow | Cannot happen | Target decides | Target decides | Panics or wraps | Wraps |
| A task panics | Awaiter traps | Typed error only | Linked process crashes | `join` gives `Err` | Program ends |

**Divide by zero.** This is integer division. Elm's `modBy 0 n` crashes.
Gleam's `int.divide` returns an `Error`. Go refuses a constant zero divisor
when it compiles.

**Index past the end.** Rust's `v[i]` panics, and its `get` returns an
`Option`.

**Integer overflow.** Elm's integers are exact within 32 bits, and past that
the compilation target decides. Gleam's are any size on Erlang and 64-bit
floats on JavaScript. Rust panics in a debug build and wraps in a release
build.

**A task panics.** In Nomi a task that returns an `Err` has not failed, since
that is its result. A task fails when it traps. `Task.await` passes the trap on
to the code that awaits, as a call passes one on to its caller, and
`Task.outcome` gives it as a value instead
([When a task traps](/tour/tasks/#it-traps)). An Elm `Task` fails only with a typed
error, which is a Nomi task that returns an `Err`. Gleam's `process.spawn`
links a process to its parent, and `process.spawn_unlinked` does not.

This is the last page on the language. The Libraries pages are next. They
show the standard library at work, starting with
[Input & Output](/tour/input-and-output/). The [Standard Library](/std/)
reference covers every module.
