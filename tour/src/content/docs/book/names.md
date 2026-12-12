---
title: "5. Names"
description: "Learn Programming with Nomi, chapter 5: give the crab's parts and numbers names, use a name more than once, and let the computer do arithmetic."
---

In this chapter you come back to the crab and give its parts names. A
program with names is easier to read, and a value with a name can be used
in more than one place. The crab gets its legs, too.

## A name for a picture

The program below is the sea and the crab's shell from
[chapter 3](/book/many-shapes/), but each picture now has a name, and the
list at the end holds the two names.

Swap the names in the list, so that it reads `[shell, water]`, and press
**Run**. Then swap them back.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)
        |> picture.scale(800%)

    [water, shell]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

With the shell first, the water covers it, as in
[chapter 3](/book/many-shapes/). This time the change was two short words,
and the list says what it holds.

The shell is written small, 18 by 10, and `picture.scale(800%)` makes it
eight times as big. Small numbers are easier to read and change, and
`scale` makes the crab any size.

`shell =` gives a name to the picture written under it. From that line on,
writing `shell` means that picture. A name together with its value is
called a **binding**.

You choose the names. The computer does not care what they are, so pick
ones that say what the thing is. A name is written in lowercase letters, with
`_` where you would want a space, as in `left_claw`.

## A name for a number

A number can have a name too, and a name can be used more than once. In
the program below, `reach` is how far each claw is from the middle of the
crab. It is used twice, once for each claw.

`crab` groups the claws and the shell, and the scale makes the whole crab
big.

