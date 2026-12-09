---
title: "24. Text is data too"
description: "Learn Programming with Nomi, chapter 24: text is a value a program can measure, change and line up, with String functions, and a program can print text without drawing a picture."
---

The game shows its score as the words "Score: 0". In this chapter the
score becomes a line from a scoreboard, with the player's name in
capitals, dots, and the score at the right: `ADA........3`. The program
makes that line itself, from a name and a number. Text is a value like
any other, and Nomi has functions that measure it, change it and line it
up.

Start with the program below. It is the game you finished in
[chapter 23](/book/one-of-several-kinds/). Press **Play**, click the
picture, and fly the ship with the arrow keys. In this chapter you change
this program, step by step, until the scoreboard line is at the top of
the sky. Every change is in `main.nomi`.

```nomi-run build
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 8.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -20.0, y: 60.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 110.0, y: 120.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -60.0, y: 180.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 70.0, y: 240.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -100.0, y: 300.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 30.0, y: 360.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -140.0, y: 420.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -10.0, y: 480.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 120.0, y: 540.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -50.0, y: 600.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 80.0, y: 660.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -90.0, y: 720.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 40.0, y: 780.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -130.0, y: 840.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 0.0, y: 900.0}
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
Circle{radius: 8.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
Save
Move{x: -33.961580808530385, y: 30.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 77.88836414038009, y: 90.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -60.3, y: 150.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 70.0, y: 210.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -100.0, y: 270.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 30.0, y: 330.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -140.0, y: 390.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -10.0, y: 450.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 120.0, y: 510.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -50.0, y: 570.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 80.0, y: 630.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -90.0, y: 690.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 40.0, y: 750.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: -130.0, y: 810.0}
Circle{radius: 14.0, fill: Paint{red: 165, green: 42, blue: 42}, outline: None}
Restore
Save
Move{x: 0.0, y: 870.0}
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

## A line for the scoreboard

### A name in the game

A scoreboard says who played. The game has no way to ask, so the name is
written in the program, and it is part of the state like the score.
`Game` gets a seventh field, `player`, and its type is `String`, the type
of text from [chapter 4](/book/words/). Change `Game` to this:

```nomi
struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
end
```

`main` makes the first game, so it gives the player a name. Change
`start` in `main` to this:

```nomi
    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
        player:      "ada",
    }
```

The words on the screen come from one function. `line` takes the name and
the score and hands back the text to show. It makes a `String` and draws
nothing. Add it below `draw_score`:

```nomi
fn line(player: String, score: Int) -> String
    "${player} ${score}"
end
```

`draw_score` draws whatever `line` hands back. It needs the name as well
as the score now, so it takes the whole game. Change `draw_score` to
this:

```nomi
fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end
```

`scene` handed `draw_score` the score. Change that line of `scene` to
hand it the game:

```nomi
        draw_score(game),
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
    player:      String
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
        player:      "ada",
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
        draw_score(game),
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

fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn line(player: String, score: Int) -> String
    "${player} ${score}"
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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

Press **Play**. The top of the sky says "ada 0", and the number goes up
as you catch stars.

### In capitals

A scoreboard shouts. `String.uppercase` takes a text and hands back the
same text in capital letters. Change `line` to this:

```nomi
fn line(player: String, score: Int) -> String
    "${String.uppercase(player)} ${score}"
end
```

`String.uppercase(player)` is a call like any other, written inside the
`${}`. `String` is the type's name, as `Float` is in `Float.remainder`,
and the functions that work on text are in it.

`player` itself has not changed. It is still "ada". `String.uppercase`
made a new text, the way `Rock.fallen` makes a new rock.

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
    player:      String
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
        player:      "ada",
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
        draw_score(game),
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

fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn line(player: String, score: Int) -> String
    "${String.uppercase(player)} ${score}"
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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

Press **Play**. The line says "ADA 0".

### A tidy name

People type names carelessly. In `main`, change the name to one with
spaces around it:

```nomi
        player:      "  ada ",
```

Press **Play**. The line starts too far to the right, because the spaces
are part of the text. `String.trim` takes away the spaces at both ends of
a text. `line` now does two things to the name, one after the other, and
that is a pipeline: the text goes in at the top and comes out trimmed and
in capitals. Change `line` to this:

```nomi
fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()

    "${name} ${score}"
end
```

A pipeline carried a list of rocks through `Iter.filter` and `Iter.map`.
This one carries a text. Each stage takes the text from the stage before
and hands on a new one.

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
    player:      String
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
        player:      "  ada ",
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
        draw_score(game),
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

fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()

    "${name} ${score}"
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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

Press **Play**. The line says "ADA 0" again, whatever spaces the name has
around it.

### Lining up

On a real scoreboard every line is the same width. The names start at the
left, the scores end at the right, and dots fill the gap.

`String.pad_end` makes a text longer by adding to its end. It takes the
text, the width to reach, and what to fill with. `String.pad_start` adds
to the start instead. Change `line` to this:

