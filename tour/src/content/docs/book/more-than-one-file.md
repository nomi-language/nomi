---
title: "14. More than one file"
description: "Learn Programming with Nomi, chapter 14: change how a program is written without changing what it does, give a type its own functions, move the narwhal into a file of its own, and import it."
---

The last program of [chapter 13](/book/a-thing-with-parts/) is about 120
lines, and only the dozen lines of `scene` say where the narwhal swims.
The rest say what a narwhal is and how to draw it. As a program grows, it
gets harder to find the part you are working on. In this chapter you tidy
that program, six times, and it keeps doing what it did. The game looks
the same at the end; the code is easier to work on.

## A better name

Press **Play** on the program below. It is the swimming narwhal of
chapter 13 with one name changed: `draw` is now `draw_narwhal`.

```nomi-run
import
    std::angle.Angle
    std::canvas
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), draw_narwhal(narwhal)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_narwhal(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```
<!-- expect
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

The picture is the same. The name says more. A program with a floor and a
narwhal has two things to draw, and `draw` did not say which. `floor`
already says what it hands back, so it keeps its name.

Changing how a program is written without changing what it does is
called **refactoring**. Code is
read many more times than it is written, by other people and by you a
month later, so programmers keep reshaping code that already works to
make it easier to read and to change.

### Try it

Rename `home` to `middle`. It appears in two places in `scene`: change
both, then press **Play**. The narwhal swims as before. That was a
refactoring.

A refactoring has gone wrong when the program does something else
afterward. Pressing **Play** is one way to check. The tests of
[chapter 12](/book/checking-your-work/) are a better one.

## A file for the narwhal

Code that belongs together can go in a file of its own. The program below
is the same one in two files. It has two tabs above its code,
`main.nomi` and `narwhal.nomi`. Click each tab and read it, then press
**Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture
    narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> picture.Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = narwhal.Narwhal{x: 0, y: 0, size: 200%, age: 0}
    swimmer = {..home, x: across - 230, age: tick}

    [floor(), narwhal.draw_narwhal(swimmer)]
    |> picture.group()
end

fn floor() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int
end

