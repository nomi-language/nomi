---
title: "20. Keeping some"
description: "Learn Programming with Nomi, chapter 20: keep the items of a list that a function answers True for with Iter.filter, and let a crab that touches the narwhal bite and be gone."
---

In [chapter 19](/book/a-function-with-no-name/) the crabs followed the
narwhal, and walked straight through it. In this chapter a crab that
touches the narwhal bites and is gone. It leaves the list of enemies, and
you meet the function that keeps some items of a list and drops the rest.

Start with the program below. It is the game from the end of
[chapter 19](/book/a-function-with-no-name/). Press **Play**, then click
the picture and swim with the arrow keys: the crabs walk toward the
narwhal, and pass through it. You change this program, step by step,
until a crab that reaches the narwhal bites.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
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

    moved = Game.advanced(game, narwhal)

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
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Enemy
    place: Place

    /// A crab walks toward the narwhal, 1.2 a tick.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, 1.2)}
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

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3,  -5, 6),
        (7,  3,  5,  6),
        (-9, 1,  -6, 1),
        (9,  1,  6,  1),
        (-8, -2, -6, -2),
        (8,  -2, 6,  -2),
        (-7, -4, -5, -4),
        (7,  -4, 5,  -4),
        (-5, -5, -3, -5),
        (5,  -5, 3,  -5),
        (-3, 4,  0,  5),
        (3,  4,  0,  5),
    ]

    legs =
        limbs
        |> Iter.map(fn (x, y, across, up) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    claws =
        [-12.0, 12.0]
        |> Iter.map(fn x ->
            picture.oval(6, 8)
            |> picture.fill(color)
            |> picture.move(x, 10)
        end)
        |> Iter.to_list()
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    place.{Drift, Place, between}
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

    // The body at rest. Each point is then pulled by the curl at its place.
    still: List<(Float, Float)> = [
        (11,    0),
        (8,     6.5),
        (1,     9.5),
        (-8,    8.5),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-8,    -7),
        (1,     -9),
        (8,     -6.5),
    ]

    still
    |> Iter.map(fn (x, y) -> (x, y + curl(x, pull)))
    |> Iter.to_list()
    |> picture.curve()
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

// FILE: place.nomi
//# A point in the arena, and how fast a thing is moving.

import std::picture.{self, Picture}

struct Place
    x: Float
    y: Float

    /// `from`, moved toward `to` by at most `pace` across and `pace` up.
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
    //
    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    /// The drift a share of the way to the one that is wanted. Called every
    /// tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end
end

