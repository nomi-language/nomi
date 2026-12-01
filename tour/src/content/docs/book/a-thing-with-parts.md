---
title: "14. A thing with parts"
description: "Learn Programming with Nomi, chapter 14: put a place and a size together in one value, a struct with named fields, and make a changed copy of it."
---

A ship in a picture has a place and a size. So far those would be three
separate numbers, and a function that draws the ship would need all three
as inputs. In this chapter the three numbers travel together, as one
value with one name.

## A ship

Press **Run** on the program below. It draws one ship on a night sky.

```nomi-run
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn main()
    ship = Ship{x: -100, y: 50, size: 100}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -100, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

Read `main` first. It makes one value, names it `ship`, and hands it to
`draw`. That one value holds three numbers.

### A type of your own

The lines from `struct Ship` to its `end` describe a new type, called
`Ship`. A type made of named parts is called a **struct**, short for
structure.

- Each part is called a **field**. `Ship` has three: `x`, `y` and `size`.
- Each field has a name and, after the colon, a type. All three here are
  `Int`.
- The name of a type starts with a capital letter, as `Int` and `Bool` do.

These lines draw nothing and make no ship. They only say what every ship
has.

### Making one

`Ship{x: -100, y: 50, size: 100}` makes a ship. It is the type's name,
then braces, and inside them a value for each field by name.

The three numbers are now one value. It can have one name, go into a
function as one input, and come back from a function as one result. A
ship that later needs a fourth number gets it in one place, the struct.

### Reading a field

`draw` takes one input, `ship`, of type `Ship`. To get one of its numbers
it writes the value, a dot, and the field's name:

- `ship.size` is 100, and goes to `picture.size`.
- `ship.x` is -100 and `ship.y` is 50, and they go to `picture.move`.

## Change it

The program below is the same one. Make these changes in `main`, and
press **Run** after each.

1. Change `x: -100` to `x: 100`. The ship moves to the right side.
2. Change `size: 100` to `size: 200`. The ship is twice as big.
3. Add a second ship. Under the line that makes `ship`, write
   `small = Ship{x: -120, y: -60, size: 50}`. Then add `draw(small)` to
   the list, after `draw(ship)`. One `draw` function draws both.
4. Take `, size: 50` out of the second ship. The message says
   `missing field 'size' of Ship`: every ship needs all three fields.
5. Leave it out, and in the struct change `size: Int` to
   `size: Int = 100`. The program runs again, and the second ship is
   size 100. The value after `=` is a **default**: a ship that gives no
   size gets that one.

```nomi-run
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn main()
    ship = Ship{x: -100, y: 50, size: 100}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -100, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

## A changed copy

A value in Nomi never changes once it is made. To get a ship that is
somewhere else, you make a new ship that is a copy of the old one with
one field different.

`{..ship, x: 150}` is such a copy. The two dots and the name say "all the
fields of `ship`", and what follows the comma replaces one of them.

This program draws nothing. It makes a ship, makes a changed copy, and
prints four values. Decide what each line prints, then press **Show me**.

```nomi-run predict
struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn main()
    ship = Ship{x: 0, y: 50, size: 100}
    moved = {..ship, x: 150}

    dbg moved.x
    dbg moved.size
    dbg ship.x
    dbg moved
end
```
<!-- expect
dbg line 11: moved.x = 150
dbg line 12: moved.size = 100
dbg line 13: ship.x = 0
dbg line 14: moved = Ship{x: 150, y: 50, size: 100}
-->

- `moved.x` is 150, the field that was replaced.
- `moved.size` is 100, copied from `ship`.
- `ship.x` is still 0. Making the copy did not touch `ship`.
- The last line prints the whole of `moved`, written the way you would
  write it in a program.

## A ship that flies

A changed copy and a tick make a ship that moves. Press **Play** on the
program below.

