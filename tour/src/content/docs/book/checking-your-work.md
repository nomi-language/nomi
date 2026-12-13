---
title: "12. Checking your work"
description: "Learn Programming with Nomi, chapter 12: write tests, small checks in the program that the computer runs for you, and see one fail."
---

So far you have checked a function by looking at the picture, or by
printing a value with `dbg` and reading it. In this chapter you write the
check down in the program, and the computer runs it for you every time.
Such a check is called a **test**. Nothing on the screen changes in this
chapter.

## A first test

The program below has `across`, `heading_right?` and `lap` from
[chapter 10](/book/decisions/), and under them three tests. It draws
nothing. Read the report under it.

```nomi-run
fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

test "the narwhal starts at the left, heading right"
    assert across(0) == -100
    assert heading_right?(0)
end

test "it turns back at the right edge"
    assert across(199) == 99
    assert not heading_right?(200)
    assert across(200) == 100
end

test "a lap later it starts again"
    assert across(400) == -100
    assert heading_right?(400)
end
```
<!-- expect
ok the narwhal starts at the left, heading right
ok it turns back at the right edge
ok a lap later it starts again
test result: ok. 3 passed, 0 failed
-->

The report has a line for each test, with `ok` in front of the ones that
passed, and a last line that counts them.

### What a test says

A test starts with the word `test` and a name in quotes, and closes with
`end`. The name is for you: it says what the test checks.

