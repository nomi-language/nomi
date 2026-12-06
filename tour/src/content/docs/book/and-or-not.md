---
title: "11. And, or, not"
description: "Learn Programming with Nomi, chapter 11: join two questions with and and or, turn one around with not, and light a window only at night."
---

[Chapter 10](/book/decisions/#day-and-night)'s day ran from midnight to
noon, which one question could tell. A real day runs from morning to
evening, and "is it day?" then takes two questions at once. In this
chapter a window in the house is lit only at night.

## A day from 6 to 18

This is what you build in this chapter. Press **Play** and watch the sky
and the window as the days pass.

```nomi-run preview
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), ground(), roof(), wall(), window(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_day(tick) then .Blue else .Black)
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> picture.move(0, -120)
end

fn roof() -> picture.Picture
    picture.rectangle(113, 113)
    |> picture.turn(45)
    |> picture.fill(.Red)
end

fn wall() -> picture.Picture
    picture.rectangle(160, 120)
    |> picture.fill(.Orange)
    |> picture.move(0, -60)
end

fn window(tick: Int) -> picture.Picture
    picture.rectangle(40, 40)
    |> picture.fill(if not is_day(tick) then .Yellow else .Gray)
    |> picture.move(0, -50)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
-->

Start from the program [chapter 10](/book/decisions/#change-it) ended
with, in the editor below. It has two new pieces. `house` is split into
two functions, `roof` and `wall`, with the same code, and `window` draws a
gray square on the wall. `scene` lists the window last, so it is drawn on
top of the wall. Press **Play**: the sky is blue until hour 12 and black
after it, as in chapter 10, and the window stays gray. The rest of this
chapter changes this program, step by step, into the one above.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), ground(), roof(), wall(), window()]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(sky_color(tick))
end

fn sky_color(tick: Int) -> picture.Color
    if hour(tick) < 12 then .Blue else .Black
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> picture.move(0, -120)
end

fn roof() -> picture.Picture
    picture.rectangle(113, 113)
    |> picture.turn(45)
    |> picture.fill(.Red)
end

fn wall() -> picture.Picture
    picture.rectangle(160, 120)
    |> picture.fill(.Orange)
    |> picture.move(0, -60)
end

fn window() -> picture.Picture
    picture.rectangle(40, 40)
    |> picture.fill(.Gray)
    |> picture.move(0, -50)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

### Two questions at once

It is day from 6 o'clock until 18 o'clock, which is 6 in the evening. That
is two questions, and both must be true:

```nomi
hour(tick) >= 6 and hour(tick) < 18
```

`and` joins two questions into one. The answer is `True` only when both
answers are `True`. At hour 3 the first is false, at hour 20 the second is
false, and at hour 10 both are true.

The question gets a name, `is_day`. Add this function under `sky_color`:

```nomi
fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end
```

Its answer is `True` or `False`, so its type is `Bool`. Press **Play**: the
picture is the same as before, because nothing asks `is_day` yet.

In [chapter 10's day and night](/book/decisions/#day-and-night), `sky`
took its color from `sky_color`. Now `sky` asks `is_day` and chooses the
color itself. Change `sky` to this, and delete `sky_color`, which nothing
uses now:

```nomi
fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_day(tick) then .Blue else .Black)
end
```

Press **Play**. The sky starts black, turns blue at hour 6, and turns
black again at hour 18.

### One or the other

Night is the rest: before 6, or from 18 on. Either one is enough:

```nomi
hour(tick) < 6 or hour(tick) >= 18
```

`or` also joins two questions. The answer is `True` when at least one of
the answers is `True`.

### The other way around

The window is lit when it is not day. `not` turns an answer around: `not`
before `True` is `False`, and before `False` it is `True`. So the window
asks `not is_day(tick)`, and has no need of a second function for night.
Change `window` to this:

```nomi
fn window(tick: Int) -> picture.Picture
    picture.rectangle(40, 40)
    |> picture.fill(if not is_day(tick) then .Yellow else .Gray)
    |> picture.move(0, -50)
