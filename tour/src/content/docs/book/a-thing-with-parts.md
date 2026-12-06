---
title: "13. A thing with parts"
description: "Learn Programming with Nomi, chapter 13: put a place and a size together in one value, a struct with named fields, and make a changed copy of it."
---

A ship in a picture has a place and a size. So far those would be three
separate numbers, and a function that draws the ship would need all three
as inputs. In this chapter the three numbers travel together, as one
value with one name.

This is what the chapter builds: a ship that flies across a night sky.
Press **Play**, and watch it cross the canvas and come back in on the
left.

```nomi-run preview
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

    [sky(), draw(ship)]
    |> picture.group()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

Start from the program in the editor below. It draws the same ship,
standing still on the night sky, but with no struct yet. `sky` draws the
night: a black rectangle the size of the canvas. `draw` draws the ship and
takes three inputs, its place `x` and `y` and its `size`, and `main` calls
it with three numbers. Press **Run** to see the ship. The rest of this
chapter changes this program, step by step, into the one above.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [sky(), draw(-100, 50, 100%)]
    |> picture.group()
    |> canvas.show()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end

fn draw(x: Float, y: Float, size: Float) -> picture.Picture
    dome =
        picture.circle(20)
        |> picture.fill(.White)
        |> picture.move(0, 10)

    body =
        picture.rectangle(90, 20)
        |> picture.fill(.Gray)

    [dome, body]
    |> picture.group()
    |> picture.scale(size)
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -100.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

## A ship

The ship comes in two steps. At the first step it stands still on the
night sky, and the three numbers `draw` takes become one value of a new
type, `Ship`. Later in this chapter it flies.

### A type of your own

The lines from `struct Ship` to its `end` describe a new type, called
`Ship`. A type made of named parts is called a **struct**, short for
structure. Add these lines above `main`:

```nomi
struct Ship
    x:    Float
    y:    Float
    size: Float
end
```

- Each part is called a **field**. `Ship` has three: `x`, `y` and `size`.
- Each field has a name and, after the colon, a type. All three are
  `Float`. A percent is a Float too: `100%` is 1.0.
- The name of a type starts with a capital letter, as `Int` and `Bool` do.

These lines draw nothing and make no ship. They only say what every ship
has. Press **Run**: the picture is the same, because nothing uses `Ship`
yet.

### Making one

Now `main` makes one value, names it `ship`, and hands it to `draw`. That
one value holds three numbers. Change `main` to this:

```nomi
fn main()
    ship = Ship{x: -100, y: 50, size: 100%}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
end
```

`Ship{x: -100, y: 50, size: 100%}` makes a ship. It is the type's name,
then braces, and inside them a value for each field by name.

The three numbers are now one value. It can have one name, go into a
function as one input, and come back from a function as one result. A
ship that later needs a fourth number gets it in one place, the struct.

The program has an error until the next step: `draw` still takes three
numbers, and `main` now hands it one ship.

### Reading a field

`draw` now takes one input, `ship`, of type `Ship`. To get one of its
numbers it writes the value, a dot, and the field's name. Change `draw`
to this:

```nomi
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```

- `ship.size` is 100%, and goes to `picture.scale`.
- `ship.x` is -100 and `ship.y` is 50, and they go to `picture.move`.

Press **Run**. `main` draws the ship once, where its fields say, so at
this step the ship stands where it stood before.

## Change it

Your program should now match this one. If yours does not run, go on
with this one. Make these changes in `main`, and press **Run** after each.

1. Change `x: -100` to `x: 100`. The ship moves to the right side.
2. Change `size: 100%` to `size: 200%`. The ship is twice as big.
3. Add a second ship. Under the line that makes `ship`, write
   `small = Ship{x: -120, y: -60, size: 50%}`. Then add `draw(small)` to
   the list, after `draw(ship)`. One `draw` function draws both.
4. Take `, size: 50%` out of the second ship. The message says
   `missing field 'size' of Ship`: every ship needs all three fields.
5. Leave it out, and in the struct change `size: Float` to
   `size: Float = 100%`. The program runs again, and the second ship is
   size 100%. The value after `=` is a **default**: a ship that gives no
   size gets that one.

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
    ship = Ship{x: -100, y: 50, size: 100%}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -100.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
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
    x:    Float
    y:    Float
    size: Float
end

fn main()
    ship = Ship{x: 0, y: 50, size: 100%}
    moved = {..ship, x: 150}

    dbg moved.x
    dbg moved.size
    dbg ship.x
    dbg moved
end
```
<!-- expect
dbg line 11: moved.x = 150.0
dbg line 12: moved.size = 1.0
dbg line 13: ship.x = 0.0
dbg line 14: moved = Ship{x: 150.0, y: 50.0, size: 1.0}
-->

