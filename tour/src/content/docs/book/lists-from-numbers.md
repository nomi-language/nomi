---
title: "22. Lists from numbers"
description: "Learn Programming with Nomi, chapter 22: make a crab from a number, send a new one from every side each second, and draw the narwhal's hearts from a range with Iter.map."
---

In [chapter 21](/book/boiling-it-down/) the game had five crabs, and you
typed every one. In this chapter a function makes a crab from a number,
and the crabs keep coming from every side, one a second, with nobody
typing them. Then a range of numbers draws the narwhal's hearts.

Start with the program below. It is the game you finished in
[chapter 21](/book/boiling-it-down/). Press **Play**, click the picture,
and swim with the arrow keys. Five crabs walk in from the right, and five
bites end the game. You change this program, step by step, until crabs
come from all four sides and the hearts are drawn as hearts.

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

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    hearts =
        picture.text("Hearts: ${game.narwhal.health}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(60 - screen.wide / 2, row)

    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts, dollars])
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
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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
<!-- expect
ok a sand dollar in reach is gathered and one out of reach is not
ok every crab takes its step each tick
ok a crab that touches the narwhal bites and is gone
ok a crab touches the narwhal closer than 19, and not at 19
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok bites take hearts, and none left is the end
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok the tail beats only while the narwhal moves
ok between keeps a number inside its limits
ok toward moves no farther than the pace, and stops on arrival
ok an eased drift goes a share of the way
test result: ok. 14 passed, 0 failed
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
Move{x: -140.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Hearts: 5", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Move{x: -140.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "Hearts: 5", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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

## Crabs from numbers

### One crab from one number

The five crabs in `fresh` are five lines, each with two numbers someone
chose. `Enemy.arriving` makes a crab from one number instead: 1 for the
first crab, 2 for the second, and so on. It needs the size of the screen,
so in `enemies.nomi` add `screen` to the imports:

```nomi
import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end
```

Then add `arriving` inside `struct Enemy`, above `stepped`:

```nomi
    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end
```

- `Int.remainder(n, 4)` is 0, 1, 2 or 3, and it picks the edge: the top,
  the right, the bottom or the left.
- An `if` can ask more than one question. Each `else if` asks the next
  one, the first `True` picks the value, and `else` is for when none was.
- `side` and `top` are 15 past the edges, so a crab starts out of sight.
- `across` is a spot along the top or the bottom, between -200 and 200,
  worked out the way `gathered` places the next sand dollar. `up` is a
  spot along a side.

Here is where two crabs start:

- **Crab 1.** The remainder of 1 by 4 is 1: the right edge. 1 times 89 is
  89, less 150 is -61, so it starts at x 215, y -61, a little below the
  middle.
- **Crab 2.** The remainder of 2 by 4 is 2: the bottom. 2 times 137 is
  274, less 200 is 74, so it starts at x 74, y -165, right of the middle.

Multiplying by 137 and 89 moves each crab a long way along its edge from
the last one on that edge, so they do not arrive in a line.

In `main.nomi`, `fresh` calls `arriving` once for each crab. Change the
list of crabs to this:

```nomi
    crabs = [
        Enemy.arriving(1),
        Enemy.arriving(2),
        Enemy.arriving(3),
        Enemy.arriving(4),
        Enemy.arriving(5),
    ]
```

A test at the end of `enemies.nomi` pins down why the 15 is there: every
crab starts out of sight. `0..=19` is the numbers 0 to 19, five for each
edge, and the next section says more about it. `Iter.all_match?`, from
chapter 21's "Change it", asks whether every place is outside.
`Float.abs` drops a number's minus sign, so the lambda asks whether a crab
is past a side or past the top or bottom.

```nomi
test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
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

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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
        Enemy.arriving(1),
        Enemy.arriving(2),
        Enemy.arriving(3),
        Enemy.arriving(4),
        Enemy.arriving(5),
    ]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    hearts =
        picture.text("Hearts: ${game.narwhal.health}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(60 - screen.wide / 2, row)

    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts, dollars])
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
    screen
end

struct Enemy
    place: Place

    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end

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

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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

Press **Play** and leave the keys alone. Five crabs walk in, from all
four sides, and when the fifth has bitten the game is over.

### A range

The numbers in the calls count up: 1, 2, 3, 4, 5. A **range** is a way
to write "every whole number from here to there". `1..=5` is the numbers
1, 2, 3, 4 and 5.

`Iter.map` takes a range where it took a list in
[chapter 18](/book/a-list-of-crabs/). It calls `Enemy.arriving` with each
number of the range and hands on the crabs, and `[..` collects them into
a list, as it does in `advanced`. Change the list of crabs to this:

```nomi
    crabs = [..Iter.map(1..=5, Enemy.arriving)]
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

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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
    crabs = [..Iter.map(1..=5, Enemy.arriving)]

    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     crabs,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: the enemies advance, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved = Game.advanced(game, narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    hearts =
        picture.text("Hearts: ${game.narwhal.health}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(60 - screen.wide / 2, row)

    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts, dollars])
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
    screen
end

struct Enemy
    place: Place

    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end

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

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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

Press **Play**. The game is the same: the same five crabs, from the same
places. `Enemy.arriving(1)` is still the first crab, but now `Iter.map`
makes the call.

Change `1..=5` to `1..=12`, and press **Play**. Twelve crabs come at
once, and the narwhal has no chance. Change it back. A game should send
its crabs a few at a time.

### One a second

The game can count its ticks, and send crab 1 at tick 60, crab 2 at tick
120, and so on. In `main.nomi`, give `Game` an `age` at the end of its
fields, with a comment above `struct Game`:

```nomi
// `age` counts the ticks of this run.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
```

Add `ticked` and `joined` inside `struct Game`, above `advanced`:

```nomi
    fn ticked(game: Game) -> Game
        {..game, age: game.age + 1}
    end

    // A new enemy arrives every 60 ticks.
    fn joined(game: Game) -> Game
        if Int.remainder(game.age, 60) == 0 then
            {..game, enemies: [..game.enemies, Enemy.arriving(game.age / 60)]}
        else
            game
        end
    end
```

- The remainder of the age by 60 is 0 at ticks 60, 120, 180 and so on.
  `blinking?` uses the same remainder for the narwhal's blink.
- `game.age / 60` is then 1, 2, 3: the crab's number.
- `[..game.enemies, Enemy.arriving(game.age / 60)]` is a new list: the
  crabs there were, and one more at the end.

The game starts with no crabs. Change `fresh` to this:

```nomi
fn fresh() -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
    }
end
```

In `played`, the game goes through two new steps before the crabs
advance. Change the comment above `played`, and the line of `moved`:

```nomi
// The stages run in this order: time passes, an enemy may arrive, the
// enemies advance, enemies bite, and the narwhal gathers what is in reach.
```

```nomi
    moved =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)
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

// `age` counts the ticks of this run.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int

    fn ticked(game: Game) -> Game
        {..game, age: game.age + 1}
    end

    // A new enemy arrives every 60 ticks.
    fn joined(game: Game) -> Game
        if Int.remainder(game.age, 60) == 0 then
            {..game, enemies: [..game.enemies, Enemy.arriving(game.age / 60)]}
        else
            game
        end
    end

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: time passes, an enemy may arrive, the
// enemies advance, enemies bite, and the narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    hearts =
        picture.text("Hearts: ${game.narwhal.health}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(60 - screen.wide / 2, row)

    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts, dollars])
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
    screen
end

struct Enemy
    place: Place

    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end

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

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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

Press **Play** and leave the keys alone. For a second the arena is
empty. Then a crab walks in from the right, one from below, one from the
left and one from the top, and they keep coming. Nobody typed them.
`arriving` says where crab `n` starts, and the tick count says when. The
game now sends crabs forever, from every side.

## Hearts from a range

The top of the picture says "Hearts: 5". A game shows its hearts as
hearts. `heart` draws one: two circles side by side and a triangle under
them, all red. `hearts` draws as many as the narwhal has. Add both at the
end of `main.nomi`:

```nomi
fn hearts(health: Int) -> Picture
    left = 4 - screen.wide / 2

    [..Iter.map(1..=health, fn n -> heart() |> picture.move(left + Int.to_float(n) * 14, row))]
    |> picture.group()
end

fn heart() -> Picture
    [
        picture.circle(3.2) |> picture.move(-2.8, 1.6),
        picture.circle(3.2) |> picture.move(2.8, 1.6),
        picture.polygon([(-5.7, 0.2), (5.7, 0.2), (0, -6.5)]),
    ]
    |> picture.group()
    |> picture.fill(.Red)
end
```

`1..=health` is the numbers from 1 to the narwhal's health. The lambda
makes a heart for each number `n` and moves it `n * 14` from `left`, 4
in from the left edge. With 5 hearts, they sit 14 apart from -182 to
-126, on the top row.

`draw_top` draws them in place of the words. Change it to this:

```nomi
fn draw_top(game: Game) -> Picture
    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts(game.narwhal.health), dollars])
