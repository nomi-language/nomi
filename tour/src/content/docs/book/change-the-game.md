---
title: "17. Change the game"
description: "Learn Programming with Nomi, chapter 17: plan a change to the game, write its rule with tests, and put it in."
---

The game of [chapter 16](/book/a-small-game/#a-star-to-catch) works, and
it is small: one ship, one star, a score. In this chapter you change it:
first one change worked through from start to finish, then changes of your
own.

## Plan a change

A change goes better when you know what it touches before you type. For
each change, answer these questions first. The example is walls: the ship
should stop at the edge of the canvas and not fly out of it.

1. **Say what should happen, in a sentence.** "A ship that goes past an
   edge is put back on the edge."
2. **Ask what the game has to remember.** Anything it must know next tick
   goes in the state. Walls need nothing new: the ship's place is already
   there.
3. **Find the function the change belongs in.** The ship moves in `step`,
   so the rule goes in `step`, right after the ship is steered.
4. **Write the rule as a small function with tests.** A rule you can test
   on its own is a rule you can trust inside the game.
5. **Put it in, and play.** Press **Play** and try to break it.

## The game to start from

This is the game from [chapter 16](/book/a-small-game/#a-star-to-catch).
Press **Play**, click the picture and fly the ship off the right edge. It
keeps going, and you have to fly it back.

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
    moved = {..game, ship: steered(game.ship, input)}

    if has_caught?(moved) then scored(moved) else moved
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

## A change from start to finish

Here is the walls change, done by the plan above.

### The rule, with its tests

The program below draws nothing. It has the rule and three tests for it.
Press **Run** and read the report.

```nomi-run
// FILE: main.nomi
import space.Ship

fn kept_in(ship: Ship) -> Ship
    {..ship, x: between(ship.x, -155, 155), y: between(ship.y, -140, 120)}
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "a ship past the right wall is put back on it"
    ship = Ship{x: 400, y: 0, speed: 4}

    assert kept_in(ship).x == 155
end

test "a ship below the floor is put back on it"
    ship = Ship{x: 0, y: -300, speed: 4}

    assert kept_in(ship).y == -140
end

test "a ship in the middle stays where it is"
    ship = Ship{x: 10, y: 20, speed: 4}

    assert kept_in(ship) == ship
end

// FILE: space.nomi
struct Ship
    x:     Float
    y:     Float
    speed: Float
end
```
<!-- expect
ok a ship past the right wall is put back on it
ok a ship below the floor is put back on it
ok a ship in the middle stays where it is
test result: ok. 3 passed, 0 failed
-->

- `between` hands back `n`, or `low` if `n` is under it, or `high` if `n`
  is over it. It does that in two questions: first cap the number at
  `high`, then lift it to `low`.
- `kept_in` makes a copy of the ship with its `x` and its `y` each put
  through `between`. The numbers are the edges of the canvas, less half
  the ship, so the whole ship stays in view.

The third test compares two whole ships with `==`. Two structs are equal
when every field is equal.

### Predict it

Before the rule goes into the game, try `between` by hand. This program
draws nothing. It asks where four numbers end up between the left wall,
-155, and the right wall, 155. Decide the four numbers, then press
**Show me**.

```nomi-run predict
fn main()
    dbg between(0, -155, 155)
    dbg between(155, -155, 155)
    dbg between(160, -155, 155)
    dbg between(-400, -155, 155)
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end
```
<!-- expect
dbg line 2: between(0, -155, 155) = 0.0
dbg line 3: between(155, -155, 155) = 155.0
dbg line 4: between(160, -155, 155) = 155.0
dbg line 5: between(-400, -155, 155) = -155.0
-->

The answers are 0.0, 155.0, 155.0 and -155.0. A number between the walls
comes back as it was, and so does a number on a wall. A number past a
wall comes back as that wall, however far past it was.

### Into the game

`kept_in` and `between` are copied into the game below, and one line of
`step` has changed: the steered ship goes through `kept_in` before it is
kept. Press **Play** and fly at each edge.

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

    if has_caught?(moved) then scored(moved) else moved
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

Nothing else in the game had to change. `has_caught?`, `scored` and `scene`
never knew where the ship came from.

## Changes to try

Each of these is a change you can plan with the five questions. They are
in order, easiest first.

- **A different ship.** Open `space.nomi` and change `Ship.draw`: other
  colors, a wider body, a second dome. Nothing in `main.nomi` changes.
- **A faster ship.** One number in `main`.
- **A ship that speeds up.** The more stars it has caught, the faster it
  flies. `scored` makes the new game after a catch: it can make a new
  ship there, too.
- **A star worth more.** Catching a star near the top of the canvas adds
  2. `scored` knows where the star was.
- **A second star.** The game has to remember two stars, so `Game` gets
  another field, `scene` draws both, and `step` has to ask about each.
  Start with the question "which functions say `game.star`?"
- **A countdown.** The game has to remember how many ticks are left: a
  new field that `step` makes one smaller each tick. When it reaches 0,
  `step` hands the game back unchanged, and `scene` can say "Time is up".

## When it does not work

You will get stuck, as every programmer does. These are the tools you
have.

- **Read the first message.** It names the file and the line. The ones
  from this part: a field left out or misspelled
  ([chapter 13](/book/a-thing-with-parts/#change-it)), and a name that is
  never used, which wants an underscore
  ([chapter 15](/book/remembering/)).
- **Print a value.** Put `dbg` in front of what you are not sure of,
  press **Play**, and drag the slider to the tick where it goes wrong
  ([chapter 8](/book/time-is-a-number/#look-at-a-value-as-it-changes)).
- **Test the rule on its own.** If a rule is hard to see in the game,
  take it out into a small function and write a test for it, as this
  chapter did for the walls
  ([chapter 12](/book/checking-your-work/)).
- **Make one change at a time.** When something breaks, the last thing
  you changed is where to look.

## What you learned in Part 2

- A picture moves when it is drawn again each **tick**, from a number
  that counts them ([chapter 8](/book/time-is-a-number/)).
- `Int.remainder` gives a **remainder**, which makes a number go round and round
  ([chapter 9](/book/round-and-round/)).
- `if` chooses between two values, by a question that is `True` or
  `False` ([chapter 10](/book/decisions/)).
- `and`, `or` and `not` join questions into bigger ones
  ([chapter 11](/book/and-or-not/)).
- A **test** checks a function for you, every time
  ([chapter 12](/book/checking-your-work/)).
- A **struct** puts several values together under one name
  ([chapter 13](/book/a-thing-with-parts/)).
- **Refactoring** changes how a program is written and not what it does,
  and a program can be sorted into **modules**
  ([chapter 14](/book/more-than-one-file/)).
- A **state** is what a program remembers from one tick to the next
  ([chapter 15](/book/remembering/)).
- A program can read its **input**, and then it does something different
  each time it runs ([chapter 16](/book/a-small-game/)).

The Language Tour covers these ideas in full, for readers who have
programmed before: [Structs, Enums, Distinct Types](/structs-enums-distinct/),
[Testing](/testing/) and [Modules & Imports](/modules-and-imports/). It
moves faster than this book, and you do not need it to go on.

Next: [A list of rocks](/book/a-list-of-rocks/), the first chapter of
Part 3, where rocks fall through the sky.
