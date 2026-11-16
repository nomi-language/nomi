---
title: "6. Decisions"
description: "First Steps, lesson 6: choosing between values with if, then and else."
---

A program often has to choose. `if`, `then` and `else` choose between two
values:

```nomi-run
fn main()
    age = 15
    dbg if age >= 18 then "adult" else "young"
end
```
<!-- expect
dbg line 3: if age >= 18 then "adult" else "young" = "young"
-->

The part after `if` is a question whose answer is `True` or `False`. When
it is `True` you get the value after `then`; when it is `False`, the value
after `else`. The questions you can ask about numbers are `<` (less than),
`>` (greater than), `<=` and `>=` (or equal), `==` (equal) and `!=` (not
equal). Note the two `=` in `==`: one `=` gives a name a value.

To choose between more than two values, put another `if` after the `else`.
Written over several lines like this, an `if` ends with `end`:

```nomi-run
fn size(n: Int) -> String
    if n < 10 then
        "small"
    else if n < 100 then
        "medium"
    else
        "large"
    end
end

fn main()
    dbg size(5)
    dbg size(50)
    dbg size(500)
end
```
<!-- expect
dbg line 12: size(5) = "small"
dbg line 13: size(50) = "medium"
dbg line 14: size(500) = "large"
-->

## Your turn

`describe` gets a temperature in degrees. It should give back `"cold"` below
10, `"hot"` from 25 up, and `"mild"` in between. Right now it knows only
cold and mild.

```nomi-run lesson
fn describe(temperature: Int) -> String
    if temperature < 10 then "cold" else "mild"
end

// The checks below run when you press Check. You don't need to change them.
test "5 degrees is cold"
    assert describe(5) == "cold"
end

test "18 degrees is mild"
    assert describe(18) == "mild"
end

test "30 degrees is hot"
    assert describe(30) == "hot"
end
```

```nomi-hint
Put another if after the else, as size does in the example: one that asks
whether the temperature is 25 or more.
```

```nomi-solution
fn describe(temperature: Int) -> String
    if temperature < 10 then
        "cold"
    else if temperature >= 25 then
        "hot"
    else
        "mild"
    end
end

// The checks below run when you press Check. You don't need to change them.
test "5 degrees is cold"
    assert describe(5) == "cold"
end

test "18 degrees is mild"
    assert describe(18) == "mild"
end

test "30 degrees is hot"
    assert describe(30) == "hot"
end
```
