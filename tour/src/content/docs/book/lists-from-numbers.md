---
title: "22. Lists from numbers"
description: "Learn Programming with Nomi, chapter 22: make fifteen rocks from the numbers 1 to 15 with a range and Iter.map, and use the same Iter functions on a range, on text and on a set."
---

In [chapter 21](/book/boiling-it-down/) the game had five rocks, and you
typed every one. In this chapter a function makes a rock from a number,
and the numbers come from a range, so the game can have fifteen rocks that
nobody typed.

Start with the program below. It is the game you finished in
[chapter 21](/book/boiling-it-down/). Press **Play**, click the picture,
and fly the ship with the arrow keys. After five crashes the game is
over. In this chapter you change this program, step by step, until fifteen
rocks fall, one after another. The changes are in both files,
`main.nomi` and `space.nomi`.

```nomi-run build
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end

fn main()
    all_rocks = [
        Rock{x: -150, y: 140},
        Rock{x: -75, y: 90},
        Rock{x: 0, y: 120},
        Rock{x: 75, y: 70},
        Rock{x: 150, y: 100},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
        draw_over(game.rocks),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            {..rock, y: 160}
        else
            {..rock, y: rock.y - 2}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        {..rock, x: rock.x + (ship.x - rock.x) * 1%}
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -150.0, y: 140.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -75.0, y: 90.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 0.0, y: 120.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 75.0, y: 70.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 150.0, y: 100.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: 0 of 5", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -142.19101120164845, y: 80.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -86.71348319752742, y: 30.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -31.235955193406348, y: 60.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 24.241572810714686, y: 10.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 79.7191008148357, y: 40.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: 0 of 5", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

## Rocks from numbers

### One rock from one number

The five rocks in `main` are five lines, each with two numbers someone
chose. `Rock.at` makes a rock from one number instead: 1 for the first
rock, 2 for the second, and so on. It makes a `Rock`, so it goes in
`impl Rock`, and its name there is `at`. In `space.nomi`, add it inside
`impl Rock`, below `draw`:

```nomi
fn at(n: Int) -> Rock
    spot = Int.to_float(n)

    Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
end
```

- `n` is a whole number, an `Int`, and a rock's `x` and `y` are `Float`s.
  `Int.to_float` turns one into the other, as it did for `tick` in
  [chapter 8](/book/time-is-a-number/).
- `x` is worked out the way `next_star` places the star in
  [chapter 16](/book/a-small-game/). `spot * 130` is 130, 260, 390 and so
  on. `Float.remainder` keeps it between 0 and 300, and taking away 150
  puts it between -150 and 150, the width of the sky. A step of 130 is
  almost half of 300, so each rock lands on the other side of the sky
  from the one before.
- `y` is `spot * 60`. Rocks 1 and 2 start at 60 and 120, in the sky. Rock
  3 starts at 180, above the top of the picture, and each rock after it
  starts 60 higher than the one before.

`main` calls it once for each rock. Change `main` to this:

```nomi
fn main()
    all_rocks = [Rock.at(1), Rock.at(2), Rock.at(3), Rock.at(4), Rock.at(5)]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end

fn main()
    all_rocks = [Rock.at(1), Rock.at(2), Rock.at(3), Rock.at(4), Rock.at(5)]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
        draw_over(game.rocks),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            {..rock, y: 160}
        else
            {..rock, y: rock.y - 2}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        {..rock, x: rock.x + (ship.x - rock.x) * 1%}
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

Press **Play** and leave the keys alone. Two rocks are in the sky. The
others start above the picture and come down after them, one every 30
ticks, because a rock falls 2 each tick and they start 60 apart. The game
is over after the fifth.

### A range

`main` still has one call for each rock, and the numbers in them count
up: 1, 2, 3, 4, 5. A **range** is a way to write "every whole number from
here to there". `1..=5` is the numbers 1, 2, 3, 4 and 5.

