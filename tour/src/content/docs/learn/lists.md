---
title: "8. Lists"
description: "First Steps, lesson 8: keeping many values in a list, and adding them up."
---

A **list** keeps several values in order. Write it with square brackets
and commas:

```nomi-run
fn main()
    scores = [7, 9, 4]
    dbg scores
    dbg Iter.count(scores)
    dbg Iter.sum(scores)
    dbg 9 in scores
end
```
<!-- expect
dbg line 3: scores = [7, 9, 4]
dbg line 4: Iter.count(scores) = 3
dbg line 5: Iter.sum(scores) = 20
dbg line 6: 9 in scores = True
-->

`Iter.count` counts the values in a list, and `Iter.sum` adds them up.
The part before the dot names where a function lives: `Iter` holds the
functions that go through a list, or any sequence of values, one value at
a time. A list's type says what it holds:
`List<Int>` is a list of whole numbers. `in` asks whether a value is in a
list, and answers with a Bool.

## Your turn

`total` gets a list of scores and should give back their sum. Right now it
counts them instead.

```nomi-run lesson
fn total(scores: List<Int>) -> Int
    Iter.count(scores)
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
Iter.count counts the scores. Swap count for the function that adds them up.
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
