---
title: "3. Many shapes"
description: "Learn Programming with Nomi, chapter 3: put several shapes in a list, draw them as one picture, and see why their order matters."
---

In this chapter you draw a house: a wall, a door and a roof. Every program
so far showed one shape. These show several.

## Two shapes

`canvas.show` shows one picture. To show two shapes, a program first joins
them into one picture. This program does that with a wall and a door: it
lists the two shapes, groups them, and shows the group.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(170, 110)
        |> picture.fill(.Orange),

        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -20),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

The square brackets, `[` and `]`, hold a **list**: several values in a row,
with a comma after each one. This list holds two pictures.

- The first is the wall, an orange rectangle. It is two lines long.
- The second is the door, a brown rectangle moved down by 20. It is three
  lines long.

Each picture in the list is a small pipeline of its own, ending at its
comma. A blank line keeps them apart.

After the list come two pipes. The first hands the whole list to
`picture.group`, which makes one picture from it. The second hands that
picture to `canvas.show`.

## Predict it

This program has the same two shapes, but the door comes first in the
list. Decide what you will see, then press **Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -20),

        picture.rectangle(170, 110)
        |> picture.fill(.Orange),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
-->

Only the wall shows. A group draws its pictures in the order of the list,
each one on top of the ones before it. The door is drawn first, and then
the wall covers it.

So the order of a list matters: put what is at the back first.

## Change it

The program below is the wall and the door again. Make these changes in
it.

1. Add a sun. Click at the end of the door's last line, after its comma,
   and press Enter. Then type these three lines and press **Run**:

   ```nomi
   picture.circle(30)
   |> picture.fill(.Yellow)
   |> picture.move(140, 100),
   ```

   You don't need to line the new lines up or match the spaces. When a
   program runs, the page tidies its text for you.

2. Delete the door's three lines and press **Run**. The wall and the sun
   are still there. A list can hold as many pictures as you like, or as
   few.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(170, 110)
        |> picture.fill(.Orange),

        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -20),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### The roof behind the wall

This house has a red roof. The roof is a square turned onto its corner by
`picture.turn(45)`, so it has a point at the top. It belongs behind the
wall, with only its top half showing, but it is last in the list and
covers the wall. Move the roof to the front of the list.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(170, 110)
        |> picture.fill(.Orange)
        |> picture.move(0, -40),

        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -60),

        picture.rectangle(120, 120)
        |> picture.turn(45)
        |> picture.fill(.Red)
        |> picture.move(0, 15),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -40.0}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 15.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 120.0, height: 120.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

```nomi-hint
The roof is the last four lines of the list, from picture.rectangle(120, 120) to the comma after its move. Cut those four lines and paste them on a new line right after the [ that opens the list.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(120, 120)
        |> picture.turn(45)
        |> picture.fill(.Red)
        |> picture.move(0, 15),

        picture.rectangle(170, 110)
        |> picture.fill(.Orange)
        |> picture.move(0, -40),

        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -60),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 15.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 120.0, height: 120.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -40.0}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

### A door

This house has no door. Add one as the last picture in the list: a
rectangle 40 wide and 70 tall, filled with `.Brown`, then moved to 0, -60.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(120, 120)
        |> picture.turn(45)
        |> picture.fill(.Red)
        |> picture.move(0, 15),

        picture.rectangle(170, 110)
        |> picture.fill(.Orange)
        |> picture.move(0, -40),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 15.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 120.0, height: 120.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -40.0}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

```nomi-hint
The door is three lines: picture.rectangle(40, 70), then a line that fills it, then a line that moves it, ending with a comma. Type them on a new line after the wall's comma.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(120, 120)
        |> picture.turn(45)
        |> picture.fill(.Red)
        |> picture.move(0, 15),

        picture.rectangle(170, 110)
        |> picture.fill(.Orange)
        |> picture.move(0, -40),

        picture.rectangle(40, 70)
        |> picture.fill(.Brown)
        |> picture.move(0, -60),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 15.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 120.0, height: 120.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -40.0}
Rectangle{width: 170.0, height: 110.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 40.0, height: 70.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
-->

## What you learned

- A **list** is several values in a row between `[` and `]`, with a comma
  after each one.
- `picture.group` makes one picture from a list of pictures.
- A group draws its pictures in the order of the list, so a later picture
  covers an earlier one. Put what is at the back first.
- `picture.turn(45)` turns a picture by 45 degrees, counterclockwise: the
  opposite way to the hands of a clock. `picture.turn(45, .Clockwise)` turns
  it the other way.

Next: [Words](/book/words/), where you put text on a sign.
