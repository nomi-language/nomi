---
title: "4. Words"
description: "Learn Programming with Nomi, chapter 4: put words on the canvas, build a sign, and see what happens when a function gets the wrong kind of value."
---

In this chapter you put words on the canvas and build a sign. You also
meet a mistake the computer catches for you: giving a function the wrong
kind of value.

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
such as 🚀.

The words are a picture like any other, so the steps you know work on
them:

- `picture.fill(.Red)` colors them.
- `picture.scale(200%)` makes them twice as big.
- `picture.move(0, 100)` moves them up.

## Change it

The program below draws a sign from a list of three pictures: a post, a
board, and the words. The words come last, so they are drawn on top of the
board. Make these changes in it.

1. Change `Rocket rides 🚀` to words of your own and press **Run**.
2. Color the words. Click at the end of the line `picture.text(...)`, press
   Enter, type this line, and press **Run**:

   ```nomi
   |> picture.fill(.Red)
   ```

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(20, 140)
        |> picture.fill(.Brown)
        |> picture.move(0, -80),

        picture.rectangle(240, 100)
        |> picture.fill(.Yellow)
        |> picture.move(0, 40),

        picture.text("Rocket rides 🚀")
        |> picture.move(0, 40),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -80.0}
Rectangle{width: 20.0, height: 140.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Rectangle{width: 240.0, height: 100.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Text{words: "Rocket rides 🚀", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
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

This sign says `Rocket rides`. Add a second line of words under the
first: the text `Half price`, filled with `.Red` and moved to 0, 20.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(20, 140)
        |> picture.fill(.Brown)
        |> picture.move(0, -80),

        picture.rectangle(240, 100)
        |> picture.fill(.Yellow)
        |> picture.move(0, 40),

        picture.text("Rocket rides")
        |> picture.move(0, 60),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -80.0}
Rectangle{width: 20.0, height: 140.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Rectangle{width: 240.0, height: 100.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 60.0}
Text{words: "Rocket rides", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

```nomi-hint
The second line is one more picture at the end of the list, after the last comma.
```

```nomi-hint
It takes three lines: picture.text("Half price"), then a pipe and picture.fill(.Red), then a pipe and picture.move(0, 20) with a comma after it.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(20, 140)
        |> picture.fill(.Brown)
        |> picture.move(0, -80),

        picture.rectangle(240, 100)
        |> picture.fill(.Yellow)
        |> picture.move(0, 40),

        picture.text("Rocket rides")
        |> picture.move(0, 60),

        picture.text("Half price")
        |> picture.fill(.Red)
        |> picture.move(0, 20),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -80.0}
Rectangle{width: 20.0, height: 140.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Rectangle{width: 240.0, height: 100.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 60.0}
Text{words: "Rocket rides", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 20.0}
Text{words: "Half price", fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
-->

### A bigger rocket

The rocket on this sign is too small to see from the road. Make it three
times as big, which is a scale of 300%. The rocket grows where it is, as
the circle did in [chapter 2](/book/color-and-place/#predict-it), so it
stays in its place on the sign.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(20, 140)
        |> picture.fill(.Brown)
        |> picture.move(0, -80),

        picture.rectangle(240, 100)
        |> picture.fill(.Yellow)
        |> picture.move(0, 40),

        picture.text("🚀")
        |> picture.move(0, 40),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -80.0}
Rectangle{width: 20.0, height: 140.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Rectangle{width: 240.0, height: 100.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Text{words: "🚀", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

```nomi-hint
Add one line after picture.text("🚀"): a pipe, then picture.scale(300%).
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(20, 140)
        |> picture.fill(.Brown)
        |> picture.move(0, -80),

        picture.rectangle(240, 100)
        |> picture.fill(.Yellow)
        |> picture.move(0, 40),

        picture.text("🚀")
        |> picture.scale(300%)
        |> picture.move(0, 40),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -80.0}
Rectangle{width: 20.0, height: 140.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Rectangle{width: 240.0, height: 100.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Save
Scale{factor: 3.0}
Text{words: "🚀", fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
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

Next: [Names](/book/names/), where you give a value a name and use it
twice.
