---
title: "11. Dividing safely"
description: "First Steps, lesson 11: dividing whole numbers, and why Nomi makes you check for zero first."
---

`/` divides. With whole numbers the answer is whole too, so `7 / 2` is 3:
the remainder, 1, is dropped. (`%` from lesson 6 gives you the remainder.)

Dividing by zero has no answer. So when the number you divide by could be
zero, Nomi won't run your code until you deal with that. Here `share` splits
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

## Your turn

`average` should give back the average of some scores: their total divided
by how many there are. A list with no scores has no average, so for it
`average` gives back `None`, and `Some(...)` with the average otherwise, as
`Map.get` did in lesson 8. Right now it gives back the total.

```nomi-run lesson
fn average(scores: List<Int>) -> Maybe<Int>
    Some(Iter.sum(scores))
end

// The checks below run when you press Check. You don't need to change them.
test "the average of 3, 4 and 5 is 4"
    assert average([3, 4, 5]) == Some(4)
end

test "the average of 10 and 20 is 15"
    assert average([10, 20]) == Some(15)
end

test "no scores, no average"
    assert average([]) == None
end
```

```nomi-hint
Name the count first: count = Iter.count(scores). Then if count == 0 then
None, else Some of the total divided by count.
```

```nomi-solution
fn average(scores: List<Int>) -> Maybe<Int>
    count = Iter.count(scores)

    if count == 0 then
        None
    else
        Some(Iter.sum(scores) / count)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "the average of 3, 4 and 5 is 4"
    assert average([3, 4, 5]) == Some(4)
end

test "the average of 10 and 20 is 15"
    assert average([10, 20]) == Some(15)
end

test "no scores, no average"
    assert average([]) == None
end
```
