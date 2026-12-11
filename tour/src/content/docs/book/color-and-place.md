---
title: "2. Color and place"
description: "Learn Programming with Nomi, chapter 2: read what each part of a program does, color a circle, move it to a corner of the canvas, and make it bigger where it is."
---

In this chapter you find out what each part of
[chapter 1](/book/a-first-picture/)'s program does. Then you color the
circle yellow and move it into a corner of the canvas. The result is a
sun.

## What the program says

Here is chapter 1's program again. As you read about it, hold the pointer
over a name in the program, such as `circle`, and the page says what that
name does.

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

### Making the circle

Two lines draw the picture. The first, `picture.circle(60)`, makes a
circle.

- `picture` is a **library**: code someone else wrote, ready for you to
  use. This one makes pictures.
- `circle` is one of its **functions**, the things a library can do. The
  dot joins the two names: `picture.circle` is the `circle` function in
  `picture`.
- The parentheses hold what the function needs to know. A circle needs one
  value, its radius: how far it reaches from its center to its edge.

### Showing it

The second line, `|> canvas.show()`, puts the circle on the canvas. Until
then the circle is made but not on the screen.

- `|>` is a **pipe**. It takes what the line above made, the circle, and
  hands it to the function that comes next.
- `canvas` is a second library, and `show` is its function that puts a
  picture on the canvas. Its parentheses are empty because the pipe already
  gave it the picture.

:::note[The gray lines]
The `import` lines name the two libraries the program uses.
[Chapter 6](/book/your-own-shapes/) explains `fn` and `end`.
:::

## A sun

This program draws the sun.

```nomi-run frame
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(40)
    |> picture.fill(.Yellow)
    |> picture.move(150, 100)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 150.0, y: 100.0}
Circle{radius: 40.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
-->

### Four steps

This program has four steps, one on each line. Here is what the picture
looks like after each one:

1. `picture.circle(40)` makes a black circle in the middle of the canvas.
2. `|> picture.fill(.Yellow)` takes that circle and hands back a yellow one.
3. `|> picture.move(150, 100)` takes the yellow circle and hands back one in a
   new place.
4. `|> canvas.show()` takes the finished picture and puts it on the canvas.

Each line after the first starts with a pipe, `|>`. The pipe gives the
line the picture that the line above it made. Several pipes in a row are a
**pipeline**: the picture starts at the top and is handed down, one line
to the next, and each line changes it.

### Colors

`picture.fill` colors the inside of a picture, and the value in its
parentheses says which color. A color is written with a dot before its
name, and the name starts with a capital letter. The colors are `.Red`,
`.Orange`, `.Yellow`, `.Green`, `.Blue`, `.Purple`, `.Pink`, `.Brown`,
`.Black`, `.White` and `.Gray`.

You do not have to remember them. Type a dot where a color goes, and the
page lists every color. A letter or two narrows the list. Pick one with
the arrow keys and press Enter, or keep typing.

### Places on the canvas

`picture.move(150, 100)` moves the picture 150 to the right and 100 up. Every
shape starts in the middle of the canvas, so the sun ends up near the top
right corner.

The canvas is 400 wide and 300 tall, and its middle is the point 0, 0. The
two numbers of a point are its **coordinates**: the first, called x, counts
to the right of the middle, and the second, called y, counts up. A minus
sign counts the other way, to the left or down.

The faint lines on every picture mark these numbers. There is a line every
100 from the middle, with its number at the edge, and when you hold the
pointer over a picture, the top of the picture shows the coordinates of
that spot. The small grid button above the picture turns the lines off.

This is the canvas, with its corners, its middle and the sun's place
marked:

<svg class="book-diagram" viewBox="0 0 520 352" role="img" aria-label="The canvas: a rectangle 400 wide and 300 tall. Its middle is the point 0, 0. Its corners are -200, 150 at the top left, 200, 150 at the top right, -200, -150 at the bottom left and 200, -150 at the bottom right. The sun is at 150, 100, near the top right." fill="none" stroke="currentColor" font-family="ui-monospace, monospace" font-size="14">
  <rect x="60" y="36" width="400" height="300" stroke-width="1.5" />
  <path d="M60 186 H482 M260 336 V14" stroke-dasharray="4 5" opacity="0.5" />
  <path d="M476 181 L484 186 L476 191 M255 20 L260 12 L265 20" opacity="0.5" />
  <g fill="currentColor" stroke="none">
    <circle cx="60" cy="36" r="4" /><circle cx="460" cy="36" r="4" />
    <circle cx="60" cy="336" r="4" /><circle cx="460" cy="336" r="4" />
    <circle cx="260" cy="186" r="4" /><circle cx="410" cy="86" r="4" />
    <text x="72" y="58">x -200, y 150</text>
    <text x="448" y="58" text-anchor="end">x 200, y 150</text>
    <text x="72" y="324">x -200, y -150</text>
    <text x="448" y="324" text-anchor="end">x 200, y -150</text>
    <text x="270" y="206">x 0, y 0</text>
    <text x="448" y="110" text-anchor="end">the sun</text>
    <text x="448" y="128" text-anchor="end">x 150, y 100</text>
    <text x="272" y="22">y</text>
    <text x="492" y="191">x</text>
  </g>
</svg>

## Change it

Make these changes in the sun program.

1. Change `.Yellow` to `.Orange` and press **Run**. The sun turns orange.
2. Change `150, 100` to `-150, 100` and press **Run**. The sun moves to the
   top left corner.

The computer needs every word spelled exactly. Change `.Orange` to `.Ornge`,
leaving out the a, and press **Run**. The program does not run, and the
output shows this:

```console
main.nomi:8:21: no variant 'Ornge' on enum Color
main.nomi:8:21: help: did you mean 'Orange'?
```

It means that on line 8, 21 characters along, there is no color called
`Ornge`, and Nomi suggests `Orange`. Put the a back and press **Run**.

### Layout

Look at how the sun program is laid out. The lines inside `main` start
four spaces in, and each step is on a line of its own. Starting a line a
few spaces in is called **indentation**, and it makes a program easier to
read.

You do not have to get it right yourself. When you press **Run** and the
program works, the page lays your code out again. This is called
**formatting**. The button with four lines, at the top right of the
editor, formats the code without running it.

1. In the sun program, put some extra spaces in front of
   `|> picture.fill(.Orange)`.
2. Press the button with four lines. The line goes back to where it was.

If the code does not move when you format it, the program has a mistake
the page cannot read past, such as a missing `)`. Fix that first.

## Predict it

One more step changes the size of a picture. `picture.scale(200%)` makes
it 200 percent of its size, twice as big, and `picture.scale(50%)` makes it
half as big. A `%` after a number means percent.

A pipeline of `picture.circle(40)`, then `picture.scale(200%)`, then
`picture.move(50, 40)` grows a circle to twice its size, then moves it.
It draws a circle that reaches 80 from its center, with its center at
50, 40.

The program below has the same two steps the other way around: it moves
first, then grows. Decide where its circle will be and how big, then press
**Show me**.

```nomi-run predict frame
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(40)
    |> picture.move(50, 40)
    |> picture.scale(200%)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 50.0, y: 40.0}
