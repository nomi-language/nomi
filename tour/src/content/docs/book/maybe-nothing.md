---
title: "26. Maybe nothing"
description: "Learn Programming with Nomi, chapter 26: meet Option, a value that may not be there, find the nearest enemy with Iter.min_by, and turn the narwhal's tusk toward a target with a case on Some and None."
---

Part 4, the last part, begins here. The narwhal starts to fight back, the
programs start to deal with things that are missing or go wrong, and by
the end of the part the game is finished.

In this chapter the narwhal picks a target: the nearest enemy inside its
range, a faint disc around it. Then it turns its tusk toward the target.
Often there is no enemy that near, so the target is a value that may not
be there. Nomi has a type for that, `Option`.

Start with the game you finished in [chapter 25](/book/a-table/), with
one more tab, `pose.nomi`, which holds only a comment so far. Press
**Play**, click the picture and swim. The tusk points the way the
narwhal last swam, right or left, wherever the crabs are.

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

    // The `n`th enemy to arrive, just outside one of the four edges. Every
    // sixth is a shark.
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

    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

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

test "every sixth enemy to arrive is a shark"
    assert Enemy.arriving(6).kind is .Shark
    assert Enemy.arriving(7).kind is .Crab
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

test "the time survived reads as minutes and seconds"
    assert time(65) == "1:05"
    assert time(600) == "10:00"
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

    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    // The narwhal faces the way it last swam across: right or left.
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

fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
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

    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "between keeps a number inside its limits"
    assert between(5, 0, 10) == 5
    assert between(-3, 0, 10) == 0
    assert between(12, 0, 10) == 10
end