end
```

A test at the end of `main.nomi` pins down that `hearts` draws one heart
for each point of health, and none for 0. It uses two things
[chapter 23](/book/one-of-several-kinds/) explains, so take its lines as
they are for now. `picture.steps` lists the moves and shapes a picture is
drawn from, and `step is .Polygon{..}` asks whether one is a triangle,
whatever its points and color. Each heart has one triangle, so the test
counts them.

```nomi
test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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

// `age` counts the ticks of this run.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int

    fn ticked(game: Game) -> Game
        {..game, age: game.age + 1}
    end

    // A new enemy arrives every 60 ticks.
    fn joined(game: Game) -> Game
        if Int.remainder(game.age, 60) == 0 then
            {..game, enemies: [..game.enemies, Enemy.arriving(game.age / 60)]}
        else
            game
        end
    end

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: time passes, an enemy may arrive, the
// enemies advance, enemies bite, and the narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts(game.narwhal.health), dollars])
end

fn hearts(health: Int) -> Picture
    left = 4 - screen.wide / 2

    [..Iter.map(1..=health, fn n -> heart() |> picture.move(left + Int.to_float(n) * 14, row))]
    |> picture.group()
end

fn heart() -> Picture
    [
        picture.circle(3.2) |> picture.move(-2.8, 1.6),
        picture.circle(3.2) |> picture.move(2.8, 1.6),
        picture.polygon([(-5.7, 0.2), (5.7, 0.2), (0, -6.5)]),
    ]
    |> picture.group()
    |> picture.fill(.Red)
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

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Enemy
    place: Place

    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end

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

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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

