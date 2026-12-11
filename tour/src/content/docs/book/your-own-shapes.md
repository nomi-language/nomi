---
title: "6. Your own shapes"
description: "Learn Programming with Nomi, chapter 6: write a function of your own that draws a tree, give it an input, and call it five times."
---

So far you have used functions that someone else wrote, such as `circle`
and `fill`. In this chapter you write one of your own. It draws a tree,
and you use it to draw a row of trees.

## A function of your own

The program below has a new part below `main`: a function called `tree`.
The first lines of the program use it.

Find `tree(0)` near the top, change it to `tree(120)`, and press **Run**.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    tree(0)
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -60)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
-->

With 0 the tree stood in the middle of the canvas. With 120 it stands 120
to the right. The number you changed is the function's **input**, and the
function uses it to decide where the tree goes.

### The first line

The first line of the function says what it is:

- `fn` starts a function, and the `end` at the bottom closes it.
- `tree` is its name. You choose it, as you choose the name in a binding.
- `(x: Float)` is its input. Each time the function is used it is given a
  value, which has the name `x` inside the function. `Float` says the
  value must be a number, and it may have a decimal point, like `2.5`. The
  name is `x` because the value is how far across the tree stands, the x
  of [chapter 2](/book/color-and-place/#places-on-the-canvas). Any name
  would work, and you could call it `across`.
- `-> picture.Picture` is the type of its **result**, the value the
  function hands back. This one hands back a picture.

### The body and the result

The lines between are what the function does. It makes a trunk and a
crown, as [chapter 5](/book/names/#a-name-for-a-picture) did, and groups
them. The last thing in a function is its result. Here that is the group,
moved across by `x` and down by 60 so that the tree stands near the bottom
of the canvas.

### Calling it

Using a function is **calling** it. `tree(120)` calls `tree` with 120 for
`x`.

Hold the pointer over `circle` in the program. The box shows
`fn circle(radius: Float) -> Picture`: one input, a Float, and a picture
for a result. It is written the same way as your `tree`.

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

The program below calls `tree` three times, in a list. Make these changes
in it.

1. Add two more trees, so that the list reads
   `[tree(-160), tree(-80), tree(0), tree(80), tree(160)]`, and press
   **Run**.
2. In the `tree` function, change `.Green` to `.Orange` and press **Run**.
   All five trees turn orange.
3. In the `tree` function, add a line above `trunk =`: `dbg x`. Press
   **Run** and read **Output**, under the picture. There is one line for
   each call, with the `x` that call handed over.

The tree is written once. Every call draws it again, so one change in the
function changes every tree.

A `dbg` inside a function shows what the function was given. That is the
first thing to look at when a shape lands in the wrong place.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [tree(-80), tree(0), tree(80)]
    |> picture.group()
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -60)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
-->

## Predict it

This function uses its input twice. Decide how wide and how tall its
rectangle will be, then press **Show me**.

```nomi-run predict
import
    std::canvas
    std::picture
end

fn main()
    box(50)
    |> canvas.show()
end

fn box(size: Float) -> picture.Picture
    picture.rectangle(size, size * 2)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 50.0, height: 100.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

The rectangle is 50 wide and 100 tall. The call `box(50)` gives `size` the
value 50, so inside the function `size` is 50 and `size * 2` is 100.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### A bush with a place

This program has a second function, `bush`. It has no input, so its bush
is always in the middle, in front of the tree. Give `bush` an input, `x`,
as `tree` has, and use it in the move. Then call it twice, at -80 and at
80.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [tree(0), bush()]
    |> picture.group()
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -60)
end

fn bush() -> picture.Picture
    picture.circle(25)
    |> picture.fill(.Green)
    |> picture.move(0, -65)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -65.0}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
-->

```nomi-hint
Three places change: the first line of bush, its picture.move, and the list in main.
```

```nomi-hint
The first line becomes fn bush(x: Float) -> picture.Picture, the move becomes picture.move(x, -65), and the list becomes [tree(0), bush(-80), bush(80)].
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [tree(0), bush(-80), bush(80)]
    |> picture.group()
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -60)
end

fn bush(x: Float) -> picture.Picture
    picture.circle(25)
    |> picture.fill(.Green)
    |> picture.move(x, -65)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: -80.0, y: -65.0}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Save
Move{x: 80.0, y: -65.0}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
-->

### Trees in a row

These three trees should stand in a row, at -100, 0 and 100. They are
stacked on top of each other instead, because the function moves each
tree up by `x` when it should move it across. Fix the function.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [tree(-100), tree(0), tree(100)]
    |> picture.group()
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(-60, x)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -60.0, y: -100.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: -60.0, y: 0.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: -60.0, y: 100.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
-->

```nomi-hint
Look at the last line of the tree function. The first number of a move goes across and the second goes up. They are the wrong way around.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [tree(-100), tree(0), tree(100)]
    |> picture.group()
    |> canvas.show()
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -60)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -100.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 100.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
-->

## What you learned

- `fn` starts a function of your own and `end` closes it. Its first line
  gives its name, its input with a type, and the type of its result.
- The **input** is a value the function is given, with a name it uses
  inside. The **result** is the value it hands back: the last thing in it.
- **Calling** a function is using it, as in `tree(120)`. Each call can
  give a different input.
- A thing written once in a function can be drawn many times, and changed
  in one place.
- `main` is a special name: it is the function the computer calls to
  start the program.

Next: [Functions that use functions](/book/functions-that-use-functions/),
where you build a forest from your tree.
