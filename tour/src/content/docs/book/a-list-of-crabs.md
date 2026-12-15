---
title: "18. A list of crabs"
description: "Learn Programming with Nomi, chapter 18: keep every crab of the game in one list, and do something with each of them with Iter.map."
---

The game of [chapter 17](/book/change-the-game/) has a narwhal, sand
dollars to gather, a count and walls. Nothing else lives in the sea. This
chapter puts crabs in it. It is the first chapter of Part 3, which is about
programs that work with many things at once.

Start with the program below. It is the game you finished in
[chapter 17](/book/change-the-game/#a-narwhal-that-glides), with one more
tab, `enemies.nomi`. It holds the crab you drew in
[chapter 7](/book/functions-that-use-functions/), which now takes its color
as an input. The input's type is `picture.Color`, the type of `.Orange` and
every other color. Nothing calls `crab` yet. Press **Play**, click the
picture and swim the narwhal around. In this chapter you change this
program, step by step, until crabs cross the sea.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(screen.wide / 2 - 70, row)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: enemies.nomi
//# The crabs in the arena.

import std::picture.{self, Picture}

fn eye(x: Float, y: Float) -> Picture
    [
        picture.circle(2)
        |> picture.fill(.White),

        picture.circle(1)
        |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(x, y)
end

fn crab(color: picture.Color) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs =
        [
            leg(-7, 3,  -5, 6,  color),
            leg(7,  3,  5,  6,  color),
            leg(-9, 1,  -6, 1,  color),
            leg(9,  1,  6,  1,  color),
            leg(-8, -2, -6, -2, color),
            leg(8,  -2, 6,  -2, color),
            leg(-7, -4, -5, -4, color),
            leg(7,  -4, 5,  -4, color),
            leg(-5, -5, -3, -5, color),
            leg(5,  -5, 3,  -5, color),
            leg(-3, 4,  0,  5,  color),
            leg(3,  4,  0,  5,  color),
        ]
        |> picture.group()

    claws =
        [claw(-12, color), claw(12, color)]
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

fn leg(x: Float, y: Float, across: Float, up: Float, color: picture.Color) -> Picture
    picture.line(across, up)
    |> picture.outline(color, 2)
    |> picture.move(x, y)
end

fn claw(x: Float, color: picture.Color) -> Picture
    picture.oval(6, 8)
    |> picture.fill(color)
    |> picture.move(x, 10)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        wanted = Drift{across: across * narwhal.speed, up: up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)

        // The tail beats only while the narwhal moves faster than 0.2 a
        // tick: while the drift's square is more than 0.2's.
        beat = if drift.across * drift.across + drift.up * drift.up > 0.2 * 0.2 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end

    // The drift a share of the way to the one that is wanted. Called every
    // tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
end

test "the narwhal glides: it speeds up over several ticks"
    right = {..canvas.idle, keys: [.ArrowRight]}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

// FILE: screen.nomi
//# The screen's size, and the sea floor drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
ok a sand dollar in reach is gathered and one out of reach is not
ok between keeps a number inside its limits
ok an eased drift goes a share of the way
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok the tail beats only while the narwhal moves
test result: ok. 9 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -17.67766952966369}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Save
Move{x: 130.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Sand dollars: 0", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -17.67766952966369}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(0.0, 1.5), (25.0, 0.0), (0.0, -1.5)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
Save
Move{x: 3.3, y: -1.2}
Line{x: 1.4, y: 2.4, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 7.3, y: -1.0}
Line{x: 1.4, y: 2.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 11.3, y: -0.75}
Line{x: 1.4, y: 1.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 15.3, y: -0.5}
Line{x: 1.4, y: 1.0, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Save
Move{x: 19.3, y: -0.25}
Line{x: 1.4, y: 0.5, color: Paint{red: 190, green: 175, blue: 140}, thickness: 0.35}
Restore
Restore
Curve{points: [(11.0, 0.0), (8.0, 6.484429065743945), (1.0, 9.326989619377162), (-8.0, 7.875432525951557), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-8.0, -7.624567474048443), (1.0, -9.173010380622838), (8.0, -6.515570934256055)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Save
Move{x: 130.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Sand dollars: 0", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
reads input
-->

## Five crabs in one list

One crab would be one more field in `Game`, one more line in `scene` and
one more line in `step`. Five crabs would be five of each. A list holds
them all in one field. In this
section the crabs stand still. Later in this chapter they walk.

### A list in the state

A crab in the game is an `Enemy`, named so because sharks join the crabs
later: a struct with one field, its `place`, and its own `draw`. Open
`enemies.nomi`, the second tab. Add `narwhal.Place` to its import, and add
`Enemy` below the import:

```nomi
import
    std::picture.{self, Picture}
    narwhal.Place
end

struct Enemy
    place: Place

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end
```

`Game`, in `main.nomi`, gets a fourth field, `enemies`. Its type is
`List<Enemy>`, a list of enemies. You have written lists since
[chapter 3](/book/many-shapes/), with square brackets and commas. Those
were lists of pictures. A list can hold values of any type, as long as
every item has the same type. Add `enemies.Enemy` to the import at the top
of `main.nomi`, and the new field to `Game`:

```nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
```

`fresh` writes the five crabs into a list, `crabs`, one on each line, and
puts it in the game as `enemies`. Change `fresh` to this:

```nomi
fn fresh() -> Game
    crabs = [
        Enemy{place: Place{x: -170, y: -100}},
        Enemy{place: Place{x: -100, y: -40}},
        Enemy{place: Place{x: -30, y: 20}},
        Enemy{place: Place{x: 40, y: 80}},
        Enemy{place: Place{x: 110, y: -70}},
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    crabs = [
        Enemy{place: Place{x: -170, y: -100}},
        Enemy{place: Place{x: -100, y: -40}},
        Enemy{place: Place{x: -30, y: 20}},
        Enemy{place: Place{x: 40, y: 80}},
        Enemy{place: Place{x: 110, y: -70}},
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(screen.wide / 2 - 70, row)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Place
end

struct Enemy
    place: Place

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end

fn eye(x: Float, y: Float) -> Picture
    [
        picture.circle(2)
        |> picture.fill(.White),

        picture.circle(1)
        |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(x, y)
end

fn crab(color: picture.Color) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs =
        [
            leg(-7, 3,  -5, 6,  color),
            leg(7,  3,  5,  6,  color),
            leg(-9, 1,  -6, 1,  color),
            leg(9,  1,  6,  1,  color),
            leg(-8, -2, -6, -2, color),
            leg(8,  -2, 6,  -2, color),
            leg(-7, -4, -5, -4, color),
            leg(7,  -4, 5,  -4, color),
            leg(-5, -5, -3, -5, color),
            leg(5,  -5, 3,  -5, color),
            leg(-3, 4,  0,  5,  color),
            leg(3,  4,  0,  5,  color),
        ]
        |> picture.group()

    claws =
        [claw(-12, color), claw(12, color)]
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

fn leg(x: Float, y: Float, across: Float, up: Float, color: picture.Color) -> Picture
    picture.line(across, up)
    |> picture.outline(color, 2)
    |> picture.move(x, y)
end

fn claw(x: Float, color: picture.Color) -> Picture
    picture.oval(6, 8)
    |> picture.fill(color)
    |> picture.move(x, 10)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        wanted = Drift{across: across * narwhal.speed, up: up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)

        // The tail beats only while the narwhal moves faster than 0.2 a
        // tick: while the drift's square is more than 0.2's.
        beat = if drift.across * drift.across + drift.up * drift.up > 0.2 * 0.2 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end

    // The drift a share of the way to the one that is wanted. Called every
    // tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
end

test "the narwhal glides: it speeds up over several ticks"
    right = {..canvas.idle, keys: [.ArrowRight]}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

// FILE: screen.nomi
//# The screen's size, and the sea floor drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

Press **Play**. The game holds five crabs now, but you see none of them,
because `scene` does not draw them yet.

### Something for each crab

`scene` needs a picture of every crab. Add one line to its list, after the
sand dollar and before the narwhal, so the narwhal swims over the crabs:

```nomi
// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, Enemy.draw),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    crabs = [
        Enemy{place: Place{x: -170, y: -100}},
        Enemy{place: Place{x: -100, y: -40}},
        Enemy{place: Place{x: -30, y: 20}},
        Enemy{place: Place{x: 40, y: 80}},
        Enemy{place: Place{x: 110, y: -70}},
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, Enemy.draw),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(screen.wide / 2 - 70, row)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Place
end

struct Enemy
    place: Place

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end

fn eye(x: Float, y: Float) -> Picture
    [
        picture.circle(2)
        |> picture.fill(.White),

        picture.circle(1)
        |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(x, y)
end

fn crab(color: picture.Color) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs =
        [
            leg(-7, 3,  -5, 6,  color),
            leg(7,  3,  5,  6,  color),
            leg(-9, 1,  -6, 1,  color),
            leg(9,  1,  6,  1,  color),
            leg(-8, -2, -6, -2, color),
            leg(8,  -2, 6,  -2, color),
            leg(-7, -4, -5, -4, color),
            leg(7,  -4, 5,  -4, color),
            leg(-5, -5, -3, -5, color),
            leg(5,  -5, 3,  -5, color),
            leg(-3, 4,  0,  5,  color),
            leg(3,  4,  0,  5,  color),
        ]
        |> picture.group()

    claws =
        [claw(-12, color), claw(12, color)]
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

fn leg(x: Float, y: Float, across: Float, up: Float, color: picture.Color) -> Picture
    picture.line(across, up)
    |> picture.outline(color, 2)
    |> picture.move(x, y)
end

fn claw(x: Float, color: picture.Color) -> Picture
    picture.oval(6, 8)
    |> picture.fill(color)
    |> picture.move(x, 10)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        wanted = Drift{across: across * narwhal.speed, up: up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)

        // The tail beats only while the narwhal moves faster than 0.2 a
        // tick: while the drift's square is more than 0.2's.
        beat = if drift.across * drift.across + drift.up * drift.up > 0.2 * 0.2 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end

    // The drift a share of the way to the one that is wanted. Called every
    // tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
end

test "the narwhal glides: it speeds up over several ticks"
    right = {..canvas.idle, keys: [.ArrowRight]}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

// FILE: screen.nomi
//# The screen's size, and the sea floor drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

Press **Play**. Five orange crabs stand on the sea floor, and the narwhal
swims over them. They stand still, because `step` does not move them.

The new line works in two parts:

- `Iter.map(game.enemies, Enemy.draw)` calls `Enemy.draw` once for each
  crab and hands on the five pictures, in the same order. `Enemy.draw` has
  no parentheses after it, because you are not calling it. You are handing
  it to `Iter.map`, which calls it, as you handed `scene` to
  `canvas.animate` in
  [chapter 8](/book/time-is-a-number/#handing-over-a-function).
- The two dots in front put each of those pictures into the list, where
  the line stands. They work as the two dots of a changed copy,
  `{..game, ...}`, which bring in every field of the struct.

`Iter` is short for "iterate", which means to go through things one after
another.

Nothing in the new line says five. It works for one crab, for fifty, and
for none.

## Change it

Make these changes to your program, and press **Play** after each.

1. In `fresh`, add a sixth crab to the list:
   `Enemy{place: Place{x: 150, y: 20}},` on a line of its own. Nothing
   else has to change.
2. Take out every crab but one. The program still runs.
3. In `enemies.nomi`, the second tab, change `.Orange` in `Enemy.draw` to
   `.Red`. Every crab changes, because `Iter.map` calls the same function
   for each of them.
4. In `scene`, take out the two dots in front of `Iter.map`. The message
   says the list expected a `Picture` and got an `Iter<Picture>`, pictures
   not yet put in. Put the dots back.
5. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes, ready for
   the next part.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    crabs = [
        Enemy{place: Place{x: -170, y: -100}},
        Enemy{place: Place{x: -100, y: -40}},
        Enemy{place: Place{x: -30, y: 20}},
        Enemy{place: Place{x: 40, y: 80}},
        Enemy{place: Place{x: 110, y: -70}},
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// One tick of the game.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    cleared = Game.gathered(game, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, Enemy.draw),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(screen.wide / 2 - 70, row)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Place
end

struct Enemy
    place: Place

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end

fn eye(x: Float, y: Float) -> Picture
    [
        picture.circle(2)
        |> picture.fill(.White),

        picture.circle(1)
        |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(x, y)
end

fn crab(color: picture.Color) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs =
        [
            leg(-7, 3,  -5, 6,  color),
            leg(7,  3,  5,  6,  color),
            leg(-9, 1,  -6, 1,  color),
            leg(9,  1,  6,  1,  color),
            leg(-8, -2, -6, -2, color),
            leg(8,  -2, 6,  -2, color),
            leg(-7, -4, -5, -4, color),
            leg(7,  -4, 5,  -4, color),
            leg(-5, -5, -3, -5, color),
            leg(5,  -5, 3,  -5, color),
            leg(-3, 4,  0,  5,  color),
            leg(3,  4,  0,  5,  color),
        ]
        |> picture.group()

    claws =
        [claw(-12, color), claw(12, color)]
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

fn leg(x: Float, y: Float, across: Float, up: Float, color: picture.Color) -> Picture
    picture.line(across, up)
    |> picture.outline(color, 2)
    |> picture.move(x, y)
end

fn claw(x: Float, color: picture.Color) -> Picture
    picture.oval(6, 8)
    |> picture.fill(color)
    |> picture.move(x, 10)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        wanted = Drift{across: across * narwhal.speed, up: up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)

        // The tail beats only while the narwhal moves faster than 0.2 a
        // tick: while the drift's square is more than 0.2's.
        beat = if drift.across * drift.across + drift.up * drift.up > 0.2 * 0.2 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end

    // The drift a share of the way to the one that is wanted. Called every
    // tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
end

test "the narwhal glides: it speeds up over several ticks"
    right = {..canvas.idle, keys: [.ArrowRight]}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

// FILE: screen.nomi
//# The screen's size, and the sea floor drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

## Any list, any function

`Iter.map` is not only for crabs. In [chapter 6](/book/your-own-shapes/) a
row of sand dollars was a list with one call of `sand_dollar` for each
place. The program below starts from a list of the places and maps
`sand_dollar` over it.

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    [..Iter.map([-120, -60, 0, 60, 120], sand_dollar)]
    |> picture.group()
    |> canvas.show()
end

fn sand_dollar(x: Float) -> picture.Picture
    picture.circle(10)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(x, -130)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -120.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -60.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 60.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 120.0, y: -130.0}
Circle{radius: 10.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

Numbers go in and pictures come out. The items `Iter.map` hands on can
have a different type from the items it was given. What has to fit is the
function: it takes one item of the list as its input.

Add a sixth number to the list and press **Run**. A sixth sand dollar
appears.

## Predict it

This program draws nothing. It maps `double` over a list of numbers, then
prints the result and the list it started from. Decide what the two lines
print, then press **Show me**.

```nomi-run predict
fn main()
    numbers = [1, 2, 3]

    doubles = [..Iter.map(numbers, double)]

    dbg doubles
    dbg numbers
end

fn double(n: Int) -> Int
    n * 2
end
```
<!-- expect
dbg line 6: doubles = [2, 4, 6]
dbg line 7: numbers = [1, 2, 3]
-->

`doubles` is `[2, 4, 6]`: each number went through `double`, and the two
dots put the results in a new list. `numbers` is still `[1, 2, 3]`.
`Iter.map` makes new values and leaves the list it was given alone, as a
changed copy of a struct leaves the struct alone.

## Crabs that cross

A game changes because `step` makes a new state from the old one each
tick. A list in the state changes the same way: `step` makes a new list
from the old one, and `Iter.map` is how.

Go on with your program, the standing crabs.

`stepped` makes the next crab from one crab: 1.2 to the left, or back in
at the right once it is past the left edge. It is a rule about one crab
and knows nothing about lists. The edge is half the screen's width and 15
more, so a crab is out of sight before it comes back. In `enemies.nomi`,
add `screen` to the import, and add `stepped` to `Enemy`, so that the
import and `Enemy` read:

```nomi
import
    std::picture.{self, Picture}
    narwhal.Place
    screen
end

struct Enemy
    place: Place

    /// A crab walks left 1.2 a tick. Past the left edge, it comes back in at
    /// the right.
    fn stepped(enemy: Enemy) -> Enemy
        edge = screen.wide / 2 + 15
        x = enemy.place.x - 1.2

        {..enemy, place: Place{x: if x < -edge then edge else x, y: enemy.place.y}}
    end

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end
```

A test pins the rule down with two crabs: one in the middle, and one on
the left edge, which one step takes past it. Add it at the bottom of
`enemies.nomi`:

```nomi
test "a crab walks left 1.2 a tick, and past the left edge it comes back at the right"
    walking = Enemy.stepped(Enemy{place: Place{x: 0, y: 30}})
    wrapped = Enemy.stepped(Enemy{place: Place{x: -215, y: 30}})

    assert walking.place == Place{x: -1.2, y: 30}
    assert wrapped.place == Place{x: 215, y: 30}
end
```

`advanced` makes the next game, with every crab stepped. It maps the rule
over the crabs and puts what comes out in a new list, with `[..` in front
and `]` after, because the `enemies` field is a `List<Enemy>`. In
`main.nomi`, add it to `Game`, above `gathered`:

```nomi
    fn advanced(game: Game) -> Game
        {..game, enemies: [..Iter.map(game.enemies, Enemy.stepped)]}
    end
```

Its test, at the bottom of `main.nomi`, checks that every crab moves, in
the same order. It asks `Enemy.stepped` for each answer, so it still holds
if you change how far a crab walks:

```nomi
test "every crab takes its step each tick"
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game)

    assert moved.enemies == [Enemy.stepped(one), Enemy.stepped(two)]
end
```

`step` calls it before the narwhal gathers. Change `step` to this:

```nomi
// The stages run in this order: the enemies advance, and the narwhal
// gathers what is in reach.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game)

    cleared = Game.gathered(moved, narwhal)

    {..cleared, narwhal:}
end
```

Last, the crabs should walk in from past the right edge. In `fresh`, add
400 to each crab's `x`:

```nomi
    crabs = [
        Enemy{place: Place{x: 230, y: -100}},
        Enemy{place: Place{x: 300, y: -40}},
        Enemy{place: Place{x: 370, y: 20}},
        Enemy{place: Place{x: 440, y: 80}},
        Enemy{place: Place{x: 510, y: -70}},
    ]
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.{Narwhal, Place}
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    fn advanced(game: Game) -> Game
        {..game, enemies: [..Iter.map(game.enemies, Enemy.stepped)]}
    end

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        across = game.sand_dollar.x - narwhal.place.x
        up = game.sand_dollar.y - narwhal.place.y

        if across < 25 and across > -25 and up < 25 and up > -25 then
            next = Place{
                x: Float.remainder(game.sand_dollar.x + 280, 300) - 150,
                y: Float.remainder(game.sand_dollar.y + 190, 200) - 100,
            }

            {..game, sand_dollar: next, dollars: game.dollars + 1}
        else
            game
        end
    end
end

fn main()
    canvas.run(fresh(), step, scene)
end

fn fresh() -> Game
    crabs = [
        Enemy{place: Place{x: 230, y: -100}},
        Enemy{place: Place{x: 300, y: -40}},
        Enemy{place: Place{x: 370, y: 20}},
        Enemy{place: Place{x: 440, y: 80}},
        Enemy{place: Place{x: 510, y: -70}},
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// The stages run in this order: the enemies advance, and the narwhal
// gathers what is in reach.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game)

    cleared = Game.gathered(moved, narwhal)

    {..cleared, narwhal:}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, Enemy.draw),
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> Place.moved_to(place)
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    picture.text("Sand dollars: ${game.dollars}")
    |> picture.scale(45%)
    |> picture.fill(.White)
    |> picture.move(screen.wide / 2 - 70, row)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh()
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game)

    assert moved.enemies == [Enemy.stepped(one), Enemy.stepped(two)]
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Place
    screen
end

struct Enemy
    place: Place

    /// A crab walks left 1.2 a tick. Past the left edge, it comes back in at
    /// the right.
    fn stepped(enemy: Enemy) -> Enemy
        edge = screen.wide / 2 + 15
        x = enemy.place.x - 1.2

        {..enemy, place: Place{x: if x < -edge then edge else x, y: enemy.place.y}}
    end

    fn draw(enemy: Enemy) -> Picture
        Place.moved_to(crab(.Orange), enemy.place)
    end
end

fn eye(x: Float, y: Float) -> Picture
    [
        picture.circle(2)
        |> picture.fill(.White),

        picture.circle(1)
        |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(x, y)
end

fn crab(color: picture.Color) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs =
        [
            leg(-7, 3,  -5, 6,  color),
            leg(7,  3,  5,  6,  color),
            leg(-9, 1,  -6, 1,  color),
            leg(9,  1,  6,  1,  color),
            leg(-8, -2, -6, -2, color),
            leg(8,  -2, 6,  -2, color),
            leg(-7, -4, -5, -4, color),
            leg(7,  -4, 5,  -4, color),
            leg(-5, -5, -3, -5, color),
            leg(5,  -5, 3,  -5, color),
            leg(-3, 4,  0,  5,  color),
            leg(3,  4,  0,  5,  color),
        ]
        |> picture.group()

    claws =
        [claw(-12, color), claw(12, color)]
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

fn leg(x: Float, y: Float, across: Float, up: Float, color: picture.Color) -> Picture
    picture.line(across, up)
    |> picture.outline(color, 2)
    |> picture.move(x, y)
end

fn claw(x: Float, color: picture.Color) -> Picture
    picture.oval(6, 8)
    |> picture.fill(color)
    |> picture.move(x, 10)
end

test "a crab walks left 1.2 a tick, and past the left edge it comes back at the right"
    walking = Enemy.stepped(Enemy{place: Place{x: 0, y: 30}})
    wrapped = Enemy.stepped(Enemy{place: Place{x: -215, y: 30}})

    assert walking.place == Place{x: -1.2, y: 30}
    assert wrapped.place == Place{x: 215, y: 30}
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            speed:  2.5,
        }
    end

    /// One tick of swimming the way the player steers, kept inside the walls.
    fn steered(narwhal: Narwhal, input: Input) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        across = axis(
            down?(input, .ArrowRight) or down?(input, .D),
            down?(input, .ArrowLeft) or down?(input, .A),
        )

        up = axis(
            down?(input, .ArrowUp) or down?(input, .W),
            down?(input, .ArrowDown) or down?(input, .S),
        )

        wanted = Drift{across: across * narwhal.speed, up: up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)

        // The tail beats only while the narwhal moves faster than 0.2 a
        // tick: while the drift's square is more than 0.2's.
        beat = if drift.across * drift.across + drift.up * drift.up > 0.2 * 0.2 then 1 else 0

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            age:    narwhal.age + 1,
            stroke: narwhal.stroke + beat,
            facing: if across == 0 then narwhal.facing else across,
        }
    end

    /// The narwhal at its place, its tail moving with its strokes.
    /// The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        shape =
            [
                tail(narwhal.stroke),
                tusk(),
                body(narwhal.stroke),
                flipper(narwhal.stroke),
                eye(narwhal.age),
            ]
            |> picture.group()

        shown = if narwhal.facing < 0 then picture.flip(shape) else shape

        Place.moved_to(shown, narwhal.place)
    end
end

// A point in the arena.
struct Place
    x: Float
    y: Float

    /// `shape`, moved from the middle of the arena to `place`.
    fn moved_to(shape: Picture, place: Place) -> Picture
        picture.move(shape, place.x, place.y)
    end
end

// How far a thing moves each tick, across and up.
struct Drift
    across: Float
    up:     Float

    fn still() -> Drift
        Drift{across: 0, up: 0}
    end

    // The drift a share of the way to the one that is wanted. Called every
    // tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

// 1 when `forward` is held, -1 for `back`, 0 for both or neither.
fn axis(forward: Bool, back: Bool) -> Float
    ahead = if forward then 1.0 else 0.0
    behind = if back then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, key: Key) -> Bool
    Set.contains?(input.keys, key)
end

//! assert swing(0) == -10
//! assert swing(20) == 10
//! assert swing(40) == swing(0)
//! assert Float.equal_within?(swing(10), 0, 0.001)
//
fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

//! assert blinking?(0)
//! assert blinking?(5)
//! assert not blinking?(6)
//! assert blinking?(60)
//
fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
//! assert curl(11, 9) == 0
//! assert curl(-23, 9) == 9
//
fn curl(x: Float, pull: Float) -> Float
    along = (11 - x) / 34

    pull * along * along
end

fn tail(tick: Int) -> Picture
    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5))
    |> picture.move(-22, 2.5 + curl(-22, swing(tick) / 5))
end

fn body(tick: Int) -> Picture
    pull = swing(tick) / 5

    // Each point of the body at rest, pulled by the curl at its place.
    picture.curve([
        (11,    0 + curl(11, pull)),
        (8,     6.5 + curl(8, pull)),
        (1,     9.5 + curl(1, pull)),
        (-8,    8.5 + curl(-8, pull)),
        (-16,   5.5 + curl(-16, pull)),
        (-23,   3.5 + curl(-23, pull)),
        (-23.5, 1 + curl(-23.5, pull)),
        (-17,   -2.5 + curl(-17, pull)),
        (-8,    -7 + curl(-8, pull)),
        (1,     -9 + curl(1, pull)),
        (8,     -6.5 + curl(8, pull)),
    ])
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(0, 1.5), (25, 0), (0, -1.5)])
        |> picture.fill(.Rgb((240, 232, 208)))

    [horn, groove(4, 2.4), groove(8, 2), groove(12, 1.5), groove(16, 1), groove(20, 0.5)]
    |> picture.group()
    |> picture.move(8, 1)
end

fn groove(x: Float, tall: Float) -> Picture
    picture.line(1.4, tall)
    |> picture.outline(.Rgb((190, 175, 140)), 0.35)
    |> picture.move(x - 0.7, 0 - tall / 2)
end

fn eye(tick: Int) -> Picture
    tall = if blinking?(tick) then 0.6 else 3.2

    picture.oval(2.6, tall)
    |> picture.fill(.Rgb((20, 30, 48)))
    |> picture.move(5, 3)
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
end

test "the narwhal glides: it speeds up over several ticks"
    right = {..canvas.idle, keys: [.ArrowRight]}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..canvas.idle, keys: [.ArrowRight]}

    far = Narwhal.steered({..Narwhal.new(), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "the tail beats only while the narwhal moves"
    still = Narwhal.steered(Narwhal.new(), canvas.idle)
    moving = Narwhal.steered(Narwhal.new(), {..canvas.idle, keys: [.ArrowRight]})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

// FILE: screen.nomi
//# The screen's size, and the sea floor drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```

Press **Play**. The crabs walk in from the right one after another, cross
the sea, and come back in at the right.

The program maps over its crabs twice each tick: in `scene` to make
pictures, and in `step` to make the next crabs.

The game now has five crabs that cross the sea. For now a crab walks
under the narwhal and nothing happens; chapters 20 and 21 change that.

## Your turn

### Ten to the right

`all_nudged` should hand back the crabs it was given, each moved 10 to the
right. `nudged` moves one crab and is already written. `all_nudged` hands
the list back as it was. Fix it until all three tests pass.

```nomi-run lesson
// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place
end

fn all_nudged(crabs: List<Enemy>) -> List<Enemy>
    crabs
end

fn nudged(enemy: Enemy) -> Enemy
    {..enemy, place: Place{x: enemy.place.x + 10, y: enemy.place.y}}
end

// The checks below run when you press Check. You don't need to change them.
test "two crabs both move 10 to the right"
    crabs = [
        Enemy{place: Place{x: 0, y: 0}},
        Enemy{place: Place{x: 50, y: 20}},
    ]

    assert all_nudged(crabs) == [
        Enemy{place: Place{x: 10, y: 0}},
        Enemy{place: Place{x: 60, y: 20}},
    ]
end

test "one crab moves"
    crab = Enemy{place: Place{x: -5, y: 7}}
    moved = Enemy{place: Place{x: 5, y: 7}}

    assert all_nudged([crab]) == [moved]
end

test "no crabs stay no crabs"
    assert all_nudged([]) == []
end
```

```nomi-hint
Iter.map(crabs, nudged) calls nudged once for each crab.
```

```nomi-hint
Put what it hands on in a list with two dots in front: [..Iter.map(crabs, nudged)].
```

```nomi-solution
// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place
end

fn all_nudged(crabs: List<Enemy>) -> List<Enemy>
    [..Iter.map(crabs, nudged)]
end

fn nudged(enemy: Enemy) -> Enemy
    {..enemy, place: Place{x: enemy.place.x + 10, y: enemy.place.y}}
end

// The checks below run when you press Check. You don't need to change them.
test "two crabs both move 10 to the right"
    crabs = [
        Enemy{place: Place{x: 0, y: 0}},
        Enemy{place: Place{x: 50, y: 20}},
    ]

    assert all_nudged(crabs) == [
        Enemy{place: Place{x: 10, y: 0}},
        Enemy{place: Place{x: 60, y: 20}},
    ]
end

test "one crab moves"
    crab = Enemy{place: Place{x: -5, y: 7}}
    moved = Enemy{place: Place{x: 5, y: 7}}

    assert all_nudged([crab]) == [moved]
end

test "no crabs stay no crabs"
    assert all_nudged([]) == []
end
```

### A bubble for each crab

Here the crabs are only shells. `bubble` is written: it makes a small
white ring a little above one crab. Nothing calls it yet. In the goal
there is a bubble above every crab. Add the bubbles to the list in
`scene`, after the crabs.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place

    // The crab's shell. The game draws its legs, claws and eyes too.
    fn draw(enemy: Enemy) -> Picture
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(.Orange)
        |> picture.move(enemy.place.x, enemy.place.y)
    end
end

fn main()
    crabs = [
        Enemy{place: Place{x: -120, y: -60}},
        Enemy{place: Place{x: -20, y: 40}},
        Enemy{place: Place{x: 90, y: -10}},
    ]

    canvas.show(scene(crabs))
end

fn scene(crabs: List<Enemy>) -> Picture
    [floor(), ..Iter.map(crabs, Enemy.draw)]
    |> picture.group()
end

// A bubble a little above one crab.
fn bubble(enemy: Enemy) -> Picture
    picture.circle(3)
    |> picture.outline(.White, 1)
    |> picture.move(enemy.place.x, enemy.place.y + 14)
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: -60.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 40.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: -10.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

```nomi-hint
It looks like the crabs' line, with bubble in place of Enemy.draw.
```

```nomi-hint
Add ..Iter.map(crabs, bubble) to the list in scene, after ..Iter.map(crabs, Enemy.draw).
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place

    // The crab's shell. The game draws its legs, claws and eyes too.
    fn draw(enemy: Enemy) -> Picture
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(.Orange)
        |> picture.move(enemy.place.x, enemy.place.y)
    end
end

fn main()
    crabs = [
        Enemy{place: Place{x: -120, y: -60}},
        Enemy{place: Place{x: -20, y: 40}},
        Enemy{place: Place{x: 90, y: -10}},
    ]

    canvas.show(scene(crabs))
end

fn scene(crabs: List<Enemy>) -> Picture
    [floor(), ..Iter.map(crabs, Enemy.draw), ..Iter.map(crabs, bubble)]
    |> picture.group()
end

// A bubble a little above one crab.
fn bubble(enemy: Enemy) -> Picture
    picture.circle(3)
    |> picture.outline(.White, 1)
    |> picture.move(enemy.place.x, enemy.place.y + 14)
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: -60.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 40.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: -10.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -120.0, y: -46.0}
Circle{radius: 3.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 1.0})}
Restore
Save
Move{x: -20.0, y: 54.0}
Circle{radius: 3.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 1.0})}
Restore
Save
Move{x: 90.0, y: 4.0}
Circle{radius: 3.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 1.0})}
Restore
-->

### Crabs that climb

`step` moves the crabs by mapping `Enemy.stepped` over them. `stepped`
hands its crab back as it was, so the crabs stand still. In the goal each
crab walks up 2 every tick, and one that goes past the top edge, where `y`
is more than 165, comes back in at the bottom, at -165. Change only
`stepped`: the list code stays as it is, because `Iter.map` does not care
what the rule is.

```nomi-run lesson
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
end

// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place

    fn stepped(enemy: Enemy) -> Enemy
        enemy
    end

    // The crab's shell. The game draws its legs, claws and eyes too.
    fn draw(enemy: Enemy) -> Picture
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(.Orange)
        |> picture.move(enemy.place.x, enemy.place.y)
    end
end

fn main()
    crabs = [
        Enemy{place: Place{x: -120, y: -60}},
        Enemy{place: Place{x: -20, y: 40}},
        Enemy{place: Place{x: 90, y: 120}},
    ]

    canvas.run(crabs, step, scene)
end

fn step(crabs: List<Enemy>, _input: Input) -> List<Enemy>
    [..Iter.map(crabs, Enemy.stepped)]
end

fn scene(crabs: List<Enemy>) -> Picture
    [floor(), ..Iter.map(crabs, Enemy.draw)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: -60.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 40.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: 120.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: -60.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 40.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: 120.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

```nomi-hint
Write stepped the way the game's stepped was written earlier in the chapter, with y in place of x, and adding 2 instead of taking away 1.2.
```

```nomi-hint
Work out y = enemy.place.y + 2. Then hand back {..enemy, place: Place{x: enemy.place.x, y: if y > 165 then -165 else y}}.
```

```nomi-solution
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
end

// A point in the arena.
struct Place
    x: Float
    y: Float
end

struct Enemy
    place: Place

    fn stepped(enemy: Enemy) -> Enemy
        y = enemy.place.y + 2

        {..enemy, place: Place{x: enemy.place.x, y: if y > 165 then -165 else y}}
    end

    // The crab's shell. The game draws its legs, claws and eyes too.
    fn draw(enemy: Enemy) -> Picture
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(.Orange)
        |> picture.move(enemy.place.x, enemy.place.y)
    end
end

fn main()
    crabs = [
        Enemy{place: Place{x: -120, y: -60}},
        Enemy{place: Place{x: -20, y: 40}},
        Enemy{place: Place{x: 90, y: 120}},
    ]

    canvas.run(crabs, step, scene)
end

fn step(crabs: List<Enemy>, _input: Input) -> List<Enemy>
    [..Iter.map(crabs, Enemy.stepped)]
end

fn scene(crabs: List<Enemy>) -> Picture
    [floor(), ..Iter.map(crabs, Enemy.draw)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: -60.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 40.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: 120.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: 0.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -20.0, y: 100.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 90.0, y: -151.0}
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

## What you learned

- A list can hold structs. Its type names what is in it: `List<Enemy>`.
- A list can be a field of the state, so one field holds every crab.
- `Iter.map` calls a function once for each item of a list and hands on
  the results, in the same order.
- A function handed to another function is written by its name, with no
  parentheses.
- Two dots in a list put in everything `Iter.map` hands on:
  `[..Iter.map(crabs, nudged)]`.
- `Iter.map` makes new values. The list it was given stays as it was.
- A program written with `Iter.map` does not say how many items there
  are.

Next: [A function with no name](/book/a-function-with-no-name/), where the
crabs follow the narwhal, with a function that has no name.
