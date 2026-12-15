---
title: "16. A small game"
description: "Learn Programming with Nomi, chapter 16: read the keys the player holds, steer the narwhal with them, and keep a narwhal, a sand dollar and a count in one state."
---

Every program so far did the same thing each time you ran it. A game does
not: what happens depends on what the player does.

Start with the game from the end of [chapter 15](/book/remembering/): the
narwhal swims on its own and turns back at the walls. Press **Play** to
watch it. In this chapter you change it, step by step, until your keys
steer the narwhal and it gathers sand dollars.

```nomi-run build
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

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    /// One tick of swimming on its own. At a wall the narwhal turns back.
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

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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
```
<!-- expect
ok the narwhal swims its drift, and turns back at a wall
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 4 passed, 0 failed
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

## A narwhal you steer

### What the input holds

Each tick, `canvas.run` hands `step` an `input`: what the player is doing
at that tick. `step` did not use it, so its name started with an
underscore. Now it does. In `main.nomi`, change `step` to this, where
`_input` becomes `input` and a `dbg` line prints its keys:

```nomi
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    dbg input.keys

    Narwhal.swum(narwhal)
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
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    dbg input.keys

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

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift{across: 1.5, up: 0.5},
            age:    0,
            stroke: 0,
            facing: 1,
        }
    end

    /// One tick of swimming on its own. At a wall the narwhal turns back.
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

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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
```

Press **Play**, click the picture and hold the right arrow: **Output**
reads `Set[ArrowRight]`. Let go, and it reads `Set[]`, a set with nothing
in it. The narwhal still swims on its own, because nothing else reads the
keys yet. Press Escape to give the keys back to the page.

One field of `input` is `keys`, the keys held down right now. A key's name
is written with a dot in front, as a color's is: `.ArrowLeft`, `.Space`,
and `.W` for the W key. Their type is `Key`.

### One question about the keys

`keys` is a **set**: a collection like a list, where the order does not
matter and nothing is in it twice. `Set.contains?` answers `True` when
something is in a set.

The rest of this part happens in `narwhal.nomi`. Change its first lines
to these, so the import brings in `canvas`, `Input` and `Key`:

```nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end
```

Then add `down?` below `Drift`. It asks whether a key is held down:

```nomi
fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end
```

### From a key to a move

A key is held or not, a `Bool`, and a move is a number. `axis` turns two
keys, one for each way, into a number: 1 for `forward`, -1 for `back`,
and 0 for both or neither. Add it above `down?`:

```nomi
// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end
```

The narwhal needs a speed of its own, and a way to stand still. Add
`still` to `Drift`:

```nomi
// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end
```

In `Narwhal`, add a `speed` field, and change `new` so the narwhal starts
still, with a speed of 2.5:

```nomi
struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end
```

Last, replace `swum` with `steered`, which moves the narwhal by the keys.
Delete the test of `swum` too: a test of code that is gone goes with it.

```nomi
    /// One tick of swimming the way the player steers.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        {
            ..narwhal,
            place: Place{
                x: narwhal.place.x + drift.across,
                y: narwhal.place.y + drift.up,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across == 0 then narwhal.facing else across,
        }
    end
```

- `across` is 1 for the right arrow or D, and -1 for the left arrow or
  A. With `or`, two keys do one job.
- `up` does the same with the up and down arrows, W and S.
- `drift` is this tick's move: each of them times the speed.
- `facing` changes only while the narwhal swims across.

Where the test of `swum` was, add a test of what a key does: the right
arrow moves the narwhal 2.5 right in one tick, and W moves it 2.5 up. A
test cannot press
a key, so it makes the input itself. `canvas.idle` is the input with
nothing held, and `{..canvas.idle, keys: [.ArrowRight]}` is a copy of it
that holds the right arrow. Square brackets here make a set, because
`keys` is one.

```nomi
test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end
```

In `main.nomi`, `step` hands the input to `steered`, and the `dbg` line
goes:

```nomi
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    Narwhal.steered(narwhal, input)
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
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    Narwhal.steered(narwhal, input)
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
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        {
            ..narwhal,
            place: Place{
                x: narwhal.place.x + drift.across,
                y: narwhal.place.y + drift.up,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + 1,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end
```

Press **Play**, click the picture, and steer with the arrows or with W, A,
S and D. The narwhal swims while you hold a key and stops when you let go.