/// `n`, or `low` or `high` if it is past one of them.
//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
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
ok every crab takes its step each tick
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok the tail beats only while the narwhal moves
ok between keeps a number inside its limits
ok toward moves no farther than the pace, and stops on arrival
ok an eased drift goes a share of the way
test result: ok. 11 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 100.0, y: 60.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 230.0, y: -100.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 300.0, y: -40.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 370.0, y: 20.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 440.0, y: 80.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 510.0, y: -70.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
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
Move{x: 194.00000000000034, y: -63.999999999999915}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 264.00000000000034, y: -3.9999999999999964}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 334.00000000000034, y: 0.0}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 404.00000000000034, y: 43.999999999999915}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: 474.00000000000034, y: -33.999999999999915}
Save
Move{x: -7.0, y: 3.0}
Line{x: -5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: 3.0}
Line{x: 5.0, y: 6.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -9.0, y: 1.0}
Line{x: -6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 9.0, y: 1.0}
Line{x: 6.0, y: 1.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -8.0, y: -2.0}
Line{x: -6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 8.0, y: -2.0}
Line{x: 6.0, y: -2.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -7.0, y: -4.0}
Line{x: -5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 7.0, y: -4.0}
Line{x: 5.0, y: -4.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -5.0, y: -5.0}
Line{x: -3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 5.0, y: -5.0}
Line{x: 3.0, y: -5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: 3.0, y: 4.0}
Line{x: 0.0, y: 5.0, color: Paint{red: 255, green: 165, blue: 0}, thickness: 2.0}
Restore
Save
Move{x: -12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 12.0, y: 10.0}
Oval{width: 6.0, height: 8.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Curve{points: [(-9.0, 0.0), (-6.0, 5.0), (6.0, 5.0), (9.0, 0.0), (6.0, -5.0), (-6.0, -5.0)], fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Save
Move{x: -3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 3.0, y: 10.0}
Circle{radius: 2.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Circle{radius: 1.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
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

## How far apart

The game asks how far apart two things are in more than one place. Is
the sand dollar in reach? Is the narwhal moving? Has a crab reached it?
So the distance gets a function of its own.

`Float.hypot` takes how far across and how far up, and hands back how far
that is in a straight line, as a fish swims it. For 3 across and 4 up it
is 5, less than the 7 you swim going across first and then up.

In `place.nomi`, change the comment at the top, and add `distance` to
`Place`, above `toward`:

```nomi
//# A point in the arena, distances between points, and how fast a thing is
//# moving.
```

```nomi
    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
```

A drift is an across and an up too, so `Float.hypot` gives its speed. Add
`speed` at the end of `Drift`, below `eased`, and a check of it at the end
of the last test, `assert Drift.speed(Drift{across: 3, up: 4}) == 5`:

```nomi
    /// How far the drift goes in a tick, whichever way it points.
    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
```

Now `gathered` and `steered` can use them. In `main.nomi`, the first
lines of `gathered`, down to its `if`, become one line:

```nomi
        if Place.distance(game.sand_dollar, narwhal.place) < 25 then
```

In `narwhal.nomi`, the beat in `steered`, and its comment, become:

```nomi
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(drift) > 0.2 then 1 else 0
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
    narwhal.Narwhal
    place.Place
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        if Place.distance(game.sand_dollar, narwhal.place) < 25 then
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

    moved = Game.advanced(game, narwhal)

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
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Enemy
    place: Place

    /// A crab walks toward the narwhal, 1.2 a tick.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, 1.2)}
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

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3,  -5, 6),
        (7,  3,  5,  6),
        (-9, 1,  -6, 1),
        (9,  1,  6,  1),
        (-8, -2, -6, -2),
        (8,  -2, 6,  -2),
        (-7, -4, -5, -4),
        (7,  -4, 5,  -4),
        (-5, -5, -3, -5),
        (5,  -5, 3,  -5),
        (-3, 4,  0,  5),
        (3,  4,  0,  5),
    ]

    legs =
        limbs
        |> Iter.map(fn (x, y, across, up) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    claws =
        [-12.0, 12.0]
        |> Iter.map(fn x ->
            picture.oval(6, 8)
            |> picture.fill(color)
            |> picture.move(x, 10)
        end)
        |> Iter.to_list()
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    place.{Drift, Place, between}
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

        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(drift) > 0.2 then 1 else 0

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

    // The body at rest. Each point is then pulled by the curl at its place.
    still: List<(Float, Float)> = [
        (11,    0),
        (8,     6.5),
        (1,     9.5),
        (-8,    8.5),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-8,    -7),
        (1,     -9),
        (8,     -6.5),
    ]

    still
    |> Iter.map(fn (x, y) -> (x, y + curl(x, pull)))
    |> Iter.to_list()
    |> picture.curve()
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

// FILE: place.nomi
//# A point in the arena, distances between points, and how fast a thing is
//# moving.

import std::picture.{self, Picture}

struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end

    /// `from`, moved toward `to` by at most `pace` across and `pace` up.
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
    //
    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    /// The drift a share of the way to the one that is wanted. Called every
    /// tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end

    /// How far the drift goes in a tick, whichever way it points.
    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

/// `n`, or `low` or `high` if it is past one of them.
//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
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

Press **Play**. The game plays as before, but the reach around the sand
dollar is round now, not square.

## Crabs that bite

### Touching or not

`touching?` is the rule about one crab. A crab reaches 9 out from its
middle, and the narwhal about 10. When their middles are closer than
9 + 10, they touch. In `enemies.nomi`, add it inside
`struct Enemy`, below `stepped`:

```nomi
    /// Whether the enemy is near enough to the narwhal to bite it.
    /// A crab is 9 across, and the narwhal about 10.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < 9 + 10
    end
```

Its test sits at the limit. A crab 18.9 from the narwhal touches it, and
one at 19 does not. A mistake at a limit, such as `<=` for `<`, changes
nothing you see in play, and this test catches it. Add it at the bottom of
`enemies.nomi`:

```nomi
test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}}, narwhal)
end
```

### Keeping some

In `main.nomi`, add `bitten` to `Game`, below `advanced`. Its line is
long, so the copy of the game is spread over lines:

```nomi
    fn bitten(game: Game, narwhal: Narwhal) -> Game
        {
            ..game,
            enemies: [..Iter.filter(game.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))],
        }
    end
