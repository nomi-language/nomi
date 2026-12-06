---
title: "9. Round and round"
description: "Learn Programming with Nomi, chapter 9: make the sun come back after it leaves, with the remainder of a division, and change its speed."
---

In [chapter 8](/book/time-is-a-number/) the sun crossed the sky once and
was gone. In this chapter it comes back, again and again. That takes one
new function, `Int.remainder`.

## A sun that comes back

This is the sun you make in this chapter. Press **Play**. Watch the sun
reach the right edge, which takes a little under seven seconds, and see
what it does next.

While it plays, **Output** under the picture shows a number at each tick.
Drag the slider across tick 400 and watch the number go from 399 back to
0, at the moment the sun jumps back. The next section says what that
number is.

```nomi-run preview
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(400)
        |> dbg
        |> Int.to_float()

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end
```
<!-- expect
dbg line 24:
  tick
  |> Int.remainder(400)
  = 0
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -170.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

You start from the program you finished [chapter 8](/book/time-is-a-number/)
with. Press **Play**: the sun crosses the sky once and leaves. The rest of
this chapter changes this program, step by step, into the one above.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -170.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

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

So `Int.remainder(tick, 400)` counts from 0 up to 399 and then starts again at 0, however
big `tick` gets.

The only change to your program is in `sun`. Change `sun` to this:

```nomi
fn sun(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(400)
        |> dbg
        |> Int.to_float()

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100)
end
```

`main`, `scene`, `sky` and `ground` stay as they are.

`time` is made by a pipeline. It starts from `tick`, hands it to
`Int.remainder`, and hands that result on to `Int.to_float`, as a picture
is handed on to `picture.fill`. A pipe puts the value in as the first
input, so `tick |> Int.remainder(400)` is `Int.remainder(tick, 400)`.

The `|> dbg` stage in the middle prints what reaches it, the remainder,
and hands it on to `Int.to_float`. That is the number **Output** shows at
each tick.

Press **Play**. The sun crosses, jumps back to the left edge at tick 400,
and crosses again. Drag the slider across tick 400 and watch **Output**
go from 399 back to 0.

The sun moves to `time - 200`, so its place runs from the left edge to
the right edge and starts again.

A clock does the same. After 12 comes 1, not 13.

Take the `|> dbg` line out of `sun`. Press **Play**: the sun goes
round as before, and **Output** shows nothing.

## Change it

Here is the whole program. It is the sun from the start of the chapter
without the `|> dbg` stage, and your program should match it. If yours
does not run, go on with this one. Make these changes in the `sun`
function, and press **Play** after each.

1. Watch the edges first: the sun appears and vanishes half on the canvas.
   Change `400` to `460` and `200` to `230`. The lap is now 60 longer, the
   width of the sun, and it starts and ends fully off the canvas, so the
   sun glides in and out.
2. Change `tick`, the first line of the pipeline, to `tick * 2`. The sun
   crosses twice as fast.
3. Change `tick * 2` to `tick / 2`. The sun crosses at half the first
   speed.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(400)
        |> Int.to_float()

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -170.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

Multiplying the tick makes time pass faster for the sun, and dividing it
makes time pass slower. The multiplying or dividing comes first, and
`Int.remainder` works on its result.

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

A whole day is 240 ticks, which is four seconds. The next three chapters
use this function, so that their programs can talk about hours.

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

### A sun that starts in the middle

This sun starts its lap off the left edge. Make it start in the middle of
the sky, and go round from there as before.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(460)
        |> Int.to_float()

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 230, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -230.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

```nomi-hint
The lap is 460 ticks long, and the middle of the sky is halfway round it. The sun has to start 230 ticks into its lap.
```

```nomi-hint
Start the pipeline from tick + 230 in place of tick.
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
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun(tick: Int) -> picture.Picture
    time =
        tick + 230
        |> Int.remainder(460)
        |> Int.to_float()

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 230, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 30.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

### A ball that starts again

This ball rolls to the right and is never seen again. Make it start again
every 20 ticks.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(ball)
end

fn ball(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.circle(20)
    |> picture.fill(.Red)
    |> picture.move(time * 5 - 50, 0)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -50.0, y: 0.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 100.0, y: 0.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
-->

```nomi-hint
The ball's place comes from the tick, and the tick only goes up. The ball needs a count that starts again every 20 ticks.
```

```nomi-hint
That count is Int.remainder(tick, 20). Make time from it in place of tick, with a pipeline as in the chapter's sun function: start from tick, then |> Int.remainder(20), then |> Int.to_float().
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(ball)
end

fn ball(tick: Int) -> picture.Picture
    time =
        tick
        |> Int.remainder(20)
        |> Int.to_float()

    picture.circle(20)
    |> picture.fill(.Red)
    |> picture.move(time * 5 - 50, 0)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -50.0, y: 0.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 0.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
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

Next: [Decisions](/book/decisions/), where day turns to night.
