---
title: "21. Boiling it down"
description: "Learn Programming with Nomi, chapter 21: boil a list down to one number, or one True or False, with Iter.count, Iter.sum, Iter.any_match? and Iter.empty?, and end the game after five crashes."
---

In [chapter 20](/book/keeping-some/) a rock that hit the ship broke, and
nothing kept count. In this chapter the game counts the crashes from the
list of rocks, and you meet functions that take a whole list and hand
back one value.

Start with the program below. It is the game you finished in
[chapter 20](/book/keeping-some/). Press **Play**, click the picture, and
fly the ship with the arrow keys. Then leave the keys alone: the rocks
break on the ship, and the game goes on with none left. In this chapter
you change this program, step by step, until the game ends after five
crashes. Every change is in `main.nomi`.

```nomi-run build
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end

struct Game
    ship:  Ship
    star:  Star
    score: Int
    rocks: List<Rock>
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
        ship:  Ship{x: -120, y: -60, speed: 4},
        star:  Star{x: 100, y: 60},
        score: 0,
        rocks: all_rocks,
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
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

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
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
    |> picture.move(0, 125)
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float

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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -150.0, y: 140.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -75.0, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 120.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 75.0, y: 70.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 150.0, y: 100.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -142.19101120164845, y: 80.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -86.71348319752742, y: 30.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -31.235955193406348, y: 60.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 24.241572810714686, y: 10.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 79.7191008148357, y: 40.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
reads input
-->

## Crashes from the rocks

### How many there were

`total_rocks` is a new field of `Game`. Change `Game` to this:

```nomi
struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
end
```

`main` sets it. Change `main` to this:

```nomi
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

fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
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
    |> picture.move(0, 125)
end

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float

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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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

Press **Play**. The game is the same as before, because nothing reads
`total_rocks` yet.

`Iter.count` takes a list and hands back how many items it holds. It
hands back a `NonNegativeInt`, an `Int` that is never less than zero, and
it goes wherever an `Int` goes.

`main` names the list `all_rocks` because it uses the list twice: once as
the rocks of the game, and once to count them. The rocks are counted once,
at the start, and `step` never changes `total_rocks`.

### Counting the rocks

`crashes` works out how many rocks have hit the ship. `game.total_rocks`
is how many rocks the game started with. A rock that hits the ship
leaves the list, so the crashes are the total less the rocks that are
left. With five rocks at the start and three left, there were two
crashes. Add `crashes` to `main.nomi`, after `next_star`:

```nomi
fn crashes(game: Game) -> Int
    game.total_rocks - Iter.count(game.rocks)
end
```

`draw_crashes` takes the crashes and the total. It writes both numbers
into the words and moves them to the top right. Add it after
`draw_score`:

```nomi
fn draw_crashes(crashes: Int, total: Int) -> Picture
    picture.text("Crashes: ${crashes} of ${total}")
    |> picture.fill(.White)
    |> picture.move(100, 125)
end
```

