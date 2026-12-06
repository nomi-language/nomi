---
title: "19. A function with no name"
description: "Learn Programming with Nomi, chapter 19: write a function at the place it is used, where it can use the names around it, and make the rocks drift toward the ship."
---

In [chapter 18](/book/a-list-of-rocks/#rocks-that-fall) the rocks fell
straight down. In this chapter they also drift toward the ship as they
fall. The rule for that needs two things, a rock and the ship, and
`Iter.map` hands its function only one. You meet a way to write a function
at the place it is used, where it can use the names around it.

## Rocks that follow the ship

This is the game you build in this chapter. Press **Play** and watch the
rocks lean in toward the ship. Then click the picture and fly the ship left and right with
the arrow keys. The rocks follow it. The star, the score and the walls
work as before. The rocks still pass through the ship, and the next two
chapters change that.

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

You build it in the program below. It is the game from the end of
[chapter 18](/book/a-list-of-rocks/#rocks-that-fall). Press **Play**: the
rocks fall straight down, wherever the ship is. The rest of the chapter
changes this program, step by step, into the one at the top.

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
    moved = {..game, ship: kept_in(steered(game.ship, input)), rocks: all_fallen(game.rocks)}

    if has_caught(moved) then scored(moved) else moved
end

fn all_fallen(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(fallen)
    |> Iter.to_list()
end

fn fallen(rock: Rock) -> Rock
    if rock.y < -160 then
        {..rock, y: 160}
    else
        {..rock, y: rock.y - 2}
    end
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
Move{x: -150.0, y: 80.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -75.0, y: 30.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 0.0, y: 60.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 75.0, y: 10.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 150.0, y: 40.0}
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

### A rule with two inputs

`fallen` is the rule from
[chapter 18](/book/a-list-of-rocks/#rocks-that-fall). It makes the next
rock from one rock, and it needs nothing else. The new rule is `drifted`.
Add it to `main.nomi`, after `fallen`:

```nomi
fn drifted(rock: Rock, ship: Ship) -> Rock
    {..rock, x: rock.x + (ship.x - rock.x) * 1%}
end
```

`ship.x - rock.x` is how far the rock is from the ship, sideways. Each
tick the rock moves 1% of that way. `1%` is a Float, 0.01, as `100%` was
1.0 in [chapter 13](/book/a-thing-with-parts/#a-type-of-your-own). A rock
far from the ship moves quickly, and a rock close to it moves a little.

`drifted` cannot know where the ship is unless it is told, so it takes
two inputs: a rock and a ship.

Nothing calls `drifted` yet, so **Play** shows the rocks falling straight
down as before.

### One rock at a time

`all_fallen` maps `fallen` over the rocks. You might try to map `drifted`
the same way. Try it: in `all_fallen`, add `|> Iter.map(drifted)` under
`|> Iter.map(fallen)`.

```nomi
fn all_fallen(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(fallen)
    |> Iter.map(drifted)
    |> Iter.to_list()
end
```

This step is meant to fail. The message says that `Iter.map` expected a
function that takes a `Rock`, and `drifted` takes a `Rock` and a `Ship`.
`Iter.map` calls its function with one item of the list, a rock, and
nothing more. It has no ship to hand to `drifted`. Take the line out
again, and the program runs as before.

### A function with no name

`all_moved` makes the new list of rocks. It takes the place of
`all_fallen`, and it takes the ship as well as the rocks. It maps
`fallen` over the rocks, as `all_fallen` did, and its second `Iter.map`
is handed something new.

This step has two changes, and the program has an error until you have
made both. First, replace `all_fallen` with `all_moved`:

```nomi
fn all_moved(rocks: List<Rock>, ship: Ship) -> List<Rock>
    rocks
    |> Iter.map(fallen)
    |> Iter.map(fn rock -> drifted(rock, ship))
    |> Iter.to_list()
end
```

`fn rock -> drifted(rock, ship)` is a **lambda**, a function with no
name, written at the place it is used. It has three parts.

- `fn` starts it, as it starts every function.
- `rock` is its parameter. `Iter.map` calls the lambda once for each
  rock, and `rock` is the name of that rock.
- After the `->` comes its body. What the body makes is what the lambda
  hands back, here the rock after `drifted`.

The lambda is written inside `all_moved`, where `ship` is a parameter, so
the lambda can use `ship`. `Iter.map` hands the lambda a rock, and the
lambda hands `drifted` that rock and the ship. A function with a name is
written on its own, outside `all_moved`, and sees only its own
parameters, so it could not do this.

Nothing is written after `rock`: no colon and no type. A lambda's
parameter takes its type from where the lambda is passed. `Iter.map` is
going through a list of rocks, so `rock` is a `Rock`. Hold the pointer
over `fn` in the lambda, and the box shows `rock` with its type.

`all_moved` has two `Iter.map` stages in a row. The first hands on the
fallen rocks one at a time, and the second takes them as it would take a
list.

The program has an error now, in `step`: it calls `all_fallen`, which is
gone. Second, change `step` to call `all_moved` in place of
`all_fallen`, and to hand it the ship:

```nomi
fn step(game: Game, input: Input) -> Game
    flown = kept_in(steered(game.ship, input))
    moved = {..game, ship: flown, rocks: all_moved(game.rocks, flown)}

    if has_caught(moved) then scored(moved) else moved
end
```

`flown` is the ship after this tick's steering and walls. `step` uses it
twice: as the game's new ship, and as the ship the rocks drift toward. So
the rocks always drift toward the ship where it is now.

The error is gone. Press **Play**: the rocks lean in toward the ship as
they fall. Fly the ship left and right, and they follow it.

## Change it

Your program should now match this one, the game from the top of the
chapter. If yours does not run, go on with this one. Make these changes,
and press **Play** after each.

1. In `drifted`, change `1%` to `10%`. The rocks rush to line up above
   the ship. Put back `1%`.
2. In `drifted`, change `ship.x - rock.x` to `rock.x - ship.x`. Now the
   rocks move away from the ship, faster as they get farther, until they
   leave the sky. Change it back.
3. In `all_moved`, change the lambda to `drifted`, so the line reads
   `|> Iter.map(drifted)`. One message says that `Iter.map` expected a
   function that takes a `Rock`, and `drifted` takes a `Rock` and a
   `Ship`. The other says that nothing reads `ship` now. Put the lambda
   back.
4. Change both `rock`s in the lambda to `r`. The program works as before.
   The name of a lambda's parameter is the lambda's own, as a function's
   parameter names are its own.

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

## Away from the game

A lambda is not only for rocks. The program below draws two rows of
trees. `row` maps over a list of places, and its lambda uses `y`, a
parameter of `row`, to put every tree in the row at the same height.

```nomi-run
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    [row([-120, 0, 120], -100), row([-60, 60], 40)]
    |> picture.group()
    |> canvas.show()
end

fn row(places: List<Float>, y: Float) -> Picture
    places
    |> Iter.map(fn x -> tree(x, y))
    |> Iter.to_list()
    |> picture.group()
end

fn tree(x: Float, y: Float) -> Picture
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
Move{x: -120.0, y: -100.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -100.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -100.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: -60.0, y: 40.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 60.0, y: 40.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

`row` is called twice, and its lambda uses the `y` of each call: -100 for
the first row and 40 for the second.

Add a third place to the second row's list, `0`, and press **Run**. A
tree appears between the other two.

## Predict it

This program draws nothing. `scaled` multiplies every number of a list
by `factor`, with a lambda. Decide what the two lines print, then press
**Show me**.

```nomi-run predict
fn main()
    numbers = [1, 2, 3]

    dbg scaled(numbers, 10)
    dbg scaled(numbers, 2)
end

fn scaled(numbers: List<Int>, factor: Int) -> List<Int>
    numbers
    |> Iter.map(fn n -> n * factor)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 4: scaled(numbers, 10) = [10, 20, 30]
dbg line 5: scaled(numbers, 2) = [2, 4, 6]
-->

The first line is `[10, 20, 30]` and the second is `[2, 4, 6]`. The
lambda is written once, and each time `scaled` runs, it uses the
`factor` of that call.

## A name or a lambda

A named function is still the usual choice. Give a rule a name when the
name says what it does, when more than one place uses it, or when it
deserves tests of its own. `drifted` is a rule of the game, so it has a
name, and it could have tests of its own, as `kept_in` had in
[chapter 17](/book/change-the-game/#the-rule-with-its-tests).

Write a lambda for a short rule that is used once, or when the rule
needs a name from the place it is used, as `drifted` needs `ship` in
`all_moved`. A lambda is usually one short line, and often it calls a
named function, as this one does.

## Your turn

### Move them all

`all_shifted` should hand back the rocks it was given, each moved `by`
to the right. Its lambda has a mistake: every rock ends up at `x: by`
instead. Fix the lambda until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Rock

fn all_shifted(rocks: List<Rock>, by: Float) -> List<Rock>
    rocks
    |> Iter.map(fn rock -> {..rock, x: by})
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "two rocks both move 10 to the right"
    rocks = [Rock{x: 0, y: 0}, Rock{x: 50, y: 20}]

    assert all_shifted(rocks, 10) == [Rock{x: 10, y: 0}, Rock{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    rocks = [Rock{x: 30, y: 5}, Rock{x: -40, y: 0}]

    assert all_shifted(rocks, -25) == [Rock{x: 5, y: 5}, Rock{x: -65, y: 0}]
end

test "no rocks stay no rocks"
    assert all_shifted([], 10) == []
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

```nomi-hint
The first test's first rock starts at x: 0, so it looks right. The second rock shows the mistake.
```

```nomi-hint
The new x is the rock's own x plus by: rock.x + by.
```

```nomi-solution
// FILE: main.nomi
import space.Rock

fn all_shifted(rocks: List<Rock>, by: Float) -> List<Rock>
    rocks
    |> Iter.map(fn rock -> {..rock, x: rock.x + by})
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "two rocks both move 10 to the right"
    rocks = [Rock{x: 0, y: 0}, Rock{x: 50, y: 20}]

    assert all_shifted(rocks, 10) == [Rock{x: 10, y: 0}, Rock{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    rocks = [Rock{x: 30, y: 5}, Rock{x: -40, y: 0}]

    assert all_shifted(rocks, -25) == [Rock{x: 5, y: 5}, Rock{x: -65, y: 0}]
end

test "no rocks stay no rocks"
    assert all_shifted([], 10) == []
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

This lambda holds its whole rule. It is one short line and used once, so
it needs no name.

### Rocks that warn

`warning` is written, and nothing calls it. It draws a rock in red when
the rock is less than 100 to the left or right of the ship, and as
`Rock.draw` draws it otherwise. In the goal the rocks near the ship are
red. Change `draw_rocks` to take the ship as well and to map a lambda
that calls `warning`, and change `scene` to hand it `game.ship`.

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

fn warning(rock: Rock, ship: Ship) -> Picture
    is_near = rock.x > ship.x - 100 and rock.x < ship.x + 100

    if is_near then
        picture.circle(14)
        |> picture.fill(.Red)
        |> picture.move(rock.x, rock.y)
    else
        Rock.draw(rock)
    end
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

```nomi-hint
draw_rocks needs the ship: give it a second parameter, ship: Ship. In scene, the ship is game.ship.
```

```nomi-hint
Iter.map hands its function only a rock. In place of Rock.draw, map a lambda that takes a rock and calls warning with that rock and ship.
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
        draw_rocks(game.rocks, game.ship),
        Ship.draw(game.ship),
        draw_score(game.score),
    ]
    |> picture.group()
end

fn draw_rocks(rocks: List<Rock>, ship: Ship) -> Picture
    rocks
    |> Iter.map(fn rock -> warning(rock, ship))
    |> Iter.to_list()
    |> picture.group()
end

fn warning(rock: Rock, ship: Ship) -> Picture
    is_near = rock.x > ship.x - 100 and rock.x < ship.x + 100

    if is_near then
        picture.circle(14)
        |> picture.fill(.Red)
        |> picture.move(rock.x, rock.y)
    else
        Rock.draw(rock)
    end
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
Circle{radius: 14.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: -75.0, y: 90.0}
Circle{radius: 14.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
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
Circle{radius: 14.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: -86.71348319752742, y: 30.0}
Circle{radius: 14.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
Restore
Save
Move{x: -31.235955193406348, y: 60.0}
Circle{radius: 14.0, fill: Paint{red: 255, green: 0, blue: 0}, outline: None}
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

This lambda is on `scene`'s side of the program, in a function that
draws. A lambda is for any function that needs a name from around it,
not only for the rules `step` uses.

## What you learned

- A **lambda** is a function with no name, written at the place it is
  used: `fn rock -> drifted(rock, ship)`.
- `fn` starts it, its parameters come next, and after the `->` comes its
  body, which makes what it hands back.
- A lambda's parameter takes its type from where the lambda is passed,
  so nothing is written after its name.
- A lambda can use the names around it, such as a parameter of the
  function it is written in. That is how it hands `Iter.map`'s item and
  a nearby value to a function that needs both.
- Two `Iter.map` stages can follow each other in one pipeline.
- A named function is the usual choice. A lambda is for a short rule used
  once, or one that needs a name from the place it is used.

Next: [Keeping some](/book/keeping-some/), where a rock that hits the ship
breaks.
