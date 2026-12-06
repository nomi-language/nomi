---
title: "18. A list of rocks"
description: "Learn Programming with Nomi, chapter 18: keep every rock of the game in one list, and do something to each of them with Iter.map."
---

The game of [chapter 17](/book/change-the-game/) has a ship, a star to
catch, a score and walls. It has nothing to avoid. This chapter puts rocks
in the sky.

One rock would be one more field in `Game`, one more line in `scene` and
one more line in `step`. Five rocks would be five of each, and twenty
would be twenty of each. A list holds them all in one field.

In this chapter the game keeps its rocks in a list, and you meet the
function that does something with every item of a list. It is the first
chapter of Part 3, which is about programs that work with many things at
once.

This is the game the chapter builds: the game of
[chapter 17](/book/change-the-game/) with five rocks that fall. Press
**Play**, click the picture, and fly the ship with the arrow keys. The
star, the score and the walls work as before. Catch the star while the
rocks fall.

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

Start from the program in the editor below. It is the game you finished
in [chapter 17](/book/change-the-game/#into-the-game): the ship, the star,
the score and the walls, with no rocks yet. Press **Play**, click the
picture, and fly the ship. The rest of this chapter changes this program,
step by step, into the one above.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    star:  Star
    score: Int
end

fn main()
    start = Game{ship: Ship{x: -120, y: -60, speed: 4}, star: Star{x: 100, y: 60}, score: 0}

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    moved = {..game, ship: kept_in(steered(game.ship, input))}

    if has_caught(moved) then scored(moved) else moved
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
        Ship.draw(game.ship),
        draw_score(game.score),
    ]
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

## Five rocks, one field

The rocks come in two steps. At the first step they stand still, and
later in this chapter they fall.

### A list in the state

`Rock` is a struct in `space.nomi`, beside `Star`. It has an `x` and a
`y`, as `Star` does, and its own `draw`, which makes a brown circle. Open
`space.nomi`, the second tab, and add `Rock` below `Star`'s `impl`, above
`sky`:

```nomi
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
```

Press **Play**: the game is the same, because nothing uses `Rock` yet.

`Game`, in `main.nomi`, gets a fourth field, `rocks`. Its type is
`List<Rock>`, a list of rocks. You have written lists since
[chapter 3](/book/many-shapes/), with square brackets and commas. Those
were lists of pictures. A list can hold values of any type, as long as
every item has the same type. Change `Game` to this:

```nomi
struct Game
    ship:  Ship
    star:  Star
    score: Int
    rocks: List<Rock>
end
```

The field names `Rock`, so the import at the top of `main.nomi` names it
too, beside `Ship` and `Star`. Change the import to this:

```nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Rock, Ship, Star}
end
```

The program has an error until the next step: `main` makes a `Game` with
no `rocks`.

`main` writes the five rocks into a list, one on each line, and names it
`all_rocks`. Then it puts that list in the game as `rocks`. Change `main`
to this:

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
        ship:  Ship{x: -120, y: -60, speed: 4},
        star:  Star{x: 100, y: 60},
        score: 0,
        rocks: all_rocks,
    }

    canvas.run(start, step, scene)
