---
title: "2. Arithmetic and names"
description: "First Steps, lesson 2: doing arithmetic, and giving a value a name so you can use it again."
---

Nomi does arithmetic with the signs you know: `+` adds, `-` subtracts, `*`
multiplies (there is no × key), and `/` divides. Parentheses work as in
maths: `(2 + 3) * 4` is `20`.

You can give a value a **name** with `=`, then use the name wherever you
would write the value:

```nomi-run
fn main()
    price = 4
    count = 3
    total = price * count
    dbg total
end
```
<!-- expect
dbg line 5: total = 12
-->

`price = 4` means "from now on, `price` is 4". A name holds its value for
good: you can't change `price` later, but you can make a new name, as
`total` does here. A name is written in lower case, with `_` between words:
`unit_price`.

## Your turn

`rectangle_area` gets two numbers, the `width` and `height` of a rectangle,
and should give back its area: width times height. Right now it adds them.
Fix it, then press **Check**.

```nomi-run lesson
fn rectangle_area(width: Int, height: Int) -> Int
    width + height
end

// The checks below run when you press Check. You don't need to change them.
test "a 3 by 4 rectangle"
    assert rectangle_area(3, 4) == 12
end

test "a 10 by 2 rectangle"
    assert rectangle_area(10, 2) == 20
end
```

```nomi-hint
The area of a rectangle is its width multiplied by its height. Which sign
multiplies?
```

```nomi-solution
fn rectangle_area(width: Int, height: Int) -> Int
    width * height
end

// The checks below run when you press Check. You don't need to change them.
test "a 3 by 4 rectangle"
    assert rectangle_area(3, 4) == 12
end

test "a 10 by 2 rectangle"
    assert rectangle_area(10, 2) == 20
end
```