Change `12.0` to `20.0` and press **Run**. Watch both claws.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    reach = 12.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    crab =
        [
            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(-reach, 10),

            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(reach, 10),

            shell,
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

Both claws moved out, and they are still the same distance from the
middle. You changed one number, and every place that uses `reach`
followed.

### A name keeps its type

Why `12.0`, when the shell's size is written `18`?
[Chapter 4](/book/words/#two-types-of-number) named two types of number: a Float, written with a decimal point, and an Int, a
whole number. They are the two this book uses. Nomi has others.

A picture's sizes and places are Floats, so the full way to write the
shell is `picture.rectangle(18.0, 10.0)`. The `10` is shorthand: a
number written straight into a function that needs a Float is read as a
Float, so `10` means `10.0`. The same goes for a number beside a Float:
in `reach / 4`, the `4` is read as `4.0`.

A name gets no shorthand. Nomi decides a number's type at the place it is
written, and nothing on the line `reach = 12` needs a Float. So Nomi
reads it as it is written, a whole number, and `reach` is an Int, even
though the next lines use it as a place. Then this rule applies, one of the firmest in Nomi:

**Once a value has a type, it keeps that type.** Nomi never turns an Int
into a Float for you, or a Float into an Int.

See it happen. In the program above, take the `.0` away so the line reads
`reach = 12`, and press **Run**. The program does not run, and the page
says:

```console
main.nomi:21:29: argument 2: expected Float, got Int
main.nomi:25:29: argument 2: expected Float, got Int
```

There is a line for each claw. `reach` is an Int, and `picture.move`
needs a Float. The picture coming down the pipe is argument 1. Put the
`.0` back. [Chapter 8](/book/time-is-a-number/#a-number-that-counts) shows how to ask for
a Float from an Int, and says what this strictness is good for.

### Arithmetic

`-reach` is arithmetic. The computer works it out before it moves the
claw: 12 becomes -12, so the left claw is 12 to the left. These are the
signs:

- `+` adds.
- `-` takes away, and in front of a value it turns it the other way.
- `*` multiplies. `reach * 2` is twice the reach.
- `/` divides. `reach / 4` is a quarter of the reach. Between two Ints it
  drops anything left over: `7 / 2` is 3, and `7.0 / 2` is 3.5.

## Looking at a value

The crab below has two legs. A leg is a line: `picture.line(-5, -4)`
goes from where it is to a point 5 to the left and 4 down. A line has no
inside to fill, so `picture.outline(.Orange, 2)` gives it a color and a
thickness of 2. Then `picture.move` puts it beside the shell.

A picture shows what a program drew. It does not show the numbers the
program worked with. The word `dbg` does: put it in front of a value, and
the page prints that value under the picture. Follow these steps.

1. Under the line `reach = 12.0`, add a line: `dbg reach`. Press **Run**
   and read **Output**, under the picture. It says `reach = 12.0`, and the
   line of the program the `dbg` is on.
2. Under that, add `dbg -reach`. Press **Run**. The second line of
   output is -12.0: the left claw's place, worked out.
3. Add `dbg reach / 4` and `dbg 7 / 2`, and check them against what the
   list of signs above says.
4. `dbg` can go in a pipeline as well. Under the first leg's
   `picture.line(-5, -4)`, add a line: `|> dbg`. Press **Run**.
   The output is the picture so far: `Line{x: -5.0, y: -4.0}`.
5. Move that line down one, under the leg's `picture.outline(.Orange, 2)`,
   and press **Run**. Now it is
   `Outline{picture: Line{x: -5.0, y: -4.0}, color: Orange, thickness: 2.0}`:
   the outline, with the line inside it.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    reach = 12.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    legs =
        [
            picture.line(-5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(-7, -4),

            picture.line(5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(7, -4),
        ]
        |> picture.group()

    crab =
        [
            legs,

            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(-reach, 10),

            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(reach, 10),

            shell,
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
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

Take `shell` out of the list, so that it reads `[water]`, and press **Run**.
The program does not run, and the page shows this:

```console
main.nomi:11:5: binding 'shell' is never read
main.nomi:11:5: help: prefix it with '_' if the value is intentionally ignored
```

The first line says that the name `shell`, made on line 11, is never used.
Nomi stops for that, because a name nobody uses is nearly always a
mistake: something you meant to use and forgot. The second line is about
keeping such a name on purpose, which you will not need.

Put `shell` back in the list and press **Run**.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)
        |> picture.scale(800%)

    [water, shell]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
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

### Eyes that follow

This crab's claws use `reach`, but its eyes do not: their places are
typed in as numbers of their own, `-3` and `3`. Put each eye a quarter of
`reach` from the middle by using the name, then make `reach` 16.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    reach = 12.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    eye =
        [
            picture.circle(2)
            |> picture.fill(.White),

            picture.circle(1)
            |> picture.fill(.Black),
        ]
        |> picture.group()

    crab =
        [
            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(-reach, 10),

            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(reach, 10),

            shell,

            eye
            |> picture.move(-3, 10),

            eye
            |> picture.move(3, 10),
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

```nomi-hint
In the eyes, write -reach / 4 in place of -3 and reach / 4 in place of 3. Then change the number on the line that starts with reach to 16.0.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    reach = 16.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    eye =
        [
            picture.circle(2)
            |> picture.fill(.White),

            picture.circle(1)
            |> picture.fill(.Black),
        ]
        |> picture.group()

    crab =
        [
            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(-reach, 10),

            picture.circle(3.5)
            |> picture.fill(.Orange)
            |> picture.move(reach, 10),

            shell,

            eye
            |> picture.move(-reach / 4, 10),

            eye
            |> picture.move(reach / 4, 10),
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -16.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 16.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -4.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 4.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

### A second claw

This crab has all its lines: two arms, eight legs and two eye stalks. It
has one claw, on the left. Use the name `claw` a
second time to add the same claw on the right, moved to `reach`, 10.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    reach = 12.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    legs =
        [
            picture.line(-5, 6)
            |> picture.outline(.Orange, 2)
            |> picture.move(-7, 3),

            picture.line(5, 6)
            |> picture.outline(.Orange, 2)
            |> picture.move(7, 3),

            picture.line(-6, 1)
            |> picture.outline(.Orange, 2)
            |> picture.move(-9, 1),

            picture.line(6, 1)
            |> picture.outline(.Orange, 2)
            |> picture.move(9, 1),

            picture.line(-6, -2)
            |> picture.outline(.Orange, 2)
            |> picture.move(-8, -2),

            picture.line(6, -2)
            |> picture.outline(.Orange, 2)
            |> picture.move(8, -2),

            picture.line(-5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(-7, -4),

            picture.line(5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(7, -4),

            picture.line(-3, -5)
            |> picture.outline(.Orange, 2)
            |> picture.move(-5, -5),

            picture.line(3, -5)
            |> picture.outline(.Orange, 2)
            |> picture.move(5, -5),

            picture.line(0, 5)
            |> picture.outline(.Orange, 2)
            |> picture.move(-3, 4),

            picture.line(0, 5)
            |> picture.outline(.Orange, 2)
            |> picture.move(3, 4),
        ]
        |> picture.group()

    claw =
        picture.circle(3.5)
        |> picture.fill(.Orange)

    eye =
        [
            picture.circle(2)
            |> picture.fill(.White),

            picture.circle(1)
            |> picture.fill(.Black),
        ]
        |> picture.group()

    crab =
        [
            legs,

            claw
            |> picture.move(-reach, 10),

            shell,

            eye
            |> picture.move(-reach / 4, 10),

            eye
            |> picture.move(reach / 4, 10),
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

```nomi-hint
Add two lines to the list, after the comma that ends the first claw: claw, then a pipe and picture.move(reach, 10) with a comma after it.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    reach = 12.0

    water =
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78)))

    shell =
        picture.rectangle(18, 10)
        |> picture.fill(.Orange)

    legs =
        [
            picture.line(-5, 6)
            |> picture.outline(.Orange, 2)
            |> picture.move(-7, 3),

            picture.line(5, 6)
            |> picture.outline(.Orange, 2)
            |> picture.move(7, 3),

            picture.line(-6, 1)
            |> picture.outline(.Orange, 2)
            |> picture.move(-9, 1),

            picture.line(6, 1)
            |> picture.outline(.Orange, 2)
            |> picture.move(9, 1),

            picture.line(-6, -2)
            |> picture.outline(.Orange, 2)
            |> picture.move(-8, -2),

            picture.line(6, -2)
            |> picture.outline(.Orange, 2)
            |> picture.move(8, -2),

            picture.line(-5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(-7, -4),

            picture.line(5, -4)
            |> picture.outline(.Orange, 2)
            |> picture.move(7, -4),

            picture.line(-3, -5)
            |> picture.outline(.Orange, 2)
            |> picture.move(-5, -5),

            picture.line(3, -5)
            |> picture.outline(.Orange, 2)
            |> picture.move(5, -5),

            picture.line(0, 5)
            |> picture.outline(.Orange, 2)
            |> picture.move(-3, 4),

            picture.line(0, 5)
            |> picture.outline(.Orange, 2)
            |> picture.move(3, 4),
        ]
        |> picture.group()

    claw =
        picture.circle(3.5)
        |> picture.fill(.Orange)

    eye =
        [
            picture.circle(2)
            |> picture.fill(.White),

            picture.circle(1)
            |> picture.fill(.Black),
        ]
        |> picture.group()

    crab =
        [
            legs,

            claw
            |> picture.move(-reach, 10),

            claw
            |> picture.move(reach, 10),

            shell,

            eye
            |> picture.move(-reach / 4, 10),

            eye
            |> picture.move(reach / 4, 10),
        ]
        |> picture.group()
        |> picture.scale(800%)

    [water, crab]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 8.0, tall: 8.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Circle{radius: 3.5, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

## What you learned

- `shell =` gives a value a name. A name with its value is a **binding**,
  and after it the name stands for the value.
- A name can be used more than once. Change the value in one place and
  every use follows.
- A number with a name has the type it is written as: `12.0` is a Float
  and `12` is an Int. Once a value has a type it keeps it, and Nomi
  never turns an Int into a Float for you.
- The computer does arithmetic with `+`, `-`, `*` and `/`, and works it
  out before it uses the result.
- A name that is never used stops the program, since it is nearly always
  a mistake.
- `dbg` in front of a value prints it under the picture, with the line
  it is on.
- `picture.line(x, y)` draws a line that far across and up, and
  `picture.outline` gives it a color and a thickness.

Next: [Your own shapes](/book/your-own-shapes/), where you turn the crab
into a function of your own and draw five crabs.