`Iter.map` takes a range where it took a list in
[chapter 18](/book/a-list-of-rocks/). It calls `Rock.at` with each number
of the range and hands on the rocks, and `Iter.to_list()` collects them
into a list. Change the first lines of `main`, so that it reads:

```nomi
fn main()
    all_rocks =
        1..=5
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end

fn main()
    all_rocks =
        1..=5
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
        draw_over(game.rocks),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            {..rock, y: 160}
        else
            {..rock, y: rock.y - 2}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        {..rock, x: rock.x + (ship.x - rock.x) * 1%}
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

Press **Play**. The game is the same as before: the same five rocks, in
the same places. `Rock.at(1)` is still the first rock, but now
`Iter.map` makes the call.

### Fifteen

Now a bigger game takes one change. In `main`, change `1..=5` to
`1..=15`:

```nomi
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
        draw_over(game.rocks),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            {..rock, y: 160}
        else
            {..rock, y: rock.y - 2}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        {..rock, x: rock.x + (ship.x - rock.x) * 1%}
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

Press **Play** and leave the keys alone. The crashes read "0 of 15",
because `total_rocks` is counted from the list, and the rocks keep
coming.

Nobody typed fifteen rocks. `Rock.at` says where rock `n` starts, and the
range says which numbers to use.

### Rocks in a line

Watch where the rocks come down. `Rock.at` gives each one its own `x`,
and still they all fall in one line, straight onto the ship. Click the
picture and fly to the side, and the line follows.

`drifted` is why. Since [chapter 19](/book/a-function-with-no-name/) it
moves every rock a little toward the ship each tick. That was right for
five rocks in the sky. Now most rocks wait above the picture for many
ticks, and they drift the whole time, so each one is over the ship before
you see it.

A rock above the picture should stay where `Rock.at` put it. The top of
the sky is at 150. In the picture it can drift half as far each tick,
0.5% of the way, since fifteen rocks are harder to get away from than
five. In `space.nomi`, change `drifted` to this:

```nomi
fn drifted(rock: Rock, ship: Ship) -> Rock
    if rock.y > 150 then
        rock
    else
        {..rock, x: rock.x + (ship.x - rock.x) * 0.5%}
    end
end
```

`fallen` has a part in it too. A rock you get away from falls out of the
bottom of the picture, and `fallen` puts it straight back at the top,
with the `x` it had. That was right for five rocks. With fifteen, they
would soon all be in the sky at once. Send the rock to the back of the
line instead: far above the picture, at 740, with a new `x` worked out
from its old one the way `next_star` does it. The rocks also fall 1 each
tick now, where they fell 2. Change `fallen` to this:

```nomi
fn fallen(rock: Rock) -> Rock
    if rock.y < -160 then
        Rock{x: Float.remainder(rock.x + 280, 300) - 150, y: 740}
    else
        {..rock, y: rock.y - 1}
    end
end
```

The first branch makes a whole new `Rock`, because both of its fields
change.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
        draw_over(game.rocks),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            Rock{x: Float.remainder(rock.x + 280, 300) - 150, y: 740}
        else
            {..rock, y: rock.y - 1}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        if rock.y > 150 then
            rock
        else
            {..rock, x: rock.x + (ship.x - rock.x) * 0.5%}
        end
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

Press **Play**, click the picture, and fly. The rocks come down across
the whole sky, about five in the picture at a time, one a second, at
half the speed. Each one starts to drift toward the ship only when it is
in the picture. A rock you get away from comes round again about fifteen
seconds later.

### Five crashes

The game ends when no rocks are left, and that now takes fifteen crashes.
Give it a rule of its own instead: the game is over after five crashes,
however many rocks there are.

`lives` is a new field of `Game`, the number of crashes that ends the
game. Change `Game` to this:

```nomi
struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
end
```

`main` sets it to 5. Change `main` to this:

```nomi
fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
    }

    canvas.run(start, step, scene)
end
```

`over?` asks whether the crashes have reached `lives`. Add it after
`crashes`:

```nomi
fn over?(game: Game) -> Bool
    crashes(game) >= game.lives
end
```