test "toward moves no farther than the pace, and stops on arrival"
    from = Place{x: 0, y: 0}

    assert Place.toward(from, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    assert Place.toward(from, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
end

// FILE: pose.nomi
//# How the narwhal looks from one tick to the next: which way it faces and
//# how far through a tail beat it is. None of it changes the game's rules.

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

fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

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
ok the board keeps the three runs with the most sand dollars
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
test result: ok. 19 passed, 0 failed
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
Text{words: "0:00", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Text{words: "0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Text{words: "0:00", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Text{words: "0", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Restore
reads input
-->

## A target

### The nearest enemy

The narwhal's target starts with the enemy nearest to it. In
`narwhal.nomi`, add `enemies.Enemy` to the import:

```nomi
import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    enemies.Enemy
    place.{Drift, Place, between}
    screen
end
```

`enemies.nomi` imports `narwhal.nomi` too. Two files may import each
other. Now add `nearest` to `Narwhal`, after `steered`:

```nomi
    fn nearest(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy -> Place.distance(enemy.place, narwhal.place))
    end
```

`Iter.min_by` takes a key, as `Iter.sort_by` does, and hands back the
item whose key is least: here, the enemy at the least distance. But for
the first second of a run the list of enemies is empty, and there is no
nearest one. So `Iter.min_by` does not hand back an `Enemy`. It hands
back an `Option<Enemy>`.

`Option` is an enum from Nomi's library with two values:

- `Some` carries a value, as `.Rgb((225, 230, 235))` carries three
  numbers. `Some(enemy)` is an enemy that is there.
- `None` carries nothing. It means there is no value.

The type in the angle brackets says what `Some` carries, as `List<Enemy>`
says what a list holds. An `Option<Enemy>` is maybe an enemy.

A maybe is not the thing itself. This program asks for the length of the
shortest word, and it does not run:

```nomi-run error
fn main()
    words = ["pear", "fig", "plum"]
    shortest = Iter.min_by(words, fn word -> String.length(word))

    dbg String.length(shortest)
end
```
<!-- expect
main.nomi:5:23: argument 1: expected String, got Option<String>
-->

`String.length` takes a `String`, and `shortest` is an `Option<String>`.
Here the list has three words, but Nomi checks the type, not the list.
The same function could get an empty list another day.

### In range

The target is the nearest enemy, but only when it is close. Add a
`range` part to `Narwhal`, after `speed`, and start it at 110 in `new`
with the line `range:  110,`.

To look inside an `Option`, use a `case`, with an arm for each value.
Add `target` after `nearest`. Below are `Narwhal`'s parts, with `range`
added, and then `target`. The functions between them are not shown.

```nomi
struct Narwhal
    place:  Place
    drift:  Drift
    age:    Int
    stroke: Int
    facing: Float
    health: Int
    speed:  Float
    range:  Float

    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.nearest(narwhal, enemies)
            Some(enemy) ->
                if Place.distance(enemy.place, narwhal.place) < narwhal.range then
                    Some(enemy)
                else
                    None
                end

            None ->
                None
        end
    end
```

- The arm `Some(enemy)` is taken when there is a nearest enemy. It names
  the enemy inside `enemy`, and the name holds only in that arm.
- An arm too long for one line ends its first line with `->`. What it
  hands back goes on the lines below, one step in, up to the next arm.
- The `Some` arm hands back `Some(enemy)` when the enemy is within range,
  and `None` when it is farther.
- The `None` arm is taken when there are no enemies at all. Then there is
  no target either.

A `case` on an `Option` must have both arms, as a `case` on `Kind` must
name every kind. Leave out the `None` arm, and the program does not run.
The `case` is the only way to the enemy inside, so no part of the program
can use the target and forget that there may be none.

### The disc

The player should see the range. In `draw`, add `ring` at the top: a
circle whose edge is `range` from its middle, almost see-through.

```nomi
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)
```

Then change the last line of `draw`, `Place.moved_to(shown, narwhal.place)`,
to these, so the disc goes under the narwhal and moves with it:

```nomi
        [ring, shown]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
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

    // The `n`th enemy to arrive, just outside one of the four edges. Every
    // sixth is a shark.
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

    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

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

test "every sixth enemy to arrive is a shark"
    assert Enemy.arriving(6).kind is .Shark
    assert Enemy.arriving(7).kind is .Crab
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

test "the time survived reads as minutes and seconds"
    assert time(65) == "1:05"
    assert time(600) == "10:00"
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
    enemies.Enemy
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
    range:  Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            age:    0,
            stroke: 0,
            facing: 1,
            health: 5,
            speed:  2.5,
            range:  110,
        }
    end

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

    fn nearest(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy -> Place.distance(enemy.place, narwhal.place))
    end

    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.nearest(narwhal, enemies)
            Some(enemy) ->
                if Place.distance(enemy.place, narwhal.place) < narwhal.range then
                    Some(enemy)
                else
                    None
                end

            None ->
                None
        end
    end

    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    // The narwhal faces the way it last swam across: right or left.
    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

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

        [ring, shown]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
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

fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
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

    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "between keeps a number inside its limits"
    assert between(5, 0, 10) == 5
    assert between(-3, 0, 10) == 0
    assert between(12, 0, 10) == 10
end

test "toward moves no farther than the pace, and stops on arrival"
    from = Place{x: 0, y: 0}

    assert Place.toward(from, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    assert Place.toward(from, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
end

// FILE: pose.nomi
//# How the narwhal looks from one tick to the next: which way it faces and
//# how far through a tail beat it is. None of it changes the game's rules.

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

fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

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

Press **Play**. A faint disc goes everywhere the narwhal goes. Crabs walk
into it, but nothing uses `target` yet.

## A tusk that turns

### The narwhal's pose

To point its tusk at a crab, the narwhal has to turn all the way around,
not only flip left or right. That needs a new way to draw it, and it goes
in a file of its own, `pose.nomi`. A `Pose` holds `age` and `stroke`, as
`Narwhal` did, `facing`, which is an `Angle` now, and `roll`. Your tail,
body, flipper, tusk and eye from chapters 8 to 17 move there unchanged,
with their tests. `Pose.draw` groups them and turns the group to its
facing.

When the tusk turns past straight up or straight down, the narwhal rolls
over, as a real one does, so its back stays on top. Over a few ticks its
picture gets thinner and comes back as its mirror image.
`picture.stretch(1, thick)` does that: it stretches a picture across by
one amount and up and down by another, and a negative amount mirrors it.

`Narwhal` keeps a `pose` in place of `age`, `stroke` and `facing`.
`steered` hands each tick's drift to `Pose.swum`, and `draw` draws the
disc and `Pose.draw`. Nothing in `narwhal.nomi` uses an angle now, so its
import of `std::angle.Angle` goes.

This step is code moved from one file to another, so you do not type it.
Press **Reset to this step** above your program, and then **Are you
sure?**.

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

    // The `n`th enemy to arrive, just outside one of the four edges. Every
    // sixth is a shark.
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

    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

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

test "every sixth enemy to arrive is a shark"
    assert Enemy.arriving(6).kind is .Shark
    assert Enemy.arriving(7).kind is .Crab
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

test "the time survived reads as minutes and seconds"
    assert time(65) == "1:05"
    assert time(600) == "10:00"
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims and takes bites.

import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    enemies.Enemy
    place.{Drift, Place, between}
    pose.Pose
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  2.5,
            range:  110,
        }
    end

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

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            pose: Pose.swum(narwhal.pose, drift),
        }
    end

    fn nearest(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy -> Place.distance(enemy.place, narwhal.place))
    end

    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.nearest(narwhal, enemies)
            Some(enemy) ->
                if Place.distance(enemy.place, narwhal.place) < narwhal.range then
                    Some(enemy)
                else
                    None
                end

            None ->
                None
        end
    end

    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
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

    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "between keeps a number inside its limits"
    assert between(5, 0, 10) == 5
    assert between(-3, 0, 10) == 0
    assert between(12, 0, 10) == 10
end

test "toward moves no farther than the pace, and stops on arrival"
    from = Place{x: 0, y: 0}

    assert Place.toward(from, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    assert Place.toward(from, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
end

// FILE: pose.nomi
//# How the narwhal looks from one tick to the next: which way it faces and
//# how far through a tail beat it is. None of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.Drift
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1}
    end

    // One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    // The narwhal at 0, 0, pointing its tusk along its facing.
    fn draw(pose: Pose) -> Picture
        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image. It is never drawn thinner than 70%: a flat
        // picture squeezed to nothing is a line, and a real narwhal rolling
        // over is not. The tusk stays on the line it points along.
        thick =
            if pose.roll < -0.7 then
                pose.roll
            else if pose.roll < 0 then
                -0.7
            else if pose.roll < 0.7 then
                0.7
            else
                pose.roll
            end

        [tail(pose.stroke), tusk(), body(pose.stroke), flipper(pose.stroke), eye(pose.age)]
        |> picture.group()
        |> picture.stretch(1, thick)
        |> picture.turn(pose.facing)
    end
end

fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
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

fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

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

Press **Play** and swim left. The narwhal faces right wherever it swims.
The rest of the chapter turns it toward its target.

### Which way to turn

The narwhal aims at a place, if it has one, so what it gets is an
`Option<Place>`. In `narwhal.nomi`, add `std::angle.Angle` back to the
import, and add `turned` after `target`:

```nomi
    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted =
            case aim
                Some(at) -> Some(Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x))
                None     -> None
            end

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end
```

`Angle.atan2` takes how far up and how far across one place is from
another, up first, and hands back the angle of the line between them.
0 degrees points right and 90 points up, the way `picture.turn` counts.

The `case` hands back an `Option<Angle>`: `Some` angle when there is a
place to aim at, and `None` when there is not. The `None` arm cannot make
up an angle. It passes the nothing on.

### A little each tick

A real narwhal does not snap round in one tick. In `pose.nomi`, add
`turned` to `Pose`, after `swum`:

```nomi
    // One tick of turning toward the angle that is wanted, if there is one,
    // the short way around. The roll is 1 when the narwhal is upright and -1
    // when it is mirrored; facing left it rolls over, a quarter of the way
    // each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end
```

- `Angle.toward` turns the first angle toward the second, the short way
  around, by no more than the third. Called each tick, it turns the tusk
  5 degrees at a time until it points at the target, and then holds it
  there.
- `Angle"5deg"` is an angle of 5 degrees written as a literal, the same
  as `Angle.degrees(5)`.
- With nothing wanted, the `None` arm keeps the facing the narwhal had.
- The last two lines are the roll: the narwhal rolls over when it faces
  anywhere to the left.

Two tests hold the turn to that. Add them to `pose.nomi`, above the test
"the tail beats only while the narwhal moves":

```nomi
test "a turn goes 5 degrees a tick and stops at the angle wanted"
    first = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    there = Pose.turned({..Pose.fresh(), facing: Angle"88deg"}, Some(Angle"90deg"))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end
```

A test can make an `Option` itself: `Some(Angle"90deg")` and `None` are
values like any other.

### Where to aim

The game knows the enemies, so the game says where to aim. In
`main.nomi`, add `aim` to `Game`, after `gathered`:

```nomi
    // Where the narwhal's tusk points: at its target, if it has one.
    fn aim(game: Game) -> Option<Place>
        case Narwhal.target(game.narwhal, game.enemies)
            Some(enemy) -> Some(enemy.place)
            None        -> None
        end
    end
```

In `played`, the narwhal is steered and then turned. Change its first
line to this:

```nomi
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))
```

The first line of `narwhal.nomi` can say what it does now:
`//# The narwhal the player steers: it swims, aims its tusk and takes bites.`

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

    // Where the narwhal's tusk points: at its target, if it has one.
    fn aim(game: Game) -> Option<Place>
        case Narwhal.target(game.narwhal, game.enemies)
            Some(enemy) -> Some(enemy.place)
            None        -> None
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
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))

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

    // The `n`th enemy to arrive, just outside one of the four edges. Every
    // sixth is a shark.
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

    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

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

