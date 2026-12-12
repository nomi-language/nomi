---
title: "10. Decisions"
description: "Learn Programming with Nomi, chapter 10: make a program choose between two things with if and else, by comparing numbers, turn the narwhal around and make its tail wag."
---

In [chapter 9](/book/round-and-round/) the narwhal came back around, doing
the same thing in every lap. In this chapter it chooses.

Start with the program below: the sea from chapter 9 without the bubble.
The function `lap` counts the ticks round to 400. Press **Play**: the
narwhal swims to the right and comes back around. In this chapter you
change this program, step by step, until it swims to the right, turns
around, and swims back, wagging its tail.

```nomi-run build
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    time = Int.to_float(lap(tick))

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn tail(tick: Int) -> picture.Picture
    flick =
        tick
        |> Int.remainder(20)
        |> Int.to_float()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(flick * 2 - 20))
    |> picture.move(-22, 2.5)
end

fn body() -> picture.Picture
    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5),
            (-23,   3.5),
            (-23.5, 1),
            (-17,   -2.5),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn sand() -> picture.Picture
    picture.rectangle(400, 30)
    |> picture.fill(.Rgb((70, 78, 72)))
    |> picture.move(0, -135)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -200.0, y: 30.0}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: -20.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -170.0, y: 30.0}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 2.5}
Save
Turn{degrees: 0.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
-->

## There and back

### A question with two answers

Which way the narwhal faces will depend on the time. Change `narwhal` to
this. It makes the narwhal's picture, `shape`, then chooses which way it
faces:

```nomi
fn narwhal(tick: Int) -> picture.Picture
    time = Int.to_float(lap(tick))

    shape =
        [tail(tick), tusk(), body(), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(time - 200, 30)
end
```

`picture.flip` mirrors a picture left to right, so a narwhal that faced
right faces left.

The choice asks a question. Add `heading_right?` above `lap`:

```nomi
fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end
```

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    time = Int.to_float(lap(tick))

    shape =
        [tail(tick), tusk(), body(), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(time - 200, 30)
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn tail(tick: Int) -> picture.Picture
    flick =
        tick
        |> Int.remainder(20)
        |> Int.to_float()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(flick * 2 - 20))
    |> picture.move(-22, 2.5)
end

fn body() -> picture.Picture
    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5),
            (-23,   3.5),
            (-23.5, 1),
            (-17,   -2.5),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn sand() -> picture.Picture
    picture.rectangle(400, 30)
    |> picture.fill(.Rgb((70, 78, 72)))
    |> picture.move(0, -135)
end
```

Press **Play**. The narwhal faces right, because tick 0 is lap 0. Now
press **Pause** and drag the slider:

- At tick 150 the narwhal faces right.
- At tick 250 it faces left.
- At tick 200 it faces left too.

`lap(tick) < 200` is a question: is the lap less than 200? The answer is
one of two values, `True` or `False`.

A value that can only be `True` or `False` is called a **Boolean**. Its
type is written `Bool`, as a whole number's is written `Int`.

For laps 0 to 199 the answer is `True`, and for laps 200 to 399 it is
`False`. So it is `True` for the first half of each lap and `False` for
the second.

These are the signs that compare two numbers:

- `<` is less than, and `>` is greater than.
- `<=` is less than or equal to, and `>=` is greater than or equal to.
- `==` is equal to. It is two equals signs, because one, `=`, already
  means giving a value a name.
- `!=` is not equal to.

`heading_right?` gives the question a name. In Nomi the name of a function
that hands back a `Bool` ends in `?`, so that `if heading_right?(tick)`
reads the way you would say it. Nomi requires it: such a function without
the `?` is an error. A `Bool` value's name may end in `?` too, and no
other name may.

### Choosing by the answer

The `if` in `narwhal` reads almost as it would in English: if heading
right, then `shape`, else `picture.flip(shape)`. When the answer is `True`
it stands for the value after `then`, and when it is `False`, for the
value after `else`. Written over several lines, as here, it ends with
`end`.

An `if` that stands for a value needs both parts. Whichever way the answer
goes, `facing` then has a picture.

The narwhal still only swims to the right, so half the time it swims
backwards.

### A trip that turns

Now let the narwhal swim back. Add `across` below `narwhal`. It chooses
the narwhal's place by the same question:

```nomi
fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end
```

Then change `narwhal` to move to that place. It no longer needs `time`:

```nomi
fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(across(tick), 30)
end
```

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(across(tick), 30)
end

fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn tail(tick: Int) -> picture.Picture
    flick =
        tick
        |> Int.remainder(20)
        |> Int.to_float()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(flick * 2 - 20))
    |> picture.move(-22, 2.5)
