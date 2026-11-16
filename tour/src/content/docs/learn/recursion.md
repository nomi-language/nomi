---
title: "17. Functions that call themselves"
description: "First Steps, lesson 17: recursion, a function that solves a problem by calling itself on a smaller one."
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

`sum_to` should add up the whole numbers from 1 to `n`: `sum_to(4)` is
1 + 2 + 3 + 4, which is 10. Right now it gives back `n` alone.

It has the same shape as `count_down`. Below 1 there is nothing to add, so
the sum is 0, and that is where it stops. Otherwise the sum is `n` plus
the sum of the numbers up to `n - 1`.

```nomi-run lesson
fn sum_to(n: Int) -> Int
    n
end

// The checks below run when you press Check. You don't need to change them.
test "up to 1 is 1"
    assert sum_to(1) == 1
end

test "up to 4 is 10"
    assert sum_to(4) == 10
end

test "up to 0 is 0"
    assert sum_to(0) == 0
end
```

```nomi-hint
if n <= 0 then 0, else n + sum_to(n - 1).
```

```nomi-solution
fn sum_to(n: Int) -> Int
    if n <= 0 then 0 else n + sum_to(n - 1)
end

// The checks below run when you press Check. You don't need to change them.
test "up to 1 is 1"
    assert sum_to(1) == 1
end

test "up to 4 is 10"
    assert sum_to(4) == 10
end

test "up to 0 is 0"
    assert sum_to(0) == 0
end
```
