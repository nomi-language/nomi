---
title: "13. A thing with parts"
description: "Learn Programming with Nomi, chapter 13: put a narwhal's place, size and age together in one value, a struct with named fields, make a changed copy of it, and start the game Tusk."
---

Through the rest of this book you build a game, **Tusk**: a narwhal in an
arena, seen from above. The narwhal has a place, a size and an age. Those
are four numbers, and a function that draws the narwhal needs all four as
inputs. In this chapter they travel together, as one value with one name.

Start with the program below. `floor` draws the dark floor of the arena.
`draw` draws the narwhal from the parts you made in chapters 7 to 11, and
takes four inputs: its place `x` and `y`, its `size`, and a `tick`. One
function is new: `curl` bends the body in one smooth curve, and the tail
and the flipper follow it. Press **Run**: the narwhal stands left of the
middle. In this chapter you change this program, step by step, until it
swims across the arena.

```nomi-run build
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    [floor(), draw(-100, 50, 200%, 30)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(x: Float, y: Float, size: Float, tick: Int) -> picture.Picture
    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(size)
    |> picture.move(x, y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -100.0, y: 50.0}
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

## Your tests come along

At the bottom of the program are your tests from
[chapter 12](/book/checking-your-work/), changed with the code. When code
changes, its tests change with it, in the same step.

- The two tests of `swing` are one now: the start, halfway round and the
  return at tick 40. `Float.equal_within?(swing(10), 0, 0.001)` asks
  whether `swing(10)` is within 0.001 of 0.
- This program has no crab, so `blinking?` no longer asks about one. The
  narwhal now blinks at tick 360, and `assert not blinking?(360)` would
  fail. The test checks the edges of a blink instead: ticks 5, 6 and 60.
- The tests of `across`, `heading_right?` and `safe?` went with the
  functions they checked.
- One test is new. It pins down `curl`: the nose, at 11, does not move,
  and the tail end, at -23, moves by the whole pull.

## A narwhal

Here the four numbers `draw` takes become one value of a new type,
`Narwhal`.

### A type of your own

Add these lines above `main`:

```nomi
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end
```

The lines from `struct Narwhal` to its `end` describe a new type, called
`Narwhal`. A type made of named parts is called a **struct**, short for
structure.

- Each part is called a **field**. `Narwhal` has four: `x`, `y`, `size`
  and `age`.
- Each field has a name and, after the colon, a type. The first three are
  `Float`. A percent is a Float too: `200%` is 2.0.
- `age` is an `Int`, how many ticks old the narwhal is. Its parts move by
  it.
- The name of a type starts with a capital letter, as `Int` and `Bool` do.

These lines make no narwhal. They say what every narwhal has.

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    [floor(), draw(-100, 50, 200%, 30)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(x: Float, y: Float, size: Float, tick: Int) -> picture.Picture
    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(size)
    |> picture.move(x, y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

Press **Run**: the picture is the same, because nothing uses `Narwhal` yet.

### Making one

Now `main` makes one value, names it `narwhal`, and hands it to `draw`.
That one value holds four numbers. Change `main` to this:

```nomi
fn main()
    narwhal = Narwhal{x: -100, y: 50, size: 200%, age: 30}

    [floor(), draw(narwhal)]
    |> picture.group()
    |> canvas.show()
