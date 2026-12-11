---
title: "5. Names"
description: "Learn Programming with Nomi, chapter 5: give a picture or a number a name, use the name more than once, and let the computer do arithmetic."
---

In this chapter you give values names. A program with names is easier to
read, and a value with a name can be used in more than one place.

## A name for a picture

The program below is the wall and door from
[chapter 3](/book/many-shapes/), but each picture now has a name, and the
list at the end holds the two names.

Swap the names in the list, so that it reads `[door, wall]`, and press
**Run**. Then swap them back.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    wall =
        picture.rectangle(170, 110)
        |> picture.fill(.Orange)

    door =
        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -20)

    [wall, door]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

With the door first, the wall covers it, as in
[chapter 3](/book/many-shapes/). This time the change was two short words,
and the list says what it holds.

`wall =` gives a name to the picture written under it. From that line on,
writing `wall` means that picture. A name together with its value is
called a **binding**.

You choose the names. The computer does not care what they are, so pick
ones that say what the thing is. A name is written in lowercase letters, with
`_` where you would want a space, as in `front_door`.

## A name for a number

A number can have a name too, and a name can be used more than once. In
the program below, `width` is used twice: for the wall, and for a flat
roof that is a little wider than the wall.

Change `170.0` to `250.0` and press **Run**. Watch both the wall and the
roof.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    width = 170.0

    wall =
        picture.rectangle(width, 110)
        |> picture.fill(.Orange)

    roof =
        picture.rectangle(width + 40, 20)
        |> picture.fill(.Red)
        |> picture.move(0, 65)

    [wall, roof]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: 65.0}