test "every sixth enemy to arrive is a shark"
    assert Enemy.arriving(6).kind is .Shark
    assert Enemy.arriving(7).kind is .Crab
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

test "the time survived reads as minutes and seconds"
    assert time(65) == "1:05"
    assert time(600) == "10:00"
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims, aims its tusk and takes bites.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    enemies.Enemy
    place.{Drift, Place, between}
    pose.Pose
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  2.5,
            range:  110,
        }
    end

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

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            pose: Pose.swum(narwhal.pose, drift),
        }
    end

    fn nearest(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy -> Place.distance(enemy.place, narwhal.place))
    end

    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.nearest(narwhal, enemies)
            Some(enemy) ->
                if Place.distance(enemy.place, narwhal.place) < narwhal.range then
                    Some(enemy)
                else
                    None
                end

            None ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted =
            case aim
                Some(at) -> Some(Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x))
                None     -> None
            end

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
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

    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "between keeps a number inside its limits"
    assert between(5, 0, 10) == 5
    assert between(-3, 0, 10) == 0
    assert between(12, 0, 10) == 10
end

test "toward moves no farther than the pace, and stops on arrival"
    from = Place{x: 0, y: 0}

    assert Place.toward(from, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    assert Place.toward(from, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
end

// FILE: pose.nomi
//# How the narwhal looks from one tick to the next: which way it faces and
//# how far through a tail beat it is. None of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.Drift
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1}
    end

    // One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    // One tick of turning toward the angle that is wanted, if there is one,
    // the short way around. The roll is 1 when the narwhal is upright and -1
    // when it is mirrored; facing left it rolls over, a quarter of the way
    // each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    // The narwhal at 0, 0, pointing its tusk along its facing.
    fn draw(pose: Pose) -> Picture
        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image. It is never drawn thinner than 70%: a flat
        // picture squeezed to nothing is a line, and a real narwhal rolling
        // over is not. The tusk stays on the line it points along.
        thick =
            if pose.roll < -0.7 then
                pose.roll
            else if pose.roll < 0 then
                -0.7
            else if pose.roll < 0.7 then
                0.7
            else
                pose.roll
            end

        [tail(pose.stroke), tusk(), body(pose.stroke), flipper(pose.stroke), eye(pose.age)]
        |> picture.group()
        |> picture.stretch(1, thick)
        |> picture.turn(pose.facing)
    end
end

fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end

test "a turn goes 5 degrees a tick and stops at the angle wanted"
    first = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    there = Pose.turned({..Pose.fresh(), facing: Angle"88deg"}, Some(Angle"90deg"))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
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

fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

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

Press **Play**, click the picture and wait for the first crab. When it
walks into the disc, the tusk turns toward it and follows it. Swim away,
and the tusk stays where it last pointed. When a crab passes to the
narwhal's left, the narwhal rolls over.

The maybe passes from function to function: `nearest` hands one to
`target`, `target` to `aim`, `aim` to `turned`, and `turned` to
`Pose.turned`. On the way, each `None` arm passes the nothing on. Only
`Pose.turned` decides what no target means: keep facing the same way.

## Change it

Make these changes, and press **Play** after each.

1. In `Narwhal.new`, change `range: 110` to `range: 200`. The disc
   covers most of the arena, and the tusk finds a crab soon after it
   arrives. Put back 110.
2. In `Pose.turned`, change `Angle"5deg"` to `Angle"1deg"`. The tusk
   turns slowly and falls behind a crab that walks past. Put back 5.
3. In `Game.aim`, change `Narwhal.target` to `Narwhal.nearest`. The tusk
   follows the nearest enemy wherever it is, inside the disc or not.
   Change it back.
4. In `target`, delete the two lines of the `None` arm. The error says
   "non-exhaustive case on Option: missing None". Put them back.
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

    // Where the narwhal's tusk points: at its target, if it has one.
    fn aim(game: Game) -> Option<Place>
        case Narwhal.target(game.narwhal, game.enemies)
            Some(enemy) -> Some(enemy.place)
            None        -> None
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
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))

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

    // The `n`th enemy to arrive, just outside one of the four edges. Every
    // sixth is a shark.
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

    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {..enemy, place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed)}
    end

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

