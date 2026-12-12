---
title: "9. Round and round"
description: "Learn Programming with Nomi, chapter 9: make the narwhal come back after it leaves, with the remainder of a division, change its speed, and make its tail flick."
---

In [chapter 8](/book/time-is-a-number/) the narwhal swam across the sea
once and was gone. In this chapter it comes back, again and again, and
its tail flicks. That takes one new function, `Int.remainder`.

Start with the program below. It is the program you finished chapter 8
with. Press **Play**: the narwhal swims across in about eight seconds and
leaves. In this chapter you change this program, step by step, until the
narwhal comes back.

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
    time = Int.to_float(tick)

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(Int.to_float(tick) * 3))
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
Turn{degrees: 90.0}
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

## A narwhal that comes back

The narwhal leaves because its place grows with the tick, and the tick
never stops growing. To bring it back, `narwhal` needs a number that
counts up and then starts again from 0. `Int.remainder` gives one. Change
`narwhal` to this:

```nomi
fn narwhal(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(400)
        |> dbg
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end
```

`main`, `scene`, `water`, `sand` and the narwhal's parts stay as they are.

`time` is made by a pipeline. It starts from `tick`, hands it to
`Int.remainder`, and hands that result on to `Int.to_float`, as a picture
is handed on to `picture.scale`. A pipe puts the value in as the first
input, so `tick |> Int.remainder(400)` is `Int.remainder(tick, 400)`.

The `|> dbg` stage in the middle prints what reaches it, the remainder,
and hands it on to `Int.to_float`. That is the number **Output** under
the picture shows at each tick.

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
    time =
        tick
        |> Int.remainder(400)
        |> dbg
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(Int.to_float(tick) * 3))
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

Press **Play**. The narwhal swims across, jumps back to the left edge at
tick 400, and swims across again. Drag the slider across tick 400 and
watch **Output** go from 399 back to 0, at the moment the narwhal jumps
back.

### What is left over

[Chapter 5](/book/names/#arithmetic) said that `/` divides and drops
anything left over, so `7 / 3` is 2. `Int.remainder` gives the part that
`/` drops. Seven is two threes with 1 left over, so `Int.remainder(7, 3)`
is 1. The number it gives is called the **remainder**.

Here is `Int.remainder(tick, 400)` as the ticks go by:

- At tick 0 it is 0, and at tick 399 it is 399. No whole 400 fits yet, so
  everything is left over.
- At tick 400 it is 0. One 400 fits exactly, with nothing left over.
- At tick 401 it is 1, and at tick 850 it is 50: two 400s, and 50 left.

So `Int.remainder(tick, 400)` counts from 0 up to 399 and then starts
again at 0, however big `tick` gets. The narwhal moves to `time - 200`, so
its place runs from the left edge to the right edge and starts again.

A clock does the same. After 12 comes 1, not 13.

**Output** has shown you the numbers, so the `|> dbg` stage can go. Take
it out of `narwhal`:

```nomi
fn narwhal(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(400)
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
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
    time =
        tick
        |> Int.remainder(400)
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(Int.to_float(tick) * 3))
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

Press **Play**: the narwhal goes round as before, and **Output** shows
nothing.

## Change it

Make these changes in `narwhal`, and press **Play** after each.

1. The narwhal appears and vanishes with half of it on the canvas. Change
   `400` to `560` and `200` to `280`. The lap is now 160 longer, and the
   narwhal swims in and out.
2. Change `tick`, the first line of the pipeline, to `tick * 2`. The
   narwhal swims twice as fast.
3. Change `tick * 2` to `tick / 2`. It swims at half the first speed.
   Then change it back to `tick`.

A remainder can stop the tail spinning too. Change `tail` to this:

```nomi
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
```

`flick` counts from 0 to 19 and starts again, so the turn goes from -20
degrees to 18 and jumps back to -20. The `* 2` and `- 20` come after the
remainder, so they change how far the tail turns, not how often.

A bubble can go round the same way, upward. Add this function, and put
`bubble(tick)` in the list in `scene`, after `water()`:

```nomi
fn bubble(tick: Int) -> picture.Picture
    time =
        tick * 2
        |> Int.remainder(300)
        |> Int.to_float()

    picture.circle(5)
    |> picture.fill(.White)
    |> picture.move(-120, time - 150)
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
    [water(), bubble(tick), narwhal(tick), sand()]
    |> picture.group()
end

fn bubble(tick: Int) -> picture.Picture
    time =
        tick * 2
        |> Int.remainder(300)
        |> Int.to_float()

    picture.circle(5)
    |> picture.fill(.White)
    |> picture.move(-120, time - 150)
end

fn narwhal(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(560)
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 280, 30)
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

Press **Play**. Every 20 ticks the tail sweeps down and snaps back up. The
bubble rises out of the sand to the top of the sea, and starts again.
Multiplying the tick makes time pass faster, as `tick * 2` does for the
bubble, and dividing it makes time pass slower. The multiplying or
dividing comes first, and `Int.remainder` works on its result.

## A clock

The remainder also turns the tick into a clock:

```nomi
fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end
```

- `tick / 10` goes up by one every 10 ticks, so an hour lasts 10 ticks.
- The remainder by 24 makes the count start again after 23, as the hours
  of a day do.

A whole day is 240 ticks, which is four seconds.

## Predict it

This program draws nothing. It asks what hour it is at five ticks. Decide
the five numbers, then press **Show me**.

```nomi-run predict
fn main()
    dbg hour(0)
    dbg hour(10)
    dbg hour(95)
    dbg hour(239)
    dbg hour(240)
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end
```
<!-- expect
dbg line 2: hour(0) = 0
dbg line 3: hour(10) = 1
dbg line 4: hour(95) = 9
dbg line 5: hour(239) = 23
dbg line 6: hour(240) = 0
-->

The answers are 0, 1, 9, 23 and 0. Tick 95 is hour 9: 95 divided by 10 is
9, with the 5 left over dropped. Tick 240 is the first tick of the next
day.

## Your turn

Each of these programs has a goal picture that moves. **Play** runs the goal
and yours side by side, tick by tick; pause, or drag the slider, to compare
them at any tick. Change the program until yours moves the same way.

### A narwhal that starts in the middle

This narwhal starts its lap at the left edge. Make it start in the middle
of the sea, and go round from there as before.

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
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(560)
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 280, 30)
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
Move{x: -280.0, y: 30.0}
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
Move{x: -250.0, y: 30.0}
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

