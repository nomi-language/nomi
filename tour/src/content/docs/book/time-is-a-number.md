---
title: "8. Time is a number"
description: "Learn Programming with Nomi, chapter 8: make a picture move by drawing it again and again from a number that grows."
---

Part 1 drew pictures that stand still. In this part they move. In this
chapter the sun crosses the sky of a scene like the one at the end of
[chapter 7](/book/functions-that-use-functions/).

## A sun that moves

This is what the chapter builds. A picture that moves has a **Play**
button where a still one has Run. Press it and watch the sun. Press
**Pause** when you have seen enough.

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

Beside the button is the number of the tick on the screen, and a slider.
Drag the slider to see the sun at any moment, earlier or later.
[A number that counts](#a-number-that-counts) says what a tick is.

The program never moves a picture. It draws a new picture many times a
second, and each one has the sun a little further along. Seen one after
another, the pictures look like one sun moving. A film works the same way.

Each of those pictures is called a **frame**. A game that shows 60 of them
a second runs at 60 frames per second, or 60 FPS.

You build it in the program below. It is the scene at the end of
[chapter 7](/book/functions-that-use-functions/#a-scene-of-your-own)
without the house and the trees, and its `sun` puts the sun at the left
edge. Press **Run**: the sky, the ground and half a sun appear, and
nothing moves. The rest of the chapter changes this program, step by
step, into the one at the top.

```nomi-run build
import
    std::canvas
    std::picture
end

fn main()
    [sky(), sun(), ground()]
    |> picture.group()
    |> canvas.show()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn sun() -> picture.Picture
    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(-200, 100)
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
-->

### A number that counts

`sky` and `ground` stay as they are. The first new piece is a function,
`scene`, that makes the whole picture. Add it below `main`:

```nomi
fn scene(tick: Int) -> picture.Picture
    [sky(), sun(tick), ground()]
    |> picture.group()
end
```

<!-- edit here -->

`scene` has an input, `tick`, and hands it on to `sun`. A **tick** is one
turn of the clock that drives the animation. The clock on these pages
ticks 60 times a second, and the ticks are counted from 0. Other systems
pick other speeds: 60 is this one's choice.

For every tick, `canvas.animate` calls `scene` with the count so far:
`scene(0)`, then `scene(1)`, then `scene(2)`, and so on. Each call makes
one frame, so these programs run at 60 FPS.

Your program has an error now, at `sun(tick)`, because `sun` takes no
input. It has an error until the last step, under
[Handing over a function](#handing-over-a-function).

So far `sun` has taken no input and put the sun in one place. Now it
takes the tick and works out the place from it. Change `sun` to this:

```nomi
fn sun(tick: Int) -> picture.Picture
    time = Int.to_float(tick)

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100)
end
```

<!-- edit here -->

The error moves to `main`, which still calls `sun()` with no tick.

`tick` is an `Int`, a whole number that counts. A place on the canvas is
a `Float`, and Nomi does not turn one into the other for you.
`Int.to_float(tick)` gives the Float with the same value. `sun` names it
`time` and uses it to place itself: `picture.move(time - 200, 100)`.

Nomi is strict about this on purpose. The two kinds of number do not
behave the same. For example, `7 / 2` is 3 and `7.0 / 2` is 3.5. If
Nomi changed one into the other without saying so, you would have to work
out which kind you had before you could trust an answer. As it is, the
change is written in your program, on the line where it happens:
`Int.to_float(tick)`. A number of the
wrong kind is an error before the program runs, with the line it is on,
and not a picture that comes out a little wrong.

- At tick 0, that is 0 - 200, so the sun is at -200, the left edge.
- At tick 200, it is at 0, the middle.
- At tick 400, it is at 200, the right edge. That is a little under seven
  seconds after the start.

So time, in this program, is a number that goes up by one, and where the
sun is depends on it.

### Handing over a function

Until now every program ended with `canvas.show`, which takes one picture
and puts it on the canvas. A picture that moves needs a new picture for
every tick, so one picture is not enough. `canvas.animate` takes a function
instead: one that makes a picture from a tick. It calls that function at
tick 0 and shows the picture, then at tick 1, and keeps going for as long
as the animation plays.

The list that `main` grouped and showed is in `scene` now, so `main`
needs one line. Change `main` to this:

```nomi
fn main()
    canvas.animate(scene)
end
```

<!-- edit here -->

Look at how `scene` is written there. It has no parentheses after it.

- `scene(0)` calls the function and stands for the picture it hands back.
- `scene` alone stands for the function itself.

`canvas.animate` needs the function, because it is the one that will call
it, once for every tick. So `main` hands the function over by its name.

The error is gone. Press **Run**, and the sun crosses the sky from the
left edge, as at the top of the chapter. Your editor started with a still
picture, so it keeps its Run button and has no slider. Press **Stop** to
end the run.

## Change it

Your program should now match this one. If yours does not run, go on
with this one. It is the sun you watched at the start of the chapter,
with **Play** and the slider. Make these changes in the `sun` function,
and press **Play** after each.

1. Change `time - 200` to `time`. The sun starts in the middle and leaves
   on the right twice as soon.
2. Change `time` back to `time - 200`, and change the `100` after it to
   `time / 4`. The sun now climbs as it crosses, one step up for every
   four ticks.
3. Change `picture.circle(30)` to `picture.circle(time / 10)`. The sun
   starts as nothing and grows.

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

Any number in a picture can come from the tick: a place, a size, a turn.
Whatever depends on it changes as time passes.

## Predict it

When a picture moves, it helps to ask where it will be at one moment.
`dbg`, from [chapter 5](/book/names/#looking-at-a-value), answers that:
it prints a value, with the line it is on.

This program draws nothing, and no clock runs in it. `main` calls `sun_x`
three times, as `canvas.animate` would at ticks 0, 60 and 400, and prints
where the sun is each time. Decide the three numbers, then press
**Show me**.

```nomi-run predict
fn main()
    dbg sun_x(0)
    dbg sun_x(60)
    dbg sun_x(400)
end

fn sun_x(tick: Int) -> Float
    Int.to_float(tick) - 200
end
```
<!-- expect
dbg line 2: sun_x(0) = -200.0
dbg line 3: sun_x(60) = -140.0
dbg line 4: sun_x(400) = 200.0
-->

The answers are -200.0, -140.0 and 200.0. A Float prints with a decimal
point, even when it is a whole number. Tick 60 is one second in, and by
then the sun has moved 60 to the right of where it started.

`sun_x` is a function that hands back a place instead of a picture, so its
result type is `Float`. A function can hand back any type of value.

## Look at a value as it changes

In [chapter 5](/book/names/#looking-at-a-value) you used `dbg` to look at
a value while a program ran. You can use it in an animation too. It prints
the value again at every tick, and the page shows the one for the tick on
the screen. The program below is this chapter's program again, as it was
before your changes. Follow these steps.

1. In `sun`, add a line above `picture.circle(30)`: `dbg time - 200`.
2. Press **Play**, and then **Pause**. Under the picture, **Output** shows
   what `dbg` printed at the tick you stopped on.
3. Drag the slider to tick 60. The output reads -140.0, the number you
   worked out above.
4. Drag the slider until the sun's middle is on the line marked 100. Read
   the tick, and read what `dbg` shows.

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

When a moving picture does something you did not expect, this is the way
to find out why. Put `dbg` in front of the value you are not sure of, and
drag the slider to the moment it goes wrong.

## Your turn

Each of these programs has a goal picture that moves. **Play** runs the goal
and yours side by side, tick by tick; pause, or drag the slider, to compare
them at any tick. Change the program until yours moves the same way.

### A sun that crosses

This sun should cross the sky from left to right, as the goal's does. It
goes the other way and leaves the canvas at once. Fix the `sun` function.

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
    time = Int.to_float(tick)

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(-200 - time, 100)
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
Move{x: -230.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
-->

```nomi-hint
The first number of the move must grow as the tick grows. In -200 - time it shrinks. The sun function under "A number that counts" has the one you need.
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

### A sun that sets

This sun crosses the sky at one height, 100. Make it sink as it goes, one
step down for every two ticks, starting from a height of 100.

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

```nomi-hint
Change only the second number of the move. It is 100 at every tick now. It has to get smaller as the tick grows.
```

```nomi-hint
One step down for every two ticks is time / 2. Take it away from 100: 100 - time / 2.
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
    time = Int.to_float(tick)

    picture.circle(30)
    |> picture.fill(.Yellow)
    |> picture.move(time - 200, 100 - time / 2)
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
Move{x: -170.0, y: 85.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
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
- A function's name with no parentheses stands for the function itself,
  which can be handed to another function.
- `dbg` prints a value, with the line it is on. In a picture that moves, it
  shows the value at the tick on the screen.

Next: [Round and round](/book/round-and-round/), where the sun comes back
after it leaves.
