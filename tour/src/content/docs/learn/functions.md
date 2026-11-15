---
title: "3. Functions"
description: "First Steps, lesson 3: writing a function, giving it inputs, and using one function inside another."
---

A **function** is a named piece of code you can use again. You give it
values, its **parameters**, and it gives back a value. Here is one:

```nomi-run
fn double(n: Int) -> Int
    n * 2
end

fn main()
    dbg double(5)
    dbg double(21)
end
```
<!-- expect
dbg line 6: double(5) = 10
dbg line 7: double(21) = 42
-->

Read the first line as: a function named `double` takes one number `n`
and gives back a number. `Int` is Nomi's name for a whole number, short
for *integer*. The last line inside the function is what it gives back.

To use a function, **call** it: write its name and the values in
parentheses, `double(5)`. A function can call other functions.

## Your turn

`triple` should give back three times its number. Write it using
`double`: three times a number is double the number, plus the number once
more.

```nomi-run lesson
fn double(n: Int) -> Int
    n * 2
end

fn triple(n: Int) -> Int
    double(n)
end

// The checks below run when you press Check. You don't need to change them.
test "triple of 4 is 12"
    assert triple(4) == 12
end

test "triple of 10 is 30"
    assert triple(10) == 30
end
```

```nomi-hint
double(n) is two times n. Add n once more.
```

```nomi-solution
fn double(n: Int) -> Int
    n * 2
end

fn triple(n: Int) -> Int
    double(n) + n
end

// The checks below run when you press Check. You don't need to change them.
test "triple of 4 is 12"
    assert triple(4) == 12
end

test "triple of 10 is 30"
    assert triple(10) == 30
end
```