```

`Iter.filter` takes a list and a function, as `Iter.map` does, and calls
the function once for each crab. When the function answers `True`,
filter hands that crab on. When it answers `False`, filter drops it.

The function answers `True` for what to keep. The game keeps the crabs
that are not touching the narwhal, so the lambda answers
`not Enemy.touching?(enemy, narwhal)`. `not` turns `True` into `False`
and `False` into `True`, as in
[chapter 11](/book/and-or-not/#the-other-way-around). `touching?` needs
the narwhal as well as the crab, so filter's function is a lambda that
hands it both, as `advanced` does for `stepped`.

The test of `bitten`, at the bottom of `main.nomi`, gives it a crab by
the narwhal and one far off. Only the far one is left:

```nomi
test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}}
    far = Enemy{place: Place{x: 100, y: 0}}
    game = {..fresh(), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end
```

### Which comes first

`step` gives the game to `bitten` between `advanced` and `gathered`. Change
the line of `cleared`, and the comment above `step`, so that the end of
`main.nomi` begins:

```nomi
// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal:}
end
```

A pipeline hands a game from step to step as it hands a picture:
`moved |> Game.bitten(narwhal)` is `Game.bitten(moved, narwhal)`.

The crabs advance first, and then bite. So `touching?` asks about each
crab where it is now, the place the picture is about to show. If they bit
first, a crab could step onto the narwhal and be drawn there for one tick
before it went.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    fn bitten(game: Game, narwhal: Narwhal) -> Game
        {
            ..game,
            enemies: [..Iter.filter(game.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))],
        }
    end

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        if Place.distance(game.sand_dollar, narwhal.place) < 25 then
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

// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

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
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}}
    far = Enemy{place: Place{x: 100, y: 0}}
    game = {..fresh(), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Enemy
    place: Place

    /// A crab walks toward the narwhal, 1.2 a tick.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, 1.2)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    /// A crab is 9 across, and the narwhal about 10.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < 9 + 10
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

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3,  -5, 6),
        (7,  3,  5,  6),
        (-9, 1,  -6, 1),
        (9,  1,  6,  1),
        (-8, -2, -6, -2),
        (8,  -2, 6,  -2),
        (-7, -4, -5, -4),
        (7,  -4, 5,  -4),
        (-5, -5, -3, -5),
        (5,  -5, 3,  -5),
        (-3, 4,  0,  5),
        (3,  4,  0,  5),
    ]

    legs =
        limbs
        |> Iter.map(fn (x, y, across, up) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    claws =
        [-12.0, 12.0]
        |> Iter.map(fn x ->
            picture.oval(6, 8)
            |> picture.fill(color)
            |> picture.move(x, 10)
        end)
        |> Iter.to_list()
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}}, narwhal)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    place.{Drift, Place, between}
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

        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(drift) > 0.2 then 1 else 0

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

    // The body at rest. Each point is then pulled by the curl at its place.
    still: List<(Float, Float)> = [
        (11,    0),
        (8,     6.5),
        (1,     9.5),
        (-8,    8.5),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-8,    -7),
        (1,     -9),
        (8,     -6.5),
    ]

    still
    |> Iter.map(fn (x, y) -> (x, y + curl(x, pull)))
    |> Iter.to_list()
    |> picture.curve()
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

// FILE: place.nomi
//# A point in the arena, distances between points, and how fast a thing is
//# moving.

import std::picture.{self, Picture}

struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end

    /// `from`, moved toward `to` by at most `pace` across and `pace` up.
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
    //
    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    /// The drift a share of the way to the one that is wanted. Called every
    /// tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end

    /// How far the drift goes in a tick, whichever way it points.
    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

/// `n`, or `low` or `high` if it is past one of them.
//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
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

Press **Play** and leave the keys alone. The crabs walk in, and each one
that reaches the narwhal is gone: the game's crabs now bite. A bite costs
nothing yet, and
[chapter 21](/book/boiling-it-down/) changes that.

### Map and filter

`Iter.map` hands on one result for every item, so its list is as long as
the one it was given. `Iter.filter` hands on the items themselves, and
only some of them. Its list can be shorter, and it can be empty. When
every crab has bitten, the game has no enemies: `advanced` moves none,
`scene` draws none, and the game goes on.

## Change it

Make these changes to your program. After each, press **Play** and click
the picture.

1. In `touching?`, change `9 + 10` to `9 + 60`. A crab is now gone well
   before it reaches the narwhal. Put back `9 + 10`.
2. In `bitten`, take out `not`. Now filter keeps only the crabs that
   touch the narwhal. None do on the first tick, so every crab is gone at
   once. Put `not` back.
3. In `fresh`, delete the list of crabs, from `crabs = [` down to its
   `]`, and change `enemies: crabs,` to `enemies: [],`. The game starts
   with no crabs and runs as before.
4. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    screen
end

struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    fn bitten(game: Game, narwhal: Narwhal) -> Game
        {
            ..game,
            enemies: [..Iter.filter(game.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))],
        }
    end

    // A sand dollar in reach is picked up, and the next one lies somewhere
    // else.
    fn gathered(game: Game, narwhal: Narwhal) -> Game
        if Place.distance(game.sand_dollar, narwhal.place) < 25 then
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

// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn step(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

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
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}}
    far = Enemy{place: Place{x: 100, y: 0}}
    game = {..fresh(), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Enemy
    place: Place

    /// A crab walks toward the narwhal, 1.2 a tick.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, 1.2)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    /// A crab is 9 across, and the narwhal about 10.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < 9 + 10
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

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3,  -5, 6),
        (7,  3,  5,  6),
        (-9, 1,  -6, 1),
        (9,  1,  6,  1),
        (-8, -2, -6, -2),
        (8,  -2, 6,  -2),
        (-7, -4, -5, -4),
        (7,  -4, 5,  -4),
        (-5, -5, -3, -5),
        (5,  -5, 3,  -5),
        (-3, 4,  0,  5),
        (3,  4,  0,  5),
    ]

    legs =
        limbs
        |> Iter.map(fn (x, y, across, up) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    claws =
        [-12.0, 12.0]
        |> Iter.map(fn x ->
            picture.oval(6, 8)
            |> picture.fill(color)
            |> picture.move(x, 10)
        end)
        |> Iter.to_list()
        |> picture.group()

    picture.group([legs, claws, shell, eye(-3, 10), eye(3, 10)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}}, narwhal)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: where it is, how it swims, and its picture.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    place.{Drift, Place, between}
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

        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(drift) > 0.2 then 1 else 0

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

    // The body at rest. Each point is then pulled by the curl at its place.
    still: List<(Float, Float)> = [
        (11,    0),
        (8,     6.5),
        (1,     9.5),
        (-8,    8.5),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-8,    -7),
        (1,     -9),
        (8,     -6.5),
    ]

    still
    |> Iter.map(fn (x, y) -> (x, y + curl(x, pull)))
    |> Iter.to_list()
    |> picture.curve()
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

// FILE: place.nomi
//# A point in the arena, distances between points, and how fast a thing is
//# moving.

import std::picture.{self, Picture}

struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end

    /// `from`, moved toward `to` by at most `pace` across and `pace` up.
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    //! assert Place.toward(Place{x: 0, y: 0}, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
    //
    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    /// The drift a share of the way to the one that is wanted. Called every
    /// tick, it speeds a thing up gently and lets it glide to a stop.
    fn eased(drift: Drift, wanted: Drift, share: Float) -> Drift
        Drift{
            across: drift.across + (wanted.across - drift.across) * share,
            up:     drift.up + (wanted.up - drift.up) * share,
        }
    end

    /// How far the drift goes in a tick, whichever way it points.
    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

/// `n`, or `low` or `high` if it is past one of them.
//! assert between(5, 0, 10) == 5
//! assert between(-3, 0, 10) == 0
//! assert between(12, 0, 10) == 10
//
fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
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

## Away from the game

`Iter.filter` works on any list. The program below starts from four
places for seaweed. `left?` answers `True` for a place left of the
middle, and filter keeps those places. `Iter.map` then makes seaweed at
each place that is left. The filter comes first: `left?` asks about a
number, and after the map step there are only pictures.

```nomi-run
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    [-120, -40, 40, 120]
    |> Iter.filter(left?)
    |> Iter.map(seaweed)
    |> Iter.to_list()
    |> picture.group()
    |> canvas.show()
end

fn left?(x: Float) -> Bool
    x < 0
end

fn seaweed(x: Float) -> Picture
    stem =
        picture.rectangle(8, 90)
        |> picture.fill(.Green)

    leaf =
        picture.oval(24, 10)
        |> picture.fill(.Green)
        |> picture.move(10, 10)

    [stem, leaf]
    |> picture.group()
    |> picture.move(x, -60)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -120.0, y: -60.0}
