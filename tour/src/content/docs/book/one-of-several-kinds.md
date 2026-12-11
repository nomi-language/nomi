---
title: "23. One of several kinds"
description: "Learn Programming with Nomi, chapter 23: declare an enum for the kinds of star, and write a case with one arm for each kind, so gold, silver and emerald stars have their own colors and points."
---

Every star in the game is yellow and worth one point. In this chapter a
star is one of several kinds, and each kind has its own color and its own
points. You write the list of kinds yourself, and Nomi checks that you
never leave one out.

Start with the program below. It is the game you finished in
[chapter 22](/book/lists-from-numbers/). Press **Play**, click the
picture, and fly the ship with the arrow keys. In this chapter you change
this program, step by step, until silver, gold and emerald stars take
turns in the sky. The changes are in both files, `main.nomi` and
`space.nomi`.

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
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 60.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 110.0, y: 120.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -60.0, y: 180.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 70.0, y: 240.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -100.0, y: 300.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 30.0, y: 360.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -140.0, y: 420.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -10.0, y: 480.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 120.0, y: 540.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -50.0, y: 600.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 80.0, y: 660.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -90.0, y: 720.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 40.0, y: 780.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -130.0, y: 840.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 900.0}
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
Text{words: "Crashes: 0 of 5", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: -33.961580808530385, y: 30.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 77.88836414038009, y: 90.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -60.3, y: 150.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 70.0, y: 210.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -100.0, y: 270.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 30.0, y: 330.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -140.0, y: 390.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -10.0, y: 450.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 120.0, y: 510.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -50.0, y: 570.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 80.0, y: 630.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -90.0, y: 690.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 40.0, y: 750.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: -130.0, y: 810.0}
Circle{radius: 14.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 0.0, y: 870.0}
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
Text{words: "Crashes: 0 of 5", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
reads input
-->

## Kinds of star

### A silver star

A star is gold or it is silver, and never anything else. You could keep
that in a text, `"gold"` or `"silver"`, but a text can hold any words at
all. An **enum** is a type whose values you list, every one. Add this to
`space.nomi`, above `Star`:

```nomi
enum Kind
    Gold
    Silver
end
```

`Kind` is a new type with two values, `Gold` and `Silver`. A value of
`Kind` is one of those two, the way a `Bool` is `true` or `false`.

A star now has a kind. Add a `kind` field to `Star`, below `y`, so that
its fields read:

```nomi
struct Star
    x:    Float
    y:    Float
    kind: Kind
```

The star's color comes from its kind. A `case` looks at a value and has
one line, an **arm**, for each thing the value can be. `color` is a
function that belongs to `Kind`, so it goes inside `enum Kind`, after
the values and a blank line, as a struct's functions go after its fields.
Change `Kind` to this:

```nomi
enum Kind
    Gold
    Silver

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold   -> .Yellow
            .Silver -> .Gray
        end
    end
end
```

- `case kind` says which value to look at.
- Each arm is a value of the enum with a dot in front, then `->`, then
  what the `case` gives back for it. For a gold star that is `.Yellow`,
  and for a silver one `.Gray`.
- The `case` ends with `end`. Like `if`, it hands back a value, and here
  that value is what `color` returns.

`Star.draw` filled every star with `.Yellow`. It can ask `Kind.color`
now. `next_star` makes each new star, so it needs a kind too, and it
belongs to `Star`: take it out of `main.nomi` and write it inside
`struct Star`, where its name is `next`. For now the new star takes the
kind of the old one. Change `Star` to this:

```nomi
struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: star.kind,
        }
    end
end
```

Now the other file. In `main.nomi`, the star `main` starts with needs a
kind. Change its line to this:

```nomi
        star:        Star{x: 100, y: 60, kind: .Silver},
```

`scored` called `next_star`, which is gone from `main.nomi`. Change it to
call `Star.next`:

```nomi
fn scored(game: Game) -> Game
    {..game, star: Star.next(game.star), score: game.score + 1}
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
        star:        Star{x: 100, y: 60, kind: .Silver},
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
    {..game, star: Star.next(game.star), score: game.score + 1}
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

enum Kind
    Gold
    Silver

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold   -> .Yellow
            .Silver -> .Gray
        end
    end
end

struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: star.kind,
        }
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

Press **Play**. The star is gray: it is a silver star, and so is every
star after it. In `main`, change `.Silver` to `.Gold` and press **Play**.
The star is yellow. Put `.Silver` back.

### Taking turns

After a silver star should come a gold one, and after a gold star a
silver one. That is a function from a kind to a kind, and a `case` can
hand back a `Kind` as well as it hands back a color. In `space.nomi`,
add `after` to `Kind`, so that it reads:

```nomi
enum Kind
    Gold
    Silver

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold   -> .Yellow
            .Silver -> .Gray
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver -> .Gold
            .Gold   -> .Silver
        end
    end
end
```

In `Star`, change the `kind` line of `next`, so that the function
reads:

```nomi
fn next(star: Star) -> Star
    Star{
        x:    Float.remainder(star.x + 280, 300) - 150,
        y:    Float.remainder(star.y + 190, 200) - 100,
        kind: Kind.after(star.kind),
    }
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
        star:        Star{x: 100, y: 60, kind: .Silver},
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
    {..game, star: Star.next(game.star), score: game.score + 1}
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

enum Kind
    Gold
    Silver

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold   -> .Yellow
            .Silver -> .Gray
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver -> .Gold
            .Gold   -> .Silver
        end
    end
end

struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: Kind.after(star.kind),
        }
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

