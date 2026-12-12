---
title: "11. And, or, not"
description: "Learn Programming with Nomi, chapter 11: join two questions with and and or, turn one around with not, and let a crab peek out from behind a rock only when it is safe."
---

[Chapter 10](/book/decisions/) turned the narwhal around with `if`, which
asked one question. A crab that hides from the narwhal needs two
questions at once.

Start with the program below. It is the program
[chapter 10](/book/decisions/#change-it) ended with, with two new pieces.
`rock` draws a gray rock on the sand, and `peeking_crab` draws the crab
from [chapter 7](/book/functions-that-use-functions/) behind it. `scene`
lists the rock after the crab, so the rock is drawn on top. Press
**Play**: the narwhal swims to the right edge and back, and the crab
stays hidden. In this chapter you change this program, step by step,
until the crab peeks out only when it is safe and the narwhal blinks.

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
    [water(), peeking_crab(), rock(), sand(), narwhal(tick)]
    |> picture.group()
end

fn peeking_crab() -> picture.Picture
    crab(140, -125)
    |> picture.scale(300%)
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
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

fn crab(x: Float, y: Float) -> picture.Picture
    legs =
        [
            leg(-7, 3,  -5, 6),
            leg(7,  3,  5,  6),
            leg(-9, 1,  -6, 1),
            leg(9,  1,  6,  1),
            leg(-8, -2, -6, -2),
            leg(8,  -2, 6,  -2),
            leg(-7, -4, -5, -4),
            leg(7,  -4, 5,  -4),
            leg(-5, -5, -3, -5),
            leg(5,  -5, 3,  -5),
            leg(-3, 4,  0,  5),
            leg(3,  4,  0,  5),
        ]
        |> picture.group()

    claws =
        [claw(-12), claw(12)]
        |> picture.group()

    eyes =
        [crab_eye(-3), crab_eye(3)]
        |> picture.group()

    [legs, claws, shell(), eyes]
    |> picture.group()
    |> picture.move(x, y)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn leg(x: Float, y: Float, across: Float, up: Float) -> picture.Picture
    picture.line(across, up)
    |> picture.outline(.Orange, 2)
    |> picture.move(x, y)
end

fn claw(x: Float) -> picture.Picture
    picture.circle(3.5)
    |> picture.fill(.Orange)
    |> picture.move(x, 10)
end

fn crab_eye(x: Float) -> picture.Picture
    white =
        picture.circle(2)
        |> picture.fill(.White)

    pupil =
        picture.circle(1)
        |> picture.fill(.Black)

    [white, pupil]
    |> picture.group()
    |> picture.move(x, 10)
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
Move{x: 140.0, y: -125.0}
Save
Scale{wide: 3.0, tall: 3.0}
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
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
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
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
Save
Move{x: -100.0, y: 30.0}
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
Move{x: 140.0, y: -125.0}
Save
Scale{wide: 3.0, tall: 3.0}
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
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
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
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
Save
Move{x: -70.0, y: 30.0}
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

## Two questions at once

The crab, on the right, is safe when the narwhal is past the middle,
`across(tick) < 0`, and on its way back, `lap(tick) >= 200`. Both must be
true:

```nomi
across(tick) < 0 and lap(tick) >= 200
```

`and` joins two questions into one. The answer is `True` only when both
answers are `True`. At tick 50 of a lap the second is false, at tick 250
the first is false, and at tick 350 both are true.

The question gets a name, `safe?`. Its answer is `True` or `False`, so its
type is `Bool`. Add this function under `peeking_crab`:

```nomi
fn safe?(tick: Int) -> Bool
    across(tick) < 0 and lap(tick) >= 200
end
```

Change `peeking_crab` to ask `safe?` with `if`, as `narwhal` asks
`heading_right?`:

```nomi
fn peeking_crab(tick: Int) -> picture.Picture
    crab(140, if safe?(tick) then -75 else -125)
    |> picture.scale(300%)
end
```

It now takes the tick, so in `scene` change `peeking_crab()` to
`peeking_crab(tick)` as well:

```nomi
fn scene(tick: Int) -> picture.Picture
    [water(), peeking_crab(tick), rock(), sand(), narwhal(tick)]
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
    [water(), peeking_crab(tick), rock(), sand(), narwhal(tick)]
    |> picture.group()
end

fn peeking_crab(tick: Int) -> picture.Picture
    crab(140, if safe?(tick) then -75 else -125)
    |> picture.scale(300%)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and lap(tick) >= 200
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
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

fn crab(x: Float, y: Float) -> picture.Picture
    legs =
        [
            leg(-7, 3,  -5, 6),
            leg(7,  3,  5,  6),
            leg(-9, 1,  -6, 1),
            leg(9,  1,  6,  1),
            leg(-8, -2, -6, -2),
            leg(8,  -2, 6,  -2),
            leg(-7, -4, -5, -4),
            leg(7,  -4, 5,  -4),
            leg(-5, -5, -3, -5),
            leg(5,  -5, 3,  -5),
            leg(-3, 4,  0,  5),
            leg(3,  4,  0,  5),
        ]
        |> picture.group()

    claws =
        [claw(-12), claw(12)]
        |> picture.group()

    eyes =
        [crab_eye(-3), crab_eye(3)]
        |> picture.group()

    [legs, claws, shell(), eyes]
    |> picture.group()
    |> picture.move(x, y)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn leg(x: Float, y: Float, across: Float, up: Float) -> picture.Picture
    picture.line(across, up)
    |> picture.outline(.Orange, 2)
    |> picture.move(x, y)
end

fn claw(x: Float) -> picture.Picture
    picture.circle(3.5)
    |> picture.fill(.Orange)
    |> picture.move(x, 10)
end

fn crab_eye(x: Float) -> picture.Picture
    white =
        picture.circle(2)
        |> picture.fill(.White)

    pupil =
        picture.circle(1)
        |> picture.fill(.Black)

    [white, pupil]
    |> picture.group()
    |> picture.move(x, 10)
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

Press **Play**. On the narwhal's way back, once it is past the middle,
the crab peeks out over the rock. It hides when the narwhal turns at
the left edge.

## One or the other

The crab hides the rest of the time: while the narwhal is on its half,
or swimming toward it. Either one is enough:

```nomi
across(tick) >= 0 or heading_right?(tick)
```

`or` also joins two questions. The answer is `True` when at least one of
the answers is `True`.

## The other way around

`heading_right?` asks `lap(tick) < 200`, and `safe?` asks the opposite,
`lap(tick) >= 200`. `not` turns an answer around: `not` before `True` is
`False`, and before `False` it is `True`. So `safe?` can ask
`not heading_right?(tick)` instead. Change `safe?` to this:

```nomi
fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
end
```

The narwhal should blink for 6 ticks in every 60, but keep its eye open
while the crab is out. Add this function under `safe?`:

```nomi
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and not safe?(tick)
end
```

`eye` takes the tick and picks the oval's height with an `if`:

```nomi
fn eye(tick: Int) -> picture.Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```

The flipper moves out of `body` into its own function, drawn with its
base at 0, 0 like the tail. It turns by half the swing, the other way.
A whale steers with its flippers, so it only tilts a little:

```nomi
fn body(tick: Int) -> picture.Picture
    bend = swing(tick) / 5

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
end

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6)
end
```

In `narwhal`, the list becomes
`[tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]`.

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
    [water(), peeking_crab(tick), rock(), sand(), narwhal(tick)]
    |> picture.group()
end

fn peeking_crab(tick: Int) -> picture.Picture
    crab(140, if safe?(tick) then -75 else -125)
    |> picture.scale(300%)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and not safe?(tick)
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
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
end

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6)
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

fn crab(x: Float, y: Float) -> picture.Picture
    legs =
        [
            leg(-7, 3,  -5, 6),
            leg(7,  3,  5,  6),
            leg(-9, 1,  -6, 1),
            leg(9,  1,  6,  1),
            leg(-8, -2, -6, -2),
            leg(8,  -2, 6,  -2),
            leg(-7, -4, -5, -4),
            leg(7,  -4, 5,  -4),
            leg(-5, -5, -3, -5),
            leg(5,  -5, 3,  -5),
            leg(-3, 4,  0,  5),
            leg(3,  4,  0,  5),
        ]
        |> picture.group()

    claws =
        [claw(-12), claw(12)]
        |> picture.group()

    eyes =
        [crab_eye(-3), crab_eye(3)]
        |> picture.group()

    [legs, claws, shell(), eyes]
    |> picture.group()
    |> picture.move(x, y)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn leg(x: Float, y: Float, across: Float, up: Float) -> picture.Picture
    picture.line(across, up)
    |> picture.outline(.Orange, 2)
    |> picture.move(x, y)
end

fn claw(x: Float) -> picture.Picture
    picture.circle(3.5)
    |> picture.fill(.Orange)
    |> picture.move(x, 10)
end

fn crab_eye(x: Float) -> picture.Picture
    white =
        picture.circle(2)
        |> picture.fill(.White)

    pupil =
        picture.circle(1)
        |> picture.fill(.Black)

    [white, pupil]
    |> picture.group()
    |> picture.move(x, 10)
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

Press **Play**. The crab peeks at the same times, and `safe?` now says
what it means. The narwhal blinks, but never while the crab is out.

## Change it

Make these changes to your program, and press **Play** after each.

1. In `safe?`, change `0` to `-50`. The crab waits until the narwhal is
   farther away.
2. In `peeking_crab`, change `safe?(tick)` to `not heading_right?(tick)`.
   The crab peeks the whole way back, even while the narwhal is close.
   At the left edge the lap starts again from 0, and it hides.
3. In the same place, add `or lap(tick) < 50` after
   `not heading_right?(tick)`. The crab stays out for 50 ticks after the
   narwhal turns.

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
    [water(), peeking_crab(tick), rock(), sand(), narwhal(tick)]
    |> picture.group()
end

fn peeking_crab(tick: Int) -> picture.Picture
    crab(140, if safe?(tick) then -75 else -125)
    |> picture.scale(300%)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and not safe?(tick)
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
end

fn narwhal(tick: Int) -> picture.Picture
    shape =
        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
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
end

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6)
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

fn crab(x: Float, y: Float) -> picture.Picture
    legs =
        [
            leg(-7, 3,  -5, 6),
            leg(7,  3,  5,  6),
            leg(-9, 1,  -6, 1),
            leg(9,  1,  6,  1),
            leg(-8, -2, -6, -2),
            leg(8,  -2, 6,  -2),
            leg(-7, -4, -5, -4),
            leg(7,  -4, 5,  -4),
            leg(-5, -5, -3, -5),
            leg(5,  -5, 3,  -5),
            leg(-3, 4,  0,  5),
            leg(3,  4,  0,  5),
        ]
        |> picture.group()

    claws =
        [claw(-12), claw(12)]
        |> picture.group()

    eyes =
        [crab_eye(-3), crab_eye(3)]
        |> picture.group()

    [legs, claws, shell(), eyes]
    |> picture.group()
    |> picture.move(x, y)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn leg(x: Float, y: Float, across: Float, up: Float) -> picture.Picture
    picture.line(across, up)
    |> picture.outline(.Orange, 2)
    |> picture.move(x, y)
end

fn claw(x: Float) -> picture.Picture
    picture.circle(3.5)
    |> picture.fill(.Orange)
    |> picture.move(x, 10)
end

fn crab_eye(x: Float) -> picture.Picture
    white =
        picture.circle(2)
        |> picture.fill(.White)

    pupil =
        picture.circle(1)
        |> picture.fill(.Black)

    [white, pupil]
    |> picture.group()
    |> picture.move(x, 10)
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

This program draws nothing. It prints six values. Decide each one, then
press **Show me**.

```nomi-run predict
fn main()
    dbg 3 < 5 and 5 < 4
    dbg 3 < 5 or 5 < 4
    dbg not (3 < 5)
    dbg lap(750)
    dbg safe?(750)
    dbg safe?(250)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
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
```
<!-- expect
dbg line 2: 3 < 5 and 5 < 4 = False
dbg line 3: 3 < 5 or 5 < 4 = True
dbg line 4: not (3 < 5) = False
dbg line 5: lap(750) = 350
dbg line 6: safe?(750) = True
dbg line 7: safe?(250) = False
-->

The answers are `False`, `True`, `False`, 350, `True` and `False`. At
tick 750 the narwhal is on its way back and past the middle. At tick 250
it is on its way back, but not past the middle yet.

The parentheses in `not (3 < 5)` make `not` turn around the whole
question.

## Your turn

Each of these programs has a goal picture that changes. **Play** runs the
goal and yours side by side, tick by tick; pause, or drag the slider, to
compare them at any tick. Change the program until yours does the same.

### A crab that never comes out

This program draws the crab's shell behind its rock, and no narwhal. It
should peek out while the narwhal is on the left: in the first 100 ticks of a lap, or
from tick 300 on. It never does. Fix `far?`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), peeking_shell(tick), rock()]
    |> picture.group()
end

fn peeking_shell(tick: Int) -> picture.Picture
    shell()
    |> picture.scale(300%)
    |> picture.move(140, if far?(tick) then -50 else -125)
end

fn far?(tick: Int) -> Bool
    lap(tick) < 100 and lap(tick) >= 300
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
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
Move{x: 140.0, y: -125.0}
Save
Scale{wide: 3.0, tall: 3.0}
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 140.0, y: -125.0}
Save
Scale{wide: 3.0, tall: 3.0}
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
-->

```nomi-hint
No lap is both less than 100 and at least 300, so and is never True here. Far away is one or the other.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), peeking_shell(tick), rock()]
    |> picture.group()
