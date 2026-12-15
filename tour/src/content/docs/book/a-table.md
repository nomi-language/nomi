---
title: "25. A table"
description: "Learn Programming with Nomi, chapter 25: keep a list of records, sort it with Iter.sort_by and keep the first few with Iter.take, so the game over card lists the three best runs."
---

When the narwhal is beaten, the game over card says how long it lasted.
In this chapter the card also lists the three best runs since the page
opened, the most sand dollars first. The runs are a list of records, each
a number of sand dollars and a time, and the list on the card is that
list sorted and cut short.

Start with the game you finished in
[chapter 24](/book/text-is-data-too/). Press **Play**, click the picture,
and play until the crabs and sharks take your five hearts. The card says
how long you lasted. Press Enter, and that run is forgotten.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    hud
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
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
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh(), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh(), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

/// The game-over screen, with how long the narwhal lasted.
fn game_over(seconds: Int) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text and sand dollar count drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```
<!-- expect
ok a sand dollar in reach is gathered and one out of reach is not
ok every crab takes its step each tick
ok a crab that touches the narwhal bites and is gone
ok every sixth enemy to arrive is a shark
ok a crab touches the narwhal closer than 19, and not at 19
ok every arriving enemy starts outside the arena
ok the time survived reads as minutes and seconds
ok the hearts are as many as the health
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
test result: ok. 18 passed, 0 failed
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
Move{x: -182.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -168.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -154.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -140.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -126.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "0:00", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
Save
Move{x: 158.3, y: 136.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 200, blue: 60}), outline: Some(Outline{color: Paint{red: 200, green: 140, blue: 20}, thickness: 1.0})}
Restore
Save
Move{x: 170.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "0", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Move{x: -182.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -168.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -154.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -140.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -126.0, y: 136.0}
Save
Move{x: -2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 2.8, y: 1.6}
Circle{radius: 3.2, fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Polygon{points: [(-5.7, 0.2), (5.7, 0.2), (0.0, -6.5)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 0.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "0:00", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
Save
Move{x: 158.3, y: 136.0}
Circle{radius: 5.0, fill: Some(Paint{red: 255, green: 200, blue: 60}), outline: Some(Outline{color: Paint{red: 200, green: 140, blue: 20}, thickness: 1.0})}
Restore
Save
Move{x: 170.0, y: 136.0}
Save
Scale{wide: 0.45, tall: 0.45}
Text{words: "0", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
reads input
-->

## The best three

### Runs to keep

A finished run is two numbers that belong together, the sand dollars it
gathered and the seconds it lasted, so it is a struct. `hud.nomi` draws
the card, so add `Run` there, after the imports:

```nomi
// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end
```

The game remembers only what is in its state, so the runs go there, as a
list. In `main.nomi`, add a `runs` field to `Game`, after `age`, and change
the comment above it:

```nomi
// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>
```

`main.nomi` imports `hud` itself, not a name from it, so the type is
written `hud.Run`, as `screen.wide` is written with its file's name.

A list of structs with the same fields is a **table**. Each run is a row,
and each field is a column: a column of sand dollars and a column of
seconds.

`fresh` makes the game a run starts with. It now takes the runs so far
and keeps them. Change `main` and `fresh` to these:

```nomi
fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end
```

The first game starts with no runs, `[]`. In `step`, Enter starts the
next run with the runs so far. Change `fresh()` there to
`fresh(game.runs)`:

```nomi
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
```

A new run starts over in everything but the runs: no sand dollars, five
hearts, no enemies. A `fresh` that set `runs` to `[]` would forget them
each time you play again.

The tests in `main.nomi` call `fresh()` too. Change each of them to
`fresh([])`.

A run is finished on the tick its last heart goes. In `played`, change
the last line, `{..cleared, narwhal: bitten}`, to these:

```nomi
    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
