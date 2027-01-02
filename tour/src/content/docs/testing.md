---
title: Testing
description: Write tests with assertions, check what a program prints, share setup, control time, and debug a failing test.
---

A `test` declaration gives a name to a block of ordinary Nomi code, and
`nomi test` runs it. This chapter covers assertions, tests over a table of cases,
checking what a program prints, setup that tests share, and tests that wait.

## Assertions

`assert` checks that something is true. `refute` checks that it is false. When
one fails, the report shows the line and the values involved.

```nomi-run
fn leap_year?(year: Int) -> Bool
    Int.remainder(year, 4) == 0 and (Int.remainder(year, 100) != 0 or Int.remainder(year, 400) == 0)
end

test "a leap year comes every four years"
    assert leap_year?(2024)
    refute leap_year?(2023)
end
```
<!-- expect
ok a leap year comes every four years
test result: ok. 1 passed, 0 failed
-->

An [`Option`](/reference/option/) or a [`Result`](/reference/results/) can be
asserted directly. `assert` passes on `Some` or `Ok`, and `refute` passes on
`None` or `Err`. To get the value inside, match it with a pattern, as the second
line of each test does:

```nomi-run
fn parse_id(text: String) -> Result<Int, String>
    String.to_int(text) |> Option.to_result("expected a numeric id")
end

test "assert checks successful results"
    assert parse_id("42")
    assert Ok(id) = parse_id("42")

    assert id == 42
end

test "refute checks result errors"
    refute parse_id("wat")
    assert Err(message) = parse_id("wat")

    assert message == "expected a numeric id"
end
```
<!-- expect
ok assert checks successful results
ok refute checks result errors
test result: ok. 2 passed, 0 failed
-->

`assert pattern = value` checks that the value matches the pattern, as a `case`
arm would. The names it binds are available on the following lines. It is also
how to check for one variant of an enum, such as one kind of error:

```nomi-run
import std::calendar.Date

test "assert can match an error variant"
    assert Err(.InvalidFormat(_)) = Date.parse("not-a-date")
end
```
<!-- expect
ok assert can match an error variant
test result: ok. 1 passed, 0 failed
-->

When a `Result` or `Option` is only setup for the rest of the test, put `try`
in front of the call. If it is `Err` or `None`, the test fails there. Use a pattern
assertion instead when the result is the thing you are testing.

```nomi-run
import std::calendar.Date

test "formats parsed date"
    d = try Date.parse("2026-05-04")

    assert Date.to_string(d) == "2026-05-04"
end
```
<!-- expect
ok formats parsed date
test result: ok. 1 passed, 0 failed
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A test must hold at least one `assert`, `refute` or `subtests`.
- A failure report lists each operand under `values:`. A literal has no
  row, and values read structurally: strings are quoted and a type's
  `Display` is not used.
- When `assert a == b` fails on two strings and one has a line break, the
  report shows a line diff instead. The left side is the actual value and
  the right side the expected one.
- An assertion is a statement or a binding's value, never an operand:
  `not assert x` is an error that suggests `refute x`. In a lambda it is an
  error too.