No formula of the tick could say where this narwhal is, since the program
cannot know what you will press. So it remembers where the narwhal was
and asks what you hold now. That is what a state is for.

### Walls, and a tail at rest

Two things are not right yet. The narwhal swims out past the edges, and
its tail beats even while it stays still. Change `steered` to this:

```nomi
    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end
```

- `side`, `top` and `bottom` are the walls, as they were in `swum`.
- `x` and `y` are where the drift takes the narwhal. Past the right wall,
  `capped_x` is the wall, and otherwise it is `x`. The new `place` does
  the same at the left wall, and `y` at the top and bottom, so the
  narwhal stops at a wall.
- `beat` is 1 while the narwhal moves and 0 while it is still. `stroke`
  grows by `beat`, so the tail beats only while you hold a key. `age`
  grows every tick, so the eye still blinks.

After the test of the keys, add one that steers the narwhal right from
far past the right wall and finds it at the wall:

```nomi
test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end
```

At the end of the file, add one that checks the tail is still with no
key held, and beats with one:

```nomi
test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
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
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    Narwhal.steered(narwhal, input)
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
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end
```

Press **Play**, click the picture, and swim into each wall.

## Change it

Make these changes to your program. After each, press **Play** and click
the picture. Each of the first three also makes one of the new tests fail.

1. In `new`, change `speed: 2.5` to `speed: 6`. The narwhal darts.
2. In `steered`, change `narwhal.stroke + beat` to `narwhal.stroke + 1`.
   The tail beats all the time again, as in chapter 15.
3. Change `side: Float = 188` to `side: Float = 100`. The narwhal stops
   well before the left and right edges.
4. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes, ready
   for the next part.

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
fn step(narwhal: Narwhal, input: Input) -> Narwhal
    Narwhal.steered(narwhal, input)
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
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end
```

## Predict it

This program draws nothing. Like the tests, it makes its inputs from
`canvas.idle`, and it works out `across` for each, as `steered` does.
Decide what the three lines print, then press **Show me**.

```nomi-run predict
import std::canvas.{self, Input, Key}

fn main()
    right = {..canvas.idle, keys: [.ArrowRight]}
    both = {..canvas.idle, keys: [.A, .ArrowLeft]}

    dbg across(canvas.idle)
    dbg across(right)
    dbg across(both)
end

// How fast to swim across, from the keys held.
fn across(input: Input) -> Float
    axis(
        down?(input, .ArrowRight) or down?(input, .D),
        down?(input, .ArrowLeft) or down?(input, .A),
    )
end

fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end
```
<!-- expect
dbg line 7: across(canvas.idle) = 0.0
dbg line 8: across(right) = 1.0
dbg line 9: across(both) = -1.0
-->

With nothing held, `across` is 0, and with the right arrow it is 1. With A
and the left arrow it is -1, not -2: `or` asks whether either key is
held. Each number has a point, as in `1.0`, because `axis` hands back a
`Float`.

## A sand dollar to catch

Go on with your program, the narwhal you steer. Now it gathers sand
dollars from the sea floor, and the game counts them.

### A state with three fields

The state is now a `Game`, a new struct with three fields: the narwhal,
the place of the sand dollar, and how many sand dollars the narwhal has
gathered. A field can hold another struct: `game.narwhal` is a
`Narwhal`, and `game.narwhal.place.x` is its `x`.

Change the top of `main.nomi` to this. `Place` joins the import for the
sand dollar:

```nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Narwhal, Place}
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
end
```

`fresh` makes the first game: the narwhal in the middle, the sand dollar
up and to the right, and no sand dollars gathered. Change `main` to start
with it, and add `fresh` below `main`:

```nomi
fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
    }
end
```

`canvas.run` hands the state to `step` and to `scene`, so both take a
`Game` now. `step` steers the game's narwhal and hands back the game with
the steered one. `{..game, narwhal:}` is short for
`{..game, narwhal: narwhal}`, as `drift:` is in `steered`. Change `step`
to this:

```nomi
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    {..game, narwhal:}
end
```

`scene` draws the sand dollar between the floor and the narwhal. Here a
sand dollar is only a `Place`. Chapter 14 put a function that works on one
type inside that type, but `draw_sand_dollar` draws a sand dollar, not any
place, so it stays a plain function. Change `scene`, and add
`draw_sand_dollar` at the end of the file:

```nomi
fn scene(game: Game) -> Picture
    [
        floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Narwhal, Place}
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    {..game, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
    ]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end
