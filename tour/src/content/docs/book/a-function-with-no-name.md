---
title: "19. A function with no name"
description: "Learn Programming with Nomi, chapter 19: write a function at the place it is used, where it can use the names around it, and make the crabs follow the narwhal."
---

In [chapter 18](/book/a-list-of-crabs/) five crabs walked across the
arena, whatever the narwhal did. In this chapter they walk toward it, and
you meet a way to write a function at the place it is used.

Start with the program below: the game from the end of chapter 18, with
one more tab, `place.nomi`, which holds only its first line for now. Press
**Play**: the crabs walk from right to left, wherever the narwhal swims.

```nomi-run build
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

// FILE: place.nomi
//# A point in the arena, and how fast a thing is moving.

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
ok a crab walks left 1.2 a tick, and past the left edge it comes back at the right
ok between keeps a number inside its limits
ok an eased drift goes a share of the way
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok the tail beats only while the narwhal moves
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
Move{x: 194.00000000000034, y: -100.0}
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
Move{x: 264.00000000000034, y: -40.0}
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
Move{x: 334.00000000000034, y: 20.0}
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
Move{x: 404.00000000000034, y: 80.0}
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
Move{x: 474.00000000000034, y: -70.0}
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

## A place to walk toward

`Place`, `Drift` and `between` are about places, not the narwhal, and
the crabs are about to need them too. Move them, and the tests of
`between` and `eased`, from `narwhal.nomi` into `place.nomi`, under the
line `import std::picture.{self, Picture}`. Then change the imports of the
other three files to these.

In `main.nomi`:

```nomi
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    screen
end
```

In `enemies.nomi`:

```nomi
import
    std::picture.{self, Picture}
    place.Place
    screen
end
```

In `narwhal.nomi`:

```nomi
import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    place.{Drift, Place, between}
    screen
end
```

`narwhal.nomi` brings in `between` by name, so `steered` calls it as
before, with no `place.` in front. That breaks
[chapter 14](/book/more-than-one-file/#a-function-that-belongs-to-a-type)'s
habit of saying where each function comes from.

A crab needs one more rule: a place moved a little toward another. Add
`toward` to `Place`, with its test above it:

```nomi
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
```

`to.x - from.x` is how far `to` is across. `between` caps it at `pace`
either way, so a place far off moves `pace`, and one nearer lands on the
spot. `y` works the same way.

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
    place.Place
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

Nothing calls `toward` yet, so the crabs still walk left.

## A rule with two inputs

`stepped` made the next crab from one crab, and needed nothing else. A
crab that walks toward the narwhal cannot know where the narwhal is
unless it is told, so the new `stepped` takes two inputs: a crab and a narwhal. In
`enemies.nomi`, change the import and `Enemy` to this:

```nomi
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
```

A crab no longer walks left, so delete the test of walking left from the
bottom of `enemies.nomi`. The test of `toward` takes its place, since
the new `stepped` is `toward` at a pace of 1.2.

## One crab at a time

Press **Play** now, and Nomi refuses `advanced` in `main.nomi`, and its
test too. `advanced` maps `Enemy.stepped` over the crabs, and `Iter.map`
calls its function with one crab and nothing more. It has no narwhal to hand to `stepped`, and
the message says so.

## A function with no name

In `main.nomi`, change `advanced` to take the narwhal as well, and to
hand `Iter.map` something new:

```nomi
    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end
```

In `step`, hand it the narwhal, the one after this tick's steering:
`moved = Game.advanced(game, narwhal)`.

The test of `advanced`, at the bottom of `main.nomi`, hands the narwhal
to both functions too:

```nomi
test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}}
    two = Enemy{place: Place{x: 100, y: 50}}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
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

Press **Play**: the crabs turn toward the narwhal, and follow it as it
swims. That is what this chapter adds to the game. They still pass
through it, and the next chapter changes that.

`fn enemy -> Enemy.stepped(enemy, narwhal)` is a **lambda**, a function
with no name, written at the place it is used. It has three parts.

- `fn` starts it, as it starts every function.
- `enemy` is the name of its input. `Iter.map` calls the lambda once for
  each crab, and `enemy` names that crab.
- After the `->` comes its body. What the body makes is what the lambda
  hands back, here the crab after `stepped`.

The lambda is written inside `advanced`, where `narwhal` is an input,
so the lambda can use `narwhal`. `Iter.map` hands the lambda a crab, and
the lambda hands `stepped` that crab and the narwhal. A function with a
name is written on its own, outside `advanced`, and sees only its own
inputs, so it could not do this.

