---
title: "10. Testing your own code"
description: "First Steps, lesson 10: writing test blocks, reading a failed check, and choosing the values to test."
---

Every lesson so far has had checks under its task. They are **tests**, and
you can write your own. A `test` block has a name in quotes and holds
`assert` lines. Each `assert` states something that should be `True`:

```nomi-run
fn double(n: Int) -> Int
    n * 2
end

test "double"
    assert double(2) == 4
    assert double(5) == 10
end
```
<!-- expect
ok double
test result: ok. 1 passed, 0 failed
-->

When an `assert` is `False`, the test fails, and its report shows the
value your code made. Say `double` had a mistake, `n + 2` instead of
`n * 2`. The same test would report:

```text
FAIL main.nomi :: double
  line 7: assertion failed
    assert double(5) == 10
    values:
      double(5)
        = 7
```

It names the test and the line that failed, and shows that `double(5)` made
7, not 10.

Look at the first `assert`: `double(2) == 4` is `True` even with the
mistake, because 2 + 2 and 2 * 2 are both 4. A test that checks one value
can pass by luck. Check a few, and include the edges, where the answer
changes.

## Your turn

`is_teen` should say whether someone of age `age` is a teenager: 13 to 19,
both included. Right now it only checks that the age is at least 13.

To ask two questions at once, join them with `and`: `a and b` is `True`
only when both are. Read the tests below before you change the code. They
check the ages on each side of both edges, and use `not`, which turns
`True` into `False` and `False` into `True`.

```nomi-run lesson
fn is_teen(age: Int) -> Bool
    age >= 13
end

// The checks below run when you press Check. You don't need to change them.
test "12 is not a teen yet"
    assert not is_teen(12)
end

test "13 and 19 are teens"
    assert is_teen(13)
    assert is_teen(19)
end

test "20 is not a teen any more"
    assert not is_teen(20)
end
```

```nomi-hint
Keep age >= 13 and add a second question with and: age <= 19.
```

```nomi-solution
fn is_teen(age: Int) -> Bool
    age >= 13 and age <= 19
end

// The checks below run when you press Check. You don't need to change them.
test "12 is not a teen yet"
    assert not is_teen(12)
end

test "13 and 19 are teens"
    assert is_teen(13)
    assert is_teen(19)
end

test "20 is not a teen any more"
    assert not is_teen(20)
end
```