```

- `after` is the game `played` handed back before.
- When this tick's bites beat the narwhal, the run goes on the end of the
  list, as a new enemy does in `joined`.
- `step` calls `played` only while the narwhal has hearts, so each run is
  added once.

For now the card only counts the runs. In `hud.nomi`, change
`game_over` to this:

```nomi
/// The game-over screen, with how long the narwhal lasted and how many runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Runs: ${Iter.count(runs)}", .Small, .White, 0, -20),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end
```

In `main.nomi`, `draw_over` hands the runs over. Change its line with
`hud.game_over` to this:

```nomi
        hud.game_over(game.age / 60, game.runs),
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
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

/// The game-over screen, with how long the narwhal lasted and how many runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Runs: ${Iter.count(runs)}", .Small, .White, 0, -20),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text and sand dollar count drawn on it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

Press **Play** and leave the keys alone. When the last heart goes, the
card says "Runs: 1". Press Enter and leave the keys alone again: "Runs:
2".

### A row for each run

Each run should be a line on the card, each lower than the one before,
so a row needs its place in the list: 0 for the first, 1 for the second.
Add `board` to `hud.nomi`, above `game_over`:

```nomi
fn board(runs: List<Run>) -> Picture
    runs
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end
```

- `Iter.with_index()` hands on each run with its place in the list,
  starting at 0. The two travel together as a tuple: `(0, first run)`,
  `(1, second run)` and so on.
- The lambda takes the tuple apart in its parameter, `(n, run)`, as the
  crab's legs did in [chapter 19](/book/a-function-with-no-name/).
- The first row is at -34, the second at -45: 11 lower for each place.
  `n + 1` numbers the rows from 1, since places start at 0.
- A call too long for one line gets a line for each value, as
  `screen.words` does here.

The rows go on a card of their own, a dark box with an edge. Add `card`
to `screen.nomi`, after `words`:

```nomi
/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end
```

The first lines of `screen.nomi` can say what the file holds now:

```nomi
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.
```

In `game_over`, the card goes over the shade, and "Best runs" and the
board take the place of the count. Change `game_over` to this:

```nomi
/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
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
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

fn board(runs: List<Run>) -> Picture
    runs
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

Press **Play** and play three runs, pressing Enter after each. The card
lists every run, in the order you played them.

### Best first

The best run should be at the top. `Iter.sort_by` puts a list in order.
It needs to know what to order the runs by, and a lambda says so: it
takes a run and hands back the value to sort by. Add `best` to
`hud.nomi`, above `board`:

```nomi
// The runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    Iter.sort_by(runs, .Descending, fn run -> run.dollars)
end
```

- `fn run -> run.dollars` is the **key**. `Iter.sort_by` calls it with
  each run and compares the numbers it hands back.
- `.Descending` says to go from the greatest key down. Without it the
  order is `.Ascending`, from the least up. Both are kinds of an enum,
  like `.Crab` and `.Shark`.
- `Iter.sort_by` hands back a new list. `game.runs` keeps the order the
  runs were played in.

In `board`, hand the runs to `best` before they are drawn. Change its
first line, `runs`, to this:

```nomi
    best(runs)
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
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

// The runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    Iter.sort_by(runs, .Descending, fn run -> run.dollars)
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

Press **Play** and play three runs. The run with the most sand dollars is
at the top.

### Only three

The card has room for three rows. `Iter.take` hands on the first few
items of what it is given and drops the rest. After the sort, the first
three are the best three. Change `best` to this:

```nomi
// The best three runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> run.dollars)
    |> Iter.take(3)
    |> Iter.to_list()
end
```

`best` is a pipeline now: sort, then take three, then collect them into
a list. The order of the steps matters. Taking three first and sorting
after would keep the first three runs you played, and the best run
would be there only by luck.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

// The best three runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> run.dollars)
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

Press **Play** and play four runs. The worst of them is not on the card.

### Ties

Two runs can gather the same number of sand dollars. Then the one that
lasted longer should go first. A key can be a tuple of two values,
`(run.dollars, run.seconds)`. Tuples are compared a place at a time: the
first values decide, and only when they are equal do the second ones. In
`best`, change the line with `Iter.sort_by` to this:

```nomi
    |> Iter.sort_by(.Descending, fn run -> (run.dollars, run.seconds))
```

`best` is worth a test. Add this one to `hud.nomi`, above the test for
`time`:

```nomi
test "the board keeps the three runs with the most sand dollars"
    runs = [
        Run{dollars: 9, seconds: 40},
        Run{dollars: 80, seconds: 300},
        Run{dollars: 30, seconds: 120},
        Run{dollars: 41, seconds: 150},
    ]

    assert Iter.map(best(runs), fn run -> run.dollars) |> Iter.to_list() == [80, 41, 30]
end
```

The test maps `best`'s runs to their sand dollars and compares those.
None of its runs tie, so the seconds show their part only on the card,
when two runs gather the same sand dollars.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    enemies.Enemy
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

// The best three runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.dollars, run.seconds))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs with the most sand dollars"
    runs = [
        Run{dollars: 9, seconds: 40},
        Run{dollars: 80, seconds: 300},
        Run{dollars: 30, seconds: 120},
        Run{dollars: 41, seconds: 150},
    ]

    assert Iter.map(best(runs), fn run -> run.dollars) |> Iter.to_list() == [80, 41, 30]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

Press **Play**, click the picture, and play a few runs. The card shows
your best three so far, until you edit the program or open the page
again.

## Change it

Make these changes, and play a few runs after each. With `health: 1`
in `Narwhal.new`, a run ends at the first bite.

1. In `best`, change `Iter.take(3)` to `Iter.take(1)`. The card shows
   only the best run. Put 3 back.
2. In `best`, change `.Descending` to `.Ascending`. The card shows the
   three worst runs, worst first. Put `.Descending` back.
3. In `best`, change the key to `fn run -> run.seconds`. The longest runs
   come first, whatever their sand dollars. Change it back.
4. In `step`, change `fresh(game.runs)` to `fresh([])`. Each run forgets
   the ones before, and the card shows only the run that just ended.
   Change it back.
5. Press **Reset to this step** above your program, and then **Are you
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
    hud
    narwhal.Narwhal
    place.Place
    screen
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    age:         Int
    runs:        List<hud.Run>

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
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{
        narwhal:     Narwhal.new(),
        sand_dollar: Place{x: 100, y: 60},
        dollars:     0,
        enemies:     [],
        age:         0,
        runs:,
    }
end

// One tick of the game: played, or over until Enter starts a new one.
fn step(game: Game, input: Input) -> Game
    if Narwhal.beaten?(game.narwhal) then
        if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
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

    after = {..cleared, narwhal: bitten}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars: after.dollars, seconds: after.age / 60}]}
    else
        after
    end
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
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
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
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.age / 60, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.age / 60, game.dollars)
end

test "a sand dollar in reach is gathered and one out of reach is not"
    game = fresh([])
    near = {..Narwhal.new(), place: Place{x: 90, y: 60}}
    gathered = Game.gathered(game, near)

    assert gathered.dollars == 1
    assert gathered.sand_dollar != game.sand_dollar
    assert Game.gathered(game, Narwhal.new()) == game
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy{place: Place{x: 50, y: 0}, kind: .Crab}
    two = Enemy{place: Place{x: 100, y: 50}, kind: .Crab}
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy{place: Place{x: 10, y: 0}, kind: .Crab}
    far = Enemy{place: Place{x: 100, y: 0}, kind: .Crab}
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    speed: Float
    size:  Float
    color: picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{speed: 1.2, size: 9, color: .Orange}
            .Shark -> Traits{speed: 0.7, size: 22, color: .Gray}
        end
    end
end