Rectangle{width: 210.0, height: 20.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
-->

Both grew, and the roof is still a little wider than the wall. You changed
one number, and every place that uses `width` followed.

### A name keeps its type

Why `170.0`, when the wall's height is written `110`?
[Chapter 4](/book/words/#two-types-of-number) named two types of number: a Float, written with a decimal point, and an Int, a
whole number. They are the two this book uses. Nomi has others.

A picture's sizes are Floats, so the full way to write the wall is
`picture.rectangle(170.0, 110.0)`. The `110` is shorthand: a
number written straight into a function that needs a Float is read as a
Float, so `110` means `110.0`. The same goes for a number beside a Float:
in `width + 40`, the `40` is read as `40.0`.

A name gets no shorthand. Nomi decides a number's type at the place it is
written, and nothing on the line `width = 170` needs a Float. So Nomi
reads it as it is written, a whole number, and `width` is an Int, even
though the next lines use it as a size. Then this rule applies, one of the firmest in Nomi:

**Once a value has a type, it keeps that type.** Nomi never turns an Int
into a Float for you, or a Float into an Int.

See it happen. In the program above, take the `.0` away so the line reads
`width = 170`, and press **Run**. The program does not run, and the page
says:

```console
main.nomi:10:27: argument 1: expected Float, got Int
```

`width` is an Int, and `picture.rectangle` needs a Float. Put the `.0`
back. [Chapter 8](/book/time-is-a-number/#a-number-that-counts) shows how to ask for
a Float from an Int, and says what this strictness is good for.

### Arithmetic

`width + 40` is arithmetic. The computer works it out before it makes the
rectangle: 170 + 40 is 210, so the roof is 210 wide. These are the signs:

- `+` adds.
- `-` takes away.
- `*` multiplies. `width * 2` is twice the width.
- `/` divides. `width / 2` is half the width. Between two Ints it drops
  anything left over: `7 / 2` is 3, and `7.0 / 2` is 3.5.

## Looking at a value

A picture shows what a program drew. It does not show the numbers the
program worked with. The word `dbg` does: put it in front of a value, and
the page prints that value under the picture. The program below is the
house with the flat roof. Follow these steps.

1. Under the line `width = 170.0`, add a line: `dbg width`. Press **Run**
   and read **Output**, under the picture. It says `width = 170.0`, and the
   line of the program the `dbg` is on.
2. Under that, add `dbg width + 40`. Press **Run**. The second line of
   output is 210.0: the roof's width, worked out.
3. Add `dbg width / 2` and `dbg 7 / 2`, and check them against what the
   list of signs above says.
4. `dbg` can go in a pipeline as well. Under the wall's
   `picture.rectangle(width, 110)`, add a line: `|> dbg`. Press **Run**.
   The output is the picture so far:
   `Rectangle{width: 170.0, height: 110.0}`.
5. Move that line down one, under the wall's `picture.fill(.Orange)`,
   and press **Run**. Now it is
   `Fill{picture: Rectangle{width: 170.0, height: 110.0}, color: Orange}`:
   the fill, with the rectangle inside it.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    width = 170.0

    wall =
        picture.rectangle(width, 110)
        |> picture.fill(.Orange)

    roof =
        picture.rectangle(width + 40, 20)
        |> picture.fill(.Red)
        |> picture.move(0, 65)

    [wall, roof]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: 65.0}
Rectangle{width: 210.0, height: 20.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
-->

`dbg` is short for debug: finding out why a program does not do what you
meant. When a picture is not what you expected, print the values it was
made from and read them. The line number tells you which `dbg` printed
which line when there are several.

In a pipeline, `dbg` prints what reaches it and hands the same value on
to the next step, so it can sit after any step without changing the
result. Steps 4 and 5 show what a pipeline does: each step takes the
picture from the step above and wraps it in one more.

A `dbg` changes nothing in the picture. Take it out when you have your
answer.

## Change it

The program below is the first one again. Make this change in it.

Take `door` out of the list, so that it reads `[wall]`, and press **Run**.
The program does not run, and the page shows this:

```console
main.nomi:11:5: binding 'door' is never read
main.nomi:11:5: help: prefix it with '_' if the value is intentionally ignored
```

The first line says that the name `door`, made on line 11, is never used.
Nomi stops for that, because a name nobody uses is nearly always a
mistake: something you meant to use and forgot. The second line is about
keeping such a name on purpose, which you will not need.

Put `door` back in the list and press **Run**.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    wall =
        picture.rectangle(170, 110)
        |> picture.fill(.Orange)

    door =
        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -20)

    [wall, door]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

## Predict it

Read this program and decide how big its circle will be. Then press
**Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    size = 50.0

    picture.circle(size * 2)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 100.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

The circle reaches 100 from its center. The computer works out `size * 2`
first, which is 50 times 2, and gives `picture.circle` the result.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### A roof that follows

This house is 170 wide, and the roof does not use `width`: its width is
typed in as a number of its own, `210`. Make the roof 40 wider than the
wall by using the name, then make the house 250 wide.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    width = 170.0

    wall =
        picture.rectangle(width, 110)
        |> picture.fill(.Orange)

    roof =
        picture.rectangle(210, 20)
        |> picture.fill(.Red)
        |> picture.move(0, 65)

    [wall, roof]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: 65.0}
Rectangle{width: 210.0, height: 20.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
-->

```nomi-hint
In the roof, write width + 40 in place of 210. Then change the number on the line that starts with width to 250.0.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    width = 250.0

    wall =
        picture.rectangle(width, 110)
        |> picture.fill(.Orange)

    roof =
        picture.rectangle(width + 40, 20)
        |> picture.fill(.Red)
        |> picture.move(0, 65)

    [wall, roof]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 250.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: 65.0}
Rectangle{width: 290.0, height: 20.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
-->

### A second window

This house has one window, on the left. Use the name `window` a second
time to add the same window on the right, moved to 50, 10.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    wall =
        picture.rectangle(170, 110)
        |> picture.fill(.Orange)

    window =
        picture.rectangle(30, 30)
        |> picture.fill(.White)

    [
        wall,

        window
        |> picture.move(-50, 10),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -50.0, y: 10.0}
Rectangle{width: 30.0, height: 30.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
-->

```nomi-hint
Add two lines to the end of the list, after the comma: window, then a pipe and picture.move(50, 10) with a comma after it.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    wall =
        picture.rectangle(170, 110)
        |> picture.fill(.Orange)

    window =
        picture.rectangle(30, 30)
        |> picture.fill(.White)

    [
        wall,

        window
        |> picture.move(-50, 10),

        window
        |> picture.move(50, 10),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -50.0, y: 10.0}
Rectangle{width: 30.0, height: 30.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 50.0, y: 10.0}
Rectangle{width: 30.0, height: 30.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
-->

## What you learned

- `wall =` gives a value a name. A name with its value is a **binding**,
  and after it the name stands for the value.
- A name can be used more than once. Change the value in one place and
  every use follows.
- A number with a name has the type it is written as: `170.0` is a Float
  and `170` is an Int. Once a value has a type it keeps it, and Nomi
  never turns an Int into a Float for you.
- The computer does arithmetic with `+`, `-`, `*` and `/`, and works it
  out before it uses the result.
- A name that is never used stops the program, since it is nearly always
  a mistake.
- `dbg` in front of a value prints it under the picture, with the line
  it is on.

Next: [Your own shapes](/book/your-own-shapes/), where you write a
function of your own.
