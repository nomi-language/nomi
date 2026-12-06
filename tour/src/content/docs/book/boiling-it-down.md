---
title: "21. Boiling it down"
description: "Learn Programming with Nomi, chapter 21: boil a list down to one number, or one True or False, with Iter.count, Iter.sum, Iter.any_match and Iter.is_empty, and score the game from its stars."
next: false
---

In [chapter 20](/book/keeping-some/) the ship caught the stars, and
nothing kept count. In this chapter the game shows a score, and "You win"
once every star is caught. Both come from the list of stars. You meet
functions that take a whole list and hand back one value.

## A score from the stars

Press **Play** on the program below. The score at the top starts at 0. The
sixth star falls onto the ship, and the score goes up to 1. Then click the
picture and catch the other stars with the arrow keys. When the last one
is gone, "You win" shows in the middle of the sky.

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
    total: Int
end

fn main()
    all_stars = [
        Star{x: -150, y: 100},
        Star{x: -70, y: 40},
        Star{x: 0, y: 110},
        Star{x: 80, y: 20},
        Star{x: 150, y: 90},
        Star{x: 30, y: -30},
    ]

    start = Game{ship: Ship{x: 0, y: -80, speed: 4}, stars: all_stars, total: Iter.count(all_stars)}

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

fn stars_caught(game: Game) -> Int
    game.total - Iter.count(game.stars)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        draw_stars(game.stars),
        Ship.draw(game.ship),
        draw_score(stars_caught(game)),
        draw_win(game.stars),
    ]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(0, 125)
end

fn draw_win(stars: List<Star>) -> Picture
    if Iter.is_empty(stars) then
        picture.text("You win")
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 1", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

### Counting the stars

`stars_caught` works out the score:

```nomi
fn stars_caught(game: Game) -> Int
    game.total - Iter.count(game.stars)
end
```

`Iter.count` takes a list and hands back how many items it holds. Hold the
pointer over `count`, and the box shows what it takes and what it hands
back. It hands back a `NonNegativeInt`: an `Int` that is never less than
zero. It goes wherever an `Int` goes.

