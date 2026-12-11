---
title: "1. A first picture"
description: "Learn Programming with Nomi, chapter 1: run a program that draws a sand dollar, then change its numbers to draw other circles and rectangles."
---

In this chapter you run a program that draws a sand dollar, a flat round
shell from the beach. Then you change its numbers to draw other circles and
rectangles.

## A program that draws

A **program** is text that tells a computer what to do. Below is one. The
white box under it is the **canvas**, and the circle on it is what this
program draws: a sand dollar, black for now.

Find the `60` in the program and change it to `120`. Then press **Run**,
just above the canvas, and watch the sand dollar. Change it again, to `20`,
and press **Run** once more.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(60)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

The sand dollar grew to twice its size, then shrank. You changed the text,
and each time you pressed **Run** the computer followed the new text.

A number like `60` or `120` is called a **value**: a piece of information
the program works with. This one says how far the sand dollar reaches from
its center to its edge.

In this chapter you only change numbers.
[Chapter 2](/book/color-and-place/) explains the rest of the program. The
gray lines are in every program in this book, and you can ignore them for
now.

## Change it

The next program draws a rectangle. It has two values with a comma between
them: the first is how wide the rectangle is, and the second is how tall.
Make these changes in it.

1. Change `100` to `200` and press **Run**. The rectangle gets taller.
2. Change `160` to `40` and press **Run**. The rectangle gets narrow.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(160, 100)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 160.0, height: 100.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

## Predict it

Read this program and decide what it will draw: which shape, and which way
it is longer. Then press **Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(20, 200)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 20.0, height: 200.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

If the picture is not what you expected, look at the two numbers again.
The first one is the width.

## Your turn

Now you finish two programs yourself. Each one has a goal picture. Change
the program until your picture matches it. Press **Run**, and the page shows
your picture and tells you whether it matches the goal.

### A bigger sand dollar

This program draws a sand dollar of 30. Make it draw one of 100.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(30)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 30.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

```nomi-hint
Change only the number inside picture.circle(30).
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(100)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 100.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

### A bottle standing up

A bottle is taller than it is wide. This bottle is 80 wide and 160 tall,
but it washed up on its side. Stand it up.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(160, 80)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 160.0, height: 80.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

```nomi-hint
The first number is the width and the second is the height. Swap them.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(80, 160)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 80.0, height: 160.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

## What you learned

- A **program** is text that tells a computer what to do. Change the text
  and press **Run**, and the computer follows the new text.
- The **canvas** is the box where a program's picture appears.
- A **value** is a piece of information, such as the number 60. Change a
  value and the program's result changes.
- `picture.circle(60)` makes a circle that reaches 60 from its center to
  its edge, and `picture.rectangle(160, 100)` a rectangle 160 wide and 100
  tall.

Next: [Color and place](/book/color-and-place/), where you find out what
the rest of the program says, and the sand dollar gets its sandy color and
its place on the canvas. By the end of the book, a narwhal swims
around collecting them.
