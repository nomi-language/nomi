---
title: "10. Round and round"
description: "Learn Programming with Nomi, chapter 10: make the sun come back after it leaves, with the remainder of a division, and change its speed."
---

In chapter 9 the sun crossed the sky once and was gone. In this chapter it
comes back, again and again. That takes one new sign, `%`.

## A sun that comes back

Press **Run** on the program below. Watch the sun reach the right edge,
which takes a little under seven seconds, and see what it does next.

```nomi-run
import
    std::canvas
    std::picture
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(tick % 400 - 200, 100)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

The only change from chapter 9 is in `sun`: `tick - 200` has become
`tick % 400 - 200`.

### What is left over

Chapter 5 said that `/` divides and drops anything left over, so `7 / 3`
is 2. The sign `%` gives the part that `/` drops. Seven is two threes with
1 left over, so `7 % 3` is 1. The number `%` gives is called the
**remainder**.

Here is `tick % 400` as the ticks go by:

- At tick 0 it is 0, and at tick 399 it is 399. No whole 400 fits yet, so
  everything is left over.
- At tick 400 it is 0. One 400 fits exactly, with nothing left over.
- At tick 401 it is 1, and at tick 850 it is 50: two 400s, and 50 left.

So `tick % 400` counts from 0 up to 399 and then starts again at 0, however
big `tick` gets. Take 200 away, and the sun's place runs from the left edge
to the right edge and starts again.

A clock does the same. After 12 comes 1, not 13.

## Change it

The program below is the same one. Make these changes in the `sun`
function, and press **Run** after each.

1. Watch the edges first: the sun appears and vanishes half on the canvas.
   Change `400` to `460` and `200` to `230`. The lap is now 60 longer, the
   width of the sun, and it starts and ends fully off the canvas, so the
   sun glides in and out.
2. Change `tick % 460` to `tick * 2 % 460`. The sun crosses twice as fast.
3. Change `tick * 2` to `tick / 2`. The sun crosses at half the first
   speed.

```nomi-run
import
    std::canvas
    std::picture
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(tick % 400 - 200, 100)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -200, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

Multiplying the tick makes time pass faster for the sun, and dividing it
makes time pass slower. The multiplying or dividing comes first, and `%`
works on its result.

## Predict it

This program draws nothing. It asks what `lap` hands back at four ticks.
Decide the four numbers, then press **Show me**.

```nomi-run predict
fn lap(tick: Int) -> Int
    tick % 100
end

fn main()
    dbg lap(30)
    dbg lap(99)
    dbg lap(100)
    dbg lap(250)
end
```
<!-- expect
dbg line 6: lap(30) = 30
dbg line 7: lap(99) = 99
dbg line 8: lap(100) = 0
dbg line 9: lap(250) = 50
-->

The answers are 30, 99, 0 and 50. Up to 99 nothing is taken away. At 100
the count starts again, and 250 is two 100s with 50 left over.

## Your turn

Each of these programs has a goal picture that moves. **Run** plays the goal
and yours side by side, tick by tick; pause, or drag the slider, to compare
them at any tick. Change the program until yours moves the same way.

### A faster sun

This sun takes too long to cross. Make it cross twice as fast.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(tick % 460 - 230, 100)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -230, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

```nomi-hint
Multiply the tick by 2 before the remainder is taken: tick * 2 % 460.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(tick * 2 % 460 - 230, 100)
end

fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -230, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: -170, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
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

fn ball(tick: Int) -> picture.Picture
    picture.circle(20)
    |> picture.fill(.Red)
    |> picture.move(tick * 5 - 50, 0)
end

fn main()
    canvas.animate(ball)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -50, y: 0}
Circle{radius: 20, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
-->

```nomi-hint
The ball should use a count that starts again every 20 ticks in place of the tick itself. That count is tick % 20.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn ball(tick: Int) -> picture.Picture
    picture.circle(20)
    |> picture.fill(.Red)
    |> picture.move(tick % 20 * 5 - 50, 0)
end

fn main()
    canvas.animate(ball)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -50, y: 0}
Circle{radius: 20, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 0, y: 0}
Circle{radius: 20, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
-->

## What you learned

- `%` gives the **remainder**, what is left over after a division. `7 % 3`
  is 1.
- `tick % 400` counts from 0 to 399 and starts again, so anything built
  from it repeats.
- Multiplying the tick makes a thing move faster, and dividing it makes it
  move slower.
- When a line has several signs, `*`, `/` and `%` are worked out before `+`
  and `-`.

Next: [Decisions](/book/decisions/), where day turns to night.