`game.total` is how many stars the game started with. A caught star leaves
the list, so the stars caught are the total less the stars that are left.
With six stars at the start and five left, the score is 1. `draw_score` is
the one from [chapter 16](/book/a-small-game/#the-score), and it writes
the number into the words.

### How many there were

`total` is a new field of `Game`, and `main` sets it:

```nomi
    start = Game{ship: Ship{x: 0, y: -80, speed: 4}, stars: all_stars, total: Iter.count(all_stars)}
```

`main` names the list `all_stars` because it uses the list twice: once as
the stars of the game, and once to count them. `step` never changes
`total`.

### Why not add one

In [chapter 16](/book/a-small-game/#the-score) the game kept a `score`
field, and catching the star added one to it. That works, but every change
that removes a star has to change the score as well. Miss one, and the
score and the stars disagree. Here the score is worked out from the list
each time the picture is drawn, so it always matches the stars.

### Empty or not

```nomi
fn draw_win(stars: List<Star>) -> Picture
    if Iter.is_empty(stars) then
        picture.text("You win")
        |> picture.fill(.White)
    else
        picture.empty
    end
end
```

`Iter.is_empty` answers `True` for a list with no items and `False` for
any other list. When the ship has caught every star, `draw_win` makes the
words "You win". `picture.text` puts words with their center at 0, 0,
which is the middle of the sky. While stars are left, `draw_win` hands
back `picture.empty`, a picture that draws nothing.

### One value

`Iter.map` and `Iter.filter` hand on items, and `Iter.to_list()` collects
them into a list. `Iter.count` and `Iter.is_empty` boil the whole list
down to one value: a number, or `True` or `False`.

When the list already has a name, write it in the parentheses, as
`Iter.count(game.stars)` does. These functions can also end a pipeline.
This one counts the stars to the left of the ship:

```nomi
    stars
    |> Iter.filter(fn star -> star.x < ship.x)
    |> Iter.count()
```

No `Iter.to_list()` follows `Iter.count()`. It hands back one number, and
there are no items left to collect.

## Change it

The program below is the same one. Make these changes, and press **Play**
after each.

1. In `main`, take out every star but the last, so that the list holds
   only `Star{x: 30, y: -30}`. The ship catches that star soon after the
   start, the score is 1, and "You win" shows. Put the other stars back.
2. Take out the first star alone. The score still starts at 0, and you
   win when the five are caught. `total` is counted from the list, so it
   is 5 without any change of yours. Put the star back.
3. In `draw_win`, put `not` in front of `Iter.is_empty(stars)`. "You win"
   shows from the start and goes away when the last star is caught. Take
   `not` out again.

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
    total: Int
end

fn main()
    all_stars = [
        Star{x: -150, y: 100},
        Star{x: -70, y: 40},
        Star{x: 0, y: 110},
        Star{x: 80, y: 20},
        Star{x: 150, y: 90},
        Star{x: 30, y: -30},
    ]

    start = Game{ship: Ship{x: 0, y: -80, speed: 4}, stars: all_stars, total: Iter.count(all_stars)}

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

fn stars_caught(game: Game) -> Int
    game.total - Iter.count(game.stars)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        draw_stars(game.stars),
        Ship.draw(game.ship),
        draw_score(stars_caught(game)),
        draw_win(game.stars),
    ]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(0, 125)
end

fn draw_win(stars: List<Star>) -> Picture
    if Iter.is_empty(stars) then
        picture.text("You win")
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 1", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

## Away from the game

These functions work on any list. The program below holds the points of
five rounds of a game, and each line boils the list down to one value.

```nomi-run
fn main()
    points = [3, 0, 5, 2, 4]

    dbg Iter.count(points)
    dbg Iter.sum(points)
    dbg Iter.any_match(points, fn n -> n == 0)
    dbg Iter.is_empty(points)
    dbg count_above(points, 2)
end

fn count_above(numbers: List<Int>, limit: Int) -> Int
    numbers
    |> Iter.filter(fn n -> n > limit)
    |> Iter.count()
end
```
<!-- expect
dbg line 4: Iter.count(points) = 5
dbg line 5: Iter.sum(points) = 14
dbg line 6: Iter.any_match(points, fn n -> n == 0) = True
dbg line 7: Iter.is_empty(points) = False
dbg line 8: count_above(points, 2) = 3
-->

- `Iter.count(points)` is 5, one for each round.
- `Iter.sum(points)` adds the items: 3 + 0 + 5 + 2 + 4 is 14. Hold the
  pointer over `sum` to see what it takes.
- `Iter.any_match` takes a function, as filter does. It answers `True`
  when the function answers `True` for at least one item. One round scored
  0, so it is `True`. `Iter.all_match` is its partner: it answers `True`
  when the function answers `True` for every item.
- `Iter.is_empty(points)` is `False`, since the list holds five items.
- `count_above` keeps the rounds that scored more than `limit`, and its
  last stage counts them. Three rounds scored more than 2.

Change `n == 0` to `n > 5`, and press **Run**. No round scored more than
5, so `any_match` is `False`.

## Predict it

This program draws nothing. `above` is the function from
[chapter 20](/book/keeping-some/#away-from-the-game): it keeps the numbers
that are greater than `limit`. Decide what the five lines print, then
press **Show me**.

```nomi-run predict
fn main()
    points = [3, 0, 5]
    high = above(points, 10)

    dbg high
    dbg Iter.count(high)
    dbg Iter.sum(high)
    dbg Iter.any_match(high, fn n -> n > 0)
    dbg Iter.is_empty(high)
end

fn above(numbers: List<Int>, limit: Int) -> List<Int>
    numbers
    |> Iter.filter(fn n -> n > limit)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 5: high = []
dbg line 6: Iter.count(high) = 0
dbg line 7: Iter.sum(high) = 0
dbg line 8: Iter.any_match(high, fn n -> n > 0) = False
dbg line 9: Iter.is_empty(high) = True
-->

`high` is `[]`, because no number is greater than 10. An empty list has
nothing to count, so `Iter.count` is 0, and nothing to add, so
`Iter.sum` is 0. `Iter.any_match` is `False`, because no item answered
`True`: there are no items. `Iter.is_empty` is `True`.

## Your turn

### Points in all

`all_points` should hand back the points of a whole game: the points of
every round added together. It hands back the number of rounds. Fix it
until all three tests pass.

```nomi-run lesson
fn all_points(points: List<Int>) -> Int
    Iter.count(points)
end

// The checks below run when you press Check. You don't need to change them.
test "three rounds"
    assert all_points([3, 0, 5]) == 8
end

test "one round"
    assert all_points([4]) == 4
end

test "no rounds"
    assert all_points([]) == 0
end
```

```nomi-hint
Iter.count counts the rounds. Which function adds the items of a list?
```

```nomi-hint
Iter.sum(points) adds the points.
```

```nomi-solution
fn all_points(points: List<Int>) -> Int
    Iter.sum(points)
end

// The checks below run when you press Check. You don't need to change them.
test "three rounds"
    assert all_points([3, 0, 5]) == 8
end

test "one round"
    assert all_points([4]) == 4
end

test "no rounds"
    assert all_points([]) == 0
end
```

### High stars

`count_high` should hand back how many stars are high in the sky, where
`y` is greater than 0. It counts every star. Fix it until all three tests
pass.

```nomi-run lesson
// FILE: main.nomi
import space.Star

fn count_high(stars: List<Star>) -> Int
    Iter.count(stars)
end

// The checks below run when you press Check. You don't need to change them.
test "two of the three stars are high"
    stars = [Star{x: 0, y: 100}, Star{x: 50, y: -40}, Star{x: -80, y: 60}]

    assert count_high(stars) == 2
end

test "low stars do not count"
    stars = [Star{x: 0, y: -10}, Star{x: 20, y: -90}]

    assert count_high(stars) == 0
end

test "no stars"
    assert count_high([]) == 0
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

```nomi-hint
Keep the high stars with Iter.filter first, then count the ones that are left.
```

```nomi-hint
Pipe stars into Iter.filter(fn star -> star.y > 0), and then into Iter.count().
```

```nomi-solution
// FILE: main.nomi
import space.Star

fn count_high(stars: List<Star>) -> Int
    stars
    |> Iter.filter(fn star -> star.y > 0)
    |> Iter.count()
end

// The checks below run when you press Check. You don't need to change them.
test "two of the three stars are high"
    stars = [Star{x: 0, y: 100}, Star{x: 50, y: -40}, Star{x: -80, y: 60}]

    assert count_high(stars) == 2
end

test "low stars do not count"
    stars = [Star{x: 0, y: -10}, Star{x: 20, y: -90}]

    assert count_high(stars) == 0
end

test "no stars"
    assert count_high([]) == 0
end

// FILE: space.nomi
struct Star
    x: Float
    y: Float
end
```

No `Iter.to_list()` comes between filter and count. Count takes the stars
as filter hands them on.

### Count up

In this game the score counts the stars that are left. It starts at 6 and
goes down when the ship catches one. In the goal, it starts at 0 and goes
up by one for each star caught. Fix `stars_caught`.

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
    total: Int
end

fn main()
    all_stars = [
        Star{x: -150, y: 100},
        Star{x: -70, y: 40},
        Star{x: 0, y: 110},
        Star{x: 80, y: 20},
        Star{x: 150, y: 90},
        Star{x: 30, y: -30},
    ]

    start = Game{ship: Ship{x: 0, y: -80, speed: 4}, stars: all_stars, total: Iter.count(all_stars)}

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

fn stars_caught(game: Game) -> Int
    Iter.count(game.stars)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        draw_stars(game.stars),
        Ship.draw(game.ship),
        draw_score(stars_caught(game)),
        draw_win(game.stars),
    ]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(0, 125)
end

fn draw_win(stars: List<Star>) -> Picture
    if Iter.is_empty(stars) then
        picture.text("You win")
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 6", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 5", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

```nomi-hint
game.total is how many stars there were at the start.
```

```nomi-hint
The stars caught are game.total less Iter.count(game.stars).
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
    total: Int
end

fn main()
    all_stars = [
        Star{x: -150, y: 100},
        Star{x: -70, y: 40},
        Star{x: 0, y: 110},
        Star{x: 80, y: 20},
        Star{x: 150, y: 90},
        Star{x: 30, y: -30},
    ]

    start = Game{ship: Ship{x: 0, y: -80, speed: 4}, stars: all_stars, total: Iter.count(all_stars)}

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

fn stars_caught(game: Game) -> Int
    game.total - Iter.count(game.stars)
end

fn scene(game: Game) -> Picture
    [
        space.sky(),
        draw_stars(game.stars),
        Ship.draw(game.ship),
        draw_score(stars_caught(game)),
        draw_win(game.stars),
    ]
    |> picture.group()
end

fn draw_stars(stars: List<Star>) -> Picture
    stars
    |> Iter.map(Star.draw)
    |> Iter.to_list()
    |> picture.group()
end

fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(0, 125)
end

fn draw_win(stars: List<Star>) -> Picture
    if Iter.is_empty(stars) then
        picture.text("You win")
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 0", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Text{words: "Score: 1", fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
-->

## What you learned

- `Iter.count` hands back how many items a list holds.
- `Iter.sum` adds the items of a list of numbers.
- `Iter.any_match` answers `True` when its function answers `True` for at
  least one item. `Iter.all_match` answers `True` when its function does
  for every item.
- `Iter.is_empty` answers `True` for a list with no items.
- These boil a list down to one value. Write a list that has a name in
  the parentheses: `Iter.count(game.stars)`. At the end of a pipeline, no
  `Iter.to_list()` follows them.
- For an empty list, `count` and `sum` are 0, `any_match` is `False` and
  `is_empty` is `True`.
- A score worked out from the list always agrees with the list. A field
  kept beside the list has to be changed with it, every time.

Chapter 22, Lists from numbers, is not written yet.
