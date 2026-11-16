---
title: "7. True and false"
description: "First Steps, lesson 7: Bool values, and joining questions with and, or and not."
---

A question such as `age > 18` gives back a `Bool`: `True` or `False`.
Three words build bigger questions from smaller ones:

- `a and b` is `True` only when both are.
- `a or b` is `True` when either one is, or both.
- `not a` turns `True` into `False`, and `False` into `True`.

A cinema gives a discount to children under 12 and to people 65 or older:

```nomi-run
fn has_discount(age: Int) -> Bool
    age < 12 or age >= 65
end

fn main()
    dbg has_discount(8)
    dbg has_discount(30)
    dbg has_discount(70)
    dbg not has_discount(30)
end
```
<!-- expect
dbg line 6: has_discount(8) = True
dbg line 7: has_discount(30) = False
dbg line 8: has_discount(70) = True
dbg line 9: not has_discount(30) = True
-->

A function that answers a yes-or-no question gives back a `Bool`, and its
name often reads as the question: `has_discount`, `is_empty`. Its answer
can go straight into an `if`: `if has_discount(age) then 5 else 8`.

## Your turn

`is_weekend` gets the name of a day and should answer whether it is
Saturday or Sunday. Right now it knows only Saturday.

```nomi-run lesson
fn is_weekend(day: String) -> Bool
    day == "Saturday"
end

// The checks below run when you press Check. You don't need to change them.
test "Saturday is the weekend"
    assert is_weekend("Saturday")
end

test "Sunday is the weekend"
    assert is_weekend("Sunday")
end

test "Monday is not"
    assert not is_weekend("Monday")
end
```

```nomi-hint
Ask a second question, day == "Sunday", and join the two with or.
```

```nomi-solution
fn is_weekend(day: String) -> Bool
    day == "Saturday" or day == "Sunday"
end

// The checks below run when you press Check. You don't need to change them.
test "Saturday is the weekend"
    assert is_weekend("Saturday")
end

test "Sunday is the weekend"
    assert is_weekend("Sunday")
end

test "Monday is not"
    assert not is_weekend("Monday")
end
```
