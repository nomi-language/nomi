---
title: "11. Decisions"
description: "Learn Programming with Nomi, chapter 11: make a program choose between two things with if and else, by comparing numbers."
---

So far a program has done the same thing at every tick, with bigger
numbers. In this chapter it chooses. The sky is blue while the sun is up
and black after it has set.

## Day and night

Press **Run** on the program below and watch one whole crossing of the
sun, about four seconds, and what happens after it.

```nomi-run
import
    std::canvas
    std::picture
end

fn sky_color(tick: Int) -> picture.Color
    if tick % 460 < 230 then .Blue else .Black
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(sky_color(tick))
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
    [sky(tick), sun(tick), ground()]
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

The sky turns black for as long as one crossing takes, and then blue
again. One line decides which: the line inside `sky_color`.

### A question with two answers

`tick % 460 < 230` is a question: is this number less than 230? The answer
is one of two values, `True` or `False`.

A value that can only be `True` or `False` is called a **Boolean**. Its
type is written `Bool`, as a whole number's is written `Int`.

`tick` itself only goes up. What starts again is `tick % 460`, the part
left over: it runs from 0 to 459 and back to 0, as in chapter 10. For the
first half of each run it is less than 230, and for the second half it is
not. So the answer is `True` for 230 ticks, then `False` for 230.

These are the signs that compare two numbers:

- `<` is less than, and `>` is greater than.
- `<=` is less than or equal to, and `>=` is greater than or equal to.
- `==` is equal to. It is two equals signs, because one, `=`, already
  means giving a value a name.
- `!=` is not equal to.

### Choosing by the answer

`if tick % 460 < 230 then .Blue else .Black` reads almost as it would in
English. When the answer is `True` the line stands for the value after
`then`, and when it is `False`, for the value after `else`.

An `if` that stands for a value needs both parts. Whichever way the answer
goes, `sky_color` then has a color to hand back.

## Change it

The program below is the same one. Make these changes in `sky_color`, and
press **Run** after each.

1. Change the question so that the line reads
   `if tick % 230 > 115 then .Blue else .Black`. The count now starts
   again with every crossing of the sun. The sky is black until the sun
   reaches the middle, and blue for the rest of each crossing.
2. Change `>` to `<`. Now each crossing starts blue, and night falls as
   the sun passes the middle.
3. Change `.Black` to `.Purple`, or to any color you like.

```nomi-run
import
    std::canvas
    std::picture
end

fn sky_color(tick: Int) -> picture.Color
    if tick % 460 < 230 then .Blue else .Black
end

fn sky(tick: Int) -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(sky_color(tick))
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
    [sky(tick), sun(tick), ground()]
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

## Predict it

This program draws nothing. It prints the answers to five questions.
Decide each one, `True` or `False`, then press **Show me**.

```nomi-run predict
fn is_day(tick: Int) -> Bool
    tick % 460 < 230
end

fn main()
    dbg 3 < 5
    dbg 4 == 5
    dbg is_day(100)
    dbg is_day(300)
    dbg is_day(500)
end
```
<!-- expect
dbg line 6: 3 < 5 = True
dbg line 7: 4 == 5 = False
dbg line 8: is_day(100) = True
dbg line 9: is_day(300) = False
dbg line 10: is_day(500) = True
-->

The answers are `True`, `False`, `True`, `False` and `True`. Tick 500 is
day again: 500 is one 460 with 40 left over, and 40 is less than 230.

`is_day` is a function that hands back a `Bool`. A question with a name is
easier to read than the comparison itself, and chapter 12 uses that.

## Your turn

Each of these programs has a goal picture that changes. Press **Run** on
the goal to watch it. Then change the program until yours does the same,
and press **Run** on yours to compare.

### A lamp the right way around

This lamp should blink: lit yellow for 20 ticks, then gray for 20, and so
on, starting lit. It starts gray. Fix `lamp_color`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn lamp_color(tick: Int) -> picture.Color
    if tick % 40 < 20 then .Gray else .Yellow
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(lamp_color(tick))
end

fn scene(tick: Int) -> picture.Picture
    night =
        picture.rectangle(400, 300)
        |> picture.fill(.Black)

    [night, lamp(tick)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
-->

```nomi-hint
The question is right, and the two colors are in the wrong places. The color after then is the one the lamp has when the answer is True.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn lamp_color(tick: Int) -> picture.Color
    if tick % 40 < 20 then .Yellow else .Gray
end

fn lamp(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(lamp_color(tick))
end

fn scene(tick: Int) -> picture.Picture
    night =
        picture.rectangle(400, 300)
        |> picture.fill(.Black)

    [night, lamp(tick)]
    |> picture.group()
end

fn main()
    canvas.animate(scene)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Circle{radius: 40, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
-->

### A sunset

This sun sinks, and should turn orange at tick 20 and stay orange. It
turns orange for one tick only. Change the comparison in `sun_color`.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn sun_color(tick: Int) -> picture.Color
    if tick == 20 then .Orange else .Yellow
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(sun_color(tick))
    |> picture.move(0, 60 - tick)
end

fn scene(tick: Int) -> picture.Picture
    sky =
        picture.rectangle(400, 300)
        |> picture.fill(.Blue)

    [sky, sun(tick)]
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
Move{x: 0, y: 60}
Circle{radius: 40, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
-->

```nomi-hint
tick == 20 is True at one tick only. The sun should be orange at tick 20 and at every tick after it: greater than or equal to 20.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn sun_color(tick: Int) -> picture.Color
    if tick >= 20 then .Orange else .Yellow
end

fn sun(tick: Int) -> picture.Picture
    picture.circle(40)
    |> picture.fill(sun_color(tick))
    |> picture.move(0, 60 - tick)
end

fn scene(tick: Int) -> picture.Picture
    sky =
        picture.rectangle(400, 300)
        |> picture.fill(.Blue)

    [sky, sun(tick)]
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
Move{x: 0, y: 60}
Circle{radius: 40, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0, y: 30}
Circle{radius: 40, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
-->

## What you learned

- A comparison such as `tick < 230` is a question whose answer is `True`
  or `False`. Such a value is a **Boolean**, and its type is `Bool`.
- The comparing signs are `<`, `>`, `<=`, `>=`, `==` and `!=`.
- `if question then one else other` stands for the first value when the
  answer is `True` and the second when it is `False`.
- A function can hand back a `Bool`, which gives a question a name.

Next: [And, or, not](/book/and-or-not/), where a window lights up only at
night.
