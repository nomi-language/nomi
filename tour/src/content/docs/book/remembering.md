---
title: "15. Remembering"
description: "Learn Programming with Nomi, chapter 15: keep a value from one tick to the next, a state, and make each new state from the old one."
---

Every moving picture so far was worked out from the tick alone. A
picture made that way cannot remember anything, and a narwhal that turns
at a wall needs to remember that it turned. So the program has to keep
something from one tick to the next.

Start with the game as [chapter 14](/book/more-than-one-file/) left it.
Press **Play**: the narwhal swims to the right edge, jumps back to the
left, and starts again. In this chapter you change the game, step by
step, until the narwhal swims on its own and turns at the walls.

```nomi-run build
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: 12.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 5.5), (-23.0, 3.5), (-23.5, 1.0), (-17.0, -2.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

## A narwhal that drifts

In this part the narwhal drifts away. In
[the next](#a-narwhal-that-turns) it turns at the walls.

### A narwhal that stands still

Until now `scene` took the tick and worked out the narwhal from it. From
here on the program keeps a narwhal, and `scene` only draws the narwhal
it is handed. First the narwhal gets new fields.

- `place` is a `Place`, a struct with an `x` and a `y`. A field can hold
  a struct, and `narwhal.place.x` reads the `x` of the narwhal's place.
- `drift` is a `Drift`: how far the narwhal moves each tick, across and
  up. Nothing uses it yet.
- `stroke` counts the tail's beats, and the eye still blinks by `age`.
  In chapter 16 the tail beats only while the narwhal swims.
- `size` goes: the narwhal is drawn at its own size, which leaves it room
  to swim.

`new` makes the narwhal the game starts with, in the middle. In
`narwhal.nomi`, change everything above `swing` to this:

```nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
        }
    end

    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        Place.moved_to(shape, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end
```

In `main.nomi`, change `main` to show the new narwhal once, and `scene`
to draw the narwhal it is handed:

```nomi
fn main()
    canvas.show(scene(Narwhal.new()))
end

fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.show(scene(Narwhal.new()))
end

fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
        }
    end

    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        Place.moved_to(shape, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the narwhal swims its drift, and turns back at a wall"
    free = Narwhal.swum(Narwhal.new())
    turned = Narwhal.swum({..Narwhal.new(), place: Place{x: 188, y: 0}})

    assert free.place == Place{x: 1.5, y: 0.5}
    assert free.facing == 1
    assert turned.drift == Drift{across: -1.5, up: 0.5}
    assert turned.facing == -1
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```

Press **Play**: the narwhal stays in the middle and nothing moves, so
the button goes back to **Run**. In `new`, change `x: 0` to `x: -150`
and press **Run**: the narwhal is on the left. Put `0` back.

### Three pieces

Nothing makes a second narwhal from the first yet. `swum` will: it takes
the narwhal as it is now and hands back the narwhal one tick later. Add
it inside `struct Narwhal`, under `new`:

```nomi
// One tick of swimming on its own.
fn swum(narwhal: Narwhal) -> Narwhal
    place = Place{
        x: narwhal.place.x + narwhal.drift.across,
        y: narwhal.place.y + narwhal.drift.up,
    }

    {
        ..narwhal,
        place:,
        age:    narwhal.age + 1,
        stroke: narwhal.stroke + 1,
    }
end
```

- `place:` with nothing after the colon is short for `place: place`.
- `swum` adds 1 to `age` and to `stroke`. The tick no longer reaches
  `draw`, so the narwhal keeps its own count.

`main.nomi` gets `step`, which the game calls at each tick. Its second
input, `_input`, is not used here, and the underscore at the start of its
name says so. [Chapter 16](/book/a-small-game/) uses it for the keys.

The program now has three pieces.

- `Narwhal.new()` is the narwhal at the beginning.
- `step` takes a narwhal and hands back the narwhal one tick later.
- `scene` takes a narwhal and hands back the picture to show for it.

`canvas.run` takes all three, in place of the one function
`canvas.animate` takes. It begins with the first, calls `step` at each
tick to make the next narwhal, and shows `scene` of it. The import now
brings in `Input`, which `step` names. Change `main.nomi` to this:

```nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
        }
    end

    // One tick of swimming on its own.
    fn swum(narwhal: Narwhal) -> Narwhal
        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        {
            ..narwhal,
            place:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
        }
    end

    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        Place.moved_to(shape, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the narwhal swims its drift, and turns back at a wall"
    free = Narwhal.swum(Narwhal.new())
    turned = Narwhal.swum({..Narwhal.new(), place: Place{x: 188, y: 0}})

    assert free.place == Place{x: 1.5, y: 0.5}
    assert free.facing == 1
    assert turned.drift == Drift{across: -1.5, up: 0.5}
    assert turned.facing == -1
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```

Press **Run**: the narwhal drifts up and to the right, its tail beating,
and leaves the floor. The button becomes **Pause**.

What changed is what the program gets at each tick.

- `canvas.animate` hands `scene` the count of ticks, and the whole
  picture is worked out from that one number.
- `canvas.run` hands `step` the narwhal it made at the tick before.

Use `canvas.animate` when the time alone says what the picture is, and
`canvas.run` when the picture depends on what happened before.

### What happens each tick

`canvas.run` keeps one narwhal. Each tick it calls `step` with the
narwhal it has, keeps the narwhal that comes back in its place, and shows
`scene` of it.

- At the start it has `Narwhal.new()`, at `x` 0.0 and `y` 0.0.
- After one tick it has the step of that one, at 1.5 and 0.5.
- After two ticks it has the step of that one, at 3.0 and 1.0.

You can watch this happen. In `main.nomi`, change `step` to this:

```nomi
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    next = Narwhal.swum(narwhal)

    dbg next.place

    next
end
```

It names the new narwhal `next`, prints its place, and hands `next` back.
Press **Play**, then drag the slider to tick 1, then tick 2, and read
**Output** under the picture.

The value that is kept from tick to tick is called the **state**. Here
the state is one `Narwhal`. No narwhal is ever changed: each tick makes a
new one from the old one, a changed copy, as in
[chapter 13](/book/a-thing-with-parts/).

## Change it

Make these changes, and press **Play** after each.

1. In `new`, change `across: 1.5` to `across: 4`. The narwhal crosses
   faster.
2. Change `across: 4` to `across: -1.5`. The narwhal drifts left, tail
   first.
3. In `swum`, change `y: narwhal.place.y + narwhal.drift.up` to
   `y: narwhal.place.y`. The narwhal swims straight across, and
   **Output** shows its `y` staying at 0.0.
4. Press **Reset to this step** above your program, and then **Are you
   sure?**, to put your program back for the next part.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    next = Narwhal.swum(narwhal)

    dbg next.place

    next
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
        }
    end

    // One tick of swimming on its own.
    fn swum(narwhal: Narwhal) -> Narwhal
        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        {
            ..narwhal,
            place:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
        }
    end

    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        Place.moved_to(shape, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the narwhal swims its drift, and turns back at a wall"
    free = Narwhal.swum(Narwhal.new())
    turned = Narwhal.swum({..Narwhal.new(), place: Place{x: 188, y: 0}})

    assert free.place == Place{x: 1.5, y: 0.5}
    assert free.facing == 1
    assert turned.drift == Drift{across: -1.5, up: 0.5}
    assert turned.facing == -1
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```

## Predict it

This program draws nothing. `walked` does to a crab what `swum` does to
the narwhal. Decide what the three lines print, then press **Show me**.

```nomi-run predict
fn main()
    first = Crab{place: Place{x: 0, y: -100}, drift: Drift{across: 3, up: 0}}
    second = walked(first)
    third = walked(second)

    dbg second.place.x
    dbg third.place.x
    dbg first.place.x
end

// One tick of walking. A crab walks sideways.
fn walked(crab: Crab) -> Crab
    place = Place{
        x: crab.place.x + crab.drift.across,
        y: crab.place.y + crab.drift.up,
    }

    {..crab, place:}
end

struct Crab
    place: Place
    drift: Drift
end

struct Place
    x: Float
    y: Float
end

struct Drift
    across: Float
    up:     Float
end
```
<!-- expect
dbg line 6: second.place.x = 3.0
dbg line 7: third.place.x = 6.0
dbg line 8: first.place.x = 0.0
-->

`second.place.x` is 3.0 and `third.place.x` is 6.0: each step starts from
the crab before it. `first.place.x` is still 0.0. `canvas.run` does the
same thing, once a tick, and keeps only the newest narwhal.

## A narwhal that turns

Go on with your program. In this part `swum` asks about the new place:
past the left or the right wall, the drift across turns around, and past
the top or the bottom, the drift up does. Change `swum` to this:

```nomi
// One tick of swimming on its own. At a wall the narwhal turns back.
fn swum(narwhal: Narwhal) -> Narwhal
    // The walls. The screen is 400 wide and 300 high, and the narwhal
    // keeps its nose and tail inside it.
    side: Float = 188
    top: Float = 118
    bottom: Float = -138

    place = Place{
        x: narwhal.place.x + narwhal.drift.across,
        y: narwhal.place.y + narwhal.drift.up,
    }

    across =
        if place.x > side or place.x < -side then
            0 - narwhal.drift.across
        else
            narwhal.drift.across
        end

    up =
        if place.y > top or place.y < bottom then
            0 - narwhal.drift.up
        else
            narwhal.drift.up
        end

    {
        ..narwhal,
        place:,
        drift:  Drift{across:, up:},
        age:    narwhal.age + 1,
        stroke: narwhal.stroke + 1,
    }
end
```

- `side: Float = 188` gives the name a type. Without `: Float`, 188
  would be an `Int`, and Nomi does not compare a `Float` with an `Int`.
- `0 - narwhal.drift.across` turns 1.5 into -1.5 and -1.5 into 1.5.
- `Drift{across:, up:}` is short for `Drift{across: across, up: up}`.

So you can watch the turn, change `dbg next.place` in `step` to
`dbg next.drift`.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    next = Narwhal.swum(narwhal)

    dbg next.drift

    next
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
        }
    end

    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        Place.moved_to(shape, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the narwhal swims its drift, and turns back at a wall"
    free = Narwhal.swum(Narwhal.new())
    turned = Narwhal.swum({..Narwhal.new(), place: Place{x: 188, y: 0}})

    assert free.place == Place{x: 1.5, y: 0.5}
    assert free.facing == 1
    assert turned.drift == Drift{across: -1.5, up: 0.5}
    assert turned.facing == -1
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```

Press **Play**: the narwhal drifts to the right wall, turns, and drifts
back. Drag the slider to tick 126, where it meets the wall, and move it
slowly across: in **Output**, `across` goes from 1.5 to -1.5.

After a turn the drift stays turned, because it is part of the state. The
next step starts from that narwhal, so it keeps going the new way.

### Facing the way it swims

The narwhal swims back tail first. `draw` could flip it whenever its
drift across is below 0, but in chapter 16 a narwhal that stops should
still face the way it last swam. So `facing` goes in the state: 1 for
right and -1 for left. Make four changes in `narwhal.nomi`:

1. Under `stroke: Int`, add the field `facing: Float`.
2. In `new`, under `stroke: 0,`, add `facing: 1,`.
3. In `swum`, add `facing: if across < 0 then -1 else 1,` as the last
   field of the narwhal it hands back.
4. Change `draw` to this. It flips the shape with `picture.flip`, from
   [chapter 10](/book/decisions/), when the narwhal faces left.

```nomi
// The narwhal faces the way it last swam across: right or left.
fn draw(narwhal: Narwhal) -> Picture
    shape =
        [
            tail(narwhal.stroke),
            tusk(),
            body(narwhal.stroke),
            flipper(narwhal.stroke),
            eye(narwhal.age),
        ]
        |> picture.group()

    shown = if narwhal.facing < 0 then picture.flip(shape) else shape

    Place.moved_to(shown, narwhal.place)
end
```

In `main.nomi`, put `step` back to its one line, `Narwhal.swum(narwhal)`.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the narwhal swims its drift, and turns back at a wall"
    free = Narwhal.swum(Narwhal.new())
    turned = Narwhal.swum({..Narwhal.new(), place: Place{x: 188, y: 0}})

    assert free.place == Place{x: 1.5, y: 0.5}
    assert free.facing == 1
    assert turned.drift == Drift{across: -1.5, up: 0.5}
    assert turned.facing == -1
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```

Press **Play**: the narwhal turns around at each wall and swims on, nose
first.

Nothing in `swum` works out where the narwhal is from the time. It only
says what happens next. In [chapter 16](/book/a-small-game/) the keys
steer the narwhal, and no formula of the tick could say where that takes
it.

## Your turn

### A tail that stands still

This narwhal drifts and blinks, but its tail is still, and the goal's
beats. Fix `swum` in `narwhal.nomi`.

```nomi-run lesson
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            facing: if across < 0 then -1 else 1,
        }
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 45.0, y: 15.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

```nomi-hint
The tail, body and flipper go by narwhal.stroke. Look at what swum does to stroke.
```

```nomi-hint
swum adds 1 to age, but stroke stays 0 at every tick. Add stroke: narwhal.stroke + 1, under the line for age.
```

```nomi-solution
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.run(Narwhal.new(), step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 45.0, y: 15.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: 12.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 5.5), (-23.0, 3.5), (-23.5, 1.0), (-17.0, -2.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

### A wall on both sides

This file holds only the parts that move the narwhal. `swum` should turn
it at the left wall as well as at the right one. Fix it until all three
tests pass.

```nomi-run lesson
struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end
end

struct Place
    x: Float
    y: Float
end

struct Drift
    across: Float
    up:     Float
end

// The checks below run when you press Check. You don't need to change them.
test "at the right wall it turns back"
    narwhal = {..Narwhal.new(), place: Place{x: 187, y: 0}}
    turned = Narwhal.swum(narwhal)

    assert turned.drift.across == -1.5
    assert turned.facing == -1
end

test "at the left wall it turns back"
    narwhal = {
        ..Narwhal.new(),
        place:  Place{x: -187, y: 0},
        drift:  Drift{across: -1.5, up: 0.5},
        facing: -1,
    }

    turned = Narwhal.swum(narwhal)

    assert turned.drift.across == 1.5
    assert turned.facing == 1
end

test "in the middle it keeps going"
    kept = Narwhal.swum(Narwhal.new())

    assert kept.drift.across == 1.5
    assert kept.facing == 1
end
```

```nomi-hint
Press Check: the test at the left wall fails. Look at the question that decides across.
```

```nomi-hint
Join two questions with or, as in chapter 11, the way the question for up does: place.x > side or place.x < -side.
```

```nomi-solution
struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end
end

struct Place
    x: Float
    y: Float
end

struct Drift
    across: Float
    up:     Float
end

// The checks below run when you press Check. You don't need to change them.
test "at the right wall it turns back"
    narwhal = {..Narwhal.new(), place: Place{x: 187, y: 0}}
    turned = Narwhal.swum(narwhal)

    assert turned.drift.across == -1.5
    assert turned.facing == -1
end

test "at the left wall it turns back"
    narwhal = {
        ..Narwhal.new(),
        place:  Place{x: -187, y: 0},
        drift:  Drift{across: -1.5, up: 0.5},
        facing: -1,
    }

    turned = Narwhal.swum(narwhal)

    assert turned.drift.across == 1.5
    assert turned.facing == 1
end

test "in the middle it keeps going"
    kept = Narwhal.swum(Narwhal.new())

    assert kept.drift.across == 1.5
    assert kept.facing == 1
end
```

### Up and down

This narwhal starts near the top, swimming straight up. It should turn at
the top wall, as the goal's does, but it leaves the floor. Fix `swum` in
`narwhal.nomi`.

```nomi-run lesson
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Drift, Narwhal, Place}
end

fn main()
    // Near the top, swimming straight up.
    start = {
        ..Narwhal.new(),
        place: Place{x: 0, y: 100},
        drift: Drift{across: 0, up: 4},
    }

    canvas.run(start, step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.x > top or place.x < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 100.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 220.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: 12.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 5.5), (-23.0, 3.5), (-23.5, 1.0), (-17.0, -2.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

```nomi-hint
This narwhal moves along y, and the question that decides up asks about x, so its answer is never True.
```

```nomi-hint
Ask about y: place.y > top or place.y < bottom.
```

```nomi-solution
// FILE: main.nomi
//# The game: the narwhal, what one tick does to it, and what it looks like.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Drift, Narwhal, Place}
end

fn main()
    // Near the top, swimming straight up.
    start = {
        ..Narwhal.new(),
        place: Place{x: 0, y: 100},
        drift: Drift{across: 0, up: 4},
    }

    canvas.run(start, step, scene)
end

// One tick of the game.
fn step(narwhal: Narwhal, _input: Input) -> Narwhal
    Narwhal.swum(narwhal)
end

// The picture of the game.
fn scene(narwhal: Narwhal) -> Picture
    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, which way it swims, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    // One tick of swimming on its own. At a wall the narwhal turns back.
    fn swum(narwhal: Narwhal) -> Narwhal
        // The walls. The screen is 400 wide and 300 high, and the narwhal
        // keeps its nose and tail inside it.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        place = Place{
            x: narwhal.place.x + narwhal.drift.across,
            y: narwhal.place.y + narwhal.drift.up,
        }

        across =
            if place.x > side or place.x < -side then
                0 - narwhal.drift.across
            else
                narwhal.drift.across
            end

        up =
            if place.y > top or place.y < bottom then
                0 - narwhal.drift.up
            else
                narwhal.drift.up
            end

        {
            ..narwhal,
            place:,
            drift:  Drift{across:, up:},
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across < 0 then -1 else 1,
        }
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 100.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -37.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 20.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: 12.5}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 5.5), (-23.0, 3.5), (-23.5, 1.0), (-17.0, -2.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

## What you learned

- A **state** is a value the program keeps from one tick to the next.
- `canvas.animate` hands your function the count of ticks. `canvas.run`
  hands it the state from the tick before.
- `canvas.run(start, step, scene)` starts with `start`, makes each new
  state by calling `step` with the old one, and shows `scene` of it.
- `step` never changes the state. It hands back a new one.
- What the program must remember goes in the state: here, where the
  narwhal is, which way it drifts and which way it faces.
- A struct's field can hold another struct, as `narwhal.place.x` shows.
- An underscore at the start of an input's name says the function does
  not use that input.

Next: [A small game](/book/a-small-game/), where the keys steer the
narwhal and it gathers sand dollars.