Press **Play**, click the picture, and catch stars. The first is silver,
the next gold, then silver again.

### Worth more

A gold star should be worth more than a silver one. `points` is one more
`case`. Add it to `Kind`, below `after`:

```nomi
fn points(kind: Kind) -> Int
    case kind
        .Silver -> 1
        .Gold   -> 3
    end
end
```

`scored` added 1 for every star, and it can ask `Kind.points` instead.
That puts the name `Kind` in `main.nomi`, so the import has to name it.
Change the import at the top of `main.nomi` to this:

```nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
end
```

Then change `scored` to add the points of the star that was caught:

```nomi
fn scored(game: Game) -> Game
    {..game, star: Star.next(game.star), score: game.score + Kind.points(game.star.kind)}
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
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
        star:        Star{x: 100, y: 60, kind: .Silver},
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
    {..game, star: Star.next(game.star), score: game.score + Kind.points(game.star.kind)}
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

enum Kind
    Gold
    Silver

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold   -> .Yellow
            .Silver -> .Gray
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver -> .Gold
            .Gold   -> .Silver
        end
    end

    fn points(kind: Kind) -> Int
        case kind
            .Silver -> 1
            .Gold   -> 3
        end
    end
end

struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: Kind.after(star.kind),
        }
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

Press **Play** and catch stars. The score goes 1, 4, 5, 8: one for each
silver star and three for each gold one.

### A third kind

Now add an emerald star, green and worth five. Start with the values. In
`space.nomi`, add `Emerald` to `Kind`, below `Silver`, so that its
values read:

```nomi
enum Kind
    Gold
    Silver
    Emerald
```

Press **Play**. The program does not run. The error says "non-exhaustive
case on Kind: missing Emerald", once for each `case` you wrote, with the
line of each. Non-exhaustive means the `case` does not have an arm for
every value.

That error is the reason to use an enum. You changed one line, and Nomi
found every place that has to change with it. None of them can be
forgotten.

Give each `case` its new arm. All three are in `Kind`, right under its
values. An emerald star is green, it comes after a gold one, and a
silver star comes after it. Change `Kind` to this:

```nomi
enum Kind
    Gold
    Silver
    Emerald

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold    -> .Yellow
            .Silver  -> .Gray
            .Emerald -> .Green
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver  -> .Gold
            .Gold    -> .Emerald
            .Emerald -> .Silver
        end
    end

    fn points(kind: Kind) -> Int
        case kind
            .Silver  -> 1
            .Gold    -> 3
            .Emerald -> 5
        end
    end
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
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
        star:        Star{x: 100, y: 60, kind: .Silver},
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
    {..game, star: Star.next(game.star), score: game.score + Kind.points(game.star.kind)}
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

enum Kind
    Gold
    Silver
    Emerald

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold    -> .Yellow
            .Silver  -> .Gray
            .Emerald -> .Green
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver  -> .Gold
            .Gold    -> .Emerald
            .Emerald -> .Silver
        end
    end

    fn points(kind: Kind) -> Int
        case kind
            .Silver  -> 1
            .Gold    -> 3
            .Emerald -> 5
        end
    end
end

struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: Kind.after(star.kind),
        }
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

Press **Play** and catch stars: silver, gold, emerald, and silver again.
The score goes 1, 4, 9, 10.

## Change it

Make these changes to your program, and press **Play** after each.

1. In `points`, change 3 to 10. A gold star is worth more than an emerald
   one. Put 3 back.
2. In `main`, change `.Silver` to `.Emerald`. The first star is green,
   and the one after it is silver. Put `.Silver` back.
3. In `after`, change the last arm to `.Emerald -> .Emerald`. Once the
   star is an emerald, every star after it is one too. Put `.Silver`
   back.