```nomi
fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()
        |> String.pad_end(8, ".")

    points = String.pad_start("${score}", 4, ".")

    "${name}${points}"
end
```

- `String.pad_end(8, ".")` is the third stage of the pipeline. "ADA" is 3
  letters, so it gets 5 dots and becomes "ADA.....", 8 wide.
- `"${score}"` is the score as text. `String.pad_start` puts dots in
  front of it until it is 4 wide: "...0" for 0, and "..12" for 12.
- The last line joins the two, with no space between.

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
    player:      String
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
        player:      "  ada ",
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
        draw_score(game),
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

fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()
        |> String.pad_end(8, ".")

    points = String.pad_start("${score}", 4, ".")

    "${name}${points}"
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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

Press **Play** and catch stars. The line is "ADA........0", then
"ADA........1", "ADA........4" and "ADA........9". Catch one more and the
score is 10: "ADA.......10". One dot made room for the second digit, and
the line is 12 letters long every time.

## Change it

Make these changes to your program, and press **Play** after each.

1. In `main`, change the name to `"grace"`. The line has two dots fewer
   after the name, and it is still 12 letters long.
2. In `line`, change both `"."` to `"-"`. The line is filled with dashes.
   Put the dots back.
3. In `line`, change `String.uppercase()` to `String.lowercase()`. The
   name is in small letters, even if you type it in capitals in `main`.
   Put `String.uppercase()` back.
4. In `main`, change the name to `"christopher"`. The name is longer than
   8, and `String.pad_end` never makes a text shorter, so this line is
   longer than the others. Add a stage `|> String.take(8)` above the
   `String.pad_end` stage. `String.take` keeps the first 8 letters, and
   the line is 12 letters long again.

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
    player:      String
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
        player:      "  ada ",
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
        draw_score(game),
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

fn draw_score(game: Game) -> Picture
    picture.text(line(game.player, game.score))
    |> picture.fill(.White)
    |> picture.move(-120, 125)
end

fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()
        |> String.pad_end(8, ".")

    points = String.pad_start("${score}", 4, ".")

    "${name}${points}"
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

enum Kind
    Gold
    Silver
    Emerald
end

impl Kind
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
end

impl Star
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

## Programs that print

Every program in this book so far has drawn a picture or used `dbg` to
show a value. A program can also print text, one line after another, with
no picture at all. Most programs in the world work this way.

This program has the `line` function from your game and no game. It
prints a scoreboard.

```nomi-run
import std::io

fn main()
    io.print("TOP SCORES")
    io.print(line("ada", 12))
    io.print(line("grace", 7))
    io.print(line("  linus ", 104))
end

fn line(player: String, score: Int) -> String
    name =
        player
        |> String.trim()
        |> String.uppercase()
        |> String.pad_end(8, ".")

    points = String.pad_start("${score}", 4, ".")

    "${name}${points}"
end
```
<!-- expect
TOP SCORES
ADA.......12
GRACE......7
LINUS....104
-->

- `import std::io` brings in Nomi's file for input and output, the way
  `import std::picture` brings in the one for pictures.
- `io.print` takes a value and prints it on a line of its own. It prints
  the text and nothing else, where `dbg` also prints the line number and
  the code. `dbg` is for you while you work on a program. `io.print` is
  for whoever uses it.
- `line` is the function from the game, letter for letter. It never knew
  about the picture. It takes a name and a number and hands back a text,
  so any program can use it.

Look at the three lines. The names have 3, 5 and 5 letters and the scores
have 2, 1 and 3 digits, and every line is 12 letters long. Printed text
gives every letter the same width, so the scores end in one column.

## Text and lists