Press **Play**. Five red hearts sit at the top left, and each bite takes
one away. The game now draws its hearts as hearts.

## Change it

Make these changes to your program. After each, press **Play** and leave
the keys alone.

1. In `joined`, change `60` to `20` in `Int.remainder(game.age, 60)` and
   in `game.age / 60`. A crab arrives three times a second, and the game
   is soon over. Put back both 60s.
2. In `arriving`, change 137 to 100. Every crab from the top now starts
   at the same spot, the top left corner, and every crab from below at
   the middle. Put back 137.
3. In `narwhal.nomi`, in `new`, change `health: 5` to `health: 12`.
   Twelve hearts sit at the top, and the game lasts longer. Put back 5.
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

// `age` counts the ticks of this run.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int

    fn ticked(game: Game) -> Game
        {..game, age: game.age + 1}
    end

    // A new enemy arrives every 60 ticks.
    fn joined(game: Game) -> Game
        if Int.remainder(game.age, 60) == 0 then
            {..game, enemies: [..game.enemies, Enemy.arriving(game.age / 60)]}
        else
            game
        end
    end

    fn advanced(game: Game, narwhal: Narwhal) -> Game
        {..game, enemies: [..Iter.map(game.enemies, fn enemy -> Enemy.stepped(enemy, narwhal))]}
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(game: Game, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(game.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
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
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh() else game
    else
        played(game, input)
    end
end

// The stages run in this order: time passes, an enemy may arrive, the
// enemies advance, enemies bite, and the narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal = Narwhal.steered(game.narwhal, input)

    moved =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(moved, narwhal)))

    cleared =
        moved
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    {..cleared, narwhal: bitten}
end

// The picture of the game.
fn scene(game: Game) -> Picture
    if Narwhal.beaten?(game.narwhal) then
        draw_over(game)
    else
        draw_playing(game)
    end
end

fn draw_playing(game: Game) -> Picture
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

fn draw_over(game: Game) -> Picture
    title =
        picture.text("Game over")
        |> picture.scale(90%)
        |> picture.fill(.Rgb((255, 120, 110)))
        |> picture.move(0, 20)

    again =
        picture.text("Press Enter to play again")
        |> picture.scale(36%)
        |> picture.fill(.White)
        |> picture.move(0, -20)

    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        title,
        again,
    ]
    |> picture.group()
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw_top(game: Game) -> Picture
    dollars =
        picture.text("Sand dollars: ${game.dollars}")
        |> picture.scale(45%)
        |> picture.fill(.White)
        |> picture.move(screen.wide / 2 - 70, row)

    picture.group([hearts(game.narwhal.health), dollars])