```nomi-hint
The lap is 560 ticks long, and the middle of the sea is halfway round it. The narwhal has to start 280 ticks into its lap.
```

```nomi-hint
Start the pipeline from tick + 280 in place of tick.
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
    [water(), narwhal(tick), sand()]
    |> picture.group()
end

fn narwhal(tick: Int) -> picture.Picture
    time =
        tick + 280
        |> Int.remainder(560)
        |> Int.to_float()

    [tail(tick), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 280, 30)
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
Move{x: 0.0, y: 30.0}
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
Move{x: 30.0, y: 30.0}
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

### A tail that starts again

This is the narwhal's tail alone, five times bigger. It spins all the way
around. Make its turn start again every 20 ticks.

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
    [water(), tail(tick)]
    |> picture.group()
end

fn tail(tick: Int) -> picture.Picture
    flick = Int.to_float(tick)

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(flick * 2 - 20))
    |> picture.scale(500%)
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
Save
Turn{degrees: -20.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 5.0, tall: 5.0}
Save
Turn{degrees: 40.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
-->

```nomi-hint
The tail's turn comes from the tick, and the tick only goes up. The turn needs a count that starts again every 20 ticks.
```

```nomi-hint
That count is Int.remainder(tick, 20). Make flick from it in place of tick, with a pipeline as in the chapter's tail function: start from tick, then |> Int.remainder(20), then |> Int.to_float().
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
    [water(), tail(tick)]
    |> picture.group()
end

fn tail(tick: Int) -> picture.Picture
    flick =
        tick
        |> Int.remainder(20)
        |> Int.to_float()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(flick * 2 - 20))
    |> picture.scale(500%)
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
Save
Turn{degrees: -20.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Scale{wide: 5.0, tall: 5.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
-->

## What you learned

- `Int.remainder` gives the **remainder**, what is left over after a
  division. `Int.remainder(7, 3)` is 1.
- `Int.remainder(tick, 400)` counts from 0 to 399 and starts again, so
  anything built from it repeats.
- Multiplying the tick makes a thing move faster, and dividing it makes it
  move slower.
- `Int.remainder(tick / 10, 24)` is a clock: an hour every 10 ticks, from
  0 to 23.
- When a line has several signs, `*` and `/` are worked out before `+` and
  `-`.

The tail still snaps back, where a real tail swings back. Next:
[Decisions](/book/decisions/), where a decision makes it swing and the
narwhal turns around at the edge.