`step` and `draw_over` asked `Iter.empty?` whether the game was over. Now
both ask `over?`. Change `step` to this:

```nomi
fn step(game: Game, input: Input) -> Game
    if over?(game) then game else played(game, input)
end
```

`draw_over` takes the game where it took the rocks. Change it to this:

```nomi
fn draw_over(game: Game) -> Picture
    if over?(game) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end
```

`scene` hands `draw_over` the game, and hands `draw_crashes` the lives
where it handed it the total. Change `scene` to this:

```nomi
fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.lives),
        draw_over(game),
    ]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if over?(game) then game else played(game, input)
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn over?(game: Game) -> Bool
    crashes(game) >= game.lives
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.lives),
        draw_over(game),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(game: Game) -> Picture
    if over?(game) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            Rock{x: Float.remainder(rock.x + 280, 300) - 150, y: 740}
        else
            {..rock, y: rock.y - 1}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        if rock.y > 150 then
            rock
        else
            {..rock, x: rock.x + (ship.x - rock.x) * 0.5%}
        end
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

Press **Play** and leave the keys alone. The crashes read "0 of 5", and
about eight seconds in, after the fifth crash, "Game over" shows, with
rocks still on their way.

Drag the slider back to tick 0, press **Play**, and click the picture.
Catch as many stars as you can before five rocks reach the ship.

## Change it

Make these changes to your program, and press **Play** after each. Leave
the keys alone, so the rocks can reach the ship.

1. In `Rock.at`, change 60 to 15. The rocks start four times as close
   together, and the game is over in three seconds. Put 60 back.
2. In `main`, change `1..=15` to `10..=15`. The range starts at 10, so
   the lowest rock starts at 600, far above the picture. The sky is empty
   for about seven seconds before it arrives. Put 1 back.
3. Change `1..=15` to `1..=2`. Two rocks can make two crashes at most, so
   the crashes never reach 5 and the game never ends. Put 15 back.
4. In `main`, change `lives` to 1. The first crash ends the game. Put 5
   back.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    if over?(game) then game else played(game, input)
end

fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not Rock.hit?(rock, ship))
    |> Iter.map(Rock.fallen)
    |> Iter.map(fn rock -> Rock.drifted(rock, ship))
    |> Iter.to_list()
end

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if key_down?(input, .ArrowRight) then ship.speed else 0
    left = if key_down?(input, .ArrowLeft) then ship.speed else 0
    up = if key_down?(input, .ArrowUp) then ship.speed else 0
    down = if key_down?(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn key_down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

fn has_caught?(game: Game) -> Bool
    near_x? = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    near_y? = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    near_x? and near_y?
end

fn scored(game: Game) -> Game
    {..game, star: next_star(game.star), score: game.score + 1}
end

fn next_star(star: Star) -> Star
    Star{x: Float.remainder(star.x + 280, 300) - 150, y: Float.remainder(star.y + 190, 200) - 100}
end

fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end

fn over?(game: Game) -> Bool
    crashes(game) >= game.lives
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.lives),
        draw_over(game),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end

fn draw_over(game: Game) -> Picture
    if over?(game) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float
end

impl Ship
    fn draw(ship: Ship) -> Picture
        dome =
            picture.circle(20)
            |> picture.fill(.White)
            |> picture.move(0, 10)

        body =
            picture.rectangle(90, 20)
            |> picture.fill(.Gray)

        [dome, body]
        |> picture.group()
        |> picture.move(ship.x, ship.y)
    end
end

struct Star
    x: Float
    y: Float
end

impl Star
    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float
end

impl Rock
    fn draw(rock: Rock) -> Picture
        picture.circle(14)
        |> picture.fill(.Brown)
        |> picture.move(rock.x, rock.y)
    end

    fn at(n: Int) -> Rock
        spot = Int.to_float(n)

        Rock{x: Float.remainder(spot * 130, 300) - 150, y: spot * 60}
    end

    fn hit?(rock: Rock, ship: Ship) -> Bool
        near_x? = rock.x > ship.x - 50 and rock.x < ship.x + 50
        near_y? = rock.y > ship.y - 30 and rock.y < ship.y + 30

        near_x? and near_y?
    end

    fn fallen(rock: Rock) -> Rock
        if rock.y < -160 then
            Rock{x: Float.remainder(rock.x + 280, 300) - 150, y: 740}
        else
            {..rock, y: rock.y - 1}
        end
    end

    fn drifted(rock: Rock, ship: Ship) -> Rock
        if rock.y > 150 then
            rock
        else
            {..rock, x: rock.x + (ship.x - rock.x) * 0.5%}
        end
    end
end

fn sky() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Black)
end
```