4. In `color`, change `.Gray` to `.White`. Silver stars are white.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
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
        star:        Star{x: 100, y: 60, kind: .Silver},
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
    {..game, star: Star.next(game.star), score: game.score + Kind.points(game.star.kind)}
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

enum Kind
    Gold
    Silver
    Emerald

    fn color(kind: Kind) -> picture.Color
        case kind
            .Gold    -> .Yellow
            .Silver  -> .Gray
            .Emerald -> .Green
        end
    end

    fn after(kind: Kind) -> Kind
        case kind
            .Silver  -> .Gold
            .Gold    -> .Emerald
            .Emerald -> .Silver
        end
    end

    fn points(kind: Kind) -> Int
        case kind
            .Silver  -> 1
            .Gold    -> 3
            .Emerald -> 5
        end
    end
end

struct Star
    x:    Float
    y:    Float
    kind: Kind

    fn draw(star: Star) -> Picture
        picture.circle(8)
        |> picture.fill(Kind.color(star.kind))
        |> picture.move(star.x, star.y)
    end

    fn next(star: Star) -> Star
        Star{
            x:    Float.remainder(star.x + 280, 300) - 150,
            y:    Float.remainder(star.y + 190, 200) - 100,
            kind: Kind.after(star.kind),
        }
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

## Enums you have used

`.Yellow` and `.Gray` are values of an enum too. Its name is `Color`, and
it lists the colors from [chapter 2](/book/color-and-place/). `.ArrowLeft`
in `steered` is a value of the enum `Key`. Both are declared in Nomi's
library the way you declared `Kind`.

The dot is short for the whole name. `.Gold` is `Kind.Gold`, and Nomi
lets you leave `Kind` out wherever it already knows which enum is meant.
`Kind.points` takes a `Kind`, so in `Kind.points(.Gold)` the dot is
enough.

A text would not have been checked this way. This program has a silver
star spelled wrong:

```nomi-run error
enum Kind
    Gold
    Silver
end

fn main()
    dbg points(.Sliver)
end

fn points(kind: Kind) -> Int
    case kind
        .Gold   -> 3
        .Silver -> 1
    end
end
```
<!-- expect
main.nomi:7:16: no variant 'Sliver' on enum Kind
main.nomi:7:16: help: did you mean 'Silver'?
-->

The program does not run. The error names the word and offers the one
you meant. Had the kind been
the text `"sliver"`, the program would have run, and nothing would have
said that no star is ever a sliver.

## Predict it

This program draws nothing. Decide what the five lines print, then press
**Show me**.

```nomi-run predict
enum Size
    Small
    Medium
    Large
end

fn main()
    dbg price(.Small)
    dbg price(.Large)
    dbg price(bigger(.Small))
    dbg price(bigger(bigger(.Small)))
    dbg price(bigger(.Large))
end

fn price(size: Size) -> Int
    case size
        .Small  -> 2
        .Medium -> 3
        .Large  -> 4
    end
end

fn bigger(size: Size) -> Size
    case size
        .Small  -> .Medium
        .Medium -> .Large
        .Large  -> .Large
    end
end
```
<!-- expect
dbg line 8: price(.Small) = 2
dbg line 9: price(.Large) = 4
dbg line 10: price(bigger(.Small)) = 3
dbg line 11: price(bigger(bigger(.Small))) = 4
dbg line 12: price(bigger(.Large)) = 4
-->

`bigger(.Small)` is `.Medium`, so the third line prints the price of a
medium, 3. Two calls of `bigger` reach `.Large`. The last arm of `bigger`
hands a large back as it is, since nothing is bigger, so the last line
prints 4 again.

## Your turn

### Coins

`cents` should say what a coin is worth: 1 for a penny, 5 for a nickel
and 10 for a dime. One arm is wrong. Fix it until all three tests pass.

```nomi-run lesson
enum Coin
    Penny
    Nickel
    Dime
end

fn cents(coin: Coin) -> Int
    case coin
        .Penny  -> 1
        .Nickel -> 5
        .Dime   -> 5
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a penny"
    assert cents(.Penny) == 1
end

test "a nickel"
    assert cents(.Nickel) == 5
end

test "a dime"
    assert cents(.Dime) == 10
end
```

```nomi-hint
Which test fails? Find the arm for that coin.
```

```nomi-hint
The arm for a dime hands back 5. A dime is worth 10.
```

```nomi-solution
enum Coin
    Penny
    Nickel
    Dime
end

fn cents(coin: Coin) -> Int
    case coin
        .Penny  -> 1
        .Nickel -> 5
        .Dime   -> 10
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a penny"
    assert cents(.Penny) == 1
end

test "a nickel"
    assert cents(.Nickel) == 5
end

test "a dime"
    assert cents(.Dime) == 10
end
```