- `moved.x` is 150.0, the field that was replaced.
- `moved.size` is 1.0, which is 100%, copied from `ship`.
- `ship.x` is still 0.0. Making the copy did not touch `ship`.
- The last line prints the whole of `moved`, written the way you would
  write it in a program.

## A ship that flies

A changed copy and a tick make a ship that moves. Start from the still
ship, the program of [Change it](#change-it) without your changes, in the
editor below.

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
    ship = Ship{x: -100, y: 50, size: 100%}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -100.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

A new function, `scene`, makes each picture. Add it below `main`:

```nomi
fn scene(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(500)
        |> Int.to_float()

    home = Ship{x: 0, y: 50, size: 100%}
    ship = {..home, x: time - 250}

    [sky(), draw(ship)]
    |> picture.group()
end
```

Each time, it makes `time` from the tick, with the pipeline of
[chapter 9](/book/round-and-round/#a-sun-that-comes-back): a Float that
runs from 0 to 499 and starts again.

Then it makes `home`, a ship in the middle, and `ship`, a copy of `home`
whose `x` is `time - 250`. That runs from -250 to 249, so the ship
crosses the canvas and comes back in on the left.

Last, `scene` puts the sky and `ship` in one picture, as `main` does now,
and hands it back. `sky` and `draw` stay as they are. Press **Run**: the
ship still stands still, because nothing calls `scene` yet.

`main` no longer shows one picture. It hands `scene` to `canvas.animate`,
as in [chapter 8](/book/time-is-a-number/#handing-over-a-function), and
`canvas.animate` runs `scene` once for every
[tick](/book/time-is-a-number/#handing-over-a-function). Change `main` to
this:

```nomi
fn main()
    canvas.animate(scene)
end
```

Press **Run**. The ship crosses the canvas and comes back in on the left.
The button reads **Stop** while it flies.

Your program should now match this one, the one from the top of the
chapter. If yours does not run, go on with this one. Press **Play**.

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

    [sky(), draw(ship)]
    |> picture.group()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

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
    x:    Float
    y:    Float
    size: Float
end

fn main()
    ship = Ship{x: 120, y: -80, size: 50%}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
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
    |> picture.scale(ship.size)
    |> picture.move(0, 0)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{factor: 0.5}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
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
    x:    Float
    y:    Float
    size: Float
end

fn main()
    ship = Ship{x: 120, y: -80, size: 50%}

    [sky(), draw(ship)]
    |> picture.group()
    |> canvas.show()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 120.0, y: -80.0}
Save
Scale{factor: 0.5}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

### A bigger ship

`grown` should hand back a copy of a ship that is twice the size and in
the same place. It hands back the same ship. Fix it until both tests
pass.

```nomi-run lesson
struct Ship
    x:    Float
    y:    Float
    size: Float
end

fn grown(ship: Ship) -> Ship
    ship
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    ship = Ship{x: 10, y: 20, size: 50%}

    assert grown(ship).size == 100%
end

test "grown keeps the place"
    ship = Ship{x: 10, y: 20, size: 50%}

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
    x:    Float
    y:    Float
    size: Float
end

fn grown(ship: Ship) -> Ship
    {..ship, size: ship.size * 2}
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    ship = Ship{x: 10, y: 20, size: 50%}

    assert grown(ship).size == 100%
end

test "grown keeps the place"
    ship = Ship{x: 10, y: 20, size: 50%}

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

    home = Ship{x: 0, y: 0, size: 100%}
    ship = {..home, x: time - 250}

    [sky(), draw(ship)]
    |> picture.group()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250.0, y: 0.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220.0, y: 0.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

```nomi-hint
The copy replaces x. Replace y instead, so that x stays 0, as it is in home.
```

```nomi-hint
The canvas is 300 high, from -150 at the bottom to 150 at the top. With Int.remainder(300) in the pipeline, time - 150 runs from -150 to 149 and starts again.
```

```nomi-solution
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
        |> Int.remainder(300)
        |> Int.to_float()

    home = Ship{x: 0, y: 0, size: 100%}
    ship = {..home, y: time - 150}

    [sky(), draw(ship)]
    |> picture.group()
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
    |> picture.scale(ship.size)
    |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -150.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Save
Scale{factor: 1.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Restore
-->

## What you learned

- A **struct** is a type of your own, made of named parts called
  **fields**. `struct Ship` says what every ship has.
- `Ship{x: 0, y: 50, size: 100%}` makes a value of that type, with a value
  for every field.
- A field can have a default, as in `size: Float = 100%`. A ship made with
  no size gets that one.
- `ship.x` reads one field.
- `{..ship, x: 150}` makes a copy with one field changed. The ship it was
  copied from stays as it was.

Next: [More than one file](/book/more-than-one-file/), where the ship
gets a file of its own.
