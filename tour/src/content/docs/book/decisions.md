---
title: "10. Decisions"
description: "Learn Programming with Nomi, chapter 10: make a program choose between two things with if and else, by comparing numbers."
---

So far a program has done the same thing at every tick, with bigger
numbers. In this chapter it chooses. The sky over a house is blue for half
the day and black for the other half.

## Day and night

This is what you build in this chapter. Press **Play**. A day lasts four
seconds. Watch the sky. **Output** under the picture shows the hour. Drag
the slider and watch **Output**: the sky turns black at the tick where the
hour goes from 11 to 12.

```nomi-run preview
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), ground(), house()]
    |> picture.group()
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(sky_color(tick))
end

fn sky_color(tick: Int) -> picture.Color
    dbg hour(tick)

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

fn house() -> picture.Picture
    roof =
        picture.rectangle(113, 113)
        |> picture.turn(45)
        |> picture.fill(.Red)

    wall =
        picture.rectangle(160, 120)
        |> picture.fill(.Orange)
        |> picture.move(0, -60)

    [roof, wall]
    |> picture.group()
end
```
<!-- expect
dbg line 21: hour(tick) = 0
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
-->

Here is the program you start from. It is the clock from
[chapter 9](/book/round-and-round/#a-clock), with a house where the sun
was and a sky that never changes. The ground is a thinner strip than
before, lower down, and `house` draws a red roof on an orange wall. The
`dbg` line in `scene` prints the hour. Press **Play**: the sky stays blue
all day, and **Output** counts the hours from 0 to 23. The rest of the
chapter changes this program, step by step, into the one at the top.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    dbg hour(tick)

    [sky(), ground(), house()]
    |> picture.group()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> picture.move(0, -120)
end

fn house() -> picture.Picture
    roof =
        picture.rectangle(113, 113)
        |> picture.turn(45)
        |> picture.fill(.Red)

    wall =
        picture.rectangle(160, 120)
        |> picture.fill(.Orange)
        |> picture.move(0, -60)

    [roof, wall]
    |> picture.group()
end
```
<!-- expect
dbg line 11: hour(tick) = 0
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
-->

### A question with two answers

The sky now changes with the time, so `sky` needs the tick. In `scene`,
change `sky()` to `sky(tick)`. Then change `sky` to this, and add the new
function `sky_color` under it. `sky_color` uses the clock to decide the
sky's color:

```nomi
fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(sky_color(tick))
end

fn sky_color(tick: Int) -> picture.Color
    if hour(tick) < 12 then .Blue else .Black
end
```

Press **Play**. The sky is blue for half of each day and black for the
other half.

`hour(tick) < 12` is a question: is the hour less than 12? The answer is
one of two values, `True` or `False`.

A value that can only be `True` or `False` is called a **Boolean**. Its
type is written `Bool`, as a whole number's is written `Int`.

For hours 0 to 11 the answer is `True`, and for hours 12 to 23 it is
`False`. So it is `True` for the first half of each day and `False` for
the second.

These are the signs that compare two numbers:

- `<` is less than, and `>` is greater than.
- `<=` is less than or equal to, and `>=` is greater than or equal to.
- `==` is equal to. It is two equals signs, because one, `=`, already
  means giving a value a name.
- `!=` is not equal to.

### Choosing by the answer

`if hour(tick) < 12 then .Blue else .Black` reads almost as it would in
English. When the answer is `True` the line stands for the value after
`then`, and when it is `False`, for the value after `else`.

An `if` that stands for a value needs both parts. Whichever way the answer
goes, `sky_color` then has a color to hand back.

Drag the slider and watch **Output**: the sky turns black at the tick
where the hour goes from 11 to 12.

The program does not need to print the hour any more. Take the line
`dbg hour(tick)` out of `scene`, with the empty line under it. Press
**Play**: the picture is the same, and **Output** stays empty.

This day is a simple one: light from midnight until noon, and dark after.
[Chapter 11](/book/and-or-not/) gives it a morning and an evening.

## Change it

Your program should now match this one. It is the picture from the start
of the chapter without its `dbg` line. If yours does not run, go on with
this one. Make these changes in `sky_color`, and press **Play** after
each.

1. Change `12` to `18`. The sky now stays blue until hour 18, six in the
   evening, and the night is short.
2. Change `<` to `>=`. Day and night change places: the sky is black
   until hour 18 and blue after it.
3. Change `.Black` to `.Purple`, or to any color you like.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    [sky(tick), ground(), house()]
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

fn house() -> picture.Picture
    roof =
        picture.rectangle(113, 113)
        |> picture.turn(45)
        |> picture.fill(.Red)

    wall =
        picture.rectangle(160, 120)
        |> picture.fill(.Orange)
        |> picture.move(0, -60)

    [roof, wall]
    |> picture.group()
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
-->

## Predict it

This program draws nothing. It prints five values. Decide each one, then
press **Show me**.

```nomi-run predict
fn main()
    dbg 3 < 5
    dbg 4 == 5
    dbg hour(50)
    dbg is_morning(50)
    dbg is_morning(150)
end

fn hour(tick: Int) -> Int
    Int.remainder(tick / 10, 24)
end

fn is_morning(tick: Int) -> Bool
    hour(tick) < 12
end
```
<!-- expect
dbg line 2: 3 < 5 = True
dbg line 3: 4 == 5 = False
dbg line 4: hour(50) = 5
dbg line 5: is_morning(50) = True
dbg line 6: is_morning(150) = False
-->

The answers are `True`, `False`, 5, `True` and `False`. Tick 50 is hour 5,
which is less than 12. Tick 150 is hour 15, which is not.

`is_morning` is a function that hands back a `Bool`. A question with a
name is easier to read than the comparison itself, and
[chapter 11](/book/and-or-not/) uses that.

A function that answers yes or no gets a name that reads as a question.
In Nomi such a name starts with `is_` or `has_`, as in `is_morning`, so
that `if is_morning(tick)` reads the way you would say it.

## Your turn

Each of these programs has a goal picture that changes. **Play** runs the
goal and yours side by side, tick by tick; pause, or drag the slider, to
compare them at any tick. Change the program until yours does the same.

### A lamp the right way around

This lamp should blink, starting lit: yellow when `is_blinking` says `True`,
and gray when it says `False`. It starts gray. Fix the `lamp` function.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    night =
        picture.rectangle(400, 300)
        |> picture.fill(.Black)

    [night, lamp(tick)]
    |> picture.group()
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(if is_blinking(tick) then .Gray else .Yellow)
end

fn is_blinking(tick: Int) -> Bool
    Int.remainder(tick, 40) < 20
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
-->

```nomi-hint
The question is right, and the two colors are in the wrong places. The color after then is the one the lamp has when the answer is True.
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
    night =
        picture.rectangle(400, 300)
        |> picture.fill(.Black)

    [night, lamp(tick)]
    |> picture.group()
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(if is_blinking(tick) then .Yellow else .Gray)
end

fn is_blinking(tick: Int) -> Bool
    Int.remainder(tick, 40) < 20
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
-->

### A sunset

This sun sinks, and should turn orange at tick 20 and stay orange. It
turns orange for one tick only. Change the comparison in `sun_color`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    sky =
        picture.rectangle(400, 300)
        |> picture.fill(.Blue)

    [sky, sun(tick)]
    |> picture.group()
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(sun_color(tick))
    |> picture.move(0, 60 - Int.to_float(tick))
end

fn sun_color(tick: Int) -> picture.Color
    if tick == 20 then .Orange else .Yellow
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: 60.0}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: 30.0}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
-->

```nomi-hint
tick == 20 is True at one tick only, tick 20 itself. At tick 21 the answer is False again, and the sun goes back to yellow.
```

```nomi-hint
The sun should be orange at tick 20 and at every tick after it. That is greater than or equal to 20, written >=.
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
    sky =
        picture.rectangle(400, 300)
        |> picture.fill(.Blue)

    [sky, sun(tick)]
    |> picture.group()
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(sun_color(tick))
    |> picture.move(0, 60 - Int.to_float(tick))
end

fn sun_color(tick: Int) -> picture.Color
    if tick >= 20 then .Orange else .Yellow
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: 60.0}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0.0, y: 30.0}
Circle{radius: 40.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
-->

## What you learned

- A comparison such as `hour(tick) < 12` is a question whose answer is
  `True` or `False`. Such a value is a **Boolean**, and its type is `Bool`.
- The comparing signs are `<`, `>`, `<=`, `>=`, `==` and `!=`.
- `if question then one else other` stands for the first value when the
  answer is `True` and the second when it is `False`.
- A function can hand back a `Bool`, which gives a question a name. Its
  name starts with `is_` or `has_`.

Next: [And, or, not](/book/and-or-not/), where a window lights up only at
night.