### Seasons

`after` should hand back the season that comes next, and spring comes
after winter. `name` is right. Fix `after` until all three tests pass.

```nomi-run lesson
enum Season
    Spring
    Summer
    Fall
    Winter
end

fn after(season: Season) -> Season
    case season
        .Spring -> .Summer
        .Summer -> .Fall
        .Fall   -> .Winter
        .Winter -> .Winter
    end
end

fn name(season: Season) -> String
    case season
        .Spring -> "spring"
        .Summer -> "summer"
        .Fall   -> "fall"
        .Winter -> "winter"
    end
end

// The checks below run when you press Check. You don't need to change them.
test "after spring"
    assert name(after(.Spring)) == "summer"
end

test "after fall"
    assert name(after(.Fall)) == "winter"
end

test "after winter"
    assert name(after(.Winter)) == "spring"
end
```

```nomi-hint
The failing test asks what comes after winter. What does the last arm of after hand back?
```

```nomi-hint
Change the last arm of after to .Winter -> .Spring.
```

```nomi-solution
enum Season
    Spring
    Summer
    Fall
    Winter
end

fn after(season: Season) -> Season
    case season
        .Spring -> .Summer
        .Summer -> .Fall
        .Fall   -> .Winter
        .Winter -> .Spring
    end
end

fn name(season: Season) -> String
    case season
        .Spring -> "spring"
        .Summer -> "summer"
        .Fall   -> "fall"
        .Winter -> "winter"
    end
end

// The checks below run when you press Check. You don't need to change them.
test "after spring"
    assert name(after(.Spring)) == "summer"
end

test "after fall"
    assert name(after(.Fall)) == "winter"
end

test "after winter"
    assert name(after(.Winter)) == "spring"
end
```

### Three lamps

A traffic light has three lamps: red for stop, yellow for wait and green
for go. This program draws all three, and two of them are gray. Change
`color` until your picture matches the goal.

```nomi-run lesson
import
    std::canvas
    std::picture
end

enum Light
    Stop
    Wait
    Go
end

fn main()
    [lamp(.Stop, 60), lamp(.Wait, 0), lamp(.Go, -60)]
    |> picture.group()
    |> canvas.show()
end

fn lamp(light: Light, y: Float) -> picture.Picture
    picture.circle(25)
    |> picture.fill(color(light))
    |> picture.move(0, y)
end

fn color(light: Light) -> picture.Color
    case light
        .Stop -> .Red
        .Wait -> .Gray
        .Go   -> .Gray
    end
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 60.0}
Circle{radius: 25.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Circle{radius: 25.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Circle{radius: 25.0, fill: Some(Paint{red: 128, green: 128, blue: 128}), outline: None}
Restore
-->

```nomi-hint
color has one arm for each lamp. Which two arms hand back .Gray?
```

```nomi-hint
The arm for .Wait should hand back .Yellow, and the arm for .Go should hand back .Green.
```

```nomi-solution
import
    std::canvas
    std::picture
end

enum Light
    Stop
    Wait
    Go
end

fn main()
    [lamp(.Stop, 60), lamp(.Wait, 0), lamp(.Go, -60)]
    |> picture.group()
    |> canvas.show()
end

fn lamp(light: Light, y: Float) -> picture.Picture
    picture.circle(25)
    |> picture.fill(color(light))
    |> picture.move(0, y)
end

fn color(light: Light) -> picture.Color
    case light
        .Stop -> .Red
        .Wait -> .Yellow
        .Go   -> .Green
    end
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 60.0}
Circle{radius: 25.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Circle{radius: 25.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: -60.0}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
-->

## What you learned

- An **enum** is a type whose values you list. `Kind` is `Gold`, `Silver`
  or `Emerald`, and nothing else.
- A value of an enum is written with a dot, `.Gold`, where Nomi knows
  which enum is meant. The whole name is `Kind.Gold`.
- A `case` looks at a value and has one arm for each thing it can be.
  It hands back a value, as `if` does.
- An enum holds the functions that belong to it after its values, as a
  struct holds them after its fields: `Kind.color`, `Kind.points`.
- A `case` over an enum must have an arm for every value. Add a value to
  the enum, and Nomi points at every `case` that needs a new arm.
- A wrong name, such as `.Sliver`, is an error before the program runs.
  A wrong text is not.
- `Color` and `Key` are enums from Nomi's library.

Next: [Text is data too](/book/text-is-data-too/), where the score
becomes a line from a scoreboard.