test "every sixth enemy to arrive is a shark"
    assert Enemy.arriving(6).kind is .Shark
    assert Enemy.arriving(7).kind is .Crab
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

test "the time survived reads as minutes and seconds"
    assert time(65) == "1:05"
    assert time(600) == "10:00"
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: narwhal.nomi
//# The narwhal the player steers: it swims, aims its tusk and takes bites.

import
    std::angle.Angle
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
    enemies.Enemy
    place.{Drift, Place, between}
    pose.Pose
    screen
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  2.5,
            range:  110,
        }
    end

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

        {
            ..narwhal,
            place: Place{
                x: between(narwhal.place.x + drift.across, -side, side),
                y: between(narwhal.place.y + drift.up, bottom, top),
            },
            drift:,
            pose: Pose.swum(narwhal.pose, drift),
        }
    end

    fn nearest(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy -> Place.distance(enemy.place, narwhal.place))
    end

    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.nearest(narwhal, enemies)
            Some(enemy) ->
                if Place.distance(enemy.place, narwhal.place) < narwhal.range then
                    Some(enemy)
                else
                    None
                end

            None ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted =
            case aim
                Some(at) -> Some(Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x))
                None     -> None
            end

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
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

    fn toward(from: Place, to: Place, pace: Float) -> Place
        Place{
            x: from.x + between(to.x - from.x, -pace, pace),
            y: from.y + between(to.y - from.y, -pace, pace),
        }
    end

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

    fn speed(drift: Drift) -> Float
        Float.hypot(drift.across, drift.up)
    end