In [chapter 22](/book/lists-from-numbers/#not-only-lists) the `Iter`
functions took a text and treated its letters as items. `String` has
functions that go between a text and a list.

```nomi-run
fn main()
    kinds = "silver gold emerald"

    dbg String.length(kinds)
    dbg String.words(kinds)
    dbg Iter.count(String.words(kinds))

    titles =
        kinds
        |> String.words()
        |> Iter.map(String.capitalize)
        |> String.join(", ")

    dbg titles
end
```
<!-- expect
dbg line 4: String.length(kinds) = 19
dbg line 5: String.words(kinds) = ["silver", "gold", "emerald"]
dbg line 6: Iter.count(String.words(kinds)) = 3
dbg line 14: titles = "Silver, Gold, Emerald"
-->

- `String.length` counts the letters of a text. The two spaces count.
- `String.words` cuts a text into its words and hands back a list of
  texts. From there it is a list like any other: `Iter.count` says it has
  3 items.
- The pipeline cuts the text into words, maps `String.capitalize` over
  them, which gives each a capital first letter, and ends with
  `String.join`. `String.join` goes the other way from `String.words`: it
  takes texts and makes one text, with `", "` between each two.

## Predict it

This program draws nothing. Decide what the six lines print, then press
**Show me**.

```nomi-run predict
fn main()
    dbg String.length("star")
    dbg String.uppercase("star")
    dbg String.pad_end("star", 6, "*")
    dbg String.pad_start("7", 3, "0")
    dbg String.length(String.trim("  star  "))
    dbg String.pad_end("emerald", 4, ".")
end
```
<!-- expect
dbg line 2: String.length("star") = 4
dbg line 3: String.uppercase("star") = "STAR"
dbg line 4: String.pad_end("star", 6, "*") = "star**"
dbg line 5: String.pad_start("7", 3, "0") = "007"
dbg line 6: String.length(String.trim("  star  ")) = 4
dbg line 7: String.pad_end("emerald", 4, ".") = "emerald"
-->

"star" has 4 letters, so `String.pad_end` adds 2 stars to reach 6, and
`String.pad_start` adds 2 zeros in front of "7" to reach 3. The trimmed
text is "star", so its length is 4. "emerald" is already longer than 4,
and padding never cuts, so the last line prints it as it is.

## Your turn

### Shout

`shout` should hand back its word in capitals with an exclamation mark
after it. It adds the mark and leaves the letters as they were. Fix it
until both tests pass.

```nomi-run lesson
fn shout(word: String) -> String
    "${word}!"
end

// The checks below run when you press Check. You don't need to change them.
test "a word"
    assert shout("stop") == "STOP!"
end

test "a word with capitals already"
    assert shout("Go") == "GO!"
end
```

```nomi-hint
The text is made in a ${}. A function call can go inside one.
```

```nomi-hint
Change the body to "${String.uppercase(word)}!".
```

```nomi-solution
fn shout(word: String) -> String
    "${String.uppercase(word)}!"
end

// The checks below run when you press Check. You don't need to change them.
test "a word"
    assert shout("stop") == "STOP!"
end

test "a word with capitals already"
    assert shout("Go") == "GO!"
end
```

### A name tag

`tag` should greet a name with a capital first letter, whatever capitals
and spaces it was typed with. `String.capitalize` gives a text a capital
first letter and makes the rest small. Two tests pass. Fix `tag` until
all three do.

```nomi-run lesson
fn tag(name: String) -> String
    "Hello, ${String.capitalize(name)}"
end

// The checks below run when you press Check. You don't need to change them.
test "a tidy name"
    assert tag("ada") == "Hello, Ada"
end

test "spaces around the name"
    assert tag("  grace ") == "Hello, Grace"
end

test "all capitals"
    assert tag("LINUS") == "Hello, Linus"
end
```

```nomi-hint
The failing test has spaces around the name. Which function takes them away?
```

```nomi-hint
Trim the name before it is capitalized: a pipeline with String.trim() and then String.capitalize().
```

```nomi-solution
fn tag(name: String) -> String
    tidy =
        name
        |> String.trim()
        |> String.capitalize()

    "Hello, ${tidy}"
end

// The checks below run when you press Check. You don't need to change them.
test "a tidy name"
    assert tag("ada") == "Hello, Ada"
end

test "spaces around the name"
    assert tag("  grace ") == "Hello, Grace"
end

test "all capitals"
    assert tag("LINUS") == "Hello, Linus"
end
```

### A price list

`row` makes one line of a price list: the item, dots, and the price at
the right. Every row should be 14 wide. The rows come out too short. Fix
`row` until all three tests pass.

```nomi-run lesson
fn row(item: String, price: Int) -> String
    "${String.pad_end(item, 8, ".")}${String.pad_start("${price}", 4, ".")}"
end

// The checks below run when you press Check. You don't need to change them.
test "a short item"
    assert row("tea", 3) == "tea..........3"
end

test "a long item"
    assert row("sandwich", 12) == "sandwich....12"
end

test "every row is 14 wide"
    assert String.length(row("cake", 105)) == 14
end
```

```nomi-hint
The price is padded to 4. How wide must the item be padded for the two to make 14?
```

```nomi-hint
Change 8 to 10. Ten and four make fourteen.
```

```nomi-solution
fn row(item: String, price: Int) -> String
    "${String.pad_end(item, 10, ".")}${String.pad_start("${price}", 4, ".")}"
end

// The checks below run when you press Check. You don't need to change them.
test "a short item"
    assert row("tea", 3) == "tea..........3"
end

test "a long item"
    assert row("sandwich", 12) == "sandwich....12"
end

test "every row is 14 wide"
    assert String.length(row("cake", 105)) == 14
end
```

## What you learned

- Text is a value. A function can take a `String` and hand back a new
  one, and the text it was given does not change.
- `String.uppercase` and `String.lowercase` change the letters' case, and
  `String.capitalize` gives a text a capital first letter.
- `String.trim` takes away the spaces at both ends.
- `String.pad_end` and `String.pad_start` add to a text until it reaches
  a width, so that lines of text line up. They never make a text shorter.
- `String.length` counts the letters, and `String.take` keeps the first
  few.
- `String.words` cuts a text into a list of words, and `String.join`
  makes one text from a list.
- A text goes through a pipeline the way a list does.
- `io.print` prints a line of text. A program can print without drawing.

Next: [A table](/book/a-table/), where the game ends with the top three
scores.
