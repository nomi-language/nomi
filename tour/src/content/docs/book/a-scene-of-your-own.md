---
title: "8. Project: A scene of your own"
description: "Learn Programming with Nomi, chapter 8, the project that ends Part 1: plan a scene as a list of pieces, then build it one function at a time."
---

You now know enough to draw a picture that nobody handed you. In this
project you plan a scene and build it. There is no goal picture to match:
the scene is yours.

## Plan before you write

A program is easier to write when you know its pieces first. Before you
type anything, work through these steps on paper or in your head. The
example is a house in the country.

1. **Say what is in the scene.** A sky, a sun, the ground, a house and two
   trees.
2. **Put the pieces in order, from the back to the front.** The sky is
   behind everything, then the sun, the ground, the house, and the trees
   in front. This is the order of the list, as in chapter 3.
3. **Find what repeats.** The two trees are the same thing in two places.
   That is one function with an input for the place, as in chapter 6.
4. **Give each piece a function that hands back a picture.** `sky`, `sun`,
   `ground`, `house` and `tree`. A piece that never changes takes no
   input.
5. **Build one piece at a time.** Write one function, look at it, fix it,
   and only then start the next.

## A scene to start from

The program below is that plan written out. Press **Run**, read it from
`main` down, and then make it yours. Some things to try:

- Change the colors. A `.Black` sky and a `.White` sun make it night.
- Add a third tree, or move the two you have.
- Give `house` an input `x`, as `tree` has, and draw two houses.
- Put words in the scene with `picture.text`, as in chapter 4.
- Throw the house away and draw something else: a street, a beach, a
  rocket on its way to the moon.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [sky(), sun(), ground(), house(), tree(-140), tree(140)]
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
    |> picture.move(140, 100)
end

fn ground() -> picture.Picture
    picture.rectangle(400, 100)
    |> picture.fill(.Green)
    |> picture.move(0, -100)
end

fn house() -> picture.Picture
    roof =
        picture.rectangle(85, 85)
        |> picture.turn(45)
        |> picture.fill(.Red)
        |> picture.move(0, 40)

    wall =
        picture.rectangle(120, 90)
        |> picture.fill(.Orange)
        |> picture.move(0, -5)

    door =
        picture.rectangle(30, 50)
        |> picture.fill(.Brown)
        |> picture.move(0, -25)

    [roof, wall, door]
    |> picture.group()
end

fn tree(x: Int) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -30)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 140, y: 100}
Circle{radius: 30, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -100}
Rectangle{width: 400, height: 100, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: 40}
Save
Turn{degrees: 45}
Rectangle{width: 85, height: 85, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0, y: -5}
Rectangle{width: 120, height: 90, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0, y: -25}
Rectangle{width: 30, height: 50, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -140, y: -30}
Rectangle{width: 20, height: 60, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0, y: 55}
Circle{radius: 35, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 140, y: -30}
Rectangle{width: 20, height: 60, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0, y: 55}
Circle{radius: 35, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

## One piece at a time

A new piece is easiest to get right when it is the only thing on the
canvas. The program below is a cloud, drawn on the sky and nothing else,
so that you can see what each change does to it.

Change the cloud until you like it. Then copy the `cloud` function into
the scene above and add a call such as `cloud(-100, 90)` to the list in
`main`, after `sky()`.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [sky(), cloud(0, 0)]
    |> picture.group()
    |> canvas.show()
end

fn sky() -> picture.Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Blue)
end

fn cloud(x: Int, y: Int) -> picture.Picture
    [
        picture.circle(25)
        |> picture.move(-30, 0),

        picture.circle(32),

        picture.circle(25)
        |> picture.move(30, 0),
    ]
    |> picture.group()
    |> picture.fill(.White)
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400, height: 300, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 0, y: 0}
Save
Move{x: -30, y: 0}
Circle{radius: 25, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Circle{radius: 32, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Save
Move{x: 30, y: 0}
Circle{radius: 25, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Restore
-->

`picture.fill` on a group colors every shape in it that has no color of
its own, so one fill makes all three circles white.

## Two helpers on the page

The page can tell you what is there to use, so you do not have to
remember it.

- **Hold the pointer over a name** in a program, and a box says what it is
  and what it needs. Over `rectangle` it shows two inputs, `width` and
  `height`.
- **Start typing, and the page suggests.** Type a dot where a color goes,
  and a list shows every color. Type `picture.` and it shows everything
  `picture` can make. A letter or two narrows the list. Move through it
  with the arrow keys, press Enter to take the one you want, or keep
  typing to ignore it.

## When it does not run

You will get messages while you build, as every programmer does. Read the
first one: it gives the line and says what is wrong there. These are the
ones you have met.

- **A misspelled name**, such as `.Ornge`. The message suggests the right
  one. See [chapter 2](/book/color-and-place/#change-it).
- **The wrong type**, such as a string where a number goes. The message
  says which type it expected and which it got. See
  [chapter 4](/book/words/#kinds-of-value).
- **A name that is never used.** Use it, or take its lines out. See
  [chapter 5](/book/names/#change-it).

## What you learned in Part 1

- A program is text the computer follows, and changing a **value**
  changes what it does ([chapter 1](/book/a-first-picture/)).
- A **pipeline** hands a picture from one step to the next
  ([chapter 2](/book/color-and-place/)).
- A **list** holds several values, and its order matters
  ([chapter 3](/book/many-shapes/)).
- Every value has a **type**, and text is a value too
  ([chapter 4](/book/words/)).
- A **binding** gives a value a name, which you can use more than once
  ([chapter 5](/book/names/)).
- A **function** of your own takes an input and hands back a result
  ([chapter 6](/book/your-own-shapes/)).
- Big things are built from small functions that call each other
  ([chapter 7](/book/functions-that-use-functions/)).

Next: [Time is a number](/book/time-is-a-number/), the first chapter of
Part 2, where your pictures start to move.