end

fn peeking_shell(tick: Int) -> picture.Picture
    shell()
    |> picture.scale(300%)
    |> picture.move(140, if far?(tick) then -50 else -125)
end

fn far?(tick: Int) -> Bool
    lap(tick) < 100 or lap(tick) >= 300
end

fn lap(tick: Int) -> Int
    Int.remainder(tick, 400)
end

fn shell() -> picture.Picture
    picture.polygon([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
    |> picture.fill(.Orange)
end

fn rock() -> picture.Picture
    picture.circle(55)
    |> picture.fill(.Rgb((60, 70, 70)))
    |> picture.move(140, -115)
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
Move{x: 140.0, y: -50.0}
Save
Scale{wide: 3.0, tall: 3.0}
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 140.0, y: -50.0}
Save
Scale{wide: 3.0, tall: 3.0}
Polygon{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 140.0, y: -115.0}
Circle{radius: 55.0, fill: Some(Paint{red: 60, green: 70, blue: 70}), outline: None}
Restore
-->

### A narwhal that blinks at the wrong time

This program draws only the narwhal's head. Its eye should blink as
yours does now, but it blinks only while the crab is out. Fix
`blinking?`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), head(tick)]
    |> picture.group()
end

fn head(tick: Int) -> picture.Picture
    face =
        picture.circle(10)
        |> picture.fill(.Rgb((125, 170, 230)))

    [face, eye(tick)]
    |> picture.group()
    |> picture.scale(500%)