end
```

`Narwhal{x: -100, y: 50, size: 200%, age: 30}` makes a narwhal. It is the
type's name, then braces, and inside them a value for each field by name.

`draw` still takes four numbers, so change it too before you press
**Run**.

### Reading a field

`draw` now takes one input, `narwhal`, of type `Narwhal`. To get one of
its numbers it writes the value, a dot, and the field's name. Change
`draw` to this:

```nomi
fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
end
```

- `narwhal.age` is 30, and `draw` names it `tick`, so the line of parts
  stays as it was.
- `narwhal.size` is 200%, and goes to `picture.scale`.
- `narwhal.x` is -100 and `narwhal.y` is 50, and they go to
  `picture.move`.

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    narwhal = Narwhal{x: -100, y: 50, size: 200%, age: 30}

    [floor(), draw(narwhal)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

Press **Run**. The narwhal stands where it stood before.

The four numbers are now one value. It can have one name, go into a
function as one input, and come back from a function as one result. A
narwhal that later needs a fifth number gets it in one place, the struct.

## Change it

Make these changes to your program in `main`, and press **Run** after each.

1. Change `x: -100` to `x: 100`. The narwhal moves to the right.
2. Change `age: 30` to `age: 0`. The eye shuts: `blinking?(0)` is `True`.
3. Add a second narwhal. Under the line that makes `narwhal`, write
   `small = Narwhal{x: 100, y: -70, size: 100%, age: 10}`. Then add
   `draw(small)` to the list, after `draw(narwhal)`. One `draw` function
   draws both.
4. Take `size: 100%` and its comma out of the second narwhal. The message says
   `missing field 'size' of Narwhal`: every narwhal needs all four fields.
5. Leave it out, and in the struct change `size: Float` to
   `size: Float = 100%`. The program runs again, and the second narwhal is
   size 100%. The value after `=` is a **default**: a narwhal that gives no
   size gets that one.
6. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes, ready
   for the next part.

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    narwhal = Narwhal{x: -100, y: 50, size: 200%, age: 30}

    [floor(), draw(narwhal)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

## A changed copy

A value in Nomi never changes once it is made. To get a narwhal that is
somewhere else, you make a new narwhal that is a copy of the old one with
one field different.

`{..narwhal, x: 150}` is such a copy. The two dots and the name say "all
the fields of `narwhal`", and what follows the comma replaces one of them.

This program makes a narwhal and a changed copy, and prints four values.
Decide what each line prints, then press **Show me**.

```nomi-run predict
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    narwhal = Narwhal{x: 0, y: 50, size: 200%, age: 0}
    moved = {..narwhal, x: 150}

    dbg moved.x
    dbg moved.size
    dbg narwhal.x
    dbg moved
end
```
<!-- expect
dbg line 12: moved.x = 150.0
dbg line 13: moved.size = 2.0
dbg line 14: narwhal.x = 0.0
dbg line 15: moved = Narwhal{x: 150.0, y: 50.0, size: 2.0, age: 0}
-->

- `moved.x` is 150.0, the field that was replaced.
- `moved.size` is 2.0, which is 200%, copied from `narwhal`.
- `narwhal.x` is still 0.0: making the copy did not touch it.
- The last line prints all of `moved`, as you would write it in a
  program.

## A narwhal that swims

Go on with your program, the still narwhal.

A new function, `scene`, makes the picture from a tick. Add it below
`main`:

```nomi
fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), draw(narwhal)]
    |> picture.group()
end
```

Each time, it makes `across` from the tick, with the pipeline of
[chapter 9](/book/round-and-round/#a-narwhal-that-comes-back): a Float
that runs from 0 to 459 and starts again. Starting from `tick + 230` puts
it halfway round at tick 0, as in
[a lesson of chapter 9](/book/round-and-round/#a-narwhal-that-starts-in-the-middle).

Then it makes `home`, a narwhal in the middle, and `narwhal`, a copy of
`home` with two fields replaced: `x` is `across - 230`, and `age` is the
tick.

Last, `scene` puts the floor and `narwhal` in one picture and hands it
back. For now, give it a tick by hand. Change `main` to this:

```nomi
fn main()
    canvas.show(scene(0))
end
```

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    canvas.show(scene(0))
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), draw(narwhal)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

Press **Run**. At tick 0, `across - 230` is 0, and the narwhal is in the
middle. Change `0` to `100`: it is at 100, on the right. At tick 230 it is
at -230, out of sight on the left.

`canvas.animate`, from
[chapter 8](/book/time-is-a-number/#handing-over-a-function), runs `scene`
once for every tick. Change `main` to hand `scene` to it:

```nomi
fn main()
    canvas.animate(scene)
