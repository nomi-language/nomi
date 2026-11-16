---
title: "3. Types"
description: "First Steps, lesson 3: the kinds of value, Int, Float, String and Bool, and how Nomi checks them before your code runs."
---

Every value has a **type**, the kind of value it is. These four come up
all the time:

- `Int`, a whole number: `3`, `-12`, `2026`. Short for *integer*.
- `Float`, a number with a decimal point: `3.5`, `0.25`, `2.0`.
- `String`, a piece of text: `"Ada"`, `"3"`.
- `Bool`, an answer to a yes-or-no question: `True` or `False`.

The type decides what a value can do. `+` adds two numbers, but it joins
two pieces of text, so `"3" + "4"` is `"34"`:

```nomi-run
fn main()
    dbg 3 + 4
    dbg "3" + "4"
    dbg 3.5 * 2.0
    dbg 10 > 3
end
```
<!-- expect
dbg line 2: 3 + 4 = 7
dbg line 3: "3" + "4" = "34"
dbg line 4: 3.5 * 2.0 = 7.0
dbg line 5: 10 > 3 = True
-->

Nomi checks the types in your code before it runs any of it. Adding a
number to a piece of text makes no sense, so this program doesn't run at
all. The message says which two types met:

```nomi-run error
fn main()
    dbg 3 + "4"
end
```
<!-- expect
main.nomi:2:11: `+` needs two values of one type, and these are Int and String
-->

That's why a function's first line names types. In
`fn rectangle_area(width: Int, height: Int) -> Int` from the last lesson,
`width: Int` says `width` must be an Int, and `-> Int` says the function
gives back an Int. Nomi checks every call against that line, so
`rectangle_area("3", 4)` is caught before the program runs.

Whole numbers and decimals are different types too: `1 + 2.5` is an error.
Write the whole number as a decimal, `1.0 + 2.5`.

## Your turn

`midpoint` gets two decimal numbers and should give back the number halfway
between them: their sum divided by 2. Right now it gives back only the sum.

```nomi-run lesson
fn midpoint(a: Float, b: Float) -> Float
    a + b
end

// The checks below run when you press Check. You don't need to change them.
test "halfway between 3.0 and 4.0 is 3.5"
    assert midpoint(3.0, 4.0) == 3.5
end

test "halfway between 0.0 and 10.0 is 5.0"
    assert midpoint(0.0, 10.0) == 5.0
end
```

```nomi-hint
Put the sum in parentheses and divide it by 2.0. Writing 2 alone is an
Int, and Nomi won't divide a Float by an Int.
```

```nomi-solution
fn midpoint(a: Float, b: Float) -> Float
    (a + b) / 2.0
end

// The checks below run when you press Check. You don't need to change them.
test "halfway between 3.0 and 4.0 is 3.5"
    assert midpoint(3.0, 4.0) == 3.5
end

test "halfway between 0.0 and 10.0 is 5.0"
    assert midpoint(0.0, 10.0) == 5.0
end
```