`draw_score` is the one from
[chapter 16](/book/a-small-game/#the-score), moved to the left to make
room. Change its `picture.move` to take -120 where it took 0:

```nomi
fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end
```

`scene` gets a new line at the end of its list. It hands the crashes and
the total to `draw_crashes`. Change `scene` to this:

```nomi
fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        draw_rocks(game.rocks),
        Ship.draw(game.ship),
        draw_score(game.score),
        draw_crashes(crashes(game), game.total_rocks),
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

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float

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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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

Press **Play** and leave the keys alone. The score is at the top left,
and "Crashes: 0 of 5" is at the top right. Each rock that breaks on the
ship adds one to the crashes. After "5 of 5" the game goes on, with no
rocks left.

Hold the pointer over `count` in `crashes`, and the box shows what it
takes and what it hands back.

### Why not add one

The game could keep a `crashes` field instead, and add one to it each time
a rock breaks. That works, but every change that takes a rock out of the
list has to change the field as well. Miss one, and the field and the
rocks disagree. Here the crashes are worked out from the list each time
the picture is drawn, so they always match the rocks.

The score is a field, as it was in
[chapter 16](/book/a-small-game/#the-score), and catching the star adds
one to it. It has no list to be worked out from: a caught star moves to a
new place, and nothing is left behind to count.

### Empty or not

The game ends in two places. `step` is first. While rocks are left, it
hands the game to `played`, which is the `step` you have now, under a
new name. Rename `step` to `played`, so that it reads:

```nomi
fn played(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}

    if has_caught?(moved) then scored(moved) else moved
end
```

`Iter.empty?` answers `True` for a list with no items and `False` for
any other list. The new `step` asks it whether any rocks are left. Add it
above `played`:

```nomi
fn step(game: Game, input: Input) -> Game
    if Iter.empty?(game.rocks) then
        game
    else
        played(game, input)
    end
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

// FILE: space.nomi
import std::picture.{self, Picture}

struct Ship
    x:     Float
    y:     Float
    speed: Float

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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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

When the last rock is gone, `step` hands the game back as it is, so the
ship and the star stay where they were, and the keys do nothing. Press
**Play** and leave the keys alone. When the fifth rock breaks, nothing
moves anymore.

`scene` is second. It draws "Game over" with `draw_over`. When no rocks
are left, `draw_over` makes the words "Game over". `picture.text` puts
words with their center at 0, 0, which is the middle of the sky. While
rocks are left, `draw_over` hands back `picture.empty`, a picture that
draws nothing. Add `draw_over` after `draw_crashes`:

```nomi
fn draw_over(rocks: List<Rock>) -> Picture
    if Iter.empty?(rocks) then
        picture.text("Game over")
        |> picture.fill(.White)
    else
        picture.empty
    end
end
```

Its call is the last line of the list in `scene`. Change `scene` to this:

```nomi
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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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

Press **Play** and leave the keys alone. When the fifth rock breaks,
"Game over" shows in the middle of the sky.

Now the game has a goal: catch as many stars as you can before five
crashes. Drag the slider back to tick 0, press **Play**, and click the
picture. Keep away from the rocks with the arrow keys while you catch
the star.

### One value

`Iter.map` and `Iter.filter` hand on items, and `Iter.to_list()` collects
them into a list. `Iter.count` and `Iter.empty?` boil the whole list
down to one value: a number, or `True` or `False`.

When the list already has a name, write it in the parentheses, as
`Iter.count(game.rocks)` does. These functions can also end a pipeline.
This one counts the rocks to the left of the ship:

```nomi
    rocks
    |> Iter.filter(fn rock -> rock.x < ship.x)
    |> Iter.count()
```

No `Iter.to_list()` follows `Iter.count()`. It hands back one number, and
there are no items left to collect.

## Change it

Make these changes to your program, and press **Play** after each. Leave the
keys alone, so the rocks can reach the ship.

1. In `main`, take out every rock but `Rock{x: -75, y: 90}`. The crashes
   read "0 of 1". About a second in, that rock hits the ship, the crashes
   read "1 of 1", and "Game over" shows. Put the other rocks back.
2. Take out the first rock alone. The crashes read "0 of 4" from the
   start, and the game is over after four. `total_rocks` is counted from
   the list, so it is 4 without any other change of yours. Put the rock
   back.
3. In `draw_over`, put `not` in front of `Iter.empty?(rocks)`. "Game
   over" shows from the start and goes away when the last rock breaks.
   Take `not` out again.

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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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

## Away from the game

These functions work on any list. The program below holds the points of
five rounds of a game, and each line boils the list down to one value.

```nomi-run
fn main()
    points = [3, 0, 5, 2, 4]

    dbg Iter.count(points)
    dbg Iter.sum(points)
    dbg Iter.any_match?(points, fn n -> n == 0)
    dbg Iter.empty?(points)
    dbg count_above(points, 2)
end

fn count_above(numbers: List<Int>, limit: Int) -> Int
    numbers
    |> Iter.filter(fn n -> n > limit)
    |> Iter.count()
end
```
<!-- expect
dbg line 4: Iter.count(points) = 5
dbg line 5: Iter.sum(points) = 14
dbg line 6: Iter.any_match?(points, fn n -> n == 0) = True
dbg line 7: Iter.empty?(points) = False
dbg line 8: count_above(points, 2) = 3
-->

- `Iter.count(points)` is 5, one for each round.
- `Iter.sum(points)` adds the items: 3 + 0 + 5 + 2 + 4 is 14. Hold the
  pointer over `sum` to see what it takes.
- `Iter.any_match?` takes a function, as filter does. It answers `True`
  when the function answers `True` for at least one item. One round scored
  0, so it is `True`. `Iter.all_match?` is its partner: it answers `True`
  when the function answers `True` for every item.
- `Iter.empty?(points)` is `False`, since the list holds five items.
- `count_above` keeps the rounds that scored more than `limit`, and its
  last stage counts them. Three rounds scored more than 2.

Change `n == 0` to `n > 5`, and press **Run**. No round scored more than
5, so `any_match?` is `False`.

## Predict it

This program draws nothing. `above` keeps the numbers that are greater
than `limit`, with a filter, as in [chapter 20](/book/keeping-some/).
Decide what the five lines print, then press **Show me**.

```nomi-run predict
fn main()
    points = [3, 0, 5]
    high = above(points, 10)

    dbg high
    dbg Iter.count(high)
    dbg Iter.sum(high)
    dbg Iter.any_match?(high, fn n -> n > 0)
    dbg Iter.empty?(high)
end

fn above(numbers: List<Int>, limit: Int) -> List<Int>
    numbers
    |> Iter.filter(fn n -> n > limit)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 5: high = []
dbg line 6: Iter.count(high) = 0
dbg line 7: Iter.sum(high) = 0
dbg line 8: Iter.any_match?(high, fn n -> n > 0) = False
dbg line 9: Iter.empty?(high) = True
-->

`high` is `[]`, because no number is greater than 10. An empty list has
nothing to count, so `Iter.count` is 0, and nothing to add, so
`Iter.sum` is 0. `Iter.any_match?` is `False`, because no item answered
`True`: there are no items. `Iter.empty?` is `True`.

## Your turn

### Points in all

`all_points` should hand back the points of a whole game: the points of
every round added together. It hands back the number of rounds. Fix it
until all three tests pass.

```nomi-run lesson
fn all_points(points: List<Int>) -> Int
    Iter.count(points)
end

// The checks below run when you press Check. You don't need to change them.
test "three rounds"
    assert all_points([3, 0, 5]) == 8
end

test "one round"
    assert all_points([4]) == 4
end

test "no rounds"
    assert all_points([]) == 0
end
```

```nomi-hint
Iter.count counts the rounds. Which function adds the items of a list?
```

```nomi-hint
Iter.sum(points) adds the points.
```

```nomi-solution
fn all_points(points: List<Int>) -> Int
    Iter.sum(points)
end

// The checks below run when you press Check. You don't need to change them.
test "three rounds"
    assert all_points([3, 0, 5]) == 8
end

test "one round"
    assert all_points([4]) == 4
end

test "no rounds"
    assert all_points([]) == 0
end
```

### Low rocks

`count_low` should hand back how many rocks are low in the sky, where `y`
is less than 0. It counts every rock. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Rock

fn count_low(rocks: List<Rock>) -> Int
    Iter.count(rocks)
end

// The checks below run when you press Check. You don't need to change them.
test "two of the three rocks are low"
    rocks = [Rock{x: 0, y: -100}, Rock{x: 50, y: 40}, Rock{x: -80, y: -60}]

    assert count_low(rocks) == 2
end

test "high rocks do not count"
    rocks = [Rock{x: 0, y: 10}, Rock{x: 20, y: 90}]

    assert count_low(rocks) == 0
end

test "no rocks"
    assert count_low([]) == 0
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

```nomi-hint
Keep the low rocks with Iter.filter first, then count the ones that are left.
```

```nomi-hint
Pipe rocks into Iter.filter(fn rock -> rock.y < 0), and then into Iter.count().
```

```nomi-solution
// FILE: main.nomi
import space.Rock

fn count_low(rocks: List<Rock>) -> Int
    rocks
    |> Iter.filter(fn rock -> rock.y < 0)
    |> Iter.count()
end

// The checks below run when you press Check. You don't need to change them.
test "two of the three rocks are low"
    rocks = [Rock{x: 0, y: -100}, Rock{x: 50, y: 40}, Rock{x: -80, y: -60}]

    assert count_low(rocks) == 2
end

test "high rocks do not count"
    rocks = [Rock{x: 0, y: 10}, Rock{x: 20, y: 90}]

    assert count_low(rocks) == 0
end

test "no rocks"
    assert count_low([]) == 0
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

No `Iter.to_list()` comes between filter and count. Count takes the rocks
as filter hands them on.

### Six rocks

Someone added a sixth rock to this game and wrote the total in `main` by
hand. Before any rock has come near the ship, the crashes read
"-1 of 5", a number no game should show. In the goal they read "0 of 6".
Fix the game, and keep all six rocks.

```nomi-run lesson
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
        Rock{x: 40, y: 150},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60},
        score:       0,
        rocks:       all_rocks,
        total_rocks: 5,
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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -150.0, y: 140.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -75.0, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 120.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 75.0, y: 70.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 150.0, y: 100.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 40.0, y: 150.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: -1 of 5", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -142.19101120164845, y: 80.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -86.71348319752742, y: 30.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -31.235955193406348, y: 60.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 24.241572810714686, y: 10.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 79.7191008148357, y: 40.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -1.6479402578751357, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: -1 of 5", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
reads input
-->