end

fn between(n: Float, low: Float, high: Float) -> Float
    capped = if n > high then high else n

    if capped < low then low else capped
end

test "between keeps a number inside its limits"
    assert between(5, 0, 10) == 5
    assert between(-3, 0, 10) == 0
    assert between(12, 0, 10) == 10
end

test "toward moves no farther than the pace, and stops on arrival"
    from = Place{x: 0, y: 0}

    assert Place.toward(from, Place{x: 10, y: -10}, 2) == Place{x: 2, y: -2}
    assert Place.toward(from, Place{x: 1, y: 0}, 2) == Place{x: 1, y: 0}
end

test "an eased drift goes a share of the way"
    wanted = Drift{across: 2, up: 0}

    assert Drift.eased(Drift.still(), wanted, 50%) == Drift{across: 1, up: 0}
    assert Drift.speed(Drift{across: 3, up: 4}) == 5
end

// FILE: pose.nomi
//# How the narwhal looks from one tick to the next: which way it faces and
//# how far through a tail beat it is. None of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.Drift
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1}
    end

    // One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    // One tick of turning toward the angle that is wanted, if there is one,
    // the short way around. The roll is 1 when the narwhal is upright and -1
    // when it is mirrored; facing left it rolls over, a quarter of the way
    // each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    // The narwhal at 0, 0, pointing its tusk along its facing.
    fn draw(pose: Pose) -> Picture
        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image. It is never drawn thinner than 70%: a flat
        // picture squeezed to nothing is a line, and a real narwhal rolling
        // over is not. The tusk stays on the line it points along.
        thick =
            if pose.roll < -0.7 then
                pose.roll
            else if pose.roll < 0 then
                -0.7
            else if pose.roll < 0.7 then
                0.7
            else
                pose.roll
            end

        [tail(pose.stroke), tusk(), body(pose.stroke), flipper(pose.stroke), eye(pose.age)]
        |> picture.group()
        |> picture.stretch(1, thick)
        |> picture.turn(pose.facing)
    end