## Not only lists

A range is not a list, and `Iter.map` took it all the same. The `Iter`
functions take anything that holds items one after another. The program
below hands them a range, a text and a set. A set is what `input.keys`
is in [chapter 16](/book/a-small-game/): a group of values with no order,
where no value is there twice.

```nomi-run
fn main()
    held = Set["left", "up"]

    dbg Iter.count(1..=15)
    dbg Iter.count("rocks")
    dbg Iter.count(held)
    dbg Iter.to_list("abc")
    dbg Iter.to_set([1, 2, 2])
end
```
<!-- expect
dbg line 4: Iter.count(1..=15) = 15
dbg line 5: Iter.count("rocks") = 5
dbg line 6: Iter.count(held) = 2
dbg line 7: Iter.to_list("abc") = ["a", "b", "c"]
dbg line 8: Iter.to_set([1, 2, 2]) = Set[1, 2]
-->

- `Iter.count(1..=15)` is 15. Both ends of the range are in it.
- The items of a text are its letters, so `Iter.count("rocks")` is 5.
- `held` is a set of two texts, so its count is 2.
- `Iter.to_list("abc")` collects the letters of a text into a list.
- `Iter.to_set` collects into a set, where `Iter.to_list` collects into a
  list. The list has 2 twice, and the set holds it once.

That is why a pipeline ends in `Iter.to_list()`. `Iter.map` and
`Iter.filter` take a list, a range, a text or a set, and hand on items one
at a time without collecting them. The last stage says what to collect
them into. In this book that is a list.

Nomi has two more kinds of collection, which this book only names. A
`Vector` is like a list, and is quicker at reaching an item in the
middle. A `Map` looks one value up by another, the way a phone book finds
a number by a name. Both are in the Language Tour's
[Collections](/collections/) page, and the `Iter` functions take both.

## Predict it

This program draws nothing. `tens` maps a range, as `main` does in the
game. Decide what the five lines print, then press **Show me**.

```nomi-run predict
fn main()
    dbg Iter.to_list(3..=6)
    dbg Iter.count(3..=6)
    dbg Iter.sum(3..=6)
    dbg tens(3)
    dbg tens(0)
end

fn tens(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n * 10)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 2: Iter.to_list(3..=6) = [3, 4, 5, 6]
dbg line 3: Iter.count(3..=6) = 4
dbg line 4: Iter.sum(3..=6) = 18
dbg line 5: tens(3) = [10, 20, 30]
dbg line 6: tens(0) = []
-->

`3..=6` is four numbers, 3, 4, 5 and 6, so its count is 4, and they add up
to 18. `tens(3)` maps `1..=3` and hands back `[10, 20, 30]`. `tens(0)`
maps `1..=0`. No whole number is at least 1 and at most 0, so that range
holds nothing, and the list is empty.

## Your turn

### Squares

`squares` should hand back the first `count` square numbers: each number
from 1 to `count`, multiplied by itself. It adds each number to itself.
Fix it until all three tests pass.

```nomi-run lesson
fn squares(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n + n)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three squares"
    assert squares(3) == [1, 4, 9]
end

test "one square"
    assert squares(1) == [1]
end

test "no squares"
    assert squares(0) == []
