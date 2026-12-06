---
title: "18. A list of stars"
description: "Learn Programming with Nomi, chapter 18: keep every star of the game in one list, and do something to each of them with Iter.map."
---

[Chapter 17](/book/change-the-game/#changes-to-try) ended with changes to
try, and one of them was a second star. It takes a second field in `Game`,
a second line in `scene` and a second question in `step`. A third star
takes all three again. Twenty stars would take twenty fields, and nobody
would write that program.

In this chapter the game keeps all its stars in one field, a list, and
you meet the function that does something with every item of a list. It
is the first chapter of Part 3, which is about programs that work with
many things at once.

## Five stars, one field

Press **Play** on the program below, click the picture, and fly the ship
with the arrow keys. The stars are scenery for now: the ship flies among
them and cannot catch them. Catching comes back in
[chapter 20](/book/keeping-some/), and the score in
[chapter 21](/book/boiling-it-down/).

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

### A list in the state

`Game` has two fields now. The type of `stars` is `List<Star>`, a list of
stars. You have written lists since [chapter 3](/book/many-shapes/), with
square brackets and commas. Those were lists of pictures. A list can hold
values of any type, as long as every item has the same type.

`main` writes the five stars into the list, one on each line.

### Something for each star

`scene` needs a picture of every star. `draw_stars` makes it in three
steps.

- `Iter.map(Star.draw)` calls `Star.draw` once for each star and hands on
  the five pictures, in the same order. `Star.draw` has no parentheses
  after it, because you are not calling it. You are handing it to
  `Iter.map`, which calls it, as you handed `scene` to `canvas.animate` in
  [chapter 8](/book/time-is-a-number/#handing-over-a-function).
- `Iter.to_list()` collects those pictures into a list. `Iter.map` hands
  its results on one at a time, and `picture.group` takes a list. Chapter
  22 says more about this step.
- `picture.group()` makes one picture of the list, as it has since
  [chapter 3](/book/many-shapes/).

`Iter` is short for "iterate", which means to go through things one
after another. Its functions work through a list an item at a time, and
`map` is the one you will use most.

Nothing in `draw_stars` says five. It works for one star, for fifty, and
for none.

## Change it

The program below is the same one. Make these changes, and press **Play**
after each.

1. In `main`, add a sixth star to the list: `Star{x: -110, y: -20},` on
   a line of its own. Nothing else has to change.
2. Take out every star but one. The program still runs.
3. In `space.nomi`, the second tab, change `.Yellow` in `Star.draw` to
   `.White`. Every star changes, because `Iter.map` calls the same
   function for each of them.
4. Take the `|> Iter.to_list()` line out of `draw_stars`. The message
   says that `picture.group` takes a `List<Picture>` and the pipe passes
   an `Iter<Picture>`, and its help line gives the fix. Put the line
   back.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## Any list, any function

`Iter.map` is not only for stars. In chapters 6 and 7 a row of trees was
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

## Stars that fall

A game changes because `step` makes a new state from the old one each
tick. A list in the state changes the same way: `step` makes a new list
from the old one, and `Iter.map` is how. Press **Play**.

```nomi-run
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: all_fallen(game.stars)}
end

fn all_fallen(stars: List<Star>) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.to_list()
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 70.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 80.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: -10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 60.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

- `fallen` makes the next star from one star: one lower, or back at the
  top once it is below the bottom edge. It is a rule about one star and
  knows nothing about lists.
- `all_fallen` maps `fallen` over the stars and collects the results into
  a list, because the `stars` field is a `List<Star>`.
- `step` puts that list into the new game.

The program maps over its stars twice each tick. In `scene` it makes
pictures from stars. In `step` it makes stars from stars.

## Your turn

### Ten to the right

`all_nudged` should hand back the stars it was given, each moved 10 to
the right. `nudged` moves one star and is already written. `all_nudged`
hands the list back as it was. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Star

fn all_nudged(stars: List<Star>) -> List<Star>
    stars
end

fn nudged(star: Star) -> Star
    {..star, x: star.x + 10}
end

// The checks below run when you press Check. You don't need to change them.
test "two stars both move 10 to the right"
    stars = [Star{x: 0, y: 0}, Star{x: 50, y: 20}]

    assert all_nudged(stars) == [Star{x: 10, y: 0}, Star{x: 60, y: 20}]
end

test "one star moves"
    assert all_nudged([Star{x: -5, y: 7}]) == [Star{x: 5, y: 7}]
end

test "no stars stay no stars"
    assert all_nudged([]) == []
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

```nomi-hint
Iter.map(nudged) calls nudged once for each star.
```

```nomi-hint
Pipe stars into Iter.map(nudged), and then into Iter.to_list().
```

```nomi-solution
// FILE: main.nomi
import space.Star

fn all_nudged(stars: List<Star>) -> List<Star>
    stars
    |> Iter.map(nudged)
    |> Iter.to_list()
end

fn nudged(star: Star) -> Star
    {..star, x: star.x + 10}
end

// The checks below run when you press Check. You don't need to change them.
test "two stars both move 10 to the right"
    stars = [Star{x: 0, y: 0}, Star{x: 50, y: 20}]

    assert all_nudged(stars) == [Star{x: 10, y: 0}, Star{x: 60, y: 20}]
end

test "one star moves"
    assert all_nudged([Star{x: -5, y: 7}]) == [Star{x: 5, y: 7}]
end

test "no stars stay no stars"
    assert all_nudged([]) == []
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

### Stars in the sky

This game has five stars and `scene` draws none of them. The goal shows
them. Write a function that makes one picture from a list of stars, and
call it in `scene`, between the sky and the ship.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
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

fn scene(game: Game) -> Picture
    [space.sky(), Ship.draw(game.ship)]
    |> picture.group()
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
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

```nomi-hint
The function takes stars: List<Star> and hands back a Picture.
```

```nomi-hint
Its body pipes stars into Iter.map(Star.draw), then Iter.to_list(), then picture.group().
```

```nomi-hint
In scene, add a call to it with game.stars to the list, after space.sky().
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

### Make them fall

`fallen` is written and nothing calls it, so the stars stand still. In
the goal they fall. Change `step` so that every star falls each tick.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

```nomi-hint
The new game needs a new list of stars: add a stars: part to the changed copy in step.
```

```nomi-hint
game.stars piped into Iter.map(fallen) and then Iter.to_list() makes the new list.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship, Star}
end

struct Game
    ship:  Ship
    stars: List<Star>
end

fn main()
    start = Game{
        ship: Ship{x: 0, y: -80, speed: 4},
        stars: [
            Star{x: -150, y: 100},
            Star{x: -70, y: 40},
            Star{x: 0, y: 110},
            Star{x: 80, y: 20},
            Star{x: 150, y: 90},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: all_fallen(game.stars)}
end

fn all_fallen(stars: List<Star>) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.to_list()
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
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

fn scene(game: Game) -> Picture
    [space.sky(), draw_stars(game.stars), Ship.draw(game.ship)]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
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
Move{x: -150.0, y: 100.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 40.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 110.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: 20.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}
Save
Move{x: -150.0, y: 70.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -70.0, y: 10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 80.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 80.0, y: -10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 150.0, y: 60.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: -80.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## What you learned

- A list can hold structs. Its type names what is in it: `List<Star>`.
- A list can be a field of the state, so one field holds every star.
- `Iter.map` calls a function once for each item of a list and hands on
  the results, in the same order.
- A function handed to another function is written by its name, with no
  parentheses.
- `Iter.to_list` collects what `Iter.map` hands on into a list.
- `Iter.map` makes new values. The list it was given stays as it was.
- A program written with `Iter.map` does not say how many items there
  are.

Next: [A function with no name](/book/a-function-with-no-name/), where
the stars drift toward the ship.