end

fn hearts(health: Int) -> Picture
    left = 4 - screen.wide / 2

    [..Iter.map(1..=health, fn n -> heart() |> picture.move(left + Int.to_float(n) * 14, row))]
    |> picture.group()
end

fn heart() -> Picture
    [
        picture.circle(3.2) |> picture.move(-2.8, 1.6),
        picture.circle(3.2) |> picture.move(2.8, 1.6),
        picture.polygon([(-5.7, 0.2), (5.7, 0.2), (0, -6.5)]),
    ]
    |> picture.group()
    |> picture.fill(.Red)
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

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: enemies.nomi
//# The crabs in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Enemy
    place: Place

    /// The `n`th enemy to arrive, right outside one of the four edges.
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        edge =
            if Int.remainder(n, 4) == 0 then
                Place{x: across, y: top}
            else if Int.remainder(n, 4) == 1 then
                Place{x: side, y: up}
            else if Int.remainder(n, 4) == 2 then
                Place{x: across, y: -top}
            else
                Place{x: -side, y: up}
            end

        Enemy{place: edge}
    end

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

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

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
    health: Int
    speed:  Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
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
        across = axis(input, [.ArrowRight, .D], [.ArrowLeft, .A])
        up = axis(input, [.ArrowUp, .W], [.ArrowDown, .S])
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

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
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

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new()

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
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

## Not only lists

A range is not a list, and `Iter.map` took it all the same. The `Iter`
functions take anything that holds items one after another. The program
below hands them a range, a text and a set. A set is what `input.keys`
is in [chapter 16](/book/a-small-game/): a group of values with no order,
where no value is there twice.

```nomi-run
fn main()
    held = Set["left", "up"]

    dbg Iter.count(1..=15)
    dbg Iter.count("crabs")
    dbg Iter.count(held)
    dbg Iter.to_list("abc")
    dbg Iter.to_set([1, 2, 2])
end
```
<!-- expect
dbg line 4: Iter.count(1..=15) = 15
dbg line 5: Iter.count("crabs") = 5
dbg line 6: Iter.count(held) = 2
dbg line 7: Iter.to_list("abc") = ["a", "b", "c"]
dbg line 8: Iter.to_set([1, 2, 2]) = Set[1, 2]
-->

- `Iter.count(1..=15)` is 15. Both ends of the range are in it.
- The items of a text are its letters, so `Iter.count("crabs")` is 5.
- `held` is a set of two texts, so its count is 2.
- `Iter.to_list("abc")` collects the letters of a text into a list.
- `Iter.to_set` collects into a set, where `Iter.to_list` collects into a
  list. The list has 2 twice, and the set holds it once.

`Iter.map` and `Iter.filter` take a list, a range, a text or a set, and
hand on items one at a time without collecting them. `[..` collects them
into a list, and so does `Iter.to_list()` at the end of a pipeline.

## Predict it

This program draws nothing. `tens` maps a range, as `hearts` does in the
game. Decide what the five lines print, then press **Show me**.

```nomi-run predict
fn main()
    dbg Iter.to_list(3..=6)
    dbg Iter.count(3..=6)
    dbg Iter.sum(3..=6)
    dbg tens(3)
    dbg tens(0)
end

fn tens(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n * 10)
    |> Iter.to_list()
end
```
<!-- expect
dbg line 2: Iter.to_list(3..=6) = [3, 4, 5, 6]
dbg line 3: Iter.count(3..=6) = 4
dbg line 4: Iter.sum(3..=6) = 18
dbg line 5: tens(3) = [10, 20, 30]
dbg line 6: tens(0) = []
-->

`3..=6` is four numbers, 3, 4, 5 and 6, so its count is 4, and they add up
to 18. `tens(3)` maps `1..=3` and hands back `[10, 20, 30]`. `tens(0)`
maps `1..=0`. No whole number is at least 1 and at most 0, so that range
holds nothing, and the list is empty. That is why "Game over" shows no
hearts: the narwhal's health is 0 or less, and a range from 1 to it
holds no numbers.

## Your turn

### Squares