Nothing is written after `enemy`: no colon and no type. A lambda's
input takes its type from where the lambda is passed. `Iter.map` is
going through a list of `Enemy` values, so `enemy` is an `Enemy`. Hold the
pointer over `fn` in the lambda, and the box shows `enemy` with its type.

## Change it

Make these changes to your program. After each, press **Play** and click
the picture.

1. In `stepped`, change `1.2` to `narwhal.speed`. The crabs walk as fast
   as the narwhal swims. Put back `1.2`.
2. In `step`, change `Game.advanced(game, narwhal)` to
   `Game.advanced(game, Narwhal.new())`. The crabs walk to the middle,
   where a new narwhal starts, wherever you swim. Change it back.
3. Change both `enemy`s in the lambda to `crab`. The program works as
   before. A lambda's input names are its own, as a function's are.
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

## Lambdas that draw

Each of the narwhal body's eleven points adds its curl by hand, as in
`(8, 6.5 + curl(8, pull))`. A lambda can add it once. In `narwhal.nomi`,
change `body` to this:

```nomi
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
```

- `still` holds the body's points at rest. Values held together in
  parentheses, as these points are, make a **tuple**.
- `List<(Float, Float)>` says each tuple holds two `Float`s. Without it,
  `11` would be an `Int`.
- The lambda's input, `(x, y)`, names the two numbers of a point. It
  hands back the point pulled by the curl, using `pull` from `body`, so
  the curl is written once, not eleven times.
- `Iter.map` hands on an `Iter`, and `Iter.to_list()` makes a list of it,
  as `[..Iter.map(...)]` does. It fits at the end of a pipeline, and
  `picture.curve` takes a list.

The crab's eight legs, two arms and two eye stalks are twelve calls of
`leg`, each with four numbers and the same `color`. Here is the crab on
its own, drawn large, with lambdas making its legs and claws. Press
**Run**.

```nomi-run
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    crab(.Orange)
    |> picture.scale(6)
    |> canvas.show()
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
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Scale{wide: 6.0, tall: 6.0}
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
-->

- Each tuple in `limbs` holds four `Float`s: where a leg, arm or eye
  stalk starts, and how far it reaches. The `.0` in `-12.0` makes the
  claws' numbers `Float`s too.
- The legs' lambda body is on the lines below the `->`, so it ends with
  `end`.
- The body uses `color`, `crab`'s input, from around the lambda.

In `enemies.nomi`, change `crab` to the one above, and delete `leg` and
`claw`, which nothing calls now.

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

The game looks and plays as before.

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
deserves tests of its own. `toward` is a rule of the game, so it has a
name and a test.

Write a lambda for a short rule used once, or when the rule needs a name
from the place it is used, as `stepped` needs `narwhal` in `advanced`.

## Your turn

### Move them all

`all_shifted` should hand back the crabs it was given, each moved `by` to
the right. Its lambda has a mistake: every crab ends up at `x: by`
instead. Fix the lambda until all three tests pass.

```nomi-run lesson
// FILE: main.nomi
import place.Place

fn all_shifted(crabs: List<Place>, by: Float) -> List<Place>
    [..Iter.map(crabs, fn crab -> {..crab, x: by})]
end