```

Press **Play**, click the picture, and swim to the sand dollar. Nothing
happens when you get there yet.

### Gathering it

`gathered` takes the game and the narwhal after its move. When the sand
dollar is in reach, it hands back the game with a new sand dollar and one
more gathered, and otherwise the game as it was. It goes inside `Game`,
so a call to it is `Game.gathered`. Add it to `Game`:

```nomi
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end
```

- `across` and `up` say how far the sand dollar is from the narwhal each
  way. It is in reach when both are between -25 and 25.
- `next` is the place of the new sand dollar. It adds a number and takes
  the remainder, as in
  [chapter 9](/book/round-and-round/#what-is-left-over), so the sand
  dollar jumps around the arena and never leaves it. A place holds
  `Float`s, so it calls `Float.remainder`, which works as `Int.remainder`
  does. The places come in the same order in every game.

Then change `step`, so the game it hands back has been through
`gathered` and holds the steered narwhal:

```nomi
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end
```

A test pins down both sides of the rule. A narwhal 10 short of the first
sand dollar gathers it, and one in the middle leaves the game as it was.
Add the test at the end of `main.nomi`:

```nomi
test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Narwhal, Place}
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
    ]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end
```

Press **Play**, click the picture, and swim to the sand dollar. When you
reach it, a new one lies somewhere else. The count goes up too, but
nothing draws it yet.

### The count

`draw_top` turns the count into words. Inside a string, `${...}` stands
for the value of what is between the braces, so with 3 sand dollars
`"Sand dollars: ${game.dollars}"` makes `"Sand dollars: 3"`. Add
`draw_top` after `draw_sand_dollar`:

```nomi
fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(130, 136)
end
```

`scene` draws it last, on top of the rest. Change `scene` to this:

```nomi
fn scene(game: Game) -> Picture
    [
        floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Narwhal, Place}
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(130, 136)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        // The walls. The screen is 400 wide and 300 high. The narwhal keeps
        // its nose and tail inside it, and leaves the top row for the words.
        side: Float = 188
        top: Float = 118
        bottom: Float = -138

        // The keys say how fast to go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        drift = Drift{across: across * narwhal.speed, up: up * narwhal.speed}

        // Past a wall, the narwhal stops at it.
        x = narwhal.place.x + drift.across
        y = narwhal.place.y + drift.up
        capped_x = if x > side then side else x
        capped_y = if y > top then top else y

        // The tail beats only while the narwhal moves.
        beat = if across != 0 or up != 0 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: if capped_x < -side then -side else capped_x,
                y: if capped_y < bottom then bottom else capped_y,
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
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

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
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

test "a held arrow or letter key moves the narwhal its speed that way"
    right = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})
    up = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.W]})

    assert right.place == Place{x: 2.5, y: 0}
    assert up.place == Place{x: 0, y: 2.5}
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == 188
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end
```

Press **Play** and click the picture. The count is at the top, and each
sand dollar you reach adds one to it.

## Your turn

### W and S as well

`up` should be 1 while the up arrow or W is held, and -1 while the down
arrow or S is held. It only knows the arrows. Fix it until all three tests
pass.

```nomi-run lesson
import std::canvas.{self, Input, Key}

// How fast the narwhal swims up: 1 while the up arrow or W is held, and -1
// while the down arrow or S is held.
fn up(input: Input) -> Float
    forward = down?(input, .ArrowUp)
    back = down?(input, .ArrowDown)

    axis(forward, back)
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

// The checks below run when you press Check. You don't need to change them.
test "the up arrow"
    arrow = {..canvas.idle, keys: [.ArrowUp]}

    assert up(arrow) == 1
end

test "W swims up"
    w = {..canvas.idle, keys: [.W]}

    assert up(w) == 1
end

test "S swims down"
    s = {..canvas.idle, keys: [.S]}

    assert up(s) == -1
end
```

```nomi-hint
Press Check and read which tests fail. W and S do nothing yet.
```

```nomi-hint
Ask about a second key with or: down?(input, .ArrowUp) or down?(input, .W).
```

```nomi-solution
import std::canvas.{self, Input, Key}

