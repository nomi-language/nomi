---
title: "16. A small game"
description: "Learn Programming with Nomi, chapter 16: read the keys the player holds, steer a ship with them, and keep a ship, a star and a score in one state."
---

Every program so far did the same thing each time you ran it. A game does
not: what happens depends on what the player does.

Start with the program below. It is the bouncing ship from the end of
[chapter 15](/book/remembering/#a-ship-that-bounces), with one thing
added: `space.nomi`, the second tab, also holds a `Star`, which nothing
uses until later in this chapter. Press **Play**: the ship bounces between
the walls, and **Output** shows its speed. In this chapter you change this
program, step by step, until your keys steer the ship and it catches
stars.

```nomi-run build
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, _input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg moved.speed

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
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
Move{x: -150.0, y: 0.0}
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
Move{x: -90.0, y: 0.0}
Save
Move{x: 0.0, y: 10.0}
Circle{radius: 20.0, fill: Paint{red: 255, green: 255, blue: 255}, outline: None}
Restore
Rectangle{width: 90.0, height: 20.0, fill: Paint{red: 128, green: 128, blue: 128}, outline: None}
Restore
-->

## A ship you steer

The game comes in two parts. In the first there is a ship to steer and
nothing to catch. The ship and its picture stay in `space.nomi`, as
since [chapter 14](/book/more-than-one-file/#a-file-for-the-ship).

### What the input holds

Each tick, `canvas.run` hands `step` an `input`: what the player is doing
at that tick. `step` still takes the ship and an input, as in
[chapter 15](/book/remembering/#three-pieces). Its second input is now
called `input`, with no underscore, because now the program uses it.
Change `step` to this, where the line `dbg moved.speed` becomes
`dbg input.keys`:

```nomi
fn step(ship: Ship, input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg input.keys

    if is_at_wall(moved) then turned(moved) else moved
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    moved = {..ship, x: ship.x + ship.speed}

    dbg input.keys

    if is_at_wall(moved) then turned(moved) else moved
end

fn is_at_wall(ship: Ship) -> Bool
    ship.x > 150 or ship.x < -150
end

fn turned(ship: Ship) -> Ship
    {..ship, speed: -ship.speed}
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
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

Press **Play**, click the picture and hold the right arrow: **Output**
reads `Set[ArrowRight]`. Let go, and it reads `Set[]`, a set with nothing
in it. The ship still bounces, because nothing else reads the keys yet.
Press Escape to give the keys back to the page.

`input` is a value with parts, like a ship. One part is `keys`, the names
of the keys held down right now. Each key has a name, written with a dot
in front, as a color is: `.ArrowLeft`, `.ArrowRight`, `.ArrowUp`,
`.ArrowDown`, `.Space`, and `.A` for the A key. Their type is `Key`.

### One question about the keys

`is_key_down`, a new function in `main.nomi`, asks one question: is this
key held down? It hands `input.keys` to `Set.contains`, which answers
`True` when the key is among them. `keys` is a **set**: a collection like
a list, where the order does not matter and nothing is in it twice.

In the import at the top of `main.nomi`, add `Key` beside `Input`:

```nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship}
end
```

Then add `is_key_down` below `step`:

```nomi
fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end
```

`step` asks that question twice, and this ship does not bounce. Change
`step` to this, and delete `is_at_wall` and `turned`:

```nomi
fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: -150, y: 0, speed: 2}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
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

Press **Play**, click the picture, and hold the left or right arrow: the
ship moves while you hold it. The new `step` has no `dbg` line, so
**Output** stays empty.

### From a key to a move

- `right` is the ship's speed when the right arrow is held, and 0 when
  it is not.
- `left` is the ship's speed when the left arrow is held, and 0 when it
  is not.
- The new `x` is the old one, plus `right`, minus `left`.

With nothing held, both are 0 and the ship stays where it is. With both
arrows held, the two cancel, and it stays too.

Last, put the ship at the bottom of the canvas with a speed of 4. Change
`main` to this:

```nomi
fn main()
    start = Ship{x: 0, y: -60, speed: 4}

    canvas.run(start, step, scene)
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: -60, speed: 4}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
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

Press **Play** and click the picture. The ship starts at the bottom and
moves faster than before.

No formula of the tick could say where this ship is. The program cannot
know ahead of time what you will press, so it has to remember where the
ship was and ask what you are holding now. That is what a state is for.

## Change it

Make these changes to your program. After each, press **Play** and click the
picture.

1. In `main`, change `speed: 4` to `speed: 8`. The ship moves twice as
   fast.
2. Change `.ArrowLeft` to `.A` and `.ArrowRight` to `.D`. The A
   and D keys steer the ship now. Type a dot where a key goes, and the
   page lists them all.
3. Add two lines to `step`, one for `up` with `.ArrowUp` and one for
   `down` with `.ArrowDown`. Then add `y: ship.y + up - down` after the
   `x` part, with a comma between them. The ship flies in four
   directions.
4. Press **Stuck?** in the bar of your program and choose **Replace**.
   Your program is back as it was before these changes, ready for the
   next part.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    space.{self, Ship}
end

fn main()
    start = Ship{x: 0, y: -60, speed: 4}

    canvas.run(start, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn scene(ship: Ship) -> Picture
    [space.sky(), Ship.draw(ship)]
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

## Predict it

You can make an input yourself, without pressing a key. `canvas.idle` is
the input with nothing held, and a changed copy of it can hold any keys
you write. This program draws nothing. It calls `step` with three inputs
it made. Decide what the three lines print, then press **Show me**.

```nomi-run predict
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    space.Ship
end

fn main()
    ship = Ship{x: 0, y: 0, speed: 4}
    nothing = canvas.idle
    right = {..canvas.idle, keys: Set[.ArrowRight]}
    both = {..canvas.idle, keys: Set[.ArrowRight, .ArrowLeft]}

    dbg step(ship, nothing).x
    dbg step(ship, right).x
    dbg step(ship, both).x
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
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
dbg line 12: step(ship, nothing).x = 0.0
dbg line 13: step(ship, right).x = 4.0
dbg line 14: step(ship, both).x = 0.0
-->

With nothing held the ship stays at 0. With the right arrow it moves to
4. With both arrows the two moves cancel. Each line prints its number
with a point, as in `4.0`, because `x` is a `Float`. `Set[.ArrowRight]`
makes a set with one key in it.

Because an input can be made this way, a test can check what a key does.
The first lesson below has three tests like that.

## A star to catch

The second part puts a star in the sky and keeps a score. Go on with
your program, the ship you steer. In this part you change it, step by
step, until the ship catches stars and the game counts them.

### A state with three parts

The state is now a `Game`, a new struct in `main.nomi`. It has a ship, a
star and a score. `Star` is in `space.nomi`, beside `Ship`, with a `draw`
of its own. In the import at the top of `main.nomi`, add `Star` beside
`Ship`. Then add `Game` below the import:

```nomi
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
```

`main` makes the first game: the ship at the bottom left, the star at
the top right, and a score of 0. Change `main` to this:

```nomi
fn main()
    start = Game{ship: Ship{x: -120, y: -60, speed: 4}, star: Star{x: 100, y: 60}, score: 0}

    canvas.run(start, step, scene)
end
```

`canvas.run` hands the state to `step` and to `scene`, so both take a
`Game` now. Rename the `step` you have to `steered`, and add this new
`step` above it. It hands back the game with its ship steered by the keys:

```nomi
fn step(game: Game, input: Input) -> Game
    {..game, ship: steered(game.ship, input)}
end
```

Then change `scene` to this, so it draws the star between the sky and the
ship:

```nomi
fn scene(game: Game) -> Picture
    [space.sky(), Star.draw(game.star), Ship.draw(game.ship)]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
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
    {..game, ship: steered(game.ship, input)}
end

fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

fn scene(game: Game) -> Picture
    [space.sky(), Star.draw(game.star), Ship.draw(game.ship)]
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

Press **Play** and click the picture. The star is at the top right, the
ship is at the bottom left, and the left and right arrows steer the ship
as before.

A part of a struct can be another struct: `game.ship` is a `Ship`, and
`game.ship.x` is that ship's `x`.

### Up and down

The star is above the ship, out of its reach. Change `steered` to this,
with lines for up and down:

```nomi
fn steered(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0
    up = if is_key_down(input, .ArrowUp) then ship.speed else 0
    down = if is_key_down(input, .ArrowDown) then ship.speed else 0

    {..ship, x: ship.x + right - left, y: ship.y + up - down}
end
```

<!-- edit here -->

```nomi-step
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
    [space.sky(), Star.draw(game.star), Ship.draw(game.ship)]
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

Press **Play**, click the picture, and fly the ship to the star with the
four arrow keys. Nothing happens when it gets there yet.

### What happens each tick

`step` follows the same plan as the bouncing ship in
[chapter 15](/book/remembering/#a-ship-that-bounces): make the moved
state, ask a question about it, and hand back one of two states. Change
`step` to this:

```nomi
fn step(game: Game, input: Input) -> Game
    moved = {..game, ship: steered(game.ship, input)}

    if has_caught(moved) then scored(moved) else moved
end
```

- `moved` is the game with its ship steered by the keys, the game `step`
  handed back before.
- `has_caught` answers `True` when the star is close to the ship: less than
  50 away to the left or right, and less than 30 away up or down.
- `scored` hands back a game with the next star and one more point.

When the star is not caught, `step` hands back `moved` as it is.

`scored` calls `next_star`, which makes the new star's place from the old
one. Add `has_caught`, `scored` and `next_star` below `is_key_down`:

```nomi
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
```

<!-- edit here -->

```nomi-step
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

    if has_caught(moved) then scored(moved) else moved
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
    [space.sky(), Star.draw(game.star), Ship.draw(game.ship)]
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

Press **Play**, click the picture, and fly the ship to the star. When you
catch it, a new star shows up somewhere else. The score goes up too, but
nothing draws it yet.

`next_star` adds a number and takes the remainder, as in
[chapter 9](/book/round-and-round/#what-is-left-over), so the star jumps
around the canvas and never leaves it. A place is a `Float`, so it calls
`Float.remainder`, which works as `Int.remainder` does. The places are not
random: the stars show up in the same order in every game.

### The score

`draw_score` turns the score into words. Inside a string, `${score}`
stands for the value of `score`, so a score of 3 makes the string
`"Score: 3"`. Add it at the end of `main.nomi`:

```nomi
fn draw_score(score: Int) -> Picture
    picture.text("Score: ${score}")
    |> picture.fill(.White)
    |> picture.move(0, 125)
end
```

`scene` draws the sky, then the star, the ship and the score, each on
top of the ones before it. Change `scene` to this:

```nomi
fn scene(game: Game) -> Picture
    [
        space.sky(),
        Star.draw(game.star),
        Ship.draw(game.ship),
        draw_score(game.score),
    ]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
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

    if has_caught(moved) then scored(moved) else moved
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

Press **Play** and click the picture: the score is at the top, and
catching the star adds one to it.

## Your turn

### Left as well

`step` should move the ship 4 to the right while the right arrow is held
and 4 to the left while the left arrow is held. It only knows the right
arrow. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    space.Ship
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0

    {..ship, x: ship.x + right}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

// The checks below run when you press Check. You don't need to change them.
test "nothing held"
    ship = Ship{x: 0, y: 0, speed: 4}

    assert step(ship, canvas.idle).x == 0
end

test "the right arrow"
    ship = Ship{x: 0, y: 0, speed: 4}
    right = {..canvas.idle, keys: Set[.ArrowRight]}

    assert step(ship, right).x == 4
end

test "the left arrow"
    ship = Ship{x: 0, y: 0, speed: 4}
    left = {..canvas.idle, keys: Set[.ArrowLeft]}

    assert step(ship, left).x == -4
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

```nomi-hint
Add a line for left, like the line for right, that asks about .ArrowLeft.
```

```nomi-hint
Take left away from the new x: ship.x + right - left.
```

```nomi-solution
// FILE: main.nomi
import
    std::canvas.{self, Input, Key}
    space.Ship
end

fn step(ship: Ship, input: Input) -> Ship
    right = if is_key_down(input, .ArrowRight) then ship.speed else 0
    left = if is_key_down(input, .ArrowLeft) then ship.speed else 0

    {..ship, x: ship.x + right - left}
end

fn is_key_down(input: Input, key: Key) -> Bool
    Set.contains(input.keys, key)
end

// The checks below run when you press Check. You don't need to change them.
test "nothing held"
    ship = Ship{x: 0, y: 0, speed: 4}

    assert step(ship, canvas.idle).x == 0
end

test "the right arrow"
    ship = Ship{x: 0, y: 0, speed: 4}
    right = {..canvas.idle, keys: Set[.ArrowRight]}

    assert step(ship, right).x == 4
end

test "the left arrow"
    ship = Ship{x: 0, y: 0, speed: 4}
    left = {..canvas.idle, keys: Set[.ArrowLeft]}

    assert step(ship, left).x == -4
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

### Close in both directions

`has_caught` should be `True` only when the star is close to the ship both
ways: less than 50 away to the left or right, and less than 30 away up or
down. It only looks left and right, so a star far above the ship counts
as caught. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import space.{Ship, Star}

struct Game
    ship:  Ship
    star:  Star
    score: Int
end

fn has_caught(game: Game) -> Bool
    game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
end

// The checks below run when you press Check. You don't need to change them.
test "the star is on the ship"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 10, y: 10}, score: 0}

    assert has_caught(game)
end

test "the star is far to the right"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 120, y: 0}, score: 0}

    assert not has_caught(game)
