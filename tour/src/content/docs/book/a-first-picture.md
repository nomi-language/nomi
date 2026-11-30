---
title: "1. A first picture"
description: "Learn Programming with Nomi, chapter 1: run a program that draws a circle, then change it to draw other circles and a rectangle."
---

In this chapter you run a program that draws a circle. Then you change it
to draw a bigger circle, a smaller one, and a rectangle.

## A program that draws

Below is a program. Under it is the **canvas**, the box where the program's
pictures appear. The page already shows the picture this program draws.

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
Circle{radius: 60, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

A **program** is text that tells the computer what to do. The computer
follows it one line at a time, from the top down. Press **Run**, just above
the canvas, and the computer follows this program and draws the circle
again.

Two lines do the work. `picture.circle(60)` makes a circle, and the line
under it, `|> canvas.show()`, shows it.

**Making the circle: `picture.circle(60)`**

- `picture` is a library: code that someone else already wrote, ready for
  you to use. This one makes pictures.
- `circle` is one of the things `picture` can do. Each thing a library can
  do is called a **function**. The dot says where to find it:
  `picture.circle` is the `circle` function inside `picture`.
- `(60)` tells `circle` how big to make it. Whatever a function needs to
  know goes in parentheses after its name. This circle reaches 60 from its
  center to its edge.

**Showing it: `|> canvas.show()`**

Making a circle does not put it anywhere you can see. `canvas` is a second
library, for the box under the program. Its `show` function puts a picture
there.

- `|>` hands the circle to `show`. It takes what the line above it made,
  the circle, and gives it to the function that follows. It is called a
  **pipe**, because the circle travels through it from one function to the
  next.
- `show` has nothing in its parentheses. The picture is all it needs to
  know, and the pipe already gave it that.

The page can tell you what any name in a program is. Hold the pointer over
`circle` in the program above, and a box says what the function does.

60 is a **value**: a piece of information the program works with. Change a
value and the program does something different.

:::note[The muted lines]
Every program in this book has them, and you don't need to understand them
yet. The `import` lines name the two libraries the program uses, and
chapter 6 explains `fn` and `end`.
:::

## Change it

Make these changes in the program above.

1. Change `60` to `120` and press **Run**, then change it to `20` and press
   **Run** again. The circle grows to twice its size, then shrinks.
2. Replace `picture.circle(20)` with `picture.rectangle(160, 100)` and press
   **Run**. The canvas now shows a rectangle instead of a circle.

`picture.rectangle` takes two values, with a comma between them. The first is
how wide the rectangle is, and the second is how tall.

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
Rectangle{width: 20, height: 200, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

If the picture is not what you expected, look at the two numbers again.
The first one is the width.

## Your turn

Now you finish two programs yourself. Each one has a goal picture. Change
the program until your picture matches it. Press **Run**, and the page shows
your picture and tells you whether it matches the goal.

This program draws a circle of 30. Make it draw a circle of 100.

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
Circle{radius: 30, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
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
Circle{radius: 100, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

A door is taller than it is wide. This door is 80 wide and 160 tall, but
it lies on its side. Stand it up.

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
Rectangle{width: 160, height: 80, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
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
Rectangle{width: 80, height: 160, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

## What you learned

- A **program** is text the computer follows, one line at a time from the
  top.
- A **value** is a piece of information, such as the number 60. Change a
  value and the program's result changes.
- A library is code someone else wrote, and a **function** is one thing it
  can do. `picture.circle` is the `circle` function of the `picture` library,
  and what it needs to know goes in its parentheses.
- `picture.circle(60)` asks for a circle 60 from center to edge, and
  `picture.rectangle(160, 100)` for a rectangle 160 wide and 100 tall.
- `|>` is a **pipe**. It takes what the line above it made and gives it to
  the function that follows. `canvas.show()` puts the picture it is given on the
  canvas.

Next: [Color and place](/book/color-and-place/), where the circle becomes
a yellow sun in a corner of the canvas.