Save
Scale{factor: 2.0}
Circle{radius: 40.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
-->

It is the same picture as before: a circle that reaches 80 from its
center, with its center at 50, 40. `scale` makes a picture bigger where
it is. Its center stays in place, so it does not matter whether the
circle is moved first or grown first.

Filling works the same way. A circle filled and then moved looks the
same as one moved and then filled. You can write these steps in the order
that reads best to you.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it. Press **Run**, and the page shows your picture and tells
you whether it matches the goal.

### Green grass

This program draws a strip of grass as wide as the canvas: a rectangle 400
wide and 60 tall. Make it green.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(400, 60)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
-->

```nomi-hint
Add a step between the rectangle and canvas.show(), as the sun program fills
its circle. Green is written .Green.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 60.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
-->

### Grass on the ground

The grass is green now, but it is in the middle of the canvas. Move it down
until its bottom edge lies along the bottom of the canvas.

```nomi-run lesson frame
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 60.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
-->

```nomi-hint
Add a move step after the fill. The grass goes straight down, so the first number of the move is 0, and down is a minus number.
```

```nomi-hint
To find how far: the bottom of the canvas is 150 below the middle. The grass is 60 tall, so its own middle is 30 above its bottom edge. That puts its middle 120 below the middle of the canvas.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    picture.rectangle(400, 60)
    |> picture.fill(.Green)
    |> picture.move(0, -120)
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -120.0}
Rectangle{width: 400.0, height: 60.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
-->

## What you learned

- A **library** is code someone else wrote, and a **function** is one
  thing it can do. `picture.circle` is the `circle` function in `picture`,
  and what it needs to know goes in its parentheses.
- `|>` is a **pipe**. It takes what the line above it made and hands it to
  the function that comes next.
- A **pipeline** is several pipes in a row. Each step takes the picture
  the step before it made, changes it, and hands it to the next.
- `picture.fill(.Yellow)` colors a picture. A color is a dot, then its name
  with a capital letter.
- **Coordinates** say where a point is: x to the right of the middle of the
  canvas, and y up from it. The canvas runs from -200 to 200 across, and from
  -150 to 150 up.
- **Formatting** lays a program out again, with each line's
  **indentation** put right. The page does it when a program runs, and
  the button with four lines does it at any time.
- `picture.scale(200%)` makes a picture twice as big where it is. Moving
  and then scaling draws the same picture as scaling and then moving.

Next: [Many shapes](/book/many-shapes/), where you build a house from
several shapes.