end

fn eye(tick: Int) -> picture.Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and safe?(tick)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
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
Scale{wide: 5.0, tall: 5.0}
Circle{radius: 10.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 5.0, tall: 5.0}
Circle{radius: 10.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

```nomi-hint
Put a word before safe?(tick) that turns its answer around.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), head(tick)]
    |> picture.group()
end

fn head(tick: Int) -> picture.Picture
    face =
        picture.circle(10)
        |> picture.fill(.Rgb((125, 170, 230)))

    [face, eye(tick)]
    |> picture.group()
    |> picture.scale(500%)
end

fn eye(tick: Int) -> picture.Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6 and not safe?(tick)
end

fn safe?(tick: Int) -> Bool
    across(tick) < 0 and not heading_right?(tick)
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
Scale{wide: 5.0, tall: 5.0}
Circle{radius: 10.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 5.0, tall: 5.0}
Circle{radius: 10.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
-->

## What you learned

- `and` joins two questions. The answer is `True` only when both are.
- `or` joins two questions. The answer is `True` when at least one is.
- `not` turns an answer around.
- A question with a name, such as `safe?`, can be used inside other
  questions.

Next: [Checking your work](/book/checking-your-work/), where you write
checks that `across`, `heading_right?`, `lap`, `safe?`, `swing` and
`blinking?` do what you meant.