end

fn swing(tick: Int) -> Float
    -10 * Angle.cos(Angle.turns(Int.to_float(tick) / 40))
end

fn blinking?(tick: Int) -> Bool
    Int.remainder(tick, 60) < 6
end

// How far the body is pulled sideways at `x`, when its tail end is pulled by
// `pull`. The nose, at 11, stays put, and the pull grows toward the tail, at
// -23, so the body bends in one smooth curl.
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

test "the swing starts at -10, reaches 10 halfway round and comes back"
    assert swing(0) == -10
    assert swing(20) == 10
    assert swing(40) == swing(0)
    assert Float.equal_within?(swing(10), 0, 0.001)
end

test "the narwhal blinks for 6 ticks of every 60"
    assert blinking?(0)
    assert blinking?(5)
    assert not blinking?(6)
    assert blinking?(60)
end

test "the nose does not curl and the tail end curls the whole pull"
    assert curl(11, 9) == 0
    assert curl(-23, 9) == 9
end

test "a turn goes 5 degrees a tick and stops at the angle wanted"
    first = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    there = Pose.turned({..Pose.fresh(), facing: Angle"88deg"}, Some(Angle"90deg"))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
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

fn words(text: String, size: Size, color: picture.Color, x: Float, y: Float) -> Picture
    picture.text(text)
    |> picture.scale(Size.scale(size))
    |> picture.fill(color)
    |> picture.move(x, y)
end

