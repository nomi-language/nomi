---
title: "4. Words"
description: "Learn Programming with Nomi, chapter 4: put words on the canvas, size them and make them bold, draw a game's start screen, and see what happens when a function gets the wrong kind of value."
---

In this chapter you put words on the canvas and draw a start screen. It is
the first screen of Tusk, the game this book builds, and it goes into the
game in [chapter 28](/book/wave-after-wave/). You meet its narwhal in
chapter 7. Along the way the computer catches a mistake for you: giving a
function the wrong kind of value.

## Words on the canvas

`picture.text` makes a picture out of words. The program below draws the
dark sea and one word on it. Change `Hello` to your name and press
**Run**. Keep the two `"` marks around it.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.text("Hello")
        |> picture.fill(.Rgb((240, 225, 190))),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Text{words: "Hello", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
-->

The words sit between two double quotes, `"`. The quotes tell the computer
where the text starts and where it ends. Text written this way is called a
**string**.

A string is a value, as the number 60 is. Change it and the program's
result changes. It can hold letters, spaces, digits, and small pictures
such as 🐚.

The words are a picture like any other, so the steps you know work on
them. Here `picture.fill` colors them cream, and `picture.move` moves
them, as you'll see next.

## The start screen

The program below starts the game's first screen: the sea, a strip of
sand, two bubbles and the game's name. The name is small and black, which
is hard to read on the dark sea. Make these changes in it, and press
**Run** after each.

1. Color the name cream. Click at the end of the line
   `picture.text("Tusk")`, press Enter, and type this line:

   ```nomi
   |> picture.fill(.Rgb((240, 225, 190)))
   ```

2. A title should be big. Change the line `picture.text("Tusk")` to this:

   ```nomi
   picture.text("Tusk", size: 84)
   ```

3. Make it heavy too:

   ```nomi
   picture.text("Tusk", size: 84, weight: .Bold)
   ```

4. Change `Tusk` to a name of your own for the game.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, 70),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, 30),

        picture.text("Tusk")
        |> picture.move(0, 50),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -130.0, y: 70.0}
Circle{radius: 10.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 150.0, y: 30.0}
Circle{radius: 6.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

`size: 84` is an input given by its name. `picture.text` has several of
these, and each has a value it uses when you leave it out. The size is 24
until you say otherwise, which is why `picture.text("Tusk")` was small.

- `size:` is how tall the letters are.
- `weight: .Bold` makes them heavy.
- `anchor: .Left` pins the left edge of the words to their place, where
  the middle is pinned until you say otherwise. A label in a corner wants
  this, so that it starts at the same spot however long its words are.

## Kinds of value

The screen now has a title and, under it, the start of a sand dollar: a
cream circle. The title is made from a string, `"Tusk"`. The circle is
made from a number, `18`. A number and a string are different kinds of
value, and a function takes only the kind it was written for.
`picture.circle` needs a number.

In the program below, put double quotes around the `18`, so that it reads
`"18"`, and press **Run**. Read the message that appears under the
program. Then take the quotes away and press **Run** again.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, -50),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

### What the message says

With the quotes, the program does not run, and the page shows this:

```console
main.nomi:19:24: argument 1: expected Float, got String
```

It means that on line 19, `circle` was given a String where it needs a
Float.

- `Float` is one of Nomi's words for a number. The next section says
  which numbers.
- `String` is its word for text.

### Types

The kind of a value is called its **type**. Float is a type of number and
String is the type of text, so `18` and `"18"` are different to Nomi,
though they look alike. The computer checks that each function gets the
type it needs before it runs anything.

To find out which type a function needs, hold the pointer over its name.
Over `circle` the box shows `radius: Float`, and over `text` it shows
`words: String`.

You have now used four types: Float for numbers, String for text, a color
such as `.White`, and the pictures themselves.

## Two types of number

Nomi has two types of number that this book uses:

- A `Float` is written with a decimal point: `2.5`, `18.0`. Floats
  measure: sizes, places, angles.
- An `Int` is a whole number, written with no decimal point: `3`, `18`.
  Ints count: how many, which one.

`18.0` and `18` are different types, as `18` and `"18"` are. The message
said `circle` needs a Float, yet the `18` in `picture.circle(18)` has no
decimal point. The full way to write the circle is
`picture.circle(18.0)`.

