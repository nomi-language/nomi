---
title: "19. A function with no name"
description: "Learn Programming with Nomi, chapter 19: write a function at the place it is used, where it can use the names around it, and make the stars drift toward the ship."
---

In [chapter 18](/book/a-list-of-stars/#stars-that-fall) the stars fell
straight down. In this chapter they also drift toward the ship as they
fall. The rule for that needs two things, a star and the ship, and
`Iter.map` hands its function only one. You meet a way to write a function
at the place it is used, where it can use the names around it.

## Stars that follow the ship

Press **Play** on the program below and watch the stars lean in toward
the ship. Then click the picture and fly the ship left and right with
the arrow keys. The stars follow it.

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
    {..game, ship: steered(game.ship, input), stars: all_moved(game.stars, game.ship)}
end

fn all_moved(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
end

fn drifted(star: Star, ship: Ship) -> Star
    {..star, x: star.x + (ship.x - star.x) * 2%}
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
Move{x: -81.82264790736556, y: 70.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -38.183902356770595, y: 10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 80.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 43.63874555059498, y: -10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 81.82264790736556, y: 60.0}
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

### A rule with two inputs

`fallen` is the rule from
[chapter 18](/book/a-list-of-stars/#stars-that-fall). It makes the next
star from one star, and it needs nothing else. The new rule is `drifted`:

```nomi
fn drifted(star: Star, ship: Ship) -> Star
    {..star, x: star.x + (ship.x - star.x) * 2%}
end
```

`ship.x - star.x` is how far the star is from the ship, sideways. Each
tick the star moves 2% of that way. `2%` is a Float, 0.02, as `100%` was
1.0 in [chapter 13](/book/a-thing-with-parts/). A star far from the ship
moves quickly, and a star close to it moves a little.

`drifted` cannot know where the ship is unless it is told, so it takes
two inputs: a star and a ship.

### One star at a time

`all_moved` makes the new list of stars. It maps `fallen` over the stars,
as `all_fallen` did. You might try to map `drifted` the same way:

```nomi
fn all_moved(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.map(drifted)
    |> Iter.to_list()
end
```

This does not work. `Iter.map` calls its function with one item of the
list, a star, and nothing more. It has no ship to hand to `drifted`.

### A function with no name

The program you ran has this line in `all_moved` instead:

```nomi
    |> Iter.map(fn star -> drifted(star, ship))
```

`fn star -> drifted(star, ship)` is a **lambda**, a function with no
name, written at the place it is used. It has three parts.

- `fn` starts it, as it starts every function.
- `star` is its parameter. `Iter.map` calls the lambda once for each
  star, and `star` is the name of that star.
- After the `->` comes its body. What the body makes is what the lambda
  hands back, here the star after `drifted`.

The lambda is written inside `all_moved`, where `ship` is a parameter, so
the lambda can use `ship`. `Iter.map` hands the lambda a star, and the
lambda hands `drifted` that star and the ship. A function with a name is
written on its own, outside `all_moved`, and sees only its own
parameters, so it could not do this.

Nothing is written after `star`: no colon and no type. A lambda's
parameter takes its type from where the lambda is passed. `Iter.map` is
going through a list of stars, so `star` is a `Star`. Hold the pointer
over `fn` in the lambda, and the box shows `star` with its type.

`all_moved` has two `Iter.map` stages in a row. The first hands on the
fallen stars one at a time, and the second takes them as it would take a
list. `step` passes `game.ship` to `all_moved`, so the stars always drift
toward the ship where it is now.

## Change it

The program below is the same one. Make these changes, and press **Play**
after each.

1. In `drifted`, change `2%` to `10%`. The stars rush to the ship. Put
   back `2%`.
2. In `drifted`, change `ship.x - star.x` to `star.x - ship.x`. Now the
   stars move away from the ship, faster as they get farther, until they
   leave the sky. Change it back.
3. In `all_moved`, change the lambda to `drifted`, so the line reads
   `|> Iter.map(drifted)`. One message says that `Iter.map` expected a
   function that takes a `Star`, and `drifted` takes a `Star` and a
   `Ship`. The other says that nothing reads `ship` now. Put the lambda
   back.
4. Change both `star`s in the lambda to `s`. The program works as before.
   The name of a lambda's parameter is the lambda's own, as a function's
   parameter names are its own.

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
    {..game, ship: steered(game.ship, input), stars: all_moved(game.stars, game.ship)}
end

fn all_moved(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
end

fn drifted(star: Star, ship: Ship) -> Star
    {..star, x: star.x + (ship.x - star.x) * 2%}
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
Move{x: -81.82264790736556, y: 70.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -38.183902356770595, y: 10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 80.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 43.63874555059498, y: -10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 81.82264790736556, y: 60.0}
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

## Away from the game

A lambda is not only for stars. The program below draws two rows of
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
name, and it could have tests of its own, as `kept_in` had in chapter
17.

Write a lambda for a short rule that is used once, or when the rule
needs a name from the place it is used, as `drifted` needs `ship` in
`all_moved`. A lambda is usually one short line, and often it calls a
named function, as this one does.

## Your turn

### Move them all

`all_shifted` should hand back the stars it was given, each moved `by`
to the right. Its lambda has a mistake: every star ends up at `x: by`
instead. Fix the lambda until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.Star

fn all_shifted(stars: List<Star>, by: Float) -> List<Star>
    stars
    |> Iter.map(fn star -> {..star, x: by})
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "two stars both move 10 to the right"
    stars = [Star{x: 0, y: 0}, Star{x: 50, y: 20}]

    assert all_shifted(stars, 10) == [Star{x: 10, y: 0}, Star{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    stars = [Star{x: 30, y: 5}, Star{x: -40, y: 0}]

    assert all_shifted(stars, -25) == [Star{x: 5, y: 5}, Star{x: -65, y: 0}]
end

test "no stars stay no stars"
    assert all_shifted([], 10) == []
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

```nomi-hint
The first test's first star starts at x: 0, so it looks right. The second star shows the mistake.
```

```nomi-hint
The new x is the star's own x plus by: star.x + by.
```

```nomi-solution
// FILE: main.nomi
import space.Star

fn all_shifted(stars: List<Star>, by: Float) -> List<Star>
    stars
    |> Iter.map(fn star -> {..star, x: star.x + by})
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "two stars both move 10 to the right"
    stars = [Star{x: 0, y: 0}, Star{x: 50, y: 20}]

    assert all_shifted(stars, 10) == [Star{x: 10, y: 0}, Star{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    stars = [Star{x: 30, y: 5}, Star{x: -40, y: 0}]

    assert all_shifted(stars, -25) == [Star{x: 5, y: 5}, Star{x: -65, y: 0}]
end

test "no stars stay no stars"
    assert all_shifted([], 10) == []
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

This lambda holds its whole rule. It is one short line and used once, so
it needs no name.

### Follow the ship

`drifted` is written and nothing calls it, so the stars fall straight
down. In the goal they drift toward the ship. Change `all_moved` and
`step` so that every star drifts each tick as well as falling.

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
    {..game, ship: steered(game.ship, input), stars: all_moved(game.stars)}
end

fn all_moved(stars: List<Star>) -> List<Star>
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

fn drifted(star: Star, ship: Ship) -> Star
    {..star, x: star.x + (ship.x - star.x) * 2%}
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

```nomi-hint
all_moved needs the ship: give it a second parameter, ship: Ship, and pass game.ship to it in step.
```

```nomi-hint
Add a stage after Iter.map(fallen) that maps a lambda over the stars. The lambda takes a star and calls drifted with that star and ship.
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
    {..game, ship: steered(game.ship, input), stars: all_moved(game.stars, game.ship)}
end

fn all_moved(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn fallen(star: Star) -> Star
    if star.y < -150 then
        {..star, y: 150}
    else
        {..star, y: star.y - 1}
    end
end

fn drifted(star: Star, ship: Ship) -> Star
    {..star, x: star.x + (ship.x - star.x) * 2%}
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
Move{x: -81.82264790736556, y: 70.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: -38.183902356770595, y: 10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 0.0, y: 80.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 43.63874555059498, y: -10.0}
Circle{radius: 8.0, fill: Paint{red: 255, green: 255, blue: 0}, outline: None}
Restore
Save
Move{x: 81.82264790736556, y: 60.0}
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

- A **lambda** is a function with no name, written at the place it is
  used: `fn star -> drifted(star, ship)`.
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

Next: [Keeping some](/book/keeping-some/), where the ship catches the
stars.
