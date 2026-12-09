---
title: "25. A table"
description: "Learn Programming with Nomi, chapter 25: keep a list of records, sort it with Iter.sort_by and keep the first few with Iter.take, so the game ends with a table of the top three scores."
next: false
---

The game ends with the words "Game over". In this chapter it ends with a
table: the three best scores, best first, with yours among them if you
earned a place. The scores are a list of records, each a name and a
number, and the table is that list sorted and cut short.

Start with the program below. It is the game you finished in
[chapter 24](/book/text-is-data-too/). Press **Play**, click the picture,
and fly the ship with the arrow keys. In this chapter you change this
program, step by step, until the table is on the screen when the game
ends. Every change is in `main.nomi`.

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
Text{words: "ADA........0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Text{words: "ADA........0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Save
Move{x: 100.0, y: 125.0}
Text{words: "Crashes: 0 of 5", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

## The top three

### Scores to beat

One line of a scoreboard is a name and a score. Those two values belong
together, so they are a struct, as a rock's `x` and `y` are. Add `Entry`
to `main.nomi`, above `Game`:

```nomi
struct Entry
    player: String
    score:  Int
end
```

The board is a list of entries. `Game` gets a field for it. Change `Game`
to this:

```nomi
struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end
```

`main` makes a list of four scores from earlier games, `old_scores`, and
puts it in the board. It also sets `lives` to 1 for now, so that the game
ends at the first crash and you see the end of the game without waiting.
In `main`, change `start` to this, with `old_scores` above it:

```nomi
    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       1,
        player:      "  ada ",
        board:       old_scores,
    }
```

A list of structs with the same fields is a **table**. Each entry is a
row, and each field is a column: a column of names and a column of
scores. The rocks were a table too, with a column of `x` and a column of
`y`.

For now the end of the game only says how many scores there are. Change
`draw_over` to this:

```nomi
fn draw_over(game: Game) -> Picture
    if over?(game) then
        picture.text("Game over: ${Iter.count(game.board)} to beat")
        |> picture.fill(.White)
    else
        picture.empty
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

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       1,
        player:      "  ada ",
        board:       old_scores,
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
        picture.text("Game over: ${Iter.count(game.board)} to beat")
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

Press **Play** and let a rock hit the ship. The game stops and says
"Game over: 4 to beat".

### A row for each score

Each entry should be a line on the screen, made by `line` from
[chapter 24](/book/text-is-data-too/), and each line should be lower than
the one before. A row needs to know its place in the list for that:
0 for the first, 1 for the second. Add `draw_row` below `draw_over`:

```nomi
fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
end
```

The first row is at 40, the second at 10, the third at -20: 30 lower for
each place. `Int.to_float` turns the place into a `Float`, as it did for
`n` in `Rock.at`.

`draw_board` makes a row for every entry. Add it above `draw_row`:

```nomi
fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end
```

- `Iter.with_index()` hands on each entry with its place in the list,
  starting at 0. The two travel together as a **tuple**, written in round
  brackets: `(0, first entry)`, `(1, second entry)` and so on.
- The lambda takes a tuple, so its parameter is written as one:
  `fn (place, entry)`. That gives it both names to use.
  [Tuples](#tuples), below, says more about them.
- The rest is the pipeline of `draw_rocks`: map each item to a picture,
  collect the pictures, group them.

The words "Game over" move up to make room, and the board goes under
them. Change `draw_over` to this:

```nomi
fn draw_over(game: Game) -> Picture
    if over?(game) then
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(game.board)]
        |> picture.group()
    else
        picture.empty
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

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       1,
        player:      "  ada ",
        board:       old_scores,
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
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(game.board)]
        |> picture.group()
    else
        picture.empty
    end
end

fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end

fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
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

Press **Play** and let a rock hit the ship. The four scores are on the
screen, in the order `main` lists them: GRACE, LINUS, ALAN, EDSGER.

### Best first

A scoreboard has the best score at the top. `Iter.sort_by` puts a list in
order. It needs to know what to order the entries by, and a lambda says
so: it takes an entry and hands back the value to sort by. Add `best`
below `draw_row`:

```nomi
fn best(entries: List<Entry>) -> List<Entry>
    Iter.sort_by(entries, .Descending, fn entry -> entry.score)
end
```

- `fn entry -> entry.score` is the **key**. `Iter.sort_by` calls it with
  each entry and compares the numbers it hands back.
- `.Descending` says to go from the greatest key down. Without it the
  order is `.Ascending`, from the least up. Both are values of an enum,
  like `.Gold`.
- `Iter.sort_by` hands back a new list. `game.board` keeps its order.

In `draw_over`, hand the board to `best` before it is drawn. Change the
line with `draw_board` to this:

```nomi
        [title, draw_board(best(game.board))]
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
end

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       1,
        player:      "  ada ",
        board:       old_scores,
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
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(best(game.board))]
        |> picture.group()
    else
        picture.empty
    end
end

fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end

fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
end

fn best(entries: List<Entry>) -> List<Entry>
    Iter.sort_by(entries, .Descending, fn entry -> entry.score)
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

Press **Play** and let a rock hit the ship. The order is LINUS 12,
EDSGER 9, GRACE 7, ALAN 3.

### Only three

The table shows the top three. `Iter.take` hands on the first few items
of what it is given and drops the rest. After the sort, the first three
are the best three. Change `best` to this:

```nomi
fn best(entries: List<Entry>) -> List<Entry>
    entries
    |> Iter.sort_by(.Descending, fn entry -> entry.score)
    |> Iter.take(3)
    |> Iter.to_list()
end
```

`best` is a pipeline now: sort, then take three, then collect them into a
list. The order of the stages matters. Taking three first and sorting
after would give the first three scores `main` lists, in order, and LINUS
would be there only by luck.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
end

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       1,
        player:      "  ada ",
        board:       old_scores,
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
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(best(game.board))]
        |> picture.group()
    else
        picture.empty
    end
end

fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end

fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
end

fn best(entries: List<Entry>) -> List<Entry>
    entries
    |> Iter.sort_by(.Descending, fn entry -> entry.score)
    |> Iter.take(3)
    |> Iter.to_list()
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

Press **Play** and let a rock hit the ship. ALAN is gone from the table.

### Your score on the board

The table is missing one score: yours. An entry for this game is the
player's name and the score so far. `everyone` makes that entry and puts
it with the others. Add it below `best`:

```nomi
fn everyone(game: Game) -> List<Entry>
    mine = Entry{player: game.player, score: game.score}

    game.board
    |> Iter.concat([mine])
    |> Iter.to_list()
end
```

`Iter.concat` joins two lists end to end. The second list here has one
item, `mine`, so the result is the board with one more entry.

In `draw_over`, sort everyone. Change the line with `draw_board` to
this:

```nomi
        [title, draw_board(best(everyone(game)))]
```

Read that line from the inside out: everyone in the game, the best three
of them, drawn as a board.

Last, give the player five lives again. In `main`, change `lives` back:

```nomi
        lives:       5,
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
end

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
        player:      "  ada ",
        board:       old_scores,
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
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(best(everyone(game)))]
        |> picture.group()
    else
        picture.empty
    end
end

fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end

fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
end

fn best(entries: List<Entry>) -> List<Entry>
    entries
    |> Iter.sort_by(.Descending, fn entry -> entry.score)
    |> Iter.take(3)
    |> Iter.to_list()
end

fn everyone(game: Game) -> List<Entry>
    mine = Entry{player: game.player, score: game.score}

    game.board
    |> Iter.concat([mine])
    |> Iter.to_list()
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

Press **Play**, click the picture, and play. Catch stars until five
rocks have hit the ship. With a score of 4 you are not on the table. With
9 you take third place from GRACE, with 10 you are second, and with 13
you are at the top.

## Change it

Make these changes to your program. After each, press **Play** and play
until the game ends. Setting `lives` to 1 makes that quick.

1. In `best`, change `Iter.take(3)` to `Iter.take(1)`. The table is one
   line, the best score. Put 3 back.
2. In `best`, change `.Descending` to `.Ascending`. The table shows the
   three worst scores, worst first. Put `.Descending` back.