Writing `.0` after every size would be tiresome, so Nomi gives you a
shorthand. A whole number written straight into a function that needs a
Float is read as a Float: Nomi reads `picture.circle(18)` as
`picture.circle(18.0)`. Every number you have written in this book so far
has used the shorthand.

The program below puts two sand dollars on the sea, one written each way.
Press **Run**.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(-80, -50),

        picture.circle(18.0)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(80, -50),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -80.0, y: -50.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 80.0, y: -50.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

The two are the same size. Now make these changes, and press **Run**
after each.

1. Change `18.0` to `24.5`. The right sand dollar is bigger. No whole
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
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.text("picture.circle(60)")
        |> picture.fill(.Rgb((240, 225, 190))),
    ]
    |> picture.group()
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Text{words: "picture.circle(60)", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
-->

It draws the words `picture.circle(60)`, not a circle. Everything between
two quotes is text. The computer shows it and never follows it as part of
the program.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### A second line

Add a second line of words under the title, to say who made the game: the
text `by Ada`, filled with `.White` and moved to 0, 5. Once your picture
matches, change `Ada` to your own name.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, 70),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, 30),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -130.0, y: 70.0}
Circle{radius: 10.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 150.0, y: 30.0}
Circle{radius: 6.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

```nomi-hint
A second line is one more picture in the list: `picture.text("by Ada")`,
then a fill, then a move. Put it after the title, with a comma at its end.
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

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, 70),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, 30),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        picture.text("by Ada")
        |> picture.fill(.White)
        |> picture.move(0, 5),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -130.0, y: 70.0}
Circle{radius: 10.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 150.0, y: 30.0}
Circle{radius: 6.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 5.0}
Text{words: "by Ada", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
-->

### Which wave

In the game, the top left corner says which wave of enemies you are on.
The sand dollar has its five dots now. Add the text `Wave 1` to this
screen: at a size of 30, anchored at its left edge, filled with `.White`
and moved to -185, 125.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    [
        picture.rectangle(400, 300)
        |> picture.fill(.Rgb((18, 48, 78))),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, -50),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(0, -40),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(9, -47),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(6, -58),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-6, -58),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-9, -47),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -40.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 9.0, y: -47.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 6.0, y: -58.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -6.0, y: -58.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -9.0, y: -47.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
-->

```nomi-hint
The title is the pattern to copy: a text with named inputs, then a fill,
then a move. The inputs here are `size: 30` and `anchor: .Left`.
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

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        picture.circle(18)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, -50),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(0, -40),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(9, -47),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(6, -58),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-6, -58),

        picture.circle(3)
        |> picture.fill(.Rgb((200, 180, 140)))
        |> picture.move(-9, -47),

        picture.text("Wave 1", size: 30, anchor: .Left)
        |> picture.fill(.White)
        |> picture.move(-185, 125),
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
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -50.0}
Circle{radius: 18.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -40.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 9.0, y: -47.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: 6.0, y: -58.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -6.0, y: -58.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -9.0, y: -47.0}
Circle{radius: 3.0, fill: Some(Paint{red: 200, green: 180, blue: 140}), outline: None}
Restore
Save
Move{x: -185.0, y: 125.0}
Text{words: "Wave 1", size: 30.0, face: Sans, weight: Regular, italic?: False, anchor: Left, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
-->

## What you learned

- A **string** is text between two double quotes, such as `"Tusk"`. It is
  a value, as a number is.
- `picture.text("Tusk")` makes a picture of the words, which you can
  color and move like any other picture.
- An input can be given by its name: `size: 84`, `weight: .Bold`,
  `anchor: .Left`. One you leave out keeps its usual value.
- Every value has a **type**, its kind. `18.0` is a Float, `18` is an Int
  and `"18"` is a String.
- A whole number written straight into a function that needs a Float is
  read as a Float, so `picture.circle(18)` means `picture.circle(18.0)`.
- A function takes only the type it was written for. Given another, the
  program does not run, and the message says which type was expected and
  which it got.
- Everything between two quotes is text. The computer never follows it as
  part of the program.

Next: [Names](/book/names/), where you go back to the crab, give its
parts names, and give it legs.