struct Enemy
    place: Place
    kind:  Kind

    /// The `n`th enemy to arrive, right outside one of the four edges. Every
    /// sixth is a shark.
    //! assert Enemy.arriving(6).kind is .Shark
    //! assert Enemy.arriving(7).kind is .Crab
    //
    fn arriving(n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind = if Int.remainder(n, 6) == 0 then Kind.Shark else Kind.Crab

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

        Enemy{place: edge, kind:}
    end

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color = Enemy.traits(enemy).color

        shape =
            case enemy.kind
                .Crab -> crab(color)
                .Shark when narwhal.place.x < enemy.place.x -> picture.flip(shark(color))
                .Shark -> shark(color)
            end

        Place.moved_to(shape, enemy.place)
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

fn shark(color: picture.Color) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(-22, 0), (-33, 12), (-36, 13), (-30, 1), (-34, -9), (-31, -9)])
        |> picture.fill(color)

    fin =
        picture.curve([(6, 7), (-2, 19), (-5, 19), (-8, 7)])
        |> picture.fill(color)

    flipper =
        picture.curve([(6, -5), (0, -14), (-3, -13), (-2, -6)])
        |> picture.fill(color)

    body =
        picture.curve([
            (27,  1),
            (20,  7),
            (6,   9),
            (-10, 7),
            (-24, 2),
            (-24, -2),
            (-10, -6),
            (6,   -8),
            (20,  -6),
        ])
        |> picture.fill(color)

    under =
        picture.curve([(22, -4), (6, -8), (-10, -6), (-20, -3), (-8, -3), (8, -4)])
        |> picture.fill(belly)

    gills =
        [9.0, 6.0, 3.0]
        |> Iter.map(fn x ->
            picture.line(1, 6)
            |> picture.outline(.Black, 0.6)
            |> picture.fade(50%)
            |> picture.move(x, -2)
        end)
        |> Iter.to_list()
        |> picture.group()

    mouth =
        picture.line(-9, 1)
        |> picture.outline(.Black, 1)
        |> picture.move(24, -3)

    picture.group([tail, fin, flipper, body, under, gills, mouth, eye(17, 3)])
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new()

    assert Enemy.touching?(Enemy{place: Place{x: 18.9, y: 0}, kind: .Crab}, narwhal)
    assert not Enemy.touching?(Enemy{place: Place{x: 19, y: 0}, kind: .Crab}, narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the time survived and the
//# sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the sand dollars it gathered and how long it lasted.
struct Run
    dollars: Int
    seconds: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the time survived and the sand dollars.
fn draw(health: Int, seconds: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words(time(seconds), .Medium, .White, 0, row),
        screen.purse(dollars, screen.wide / 2 - 30, row),
    ]
    |> picture.group()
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

// Seconds as minutes and seconds: 65 is "1:05".
//! assert time(65) == "1:05"
//! assert time(600) == "10:00"
//
fn time(seconds: Int) -> String
    "${seconds / 60}:${String.pad_start("${Int.remainder(seconds, 60)}", 2, "0")}"
end

// The best three runs, the most sand dollars first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.dollars, run.seconds))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  ${run.dollars} sand dollars   ${time(run.seconds)}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

/// The game-over screen, with how long the narwhal lasted and the best runs.
fn game_over(seconds: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You lasted", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words(time(seconds), .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs with the most sand dollars"
    runs = [
        Run{dollars: 9, seconds: 40},
        Run{dollars: 80, seconds: 300},
        Run{dollars: 30, seconds: 120},
        Run{dollars: 41, seconds: 150},
    ]

    assert Iter.map(best(runs), fn run -> run.dollars) |> Iter.to_list() == [80, 41, 30]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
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
//# The screen's size, and the text, cards and sand dollar count drawn on
//# it.

import std::picture.{self, Picture}

once wide: Float = 400
once high: Float = 300

fn floor() -> Picture
    picture.rectangle(wide, high)
    |> picture.fill(.Rgb((18, 48, 78)))
end

enum Size
    Small
    Medium
    Large

    fn scale(size: Size) -> Float
        case size
            .Small  -> 36%
            .Medium -> 45%
            .Large  -> 90%
        end
    end
end

/// `text` in one of the three sizes, in `color`, at `x`, `y`.
fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

/// A dark card `width` across and `height` high, to put words on.
fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

/// A sand dollar and the amount `dollars` beside it, at `x`, `y`.
fn purse(dollars: Int, x: Float, y: Float) -> Picture
    amount = "${dollars}"
    half = Int.to_float(String.length(amount)) * 2.7

    coin =
        picture.circle(5)
        |> picture.fill(.Rgb((255, 200, 60)))
        |> picture.outline(.Rgb((200, 140, 20)), 1)
        |> picture.move(x - half - 9, y)

    picture.group([coin, words(amount, .Medium, .White, x, y)])
end
```

## Tuples

You met tuples in [chapter 19](/book/a-function-with-no-name/): values
in round brackets, told apart by their order, such as each of the crab's
legs. A tuple can be taken apart on a line of its own:

```nomi-run
fn main()
    run = (41, 150)
    (dollars, seconds) = run

    dbg dollars
    dbg seconds / 60
end
```
<!-- expect
dbg line 5: dollars = 41
dbg line 6: seconds / 60 = 2
-->

The left side of `(dollars, seconds) = run` has the shape of the tuple
with a name in each place, and each name gets the value in that place:
`dollars` is 41 and `seconds` is 150.

So why is a run a `Run` and not a tuple such as `(41, 150)`? A struct
names its fields, so `run.dollars` says what it is. Nothing in
`(41, 150)` says that 41 is the sand dollars. For your own data, a
struct is usually the better choice. A tuple suits values that are
together only for a moment, such as the two `Iter.with_index` hands you,
or a sort key. Take the tuple apart where you get it and give its values
names, as `board` does.

## A table that prints

A table does not need a picture. This program prints the runs, the best
first.

```nomi-run
import std::io

struct Run
    dollars: Int
    seconds: Int
end

fn main()
    runs = [
        Run{dollars: 9, seconds: 40},
        Run{dollars: 80, seconds: 300},
        Run{dollars: 30, seconds: 120},
    ]

    runs
    |> Iter.sort_by(.Descending, fn run -> run.dollars)
    |> Iter.map(fn run -> "${run.dollars} sand dollars in ${run.seconds} seconds")
    |> Iter.each(io.print)
end
```
<!-- expect
80 sand dollars in 300 seconds
30 sand dollars in 120 seconds
9 sand dollars in 40 seconds
-->

`Iter.each` calls a function with each item and hands nothing on. Use it
when the function is called for what it does, such as printing.
`Iter.map` is for making new values. Most programs that keep records
work this way: a list of structs, and pipelines that sort it, filter it,
count it and print it.

## Predict it

This program draws nothing. Decide what the five lines print, then press
**Show me**.

```nomi-run predict
fn main()
    animals = ["seal", "eel", "narwhal", "crab"]

    dbg Iter.sort(animals)
    dbg Iter.sort_by(animals, fn name -> String.length(name))
    dbg Iter.sort_by(animals, .Descending, fn name -> String.length(name))
    dbg Iter.to_list(Iter.take(animals, 2))
    dbg Iter.to_list(Iter.take(Iter.sort(animals), 9))
end
```
<!-- expect
dbg line 4: Iter.sort(animals) = ["crab", "eel", "narwhal", "seal"]
dbg line 5: Iter.sort_by(animals, fn name -> String.length(name)) = ["eel", "seal", "crab", "narwhal"]
dbg line 6: Iter.sort_by(animals, .Descending, fn name -> String.length(name)) = ["narwhal", "seal", "crab", "eel"]
dbg line 7: Iter.to_list(Iter.take(animals, 2)) = ["seal", "eel"]
dbg line 8: Iter.to_list(Iter.take(Iter.sort(animals), 9)) = ["crab", "eel", "narwhal", "seal"]
-->

`Iter.sort` sorts a list of plain values, with no key, and texts go in
the order of the alphabet. Sorted by length, "eel" is first. "seal" and
"crab" are both 4 long, and they keep the order they had in the list,
"seal" before "crab", going up and going down. `Iter.take(animals, 2)`
does not sort: it takes the first two as they are. The list has four
names, so taking 9 hands on all four.

## Your turn

### Right to left

`right_to_left` should put places in order from the right of the arena
to the left, the greatest `x` first. It puts the leftmost first. Fix it
until both tests pass.

```nomi-run lesson
struct Place
    x: Float
    y: Float
end

fn right_to_left(places: List<Place>) -> List<Place>
    Iter.sort_by(places, fn place -> place.x)
end

// The checks below run when you press Check. You don't need to change them.
test "three crabs"
    left = Place{x: -120, y: 40}
    middle = Place{x: 30, y: -70}
    right = Place{x: 140, y: 20}

    assert right_to_left([middle, left, right]) == [right, middle, left]
end

test "already in order"
    right = Place{x: 50, y: 0}
    left = Place{x: -50, y: 0}

    assert right_to_left([right, left]) == [right, left]
end
```

```nomi-hint
Iter.sort_by goes from the least key up unless it is told otherwise.
```

```nomi-hint
Put .Descending before the key: Iter.sort_by(places, .Descending, fn place -> place.x).
```

```nomi-solution
struct Place
    x: Float
    y: Float
end

fn right_to_left(places: List<Place>) -> List<Place>
    Iter.sort_by(places, .Descending, fn place -> place.x)
end

// The checks below run when you press Check. You don't need to change them.
test "three crabs"
    left = Place{x: -120, y: 40}
    middle = Place{x: 30, y: -70}
    right = Place{x: 140, y: 20}

    assert right_to_left([middle, left, right]) == [right, middle, left]
end

test "already in order"
    right = Place{x: 50, y: 0}
    left = Place{x: -50, y: 0}

    assert right_to_left([right, left]) == [right, left]
end
```

### A numbered board

`numbered` should put a number in front of each run, starting at 1, as
the card does. It starts at 0. Fix it until both tests pass.

```nomi-run lesson
struct Run
    dollars: Int
    seconds: Int
end

fn numbered(runs: List<Run>) -> List<String>
    runs
    |> Iter.with_index()
    |> Iter.map(fn (n, run) -> "${n}. ${run.dollars} sand dollars")
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three runs"
    runs = [
        Run{dollars: 41, seconds: 150},
        Run{dollars: 30, seconds: 120},
        Run{dollars: 9, seconds: 40},
    ]

    assert numbered(runs) == ["1. 41 sand dollars", "2. 30 sand dollars", "3. 9 sand dollars"]
end

test "one run"
    assert numbered([Run{dollars: 5, seconds: 30}]) == ["1. 5 sand dollars"]
end
```

```nomi-hint
Iter.with_index counts places from 0. What number should the first run get?
```

```nomi-hint
Inside the text, write n + 1 where it says n.
```

```nomi-solution
struct Run
    dollars: Int
    seconds: Int
end

fn numbered(runs: List<Run>) -> List<String>
    runs
    |> Iter.with_index()
    |> Iter.map(fn (n, run) -> "${n + 1}. ${run.dollars} sand dollars")
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "three runs"
    runs = [
        Run{dollars: 41, seconds: 150},
        Run{dollars: 30, seconds: 120},
        Run{dollars: 9, seconds: 40},
    ]

    assert numbered(runs) == ["1. 41 sand dollars", "2. 30 sand dollars", "3. 9 sand dollars"]
end

test "one run"
    assert numbered([Run{dollars: 5, seconds: 30}]) == ["1. 5 sand dollars"]
end
```

### The longest runs

`longest` should hand back the seconds of the three runs that lasted
longest, the longest first. It hands back every run's seconds, in the
order the runs were played. Add two steps to the pipeline until both
tests pass.

```nomi-run lesson
struct Run
    dollars: Int
    seconds: Int
end

fn longest(runs: List<Run>) -> List<Int>
    runs
    |> Iter.map(fn run -> run.seconds)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the three longest, longest first"
    runs = [
        Run{dollars: 12, seconds: 62},
        Run{dollars: 30, seconds: 58},
        Run{dollars: 4, seconds: 71},
        Run{dollars: 9, seconds: 55},
    ]

    assert longest(runs) == [71, 62, 58]
end

test "two runs"
    runs = [Run{dollars: 12, seconds: 62}, Run{dollars: 30, seconds: 98}]

    assert longest(runs) == [98, 62]
end
```

```nomi-hint
Sort before you take. The key is the run's seconds, and the most should come first.
```

```nomi-hint
Add two steps above Iter.map: Iter.sort_by(.Descending, fn run -> run.seconds) and then Iter.take(3).
```

```nomi-solution
struct Run
    dollars: Int
    seconds: Int
end

fn longest(runs: List<Run>) -> List<Int>
    runs
    |> Iter.sort_by(.Descending, fn run -> run.seconds)
    |> Iter.take(3)
    |> Iter.map(fn run -> run.seconds)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "the three longest, longest first"
    runs = [
        Run{dollars: 12, seconds: 62},
        Run{dollars: 30, seconds: 58},
        Run{dollars: 4, seconds: 71},
        Run{dollars: 9, seconds: 55},
    ]

    assert longest(runs) == [71, 62, 58]
end

test "two runs"
    runs = [Run{dollars: 12, seconds: 62}, Run{dollars: 30, seconds: 98}]

    assert longest(runs) == [98, 62]
end
```

## Changes to try

The game is yours now. Each of these is a change you can make with what
Part 3 taught. They are in order, easiest first.

- **More hearts.** One number in `Narwhal.new`.
- **A longer board.** The top five. One number in `best`, and the card
  may need to be taller.
- **The longest run.** A line under the board that says how long the
  longest run lasted. Sort by seconds, take one, and draw it as `board`
  draws a row.
- **A third kind of enemy.** A jellyfish, slow and pink. Add it to
  `Kind`, and Nomi tells you which `case` needs an arm. `Enemy.arriving`
  decides which kind arrives.

## What you learned

- A list of structs with the same fields is a **table**: a struct is a
  row and a field is a column.
- `Iter.sort_by` puts a list in order by a **key**, a function that hands
  back the value to sort by. `.Descending` goes from the greatest down.
- `Iter.sort` sorts numbers or texts as they are.
- `Iter.take` hands on the first few items. Sort first, then take.
- `Iter.with_index` hands on each item with its place, from 0, as a
  tuple.
- Tuples compare a place at a time, so a tuple key sorts by its second
  value when the first values are equal.
- `(dollars, seconds) = run` takes a tuple apart.
- A struct is usually the better way to keep your own values together.
  A tuple suits values that are together only for a moment.
- What the game must remember from one run to the next goes in its
  state, and `fresh` hands it on.
- `Iter.each` calls a function with each item for what it does.

## What you learned in Part 3

- A **list** in the state holds as many things as the game needs, and
  `Iter.map` makes something from each ([chapter 18](/book/a-list-of-crabs/)).
- A **lambda** is a function with no name, written where it is used
  ([chapter 19](/book/a-function-with-no-name/)).
- `Iter.filter` keeps the items a rule says yes to
  ([chapter 20](/book/keeping-some/)).
- `Iter.count`, `Iter.sum` and their kin boil a list down to one value
  ([chapter 21](/book/boiling-it-down/)).
- A **range** makes a list from numbers nobody typed
  ([chapter 22](/book/lists-from-numbers/)).
- An **enum** lists the kinds a thing can be, and a `case` has an arm
  for each ([chapter 23](/book/one-of-several-kinds/)).
- Text is data: `String` functions measure it, change it and line it up
  ([chapter 24](/book/text-is-data-too/)).
- A list of records is a table, which a pipeline sorts and cuts short
  (this chapter).

With them you built a game: a narwhal that dodges crabs and sharks,
gathers sand dollars, and ends each run with a card of its best runs. The
narwhal cannot fight back yet.

The Language Tour covers these ideas in full, for readers who have
programmed before: [Collections](/collections/) and
[Structs, Enums, Distinct Types](/structs-enums-distinct/). It moves
faster than this book, and you do not need it to go on.

Next: Part 4, Fighting back. It starts with
[Maybe nothing](/book/maybe-nothing/), where the narwhal aims its tusk at
the nearest enemy, which may be nothing at all.
