---
title: "4. Words"
description: "Learn Programming with Nomi, chapter 4: put words on the canvas, draw a game's start screen, and see what happens when a function gets the wrong kind of value."
---

In this chapter you put words on the canvas and draw a start screen. It is
the first screen of Tusk, the game this book builds. You meet its narwhal
in chapter 7. You also meet a mistake the computer catches for you: giving
a function the wrong kind of value.

## Words on the canvas

`picture.text` makes a picture out of words. In the program below, change
`Hello` to your name and press **Run**. Keep the two `"` marks around it.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    picture.text("Hello")
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Text{words: "Hello", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

The words sit between two double quotes, `"`. The quotes tell the computer
where the text starts and where it ends. Text written this way is called a
**string**.

A string is a value, as the number 60 is. Change it and the program's
result changes. It can hold letters, spaces, digits, and small pictures
such as 🐚.

The words are a picture like any other, so the steps you know work on
them:

- `picture.fill(.Red)` colors them.
- `picture.scale(200%)` makes them twice as big.
- `picture.move(0, 100)` moves them up.

## Change it

The program below draws the start screen from a list of two pictures: the
dark sea, which fills the canvas, and the game's name. The words come last,
so they are drawn on top of the sea. Make these changes in it.

1. Change `Tusk 🌊` to a name of your own for the game and press **Run**.
2. Black words are hard to see on the dark sea. Color them cream.
   Click at the end of the line `picture.text(...)`, press Enter, type this
   line, and press **Run**:

   ```nomi
   |> picture.fill(.Rgb((240, 225, 190)))
   ```

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.text("Tusk 🌊")
        |> picture.move(0, 40),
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
Move{x: 0.0, y: 40.0}
Text{words: "Tusk 🌊", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

## Kinds of value

A number and a string are different kinds of value, and a function takes
only the kind it was written for. `picture.circle` needs a number.

In the program below, put double quotes around the `60`, so that it reads
`"60"`, and press **Run**. Read the message that appears under the
program. Then take the quotes away and press **Run** again.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(60)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

### What the message says

With the quotes, the program does not run, and the page shows this:

```console
main.nomi:7:20: argument 1: expected Float, got String
```

It means that on line 7, `circle` was given a String where it needs a
Float.

- `Float` is one of Nomi's words for a number. The next section says
  which numbers.
- `String` is its word for text.

### Types

The kind of a value is called its **type**. Float is a type of number and
String is the type of text, so `60` and `"60"` are different to Nomi,
though they look alike. The computer checks that each function gets the
type it needs before it runs anything.

To find out which type a function needs, hold the pointer over its name.
Over `circle` the box shows `radius: Float`, and over `text` it shows
`words: String`.

You have now used four types: Float for numbers, String for text, a color
such as `.Red`, and the pictures themselves.

## Two types of number

Nomi has two types of number that this book uses:

- A `Float` is written with a decimal point: `2.5`, `60.0`. Floats
  measure: sizes, places, angles.
- An `Int` is a whole number, written with no decimal point: `3`, `60`.
  Ints count: how many, which one.

`60.0` and `60` are different types, as `60` and `"60"` are. The message
said `circle` needs a Float, yet the `60` in `picture.circle(60)` has no
decimal point. The full way to write the circle is
`picture.circle(60.0)`.

Writing `.0` after every size would be tiresome, so Nomi gives you a
shorthand. A whole number written straight into a function that needs a
Float is read as a Float: Nomi reads `picture.circle(60)` as
`picture.circle(60.0)`. Every number you have written in this book so far
has used the shorthand.

The program below draws one circle each way. Press **Run**.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.circle(60)
        |> picture.move(-80, 0),

        picture.circle(60.0)
        |> picture.move(80, 0),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -80.0, y: 0.0}
Circle{radius: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 80.0, y: 0.0}
Circle{radius: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

The two circles are the same size. Now make these changes, and press
**Run** after each.

1. Change `60.0` to `60.5`. The right circle is a little bigger. No whole
   number says that size, so this one needs the decimal point.
2. Change `-80` to `-80.0`. Nothing moves: a place is a Float too, and
   `-80` was the shorthand.

As you'll see in the
[next chapter](/book/names/#a-name-keeps-its-type), Nomi decides a
number's type at the place it is written.

## Predict it

Read this program and decide what it will draw. Then press **Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    picture.text("picture.circle(60)")
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Text{words: "picture.circle(60)", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

It draws the words `picture.circle(60)`, not a circle. Everything between
two quotes is text. The computer shows it and never follows it as part of
the program.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### A second line

This screen says `Tusk`. Add a second line of words under the first, to
say who made the game: the text `by Ada`, filled with `.Yellow` and moved
to 0, 20. Once your picture matches, change `Ada` to your own name.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.text("Tusk")
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 60),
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
Move{x: 0.0, y: 60.0}
Text{words: "Tusk", fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

```nomi-hint
The second line is one more picture at the end of the list, after the last comma.
```

```nomi-hint
It takes three lines: picture.text("by Ada"), then a pipe and picture.fill(.Yellow), then a pipe and picture.move(0, 20) with a comma after it.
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

        picture.text("Tusk")
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 60),

        picture.text("by Ada")
        |> picture.fill(.Yellow)
        |> picture.move(0, 20),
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
Move{x: 0.0, y: 60.0}
Text{words: "Tusk", fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 20.0}
Text{words: "by Ada", fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
-->

### Bigger words

Under the words, this screen has a sand dollar: a cream circle with five
small tan dots in a ring. The game's name is too small for a title. Make
it bigger, which is a scale of 350%. The words grow where they are, as
the circle did in [chapter 2](/book/color-and-place/#predict-it), so they
stay in their place, above the sand dollar.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.text("Tusk")
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 40),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, -60),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(0, -50),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(9, -57),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(6, -68),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-6, -68),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-9, -57),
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
Move{x: 0.0, y: 40.0}
Text{words: "Tusk", fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 9.0, y: -57.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 6.0, y: -68.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -6.0, y: -68.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -9.0, y: -57.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
-->

```nomi-hint
Add one line after the words' picture.fill(...): a pipe, then picture.scale(350%).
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

        picture.text("Tusk")
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.scale(350%)
        |> picture.move(0, 40),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, -60),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(0, -50),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(9, -57),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(6, -68),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-6, -68),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-9, -57),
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
Move{x: 0.0, y: 40.0}
Save
Scale{wide: 3.5, tall: 3.5}
Text{words: "Tusk", fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 9.0, y: -57.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 6.0, y: -68.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -6.0, y: -68.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -9.0, y: -57.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
-->

## What you learned

- A **string** is text between two double quotes, such as `"Hello"`. It is
  a value, as a number is.
- `picture.text("Hello")` makes a picture of the words, which you can
  color, scale and move like any other picture.
- Every value has a **type**, its kind. `60.0` is a Float, `60` is an Int
  and `"60"` is a String.
- A whole number written straight into a function that needs a Float is
  read as a Float, so `picture.circle(60)` means `picture.circle(60.0)`.
- A function takes only the type it was written for. Given another, the
  program does not run, and the message says which type was expected and
  which it got.
- Everything between two quotes is text. The computer never follows it as
  part of the program.

Next: [Names](/book/names/), where you go back to the crab, give its
parts names, and give it legs.
