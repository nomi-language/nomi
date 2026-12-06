---
title: "20. Keeping some"
description: "Learn Programming with Nomi, chapter 20: keep the items of a list that a function answers True for with Iter.filter, and break the rocks that hit the ship."
---

In [chapter 19](/book/a-function-with-no-name/) the rocks fell and
drifted toward the ship, and flew straight through it. In this chapter a
rock that hits the ship breaks. A broken rock leaves the list of rocks,
and you meet the function that keeps some items of a list and drops the
rest.

## Rocks that break

This is the game you build in this chapter. Press **Play** and leave the
keys alone. The rocks drift in toward the ship, and each one that
reaches it breaks and is gone. Then click the picture and fly with the
arrow keys. You can still catch the star and score, and you can dodge
the rocks that are left. Breaking a rock costs nothing yet, and
[chapter 21](/book/boiling-it-down/) changes that.

```nomi-run preview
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

    if has_caught(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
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

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

Start from the program in the editor below. It is the game from the end
of [chapter 19](/book/a-function-with-no-name/#change-it). Press
**Play**: the rocks fall and drift toward the ship, and pass through it.
The rest of the chapter changes this program, step by step, into the one
at the top.

```nomi-run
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
    moved = {..game, ship: flown, rocks: all_moved(game.rocks, flown)}

    if has_caught(moved) then scored(moved) else moved
end

