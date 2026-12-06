---
title: Play demo
description: Programs that draw, a still picture, an animation, a game, a preview and a build block.
pagefind: false
---

Each block below draws on a stage above its output. The picture is the
program's first frame until you press Run. While a block runs, its Run
button reads Stop.

The still picture and the animation use std::canvas alone. The game uses
the `play` package, and its `nomi.toml` tab names it with a `dir` entry,
where the page keeps its copy. In a project of your own,
`nomi add github.com/nomi-language/nomi/lib/play` adds it.

A still picture:

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    picture.group([
        picture.circle(60) |> picture.fill(.Yellow),
        picture.text("🚀") |> picture.scale(300%) |> picture.move(0, 80),
    ])
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 60.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Save
Move{x: 0.0, y: 80.0}
Save
Scale{factor: 3.0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
Restore
-->

An animation, a picture for each tick:

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(fn tick -> picture.text("🚀") |> picture.move(Int.to_float(tick) * 2 - 200, 0))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -200.0, y: 0.0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: -140.0, y: 0.0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
-->

A game. Click the stage, then hold the left or right arrow. Press Escape to
give the keys back to the page.

```nomi-run
// FILE: main.nomi
import
    std::picture.{self, Picture}
    play.{self, Input}
end

struct Ship
    x: Float
end

fn main()
    play.game(Ship{x: 0}, update, view)
end

fn update(ship: Ship, input: Input) -> Ship
    if input.left then
        {..ship, x: ship.x - 4}
    else if input.right then
        {..ship, x: ship.x + 4}
    else
        ship
    end
end

fn view(ship: Ship) -> Picture
    picture.text("🚀") |> picture.move(ship.x, -100)
end

test "holding the right arrow moves the ship right"
    ship = update(Ship{x: 0}, {..play.idle, right: True})
    assert ship.x == 4
end

// FILE: nomi.toml
[package]
name = "ship"
entry_points = ["main"]

[dependencies]
play = { dir = "tour_packages/play" }
```
<!-- expect
ok holding the right arrow moves the ship right
test result: ok. 1 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -100.0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: -100.0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
-->

A preview shows a program's picture and none of its code, as a chapter
opens with what it will build. Press Play to watch the circle grow.

```nomi-run preview
import
    std::canvas
    std::picture
end

fn main()
    canvas.animate(fn tick -> picture.circle(Int.to_float(tick) + 10) |> picture.fill(.Yellow))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 10.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
later frame:
Stage{width: 400, height: 300}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
-->

A build block is the program a chapter's steps change. Under each step an
Bring your program here button brings its editor, with its picture, to that step.

```nomi-run build
import
    std::canvas
    std::picture
end

fn main()
    picture.circle(40) |> picture.fill(.Yellow) |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 40.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
-->

Make the circle bigger: change `40` to `80`.

<!-- edit here -->

Now paint it red: change `.Yellow` to `.Red`.

<!-- edit here -->