```nomi-run
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn scene(tick: Int) -> picture.Picture
    home = Ship{x: 0, y: 50, size: 100}
    ship = {..home, x: tick % 500 - 250}

    [sky(), draw(ship)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

`scene` runs once for every tick, as in chapter 9. Each time, it makes
`home`, a ship in the middle, and then `ship`, a copy of `home` whose `x`
comes from the tick. `tick % 500 - 250` runs from -250 to 249 and starts
again, as in chapter 10, so the ship crosses the canvas and comes back in
on the left.

## A file for the ship

The program above is about 40 lines, and only eight of them are about
flying. The rest say what a ship is and how to draw it, and they will be
the same in every program that has this ship. Code that many programs
use can go in a file of its own.

The program below is the same one in two files. It has two tabs above
its code, `main.nomi` and `space.nomi`. Click each tab and read it, then
press **Play**. It does what it did before.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture
    space
end

fn scene(tick: Int) -> picture.Picture
    home = space.Ship{x: 0, y: 50, size: 100}
    ship = {..home, x: tick % 500 - 250}

    [space.sky(), space.draw(ship)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end

// FILE: space.nomi
import std::picture

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220, y: 50}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

### Two files

`space.nomi` holds what a ship is: the struct `Ship`, the function `draw`
that makes its picture, and `sky`. `main.nomi` holds what this program
does with one: `scene` and `main`. A file of code is called a
**module**.

### Using a module

`main.nomi` begins with `import`, as every program in this book has. The
new line there is `space`. It brings in the file `space.nomi`, named
without its ending, the same way `std::picture` brings in a module that
comes with Nomi.

After that, `main.nomi` uses what `space` holds by its name and a dot:
`space.Ship`, `space.sky()` and `space.draw(ship)`. You have written
`picture.circle(60)` since chapter 1. `picture` is a module too, one that
somebody else wrote.

### Try it

1. Open `space.nomi` and change the dome's `.White` to `.Yellow`. Press
   **Play**. Nothing in `main.nomi` changed, and its ship did.
2. Open `main.nomi` and add a second ship to the list in `scene`:
   `space.draw({..ship, y: -50})`. Both ships come from the one `draw`.

Sorting code into files is part of writing a program: what belongs
together goes together, and a reader of `main.nomi` sees only what this
program is about. The chapters after this one keep the ship in
`space.nomi`.

## Your turn

### Where the ship is

This ship should be small and in the lower right corner, as the goal's
is. It is the right size, but it sits in the middle. Fix `draw` so that
it puts the ship where its fields say.

```nomi-run lesson
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(0, 0)
end

fn main()
    ship = Ship{x: 120, y: -80, size: 50}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0, y: 0}
Save
Size{percent: 50}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

```nomi-hint
The last step of draw moves the ship to 0, 0 whatever the ship is. Read the place from the ship instead, the way the step before it reads the size.
```

```nomi-solution
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn main()
    ship = Ship{x: 120, y: -80, size: 50}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 120, y: -80}
Save
Size{percent: 50}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

### A bigger ship

`grown` should hand back a copy of a ship that is twice the size and in
the same place. It hands back the same ship. Fix it until both tests
pass.

```nomi-run lesson
struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn grown(ship: Ship) -> Ship
    ship
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    ship = Ship{x: 10, y: 20, size: 50}

    assert grown(ship).size == 100
end

test "grown keeps the place"
    ship = Ship{x: 10, y: 20, size: 50}

    assert grown(ship).x == 10
    assert grown(ship).y == 20
end
```

```nomi-hint
Make a changed copy, as in {..ship, x: 150}, but replace size, not x.
```

```nomi-hint
The new size is the old one times two: ship.size * 2.
```

```nomi-solution
struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn grown(ship: Ship) -> Ship
    {..ship, size: ship.size * 2}
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    ship = Ship{x: 10, y: 20, size: 50}

    assert grown(ship).size == 100
end

test "grown keeps the place"
    ship = Ship{x: 10, y: 20, size: 50}

    assert grown(ship).x == 10
    assert grown(ship).y == 20
end
```

### Straight up

This ship flies across the sky. Make it rise from the bottom of the
canvas to the top instead, in the middle, and start again at the bottom,
as the goal's does. Change the line that makes the copy.

```nomi-run lesson
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn scene(tick: Int) -> picture.Picture
    home = Ship{x: 0, y: 0, size: 100}
    ship = {..home, x: tick % 500 - 250}

    [sky(), draw(ship)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250, y: 0}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220, y: 0}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

```nomi-hint
The copy replaces x. Replace y instead, so that x stays 0, as it is in home.
```

```nomi-hint
The canvas is 300 high, from -150 at the bottom to 150 at the top. tick % 300 - 150 runs from -150 to 149 and starts again.
```

```nomi-solution
import
    std::canvas
    std::picture
end

struct Ship
    x:    Int
    y:    Int
    size: Int
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(ship: Ship) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.size(ship.size)
    |> picture.move(ship.x, ship.y)
end

fn scene(tick: Int) -> picture.Picture
    home = Ship{x: 0, y: 0, size: 100}
    ship = {..home, y: tick % 300 - 150}

    [sky(), draw(ship)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0, y: -150}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0, y: -120}
Save
Size{percent: 100}
Save
Move{x: 0, y: 10}
Circle{radius: 20, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90, height: 20, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

## What you learned

- A **struct** is a type of your own, made of named parts called
  **fields**. `struct Ship` says what every ship has.
- `Ship{x: 0, y: 50, size: 100}` makes a value of that type, with a value
  for every field.
- A field can have a default, as in `size: Int = 100`. A ship made with
  no size gets that one.
- `ship.x` reads one field.
- `{..ship, x: 150}` makes a copy with one field changed. The ship it was
  copied from stays as it was.
- A **module** is a file of code. `import space` brings in `space.nomi`,
  and `space.draw` is the `draw` in it.

Next: [Remembering](/book/remembering/), where the ship keeps going from
where it was a moment ago.
