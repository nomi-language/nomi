---
title: "1. A first picture"
description: "Learn Programming with Nomi, chapter 1: run a program that draws a circle, then change it to draw other circles and a rectangle."
---

In this chapter you run a program that draws a circle. Then you change it
to draw a bigger circle, a smaller one, and a rectangle.

## A program that draws

Below is a program. Under it is the **stage**, the box where the program's
pictures appear. The page already shows the picture this program draws.

```nomi-run frame
// FILE: main.nomi
import play

fn main()
    play.circle(60) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 60, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

A **program** is text that tells the computer what to do. The computer
follows it one line at a time, from the top down. Press **Run**, just above
the stage, and the computer follows this program and draws the circle
again.

The line that does the work is `play.circle(60) |> play.show()`. It does
two things: it makes a circle, and then it shows it.

**Making the circle: `play.circle(60)`**

- `play` is a library: code that someone else already wrote, ready for you
  to use. This one draws.
- `circle` is one of the things `play` can do. Each thing a library can do
  is called a **function**. The dot says where to find it: `play.circle`
  is the `circle` function inside `play`.
- `(60)` tells `circle` how big to make it. Whatever a function needs to
  know goes in parentheses after its name. This circle reaches 60 from its
  center to its edge.

**Showing it: `|> play.show()`**

Making a circle does not put it anywhere you can see. `show` is the
function that puts a picture on the stage.

- `|>` hands the circle to `show`. It takes what is on its left, the
  circle, and gives it to the function on its right. It is called a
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
yet. Chapter 6 explains `fn` and `end`. The book comes back to `import`
and to the tab named `nomi.toml`, which says where `play` comes from.
:::

## Change it

Make these changes in the program above.

1. Change `60` to `120` and press **Run**, then change it to `20` and press
   **Run** again. The circle grows to twice its size, then shrinks.
2. Replace `play.circle(20)` with `play.rectangle(160, 100)` and press
   **Run**. The stage now shows a rectangle instead of a circle.

`play.rectangle` takes two values, with a comma between them. The first is
how wide the rectangle is, and the second is how tall.

## Predict it

Read this program and decide what it will draw: which shape, and which way
it is longer. Then press **Show me**.

```nomi-run predict frame
// FILE: main.nomi
import play

fn main()
    play.rectangle(20, 200) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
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
// FILE: main.nomi
import play

fn main()
    play.circle(30) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 30, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

```nomi-hint
Change only the number inside play.circle(30).
```

```nomi-solution
// FILE: main.nomi
import play

fn main()
    play.circle(100) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 100, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

A door is taller than it is wide. This door is 80 wide and 160 tall, but
it lies on its side. Stand it up.

```nomi-run lesson frame
// FILE: main.nomi
import play

fn main()
    play.rectangle(160, 80) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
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
// FILE: main.nomi
import play

fn main()
    play.rectangle(80, 160) |> play.show()
end

// FILE: nomi.toml
[package]
name = "picture"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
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
  can do. `play.circle` is the `circle` function of the `play` library,
  and what it needs to know goes in its parentheses.
- `play.circle(60)` asks for a circle 60 from center to edge, and
  `play.rectangle(160, 100)` for a rectangle 160 wide and 100 tall.
- `|>` is a **pipe**. It takes what is on its left and gives it to the
  function on its right. `play.show()` puts the picture it is given on the
  stage.

Next: [Color and place](/book/color-and-place/), where the circle becomes
a yellow sun in a corner of the stage.
