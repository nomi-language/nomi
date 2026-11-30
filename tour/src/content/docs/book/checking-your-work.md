---
title: "13. Checking your work"
description: "Learn Programming with Nomi, chapter 13: write tests, small checks in the program that the computer runs for you, and see one fail."
next: false
---

So far you have checked a function by looking at the picture, or by
printing a value with `dbg` and reading it. In this chapter you write the
check down in the program, and the computer runs it for you every time.
Such a check is called a **test**.

## A first test

The program below has the clock and `is_day` from chapter 12, and under
them three tests. It draws nothing. Read the report under it.

```nomi-run
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

test "noon is day"
    assert is_day(120)
end

test "midnight is not day"
    assert not is_day(0)
end

test "the day starts at six"
    assert hour(60) == 6
    assert is_day(60)
end
```
<!-- expect
ok noon is day
ok midnight is not day
ok the day starts at six
test result: ok. 3 passed, 0 failed
-->

The report has a line for each test, with `ok` in front of the ones that
passed, and a last line that counts them.

### What a test says

A test starts with the word `test` and a name in quotes, and closes with
`end`. The name is for you: it says what the test checks.

Inside is one line or more that starts with `assert`. After `assert`
comes a question, as in chapter 11, and the test passes only if every
answer is `True`.

- `assert is_day(120)` says that tick 120, which is noon, must be day.
- `assert not is_day(0)` says that tick 0, midnight, must not be.
- `assert hour(60) == 6` says that tick 60 must be hour 6.

A test does not change what the program does. It only says what you
expect, in a form the computer can check.

## Change it

The program below is the same one. A test earns its place when something
goes wrong, so break `is_day` and watch.

1. In `is_day`, change `>= 6` to `> 6`. A moment after you stop typing,
   the page runs the tests again. The third test now says `FAIL`, and
   under it are the line of the `assert` that was not true and the
   `assert` itself.
2. Read which one failed: `assert is_day(60)`. With `> 6`, hour 6 is no
   longer day, and the test caught it.
3. Change `> 6` back to `>= 6`. All three pass again.

```nomi-run
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

test "noon is day"
    assert is_day(120)
end

test "midnight is not day"
    assert not is_day(0)
end

test "the day starts at six"
    assert hour(60) == 6
    assert is_day(60)
end
```
<!-- expect
ok noon is day
ok midnight is not day
ok the day starts at six
test result: ok. 3 passed, 0 failed
-->

The mistake was one sign, at the edge where night turns into day. The
picture would have looked right for most of the day. The test looked at
the edge.

## Predict it

An `assert` passes exactly when its question is `True`. This program
prints the answers to three questions. Decide which of them would pass as
an `assert`, then press **Show me**.

```nomi-run predict
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

fn main()
    dbg is_day(60)
    dbg is_day(180)
    dbg hour(239) == 23
end
```
<!-- expect
dbg line 10: is_day(60) = True
dbg line 11: is_day(180) = False
dbg line 12: hour(239) == 23 = True
-->

The answers are `True`, `False` and `True`. So `assert is_day(60)` and
`assert hour(239) == 23` would pass, and `assert is_day(180)` would fail:
tick 180 is hour 18, and the day ends before 18.

## Your turn

These two tasks are checked by tests, not by a picture. Press **Check**
to run them.

### An evening

`is_evening` should be `True` from hour 18 up to hour 21, and `False` at
every other hour. It is wrong for part of the night. Fix it until all
three tests pass.

```nomi-run lesson
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_evening(tick: Int) -> Bool
    hour(tick) >= 18
end

// The checks below run when you press Check. You don't need to change them.
test "hour 19 is evening"
    assert is_evening(190)
end

test "the afternoon is not evening"
    assert not is_evening(150)
end

test "hour 23 is night, not evening"
    assert not is_evening(230)
end
```

```nomi-hint
Press Check and read which test fails. Hour 23 counts as evening now, because the function asks only one question. An evening has a start and an end.
```

```nomi-hint
Add the second question with and: the hour must also be less than 22.
```

```nomi-solution
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_evening(tick: Int) -> Bool
    hour(tick) >= 18 and hour(tick) < 22
end

// The checks below run when you press Check. You don't need to change them.
test "hour 19 is evening"
    assert is_evening(190)
end

test "the afternoon is not evening"
    assert not is_evening(150)
end

test "hour 23 is night, not evening"
    assert not is_evening(230)
end
```

### A test that catches a mistake

The `is_night` in the program below is right. The page also holds a second
copy of it, which you cannot see, with a mistake in it. Your job is to
write a test that tells the two apart.

**Check** runs your tests on both copies:

- On the one below, every test must pass.
- On the hidden one, at least one test must fail.

The test that is already there passes on both, so it would not notice the
mistake. Add one that does.

```nomi-run lesson
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_night(tick: Int) -> Bool
    hour(tick) < 6 or hour(tick) >= 18
end

// Write your tests below. Check runs them on this is_night and on one with a mistake.
test "noon is not night"
    assert not is_night(120)
end
```

```nomi-hint
The test here only checks an hour that is not night. A broken is_night might say False for every hour and still pass it. Check an hour that is night.
```

```nomi-bug
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_night(tick: Int) -> Bool
    hour(tick) < 6 and hour(tick) >= 18
end
```

```nomi-solution
fn hour(tick: Int) -> Int
    tick / 10 % 24
end

fn is_night(tick: Int) -> Bool
    hour(tick) < 6 or hour(tick) >= 18
end

// Write your tests below. Check runs them on this is_night and on one with a mistake.
test "noon is not night"
    assert not is_night(120)
end

test "midnight and the evening are night"
    assert is_night(0)
    assert is_night(200)
end
```

## What you learned

- A **test** is a check written in the program: the word `test`, a name,
  and lines that start with `assert`.
- An `assert` passes when its question is `True`. A test passes when all
  of its asserts do.
- The report says `ok` or `FAIL` for each test, and for a failure it
  shows the `assert` that was not true.
- A test is worth the most at an edge, where the answer changes.
- A good test can fail. One that passes whatever the function does
  checks nothing.

Chapter 14, A thing with parts, comes next. In it one value holds a place
and a size together. It is not written yet.