end
```

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), draw(narwhal)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

Press **Run**. The narwhal swims right and out of sight, and the button
becomes **Pause**. Then `across - 230` starts again at -230, and the
narwhal comes back in on the left. Its tail swings, since its age is the
tick.

## Your turn

### Where the narwhal is

This narwhal should be small and in the lower right corner, as the goal's
is. It is the right size but sits in the middle. Fix `draw` so the
narwhal goes where its fields say.

```nomi-run lesson
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    narwhal = Narwhal{x: 120, y: -80, size: 100%, age: 30}

    [floor(), draw(narwhal)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(0, 0)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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
Scale{wide: 1.0, tall: 1.0}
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

```nomi-hint
The last step of draw moves the narwhal to 0, 0 whatever the narwhal is. Read the place from the narwhal instead, the way the step before it reads the size.
```

```nomi-solution
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    narwhal = Narwhal{x: 120, y: -80, size: 100%, age: 30}

    [floor(), draw(narwhal)]
    |> picture.group()
    |> canvas.show()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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
Move{x: 120.0, y: -80.0}
Save
Scale{wide: 1.0, tall: 1.0}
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

### A bigger narwhal

`grown` should hand back a copy of a narwhal that is twice the size and in
the same place. It hands back the same narwhal. Fix it until both tests
pass.

```nomi-run lesson
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn grown(narwhal: Narwhal) -> Narwhal
    narwhal
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    narwhal = Narwhal{x: 10, y: 20, size: 100%, age: 0}

    assert grown(narwhal).size == 200%
end

test "grown keeps the place"
    narwhal = Narwhal{x: 10, y: 20, size: 100%, age: 0}

    assert grown(narwhal).x == 10
    assert grown(narwhal).y == 20
end
```

```nomi-hint
Make a changed copy, as in {..narwhal, x: 150}, but replace size, not x.
```

```nomi-hint
The new size is the old one times two: narwhal.size * 2.
```

```nomi-solution
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn grown(narwhal: Narwhal) -> Narwhal
    {..narwhal, size: narwhal.size * 2}
end

// The checks below run when you press Check. You don't need to change them.
test "grown doubles the size"
    narwhal = Narwhal{x: 10, y: 20, size: 100%, age: 0}

    assert grown(narwhal).size == 200%
end

test "grown keeps the place"
    narwhal = Narwhal{x: 10, y: 20, size: 100%, age: 0}

    assert grown(narwhal).x == 10
    assert grown(narwhal).y == 20
end
```

### Up the middle

This narwhal swims across. Make it swim up the middle instead, from the
bottom to the top, as the goal's does. Change the line that makes the
copy.

```nomi-run lesson
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), draw(narwhal)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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

```nomi-hint
The copy replaces x. Replace y instead, so that x stays 0, as it is in home.
```

```nomi-hint
Change only x: to y:. Keep age: tick in the copy, or the tail stops swinging.
```

```nomi-solution
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, y: across - 230, age: tick}

    [floor(), draw(narwhal)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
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

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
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

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> picture.Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> picture.Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> picture.Picture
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
Move{x: 0.0, y: 30.0}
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

## What you learned

- A **struct** is a type of your own, made of named parts called
  **fields**. `struct Narwhal` says what every narwhal has.
- `Narwhal{x: 0, y: 0, size: 200%, age: 0}` makes a value of that type,
  with a value for every field.
- A field can have a default, as in `size: Float = 100%`. A narwhal made
  with no size gets that one.
- `narwhal.x` reads one field.
- `{..narwhal, x: 150}` makes a copy with one field changed. The narwhal
  it was copied from stays as it was.

Next: [More than one file](/book/more-than-one-file/), where the narwhal
gets a file of its own.