end
```

```nomi-hint
The lambda works out one item from one number. n + n is 2 for 1, and the test wants 1.
```

```nomi-hint
A number multiplied by itself is n * n.
```

```nomi-solution
fn squares(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n * n)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three squares"
    assert squares(3) == [1, 4, 9]
end

test "one square"
    assert squares(1) == [1]
end

test "no squares"
    assert squares(0) == []
end
```

### Up to any number

`sum_to` should add the whole numbers from 1 up to `last`. Every answer
it gives is 1 too small. Fix it until all three tests pass.

```nomi-run lesson
fn sum_to(last: Int) -> Int
    Iter.sum(2..=last)
end

// The checks below run when you press Check. You don't need to change them.
test "up to ten"
    assert sum_to(10) == 55
end

test "up to four"
    assert sum_to(4) == 10
end

test "up to one"
    assert sum_to(1) == 1
end
```

```nomi-hint
Which numbers are in the range 2..=last? Write them out for last = 4.
```

```nomi-hint
The range leaves out 1. Start it there: Iter.sum(1..=last).
```

```nomi-solution
fn sum_to(last: Int) -> Int
    Iter.sum(1..=last)
end

// The checks below run when you press Check. You don't need to change them.
test "up to ten"
    assert sum_to(10) == 55
end

test "up to four"
    assert sum_to(4) == 10
end

test "up to one"
    assert sum_to(1) == 1
end
```

### Seven trees

`tree_at` makes a tree from a number, as `Rock.at` makes a rock. This
program draws three trees, with one call for each. In the goal there are
seven, from the left edge to the right. Make the seven from a range.

```nomi-run lesson
import
    std::canvas
    std::picture
end

fn main()
    [tree_at(1), tree_at(2), tree_at(3)]
    |> picture.group()
    |> canvas.show()
end

fn tree_at(n: Int) -> picture.Picture
    tree(Int.to_float(n) * 50 - 200)
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(10, 40)
        |> picture.fill(.Brown)

    crown =
        picture.circle(20)
        |> picture.fill(.Green)
        |> picture.move(0, 35)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -20)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -150.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -100.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -50.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

```nomi-hint
A range of the numbers 1 to 7 is 1..=7. What does the game's main do with its range?
```

```nomi-hint
Start the pipeline with 1..=7, then Iter.map(tree_at), then Iter.to_list(), in place of the list of three calls.
```

```nomi-solution
import
    std::canvas
    std::picture
end

fn main()
    1..=7
    |> Iter.map(tree_at)
    |> Iter.to_list()
    |> picture.group()
    |> canvas.show()
end

fn tree_at(n: Int) -> picture.Picture
    tree(Int.to_float(n) * 50 - 200)
end

fn tree(x: Float) -> picture.Picture
    trunk =
        picture.rectangle(10, 40)
        |> picture.fill(.Brown)

    crown =
        picture.circle(20)
        |> picture.fill(.Green)
        |> picture.move(0, 35)

    [trunk, crown]
    |> picture.group()
    |> picture.move(x, -20)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -150.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -100.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -50.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 50.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 100.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 150.0, y: -20.0}
Rectangle{width: 10.0, height: 40.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 35.0}
Circle{radius: 20.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

## What you learned

- A range is every whole number from one number to another: `1..=15` is
  the numbers 1 to 15, with both ends in it.
- `Iter.map` over a range calls a function with each number. With a
  function that makes one thing from one number, a range makes as many
  as you ask for.
- A range that ends before it starts, such as `1..=0`, holds nothing.
- The `Iter` functions take a list, a range, a text and a set. The items
  of a text are its letters.
- `Iter.map` and `Iter.filter` hand on items without collecting them.
  `Iter.to_list()` collects them into a list, and `Iter.to_set()` into a
  set.
- A game's rule can be a field: `lives` says how many crashes end the
  game, and `over?` asks whether they have been reached.

Next: [One of several kinds](/book/one-of-several-kinds/), where the stars
come in kinds, each with its own color and points.
