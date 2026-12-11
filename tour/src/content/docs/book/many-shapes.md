---
title: "3. Many shapes"
description: "Learn Programming with Nomi, chapter 3: put several shapes in a list, draw them as one picture, and see why their order matters."
---

In this chapter you draw a crab on a dark blue sea: two claws, a shell and
two eyes. Every program so far showed one shape. These show several.

## Two shapes

`canvas.show` shows one picture. To show two shapes, a program first joins
them into one picture. This program does that with the sea and the crab's
shell: it lists the two shapes, groups them, and shows the group.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
-->

The square brackets, `[` and `]`, hold a **list**: several values in a row,
with a comma after each one. This list holds two pictures.

- The first is the sea, a dark blue rectangle as big as the canvas.
- The second is the shell, an orange rectangle in the middle.

Each is two lines long.

Each picture in the list is a small pipeline of its own, ending at its
comma. A blank line keeps them apart.

After the list come two pipes. The first hands the whole list to
`picture.group`, which makes one picture from it. The second hands that
picture to `canvas.show`.

## Predict it

This program has the same two shapes, but the shell comes first in the
list. Decide what you will see, then press **Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(144, 80)
        |> picture.fill(.Orange),

        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
-->

Only the sea shows. A group draws its pictures in the order of the list,
each one on top of the ones before it. The shell is drawn first, and then
the sea covers it.

So the order of a list matters: put what is at the back first.

## Change it

The program below is the sea and the shell again. Make these changes in
it.

1. Add a gem. Click at the end of the shell's last line, after its comma,
   and press Enter. Then type these four lines:

   ```nomi
   picture.rectangle(30, 30)
   |> picture.turn(Angle.degrees(45))
   |> picture.fill(.Yellow)
   |> picture.move(140, 100),
   ```

   Add the line `std::angle.Angle` under `import`, and press **Run**. The
   gem is a square that `picture.turn(Angle.degrees(45))` turns onto its
   corner. A turn takes an angle, and `Angle.degrees(45)` makes one of 45
   degrees.

   You don't need to line the new lines up or match the spaces. When a
   program runs, the page tidies its text for you.

2. Delete the shell's two lines and press **Run**. The sea and the gem
   are still there. A list can hold as many pictures as you like, or as
   few.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
-->

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### The sea behind the crab

This crab has two claws, a shell and two eyes, each eye a black circle on a
white one. The sea belongs behind them all, but it is last in the list and
covers the crab. Move the sea to the front of the list.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(-84, 50),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(84, 50),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(-24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(-24, 52),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(24, 52),

        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
-->

```nomi-hint
The sea is the last two lines of the list, from picture.rectangle(400, 300) to the comma after its fill. Cut those two lines and paste them on a new line right after the [ that opens the list.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(-84, 50),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(84, 50),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(-24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(-24, 52),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(24, 52),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

### A second eye

This crab has one eye. Add the other as the last two pictures in the list:
a circle of radius 16 filled with `.White`, then a circle of radius 8
filled with `.Black`, each moved to 24, 52.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(-84, 50),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(84, 50),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(-24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(-24, 52),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

```nomi-hint
The first eye is the last six lines of the list. Copy them, paste them on a new line after the last comma, and change both -24s to 24.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(-84, 50),

        picture.circle(28)
        |> picture.fill(.Orange)
        |> picture.move(84, 50),

        picture.rectangle(144, 80)
        |> picture.fill(.Orange),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(-24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(-24, 52),

        picture.circle(16)
        |> picture.fill(.White)
        |> picture.move(24, 52),

        picture.circle(8)
        |> picture.fill(.Black)
        |> picture.move(24, 52),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 84.0, y: 50.0}
Circle{radius: 28.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Rectangle{width: 144.0, height: 80.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 16.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 24.0, y: 52.0}
Circle{radius: 8.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

## What you learned

- A **list** is several values in a row between `[` and `]`, with a comma
  after each one.
- `picture.group` makes one picture from a list of pictures.
- A group draws its pictures in the order of the list, so a later picture
  covers an earlier one. Put what is at the back first.
- `picture.turn(Angle.degrees(45))` turns a picture by 45 degrees,
  counterclockwise: the opposite way to the hands of a clock.
  `picture.turn(Angle.degrees(45), .Clockwise)` turns it the other way.

Next: [Words](/book/words/), where you put text on a shop sign.