fn draw_narwhal(narwhal: Narwhal) -> picture.Picture
    tick = narwhal.age

    [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
    |> picture.group()
    |> picture.scale(narwhal.size)
    |> picture.move(narwhal.x, narwhal.y)
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> picture.Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> picture.Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```
<!-- expect
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

`narwhal.nomi` holds the narwhal: the struct, `draw_narwhal`, and the
functions that draw its parts. `main.nomi` holds what this program does
with it: `main`, `scene` and `floor`. A file of code is called a
**module**.

The three tests moved too, to the end of `narwhal.nomi`. A test lives in
the file with the code it tests, and `swing`, `blinking?` and `curl` are
in `narwhal.nomi` now. **Play** still runs them.

The first line of `narwhal.nomi` is a comment, a note for people that
the computer skips. A comment that starts with `//#` at the top of a file
says what the file holds.

### Using a module

`main.nomi` begins with `import`, as every program that draws has. The
new line there is `narwhal`. It brings in the file `narwhal.nomi`, named
without its ending, the same way `std::picture` brings in a module that
comes with Nomi.

After that, `main.nomi` uses what `narwhal` holds by its name and a dot:
`narwhal.Narwhal` and `narwhal.draw_narwhal(swimmer)`. You have written
`picture.circle(60)` since [chapter 1](/book/a-first-picture/). `picture`
is a module too, one that somebody else wrote.

Two more things changed. `narwhal.nomi` imports `std::angle.Angle` now,
since only the narwhal's parts turn. And `scene` calls its narwhal
`swimmer`, because in `main.nomi` the name `narwhal` now means the file.

### Try it

1. Open `narwhal.nomi` and change the eye's `.Rgb((20, 30, 48))` to
   `.Red`. Press **Play**. Nothing in `main.nomi` changed, and its narwhal
   did.
2. Open `main.nomi` and add a second narwhal to the list in `scene`:
   `narwhal.draw_narwhal({..swimmer, y: -80})`. Both narwhals come from
   the one `draw_narwhal`.

## Types by name

`narwhal.Narwhal` and `picture.Picture` are a lot to write for a type's
name. An import can bring a type in by name, so that the code can say
`Narwhal` and `Picture`. Here is `main.nomi` written that way. Read its
`import`.

```nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.{self, Narwhal}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    swimmer = {..home, x: across - 230, age: tick}

    [floor(), narwhal.draw_narwhal(swimmer)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

- `narwhal.{self, Narwhal}` brings in two things from `narwhal.nomi`,
  listed between the braces. `Narwhal` is the type, by name. `self` is
  the module itself, so that `narwhal.draw_narwhal` still works.
- `std::picture.{self, Picture}` does the same for `picture` and its type
  `Picture`.

`scene` now makes a narwhal with `Narwhal{...}` and hands back a
`Picture`. `narwhal.nomi` imports `Picture` the same way.

The functions keep their module in front: `narwhal.draw_narwhal(swimmer)`,
`picture.group()`. That is on purpose. A reader of `main.nomi` can see
where each function comes from without looking it up.

## A function that belongs to a type

One more refactoring. `draw_narwhal` only makes sense for a narwhal: it
takes a `Narwhal` and draws it. A function like that can belong to the
type. In the program below, `draw_narwhal` has moved inside
`struct Narwhal` in `narwhal.nomi`, below the fields, under a shorter
name, `draw`. Read both tabs, then press **Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```
<!-- expect
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

### A type's functions

The functions that belong to `Narwhal` go inside `struct Narwhal`, after
its fields and a blank line, before its `end`. A function in there is
called with the type's name and a dot in front: `Narwhal.draw(narwhal)`.
That reads as "the narwhal's own `draw`", so the name no longer needs
`_narwhal` on its end. A sand dollar could have a `draw` too, and
`SandDollar.draw` would not be mixed up with `Narwhal.draw`.

`swing`, `tail` and the other parts take a tick, not a narwhal, so they
stay outside the type.

`main.nomi` now uses only the type, so it imports `narwhal.Narwhal`, with
no `self`, and the narwhal in `scene` gets its name back.

Every call still says where its function comes from: its type, as in
`Narwhal.draw(narwhal)`, or its module, as in `picture.group()`. The rest
of this book writes programs this way.

## A note for the caller

`main.nomi` calls `Narwhal.draw`, and its body is in another file. Someone
reading `scene` cannot tell from the call that the narwhal's age moves its
tail, body and eye. They would have to open `narwhal.nomi` and read `draw`
to find out.

A line above the function can tell them. In `narwhal.nomi`, right above
`fn draw`, the program below has this line:

```nomi
    /// The narwhal at its place, its tail, body and eye moving with its age.
```

A comment that starts with `///` is a **doc comment**. It goes right above
a function and says what the function hands back, for whoever calls it
without reading its body. The editors on this site show it: hover over
`Narwhal.draw` in `main.nomi` below, and the box that opens shows the
function's first line, and under it the doc comment.

From here on, a function that another file calls gets a doc comment,
unless its name already says it all. A doc comment does not repeat the
name; it says what the name leaves out.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    /// The narwhal at its place, its tail, body and eye moving with its age.
    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end
```
<!-- expect
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

## A test beside its function

The three tests at the end of `narwhal.nomi` each try one function on a
few values. A test like that can sit right above its function, where
someone reading the function finds it. Here is the test of `blinking?`
written that way:

```nomi
//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
```

Each line that starts with `//!` is a line of the test, written as it would
be in a `test` block. The `//!` lines right above a function are one
**attached test**, a test that lives with its function, and a line of only
`//` closes it. **Play** runs it as it runs a `test` block. It has no name
of its own: the report names it by its function and its lines.

In the program below, the tests of `swing`, `blinking?` and `curl` sit
above their functions, and the three `test` blocks are gone. Read
`narwhal.nomi`, then press **Play** and read the report.

```nomi-run
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    /// The narwhal at its place, its tail, body and eye moving with its age.
    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end
```
<!-- expect
ok swing //! test lines 25-28
ok blinking? //! test lines 40-43
ok curl //! test lines 52-53
test result: ok. 3 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

## Predict it

This program draws nothing. It has a type, `Place`, a point in the arena,
with two functions of its own inside `struct Place`. Decide the four
values, then press **Show me**.

```nomi-run predict
struct Place
    x: Float
    y: Float

    fn moved(place: Place, across: Float) -> Place
        {..place, x: place.x + across}
    end

    fn right_of_middle?(place: Place) -> Bool
        place.x > 0
    end
end

fn main()
    start = Place{x: -30, y: 40}
    later = Place.moved(start, 50)

    dbg Place.right_of_middle?(start)
    dbg Place.right_of_middle?(later)
    dbg later.x
    dbg start.x
end
```
<!-- expect
dbg line 18: Place.right_of_middle?(start) = False
dbg line 19: Place.right_of_middle?(later) = True
dbg line 20: later.x = 20.0
dbg line 21: start.x = -30.0
-->

The answers are `False`, `True`, 20.0 and -30.0. `start` is left of the
middle. `Place.moved(start, 50)` hands back a copy 50 farther right, so
`later` is at 20, right of the middle. `start` is still at -30: a changed
copy leaves the first value as it was.

## What goes where

There is no one right way to sort a program into files. These habits
help.

- A function that works on one type goes inside that type's declaration.
- Put together what belongs together. `narwhal.nomi` is about the
  narwhal: what it is and how it looks.
- `main.nomi` holds `main` and what this one program does.
- In a file, put `main` first and each function below the one that calls
  it. A reader meets what the program does before how it does it.
- Name a file for what is in it, and a function for what it does or what
  it hands back.
- Do not split too early. A program of 20 lines is easier to read in one
  file.

Often there is no one right name, or one right place for a piece of
code. Do not let questions like these stop you. Build the thing first, with
the names that come to mind. A program that works can be refactored
later.

## Your turn

### A sand dollar on the floor

The goal has a sand dollar at 100, -100, under the narwhal. A third
file, `sand_dollar.nomi`, has a struct `SandDollar` with its own `draw`,
and `main.nomi` does not use it. Fix `main.nomi` so that your picture
has the sand dollar too.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    [floor(), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    /// The narwhal at its place, its tail, body and eye moving with its age.
    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

// FILE: sand_dollar.nomi
//# A sand dollar: where it lies on the floor, and its picture.

import std::picture.{self, Picture}

struct SandDollar
    x: Float
    y: Float

    fn draw(sand_dollar: SandDollar) -> Picture
        shell =
            picture.circle(7)
            |> picture.fill(.Rgb((240, 225, 190)))

        mark =
            picture.polygon([
                (0,    4.2),
                (1,    1.4),
                (4,    1.3),
                (1.6,  -0.5),
                (2.5,  -3.4),
                (0,    -1.7),
                (-2.5, -3.4),
                (-1.6, -0.5),
                (-4,   1.3),
                (-1,   1.4),
            ])
            |> picture.fill(.Rgb((200, 180, 140)))

        [shell, mark]
        |> picture.group()
        |> picture.scale(200%)
        |> picture.move(sand_dollar.x, sand_dollar.y)
    end
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

```nomi-hint
SandDollar has to be imported by name, like Narwhal. Add the line sand_dollar.SandDollar to the import in main.nomi.
```

```nomi-hint
In scene, make a sand dollar with SandDollar{x: 100, y: -100}.
```

```nomi-hint
Add SandDollar.draw(sand_dollar) to the list, after the floor and before the narwhal.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas
    std::picture.{self, Picture}
    narwhal.Narwhal
    sand_dollar.SandDollar
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    across =
        (tick + 230)
        |> Int.remainder(460)
        |> Int.to_float()

    home = Narwhal{x: 0, y: 0, size: 200%, age: 0}
    narwhal = {..home, x: across - 230, age: tick}

    sand_dollar = SandDollar{x: 100, y: -100}

    [floor(), SandDollar.draw(sand_dollar), Narwhal.draw(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

// FILE: narwhal.nomi
//# The narwhal: where it is, how big it is and how old, and its picture.

import
    std::angle.Angle
    std::picture.{self, Picture}
end

struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    /// The narwhal at its place, its tail, body and eye moving with its age.
    fn draw(narwhal: Narwhal) -> Picture
        tick = narwhal.age

        [tail(tick), tusk(), body(tick), flipper(tick), eye(tick)]
        |> picture.group()
        |> picture.scale(narwhal.size)
        |> picture.move(narwhal.x, narwhal.y)
    end
end

fn swing(tick: Int) -> Float
    step = Int.remainder(tick, 40)

    if step < 20 then
        Int.to_float(step) - 10
    else
        30 - Int.to_float(step)
    end
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

// FILE: sand_dollar.nomi
//# A sand dollar: where it lies on the floor, and its picture.

import std::picture.{self, Picture}

struct SandDollar
    x: Float
    y: Float

    fn draw(sand_dollar: SandDollar) -> Picture
        shell =
            picture.circle(7)
            |> picture.fill(.Rgb((240, 225, 190)))

        mark =
            picture.polygon([
                (0,    4.2),
                (1,    1.4),
                (4,    1.3),
                (1.6,  -0.5),
                (2.5,  -3.4),
                (0,    -1.7),
                (-2.5, -3.4),
                (-1.6, -0.5),
                (-4,   1.3),
                (-1,   1.4),
            ])
            |> picture.fill(.Rgb((200, 180, 140)))

        [shell, mark]
        |> picture.group()
        |> picture.scale(200%)
        |> picture.move(sand_dollar.x, sand_dollar.y)
    end
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 100.0, y: -100.0}
Save
Scale{wide: 2.0, tall: 2.0}
Circle{radius: 7.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Polygon{points: [(0.0, 4.2), (1.0, 1.4), (4.0, 1.3), (1.6, -0.5), (2.5, -3.4), (0.0, -1.7), (-2.5, -3.4), (-1.6, -0.5), (-4.0, 1.3), (-1.0, 1.4)], fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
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
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 100.0, y: -100.0}
Save
Scale{wide: 2.0, tall: 2.0}
Circle{radius: 7.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Polygon{points: [(0.0, 4.2), (1.0, 1.4), (4.0, 1.3), (1.6, -0.5), (2.5, -3.4), (0.0, -1.7), (-2.5, -3.4), (-1.6, -0.5), (-4.0, 1.3), (-1.0, 1.4)], fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Restore
Save
Move{x: 30.0, y: 0.0}
Save
Scale{wide: 2.0, tall: 2.0}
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
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
-->

### The other tab

`Narwhal.grown` should hand back a narwhal twice the size. The tests in
`main.nomi` say it does not. The tests are right, and `grown` is in
`narwhal.nomi`, inside `struct Narwhal`. Fix it there until both tests
pass.

```nomi-run lesson
// FILE: main.nomi
import narwhal.Narwhal

// The checks below run when you press Check. You don't need to change them.
// The mistake is in narwhal.nomi.
test "a narwhal of 50% grows to 100%"
    narwhal = Narwhal{x: 10, y: 20, size: 50%, age: 0}

    assert Narwhal.grown(narwhal).size == 100%
end

test "a narwhal of 200% grows to 400%"
    narwhal = Narwhal{x: 10, y: 20, size: 200%, age: 0}

    assert Narwhal.grown(narwhal).size == 400%
end

// FILE: narwhal.nomi
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    fn grown(narwhal: Narwhal) -> Narwhal
        {..narwhal, size: narwhal.size + 10%}
    end
end
```

```nomi-hint
Open the narwhal.nomi tab. grown adds 10% to the size.
```

```nomi-hint
Twice the size is narwhal.size * 2.
```

```nomi-solution
// FILE: main.nomi
import narwhal.Narwhal

// The checks below run when you press Check. You don't need to change them.
// The mistake is in narwhal.nomi.
test "a narwhal of 50% grows to 100%"
    narwhal = Narwhal{x: 10, y: 20, size: 50%, age: 0}

    assert Narwhal.grown(narwhal).size == 100%
end

test "a narwhal of 200% grows to 400%"
    narwhal = Narwhal{x: 10, y: 20, size: 200%, age: 0}

    assert Narwhal.grown(narwhal).size == 400%
end

// FILE: narwhal.nomi
struct Narwhal
    x:    Float
    y:    Float
    size: Float
    age:  Int

    fn grown(narwhal: Narwhal) -> Narwhal
        {..narwhal, size: narwhal.size * 2}
    end
end
```

## What you learned

- **Refactoring** is changing how a program is written without changing
  what it does.
- A type's declaration holds the functions that belong to it, after its
  fields. One inside `struct Narwhal` is called through the type:
  `Narwhal.draw(narwhal)`.
- A **module** is a file of code. `import narwhal` brings in
  `narwhal.nomi`, and `narwhal.draw_narwhal(swimmer)` calls the
  `draw_narwhal` in it.
- `import narwhal.{self, Narwhal}` also brings the type `Narwhal` in by
  name.
- Every call says where its function comes from: its type or its module.
- A **doc comment**, a line that starts with `///` right above a function,
  says what the function hands back, for whoever calls it.
- `//!` lines right above a function are an **attached test** of it, closed
  by a line of `//`.

Next: [Remembering](/book/remembering/), where the narwhal keeps swimming
from where it was a moment ago.