end
```

`window` now takes the tick, so in `scene` change `window()` to
`window(tick)` as well. Press **Play**. The window is gray by day and
yellow at night.

## Change it

Your program should now match this one. If yours does not run, go on with
this one. Make these changes, and press **Play** after each.

1. In `is_day`, change `6` to `9`. The day starts three hours later, and
   the window stays lit until then.
2. In `window`, change `not is_day(tick)` to `hour(tick) >= 18`. The
   window is now lit in the evening only. At midnight the hours start
   again from 0, and it goes dark.
3. In the same place, add `or hour(tick) < 2` after `hour(tick) >= 18`.
   The window now stays lit for two hours after midnight.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), ground(), roof(), wall(), window(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_day(tick) then .Blue else .Black)
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> picture.move(0, -120)
end

fn roof() -> picture.Picture
    picture.rectangle(113, 113)
    |> picture.turn(45)
    |> picture.fill(.Red)
end

fn wall() -> picture.Picture
    picture.rectangle(160, 120)
    |> picture.fill(.Orange)
    |> picture.move(0, -60)
end

fn window(tick: Int) -> picture.Picture
    picture.rectangle(40, 40)
    |> picture.fill(if not is_day(tick) then .Yellow else .Gray)
    |> picture.move(0, -50)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Turn{degrees: 45.0}
Rectangle{width: 113.0, height: 113.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 160.0, height: 120.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Rectangle{width: 40.0, height: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
-->

## Predict it

This program draws nothing. It prints six values. Decide each one, then
press **Show me**.

```nomi-run predict
fn main()
    dbg 3 < 5 and 5 < 4
    dbg 3 < 5 or 5 < 4
    dbg not (3 < 5)
    dbg hour(100)
    dbg is_day(100)
    dbg is_day(200)
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end
```
<!-- expect
dbg line 2: 3 < 5 and 5 < 4 = False
dbg line 3: 3 < 5 or 5 < 4 = True
dbg line 4: not (3 < 5) = False
dbg line 5: hour(100) = 10
dbg line 6: is_day(100) = True
dbg line 7: is_day(200) = False
-->

The answers are `False`, `True`, `False`, 10, `True` and `False`. Tick 100
is hour 10, which is day. Tick 200 is hour 20, which is not.

The parentheses in `not (3 < 5)` make `not` turn around the whole
question.

## Your turn

Each of these programs has a goal picture that changes. **Play** runs the
goal and yours side by side, tick by tick; pause, or drag the slider, to
compare them at any tick. Change the program until yours does the same.

### A porch light

This light should be on at night: before hour 6, or from hour 18 on. It
never comes on, and the sky never goes dark. Fix `is_night`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), light(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_night(tick) then .Black else .Blue)
end

fn is_night(tick: Int) -> Bool
    hour(tick) < 6 and hour(tick) >= 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn light(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(if is_night(tick) then .Yellow else .Gray)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
-->

```nomi-hint
No hour is both less than 6 and at least 18, so and is never True here. Night is one or the other.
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
    [sky(tick), light(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_night(tick) then .Black else .Blue)
end

fn is_night(tick: Int) -> Bool
    hour(tick) < 6 or hour(tick) >= 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn light(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(if is_night(tick) then .Yellow else .Gray)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
-->

### A light that blinks at night

This lamp is lit all night. Make it blink at night instead. The program
has a function `is_blinking` for that, which nothing calls yet: it says
`True` for 10 ticks and `False` for the next 10. The lamp should stay dark
all day, as it does now.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), lamp(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_day(tick) then .Blue else .Black)
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(if not is_day(tick) then .Yellow else .Gray)
end

fn is_blinking(tick: Int) -> Bool
    Int.remainder(tick, 20) < 10
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
-->

```nomi-hint
The lamp is lit when two things are both true: it is not day, and is_blinking(tick) says True. Join the second question to the first with and.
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
    [sky(tick), lamp(tick)]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(if is_day(tick) then .Blue else .Black)
end

fn is_day(tick: Int) -> Bool
    hour(tick) >= 6 and hour(tick) < 18
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(30)
    |> picture.fill(if not is_day(tick) and is_blinking(tick) then .Yellow else .Gray)
end

fn is_blinking(tick: Int) -> Bool
    Int.remainder(tick, 20) < 10
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 30.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
-->

## What you learned

- `and` joins two questions. The answer is `True` only when both are.
- `or` joins two questions. The answer is `True` when at least one is.
- `not` turns an answer around.
- A question with a name, such as `is_day`, can be used inside other
  questions.

Next: [Checking your work](/book/checking-your-work/), where you write
checks that a function does what you meant.