Inside is one line or more that starts with `assert`. After `assert` comes
a question, as in
[chapter 10](/book/decisions/#a-question-with-two-answers), and the test
passes only if every answer is `True`.

- `assert heading_right?(0)` says that at tick 0 the narwhal must be
  heading right.
- `assert not heading_right?(200)` says that at tick 200 it must not be.
- `assert across(0) == -100` says that at tick 0 it must be at -100.

A test changes nothing the program does. It says what you expect, in a
form the computer can check.

## Change it

The program below adds `swing` from [chapter 10](/book/decisions/),
`safe?` and `blinking?` from [chapter 11](/book/and-or-not/), and five
tests. `swing` is a good function to test: its answer is a number you
know at four moments. The last test checks
a "never". At tick 360 the remainder says blink, but the crab is out, so
`assert not blinking?(360)`.

A test earns its place when something goes wrong, so break
`heading_right?` and watch.

1. In `heading_right?`, change `< 200` to `<= 200`. A moment after you
   stop typing, the page runs the tests again. The second test now says
   `FAIL`, and under it are the line of the `assert` that was not true and
   the `assert` itself.
2. Read which one failed: `assert not heading_right?(200)`. With `<= 200`,
   the narwhal still heads right at tick 200, and the test caught it.
3. Change `<= 200` back to `< 200`. All eight pass again.

```nomi-run
fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and not safe?(tick)
end

test "the narwhal starts at the left, heading right"
    assert across(0) == -100
    assert heading_right?(0)
end

test "it turns back at the right edge"
    assert across(199) == 99
    assert not heading_right?(200)
    assert across(200) == 100
end

test "a lap later it starts again"
    assert across(400) == -100
    assert heading_right?(400)
end

test "the crab hides while the narwhal comes close"
    assert not safe?(100)
    assert not safe?(250)
end

test "the crab peeks out once the narwhal swims away past the middle"
    assert safe?(340)
end

test "the tail swings from one side to the other and back"
    assert swing(0) == -10
    assert swing(10) == 0
    assert swing(20) == 10
    assert swing(30) == 0
end

test "the swing starts again every 40 ticks"
    assert swing(40) == swing(0)
    assert swing(95) == swing(15)
end

test "the narwhal blinks, but never while the crab is out"
    assert blinking?(0)
    assert not blinking?(30)
    assert not blinking?(360)
end
```
<!-- expect
ok the narwhal starts at the left, heading right
ok it turns back at the right edge
ok a lap later it starts again
ok the crab hides while the narwhal comes close
ok the crab peeks out once the narwhal swims away past the middle
ok the tail swings from one side to the other and back
ok the swing starts again every 40 ticks
ok the narwhal blinks, but never while the crab is out
test result: ok. 8 passed, 0 failed
-->

The mistake was one sign, at the turn. The picture would have looked
right: one tick is too quick to see. The test looked at the edge.

## Predict it

This program prints the answers to three questions. Decide which of them
would pass as an `assert`, then press **Show me**.

```nomi-run predict
fn main()
    dbg heading_right?(199)
    dbg safe?(250)
    dbg across(300) == 0
end

fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
end
```
<!-- expect
dbg line 2: heading_right?(199) = True
dbg line 3: safe?(250) = False
dbg line 4: across(300) == 0 = True
-->

The answers are `True`, `False` and `True`. So
`assert heading_right?(199)` and `assert across(300) == 0` would pass, and
`assert safe?(250)` would fail: at tick 250 the narwhal is still right of
the middle.

## Your turn

These two are checked by tests, not by a picture. Press **Check** to run
them. A line that starts with `//` is a **comment**, a note the computer
skips.

### A tail that snaps back

`swing` should take the tail from -10 to 10 and back every 40 ticks. The
way back is wrong. Fix it until all three tests pass.

```nomi-run lesson
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        Int.to_float(step) - 30
    end
end

// The tests below run when you press Check. You don't need to change them.
test "the tail starts all the way to one side"
    assert swing(0) == -10
end

test "halfway, it is all the way to the other side"
    assert swing(20) == 10
end

test "then it swings back"
    assert swing(30) == 0
    assert swing(35) == -5
end
```

```nomi-hint
Press Check and read which tests fail. At tick 20 the tail should be at 10, but it is at -10. It snaps back, like the flick in chapter 9, and climbs again.
```

```nomi-hint
In the else branch the answer must go down as step grows. Take step away from 30, not 30 away from step.
```

```nomi-solution
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

// The tests below run when you press Check. You don't need to change them.
test "the tail starts all the way to one side"
    assert swing(0) == -10
end

test "halfway, it is all the way to the other side"
    assert swing(20) == 10
end

test "then it swings back"
    assert swing(30) == 0
    assert swing(35) == -5
end
```

### A test that is wrong

A test can be wrong too. In this program `heading_right?` is right: the
narwhal heads right for the first 200 ticks of each lap. One of the three tests says something else. Press **Check**,
read which test fails, and fix that test.

```nomi-run lesson
fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

// One of the tests below is wrong. Fix the test, not the function.
test "the narwhal heads right at the start"
    assert heading_right?(0)
end

test "at tick 200 it still heads right"
    assert heading_right?(200)
end

test "on the way back it heads left"
    assert not heading_right?(300)
end
```

```nomi-hint
The test that fails asks about tick 200. Work out lap(200), then ask whether it is less than 200.
```

```nomi-hint
lap(200) is 200, and 200 is not less than 200, so the narwhal turns at tick 200. Change the assert to say so with not, and change the test's name to match.
```

```nomi-solution
fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

// One of the tests below is wrong. Fix the test, not the function.
test "the narwhal heads right at the start"
    assert heading_right?(0)
end

test "at tick 200 it heads left"
    assert not heading_right?(200)
end

test "on the way back it heads left"
    assert not heading_right?(300)
end
```

## What you learned

- A **test** is a check written in the program: the word `test`, a name,
  and lines that start with `assert`.
- An `assert` passes when its question is `True`. A test passes when all
  of its asserts do.
- The report says `ok` or `FAIL` for each test, and for a failure it
  shows the `assert` that was not true.
- A test is worth the most at an edge, where the answer changes. With
  `not`, it can check that something never happens.
- A test can be wrong too. When one fails, decide which is mistaken, the
  code or the test.

Next: [A thing with parts](/book/a-thing-with-parts/), where the game
begins in a new scene, seen from above. It keeps the narwhal, `swing`,
`blinking?` and their tests, and the narwhal gets a place and a size.