fn all_moved(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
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

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

### Hit or not

`is_hit` is the rule about one rock. Add it to `main.nomi`, below
`all_moved`:

```nomi
fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
end
```

It is the test `has_caught` makes for the star, from
[chapter 16](/book/a-small-game/#a-star-to-catch), with the same numbers.
`has_caught` takes the whole game, because the game has one star. There
are five rocks, so `is_hit` takes one rock and the ship. It answers
`True` when that rock is close to the ship: less than 50 away to the
left or right, and less than 30 away up or down.

Press **Play**. Nothing changes yet, because nothing calls `is_hit`.

### Keeping some

In [chapter 19](/book/a-function-with-no-name/) the rocks of the next
tick came from `all_moved`. Give its pipeline a new first stage, the
`Iter.filter` line, so that `all_moved` reads:

```nomi
fn all_moved(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end
```

Hold the pointer over `filter`, and the box shows what it takes and what
it hands on. `Iter.filter` calls its function once for each rock. When
the function answers `True`, filter hands that rock on. When it answers
`False`, filter drops the rock.

The function answers `True` for what to keep. The game should keep the
rocks that have not hit the ship, so the lambda answers
`not is_hit(rock, ship)`. `not` turns `True` into `False` and `False`
into `True`, as in [chapter 11](/book/and-or-not/#the-other-way-around).
A rock far from the ship gets `True` and stays. A rock that hits the
ship gets `False` and is dropped.

`is_hit` needs the ship as well as the rock, and `Iter.filter` hands its
function only a rock. So the stage is a lambda that hands `is_hit` both,
as the drifting stage does for `drifted`.

Press **Play** and leave the keys alone. The rocks drift in toward the
ship, and each one that reaches it breaks and is gone.

`all_moved` does more than move the rocks now, so it gets a new name,
`next_rocks`. Change `fn all_moved` to `fn next_rocks`, and change the
line of `step` that calls it to:

```nomi
    moved = {..game, ship: flown, rocks: next_rocks(game.rocks, flown)}
```

Make both changes before you press **Play**. With one made and not the
other, the program has an error. With both made, the game plays as it
did before the new name.

### Map and filter

`Iter.map` hands on one result for every item, so the list it makes is
as long as the list it was given. `Iter.filter` hands on the items
themselves, and only some of them. The list it makes can be shorter, and
it can be empty. When every rock has hit the ship, `next_rocks` hands
back an empty list, `draw_rocks` makes a picture of no rocks, and the
game goes on with the ship, the star and the score.

Filter hands its items on one at a time, as map does, so
`Iter.to_list()` still ends the pipeline.

### Which stage comes first

The filter stage comes before falling and drifting. It tests each rock
where it is now, which is where the picture shows it, touching the ship
or not. The rocks that are left then fall and drift. A broken rock is
dropped before it moves, so no work is spent moving it.

## Change it

Your program should now match this one, with `is_hit` and `next_rocks`
in place. If yours does not run, go on with this one. Make these changes,
and press **Play** after each.

1. In `is_hit`, change both `50`s to `100`. A rock now breaks when it
   comes within 100 to the left or right, before it touches the ship.
   Put back `50`.
2. Take `not` out of the lambda. Now filter keeps only the rocks that
   hit the ship. No rock hits it on the first tick, so every rock is
   dropped at once. The ship still flies and catches the star. Put `not`
   back.
3. In `main`, delete the list of rocks, from `all_rocks = [` down to its
   `]`, and change `rocks: all_rocks,` to `rocks: [],`. The game starts
   with no rocks and runs as before. Put the rocks back.

```nomi-run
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

    if has_caught(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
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

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

## Away from the game

`Iter.filter` works on any list. The program below starts from four
places for trees. `is_left` answers `True` for a place left of the
middle, and filter keeps those places. `Iter.map` then makes a tree at
each place that is left.

```nomi-run
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    [-120, -40, 40, 120]
    |> Iter.filter(is_left)
    |> Iter.map(tree)
    |> Iter.to_list()
    |> picture.group()
    |> canvas.show()
end

fn is_left(x: Float) -> Bool
    x < 0
end

fn tree(x: Float) -> Picture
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
Save
Move{x: -120.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -40.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

Two places are kept, so two trees are drawn. Change `x < 0` in `is_left`
to `x < 100`, and press **Run**: three trees. Change it to `x < -500`: no
place is kept, and the picture is empty.

## Predict it

This program draws nothing. `above` keeps the numbers of a list that are
greater than `limit`, with a lambda. Decide what the three lines print,
then press **Show me**.

```nomi-run predict
fn main()
    numbers = [4, 9, 2, 7]

    dbg above(numbers, 5)
    dbg above(numbers, 10)
    dbg numbers
end

fn above(numbers: List<Int>, limit: Int) -> List<Int>
    numbers
    |> Iter.filter(fn n -> n > limit)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 4: above(numbers, 5) = [9, 7]
dbg line 5: above(numbers, 10) = []
dbg line 6: numbers = [4, 9, 2, 7]
-->

`above(numbers, 5)` is `[9, 7]`: only 9 and 7 are greater than 5, and
they stay in the order they had. `above(numbers, 10)` is `[]`. The lambda
answered `False` for every number, so filter kept none. `numbers` is
still `[4, 9, 2, 7]`. Filter makes a new list and leaves the list it was
given alone, as map does.

## Your turn

### Small ones

`small_ones` should hand back the numbers of its list that are less than
10, in their order. `is_small` is the rule for one number and is already
written. `small_ones` hands the list back as it was. Fix it until all
three tests pass.

```nomi-run lesson
fn small_ones(numbers: List<Int>) -> List<Int>
    numbers
end

fn is_small(n: Int) -> Bool
    n < 10
end

// The checks below run when you press Check. You don't need to change them.
test "the numbers under 10 stay, in order"
    assert small_ones([4, 25, 7, 10, 3]) == [4, 7, 3]
end

test "small numbers all stay"
    assert small_ones([1, 2, 3]) == [1, 2, 3]
end

test "big numbers all go"
    assert small_ones([10, 50]) == []
end
```

```nomi-hint
Iter.filter(is_small) keeps the numbers is_small answers True for.
```

```nomi-hint
Pipe numbers into Iter.filter(is_small), and then into Iter.to_list().
```

```nomi-solution
fn small_ones(numbers: List<Int>) -> List<Int>
    numbers
    |> Iter.filter(is_small)
    |> Iter.to_list()
end

fn is_small(n: Int) -> Bool
    n < 10
end

// The checks below run when you press Check. You don't need to change them.
test "the numbers under 10 stay, in order"
    assert small_ones([4, 25, 7, 10, 3]) == [4, 7, 3]
end

test "small numbers all stay"
    assert small_ones([1, 2, 3]) == [1, 2, 3]
end

test "big numbers all go"
    assert small_ones([10, 50]) == []
end
```

### The rocks left

`rocks_left` should hand back the rocks that have not hit the ship. It
hands back the wrong ones. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.{Rock, Ship}

fn rocks_left(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> is_hit(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
end

// The checks below run when you press Check. You don't need to change them.
test "the rock by the ship breaks"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: -100, y: 50}, Rock{x: 10, y: 5}, Rock{x: 120, y: 0}]

    assert rocks_left(rocks, ship) == [Rock{x: -100, y: 50}, Rock{x: 120, y: 0}]
end

test "rocks far from the ship all stay"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: -100, y: 50}, Rock{x: 120, y: 0}]

    assert rocks_left(rocks, ship) == rocks
end

test "when every rock hits the ship, none are left"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: 0, y: 0}, Rock{x: 20, y: -10}]

    assert rocks_left(rocks, ship) == []
end

// FILE: space.nomi
struct Ship
    x:     Float
    y:     Float
    speed: Float
end

struct Rock
    x: Float
    y: Float
end
```

```nomi-hint
Filter keeps the rocks its lambda answers True for. Which rocks does this lambda answer True for?
```

```nomi-hint
The lambda should answer True for a rock that has not hit the ship: not is_hit(rock, ship).
```

```nomi-solution
// FILE: main.nomi
import space.{Rock, Ship}

fn rocks_left(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
end

// The checks below run when you press Check. You don't need to change them.
test "the rock by the ship breaks"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: -100, y: 50}, Rock{x: 10, y: 5}, Rock{x: 120, y: 0}]

    assert rocks_left(rocks, ship) == [Rock{x: -100, y: 50}, Rock{x: 120, y: 0}]
end

test "rocks far from the ship all stay"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: -100, y: 50}, Rock{x: 120, y: 0}]

    assert rocks_left(rocks, ship) == rocks
end

test "when every rock hits the ship, none are left"
    ship = Ship{x: 0, y: 0, speed: 4}
    rocks = [Rock{x: 0, y: 0}, Rock{x: 20, y: -10}]

    assert rocks_left(rocks, ship) == []
end

// FILE: space.nomi
struct Ship
    x:     Float
    y:     Float
    speed: Float
end

struct Rock
    x: Float
    y: Float
end
```

`is_hit` stays a question about hitting, and the lambda turns it around.
The function's name says what it tests, and the `not` says what to keep.

### Rocks that land

In the game, a rock that falls past the bottom of the sky comes back at
the top. A sixth rock starts low on the right. In the goal, a rock that
reaches the ground breaks, so the sixth rock is gone while the others
still fall. Write a function `is_landed` that answers `True` for a rock
whose `y` is less than -140, and add a stage to `next_rocks` that keeps
the rocks that have not landed.

```nomi-run lesson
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
        Rock{x: 150, y: -100},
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

    if has_caught(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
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

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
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
Move{x: 150.0, y: -100.0}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Move{x: 79.7191008148357, y: -160.0}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

```nomi-hint
is_landed takes one rock and answers rock.y < -140.
```

```nomi-hint
Add a stage after the filter stage that is there: Iter.filter with a lambda that answers not is_landed(rock).
```

```nomi-solution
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
        Rock{x: 150, y: -100},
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

    if has_caught(moved) then scored(moved) else moved
end

fn next_rocks(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.filter(fn rock -> not is_hit(rock, ship))
    |> Iter.filter(fn rock -> not is_landed(rock))
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end

fn is_hit(rock: Rock, ship: Ship) -> Bool
    is_near_x = rock.x > ship.x - 50 and rock.x < ship.x + 50
    is_near_y = rock.y > ship.y - 30 and rock.y < ship.y + 30

    is_near_x and is_near_y
end

fn is_landed(rock: Rock) -> Bool
    rock.y < -140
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

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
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
Move{x: 150.0, y: -100.0}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

A pipeline can hold two filter stages. A rock has to pass both to stay:
it must not have hit the ship, and it must not have landed.

## What you learned

- `Iter.filter` calls a function once for each item of a list. It hands
  on the items the function answers `True` for, in their order, and drops
  the rest.
- A function that answers `True` or `False` about one item is the rule
  filter keeps by: `is_hit`, `is_left`, `is_small`.
- To keep the items a rule answers `False` for, put `not` in front of
  it: `Iter.filter(fn rock -> not is_hit(rock, ship))`.
- `Iter.map` makes a list as long as the one it was given. `Iter.filter`
  can make a shorter one, or an empty one.
- An empty list of rocks draws no rocks, and the game goes on.
- Filter makes a new list. The list it was given stays as it was.

Next: [Boiling it down](/book/boiling-it-down/), where the game counts
the crashes and ends.
