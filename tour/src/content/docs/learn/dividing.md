---
title: "15. Dividing safely"
description: "First Steps, lesson 15: dividing whole numbers, and why Nomi makes you check for zero first."
---

As the lesson on names showed, whole numbers divide to a whole number:
`7 / 2` is 3.

Dividing a whole number by zero has no answer. So when the Int you divide
by could be zero, Nomi won't run your code until you deal with that. Here `share` splits
some sweets between children, and nothing stops `children` from being 0:

```nomi-run error
fn share(sweets: Int, children: Int) -> Int
    sweets / children
end

fn main()
    dbg share(10, 3)
end
```
<!-- expect
main.nomi:2:14: `/` divides by a NonZeroInt; `children` is an Int
main.nomi:2:14: help: check it first (`if children == 0 then ...`) or take a NonZeroInt
-->

The message says `/` wants a **NonZeroInt**, a whole number that is never
zero, and `children` is any Int. Its help says what to do: check it first.

```nomi-run
fn share(sweets: Int, children: Int) -> Int
    if children == 0 then 0 else sweets / children
end

fn main()
    dbg share(10, 3)
    dbg share(10, 0)
end
```
<!-- expect
dbg line 6: share(10, 3) = 3
dbg line 7: share(10, 0) = 0
-->

In the `else`, `children` can't be zero, and Nomi knows it, so the division
is allowed there. You choose what the answer is when there is no one to
share with: here, 0 each.

Decimals are different. Dividing a Float by `0.0` gives a special Float,
`+Inf`, for infinity, so Nomi lets that run.

## Your turn

`average` should give back the average of some scores: their total divided
by how many there are. A list with no scores has no average, so for it
`average` gives back 0, as `share` did when there was no one to share
with. Right now it gives back the total.

The average comes out whole, since it is an Int: `[3, 4]` gives 3. For
3.5 you would turn the total and the count into Floats first, with
`Int.to_float`.

```nomi-run lesson
fn average(scores: List<Int>) -> Int
    Iter.sum(scores)
end

// The checks below run when you press Check. You don't need to change them.
test "the average of 3, 4 and 5 is 4"
    assert average([3, 4, 5]) == 4
end

test "the average of 10 and 20 is 15"
    assert average([10, 20]) == 15
end

test "no scores give 0"
    assert average([]) == 0
end
```

```nomi-hint
Name the count first: count = Iter.count(scores). Then if count == 0 then
0, else the total divided by count.
```

```nomi-solution
fn average(scores: List<Int>) -> Int
    count = Iter.count(scores)
    if count == 0 then 0 else Iter.sum(scores) / count
end

// The checks below run when you press Check. You don't need to change them.
test "the average of 3, 4 and 5 is 4"
    assert average([3, 4, 5]) == 4
end

test "the average of 10 and 20 is 15"
    assert average([10, 20]) == 15
end

test "no scores give 0"
    assert average([]) == 0
end
```