3. In `best`, change the key to `fn entry -> entry.player`, and
   `.Descending` to `.Ascending`. The table is in the order of the
   alphabet, and shows the first three names. Texts sort as words do in a
   dictionary. Put the key and `.Descending` back.
4. In `main`, add a fifth entry to `old_scores`, with any name and a
   score of 20. It is at the top of the table. Nothing else in the program
   had to change.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Kind, Rock, Ship, Star}
end

struct Entry
    player: String
    score:  Int
end

struct Game
    ship:        Ship
    star:        Star
    score:       Int
    rocks:       List<Rock>
    total_rocks: Int
    lives:       Int
    player:      String
    board:       List<Entry>
end

fn main()
    all_rocks =
        1..=15
        |> Iter.map(Rock.at)
        |> Iter.to_list()

    old_scores = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    start = Game{
        ship:        Ship{x: -120, y: -60, speed: 4},
        star:        Star{x: 100, y: 60, kind: .Silver},
        score:       0,
        rocks:       all_rocks,
        total_rocks: Iter.count(all_rocks),
        lives:       5,
        player:      "  ada ",
        board:       old_scores,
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
        title =
            picture.text("Game over")
            |> picture.fill(.White)
            |> picture.move(0, 80)

        [title, draw_board(best(everyone(game)))]
        |> picture.group()
    else
        picture.empty
    end
end

fn draw_board(entries: List<Entry>) -> Picture
    entries
    |> Iter.with_index()
    |> Iter.map(fn (place, entry) -> draw_row(place, entry))
    |> Iter.to_list()
    |> picture.group()
end

fn draw_row(place: Int, entry: Entry) -> Picture
    picture.text(line(entry.player, entry.score))
    |> picture.fill(.White)
    |> picture.move(0, 40 - Int.to_float(place) * 30)
end

fn best(entries: List<Entry>) -> List<Entry>
    entries
    |> Iter.sort_by(.Descending, fn entry -> entry.score)
    |> Iter.take(3)
    |> Iter.to_list()
end

fn everyone(game: Game) -> List<Entry>
    mine = Entry{player: game.player, score: game.score}

    game.board
    |> Iter.concat([mine])
    |> Iter.to_list()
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

## Tuples

Each row of your table is an `Entry`, a struct with two named fields.
`draw_board` met a second way to keep two values together: the place and
the entry that `Iter.with_index` hands on, with no struct and no names.
That is a tuple.

A **tuple** is two or more values kept together, written in round
brackets with commas between: `("grace", 7)` holds two, and
`("grace", 7, 3)` holds three. It has no field names. What tells its
values apart is their order: first, second, and so on. A tuple of two is
often called a pair.

This program writes one row of the board as a tuple, and then numbers the
top three the way `draw_board` places its rows.

```nomi-run
fn main()
    row = ("grace", 7)

    dbg row

    (player, score) = row

    dbg player
    dbg score + 1

    names = ["linus", "edsger", "grace"]

    dbg Iter.to_list(Iter.with_index(names))

    numbered =
        names
        |> Iter.with_index()
        |> Iter.map(fn (place, name) -> "${place + 1}. ${name}")
        |> Iter.to_list()

    dbg numbered
end
```
<!-- expect
dbg line 4: row = ("grace", 7)
dbg line 8: player = "grace"
dbg line 9: score + 1 = 8
dbg line 13: Iter.to_list(Iter.with_index(names)) = [(0, "linus"), (1, "edsger"), (2, "grace")]
dbg line 21: numbered = ["1. linus", "2. edsger", "3. grace"]
-->

- `row = ("grace", 7)` makes a tuple and gives it a name.
- `(player, score) = row` takes the tuple apart. The left side has the
  shape of the tuple with a name in each place, and each name gets the
  value in that place: `player` is "grace" and `score` is 7.
- `Iter.with_index(names)` hands on three tuples. Collected into a list,
  they are `(0, "linus")`, `(1, "edsger")` and `(2, "grace")`.
- A lambda takes a tuple apart the same way, in its parameter:
  `fn (place, name)`. Places count from 0, so the lambda adds 1.

So why is the board a list of `Entry` and not a list of tuples? A struct
names its fields, so `entry.score` says what it is. Nothing in
`("grace", 7)` says that 7 is a score, and a board of tuples would work
only as long as everyone remembered which value came first. For your own
data, a struct is usually the better choice, as it has been since
[chapter 13](/book/a-thing-with-parts/). A tuple suits two values that
are together only for a moment, as when a function from Nomi's library
hands you two at once, the way `Iter.with_index` does. Take the tuple apart where you get it and give
its values names, as `draw_board` does.

## A table that prints

A table does not need a picture. This program prints the same board
twice, sorted two ways.

```nomi-run
import std::io

struct Entry
    player: String
    score:  Int
end

fn main()
    board = [
        Entry{player: "grace", score: 7},
        Entry{player: "linus", score: 12},
        Entry{player: "alan", score: 3},
        Entry{player: "edsger", score: 9},
    ]

    io.print("BY SCORE")

    board
    |> Iter.sort_by(.Descending, fn entry -> entry.score)
    |> Iter.map(row)
    |> Iter.each(io.print)

    io.print("BY NAME")

    board
    |> Iter.sort_by(fn entry -> entry.player)
    |> Iter.map(row)
    |> Iter.each(io.print)
end

fn row(entry: Entry) -> String
    "${String.pad_end(entry.player, 8, ".")}${String.pad_start("${entry.score}", 4, ".")}"
end
```
<!-- expect
BY SCORE
linus.....12
edsger.....9
grace......7
alan.......3
BY NAME
alan.......3
edsger.....9
grace......7
linus.....12
-->

- `row` makes the text for one entry, the way `line` does in the game.
- Each pipeline sorts the board, maps `row` over it, and ends with
  `Iter.each`. `Iter.each` calls a function with each item and hands
  nothing on. Use it when the function is called for what it does, such
  as printing. `Iter.map` is for making new values.
- The second `Iter.sort_by` has no `.Descending`, so the names go up from
  "alan". The board itself is the same list both times.

Most programs that keep records work this way: a list of structs, and
pipelines that sort it, filter it, count it and print it.

## Predict it

This program draws nothing. Decide what the five lines print, then press
**Show me**.

```nomi-run predict
fn main()
    words = ["pear", "fig", "banana", "kiwi"]

    dbg Iter.sort(words)
    dbg Iter.sort_by(words, fn word -> String.length(word))
    dbg Iter.sort_by(words, .Descending, fn word -> String.length(word))
    dbg Iter.to_list(Iter.take(words, 2))
    dbg Iter.to_list(Iter.take(Iter.sort(words), 9))
end
```
<!-- expect
dbg line 4: Iter.sort(words) = ["banana", "fig", "kiwi", "pear"]
dbg line 5: Iter.sort_by(words, fn word -> String.length(word)) = ["fig", "pear", "kiwi", "banana"]
dbg line 6: Iter.sort_by(words, .Descending, fn word -> String.length(word)) = ["banana", "pear", "kiwi", "fig"]
dbg line 7: Iter.to_list(Iter.take(words, 2)) = ["pear", "fig"]
dbg line 8: Iter.to_list(Iter.take(Iter.sort(words), 9)) = ["banana", "fig", "kiwi", "pear"]
-->

`Iter.sort` sorts a list of plain values, with no key, and texts go in
the order of the alphabet. Sorted by length, "fig" is first. "pear" and
"kiwi" are both 4 long, and they keep the order they had in the list,
"pear" before "kiwi", going up and going down. `Iter.take(words, 2)`
does not sort: it takes the first two as they are. The list has four
words, so taking 9 hands on all four.

## Your turn

### The two cheapest

`cheapest` should hand back the names of the two items with the lowest
prices, the cheapest first. It hands back the two dearest. Fix it until
both tests pass.

```nomi-run lesson
struct Item
    name:  String
    price: Int
end

fn cheapest(items: List<Item>) -> List<String>
    items
    |> Iter.sort_by(.Descending, fn item -> item.price)
    |> Iter.take(2)
    |> Iter.map(fn item -> item.name)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the two cheapest, cheapest first"
    items = [
        Item{name: "cake", price: 5},
        Item{name: "tea", price: 2},
        Item{name: "soup", price: 4},
    ]

    assert cheapest(items) == ["tea", "soup"]
end

test "one item"
    assert cheapest([Item{name: "tea", price: 2}]) == ["tea"]
end
```

```nomi-hint
Which way does the sort go? The cheapest item has the least price.
```

```nomi-hint
Take .Descending out of Iter.sort_by, comma and all. Without it the sort goes from the least price up.
```

```nomi-solution
struct Item
    name:  String
    price: Int
end

fn cheapest(items: List<Item>) -> List<String>
    items
    |> Iter.sort_by(fn item -> item.price)
    |> Iter.take(2)
    |> Iter.map(fn item -> item.name)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the two cheapest, cheapest first"
    items = [
        Item{name: "cake", price: 5},
        Item{name: "tea", price: 2},
        Item{name: "soup", price: 4},
    ]

    assert cheapest(items) == ["tea", "soup"]
end

test "one item"
    assert cheapest([Item{name: "tea", price: 2}]) == ["tea"]
end
```

### Longest first

`longest_first` should put words in order of length, the longest first.
It puts the shortest first. Fix it until both tests pass.

```nomi-run lesson
fn longest_first(words: List<String>) -> List<String>
    Iter.sort_by(words, fn word -> String.length(word))
end

// The checks below run when you press Check. You don't need to change them.
test "three words"
    assert longest_first(["fig", "banana", "pear"]) == ["banana", "pear", "fig"]
end

test "already in order"
    assert longest_first(["cherry", "plum"]) == ["cherry", "plum"]
end
```

```nomi-hint
Iter.sort_by goes from the least key up unless it is told otherwise.
```

```nomi-hint
Put .Descending before the key: Iter.sort_by(words, .Descending, fn word -> String.length(word)).
```

```nomi-solution
fn longest_first(words: List<String>) -> List<String>
    Iter.sort_by(words, .Descending, fn word -> String.length(word))
end

// The checks below run when you press Check. You don't need to change them.
test "three words"
    assert longest_first(["fig", "banana", "pear"]) == ["banana", "pear", "fig"]
end

test "already in order"
    assert longest_first(["cherry", "plum"]) == ["cherry", "plum"]
end
```

### A numbered list

`numbered` should put a number in front of each name, starting at 1. It
starts at 0. Fix it until both tests pass.

```nomi-run lesson
fn numbered(names: List<String>) -> List<String>
    names
    |> Iter.with_index()
    |> Iter.map(fn (place, name) -> "${place}. ${name}")
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three names"
    assert numbered(["ada", "grace", "linus"]) == ["1. ada", "2. grace", "3. linus"]
end

test "one name"
    assert numbered(["alan"]) == ["1. alan"]
end
```

```nomi-hint
Iter.with_index counts places from 0. What number should the first name get?
```

```nomi-hint
Inside the text, write place + 1 where it says place.
```

```nomi-solution
fn numbered(names: List<String>) -> List<String>
    names
    |> Iter.with_index()
    |> Iter.map(fn (place, name) -> "${place + 1}. ${name}")
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three names"
    assert numbered(["ada", "grace", "linus"]) == ["1. ada", "2. grace", "3. linus"]
end

test "one name"
    assert numbered(["alan"]) == ["1. alan"]
end
```

### The podium

`podium` should hand back the names of the three fastest runners, in
capitals, the fastest first. The fastest runner has the fewest seconds.
It hands back every name in the order it was given. Add two stages to
the pipeline until both tests pass.

```nomi-run lesson
struct Runner
    name:    String
    seconds: Int
end

fn podium(runners: List<Runner>) -> List<String>
    runners
    |> Iter.map(fn runner -> String.uppercase(runner.name))
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the three fastest, fastest first"
    runners = [
        Runner{name: "mo", seconds: 62},
        Runner{name: "eli", seconds: 58},
        Runner{name: "ana", seconds: 71},
        Runner{name: "sam", seconds: 55},
    ]

    assert podium(runners) == ["SAM", "ELI", "MO"]
end

test "two runners"
    runners = [Runner{name: "mo", seconds: 62}, Runner{name: "eli", seconds: 58}]

    assert podium(runners) == ["ELI", "MO"]
end
```

```nomi-hint
Sort before you take. The key is the runner's seconds, and the fewest should come first.
```

```nomi-hint
Add two stages above Iter.map: Iter.sort_by(fn runner -> runner.seconds) and then Iter.take(3).
```

```nomi-solution
struct Runner
    name:    String
    seconds: Int
end

fn podium(runners: List<Runner>) -> List<String>
    runners
    |> Iter.sort_by(fn runner -> runner.seconds)
    |> Iter.take(3)
    |> Iter.map(fn runner -> String.uppercase(runner.name))
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the three fastest, fastest first"
    runners = [
        Runner{name: "mo", seconds: 62},
        Runner{name: "eli", seconds: 58},
        Runner{name: "ana", seconds: 71},
        Runner{name: "sam", seconds: 55},
    ]

    assert podium(runners) == ["SAM", "ELI", "MO"]
end

test "two runners"
    runners = [Runner{name: "mo", seconds: 62}, Runner{name: "eli", seconds: 58}]

    assert podium(runners) == ["ELI", "MO"]
end
```

## Changes to try

The game is yours now. Each of these is a change you can make with what
Part 3 taught. They are in order, easiest first.

- **More lives.** One number in `main`.
- **A longer table.** The top five. One number in `best`, and the rows
  may need to start higher.
- **A numbered table.** Each row starts with its place: "1 LINUS....12".
  `draw_row` knows the place, and it counts from 0.
- **A fourth kind of star.** A ruby, red and worth 8. Add it to `Kind`
  and Nomi tells you the rest.
- **Rocks of two sizes.** A `Rock` gets a `size`, `Rock.at` gives every
  third rock a big one, and `Rock.draw` and `Rock.hit?` use it.
- **Only your best.** The board holds one entry for each player. If the
  player's name is on the board already, `everyone` should keep the
  better of the two scores. `Iter.filter` can take the old entry out.

## What you learned

- A list of structs with the same fields is a **table**: an entry is a
  row and a field is a column.
- `Iter.sort_by` puts a list in order by a **key**, a function that hands
  back the value to sort by. `.Descending` goes from the greatest down.
- `Iter.sort` sorts numbers or texts as they are.
- `Iter.take` hands on the first few items. Sort first, then take.
- A **tuple** is two or more values in round brackets, `(3, 4)`, told apart by
  their order. `(x, y) = point` takes one apart, and so does a lambda's
  parameter, `fn (place, item)`.
- `Iter.with_index` hands on each item with its place, as a tuple.
- A struct is usually the better way to keep your own values together.
  A tuple suits values that are together only for a moment, such as the
  two a library function hands you.
- `Iter.concat` joins two lists, and `Iter.each` calls a function with
  each item for what it does.

## What you learned in Part 3

- A **list** in the state holds as many things as the game needs, and
  `Iter.map` makes something from each ([chapter 18](/book/a-list-of-rocks/)).
- A **lambda** is a function with no name, written where it is used
  ([chapter 19](/book/a-function-with-no-name/)).
- `Iter.filter` keeps the items a rule says yes to
  ([chapter 20](/book/keeping-some/)).
- `Iter.count`, `Iter.sum` and their kin boil a list down to one value
  ([chapter 21](/book/boiling-it-down/)).
- A **range** makes a list from numbers nobody typed
  ([chapter 22](/book/lists-from-numbers/)).
- An **enum** lists the values a thing can be, and a `case` has an arm
  for each ([chapter 23](/book/one-of-several-kinds/)).
- Text is data: `String` functions measure it, change it and line it up
  ([chapter 24](/book/text-is-data-too/)).
- A list of records is a table, which a pipeline sorts and cuts short
  (this chapter).

The Language Tour covers these ideas in full, for readers who have
programmed before: [Collections](/collections/) and
[Structs, Enums, Distinct Types](/structs-enums-distinct/). It moves
faster than this book, and you do not need it to go on.

Part 4, When things are missing or wrong, is not written yet.