// How fast the narwhal swims up: 1 while the up arrow or W is held, and -1
// while the down arrow or S is held.
fn up(input: Input) -> Float
    forward = down?(input, .ArrowUp) or down?(input, .W)
    back = down?(input, .ArrowDown) or down?(input, .S)

    axis(forward, back)
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

// The checks below run when you press Check. You don't need to change them.
test "the up arrow"
    arrow = {..canvas.idle, keys: [.ArrowUp]}

    assert up(arrow) == 1
end

test "W swims up"
    w = {..canvas.idle, keys: [.W]}

    assert up(w) == 1
end

test "S swims down"
    s = {..canvas.idle, keys: [.S]}

    assert up(s) == -1
end
```

### Close in both directions

`in_reach?` should be `True` only when the sand dollar is less than 25
away from the narwhal both across and up or down. It only looks across,
so a sand dollar far above counts as in reach. Fix it until all three
tests pass.

```nomi-run lesson
// A point in the arena.
struct Place
    x: Float
    y: Float
end

// The narwhal reaches a sand dollar when it is less than 25 away across and
// less than 25 away up or down.
fn in_reach?(sand_dollar: Place, narwhal: Place) -> Bool
    across = sand_dollar.x - narwhal.x

    across < 25 and across > -25
end

// The checks below run when you press Check. You don't need to change them.
test "the sand dollar is on the narwhal"
    assert in_reach?(Place{x: 10, y: 10}, Place{x: 0, y: 0})
end

test "the sand dollar is far to the right"
    assert not in_reach?(Place{x: 120, y: 0}, Place{x: 0, y: 0})
end

test "the sand dollar is far above"
    assert not in_reach?(Place{x: 0, y: 100}, Place{x: 0, y: 0})
end
```

```nomi-hint
Work out up as across is worked out, with y in place of x.
```

```nomi-hint
Join the question about across and the question about up with and.
```

```nomi-solution
// A point in the arena.
struct Place
    x: Float
    y: Float
end

// The narwhal reaches a sand dollar when it is less than 25 away across and
// less than 25 away up or down.
fn in_reach?(sand_dollar: Place, narwhal: Place) -> Bool
    across = sand_dollar.x - narwhal.x
    up = sand_dollar.y - narwhal.y

    across < 25 and across > -25 and up < 25 and up > -25
end

// The checks below run when you press Check. You don't need to change them.
test "the sand dollar is on the narwhal"
    assert in_reach?(Place{x: 10, y: 10}, Place{x: 0, y: 0})
end

test "the sand dollar is far to the right"
    assert not in_reach?(Place{x: 120, y: 0}, Place{x: 0, y: 0})
end

test "the sand dollar is far above"
    assert not in_reach?(Place{x: 0, y: 100}, Place{x: 0, y: 0})
end
```

### Show the count

The narwhal has gathered 3 sand dollars, and the count says 0. Fix
`draw_top` until your picture matches the goal.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

struct Game
    dollars: Int
end

fn main()
    canvas.show(scene(Game{dollars: 3}))
end

fn scene(game: Game) -> Picture
    [floor(), draw_top(game)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_top(_game: Game) -> Picture
    picture.text("Sand dollars: 0")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(130, 136)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 130.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Sand dollars: 0", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
-->

```nomi-hint
The underscore in _game says that draw_top does not use the game. Take it away, so that draw_top can read game.dollars.
```

```nomi-hint
Put the count inside the words with ${game.dollars}.
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

struct Game
    dollars: Int
end

fn main()
    canvas.show(scene(Game{dollars: 3}))
end

fn scene(game: Game) -> Picture
    [floor(), draw_top(game)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(130, 136)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 130.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Sand dollars: 3", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
-->

## What you learned

- `canvas.run` hands `step` an **input** each tick: what the player is
  doing at that tick.
- `input.keys` is a **set** of the keys held down, and `Set.contains?`
  asks whether a key is in it.
- A struct's fields can hold structs. One state can hold a narwhal, a
  sand dollar and a count.
- `canvas.idle` is an input with nothing held. A changed copy of it lets
  a test check what a key does.
- `${...}` inside a string stands for the value between the braces.

The game now has a narwhal you steer, a sand dollar to gather and a
count of the ones you have.

Next: [Change the game](/book/change-the-game/), the chapter that ends
Part 2.