// The checks below run when you press Check. You don't need to change them.
test "two crabs both move 10 to the right"
    crabs = [Place{x: 0, y: 0}, Place{x: 50, y: 20}]

    assert all_shifted(crabs, 10) == [Place{x: 10, y: 0}, Place{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    crabs = [Place{x: 30, y: 5}, Place{x: -40, y: 0}]

    assert all_shifted(crabs, -25) == [Place{x: 5, y: 5}, Place{x: -65, y: 0}]
end

test "no crabs stay no crabs"
    assert all_shifted([], 10) == []
end

// FILE: place.nomi
struct Place
    x: Float
    y: Float
end
```

```nomi-hint
The first test's first crab starts at x: 0, so it looks right. The second crab shows the mistake.
```

```nomi-hint
The new x is the crab's own x plus by: crab.x + by.
```

```nomi-solution
// FILE: main.nomi
import place.Place

fn all_shifted(crabs: List<Place>, by: Float) -> List<Place>
    [..Iter.map(crabs, fn crab -> {..crab, x: crab.x + by})]
end

// The checks below run when you press Check. You don't need to change them.
test "two crabs both move 10 to the right"
    crabs = [Place{x: 0, y: 0}, Place{x: 50, y: 20}]

    assert all_shifted(crabs, 10) == [Place{x: 10, y: 0}, Place{x: 60, y: 20}]
end

test "a negative number moves them to the left"
    crabs = [Place{x: 30, y: 5}, Place{x: -40, y: 0}]

    assert all_shifted(crabs, -25) == [Place{x: 5, y: 5}, Place{x: -65, y: 0}]
end

test "no crabs stay no crabs"
    assert all_shifted([], 10) == []
end

// FILE: place.nomi
struct Place
    x: Float
    y: Float
end
```

### Crabs that warn

`warning` is written, and nothing calls it. It draws a crab red when it
is less than 100 from the narwhal, across and up, and orange otherwise.
In the goal the crabs near the narwhal are red. Change `draw_crabs` to
take the narwhal as well and to map a lambda that calls `warning`, and
change `main` to hand it `narwhal`. Then delete `orange`, which nothing
calls.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

struct Place
    x: Float
    y: Float
end

fn main()
    narwhal = Place{x: -40, y: 0}

    crabs = [
        Place{x: -150, y: 80},
        Place{x: -100, y: -60},
        Place{x: 10, y: 40},
        Place{x: 130, y: -70},
    ]

    [draw_narwhal(narwhal), draw_crabs(crabs)]
    |> picture.group()
    |> canvas.show()
end

fn draw_narwhal(place: Place) -> Picture
    picture.oval(48, 20)
    |> picture.fill(.Rgb((125, 170, 230)))
    |> picture.move(place.x, place.y)
end

fn draw_crabs(crabs: List<Place>) -> Picture
    [..Iter.map(crabs, orange)]
    |> picture.group()
end

fn orange(crab: Place) -> Picture
    shell(crab, .Orange)
end

// A crab less than 100 from the narwhal, across and up, is red.
fn warning(crab: Place, narwhal: Place) -> Picture
    across = crab.x - narwhal.x
    up = crab.y - narwhal.y
    near? = across < 100 and across > -100 and up < 100 and up > -100

    shell(crab, if near? then .Red else .Orange)
end

fn shell(crab: Place, color: picture.Color) -> Picture
    picture.oval(18, 10)
    |> picture.fill(color)
    |> picture.move(crab.x, crab.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -40.0, y: 0.0}
Oval{width: 48.0, height: 20.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Restore
Save
Move{x: -150.0, y: 80.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -100.0, y: -60.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 10.0, y: 40.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: 130.0, y: -70.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

```nomi-hint
draw_crabs needs the narwhal: give it a second input, narwhal: Place. In main, hand it narwhal.
```

```nomi-hint
Iter.map hands its function only a crab. In place of orange, map a lambda that takes a crab and calls warning with that crab and narwhal.
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

struct Place
    x: Float
    y: Float
end

fn main()
    narwhal = Place{x: -40, y: 0}

    crabs = [
        Place{x: -150, y: 80},
        Place{x: -100, y: -60},
        Place{x: 10, y: 40},
        Place{x: 130, y: -70},
    ]

    [draw_narwhal(narwhal), draw_crabs(crabs, narwhal)]
    |> picture.group()
    |> canvas.show()
end

fn draw_narwhal(place: Place) -> Picture
    picture.oval(48, 20)
    |> picture.fill(.Rgb((125, 170, 230)))
    |> picture.move(place.x, place.y)
end

fn draw_crabs(crabs: List<Place>, narwhal: Place) -> Picture
    [..Iter.map(crabs, fn crab -> warning(crab, narwhal))]
    |> picture.group()
end

// A crab less than 100 from the narwhal, across and up, is red.
fn warning(crab: Place, narwhal: Place) -> Picture
    across = crab.x - narwhal.x
    up = crab.y - narwhal.y
    near? = across < 100 and across > -100 and up < 100 and up > -100

    shell(crab, if near? then .Red else .Orange)
end

fn shell(crab: Place, color: picture.Color) -> Picture
    picture.oval(18, 10)
    |> picture.fill(color)
    |> picture.move(crab.x, crab.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: -40.0, y: 0.0}
Oval{width: 48.0, height: 20.0, fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Restore
Save
Move{x: -150.0, y: 80.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
Save
Move{x: -100.0, y: -60.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 10.0, y: 40.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 130.0, y: -70.0}
Oval{width: 18.0, height: 10.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}
Restore
-->

## What you learned

- A **lambda** is a function with no name, written at the place it is
  used: `fn enemy -> Enemy.stepped(enemy, narwhal)`.
- `fn` starts it, its inputs come next, and after the `->` comes its
  body, which makes what it hands back. A body on several lines ends with
  `end`.
- A lambda's input takes its type from where the lambda is passed, so
  nothing is written after its name. A tuple input, such as `(x, y)`,
  names each part.
- A lambda can use the names around it, such as an input of the
  function it is written in. That is how it hands `Iter.map`'s item and a
  nearby value to a function that needs both.

Next: [Keeping some](/book/keeping-some/), where a crab that reaches the
narwhal bites and is gone, by keeping some of a list.