```nomi-hint
Which number in main is written by hand, when it could be worked out?
```

```nomi-hint
Count the rocks from the list: total_rocks: Iter.count(all_rocks).
```

```nomi-solution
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
        Rock{x: 40, y: 150},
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

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(.Yellow)
        |> picture.move(star.x, star.y)
    end
end

struct Rock
    x: Float
    y: Float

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
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -150.0, y: 140.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -75.0, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 120.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 75.0, y: 70.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 150.0, y: 100.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 40.0, y: 150.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: 0 of 6", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -142.19101120164845, y: 80.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -86.71348319752742, y: 30.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -31.235955193406348, y: 60.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 24.241572810714686, y: 10.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 79.7191008148357, y: 40.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -1.6479402578751357, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -120.0, y: -60.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: -120.0, y: 125.0}
Text{words: "Score: 0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: 0 of 6", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
-->

## What you learned

- `Iter.count` hands back how many items a list holds.
- `Iter.sum` adds the items of a list of numbers.
- `Iter.any_match?` answers `True` when its function answers `True` for at
  least one item. `Iter.all_match?` answers `True` when its function does
  for every item.
- `Iter.empty?` answers `True` for a list with no items.
- These boil a list down to one value. Write a list that has a name in
  the parentheses: `Iter.count(game.rocks)`. At the end of a pipeline, no
  `Iter.to_list()` follows them.
- For an empty list, `count` and `sum` are 0, `any_match?` is `False` and
  `empty?` is `True`.
- A number worked out from the list always agrees with the list. A field
  kept beside the list has to be changed with it, every time.

Next: [Lists from numbers](/book/lists-from-numbers/), where fifteen rocks
come from a range of numbers.
