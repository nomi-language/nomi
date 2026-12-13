---
title: "8. Time is a number"
description: "Learn Programming with Nomi, chapter 8: make the narwhal swim by drawing it again and again from a number that grows."
---

Part 1 drew pictures that stand still. In this part they move. Chapters
8 to 12 teach the narwhal to move in a side view of the sea. The game,
from chapter 13, keeps the narwhal and its moving parts and starts a new
scene.

Start with the program below. It is the scene at the end of
[chapter 7](/book/functions-that-use-functions/#a-scene-of-your-own)
without the crabs and the sand dollars. `narwhal` now scales and places
itself, so `main` lists it as it lists `water` and `sand`. Press
**Run**: you see the water, the sand, and the narwhal's head and tusk at
the left edge. In this chapter you change this program, step by step,
until the narwhal swims and its tail turns.

```nomi-run build
import
    std::canvas
    std::picture
end

fn main()
    [water(), narwhal(), sand()]
    |> picture.group()
    |> canvas.show()
end

fn narwhal() -> picture.Picture
    [tail(), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(-200, 30)
end

fn tail() -> picture.Picture
    picture.curve([(-21, 2.5), (-27, 8), (-32, 9.5), (-29, 4), (-31, -2), (-27, -3.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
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
Curve{points: [(-21.0, 2.5), (-27.0, 8.0), (-32.0, 9.5), (-29.0, 4.0), (-31.0, -2.0), (-27.0, -3.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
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

## A number that counts

So far `narwhal` has taken no input and put the narwhal in one place. Now
it takes a number and works out the place from it. The number is called
`tick`, and it is an `Int`, a whole number that counts.

A place on the canvas is a `Float`, and Nomi does not turn an `Int` into
one for you. `Int.to_float(tick)` gives the Float with the same value.
`Int` is a type every program has, and a type's own functions come with
it, so `Int.to_float` needs no import. `narwhal` names the Float `time`
and uses it to place itself: `picture.move(time - 200, 30)`.

Nomi is strict about this on purpose. The two kinds of number behave
differently: `7 / 2` is 3 and `7.0 / 2` is 3.5. So the change is written
in your program, on the line where it happens, and a number of the wrong
kind is an error before the program runs, not a picture that comes out a
little wrong.

Change `narwhal` to this:

```nomi
fn narwhal(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    [tail(), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end
```

`narwhal` needs a number now, so give it one. In `main`, change
`narwhal()` to `narwhal(0)`:

```nomi
fn main()
    [water(), narwhal(0), sand()]
    |> picture.group()
    |> canvas.show()
end
```

<!-- edit here -->

```nomi-step
import
    std::canvas
    std::picture
end

fn main()
    [water(), narwhal(0), sand()]
    |> picture.group()
    |> canvas.show()
end

fn narwhal(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    [tail(), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn tail() -> picture.Picture
    picture.curve([(-21, 2.5), (-27, 8), (-32, 9.5), (-29, 4), (-31, -2), (-27, -3.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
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

Press the lines under **Your program** to open your program at this
step, with everything you have typed in it. Every step has them. If your
program stops working at any step, press **Reset to this step** there,
then **Are you sure?**, and your program becomes the one that step
should leave.

Press **Run**. The picture is the one you started with, because 0 - 200
is -200, the left edge. Now change the `0` in `main` and press **Run**
after each change:

- With `narwhal(200)`, the narwhal's head is at 0, the middle.
- With `narwhal(400)`, it is at 200, the right edge.
- With `narwhal(100)`, it is halfway between the left edge and the middle.

Where the narwhal is depends on one number. If something counted for you,
0, 1, 2 and on, and drew the picture again for each number, the narwhal
would swim across the sea.

## Handing over a function

`canvas.animate` does that counting. Until now every program ended with
`canvas.show`, which takes one picture and puts it on the canvas.
`canvas.animate` takes a function instead: one that makes a picture from
a number. It calls that function with 0 and shows the picture, then with
1, then with 2, and keeps going for as long as the animation plays.

Each of those calls is one **tick**. The clock on these pages ticks 60
times a second, and the ticks are counted from 0.

The function to hand over makes the whole picture from a tick. Add it
below `main`:

```nomi
fn scene(tick: Int) -> picture.Picture
    [water(), narwhal(tick), sand()]
    |> picture.group()
end
```

`scene` has an input, `tick`, and hands it on to `narwhal`. The list that
`main` grouped and showed is in `scene` now, so `main` needs one line.
Change `main` to this:

```nomi
fn main()
    canvas.animate(scene)
end
```

Look at how `scene` is written there. It has no parentheses after it.

- `scene(0)` calls the function and stands for the picture it hands back.
- `scene` alone stands for the function itself.

`canvas.animate` needs the function, because it is the one that will call
it, once for every tick: `scene(0)`, then `scene(1)`, then `scene(2)`,
and so on. So `main` hands the function over by its name.

<!-- edit here -->

```nomi-step
import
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

    [tail(), tusk(), body(), eye()]
    |> picture.group()
    |> picture.scale(300%)
    |> picture.move(time - 200, 30)
end

fn tail() -> picture.Picture
    picture.curve([(-21, 2.5), (-27, 8), (-32, 9.5), (-29, 4), (-31, -2), (-27, -3.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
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

Press **Run**, and the narwhal swims across the sea from the left edge.
Its head reaches the right edge at tick 400, a little under seven seconds
after the start.

While the narwhal swims, the button reads **Pause**, which holds it, and
then **Play**, which lets it go on. Beside the button are the tick on the
screen and a slider, which shows the narwhal at any moment.

The program never moves a picture. It draws a new one many times a
second, each with the narwhal a little further along. Seen one
after another, the pictures look like one narwhal swimming. A movie
works the same way.

Each of those pictures is called a **frame**. Each call of `scene` makes
one frame, so these programs show 60 frames per second, or 60 FPS.

## Change it

Make these changes to your program in the `narwhal` function, and press
**Play** after each.

1. Change `time - 200` to `time`. The narwhal starts in the middle and
   leaves on the right twice as soon. Then change it back.
2. `300%` is another way to write the Float 3.0, so `scale` also takes a
   number worked out. Change `picture.scale(300%)` to
   `picture.scale(time / 100)`. The narwhal starts as nothing and grows:
   at tick 100 it is its own size, and at tick 300 as big as before.
   Then change it back.

## A tail that turns

A part of the narwhal can depend on the tick too. Make the tail turn.

`picture.turn(Angle.degrees(90))` turns a picture a quarter turn
counterclockwise, the opposite way to a clock's hands, around its own
0, 0. `Angle.degrees(90)` is an angle of 90 degrees. So a part that should swing from its base is drawn with its
base at 0, 0, turned, and then moved into place. The new `tail` has its
points rewritten so that its base is at 0, 0. It turns 3 degrees for each
tick, and then moves to -22, 2.5, where it joins the body.

Change `tail` to this, in `narwhal` change `tail()` to `tail(tick)`, and
add the line `std::angle.Angle` under `import`, which brings in `Angle`
from the library `std::angle`:

```nomi
fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(Int.to_float(tick) * 3))
    |> picture.move(-22, 2.5)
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

Press **Play**. The tail turns at its base as the narwhal swims.

Any number in a picture can come from the tick: a place, a size, a turn.

## Predict it

When a picture moves, it helps to ask where it will be at one moment.
`dbg`, from [chapter 5](/book/names/#looking-at-a-value), answers that.

This program draws nothing, and no clock runs in it. `main` calls
`narwhal_x` three times, as `canvas.animate` would at ticks 0, 60 and
400, and prints where the narwhal is each time. Decide the three numbers,
then press **Show me**.

```nomi-run predict
fn main()
    dbg narwhal_x(0)
    dbg narwhal_x(60)
    dbg narwhal_x(400)
end

fn narwhal_x(tick: Int) -> Float
    Int.to_float(tick) - 200
end
```
<!-- expect
dbg line 2: narwhal_x(0) = -200.0
dbg line 3: narwhal_x(60) = -140.0
dbg line 4: narwhal_x(400) = 200.0
-->

The answers are -200.0, -140.0 and 200.0. A Float prints with a decimal
point, even when it is a whole number. Tick 60 is one second in, and by
then the narwhal has swum 60 to the right of where it started.

`narwhal_x` is a function that hands back a place instead of a picture,
so its result type is `Float`. A function can hand back any type of
value.

## Look at a value as it changes

`dbg` works in an animation too. It prints the value again at every
tick, and the page shows the one for the tick on the screen. The program below is your program from the last step. Follow
these steps.

1. In `narwhal`, add a line above `[tail(tick), tusk(), body(), eye()]`:
   `dbg time - 200`.
2. Press **Play**, and then **Pause**. Under the picture, **Output** shows
   what `dbg` printed at the tick you stopped on.
3. Drag the slider to tick 60. The output reads -140.0, the number you
   worked out above.
4. Drag the slider until the middle of the narwhal's head is on the line
   marked 100. Read the tick, and read what `dbg` shows.

```nomi-run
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

When a moving picture does something you did not expect, this is the way
to find out why. Put `dbg` in front of the value you are not sure of, and
drag the slider to the moment it goes wrong.

## Your turn

Each of these programs has a goal picture that moves. **Play** runs the
goal and yours side by side, and the slider compares them at any tick.
Change the program until yours moves the same way.

### A tail that turns the wrong way

This program draws the narwhal's tail alone, big, in the middle of the
sea. It should turn the way the goal's does, and it turns the other way.
Fix the `tail` function.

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
    [water(), tail(tick), sand()]
    |> picture.group()
end

fn tail(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - time * 3))
    |> picture.scale(800%)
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
Scale{wide: 8.0, tall: 8.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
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
Scale{wide: 8.0, tall: 8.0}
Save
Turn{degrees: -90.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
-->

```nomi-hint
The turn must grow as the tick grows. In 0 - time * 3 it shrinks, so the tail turns clockwise. The tail function under "A tail that turns" has the one you need.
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
    [water(), tail(tick), sand()]
    |> picture.group()
end

fn tail(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(time * 3))
    |> picture.scale(800%)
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
Scale{wide: 8.0, tall: 8.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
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
Scale{wide: 8.0, tall: 8.0}
Save
Turn{degrees: 90.0}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
-->

### A bubble that rises

This bubble drifts across the sea at one height, -100, just above the
sand. Make it rise as it goes, one step up for every two ticks, starting
from a height of -100.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [water(), bubble(tick), sand()]
    |> picture.group()
end

fn bubble(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.circle(5)
    |> picture.fill(.White)
    |> picture.move(time - 200, -100)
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
Move{x: -200.0, y: -100.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -170.0, y: -100.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
-->

```nomi-hint
Change only the second number of the move. It is -100 at every tick now. It has to get bigger as the tick grows.
```

```nomi-hint
One step up for every two ticks is time / 2. Add it to -100: -100 + time / 2.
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
    [water(), bubble(tick), sand()]
    |> picture.group()
end

fn bubble(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.circle(5)
    |> picture.fill(.White)
    |> picture.move(time - 200, -100 + time / 2)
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
Move{x: -200.0, y: -100.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -170.0, y: -85.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 0.0, y: -135.0}
Rectangle{width: 400.0, height: 30.0, fill: Some(Paint{red: 70, green: 78, blue: 72}), outline: None}
Restore
-->

## What you learned

- A picture moves when the program draws it again and again, each time a
  little different.
- A **tick** is one step of the animation's clock. On these pages there
  are 60 in a second, counted from 0, and each one shows one **frame**.
- `canvas.animate(scene)` calls `scene` once for every tick, with the
  count so far, and shows the picture it hands back.
- The tick is an `Int`, a whole number. A place is a `Float`, and
  `Int.to_float(tick)` gives the tick as a Float.
- `picture.turn` turns a picture by an angle, such as `Angle.degrees(3)`.
- A function's name with no parentheses stands for the function itself,
  which can be handed to another function.
- `dbg` prints a value, with the line it is on. In a picture that moves, it
  shows the value at the tick on the screen.

This tail spins all the way around, like a propeller, and a narwhal's
tail does not. Next: [Round and round](/book/round-and-round/), where the
tail's turn starts again before it goes far, and the narwhal comes back
after it leaves.