Rectangle{width: 8.0, height: 90.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Save
Move{x: 10.0, y: 10.0}
Oval{width: 24.0, height: 10.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
Save
Move{x: -40.0, y: -60.0}
Rectangle{width: 8.0, height: 90.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Save
Move{x: 10.0, y: 10.0}
Oval{width: 24.0, height: 10.0, fill: Some(Paint{red: 0, green: 128, blue: 0}), outline: None}
Restore
Restore
-->

Two places are kept, so two seaweeds are drawn. Change `x < 0` in
`left?` to `x < 100`, and press **Run**: three. Change it to `x < -500`:
no place is kept, and the picture is empty.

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
10, in their order. `small?` is the rule for one number and is already
written. `small_ones` hands the list back as it was. Fix it until all
three tests pass.

```nomi-run lesson
fn small_ones(numbers: List<Int>) -> List<Int>
    numbers
end

fn small?(n: Int) -> Bool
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
Iter.filter(small?) keeps the numbers small? answers True for.
```

```nomi-hint
Pipe numbers into Iter.filter(small?), and then into Iter.to_list().
```

```nomi-solution
fn small_ones(numbers: List<Int>) -> List<Int>
    numbers
    |> Iter.filter(small?)
    |> Iter.to_list()
end

fn small?(n: Int) -> Bool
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

### The crabs left

`crabs_left` should hand back the crabs that have not touched the
narwhal. It hands back the wrong ones. Fix it until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import sea.{Enemy, Narwhal, Place}

// The crabs that have not touched the narwhal.
fn crabs_left(crabs: List<Enemy>, narwhal: Narwhal) -> List<Enemy>
    [..Iter.filter(crabs, fn crab -> Enemy.touching?(crab, narwhal))]
end

// The checks below run when you press Check. You don't need to change them.
test "the crab by the narwhal bites and is gone"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}
    far = Enemy{place: Place{x: -100, y: 50}}
    near = Enemy{place: Place{x: 10, y: 5}}
    other = Enemy{place: Place{x: 120, y: 0}}

    assert crabs_left([far, near, other], narwhal) == [far, other]
end

test "crabs far from the narwhal all stay"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}

    crabs = [
        Enemy{place: Place{x: -100, y: 50}},
        Enemy{place: Place{x: 120, y: 0}},
    ]

    assert crabs_left(crabs, narwhal) == crabs
end

test "when every crab touches the narwhal, none are left"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}

    crabs = [
        Enemy{place: Place{x: 0, y: 0}},
        Enemy{place: Place{x: 12, y: -10}},
    ]

    assert crabs_left(crabs, narwhal) == []
end

// FILE: sea.nomi
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

struct Narwhal
    place: Place
end

struct Enemy
    place: Place

    // A crab is 9 across, and the narwhal about 10.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < 9 + 10
    end
end
```

```nomi-hint
Filter keeps the crabs its lambda answers True for. Which crabs does this lambda answer True for?
```

```nomi-hint
The lambda should answer True for a crab that has not touched the narwhal: not Enemy.touching?(crab, narwhal).
```

```nomi-solution
// FILE: main.nomi
import sea.{Enemy, Narwhal, Place}

// The crabs that have not touched the narwhal.
fn crabs_left(crabs: List<Enemy>, narwhal: Narwhal) -> List<Enemy>
    [..Iter.filter(crabs, fn crab -> not Enemy.touching?(crab, narwhal))]
end

// The checks below run when you press Check. You don't need to change them.
test "the crab by the narwhal bites and is gone"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}
    far = Enemy{place: Place{x: -100, y: 50}}
    near = Enemy{place: Place{x: 10, y: 5}}
    other = Enemy{place: Place{x: 120, y: 0}}

    assert crabs_left([far, near, other], narwhal) == [far, other]
end

test "crabs far from the narwhal all stay"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}

    crabs = [
        Enemy{place: Place{x: -100, y: 50}},
        Enemy{place: Place{x: 120, y: 0}},
    ]

    assert crabs_left(crabs, narwhal) == crabs
end

test "when every crab touches the narwhal, none are left"
    narwhal = Narwhal{place: Place{x: 0, y: 0}}

    crabs = [
        Enemy{place: Place{x: 0, y: 0}},
        Enemy{place: Place{x: 12, y: -10}},
    ]

    assert crabs_left(crabs, narwhal) == []
end

// FILE: sea.nomi
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

struct Narwhal
    place: Place
end

struct Enemy
    place: Place

    // A crab is 9 across, and the narwhal about 10.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < 9 + 10
    end
end
```

`touching?` stays a question about touching, and the lambda turns it
around. The function's name says what it tests, and the `not` says what
to keep.

### Sand dollars gathered

Here the sea floor holds five sand dollars, and a plain oval stands in for
the narwhal. It has gathered the two less than 25 from it, but the picture
still shows them. Write `in_reach?`, which answers `True` for a place less
than 25 from the narwhal, and add a step to `scene`'s pipeline that keeps
the sand dollars not in reach.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

fn main()
    canvas.show(scene())
end

fn scene() -> Picture
    narwhal = Place{x: 0, y: 0}

    dollars = [
        Place{x: -120, y: 40},
        Place{x: 18, y: 12},
        Place{x: 80, y: -60},
        Place{x: -16, y: -14},
        Place{x: 150, y: 90},
    ]

    shown =
        dollars
        |> Iter.map(draw_sand_dollar)
        |> Iter.to_list()

    [floor(), ..shown, draw_narwhal(narwhal)]
    |> picture.group()
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(place.x, place.y)
end

fn draw_narwhal(place: Place) -> Picture
    picture.oval(30, 14)
    |> picture.fill(.Rgb((125, 170, 230)))
    |> picture.move(place.x, place.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: 40.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 18.0, y: 12.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 80.0, y: -60.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -16.0, y: -14.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Oval{width: 30.0, height: 14.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Restore
-->

```nomi-hint
in_reach? takes the sand dollar's place and the narwhal's, and answers Place.distance(place, narwhal) < 25.
```

```nomi-hint
Put Iter.filter(fn place -> not in_reach?(place, narwhal)) before the Iter.map step. After the map there are only pictures.
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

fn main()
    canvas.show(scene())
end

fn scene() -> Picture
    narwhal = Place{x: 0, y: 0}

    dollars = [
        Place{x: -120, y: 40},
        Place{x: 18, y: 12},
        Place{x: 80, y: -60},
        Place{x: -16, y: -14},
        Place{x: 150, y: 90},
    ]

    shown =
        dollars
        |> Iter.filter(fn place -> not in_reach?(place, narwhal))
        |> Iter.map(draw_sand_dollar)
        |> Iter.to_list()

    [floor(), ..shown, draw_narwhal(narwhal)]
    |> picture.group()
end

fn in_reach?(place: Place, narwhal: Place) -> Bool
    Place.distance(place, narwhal) < 25
end

fn floor() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end

fn draw_sand_dollar(place: Place) -> Picture
    picture.circle(4)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(place.x, place.y)
end

fn draw_narwhal(place: Place) -> Picture
    picture.oval(30, 14)
    |> picture.fill(.Rgb((125, 170, 230)))
    |> picture.move(place.x, place.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: -120.0, y: 40.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 80.0, y: -60.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 150.0, y: 90.0}
Circle{radius: 4.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Oval{width: 30.0, height: 14.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Restore
-->

## What you learned

- `Iter.filter` calls a function once for each item of a list. It hands
  on the items the function answers `True` for, in their order, and drops
  the rest.
- A function that answers `True` or `False` about one item is the rule
  filter keeps by: `touching?`, `left?`, `small?`.
- To keep the items a rule answers `False` for, put `not` in front of
  it: `fn enemy -> not Enemy.touching?(enemy, narwhal)`.
- `Iter.map` makes a list as long as the one it was given. `Iter.filter`
  can make a shorter one, or an empty one.
- Order matters in a pipeline. Filter before map when the rule asks about the
  items and not their pictures, and bite after the crabs have moved.
- `Float.hypot` gives the straight-line distance for an across and an up.

Next: [Boiling it down](/book/boiling-it-down/), where the game counts the
bites, the narwhal has hearts, and a game can be lost.
