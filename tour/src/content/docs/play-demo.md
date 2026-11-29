---
title: Play demo
description: Three programs that draw with the play package, one still picture, one animation and one game.
pagefind: false
---

Each block below draws on a stage above its output. The picture is the
program's first frame until you press Run. While a block runs, its Run
button reads Stop.

A still picture:

```nomi-run
import play

fn main()
    play.group([
        play.circle(60) |> play.fill(.Yellow),
        play.text("🚀") |> play.size(300) |> play.move(0, 80),
    ])
    |> play.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 60, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Save
Move{x: 0, y: 80}
Save
Size{percent: 300}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
Restore
-->

An animation, a picture for each tick:

```nomi-run
import play

fn main()
    play.animate(fn tick -> play.text("🚀") |> play.move(tick * 2 - 200, 0))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -200, y: 0}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
-->

A game. Click the stage, then hold the left or right arrow. Press Escape to
give the keys back to the page.

```nomi-run
import play.{self, Input, Picture}

struct Ship
    x: Int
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
    play.text("🚀") |> play.move(ship.x, -100)
end

fn main()
    play.game(Ship{x: 0}, update, view)
end

test "holding the right arrow moves the ship right"
    ship = update(Ship{x: 0}, {..play.idle, right: True})
    assert ship.x == 4
end
```
<!-- expect
ok holding the right arrow moves the ship right
test result: ok. 1 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0, y: -100}
Text{words: "🚀", fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Restore
-->