end
```

Press **Play**. The game holds five rocks now, but you see none of them,
because `scene` does not draw them yet.

### Something for each rock

`scene` needs a picture of every rock. `draw_rocks`, a new function, makes
it in three steps. Add it to `main.nomi`, below `scene`:

```nomi
fn draw_rocks(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(Rock.draw)
    |> Iter.to_list()
    |> picture.group()
end
```

- `Iter.map(Rock.draw)` calls `Rock.draw` once for each rock and hands on
  the five pictures, in the same order. `Rock.draw` has no parentheses
  after it, because you are not calling it. You are handing it to
  `Iter.map`, which calls it, as you handed `scene` to `canvas.animate` in
  [chapter 8](/book/time-is-a-number/#handing-over-a-function).
- `Iter.to_list()` collects those pictures into a list, because `Iter.map`
  hands its results on one at a time and `picture.group` takes a list.
  Chapter 22 says more about this step.
- `picture.group()` makes one picture of the list, as it has since
  [chapter 3](/book/many-shapes/).

`Iter` is short for "iterate", which means to go through things one
after another. Its functions work through a list an item at a time, and
`map` is the one you will use most.

Press **Play**: still no rocks, because nothing calls `draw_rocks` yet.

`scene` calls `draw_rocks` after the star and before the ship, so the
ship flies in front of the rocks. Change `scene` to this:

```nomi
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
```

Press **Play**. Five brown rocks stand in the sky, and the ship flies in
front of them.

Nothing in `draw_rocks` says five. It works for one rock, for fifty, and
for none. Nothing in `step` changes at this step, so the rocks stand
still.

## Change it

Your program should now match this one, with the rocks standing still. If
yours does not run, go on with this one. Make these changes, and press
**Play** after each.

1. In `main`, add a sixth rock to the list: `Rock{x: -110, y: 40},` on a
   line of its own. Nothing else has to change.
2. Take out every rock but one. The program still runs.
3. In `space.nomi`, the second tab, change `.Brown` in `Rock.draw` to
   `.Orange`. Every rock changes, because `Iter.map` calls the same
   function for each of them.
4. Take the `|> Iter.to_list()` line out of `draw_rocks`. The message
   says that `picture.group` takes a `List<Picture>` and the pipe passes
   an `Iter<Picture>`, and its help line gives the fix. Put the line
   back.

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
    moved = {..game, ship: kept_in(steered(game.ship, input))}

    if has_caught(moved) then scored(moved) else moved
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
-->

## Any list, any function

`Iter.map` is not only for rocks. In chapters 6 and 7 a row of trees was
a list with one call to `tree` for each place. The program below starts
from a list of the places and maps `tree` over it.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [-120, 0, 120]
    |> Iter.map(tree)
    |> Iter.to_list()
    |> picture.group()
    |> canvas.show()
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
Save
Move{x: -120.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 0.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
Save
Move{x: 120.0, y: -30.0}
Rectangle{width: 20.0, height: 60.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Save
Move{x: 0.0, y: 55.0}
Circle{radius: 35.0, fill: Paint{red: 0, green: 128, blue: 0}, outline: None}
Restore
Restore
-->

Numbers go in and pictures come out. The items `Iter.map` hands on can
have a different type from the items it was given. What has to fit is the
function: it takes one item of the list as its input.

Add a fourth number to the list and press **Run**. A fourth tree
appears.

## Predict it

This program draws nothing. It maps `double` over a list of numbers,
then prints the result and the list it started from. Decide what the two
lines print, then press **Show me**.

```nomi-run predict
fn main()
    numbers = [1, 2, 3]

    doubles =
        numbers
        |> Iter.map(double)
        |> Iter.to_list()

    dbg doubles
    dbg numbers
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
dbg line 9: doubles = [2, 4, 6]
dbg line 10: numbers = [1, 2, 3]
-->

`doubles` is `[2, 4, 6]`: each number went through `double`. `numbers` is
still `[1, 2, 3]`. `Iter.map` makes new values and leaves the list it was
given alone, as a changed copy of a struct leaves the struct alone.

## Rocks that fall

A game changes because `step` makes a new state from the old one each
tick. A list in the state changes the same way: `step` makes a new list
from the old one, and `Iter.map` is how.

Start from the standing rocks, the program of [Change it](#change-it)
without your changes, in the editor below.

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
    moved = {..game, ship: kept_in(steered(game.ship, input))}

    if has_caught(moved) then scored(moved) else moved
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
-->

`fallen` makes the next rock from one rock: two lower, or back at the top
once it is below the bottom edge. It is a rule about one rock and knows
nothing about lists. Add it to `main.nomi`, below `step`:

```nomi
fn fallen(rock: Rock) -> Rock
    if rock.y < -160 then
        {..rock, y: 160}
    else
        {..rock, y: rock.y - 2}
    end
end
```

Press **Play**: the rocks still stand, because nothing calls `fallen` yet.

`all_fallen` maps `fallen` over the rocks and collects the results into
a list, because the `rocks` field is a `List<Rock>`. Add it below `step`,
above `fallen`:

```nomi
fn all_fallen(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(fallen)
    |> Iter.to_list()
end
```

The rocks still stand when you press **Play**, because nothing calls
`all_fallen` yet.

`step` puts that list into the moved game, beside the steered ship. Its
first line is the one that changes. Change `step` to this:

```nomi
fn step(game: Game, input: Input) -> Game
    moved = {..game, ship: kept_in(steered(game.ship, input)), rocks: all_fallen(game.rocks)}

    if has_caught(moved) then scored(moved) else moved
end
```

Press **Play**. The rocks fall, and each one that leaves the bottom comes
back at the top.

The program maps over its rocks twice each tick. In `scene` it makes
pictures from rocks. In `step` it makes rocks from rocks.

Your program should now match this one, the one from the top of the
chapter. If yours does not run, go on with this one. Press **Play**, and
catch the star while the rocks fall.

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

For now a rock passes through the ship and nothing happens, and chapters
20 and 21 change that.

## Your turn

### Ten to the right

`all_nudged` should hand back the rocks it was given, each moved 10 to
the right. `nudged` moves one rock and is already written. `all_nudged`
hands the list back as it was. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Rock

fn all_nudged(rocks: List<Rock>) -> List<Rock>
    rocks
end

fn nudged(rock: Rock) -> Rock
    {..rock, x: rock.x + 10}
end

// The checks below run when you press Check. You don't need to change them.
test "two rocks both move 10 to the right"
    rocks = [Rock{x: 0, y: 0}, Rock{x: 50, y: 20}]

    assert all_nudged(rocks) == [Rock{x: 10, y: 0}, Rock{x: 60, y: 20}]
end

test "one rock moves"
    assert all_nudged([Rock{x: -5, y: 7}]) == [Rock{x: 5, y: 7}]
end

test "no rocks stay no rocks"
    assert all_nudged([]) == []
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

```nomi-hint
Iter.map(nudged) calls nudged once for each rock.
```

```nomi-hint
Pipe rocks into Iter.map(nudged), and then into Iter.to_list().
```

```nomi-solution
// FILE: main.nomi
import space.Rock

fn all_nudged(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(nudged)
    |> Iter.to_list()
end

fn nudged(rock: Rock) -> Rock
    {..rock, x: rock.x + 10}
end

// The checks below run when you press Check. You don't need to change them.
test "two rocks both move 10 to the right"
    rocks = [Rock{x: 0, y: 0}, Rock{x: 50, y: 20}]

    assert all_nudged(rocks) == [Rock{x: 10, y: 0}, Rock{x: 60, y: 20}]
end

test "one rock moves"
    assert all_nudged([Rock{x: -5, y: 7}]) == [Rock{x: 5, y: 7}]
end

test "no rocks stay no rocks"
    assert all_nudged([]) == []
end

// FILE: space.nomi
struct Rock
    x: Float
    y: Float
end
```

### A shadow for each rock

`shadow` is written: it makes a small gray circle at the bottom of the
picture, under one rock. Nothing calls it yet. In the goal there is a
shadow under every rock. Write a function that makes one picture of the
shadows from a list of rocks, and call it in `scene`, before the rocks.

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

fn shadow(rock: Rock) -> Picture
    picture.circle(10)
    |> picture.fill(.Gray)
    |> picture.move(rock.x, -140)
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

```nomi-hint
It looks like draw_rocks, with shadow in place of Rock.draw: pipe rocks into Iter.map(shadow), then Iter.to_list(), then picture.group().
```

```nomi-hint
In scene, add a call to it with game.rocks to the list, right before draw_rocks(game.rocks).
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
        draw_shadows(game.rocks),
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

fn draw_shadows(rocks: List<Rock>) -> Picture
    rocks
    |> Iter.map(shadow)
    |> Iter.to_list()
    |> picture.group()
end

fn shadow(rock: Rock) -> Picture
    picture.circle(10)
    |> picture.fill(.Gray)
    |> picture.move(rock.x, -140)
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
Move{x: -150.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -75.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 0.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 75.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 150.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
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
Move{x: -150.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -75.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 0.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 75.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: 150.0, y: -140.0}
Circle{radius: 10.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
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

### Rocks from the side

`step` moves the rocks with `all_slid`, which maps `slid` over the
list. `slid` hands its rock back as it was, so the rocks stand still. In
the goal each rock moves 3 to the right every tick, and one that goes past
the right edge, where `x` is more than 200, comes back at the left edge.
Change only `slid`: the list code stays as it is, because `Iter.map` does
not care what the rule is.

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
    moved = {..game, ship: kept_in(steered(game.ship, input)), rocks: all_slid(game.rocks)}

    if has_caught(moved) then scored(moved) else moved
end

fn all_slid(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(slid)
    |> Iter.to_list()
end

fn slid(rock: Rock) -> Rock
    rock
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
-->

```nomi-hint
Write slid the way fallen was written earlier in the chapter: an if that checks the rock, with x in place of y.
```

```nomi-hint
If rock.x > 200, hand back {..rock, x: -200}. Otherwise hand back {..rock, x: rock.x + 3}.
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
    moved = {..game, ship: kept_in(steered(game.ship, input)), rocks: all_slid(game.rocks)}

    if has_caught(moved) then scored(moved) else moved
end

fn all_slid(rocks: List<Rock>) -> List<Rock>
    rocks
    |> Iter.map(slid)
    |> Iter.to_list()
end

fn slid(rock: Rock) -> Rock
    if rock.x > 200 then
        {..rock, x: -200}
    else
        {..rock, x: rock.x + 3}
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
Move{x: -60.0, y: 140.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 15.0, y: 90.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 90.0, y: 120.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 165.0, y: 70.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -164.0, y: 100.0}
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

## What you learned

- A list can hold structs. Its type names what is in it: `List<Rock>`.
- A list can be a field of the state, so one field holds every rock.
- `Iter.map` calls a function once for each item of a list and hands on
  the results, in the same order.
- A function handed to another function is written by its name, with no
  parentheses.
- `Iter.to_list` collects what `Iter.map` hands on into a list.
- `Iter.map` makes new values. The list it was given stays as it was.
- A program written with `Iter.map` does not say how many items there
  are.

Next: [A function with no name](/book/a-function-with-no-name/), where the
rocks follow the ship.