`squares` should hand back the first `count` square numbers: each number
from 1 to `count`, multiplied by itself. It adds each number to itself.
Fix it until all three tests pass.

```nomi-run lesson
fn squares(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n + n)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three squares"
    assert squares(3) == [1, 4, 9]
end

test "one square"
    assert squares(1) == [1]
end

test "no squares"
    assert squares(0) == []
end
```

```nomi-hint
The lambda works out one item from one number. n + n is 2 for 1, and the test wants 1.
```

```nomi-hint
A number multiplied by itself is n * n.
```

```nomi-solution
fn squares(count: Int) -> List<Int>
    1..=count
    |> Iter.map(fn n -> n * n)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three squares"
    assert squares(3) == [1, 4, 9]
end

test "one square"
    assert squares(1) == [1]
end

test "no squares"
    assert squares(0) == []
end
```

### One heart too many

`heart_spots` should hand back how far along the top row each heart goes,
14 apart, one for each heart the narwhal has. It hands back one spot too
many. Fix it until all three tests pass.

```nomi-run lesson
// Where each heart goes along the top: one for each heart the narwhal
// has, 14 apart.
fn heart_spots(health: Int) -> List<Float>
    [..Iter.map(0..=health, fn n -> Int.to_float(n) * 14)]
end

// The checks below run when you press Check. You don't need to change them.
test "three hearts"
    assert heart_spots(3) == [14, 28, 42]
end

test "one heart"
    assert heart_spots(1) == [14]
end

test "no hearts left"
    assert heart_spots(0) == []
end
```

```nomi-hint
Which numbers are in the range 0..=health? Write them out for health = 3.
```

```nomi-hint
The range has one number too many, 0. Start it at 1: 1..=health.
```

```nomi-solution
// Where each heart goes along the top: one for each heart the narwhal
// has, 14 apart.
fn heart_spots(health: Int) -> List<Float>
    [..Iter.map(1..=health, fn n -> Int.to_float(n) * 14)]
end

// The checks below run when you press Check. You don't need to change them.
test "three hearts"
    assert heart_spots(3) == [14, 28, 42]
end

test "one heart"
    assert heart_spots(1) == [14]
end

test "no hearts left"
    assert heart_spots(0) == []
end
```

### Seven sand dollars

`sand_dollar_at` makes a sand dollar from a number, as `Enemy.arriving`
makes a crab. This program draws three on the sea floor, with one call
for each. In the goal there are seven, from the left edge to the right.
Make the seven from a range.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    [floor(), sand_dollar_at(1), sand_dollar_at(2), sand_dollar_at(3)]
    |> picture.group()
    |> canvas.show()
end

fn sand_dollar_at(n: Int) -> Picture
    picture.circle(12)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(Int.to_float(n) * 50 - 200, 0)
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
Move{x: -150.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -100.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -50.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

```nomi-hint
A range of the numbers 1 to 7 is 1..=7. In the "A range" step, fresh made its crabs with Iter.map and a range.
```

```nomi-hint
In place of the three calls, put ..Iter.map(1..=7, sand_dollar_at) after floor() in the list.
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    [floor(), ..Iter.map(1..=7, sand_dollar_at)]
    |> picture.group()
    |> canvas.show()
end

fn sand_dollar_at(n: Int) -> Picture
    picture.circle(12)
    |> picture.fill(.Rgb((240, 225, 190)))
    |> picture.move(Int.to_float(n) * 50 - 200, 0)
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
Move{x: -150.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -100.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: -50.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 50.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 100.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 150.0, y: 0.0}
Circle{radius: 12.0, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
-->

## What you learned

- A range is every whole number from one number to another: `1..=5` is
  the numbers 1 to 5, with both ends in it.
- `Iter.map` over a range calls a function with each number. With a
  function that makes one thing from one number, such as
  `Enemy.arriving`, a range makes as many as you ask for.
- A count of ticks can make things too: a remainder says when, and a
  division says which one.
- A range that ends before it starts, such as `1..=0`, holds nothing.
- An `if` with `else if` asks one question after another, and the first
  `True` picks the value.
- The `Iter` functions take a list, a range, a text and a set. `[..` or
  `Iter.to_list()` collects what they hand on into a list, and
  `Iter.to_set()` into a set.

Next: [One of several kinds](/book/one-of-several-kinds/), where a second
kind of enemy arrives, the shark, with a type that is one of several
kinds.