end

fn body() -> picture.Picture
    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5),
            (-23,   3.5),
            (-23.5, 1),
            (-17,   -2.5),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn sand() -> picture.Picture
    picture.rectangle(400, 30)
    |> picture.fill(.Rgb((70, 78, 72)))
    |> picture.move(0, -135)
end
```

Press **Play**. On the way out, `time - 100` goes from -100 to 99. On the
way back, `300 - time` goes from 100 down to -99. So the narwhal swims
until its tusk touches the right edge, turns around, and swims back,
facing the way it goes. Drag the slider: it turns at tick 200, where the
answer goes from `True` to `False`.

The tail's flick snaps back. Make it swing back instead: add `swing`
below `lap`:

```nomi
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end
```

It is the same shape as `across`: one way for half its lap, the other way
for the rest. Every 40 ticks it goes from -10 to 10 and back.

Change `tail` to turn by `swing` in place of `flick`, and to move its base
with the body. It asks for the swing of 5 ticks ago, `swing(tick - 5)`, so
the tail follows the body a moment late, as a real tail does:

```nomi
fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end
```

Change `body`, and in `narwhal` change `body()` to `body(tick)`:

```nomi
fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(across(tick), 30)
end

fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn sand() -> picture.Picture
    picture.rectangle(400, 30)
    |> picture.fill(.Rgb((70, 78, 72)))
    |> picture.move(0, -135)
end
```

Press **Play**. The body bends as the tail wags. A curve's points are
numbers, so they can be worked out too. `body` moves the four points
nearest the tail by `bend`, so the picture changes shape.

## Change it

Make these changes to your program, and press **Play** after each.

1. In `heading_right?`, change `<` to `<=`. At tick 200 the narwhal now
   faces right, because 200 is less than or equal to 200.
2. In `narwhal`, change `picture.flip(shape)` to `shape`. Nothing turns
   the narwhal around now, so it swims back tail first.
3. In `tail`, change `* 2.5` to `* 5`. The tail now wags twice as far.

<!-- edit here -->

```nomi-step
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    facing =
        if heading_right?(tick) then
            shape
        else
            picture.flip(shape)
        end

    facing
    |> picture.move(across(tick), 30)
end

fn across(tick: Int) -> Float
    time = Int.to_float(lap(tick))

    if heading_right?(tick) then
        time - 100
    else
        300 - time
    end
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn sand() -> picture.Picture
    picture.rectangle(400, 30)
    |> picture.fill(.Rgb((70, 78, 72)))
    |> picture.move(0, -135)
end
```

## Predict it

This program draws nothing. It prints five values. Decide each one, then
press **Show me**.

```nomi-run predict
fn main()
    dbg 3 < 5
    dbg 4 == 5
    dbg lap(450)
    dbg heading_right?(450)
    dbg heading_right?(650)
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn heading_right?(tick: Int) -> Bool
    lap(tick) < 200
end
```
<!-- expect
dbg line 2: 3 < 5 = True
dbg line 3: 4 == 5 = False
dbg line 4: lap(450) = 50
dbg line 5: heading_right?(450) = True
dbg line 6: heading_right?(650) = False
-->

The answers are `True`, `False`, 50, `True` and `False`. Tick 450 is 50
ticks into a lap, and 50 is less than 200. Tick 650 is 250 ticks into a
lap, and 250 is not.

A question with a name is easier to read than the comparison itself, and
[chapter 11](/book/and-or-not/) uses that.

## Your turn

Each of these programs has a goal picture that changes. **Play** runs the
goal and yours side by side, tick by tick; pause, or drag the slider, to
compare them at any tick. Change the program until yours does the same.

### A narwhal the right way around

This narwhal should look one way and then the other, starting to the
right: right when `looking_right?` says `True`, and left when it says
`False`. It starts looking left. Fix the `narwhal` function.

```nomi-run lesson
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick)]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    if looking_right?(tick) then picture.flip(shape) else shape
end

