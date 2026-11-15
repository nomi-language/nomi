---
title: "5. Lists"
description: "First Steps, lesson 5: keeping many values in a list, and adding them up."
---

A **list** keeps several values in order. Write it with square brackets
and commas:

```nomi-run
fn main()
    scores = [7, 9, 4]
    dbg scores
    dbg List.length(scores)
    dbg Iter.sum(scores)
end
```
<!-- expect
dbg line 3: scores = [7, 9, 4]
dbg line 4: List.length(scores) = 3
dbg line 5: Iter.sum(scores) = 20
-->

`List.length` counts the values in a list, and `Iter.sum` adds them up.
The part before the dot names where a function lives: `List` holds the
functions for lists, and `Iter` the functions that go through any list or
sequence of values, one value at a time. A list's type says what it holds:
`List<Int>` is a list of whole numbers.

## Your turn

`total` gets a list of scores and should give back their sum. Right now it
counts them instead.

```nomi-run lesson
fn total(scores: List<Int>) -> Int
    List.length(scores)
end

// The checks below run when you press Check. You don't need to change them.
test "the total of 7, 9 and 4"
    assert total([7, 9, 4]) == 20
end

test "an empty list totals 0"
    assert total([]) == 0
end
```

```nomi-hint
Swap List.length, which counts, for the function that adds a list up.
```

```nomi-solution
fn total(scores: List<Int>) -> Int
    Iter.sum(scores)
end

// The checks below run when you press Check. You don't need to change them.
test "the total of 7, 9 and 4"
    assert total([7, 9, 4]) == 20
end

test "an empty list totals 0"
    assert total([]) == 0
end
```
