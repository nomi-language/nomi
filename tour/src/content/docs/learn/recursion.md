---
title: "12. Functions that call themselves"
description: "First Steps, lesson 12: recursion, a function that solves a problem by calling itself on a smaller one."
---

A function can call itself. That sounds like it would never end, so the
trick is to call itself on a smaller problem each time, and to stop at a
problem so small its answer is plain. This is **recursion**:

```nomi-run
fn count_down(n: Int) -> List<Int>
    if n <= 0 then [] else [n] + count_down(n - 1)
end

fn main()
    dbg count_down(3)
end
```
<!-- expect
dbg line 6: count_down(3) = [3, 2, 1]
-->

`+` joins two lists: `[3] + [2, 1]` is `[3, 2, 1]`. Follow `count_down(3)`
step by step:

- `count_down(3)` is `[3] + count_down(2)`
- `count_down(2)` is `[2] + count_down(1)`
- `count_down(1)` is `[1] + count_down(0)`
- `count_down(0)` is `[]`, because 0 is where it stops.

Putting the pieces back together gives `[3, 2, 1]`. Without the stop,
`n <= 0`, it would count down forever.

## Your turn

`digit_sum` should add up the digits of a number: for 123 that is
1 + 2 + 3, which is 6. Right now it gives back only the last digit.

Two tools from earlier lessons take a number apart. `n % 10` is its last
digit, the remainder after dividing by 10: `123 % 10` is 3. And `n / 10`
drops the last digit: `123 / 10` is 12. A number below 10 is a single
digit, and its digit sum is itself. That is where it stops.

```nomi-run lesson
fn digit_sum(n: Int) -> Int
    n % 10
end

// The checks below run when you press Check. You don't need to change them.
test "a single digit is its own sum"
    assert digit_sum(7) == 7
end

test "123 adds up to 6"
    assert digit_sum(123) == 6
end

test "9045 adds up to 18"
    assert digit_sum(9045) == 18
end
```

```nomi-hint
If n < 10, the answer is n. Otherwise it is the last digit, n % 10, plus
the digit sum of the rest: digit_sum(n / 10).
```

```nomi-solution
fn digit_sum(n: Int) -> Int
    if n < 10 then n else n % 10 + digit_sum(n / 10)
end

// The checks below run when you press Check. You don't need to change them.
test "a single digit is its own sum"
    assert digit_sum(7) == 7
end

test "123 adds up to 6"
    assert digit_sum(123) == 6
end

test "9045 adds up to 18"
    assert digit_sum(9045) == 18
end
```
