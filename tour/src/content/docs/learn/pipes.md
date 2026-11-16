---
title: "9. Pipes, map and filter"
description: "First Steps, lesson 9: passing a value through steps with |>, and changing or picking the values in a list."
---

`|>` is a **pipe**: it passes the value on its left into the function on
its right. `scores |> Iter.sum()` means the same as `Iter.sum(scores)`.
Pipes let you write steps in the order they happen, one per line:

```nomi-run
fn main()
    dbg [1, 2, 3, 4]
    |> Iter.filter(fn n -> n > 2)
    |> Iter.map(fn n -> n * 10)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 2:
  [1, 2, 3, 4]
  |> Iter.filter(fn n -> n > 2)
  |> Iter.map(fn n -> n * 10)
  |> Iter.to_list()
  = [30, 40]
-->

`Iter.filter` keeps only the values for which its function answers
`True`: here 3 and 4, the ones greater than 2. `fn n -> n > 2` is a
function with no name: it takes `n` and gives back whether `n > 2`.
`Iter.map` changes every value with its function, here multiplying each by
10. `Iter.to_list` collects the result into a list again.

## Your turn

`odd_squares` should keep only the odd numbers of its list, then multiply
each of those by itself. Right now it gives back the list unchanged.

To tell whether a number is odd, use `%`, which gives the remainder of a
division: `7 % 2` is `1`. A number `n` is odd when `n % 2 == 1`.

```nomi-run lesson
fn odd_squares(numbers: List<Int>) -> List<Int>
    numbers
end

// The checks below run when you press Check. You don't need to change them.
test "the odd numbers of 1 to 5, squared"
    assert odd_squares([1, 2, 3, 4, 5]) == [1, 9, 25]
end

test "no odd numbers"
    assert odd_squares([2, 4]) == []
end
```

```nomi-hint
Pipe the list through three steps: Iter.filter with fn n -> n % 2 == 1,
then Iter.map with fn n -> n * n, then Iter.to_list().
```

```nomi-solution
fn odd_squares(numbers: List<Int>) -> List<Int>
    numbers
    |> Iter.filter(fn n -> n % 2 == 1)
    |> Iter.map(fn n -> n * n)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the odd numbers of 1 to 5, squared"
    assert odd_squares([1, 2, 3, 4, 5]) == [1, 9, 25]
end

test "no odd numbers"
    assert odd_squares([2, 4]) == []
end
```
