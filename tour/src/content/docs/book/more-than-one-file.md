---
title: "14. More than one file"
description: "Learn Programming with Nomi, chapter 14: change how a program is written without changing what it does, give a type its own functions, move the ship into a file of its own, and import it."
---

The last program of
[chapter 13](/book/a-thing-with-parts/#a-ship-that-flies) is about 50
lines, and only twelve of them are about flying. The rest say what a ship
is and how to draw it. As a program grows, it gets harder to find the part
you are working on. In this chapter you tidy that program, four times, and
it keeps doing what it did.

## A better name

Press **Play** on the program below. It is the flying ship of chapter 13
with one name changed: `draw` is now `draw_ship`.

```nomi-run
import
    std::canvas
    std::picture
end

struct Ship
    x:    Float
    y:    Float
    size: Float
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [sky(), draw_ship(ship)]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw_ship(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

The picture is the same. The name says more. A program with a sky and a
ship has two things to draw, and `draw` did not say which. `sky` already
says what it hands back, so it keeps its name.

Changing how a program is written without changing what it does is
called **refactoring**. It is an important part of programming. Code is
read many more times than it is written, by other people and by you a
month later, so programmers keep reshaping code that already works to
make it easier to read and to change.

### Try it

Rename `home` to `middle`. It appears in two places in `scene`: change
both, then press **Play**. The ship flies as before. That was a
refactoring.

A refactoring has gone wrong when the program does something else
afterward. Pressing **Play** is one way to check. The tests of
[chapter 12](/book/checking-your-work/) are a better one: they pass
before, and they must still pass after.

## A file for the ship

Code that belongs together can go in a file of its own. The program below
is the same one in two files. It has two tabs above its code,
`main.nomi` and `space.nomi`. Click each tab and read it, then press
**Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture
    space
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = space.Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [space.sky(), space.draw_ship(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture

struct Ship
    x:    Float
    y:    Float
    size: Float
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw_ship(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

`space.nomi` holds what is in the scene: the struct `Ship`, and the
functions that draw the ship and the sky. `main.nomi` holds what this
program does with them: `scene` and `main`. A file of code is called a
**module**.

### Using a module

`main.nomi` begins with `import`, as every program in this book has. The
new line there is `space`. It brings in the file `space.nomi`, named
without its ending, the same way `std::picture` brings in a module that
comes with Nomi.

After that, `main.nomi` uses what `space` holds by its name and a dot:
`space.Ship`, `space.sky()` and `space.draw_ship(ship)`. You have written
`picture.circle(60)` since [chapter 1](/book/a-first-picture/). `picture`
is a module too, one that somebody else wrote.

### Try it

1. Open `space.nomi` and change the dome's `.White` to `.Yellow`. Press
   **Play**. Nothing in `main.nomi` changed, and its ship did.
2. Open `main.nomi` and add a second ship to the list in `scene`:
   `space.draw_ship({..ship, y: -50})`. Both ships come from the one
   `draw_ship`.

## Types by name

`space.Ship` and `picture.Picture` are a lot to write for a type's name.
An import can bring a type in by name, so that the code can say `Ship`
and `Picture`. Press **Play** on the program below, then read its
`import`.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [space.sky(), space.draw_ship(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:    Float
    y:    Float
    size: Float
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw_ship(ship: Ship) -> Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

- `space.{self, Ship}` brings in two things from `space.nomi`, listed
  between the braces. `Ship` is the type, by name. `self` is the module
  itself, so that `space.draw_ship` still works.
- `std::picture.{self, Picture}` does the same for `picture` and its type
  `Picture`.

`scene` now makes a ship with `Ship{...}` and hands back a `Picture`.
`space.nomi` imports `Picture` the same way.

The functions keep their module in front: `space.draw_ship(ship)`,
`picture.group()`. That is on purpose. A reader of `main.nomi` can see
where each function comes from without looking it up.

## A function that belongs to a type

One more refactoring. `draw_ship` only makes sense for a ship: it takes a
`Ship` and draws it. A function like that can belong to the type. In the
program below, `draw_ship` has moved inside `struct Ship` in
`space.nomi`, below the fields, under a shorter name, `draw`. Read both
tabs, then press **Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:    Float
    y:    Float
    size: Float

    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.scale(ship.size)
        |> picture.move(ship.x, ship.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

### A type's functions

The functions that belong to `Ship` go inside `struct Ship`, after its
fields and a blank line, before its `end`. A function in there is called
with the type's name and a dot in front: `Ship.draw(ship)`. That reads as "the ship's own
`draw`", so the name no longer needs `_ship` on its end.

When the program gets a second thing to draw, a star, it can have a
`draw` too, and `Star.draw(star)` and `Ship.draw(ship)` will not be mixed
up.

`sky` takes no ship, so it stays outside, a function of the module.

Every call still says where its function comes from: its type, as in
`Ship.draw(ship)`, or its module, as in `space.sky()` and
`picture.group()`. The rest of this book writes programs this way: types
imported by name, and each call with its type or its module in front.

## Predict it

This program draws nothing. It has a type, `Box`, with two functions of
its own inside `struct Box`. Decide the four numbers, then press **Show me**.

```nomi-run predict
struct Box
    width:  Float
    height: Float

    fn area(box: Box) -> Float
        box.width * box.height
    end

    fn doubled(box: Box) -> Box
        {..box, width: box.width * 2}
    end
end

fn main()
    small = Box{width: 3, height: 4}
    wide = Box.doubled(small)

    dbg Box.area(small)
    dbg Box.area(wide)
    dbg wide.width
    dbg small.width
end
```
<!-- expect
dbg line 18: Box.area(small) = 12.0
dbg line 19: Box.area(wide) = 24.0
dbg line 20: wide.width = 6.0
dbg line 21: small.width = 3.0
-->

The answers are 12.0, 24.0, 6.0 and 3.0. `Box.area(small)` is 3 times 4.
`Box.doubled(small)` hands back a copy twice as wide, so `wide` is 6 by 4
and its area is 24. `small` is still 3 wide: a changed copy leaves the
first value as it was.

Each call names the type and then the function, so you can find the code
that runs: `Box.area` is the `area` inside `struct Box`.

## What goes where

There is no one right way to sort a program into files. These habits
help.

- A function that works on one type goes inside that type's declaration.
- Put together what belongs together. `space.nomi` is about the things
  in the scene and how they look.
- `main.nomi` holds `main` and what this one program does.
- In a file, put `main` first and each function below the one that calls
  it. A reader meets what the program does before how it does it.
- Name a file for what is in it, and a function for what it does or what
  it hands back.
- Do not split too early. A program of 20 lines is easier to read in one
  file.

Naming things is known as one of the hardest parts of programming. A
first name is rarely the last one: as a program changes, a name that fit
stops fitting, and the code is refactored again. Often there is no right
answer, for a name or for where a piece of code goes, only one that
reads more clearly than another.

This chapter's program shows it. `Ship.draw` is named for what it does
and `sky` for what it hands back, and you could argue that the two do not
match. Some programmers would name both the same way, and others would
leave them as they are. That is a matter of taste.

Do not let questions like these paralyze you. Build the thing first, with
the names and the files that come to mind. A program that works can
always be refactored later.

## Your turn

### A star in the sky

The goal has a star at 120, 90, behind the ship. `space.nomi` already has
a struct `Star` with a `draw` of its own, and `main.nomi` does not use
it. Fix `main.nomi` so that your picture has the star too.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:    Float
    y:    Float
    size: Float

    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.scale(ship.size)
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

```nomi-hint
Star has to be imported by name, like Ship. Add it between the braces: space.{self, Ship, Star}.
```

```nomi-hint
In scene, make a star with Star{x: 120, y: 90}.
```

```nomi-hint
Add Star.draw(star) to the list, after the sky and before the ship.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    star = Star{x: 120, y: 90}

    [space.sky(), Star.draw(star), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:    Float
    y:    Float
    size: Float

    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.scale(ship.size)
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 120.0, y: 90.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -250.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 120.0, y: 90.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -220.0, y: 50.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Restore
-->

### The other tab

`Ship.grown` should hand back a ship twice the size. The tests in
`main.nomi` say it does not. The tests are right, and `grown` is in
`space.nomi`, inside `struct Ship`. Fix it there until both tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Ship

// The checks below run when you press Check. You don't need to change them.
// The mistake is in space.nomi.
test "a ship of 50% grows to 100%"
    ship = Ship{x: 10, y: 20, size: 50%}

    assert Ship.grown(ship).size == 100%
end

test "a ship of 100% grows to 200%"
    ship = Ship{x: 10, y: 20, size: 100%}

    assert Ship.grown(ship).size == 200%
end

// FILE: space.nomi
struct Ship
    x:    Float
    y:    Float
    size: Float

    fn grown(ship: Ship) -> Ship
        {..ship, size: ship.size + 10%}
    end
end
```

```nomi-hint
Open the space.nomi tab. grown adds 10% to the size.
```

```nomi-hint
Twice the size is ship.size * 2.
```

```nomi-solution
// FILE: main.nomi
import space.Ship

// The checks below run when you press Check. You don't need to change them.
// The mistake is in space.nomi.
test "a ship of 50% grows to 100%"
    ship = Ship{x: 10, y: 20, size: 50%}

    assert Ship.grown(ship).size == 100%
end

test "a ship of 100% grows to 200%"
    ship = Ship{x: 10, y: 20, size: 100%}

    assert Ship.grown(ship).size == 200%
end

// FILE: space.nomi
struct Ship
    x:    Float
    y:    Float
    size: Float

    fn grown(ship: Ship) -> Ship
        {..ship, size: ship.size * 2}
    end
end
```

## What you learned

- **Refactoring** is changing how a program is written without changing
  what it does.
- A type's declaration holds the functions that belong to it, after its
  fields. One inside `struct Ship` is called through the type:
  `Ship.draw(ship)`.
- A **module** is a file of code. `import space` brings in `space.nomi`,
  and `space.sky()` calls the `sky` in it.
- `import space.{self, Ship}` also brings the type `Ship` in by name.
- Every call says where its function comes from: its type or its module.

Next: [Remembering](/book/remembering/), where the ship keeps going from
where it was a moment ago.
