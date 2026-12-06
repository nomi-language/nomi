---
title: "20. Keeping some"
description: "Learn Programming with Nomi, chapter 20: keep the items of a list that a function answers True for with Iter.filter, and let the ship catch the stars."
---

In [chapter 19](/book/a-function-with-no-name/) the stars drifted toward
the ship and flew straight through it. In this chapter the ship catches
them, as it caught one star in
[chapter 16](/book/a-small-game/#a-star-to-catch). A caught star leaves
the list of stars, and you meet the function that keeps some items of a
list and drops the rest.

## Stars you can catch

Press **Play** on the program below. A sixth star starts a little above
the ship. It falls onto the ship and is gone. Then click the picture and fly
the ship into the other stars with the arrow keys. Each star the ship
touches disappears, and the rest go on falling and drifting.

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
            Star{x: 30, y: -30},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: next_stars(game.stars, game.ship)}
end

fn next_stars(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.filter(fn star -> not is_caught(star, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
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
Move{x: 30.0, y: -30.0}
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

### Caught or not

`is_caught` is the rule about one star:

```nomi
fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
end
```

It is the test `has_caught` made in
[chapter 16](/book/a-small-game/#a-star-to-catch). `has_caught` took the
whole game, because that game had one star. This game has many, so
`is_caught` takes one star and the ship. It answers `True` when that star
is close to the ship: less than 50 away to the left or right, and less
than 30 away up or down.

### Keeping some

`next_stars` makes the stars of the next tick. Its first stage is new:

```nomi
    |> Iter.filter(fn star -> not is_caught(star, ship))
```

`Iter.filter` calls its function once for each star. When the function
answers `True`, filter hands that star on. When it answers `False`, filter
drops the star. Hold the pointer over `filter`, and the box shows what it
takes and what it hands on.

The function answers `True` for what to keep. The game should keep the
stars that are not caught, so the lambda answers
`not is_caught(star, ship)`. `not` turns `True` into `False` and `False`
into `True`, as in [chapter 11](/book/and-or-not/#the-other-way-around). A
star far from the ship gets `True` and stays. A caught star gets `False`
and is dropped.

`is_caught` needs the ship as well as the star, and `Iter.filter` hands
its function only a star. So the stage is a lambda that hands
`is_caught` both, as the drifting stage does for `drifted`.

### Map and filter

`Iter.map` hands on one result for every item, so the list it makes is
as long as the list it was given. `Iter.filter` hands on the items
themselves, and only some of them. The list it makes can be shorter, and
it can be empty. When the ship has caught every star, `next_stars` hands
back an empty list, `draw_stars` makes a picture of no stars, and the
game goes on with an empty sky.

Filter hands its items on one at a time, as map does, so
`Iter.to_list()` still ends the pipeline.

### Which stage comes first

The filter stage comes before falling and drifting. It tests each star
where it is now, which is where the picture shows it, touching the ship
or not. The stars that are left then fall and drift. A caught star is
dropped before it moves, so no work is spent moving it.

## Change it

The program below is the same one. Make these changes, and press **Play**
after each.

1. In `is_caught`, change both `50`s to `100`. The ship catches stars
   from farther away. Put back `50`.
2. Take `not` out of the lambda. Now filter keeps only the caught stars.
   No star is caught on the first tick, so every star is dropped at once
   and the sky stays empty. The ship still flies. Put `not` back.
3. In `main`, take the six stars out of the list, so that it reads
   `stars: [],`. The game starts with an empty sky and runs as before.
   Put the stars back.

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
            Star{x: 30, y: -30},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: next_stars(game.stars, game.ship)}
end

fn next_stars(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.filter(fn star -> not is_caught(star, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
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
Move{x: 30.0, y: -30.0}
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

### The ones left

`stars_left` should hand back the stars the ship has not caught. It hands
back the wrong ones. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.{Ship, Star}

fn stars_left(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.filter(fn star -> is_caught(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
end

// The checks below run when you press Check. You don't need to change them.
test "the star by the ship is gone"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: -100, y: 50}, Star{x: 10, y: 5}, Star{x: 120, y: 0}]

    assert stars_left(stars, ship) == [Star{x: -100, y: 50}, Star{x: 120, y: 0}]
end

test "stars far from the ship all stay"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: -100, y: 50}, Star{x: 120, y: 0}]

    assert stars_left(stars, ship) == stars
end

test "when every star is caught, none are left"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: 0, y: 0}, Star{x: 20, y: -10}]

    assert stars_left(stars, ship) == []
end

// FILE: space.nomi
struct Ship
    x:     Float
    y:     Float
    speed: Float
end

struct Star
    x: Float
    y: Float
end
```

```nomi-hint
Filter keeps the stars its lambda answers True for. Which stars does this lambda answer True for?
```

```nomi-hint
The lambda should answer True for a star that is not caught: not is_caught(star, ship).
```

```nomi-solution
// FILE: main.nomi
import space.{Ship, Star}

fn stars_left(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.filter(fn star -> not is_caught(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
end

// The checks below run when you press Check. You don't need to change them.
test "the star by the ship is gone"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: -100, y: 50}, Star{x: 10, y: 5}, Star{x: 120, y: 0}]

    assert stars_left(stars, ship) == [Star{x: -100, y: 50}, Star{x: 120, y: 0}]
end

test "stars far from the ship all stay"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: -100, y: 50}, Star{x: 120, y: 0}]

    assert stars_left(stars, ship) == stars
end

test "when every star is caught, none are left"
    ship = Ship{x: 0, y: 0, speed: 4}
    stars = [Star{x: 0, y: 0}, Star{x: 20, y: -10}]

    assert stars_left(stars, ship) == []
end

// FILE: space.nomi
struct Ship
    x:     Float
    y:     Float
    speed: Float
end

struct Star
    x: Float
    y: Float
end
```

`is_caught` stays a question about catching, and the lambda turns it
around. The function's name says what it tests, and the `not` says what
to keep.

### Catch them

`is_caught` is written and nothing calls it, so the ship flies through
the stars. In the goal, the star above the ship disappears when the ship
catches it. Change `next_stars` so that a caught star leaves the list.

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
            Star{x: 30, y: -30},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: next_stars(game.stars, game.ship)}
end

fn next_stars(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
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
Move{x: 30.0, y: -30.0}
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
Move{x: 16.364529581473114, y: -60.0}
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
Add a stage before Iter.map(fallen) that filters the stars.
```

```nomi-hint
The stage is Iter.filter with a lambda. The lambda takes a star and answers not is_caught(star, ship).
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
            Star{x: 30, y: -30},
        ],
    }

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input), stars: next_stars(game.stars, game.ship)}
end

fn next_stars(stars: List<Star>, ship: Ship) -> List<Star>
    stars
    |> Iter.filter(fn star -> not is_caught(star, ship))
    |> Iter.map(fallen)
    |> Iter.map(fn star -> drifted(star, ship))
    |> Iter.to_list()
end

fn is_caught(star: Star, ship: Ship) -> Bool
    is_near_x = star.x > ship.x - 50 and star.x < ship.x + 50
    is_near_y = star.y > ship.y - 30 and star.y < ship.y + 30

    is_near_x and is_near_y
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
Move{x: 30.0, y: -30.0}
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

- `Iter.filter` calls a function once for each item of a list. It hands
  on the items the function answers `True` for, in their order, and drops
  the rest.
- A function that answers `True` or `False` about one item is the rule
  filter keeps by: `is_caught`, `is_left`, `is_small`.
- To keep the items a rule answers `False` for, put `not` in front of
  it: `Iter.filter(fn star -> not is_caught(star, ship))`.
- `Iter.map` makes a list as long as the one it was given. `Iter.filter`
  can make a shorter one, or an empty one.
- An empty list of stars draws an empty sky, and the program goes on.
- Filter makes a new list. The list it was given stays as it was.

Next: [Boiling it down](/book/boiling-it-down/), where the game keeps a
score worked out from the stars.
