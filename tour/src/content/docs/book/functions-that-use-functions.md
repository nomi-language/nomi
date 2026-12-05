---
title: "7. Functions that use functions"
description: "Learn Programming with Nomi, chapter 7: build a row of trees from the tree function, and a forest from the row, each a small function that calls another."
---

In [chapter 6](/book/your-own-shapes/) you wrote a function that draws a
tree. In this chapter you write functions that call it: a row of trees,
and then a forest of rows. Each one is short, because it is built from the
one before.

## A row of trees

The program below has two functions of your own. `tree` now takes two
inputs, how far across and how far up. `row` is new, and it calls `tree`
three times.

Change `row(-60)` in `main` to `row(20)` and press **Run**.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    row(-60)
    |> canvas.show()
end

fn row(y: Float) -> picture.Picture
    [tree(-120, y), tree(0, y), tree(120, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -120.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

### Following a call

All three trees moved up together. You changed one number in `main`, and
it reached every tree. This is how:

1. The computer starts at `main`, which calls `row(20)`.
2. `row` has one input, `y`, which is now 20. It calls `tree` three times
   and hands each call its own `y`: `tree(-120, 20)`, `tree(0, 20)` and
   `tree(120, 20)`.
3. Each call of `tree` makes a trunk and a crown and hands back a picture.
4. `row` groups the three pictures and hands the group back to `main`,
   which shows it.

The functions can be in any order in the program. The computer always
starts at `main`, wherever it is. This book puts `main` first and each
function below the one that calls it, so a program reads from the top
down.

### Two inputs

A function with two inputs is written with a comma between them, as in
`tree(x: Float, y: Float)`. A call gives the values in the same order:
`tree(-120, 20)` is -120 for `x` and 20 for `y`.

## Change it

The program below adds a third function, `forest`, which calls `row`
twice. Make these changes in it.

1. In `forest`, add a third row, so that its list reads
   `[row(30), row(-40), row(-110)]`, and press **Run**.
2. In `tree`, change the crown's `35` to `25` and press **Run**. Every
   tree in every row gets a smaller crown.

`main` is now two lines long, and each function says one thing: what a
tree is, what a row is, what a forest is. A change to a tree is made in
`tree`, and nowhere else.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    forest()
    |> canvas.show()
end

fn forest() -> picture.Picture
    [row(30), row(-40)]
    |> picture.group()
end

fn row(y: Float) -> picture.Picture
    [tree(-120, y), tree(0, y), tree(120, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -120.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -120.0, y: -40.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -40.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -40.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

`forest` takes no input, so its parentheses are empty, both where it is
written and where it is called.

## Predict it

Follow the calls in this program, starting at `main`, and count the trees
it will draw. Then press **Show me**.

```nomi-run predict
import
    std::canvas
    std::picture
end

fn main()
    [row(70), row(0), row(-70)]
    |> picture.group()
    |> canvas.show()
end

fn row(y: Float) -> picture.Picture
    [tree(-150, y), tree(-50, y), tree(50, y), tree(150, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(10, 30)
        |> picture.fill(.Brown)

    crown =
        picture.circle(18)
        |> picture.fill(.Green)
        |> picture.move(0, 28)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -150.0, y: 70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -50.0, y: 70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 50.0, y: 70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 150.0, y: 70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -150.0, y: 0.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -50.0, y: 0.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 50.0, y: 0.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 150.0, y: 0.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -150.0, y: -70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -50.0, y: -70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 50.0, y: -70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 150.0, y: -70.0}
Rectangle{width: 10.0, height: 30.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 28.0}
Circle{radius: 18.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

It draws 12 trees. `main` calls `row` three times, and each `row` calls
`tree` four times: three times four is twelve.

## Your turn

Each of these programs has a goal picture. Change the program until your
picture matches it, and press **Run** to compare.

### Five trees in a row

Each row of this forest has three trees. Give each row five, by adding a
tree at -160 at the start of the list in `row` and a tree at 160 at the
end.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [row(30), row(-60)]
    |> picture.group()
    |> canvas.show()
end

fn row(y: Float) -> picture.Picture
    [tree(-80, y), tree(0, y), tree(80, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -80.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 80.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

```nomi-hint
Change only the list in row. Each new tree is a call like the ones there, with y for its second input: tree(-160, y) and tree(160, y).
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [row(30), row(-60)]
    |> picture.group()
    |> canvas.show()
end

fn row(y: Float) -> picture.Picture
    [tree(-160, y), tree(-80, y), tree(0, y), tree(80, y), tree(160, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -160.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -80.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 80.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 160.0, y: 30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -160.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 80.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 160.0, y: -60.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

### A sun over the trees

This picture has a `sun` function, but its sun is black and sits in the
middle of the canvas, just above the trees. In `sun`, fill the circle with `.Yellow`, then move
it to 140, 100.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [sun(), row(-115)]
    |> picture.group()
    |> canvas.show()
end

fn sun() -> picture.Picture
    picture.circle(25)
end

fn row(y: Float) -> picture.Picture
    [tree(-120, y), tree(0, y), tree(120, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 25.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -120.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

```nomi-hint
Add two lines under picture.circle(25) in the sun function, each starting with a pipe: one that fills, then one that moves.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    [sun(), row(-115)]
    |> picture.group()
    |> canvas.show()
end

fn sun() -> picture.Picture
    picture.circle(25)
    |> picture.fill(.Yellow)
    |> picture.move(140, 100)
end

fn row(y: Float) -> picture.Picture
    [tree(-120, y), tree(0, y), tree(120, y)]
    |> picture.group()
end

fn tree(x: Float, y: Float) -> picture.Picture
    trunk =
        picture.rectangle(20, 60)
        |> picture.fill(.Brown)

    crown =
        picture.circle(35)
        |> picture.fill(.Green)
        |> picture.move(0, 55)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 140.0, y: 100.0}
Circle{radius: 25.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -120.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -115.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

## A scene of your own

You now know enough to draw a picture that nobody handed you. The program
below is a whole scene, built the way this chapter builds: a function for
each piece, and a list in `main` that puts them in order from the back to
the front. Press **Run**, read it from `main` down, and then make it
yours. There is no goal picture to match. Some things to try:

- Change the colors. A `.Black` sky and a `.White` sun make it night.
- Add a third tree, or move the two you have.
- Give `house` an input `x`, as `tree` has, and draw two houses.
- Put words in the scene with `picture.text`, as in
  [chapter 4](/book/words/#words-on-the-canvas).
- Throw the house away and draw something else: a street, a beach, a
  rocket on its way to the moon.

Build one piece at a time: write one function, look at it, fix it, and
only then start the next.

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

fn tree(x: Float) -> picture.Picture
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
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 255}, outline: None}
Save
Move{x: 140.0, y: 100.0}
Circle{radius: 30.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 400.0, height: 100.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 40.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 85.0, height: 85.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -5.0}
Rectangle{width: 120.0, height: 90.0, fill: Paint{red: 255, green: 165, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -25.0}
Rectangle{width: 30.0, height: 50.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -140.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 140.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

## What you learned

- A function of yours can call another function of yours. `row` calls
  `tree`, and `forest` calls `row`.
- A big picture is built from small functions, each of which says one
  thing. A change is made in one of them and reaches every place that
  uses it.
- To read a program, start at `main` and follow the calls.
- A function can take two inputs, with a comma between them, or none.
- The functions of a program can be written in any order. `main` first,
  and each function below the one that calls it, reads from the top down.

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
- Big things are built from small functions that call each other (this
  chapter).

The Language Tour covers these ideas in full, for readers who have
programmed before: [Bindings & Expressions](/bindings-and-expressions/),
[Functions & Lambdas](/functions-and-lambdas/), [Pipes](/pipes/) and
[Collections](/collections/). It moves faster than this book, and you do
not need it to go on.

Next: [Time is a number](/book/time-is-a-number/), the first chapter of
Part 2, where your pictures start to move.
