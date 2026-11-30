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

The line that does the work is `play.circle(60) |> play.show()`. Take it
one piece at a time.

`play` is a library: a set of ready-made tools that someone else wrote.
This one holds tools for drawing. `play.circle` means "the `circle` tool
from `play`". The dot joins the two names.

The parentheses hand a tool what it needs to do its job. A circle needs a
size, so `play.circle(60)` asks for a circle that reaches 60 from its
center to its edge.

60 is a **value**: a piece of information the program works with. Change a
value and the program does something different.

So far the program has made a circle, and nothing has put it on the stage.
`|>` passes the circle on to the next tool. Read it as "then".

`play.show` is the tool that puts a picture on the stage. Its parentheses
are empty because the circle that `|>` passes to it is all it needs.

Now read the whole line aloud: make a circle of 60, then show it.

The muted lines are the frame, and every program in this book has one. The
line inside the frame is the one you change. You don't need to understand
the frame yet. Chapter 6 explains `fn` and `end`, when you write functions
of your own, and the book comes back to `import` and to the tab named
`nomi.toml`, which says where `play` comes from.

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
- `play` is a library of drawing tools. `play.circle` is its `circle`
  tool, and the parentheses hand the tool what it needs.
- `play.circle(60)` asks for a circle 60 from center to edge, and
  `play.rectangle(160, 100)` for a rectangle 160 wide and 100 tall.
- `|>` passes a picture on to the next tool, and `play.show()` puts it on
  the stage. Read `|>` as "then".

Next: [Color and place](/book/color-and-place/), where the circle becomes
a yellow sun in a corner of the stage.
