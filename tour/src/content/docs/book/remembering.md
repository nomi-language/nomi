---
title: "15. Remembering"
description: "Learn Programming with Nomi, chapter 15: keep a value from one tick to the next, a state, and make each new state from the old one."
---

Every moving picture so far was worked out from the tick alone: give
`scene` a tick, and it says where everything is. That gets hard for a
ship that bounces between two walls. A formula for where it is at any
tick exists, but it is not easy to find. A rule for what happens next is
easy: move a little, and turn around at a wall. In this chapter the
program keeps a value from one tick to the next, so it can follow a rule
like that.

This is what the chapter builds: a ship that bounces between two walls.
Press **Play**. The ship crosses to the right wall, turns around, and goes
back to the left one, over and over. **Output** under the picture shows
the ship's speed: 2.0 while it goes right, and -2.0 while it goes left.

```nomi-run preview
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg moved.speed

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -90.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

You build it in the program below. It is the program from the end of
[chapter 14](/book/more-than-one-file/#a-function-that-belongs-to-a-type),
with one difference: the ship has a `speed` in place of its `size`, so
`draw` in `space.nomi` has no `picture.scale` line. Nothing uses `speed`
yet. Press **Play**: the ship flies across the sky from left to right,
over and over, and `scene` works out where it is from the tick. The rest
of the chapter changes this program, step by step, into the one at the
top.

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

    home = Ship{x: 0, y: 50, speed: 1}
    ship = {..home, x: time - 250}

    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -250.0, y: 50.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -220.0, y: 50.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## A ship that drifts

The ship comes in two steps. At the first step it drifts to the right,
leaves the canvas at the edge and does not come back. Later in this
chapter it turns around at the walls. `space.nomi` stays as it is: every
step is in `main.nomi`.

The clock still ticks 60 times a second, as it has since
[chapter 8](/book/time-is-a-number/#handing-over-a-function). What is
different is what the program gets at each tick.

- With `canvas.animate(scene)`, `scene` gets the count of ticks so far, and
  has to work the whole picture out from that one number.
- With `canvas.run`, the program gets back the ship it made at the tick
  before, and makes the next one from it. Nothing here needs the count, so
  no input in this program is called `tick`.

Use `canvas.animate` when the picture is easy to work out from how much
time has passed, and `canvas.run` when it is easier to say what happens
next.

### Three pieces

- `start` is the ship as it is at the beginning.
- `step` takes the ship as it is now and hands back the ship as it is one
  tick later. Here that is a copy moved to the right by its `speed`.
- `scene` takes a ship and hands back the picture to show for it.

Add `step` under `main`:

```nomi
fn step(ship: Ship, _input: Input) -> Ship
    {..ship, x: ship.x + ship.speed}
end
```

`step` names `Input`, which comes from `std::canvas`. Your program has an
error at `Input` until you change the import at the top of `main.nomi`
to bring it in, beside `canvas` itself:

```nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end
```

`step` has a second input, `_input`, which this program does not use. The
underscore at the start of its name says so.
[Chapter 16](/book/a-small-game/) uses it.

Nothing calls `step` yet, so **Play** shows the ship flying by as before.

Change `scene` to this. It takes a ship in place of the tick, and draws
it in front of the sky:

```nomi
fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end
```

The program has an error now, at `canvas.animate(scene)` in `main`:
`canvas.animate` hands `scene` a tick, and `scene` takes a ship. It has
an error until the next step.

Change `main` to this. It makes a ship called `start` and hands three
things to `canvas.run`:

```nomi
fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end
```

`step` and `scene` are handed over by name, with no parentheses, as
`scene` was to `canvas.animate` in
[chapter 8](/book/time-is-a-number/#handing-over-a-function).

The error is gone. Press **Play**: the ship starts on the left, drifts to
the right and leaves the canvas.

### What happens each tick

`canvas.run` keeps one ship. Each tick it calls `step` with the ship it
has, keeps the ship that comes back in its place, and shows `scene` of
it.

- At the start it has `start`, with `x` at -150.0.
- After one tick it has `step(start)`, with `x` at -148.0.
- After two ticks it has the step of that one, with `x` at -146.0.

You can watch this happen. In `step`, under
`{..ship, x: ship.x + ship.speed}`, add a line: `|> dbg`. It prints the
ship it is handed and passes it on, so **Output** under the picture shows
the ship that `step` made at each tick. Drag the slider to tick 1, then
tick 2, and read `x`.

The value that is kept from tick to tick is called the **state**. Here the
state is one `Ship`. No ship is ever changed: each tick makes a new one
from the old one, as a changed copy did in
[chapter 13](/book/a-thing-with-parts/#a-changed-copy).

## Change it

Your program should now match this one, apart from the `|> dbg` line. If
yours does not run, go on with this one. The ship drifts to the right and
leaves the canvas. Make these changes, and press **Play** after each.

1. In `main`, change `speed: 2` to `speed: 5`. The ship crosses faster.
2. Change the speed to `-2`, and `x: -150` to `x: 150`. The ship starts
   on the right and drifts left.
3. In `step`, change `x: ship.x + ship.speed` to
   `y: ship.y + ship.speed`. The ship now rises or sinks, and its `x`
   stays where it started.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    {..ship, x: ship.x + ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -90.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## Predict it

This program draws nothing. `drift` does what `step` did, without the
second input, so the program can call it itself. It makes a ship and
steps it twice. Decide what the three lines print, then press
**Show me**.

```nomi-run predict
// FILE: main.nomi
import space.Ship