fn card(width: Float, height: Float) -> Picture
    picture.rectangle(width, height)
    |> picture.fill(.Rgb((12, 32, 54)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
    |> picture.fade(8%)
end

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

## Away from the game

Many of Nomi's functions hand back an `Option` when there may be no
answer. `Iter.first` hands back the first item of a list, and an empty
list has none. `String.to_int` reads a whole number from text, and some
text is not a number.

```nomi-run
import std::io

fn main()
    queue = ["ada", "grace", "linus"]
    nobody: List<String> = []

    dbg Iter.first(queue)
    dbg Iter.first(nobody)

    io.print(next_up(queue))
    io.print(next_up(nobody))

    dbg String.to_int("41")
    dbg String.to_int("forty")

    io.print(next_year("41"))
    io.print(next_year("forty"))
end

fn next_up(queue: List<String>) -> String
    case Iter.first(queue)
        Some(name) -> "Next up: ${name}"
        None       -> "Nobody is waiting"
    end
end

fn next_year(typed: String) -> String
    case String.to_int(typed)
        Some(age) -> "Next year you will be ${age + 1}"
        None      -> "\"${typed}\" is not a number"
    end
end
```
<!-- expect
dbg line 7: Iter.first(queue) = Some("ada")
dbg line 8: Iter.first(nobody) = None
Next up: ada
Nobody is waiting
dbg line 13: String.to_int("41") = Some(41)
dbg line 14: String.to_int("forty") = None
Next year you will be 42
"forty" is not a number
-->

- `nobody` is written `List<String>` so that Nomi knows what the empty
  list would hold.
- `dbg` shows the `Option` itself: `Some("ada")`, or `None`.
- `next_up` and `next_year` each take an `Option` apart with a `case`.
  The `Some` arm uses the value, and the `None` arm says what to do
  without one.
- `"\"${typed}\""` puts quote marks around the text: `\"` is a quote
  mark inside a text.

In the last line of `main`, change `"forty"` to `"40"`, and press
**Run**.

## Predict it

This program draws nothing. Decide what the five lines print, then press
**Show me**.

```nomi-run predict
fn main()
    words = ["pear", "fig", "banana"]

    dbg Iter.min_by(words, fn word -> String.length(word))
    dbg Iter.first(Iter.filter(words, fn word -> String.length(word) > 9))
    dbg String.to_int("twelve")
    dbg doubled(String.to_int("21"))
    dbg doubled(String.to_int("twelve"))
end

fn doubled(found: Option<Int>) -> Int
    case found
        Some(n) -> n * 2
        None    -> 0
    end
end
```
<!-- expect
dbg line 4: Iter.min_by(words, fn word -> String.length(word)) = Some("fig")
dbg line 5: Iter.first(Iter.filter(words, fn word -> String.length(word) > 9)) = None
dbg line 6: String.to_int("twelve") = None
dbg line 7: doubled(String.to_int("21")) = 42
dbg line 8: doubled(String.to_int("twelve")) = 0
-->

"fig" is the shortest word, and `Iter.min_by` hands it back inside
`Some`. No word is longer than 9 letters, so the filter keeps none, and
`Iter.first` of nothing is `None`. "twelve" is a word, not digits, so
`String.to_int` gives `None`. `doubled` takes a maybe: "21" reads as
`Some(21)`, which it doubles to 42, and for `None` it hands back 0.

## Your turn

### Hearts from text

`hearts` reads the number of hearts a player typed. Text that is not a
number should give the usual 5. It gives 0. Fix it until both tests
pass.

```nomi-run lesson
// The hearts a player asked for. Text that is not a number gives the
// usual 5.
fn hearts(typed: String) -> Int
    case String.to_int(typed)
        Some(n) -> n
        None    -> 0
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a number"
    assert hearts("3") == 3
    assert hearts("8") == 8
end

test "not a number"
    assert hearts("lots") == 5
    assert hearts("") == 5
end
```

```nomi-hint
Which arm is taken when the text is not a number?
```

```nomi-hint
In the None arm, change 0 to 5.
```

```nomi-solution
// The hearts a player asked for. Text that is not a number gives the
// usual 5.
fn hearts(typed: String) -> Int
    case String.to_int(typed)
        Some(n) -> n
        None    -> 5
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a number"
    assert hearts("3") == 3
    assert hearts("8") == 8
end

test "not a number"
    assert hearts("lots") == 5
    assert hearts("") == 5
end
```

### The nearest sand dollar

`nearest` should hand back the sand dollar nearest to `from`, or `None`
when there are none. It measures only how far across each one is, so a
sand dollar straight above wins. Fix it until both tests pass.

```nomi-run lesson
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

// The sand dollar nearest to `from`, if there are any.
fn nearest(from: Place, dollars: List<Place>) -> Option<Place>
    Iter.min_by(dollars, fn dollar -> Float.abs(dollar.x - from.x))
end

// The checks below run when you press Check. You don't need to change them.
test "the nearest of three"
    near = Place{x: 30, y: 10}
    left = Place{x: -90, y: 0}
    high = Place{x: 0, y: 120}

    assert nearest(Place{x: 0, y: 0}, [left, near, high]) == Some(near)
end

test "none to find"
    assert nearest(Place{x: 0, y: 0}, []) == None
end
```

```nomi-hint
The key says what "near" means. Place.distance measures across and up together.
```

```nomi-hint
Change the key to fn dollar -> Place.distance(dollar, from).
```

```nomi-solution
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

// The sand dollar nearest to `from`, if there are any.
fn nearest(from: Place, dollars: List<Place>) -> Option<Place>
    Iter.min_by(dollars, fn dollar -> Place.distance(dollar, from))
end

// The checks below run when you press Check. You don't need to change them.
test "the nearest of three"
    near = Place{x: 30, y: 10}
    left = Place{x: -90, y: 0}
    high = Place{x: 0, y: 120}

    assert nearest(Place{x: 0, y: 0}, [left, near, high]) == Some(near)
end

test "none to find"
    assert nearest(Place{x: 0, y: 0}, []) == None
end
```

### Only in range

`in_range` should keep the nearest crab only when it is closer to the
narwhal than `range`, as `target` does. It keeps the wrong ones. Fix it
until all three tests pass.

```nomi-run lesson
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

// The nearest crab, if there is one and it is closer to the narwhal than
// `range`.
fn in_range(nearest: Option<Place>, narwhal: Place, range: Float) -> Option<Place>
    case nearest
        Some(crab) -> if Place.distance(crab, narwhal) > range then Some(crab) else None
        None       -> None
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a crab close by"
    crab = Place{x: 30, y: 40}

    assert in_range(Some(crab), Place{x: 0, y: 0}, 110) == Some(crab)
end

test "a crab far away"
    assert in_range(Some(Place{x: 300, y: 0}), Place{x: 0, y: 0}, 110) == None
end

test "no crab at all"
    assert in_range(None, Place{x: 0, y: 0}, 110) == None
end
```

```nomi-hint
Which crab does the Some arm keep, the close one or the far one?
```

```nomi-hint
In the Some arm, change > to <.
```

```nomi-solution
struct Place
    x: Float
    y: Float

    fn distance(a: Place, b: Place) -> Float
        Float.hypot(a.x - b.x, a.y - b.y)
    end
end

// The nearest crab, if there is one and it is closer to the narwhal than
// `range`.
fn in_range(nearest: Option<Place>, narwhal: Place, range: Float) -> Option<Place>
    case nearest
        Some(crab) -> if Place.distance(crab, narwhal) < range then Some(crab) else None
        None       -> None
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a crab close by"
    crab = Place{x: 30, y: 40}

    assert in_range(Some(crab), Place{x: 0, y: 0}, 110) == Some(crab)
end

test "a crab far away"
    assert in_range(Some(Place{x: 300, y: 0}), Place{x: 0, y: 0}, 110) == None
end

test "no crab at all"
    assert in_range(None, Place{x: 0, y: 0}, 110) == None
end
```

## What you learned

- An `Option` is a value that may not be there. `Some` carries a value,
  and `None` carries nothing.
- The type in angle brackets, as in `Option<Enemy>`, says what `Some`
  carries.
- A function that may find nothing hands back an `Option`:
  `Iter.min_by`, `Iter.first` and `String.to_int` do.
- An `Option<Enemy>` is not an `Enemy`. A `case` with an arm for `Some`
  and one for `None` is the way to the value inside, so the program
  cannot forget the empty case.
- The pattern `Some(enemy)` names the value inside, for that arm.
- An arm can hand back an `Option` too, to pass the maybe on.

Next: [One shot, or none](/book/one-shot-or-none/), where the narwhal
fires a bubble at its target, and there is one bubble in flight, or none.