fn looking_right?(tick: Int) -> Bool
    Int.remainder(tick, 40) < 20
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: -1.0, tall: 1.0}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 0.5}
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
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 4.5), (-23.0, 1.5), (-23.5, -1.0), (-17.0, -3.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 3.0, tall: 3.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

```nomi-hint
The question is right, and the two pictures are in the wrong places. The picture after then is the one the narwhal shows when the answer is True.
```

```nomi-solution
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick)]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    if looking_right?(tick) then
        shape
    else
        picture.flip(shape)
    end
end

fn looking_right?(tick: Int) -> Bool
    Int.remainder(tick, 40) < 20
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 0.5}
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
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 4.5), (-23.0, 1.5), (-23.5, -1.0), (-17.0, -3.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: -1.0, tall: 1.0}
Save
Scale{wide: 3.0, tall: 3.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

### A narwhal that stays turned

This narwhal should turn around at tick 20 and stay turned. It turns for
one tick only. Change the comparison in `turned?`.

```nomi-run lesson
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick)]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    if turned?(tick) then picture.flip(shape) else shape
end

fn turned?(tick: Int) -> Bool
    tick == 20
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 0.5}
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
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 4.5), (-23.0, 1.5), (-23.5, -1.0), (-17.0, -3.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 3.0, tall: 3.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

```nomi-hint
tick == 20 is True at one tick only, tick 20 itself. At tick 21 the answer is False again, and the narwhal turns back.
```

```nomi-hint
The narwhal should be turned at tick 20 and at every tick after it. That is greater than or equal to 20, written >=.
```

```nomi-solution
import
    std::angle.Angle
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick)]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), eye()]
        |> picture.group()
        |> picture.scale(300%)

    if turned?(tick) then picture.flip(shape) else shape
end

fn turned?(tick: Int) -> Bool
    tick >= 20
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + swing(tick) / 5)
end

fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

    back =
        picture.curve([
            (11,    0),
            (8,     6.5),
            (1,     9.5),
            (-8,    8.5),
            (-16,   5.5 + bend / 2),
            (-23,   3.5 + bend),
            (-23.5, 1 + bend),
            (-17,   -2.5 + bend / 2),
            (-8,    -7),
            (1,     -9),
            (8,     -6.5),
        ])
        |> picture.fill(.Rgb((125, 170, 230)))

    flipper =
        picture.curve([(-1, -6), (-5, -11), (-9, -13.5), (-4, -12.5), (2, -8.5)])
        |> picture.fill(.Rgb((95, 140, 205)))

    [back, flipper]
    |> picture.group()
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

fn eye() -> picture.Picture
    picture.oval(2.6, 3.2)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn water() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 3.0, tall: 3.0}
Save
Move{x: -22.0, y: 0.5}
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
Curve{points: [(11.0, 0.0), (8.0, 6.5), (1.0, 9.5), (-8.0, 8.5), (-16.0, 4.5), (-23.0, 1.5), (-23.5, -1.0), (-17.0, -3.5), (-8.0, -7.0), (1.0, -9.0), (8.0, -6.5)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: -1.0, tall: 1.0}
Save
Scale{wide: 3.0, tall: 3.0}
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
Curve{points: [(-1.0, -6.0), (-5.0, -11.0), (-9.0, -13.5), (-4.0, -12.5), (2.0, -8.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

## What you learned

- A comparison such as `lap(tick) < 200` is a question whose answer is
  `True` or `False`. Such a value is a **Boolean**, and its type is `Bool`.
- The comparing signs are `<`, `>`, `<=`, `>=`, `==` and `!=`.
- `if question then one else other` stands for the first value when the
  answer is `True` and the second when it is `False`.
- A function can hand back a `Bool`, which gives a question a name. Its
  name ends in `?`, and Nomi requires it.
- `picture.flip` mirrors a picture left to right.

Next: [And, or, not](/book/and-or-not/), where a crab peeks out from
behind a rock when it is safe.