Spec: [Assertions](/spec/tests/#assertions),
[Failure reports](/spec/tests/#failure-reports).

</div>

## Attached tests

A short test can sit right above the function it checks. Write each line of
it after `//!`. `nomi test` runs each group of `//!` lines as one test. A
bare `//` line ends the test. `nomi test` doesn't need it, but it keeps the
test apart from the function's doc comment.

```nomi-run
//! assert answer() == 42
//! assert answer() + 1 == 43
//
fn answer() -> Int
    42
end

//! assert label("ready") == "[ready]"
//
fn label(text: String) -> String
    "[" + text + "]"
end
```
<!-- expect
ok answer //! test lines 1-2
ok label //! test line 8
test result: ok. 2 passed, 0 failed
-->

An attached test can also bind names before it asserts, one line after another.

## Pipelines

`assert` and `refute` can check the result of a pipeline. Put the keyword
before the pipeline's first value:

```nomi-run
test "a cleaned name is lowercase"
    assert "  ADA LOVELACE  "
        |> String.trim()
        |> String.lowercase()
        |> String.equal?("ada lovelace")
end
```
<!-- expect
ok a cleaned name is lowercase
test result: ok. 1 passed, 0 failed
-->

## Subtests

`subtests` runs the same check over a list of cases. Each case is a row.

```nomi-run
fn palindrome?(text: String) -> Bool
    String.reverse(text) == text
end

test "determines palindromes"
    [("abba", True), ("abc", False), ("x", True)]
    |> subtests (line, known_palindrome)
        assert palindrome?(line) == known_palindrome
    end
end
```
<!-- expect
ok determines palindromes (3 cases)
test result: ok. 3 passed, 0 failed
-->

The body runs once for each row, in order. The pattern after `subtests` names
the parts of the row. The rows can be a list, a range, a map's entries or any
other `Iter`. When the rows are bound to a name, write
`subtests cases, (line, known_palindrome)`.

A failed assertion ends its row, and the next row still runs. After the last
row, the test fails if any row failed. The report shows each failed row, then
how many failed. If the second row were `("abc", True)`, the test above would
report:

```console
FAIL palindrome_test.nomi :: determines palindromes
  subtest ("abc", True): line 8: assertion failed
    assert palindrome?(line) == known_palindrome
    values:
      line
        = "abc"
      palindrome?(line)
        = False
      known_palindrome
        = True
  1 of 3 subtests failed
```

Each row counts as a case in the totals, and passing rows are not listed. A row
can't use `return`, `break` or `try`. To get a value out of a `Result` in a row,
use `assert Ok(value) = ...`.

### Naming rows

A third part after the pattern names each row. It is any `String`, and it can
use the names the pattern binds. Here it is a column of the table:

```nomi-run
fn leap_year?(year: Int) -> Bool
    Int.remainder(year, 4) == 0 and (Int.remainder(year, 100) != 0 or Int.remainder(year, 400) == 0)
end

test "leap years"
    [
        ("every four years",             1996, True),
        ("not at the turn of a century", 1900, False),
        ("but every 400 years",          2000, True),
    ]
    |> subtests (description, year, expected), description
        assert leap_year?(year) == expected
    end
end
```
<!-- expect
ok leap years (3 cases)
test result: ok. 3 passed, 0 failed
-->

A failed row's report then starts with its name, such as
`subtest "but every 400 years"`, in place of the row. You can also build a name
from the row, as in `|> subtests (a, b, sum), "${a} + ${b}"`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A column that only the row's name reads counts as used.
- A failed `must` in a row, or anything else that stops a program, fails the
  test, and the rows after it don't run.
- `|> subtests` must be the last stage of a pipeline that stands as its
  own statement, since it has no value.
- `subtests` can't stand in a `setup` or inside another `subtests` body.

Spec: [Subtests](/spec/tests/#subtests).

</div>

## Input and output

[`io.capture`](/reference/io/) runs a function and gives it the text you pass
as its input. It returns what the function returned, in `value`, and
everything it printed, in `output`. Pass it `main` to check what a program
prints for some input:

```nomi-run
import std::io

fn main()
    case io.read_line()
        Ok(Some(name)) -> io.print("hello, ${name}")
        _              -> io.print("hello, stranger")
    end
end

test "greets the name it reads"
    run = io.capture("Ada\n", main)

    assert run.output == "hello, Ada\n"
end

test "greets a stranger when there is no input"
    assert io.capture("", main).output == "hello, stranger\n"
end
```
<!-- expect
hello, stranger
ok greets the name it reads
ok greets a stranger when there is no input
test result: ok. 2 passed, 0 failed
-->

The first line of that output is not from a test. This page runs `main` before it
runs the tests, and here `main` has no input to read. `nomi test` runs the tests
alone.

Inside the call, `io.read_line` reads the text you passed, one line at a
time, and returns `Ok(None)` when it runs out. What the function prints goes to
`output`, and what it writes to standard error, with `io.eprint`, goes to
`errors`. `dbg` still prints to the terminal, so you can debug the function as
usual.

For code that reads or writes files, `std::fs::testing.run` does the same with a
file system in memory ([Files](/files/#testing-code-that-uses-files)).

For a program that asks, reads the answer and asks again,
[`io.replay`](/reference/io/#ioreplay) takes a script of the whole session. An
indented line that starts with `> ` is what the user types. Every other line is
what the program prints:

```nomi-run
import std::io

fn main()
    io.print("What is your name?")

    case io.read_line()
        Ok(Some(name)) -> io.print("hello, ${name}")
        _              -> io.print("hello, stranger")
    end
end

test "asks for a name"
    assert io.replay(
        """
        What is your name?
            > Ada
        hello, Ada
        """,
        main,
    )
end
```
<!-- expect
What is your name?
hello, stranger
ok asks for a name
test result: ok. 1 passed, 0 failed
-->

`io.replay` gives the typed lines to `io.read_line` in order, and the assertion
checks that each line was printed at the right point. A typed line that the
program never reads fails the test.

## Groups and setup

`group` gathers related tests under one name. A group can have a `setup`. It
runs before each test in the group and produces a value. A test receives that
value through a pattern after its name.

```nomi-run
group "user labels"
    setup {name: "Ada", role: "admin"}

    test "setup value is explicit", {name:, role:}
        assert name == "Ada"
        assert role == "admin"
    end

    test "a test may ignore the setup value"
        assert True
    end
end
```
<!-- expect
ok user labels / setup value is explicit
ok user labels / a test may ignore the setup value
test result: ok. 2 passed, 0 failed
-->

A test sees only the value `setup` returns. Names bound inside the `setup`
block don't reach the tests.

The value can be anything, and the pattern has to match every value the setup can
produce. To bind the whole value, write a name, as in
`test "loads rows", db`.

Groups don't nest. When two sets of tests need different setup, write two
groups side by side. Put the part they share in an ordinary function.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A group holds at most one `setup`. It runs again for each test, and nothing
  carries from one test to the next.
- A `try` or a failed assertion in the setup fails the test, and the body
  doesn't run.

Spec: [Groups](/spec/tests/#groups).

</div>

## Subtests in a group

To run the same tests against several configurations, put the group's setup and
tests in a `subtests` block. Everything inside runs once for each row, with the
row bound in the `setup` and in every test. Each row's tests are reported as
tests of their own:

```nomi-run
fn price(amount: Int, country: String) -> Int
    case country
        "NO" -> amount * 125 / 100
        _    -> amount
    end
end

group "prices"
    subtests [("NO", 250), ("US", 200)], (country, expected), country
        setup price(200, country)

        test "includes the country's tax", total
            assert total == expected
        end

        test "is never below the amount", total
            assert total >= 200
        end
    end
end
```
<!-- expect
ok prices [NO] / includes the country's tax
ok prices [NO] / is never below the amount
ok prices [US] / includes the country's tax
ok prices [US] / is never below the amount
test result: ok. 4 passed, 0 failed
-->

The rows are written in place, as literal values, because `nomi test` names
and counts each row's tests before anything runs.

A group can also start a whole application for its tests, with a `boot` line.
[App Fields](/app-fields/#testing-code-that-reads-app-fields) shows how, once it
has introduced `boot`. In a `subtests` block, the `boot` line runs for each row,
so the same tests can check an application under several settings.

Spec: [Subtests in a group](/spec/tests/#subtests-in-a-group).

## Virtual time

A test that waits is slow, and on a busy machine it may fail by accident.
Add `clock Clock.Virtual` to a group to avoid both. Its tests run under a fake
clock. Whenever every task in the test is waiting, the clock jumps forward,
so waiting takes no real time.

```nomi-run
import
    std::duration.Duration
    std::testing.Clock
    std::timer
end

group "a long wait"
    clock Clock.Virtual

    test "a five-minute sleep takes no real time"
        timer.sleep(Duration.minutes(5))
        assert True
    end
end
```
<!-- expect
ok a long wait / a five-minute sleep takes no real time
test result: ok. 1 passed, 0 failed
-->

That test finishes at once. It also takes the same path every time, because
the clock only moves when the program is waiting.

Tests outside a group with a `clock` line use the real clock.

Under the fake clock, a test that can never finish is reported as a deadlock.
It doesn't hang the run.

The fake clock is off by default because it changes how a test behaves:

- A wait on input or the network never moves the clock, so it deadlocks.
- Background work still running when a test ends is an error.
- `Instant.now` starts at midnight UTC on 1 January 2000.

The first two usually point to a problem in the test. They still change
behavior, so each group opts in.

## Running tests

Tests can go next to the code they check, as they do on this page, or in a file
of their own beside it. The tests of `shapes.nomi` go in `shapes_test.nomi`, which
imports it.

- `nomi test` runs every test under the current directory. Give it a file or a
  directory to run only the tests there.
- `nomi test --run 'leap'` runs the tests whose names match the regular
  expression.
- `nomi test --watch` runs the tests again each time you save.

What a test prints, `dbg` included, appears under its `ok` or `FAIL` line. A test
with no effects whose code has not changed since it last passed is not run again,
and is reported as `(unchanged)`. A test that runs longer than 10 seconds of real
time is stopped and fails. [Running tests](/tooling/running-tests/) has the
flags that change both.

VS Code, Neovim and Zed can also run one test under the debugger, which stops
where an assertion fails and can step back
([Debugging](/tooling/editors-and-debugger/#debugging)).

[Modules & Imports](/modules-and-imports/) is next. It covers how a program
is split across files.
