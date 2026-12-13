---
title: "6. Your own shapes"
description: "Learn Programming with Nomi, chapter 6: write a function of your own that draws a crab, give it an input, and call it five times."
---

So far you have used functions that someone else wrote, such as `circle`
and `fill`. In this chapter you write one of your own. It draws a crab,
and you use it to draw a row of crabs.

## A function of your own

The program below has a new part below `main`: a function called `crab`.
The first lines of the program use it.

Find `crab(0)` near the top, change it to `crab(120)`, and press **Run**.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    crab(0)
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(x, -110)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
-->

With 0 the crab stood in the middle of the canvas. With 120 it stands 120
to the right. The number you changed is the function's **input**, and the
function uses it to decide where the crab goes. Nomi's messages call an
input an argument.

### The first line

The first line of the function says what it is:

- `fn` starts a function, and the `end` at the bottom closes it.
- `crab` is its name. You choose it, as you choose the name in a binding.
- `(x: Float)` is its input. Each time the function is used it is given a
  value, which has the name `x` inside the function, and `Float` is its
  type. The name is `x` because the value is how far across the crab stands, the x
  of [chapter 2](/book/color-and-place/#places-on-the-canvas). Any name
  would work.
- `-> picture.Picture` is the type of its **result**, the value the
  function hands back. This one hands back a picture: `Picture` is the
  type, and `picture.` says which library it is from.

### The body and the result

The lines between are what the function does. They are the crab from
[chapter 5](/book/names/): a shell, eight legs, two arms that hold the
claws and two stalks for the eyes, put together in a group. The last
thing in a function is its result. Here that is the group, scaled by 250%
instead of 800% so that five crabs fit across, and moved across by `x`
and down by 110 so that the crab stands near the bottom of the canvas.

### Calling it

Using a function is **calling** it. `crab(120)` calls `crab` with 120 for
`x`.

Hold the pointer over `circle` in the program. The box shows
`fn circle(radius: Float) -> Picture`: one input, a Float, and a picture
for a result. It is written the same way as your `crab`.

## The rest of the program

Two parts of every program were gray until now. You can read both.

- **`main`** is a function too, and its name is special. The computer
  starts every program by calling the function named `main`, so a program
  needs one, and it cannot have another name. It takes no input, so its
  parentheses are empty, and it hands nothing back, so it has no `->`.
- **The `import` lines** name the libraries the program uses:
  `std::canvas` and `std::picture`. `std` is the standard library, the set
  of libraries that comes with Nomi. A program can use only the libraries
  it imports.

From this chapter on, the page no longer grays any line.

## Change it

The program below calls `crab` three times, in a list. Make these changes
in it.

1. Add two more crabs, so that the list reads
   `[crab(-160), crab(-80), crab(0), crab(80), crab(160)]`, and press
   **Run**.
2. In the `crab` function, change the shell's `.Orange` to `.Red` and
   press **Run**. All five shells turn red.
3. In the `crab` function, add a line above `reach =`: `dbg x`. Press
   **Run** and read **Output**, under the picture. There is one line for
   each call, with the `x` that call handed over.

The crab is written once. Every call draws it again, so one change in the
function changes every crab.

A `dbg` inside a function shows what the function was given: the first
thing to check when a shape lands in the wrong place.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [crab(-80), crab(0), crab(80)]
    |> picture.group()
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(x, -110)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -80.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: 0.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: 80.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
-->

## Predict it

This function uses its input twice. Decide how wide and how tall its
bottle will be, then press **Show me**.

```nomi-run predict
import
    std::canvas
    std::picture
end

fn main()
    bottle(50)
    |> canvas.show()
end

fn bottle(size: Float) -> picture.Picture
    picture.rectangle(size, size * 2)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 50.0, height: 100.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

The bottle is 50 wide and 100 tall. The call `bottle(50)` gives `size` the
value 50, so inside the function `size` is 50 and `size * 2` is 100.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### A sand dollar with a place

This program has a second function, `sand_dollar`. It has no input, so its
sand dollar is always in the middle, in front of the crab. Give
`sand_dollar` an input, `x`, as `crab` has, and use it in the move. Then
call it twice, at -80 and at 80.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [crab(0), sand_dollar()]
    |> picture.group()
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(x, -110)
end

fn sand_dollar() -> picture.Picture
    picture.circle(10)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(0, -130)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: 0.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

```nomi-hint
Three places change: the first line of sand_dollar, its picture.move, and the list in main.
```

```nomi-hint
The first line becomes fn sand_dollar(x: Float) -> picture.Picture, the move becomes picture.move(x, -130), and the list becomes [crab(0), sand_dollar(-80), sand_dollar(80)].
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [crab(0), sand_dollar(-80), sand_dollar(80)]
    |> picture.group()
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(x, -110)
end

fn sand_dollar(x: Float) -> picture.Picture
    picture.circle(10)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(x, -130)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: -80.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 80.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

### Crabs in a row

These three crabs should stand in a row, at -100, 0 and 100. They are
stacked on top of each other instead, because the function moves each
crab up by `x` when it should move it across. Fix the function.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [crab(-100), crab(0), crab(100)]
    |> picture.group()
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(-110, x)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -110.0, y: -100.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: -110.0, y: 0.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: -110.0, y: 100.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
-->

```nomi-hint
Look at the last line of the crab function. The first number of a move goes across and the second goes up. They are the wrong way around.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [crab(-100), crab(0), crab(100)]
    |> picture.group()
    |> canvas.show()
end

fn crab(x: Float) -> picture.Picture
    reach = 12.0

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
    |> picture.scale(250%)
    |> picture.move(x, -110)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -100.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: 0.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
Save
Move{x: 100.0, y: -110.0}
Save
Scale{wide: 2.5, tall: 2.5}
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
Restore
-->

## What you learned

- `fn` starts a function of your own and `end` closes it. Its first line
  gives its name, its input with a type, and the type of its result.
- The **input** is a value the function is given, with a name it uses
  inside. The **result** is the value it hands back: the last thing in it.
- **Calling** a function is using it, as in `crab(120)`. Each call can
  give a different input.
- A thing written once in a function can be drawn many times, and changed
  in one place.
- `main` is a special name: it is the function the computer calls to
  start the program.

Next: [Functions that use functions](/book/functions-that-use-functions/),
where you break the crab into smaller functions, give it a new shell, and
build a narwhal.
