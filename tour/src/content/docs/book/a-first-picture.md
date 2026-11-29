---
title: "1. A first picture"
description: "Learn Programming with Nomi, chapter 1: run a program that draws a circle, then change it to draw other circles and a rectangle."
---

In this chapter you run a program that draws a circle. Then you change it
to draw a bigger circle, a smaller one, and a rectangle.

## A program that draws

Below is a program. Under it is the **stage**, the box where the program's
pictures appear. The page already shows the picture this program draws.

```nomi-run
import play

fn main()
    play.circle(60) |> play.show()
end
```
<!-- expect
first frame:
Circle{radius: 60, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

A **program** is text that tells the computer what to do. The computer
follows it one line at a time, from the top down. Press **Run**, just above
the stage, and the computer follows this program and draws the circle
again.

The line that does the work is `play.circle(60) |> play.show()`.
`play.circle(60)` asks for a circle. The 60 says how big: the circle
reaches 60 from its center to its edge.

60 is a **value**: a piece of information the program works with. Change a
value and the program does something different.

`|> play.show()` puts the circle on the stage. Read `|>` as "then": make a
circle of 60, then show it.

The other lines are in every program in this book. `import play` lets the
program use the drawing words that start with `play.`. `fn main()` marks
where the program starts, and `end` marks where it stops. Later chapters
explain them.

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

```nomi-run predict
import play

fn main()
    play.rectangle(20, 200) |> play.show()
end
```
<!-- expect
first frame:
Rectangle{width: 20, height: 200, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

If the picture is not what you expected, look at the two numbers again.
The first one is the width.

## Your turn

Now you finish two programs yourself. Each one has a part named `picture`
or `door`, which starts with `fn` and closes with `end`. Like `main`, it is
a named part of the program: it makes a picture, and `main` shows it.
`-> play.Picture` says that what it makes is a picture.

Under each program are its **checks**, from the line that starts with
`test` to the end. They say what the picture must be, and `==` means "is
the same as". A line that starts with `//` is a note for people, and the
computer skips it.

Press **Run** to see your picture, and **Check** to find out whether it is
the one the checks ask for. You do not need to change the checks.

This program draws a circle of 30. Make it draw a circle of 100.

```nomi-run lesson
import play

fn picture() -> play.Picture
    play.circle(30)
end

fn main()
    picture() |> play.show()
end

// The checks below run when you press Check. You don't need to change them.
test "the picture is a circle of 100"
    assert picture() == play.circle(100)
end
```
<!-- expect
first frame:
Circle{radius: 30, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

```nomi-hint
Change only the number inside play.circle(30).
```

```nomi-solution
import play

fn picture() -> play.Picture
    play.circle(100)
end

fn main()
    picture() |> play.show()
end

// The checks below run when you press Check. You don't need to change them.
test "the picture is a circle of 100"
    assert picture() == play.circle(100)
end
```

A door is taller than it is wide. This door is 80 wide and 160 tall, but
it lies on its side. Stand it up.

```nomi-run lesson
import play

fn door() -> play.Picture
    play.rectangle(160, 80)
end

fn main()
    door() |> play.show()
end

// The checks below run when you press Check. You don't need to change them.
test "the door is 80 wide and 160 tall"
    assert door() == play.rectangle(80, 160)
end
```
<!-- expect
first frame:
Rectangle{width: 160, height: 80, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
-->

```nomi-hint
The first number is the width and the second is the height. Swap them.
```

```nomi-solution
import play

fn door() -> play.Picture
    play.rectangle(80, 160)
end

fn main()
    door() |> play.show()
end

// The checks below run when you press Check. You don't need to change them.
test "the door is 80 wide and 160 tall"
    assert door() == play.rectangle(80, 160)
end
```

## What you learned

- A **program** is text the computer follows, one line at a time from the
  top.
- A **value** is a piece of information, such as the number 60. Change a
  value and the program's result changes.
- `play.circle(60)` asks for a circle 60 from center to edge, and
  `play.rectangle(160, 100)` for a rectangle 160 wide and 100 tall.
- `|> play.show()` puts a picture on the stage. Read `|>` as "then".

Next: [Color and place](/book/color-and-place/), where the circle becomes
a yellow sun in a corner of the stage.
