---
title: "1. A first picture"
description: "Learn Programming with Nomi, chapter 1: run a program that draws a circle, then change it to draw other circles and a rectangle."
---

In this chapter you run a program that draws a circle. Then you change it
to draw a bigger circle, a smaller one, and a rectangle.

## A program that draws

A **program** is text that tells a computer what to do. Below is one. The
white box under it is the **canvas**, and the circle on it is what this
program draws.

Find the `60` in the program and change it to `120`. Then press **Run**,
just above the canvas, and watch the circle.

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

The circle is twice as big. You changed the text, and when you pressed
**Run** the computer followed the new text. A number like `60` or `120` is
called a **value**: a piece of information the program works with.

## What the program says

Two lines draw the picture. The muted lines around them are in every
program in this book, and you can leave them alone for now.

The first line, `picture.circle(120)`, makes a circle.

- `picture` is a **library**: code someone else wrote, ready for you to
  use. This one makes pictures.
- `circle` is one of its **functions**, the things a library can do. The
  dot joins the two names: `picture.circle` is the `circle` function in
  `picture`.
- The parentheses hold what the function needs to know. A circle needs one
  number, how far it reaches from its center to its edge.

The second line, `|> canvas.show()`, puts the circle on the canvas. Until
then the circle is made but not on the screen.

- `|>` is a **pipe**. It takes what the line above made, the circle, and
  hands it to the function that comes next.
- `canvas` is a second library, and `show` is its function that puts a
  picture on the canvas. Its parentheses are empty because the pipe already
  gave it the picture.

To see what any name does, hold the pointer over it in the program. Try it
on `circle`.

:::note[The muted lines]
The `import` lines name the two libraries the program uses. Chapter 6
explains `fn` and `end`.
:::

## Change it

Make these changes in the program above.

1. Change `120` to `20` and press **Run**. The circle shrinks.
2. Replace `picture.circle(20)` with `picture.rectangle(160, 100)` and press
   **Run**. The canvas now shows a rectangle.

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