end

test "the star is far above"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 0, y: 100}, score: 0}

    assert not has_caught(game)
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

```nomi-hint
Ask a second question about y: game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30.
```

```nomi-hint
Join the question about x and the question about y with and.
```

```nomi-solution
// FILE: main.nomi
import space.{Ship, Star}

struct Game
    ship:  Ship
    star:  Star
    score: Int
end

fn has_caught(game: Game) -> Bool
    is_near_x = game.star.x > game.ship.x - 50 and game.star.x < game.ship.x + 50
    is_near_y = game.star.y > game.ship.y - 30 and game.star.y < game.ship.y + 30

    is_near_x and is_near_y
end

// The checks below run when you press Check. You don't need to change them.
test "the star is on the ship"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 10, y: 10}, score: 0}

    assert has_caught(game)
end

test "the star is far to the right"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 120, y: 0}, score: 0}

    assert not has_caught(game)
end

test "the star is far above"
    game = Game{ship: Ship{x: 0, y: 0, speed: 4}, star: Star{x: 0, y: 100}, score: 0}

    assert not has_caught(game)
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

### Show the score

This game counts the stars you catch and never shows the count. The goal
follows your keys and shows the score at the top. Fix `scene`.

```nomi-run lesson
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

    if has_caught(moved) then scored(moved) else moved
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
    [space.sky(), Star.draw(game.star), Ship.draw(game.ship)]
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
-->

```nomi-hint
draw_score is written and nothing calls it.
```

```nomi-hint
Add draw_score(game.score) to the end of the list in scene.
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
    star:  Star
    score: Int
end

fn main()
    start = Game{ship: Ship{x: -120, y: -60, speed: 4}, star: Star{x: 100, y: 60}, score: 0}

    canvas.run(start, step, scene)
end

fn step(game: Game, input: Input) -> Game
    moved = {..game, ship: steered(game.ship, input)}

    if has_caught(moved) then scored(moved) else moved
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

## What you learned

- `canvas.run` hands `step` an **input** each tick: what the player is
  doing at that tick.
- `input.keys` is a **set** of the names of the keys held down, and
  `Set.contains` asks whether a name is in it.
- A program that reads its input does not do the same thing every time,
  so it needs a state.
- A struct can have structs as parts. One state can hold a ship, a star
  and a score.
- `canvas.idle` is an input with nothing held. A changed copy of it lets
  a test check what a key does.
- `${name}` inside a string stands for the value of that name.

Next: [Change the game](/book/change-the-game/), the chapter that ends
Part 2.