fn main()
    first = Ship{x: 0, y: 0, speed: 3}
    second = drift(first)
    third = drift(second)

    dbg second.x
    dbg third.x
    dbg first.x
end

fn drift(ship: Ship) -> Ship
    {..ship, x: ship.x + ship.speed}
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
        |> picture.move(ship.x, ship.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```
<!-- expect
dbg line 8: second.x = 3.0
dbg line 9: third.x = 6.0
dbg line 10: first.x = 0.0
-->

`second.x` is 3.0 and `third.x` is 6.0: each step starts from the ship
before it. `first.x` is still 0.0. `canvas.run` does the same thing, once a tick,
and keeps only the newest ship.

## A ship that bounces

The second step goes on from the drifting ship. This is the program from
[Change it](#change-it), before your changes. The ship drifts to the
right and leaves the canvas.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    {..ship, x: ship.x + ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -90.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

To turn around at the walls, `step` will do two things. It makes
`moved`, the ship one step further along. Then it asks a question about
it and hands back one of two ships. The question and the second ship come
from two new functions. Add them under `step`, in `main.nomi`:

```nomi
fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end
```

- `is_at_wall` answers `True` when the ship has gone past 150 on the right
  or -150 on the left.
- `turned` hands back a copy with the speed flipped. The minus sign in
  front of `ship.speed` makes 2 into -2 and -2 into 2.

Nothing calls them yet, so **Play** shows the same drift.

Change `step` to this:

```nomi
fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg moved.speed

    if is_at_wall(moved) then turned(moved) else moved
end
```

`if is_at_wall(moved) then turned(moved) else moved` picks the turned
ship at a wall and the moved one everywhere else. Press **Play**: the
ship crosses to the right wall, turns around, and goes back to the left
one.

After a turn the speed stays flipped, because it is part of the state.
The next step starts from that ship, so it moves the other way. The ship
remembers which way it is going.

Nothing in `step` works out where the ship is from the time. It only says
what happens next. In [chapter 16](/book/a-small-game/) the keys steer the
ship, and then no formula of the tick could say where it is, because the
program cannot know ahead of time what the reader will press.

Your program should now match this one, the bouncing ship from the top
of the chapter. If yours does not run, go on with this one. Press
**Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg moved.speed

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -90.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

`step` prints the speed with `dbg`. Drag the slider to where the ship
meets the right wall, near tick 150, and move it slowly across: the
speed goes from 2.0 to -2.0.

## Your turn

### Sinking

This ship should sink from the top of the canvas, straight down, as the
goal's does. It drifts to the right. Fix `step`.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: 120, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    {..ship, x: ship.x + ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 120.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 60.0, y: 120.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

```nomi-hint
step replaces x. Replace y instead.
```

```nomi-hint
Going down makes y smaller, so take the speed away: ship.y - ship.speed.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: 120, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    {..ship, y: ship.y - ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 120.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

### A wall on both sides

`is_at_wall` should be `True` when a ship is past 150 on the right or past
-150 on the left. It only knows about the right wall. Fix it until all
three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Ship

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150
end

// The checks below run when you press Check. You don't need to change them.
test "past the right wall"
    ship = Ship{x: 151, y: 0, speed: 2}

    assert is_at_wall(ship)
end

test "past the left wall"
    ship = Ship{x: -151, y: 0, speed: -2}

    assert is_at_wall(ship)
end

test "in the middle"
    ship = Ship{x: 0, y: 0, speed: 2}

    assert not is_at_wall(ship)
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
        |> picture.move(ship.x, ship.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

```nomi-hint
Join two questions with or, as in chapter 11. The second asks whether x is less than -150.
```

```nomi-solution
// FILE: main.nomi
import space.Ship

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

// The checks below run when you press Check. You don't need to change them.
test "past the right wall"
    ship = Ship{x: 151, y: 0, speed: 2}

    assert is_at_wall(ship)
end

test "past the left wall"
    ship = Ship{x: -151, y: 0, speed: -2}

    assert is_at_wall(ship)
end

test "in the middle"
    ship = Ship{x: 0, y: 0, speed: 2}

    assert not is_at_wall(ship)
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
        |> picture.move(ship.x, ship.y)
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

### Up and down

This ship should bounce between the top and the bottom, as the goal's
does, turning around when its `y` goes above 120 or below -120. It rises
and never comes back. Fix `is_at_wall`.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: 100, speed: 4}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, y: ship.y + ship.speed}

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 100.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 220.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

```nomi-hint
This ship moves along y, and is_at_wall asks about x, so its answer is never True.
```

```nomi-hint
Ask about y, with the numbers from the task: ship.y > 120 or ship.y < -120.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: 100, speed: 4}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, y: ship.y + ship.speed}

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.y > 120 or ship.y < -120
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
    |> picture.group()
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 100.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## What you learned

- A **state** is a value the program keeps from one tick to the next.
- `canvas.animate` hands your function the count of ticks. `canvas.run`
  hands it the state from the tick before.
- `canvas.run(start, step, scene)` starts with `start`, makes each new
  state by calling `step` with the old one, and shows `scene` of it.
- `step` never changes the state. It hands back a new one.
- What the program must remember goes in the state: here, which way the
  ship is going.
- An underscore at the start of an input's name says the function does
  not use that input.

Next: [A small game](/book/a-small-game/), where the keys steer the ship.
