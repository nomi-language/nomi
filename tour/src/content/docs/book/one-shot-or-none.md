---
title: "27. One shot, or none"
description: "Learn Programming with Nomi, chapter 27: keep an Option as a field of the game's state, change the value inside it with Option.map, and let the narwhal fire one bubble at a time."
---

The narwhal points its tusk at enemies, but it cannot hurt them yet. In
this chapter it fires bubbles at them, one at a time, and a beaten enemy
leaves sand dollars behind. The game holds one bubble in flight, or none:
an `Option` as a field of its state. You also meet `Option.map`, which
changes the value inside an `Option` when there is one.

Start with the game you finished in chapter 26, with two more tabs,
`drops.nomi` and `shots.nomi`, which hold only their first line for now.
Press **Play**, click the picture and swim. The tusk turns toward a crab
that comes inside the faint ring, and the crab walks on.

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

// FILE: drops.nomi
//# A sand dollar lying in the arena.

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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// The enemy the narwhal aims at: the nearest one, if it is in range.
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted =
            case aim
                Some(at) -> Some(Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x))
                None     -> None
            end

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    /// The narwhal at its place, in a faint ring as wide as its range.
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.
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
ok between keeps a number inside its limits
ok toward moves no farther than the pace, and stops on arrival
ok an eased drift goes a share of the way
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok a turn goes 5 degrees a tick and stops at the angle wanted
ok with nothing to aim at, the narwhal keeps facing where it was
ok the tail beats only while the narwhal moves
test result: ok. 21 passed, 0 failed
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
Opacity{amount: 0.050000000000000044}
Circle{radius: 110.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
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
Opacity{amount: 0.050000000000000044}
Circle{radius: 110.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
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

## Changing what is inside

### A case that hands the value on

Look at `aim`, at the end of `Game` in `main.nomi`:

```nomi
    fn aim(game: Game) -> Option<Place>
        case Narwhal.target(game.narwhal, game.enemies)
            Some(enemy) -> Some(enemy.place)
            None        -> None
        end
    end
```

With an enemy, it hands back the enemy's place, wrapped in `Some` again.
With none, it hands back `None`. The `Option` stays as it was, and only
what is inside changes. A case of this shape is common, so Nomi has a
function for it, `Option.map`. It takes an `Option` and a function. For
`Some(value)`, it calls the function with the value and wraps the answer
in `Some`. For `None`, it calls nothing and hands back `None`.

`Iter.map` calls a function for each item of a list. An `Option` holds
one value or none, so `Option.map` calls its function once or not at all.

Change `aim`, and the comment above it, to this:

```nomi
    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.nearest(game.narwhal, game.enemies) |> Option.map(.place)
    end
```

- `.place` is a short way to write `fn enemy -> enemy.place`: a function
  that hands back a value's `place` field. This dot is not an enum's: a
  dot and a field's name is a function.
- The tusk now follows the nearest enemy anywhere in the arena, so you
  can see which one comes next. Only the firing below waits for the ring.

`turned` in `narwhal.nomi` has the same kind of case: an angle when there
is a place to aim at, and none when there is not. Change `wanted`, at the
top of `turned`, to this:

```nomi
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)
```

The lambda is long, so it gets a line of its own and ends with `end`, as
the crab's legs did.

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

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.nearest(game.narwhal, game.enemies) |> Option.map(.place)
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

// FILE: drops.nomi
//# A sand dollar lying in the arena.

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

    /// What every enemy of this one's kind is like.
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// The enemy the narwhal aims at: the nearest one, if it is in range.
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    /// The narwhal with a heart taken off for each bite.
    fn bitten(narwhal: Narwhal, bites: Int) -> Narwhal
        {..narwhal, health: narwhal.health - bites}
    end

    /// Whether the narwhal has no hearts left.
    fn beaten?(narwhal: Narwhal) -> Bool
        narwhal.health <= 0
    end

    /// The narwhal at its place, in a faint ring as wide as its range.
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.
```

Press **Play**. The tusk turns toward the nearest enemy, wherever it is.

## One bubble, or none

### Aim first

A bubble should leave from the tip of the tusk, so the narwhal fires only
when its tusk points at its target. A crab from behind waits while the
tusk turns to it. Add these three functions to `Narwhal` in
`narwhal.nomi`, after `turned`:

```nomi
    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(narwhal.pose.facing, wanted) |> Angle.as_degrees() |> Float.abs()
    end

    /// Whether the tusk points at a place, to within 15 degrees.
    fn aimed_at?(narwhal: Narwhal, at: Place) -> Bool
        Narwhal.off(narwhal, at) <= 15
    end

    /// Where a bubble leaves for a place: the tip of the tusk, 33 from the
    /// narwhal's middle, or the place itself when it is nearer than that.
    fn muzzle(narwhal: Narwhal, at: Place) -> Place
        reach = Float.min(33, Place.distance(at, narwhal.place))

        Place{
            x: narwhal.place.x + Angle.cos(narwhal.pose.facing) * reach,
            y: narwhal.place.y + Angle.sin(narwhal.pose.facing) * reach,
        }
    end
```

- `Angle.difference` is the turn from one angle to another, the short way
  around, and `Angle.as_degrees` makes it a `Float`. `Float.abs` drops
  its sign, so a turn to the left counts the same as one to the right.
- `Angle.cos` and `Angle.sin` give how far across and how far up a step
  along the facing goes. `Float.min` is the smaller of two numbers, so a
  bubble for a nearer enemy does not start past it.

Now the narwhal waits for its tusk to turn, so it matters which enemy it
goes for. If it picks the nearest enemy every tick, it swings away each
time another one drifts a little nearer, and it finishes neither. So count each degree the
tusk would have to turn as half a unit farther away. Then the narwhal
finishes what it is aiming at, and an enemy much nearer still wins. A
quarter turn is 90 degrees, so an enemy there counts as 45 farther than it
is. Replace `nearest` with `chosen`:

```nomi
    /// The enemy the narwhal goes for: a near one, and one its tusk already
    /// points toward. Each degree the tusk would have to turn counts as half a
    /// unit farther away, so the narwhal finishes what it is aiming at unless
    /// another enemy is a good deal nearer.
    fn chosen(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy ->
            Place.distance(enemy.place, narwhal.place) + Narwhal.off(narwhal, enemy.place) * 0.5
        end)
    end
```

`target` and `aim` asked for the nearest enemy, so they ask for the chosen
one now. In `target`, just below, change `Narwhal.nearest` to
`Narwhal.chosen`. A target is still one inside the ring, by its true
distance. In `main.nomi`, change `aim` and its comment:

```nomi
    // Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.chosen(game.narwhal, game.enemies) |> Option.map(.place)
    end
```

### A shot

A shot is a bubble with a place, how far it moves each tick, and how many
ticks it has left. Open `shots.nomi` and add this under its first line:

```nomi
import
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
end

struct Shot
    place: Place
    dx:    Float
    dy:    Float
    life:  Int

    /// A bubble leaving the tusk for `enemy`, which gets there in 8 ticks.
    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        from = Narwhal.muzzle(narwhal, enemy.place)

        Shot{
            place: from,
            dx:    (enemy.place.x - from.x) / 8,
            dy:    (enemy.place.y - from.y) / 8,
            life:  12,
        }
    end

    /// The bubble a tick later, with a tick less to live.
    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    /// Whether the bubble's life is over.
    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    /// Whether the bubble is close enough to the enemy to hit it.
    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end
```

- `aimed` starts a shot at the tip of the tusk, headed for an enemy. Each
  tick it moves an eighth of the way from there to where the enemy was:
  `dx` across and `dy` up.
- `moved` is the shot one tick later, with one tick less to live.
- `spent?` answers `True` when no ticks are left. A shot lives 12 ticks,
  so one that misses flies on a little past the enemy and is gone.
- `hit?` answers `True` when the shot is close enough to the enemy.

### A field that may be empty

While a bubble flies, the game has one shot. When it is gone, the game
has none until the narwhal fires again. That is an `Option<Shot>`, and an
`Option` can be a field of a struct like any other type. In `main.nomi`,
add `shots.Shot` to the import, and a `shot` field to `Game`, after
`enemies`:

```nomi
    shot:        Option<Shot>
```

A run starts with no shot in flight. In `fresh`, add a line after
`enemies: [],`:

```nomi
        shot:        None,
```

The picture shows the bubble when there is one. In `draw_playing`, add
`bubble` above the list, and put `bubble,` in the list after the line
that draws the enemies:

```nomi
    bubble =
        case game.shot
            Some(shot) -> Shot.draw(shot)
            None       -> picture.empty
        end
```

`picture.empty` is a picture of nothing. Every arm of a `case` hands back
the same type, so the `None` arm needs a picture too, and this one draws
nothing.

### Firing

Firing is a new step of the tick. Add `fired` to `Game`, below `advanced`:

```nomi
    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target, if its tusk points at it.
    fn fired(game: Game, narwhal: Narwhal) -> Game
        case game.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..game, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, game.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..game, shot: aimed}
        end
    end
```

Start with the `None` arm. No bubble is in flight, so the narwhal may
fire, but only at a target, and `Narwhal.target` may find none.
`Option.filter` keeps a `Some` only when its function answers `True`, as
`Iter.filter` keeps items of a list, so the target stays only while the
tusk points at it. That leaves two `Option`s: the shot that is missing,
and the target that may be. `Option.map` turns the second into the first.
With a target, the lambda aims a shot at it, and `aimed` is `Some` of
that shot. With no target, the lambda is not called and `aimed` is
`None`. Either way, `aimed` is an `Option<Shot>`, the type the `shot`
field holds, so it goes in as it is.

The `Some` arm runs while a bubble flies. The `case` has taken the shot
out of its `Some`, so `shot` is a plain `Shot` here, and `Shot.moved`
moves it on. Then one of two things happens:

- A spent shot is gone. The field goes back to `None`, and on the next
  tick the `None` arm can fire again.
- A shot with ticks left goes back in as `Some(moved)`, since the field
  holds an `Option<Shot>`, not a `Shot`.

One bubble at a time is the rule, and the type keeps it: an `Option`
cannot hold two.

In `played`, the narwhal fires after the enemies advance. Add a line at
the end of the pipeline that makes `moved`:

```nomi
        |> Game.fired(narwhal)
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
    shots.Shot
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    shot:        Option<Shot>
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

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target, if its tusk points at it.
    fn fired(game: Game, narwhal: Narwhal) -> Game
        case game.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..game, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, game.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..game, shot: aimed}
        end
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

    // Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.chosen(game.narwhal, game.enemies) |> Option.map(.place)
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
        shot:        None,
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
        |> Game.fired(narwhal)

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
    bubble =
        case game.shot
            Some(shot) -> Shot.draw(shot)
            None       -> picture.empty
        end

    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
        bubble,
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

// FILE: drops.nomi
//# A sand dollar lying in the arena.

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

    /// What every enemy of this one's kind is like.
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// The enemy the narwhal goes for: a near one, and one its tusk already
    /// points toward. Each degree the tusk would have to turn counts as half a
    /// unit farther away, so the narwhal finishes what it is aiming at unless
    /// another enemy is a good deal nearer.
    fn chosen(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy ->
            Place.distance(enemy.place, narwhal.place) + Narwhal.off(narwhal, enemy.place) * 0.5
        end)
    end

    /// The enemy the narwhal aims at: the one it goes for, if it is in range.
    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.chosen(narwhal, enemies)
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(narwhal.pose.facing, wanted) |> Angle.as_degrees() |> Float.abs()
    end

    /// Whether the tusk points at a place, to within 15 degrees.
    fn aimed_at?(narwhal: Narwhal, at: Place) -> Bool
        Narwhal.off(narwhal, at) <= 15
    end

    /// Where a bubble leaves for a place: the tip of the tusk, 33 from the
    /// narwhal's middle, or the place itself when it is nearer than that.
    fn muzzle(narwhal: Narwhal, at: Place) -> Place
        reach = Float.min(33, Place.distance(at, narwhal.place))

        Place{
            x: narwhal.place.x + Angle.cos(narwhal.pose.facing) * reach,
            y: narwhal.place.y + Angle.sin(narwhal.pose.facing) * reach,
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

    /// The narwhal at its place, in a faint ring as wide as its range.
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.

import
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
end

struct Shot
    place: Place
    dx:    Float
    dy:    Float
    life:  Int

    /// A bubble leaving the tusk for `enemy`, which gets there in 8 ticks.
    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        from = Narwhal.muzzle(narwhal, enemy.place)

        Shot{
            place: from,
            dx:    (enemy.place.x - from.x) / 8,
            dy:    (enemy.place.y - from.y) / 8,
            life:  12,
        }
    end

    /// The bubble a tick later, with a tick less to live.
    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    /// Whether the bubble's life is over.
    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    /// Whether the bubble is close enough to the enemy to hit it.
    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end
```

Press **Play** and swim toward a crab. Inside the ring, once the tusk
points at it, a bubble leaves the tip and flies at it, through it and on,
and when it is spent the next one follows. They do no harm yet.

## Hits

A crab takes one bubble to beat, and a shark takes three. Little of the
code for that is about `Option`, so this step is ready-made. Press
**Reset to this step** above your program, and then **Are you sure?**.
Then read what changed:

- In `enemies.nomi`, `Traits` has a `health`, and a `worth` that the
  next section uses. An `Enemy` has its `health`, and `stung`, the ticks
  it flashes white after a hit. `Enemy.new` makes an enemy with its
  kind's health, `Enemy.hit` takes health away, and `beaten?` is `True`
  at 0.
- In `main.nomi`, `Game.struck` is a new step after `fired`, and the
  pipeline in `played` is named `clashed` now, since it does more than
  move things. `struck` hits each enemy by what `hits_on` says, and keeps
  the ones not beaten.
- `main.nomi` has four tests of the aim from the last section, and
  `narwhal.nomi` has four of the enemy the narwhal chooses and how far
  off its tusk is.

`hits_on` is where the shot's `Option` matters:

```nomi
    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(game: Game, enemy: Enemy) -> Int
        case game.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end
```

With no shot in flight, nothing is hit. When the shot reaches any enemy,
`landed?` is `True`, and `struck` sets the `shot` field back to `None`.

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
    shots.Shot
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal:     Narwhal
    sand_dollar: Place
    dollars:     Int
    enemies:     List<Enemy>
    shot:        Option<Shot>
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

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target, if its tusk points at it.
    fn fired(game: Game, narwhal: Narwhal) -> Game
        case game.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..game, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, game.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..game, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone.
    fn struck(game: Game) -> Game
        hit = [..Iter.map(game.enemies, fn enemy -> Enemy.hit(enemy, Game.hits_on(game, enemy)))]

        {
            ..game,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Game.landed?(game) then None else game.shot,
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(game: Game, enemy: Enemy) -> Int
        case game.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(game: Game) -> Bool
        Iter.any_match?(game.enemies, fn enemy -> Game.hits_on(game, enemy) > 0)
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

    // Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.chosen(game.narwhal, game.enemies) |> Option.map(.place)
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
        shot:        None,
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
// enemies advance, the narwhal fires, the shot lands, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))

    clashed =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)
        |> Game.fired(narwhal)
        |> Game.struck()

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(clashed, narwhal)))

    cleared =
        clashed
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
    bubble =
        case game.shot
            Some(shot) -> Shot.draw(shot)
            None       -> picture.empty
        end

    [
        screen.floor(),
        draw_sand_dollar(game.sand_dollar),
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
        bubble,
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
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
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: drops.nomi
//# A sand dollar lying in the arena.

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
    health: Int
    speed:  Float
    size:   Float
    worth:  Int
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5, color: .Gray}
        end
    end
end

struct Enemy
    place:  Place
    kind:   Kind
    health: Int
    stung:  Int

    fn new(place: Place, kind: Kind) -> Enemy
        Enemy{place:, kind:, health: Kind.traits(kind).health, stung: 0}
    end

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

        Enemy.new(edge, kind)
    end

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    /// The enemy with `hits` taken off its health. A hit makes it flash white.
    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    /// Whether the enemy has no health left.
    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color =
            if enemy.stung > 0 then
                picture.Color.White
            else
                Enemy.traits(enemy).color
            end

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

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// The enemy the narwhal goes for: a near one, and one its tusk already
    /// points toward. Each degree the tusk would have to turn counts as half a
    /// unit farther away, so the narwhal finishes what it is aiming at unless
    /// another enemy is a good deal nearer.
    fn chosen(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy ->
            Place.distance(enemy.place, narwhal.place) + Narwhal.off(narwhal, enemy.place) * 0.5
        end)
    end

    /// The enemy the narwhal aims at: the one it goes for, if it is in range.
    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.chosen(narwhal, enemies)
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(narwhal.pose.facing, wanted) |> Angle.as_degrees() |> Float.abs()
    end

    /// Whether the tusk points at a place, to within 15 degrees.
    fn aimed_at?(narwhal: Narwhal, at: Place) -> Bool
        Narwhal.off(narwhal, at) <= 15
    end

    /// Where a bubble leaves for a place: the tip of the tusk, 33 from the
    /// narwhal's middle, or the place itself when it is nearer than that.
    fn muzzle(narwhal: Narwhal, at: Place) -> Place
        reach = Float.min(33, Place.distance(at, narwhal.place))

        Place{
            x: narwhal.place.x + Angle.cos(narwhal.pose.facing) * reach,
            y: narwhal.place.y + Angle.sin(narwhal.pose.facing) * reach,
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

    /// The narwhal at its place, in a faint ring as wide as its range.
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

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new()

    assert Narwhal.off(narwhal, Place{x: 50, y: 0}) == 0
    assert Narwhal.off(narwhal, Place{x: -50, y: 0}) == 180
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.

import
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
end

struct Shot
    place: Place
    dx:    Float
    dy:    Float
    life:  Int

    /// A bubble leaving the tusk for `enemy`, which gets there in 8 ticks.
    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        from = Narwhal.muzzle(narwhal, enemy.place)

        Shot{
            place: from,
            dx:    (enemy.place.x - from.x) / 8,
            dy:    (enemy.place.y - from.y) / 8,
            life:  12,
        }
    end

    /// The bubble a tick later, with a tick less to live.
    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    /// Whether the bubble's life is over.
    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    /// Whether the bubble is close enough to the enemy to hit it.
    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end
```

Press **Play**. A crab is gone at its first bubble. A shark flashes white
at each hit and is gone at the third.

## Sand dollars that drop

A beaten enemy leaves a sand dollar where it was. The floor can hold many
of them, or none, so they are a list, like the enemies, and the one sand
dollar the game started with goes. This step is ready-made too: press
**Reset to this step**, and then **Are you sure?**. Then read:

- `drops.nomi`: a `Drop` is a place and a worth. `near?` asks whether
  the narwhal is close enough to pick it up, by the narwhal's new
  `pickup` field, which a second faint ring shows.
- `Enemy.dropped` makes the drop a beaten enemy leaves.
- `Game` has `drops: List<Drop>` in place of `sand_dollar`, and `struck`
  adds a drop for each beaten enemy:
  `[..game.drops, ..Iter.map(beaten, Enemy.dropped)]`.
- `in_reach` and `gathered` are the filter you know, twice: the drops in
  reach, and the drops left. `total` adds up what the drops in reach are
  worth.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    hud
    narwhal.Narwhal
    place.Place
    screen
    shots.Shot
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int
    runs:    List<hud.Run>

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

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target, if its tusk points at it.
    fn fired(game: Game, narwhal: Narwhal) -> Game
        case game.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..game, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, game.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..game, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(game: Game) -> Game
        hit = [..Iter.map(game.enemies, fn enemy -> Enemy.hit(enemy, Game.hits_on(game, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..game,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Game.landed?(game) then None else game.shot,
            drops:   [..game.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(game: Game, enemy: Enemy) -> Int
        case game.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(game: Game) -> Bool
        Iter.any_match?(game.enemies, fn enemy -> Game.hits_on(game, enemy) > 0)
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

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(game: Game, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(game.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(game: Game, narwhal: Narwhal) -> Game
        {..game, drops: [..Iter.filter(game.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.chosen(game.narwhal, game.enemies) |> Option.map(.place)
    end
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{narwhal: Narwhal.new(), dollars: 0, enemies: [], shot: None, drops: [], age: 0, runs:}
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
// enemies advance, the narwhal fires, the shot lands, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))

    clashed =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)
        |> Game.fired(narwhal)
        |> Game.struck()

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(clashed, narwhal)))
    dollars = game.dollars + total(Game.in_reach(clashed, narwhal))

    cleared =
        clashed
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    after = {..cleared, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars:, seconds: after.age / 60}]}
    else
        after
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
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
    bubble =
        case game.shot
            Some(shot) -> Shot.draw(shot)
            None       -> picture.empty
        end

    [
        screen.floor(),
        ..Iter.map(game.drops, Drop.draw),
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
        bubble,
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    game = {..fresh([]), drops: [near, far]}

    assert Game.in_reach(game, narwhal) == [near]
    assert Game.gathered(game, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: drops.nomi
//# A sand dollar lying in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Drop
    place: Place
    worth: Int

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1
    end

    fn draw(drop: Drop) -> Picture
        coin =
            if Drop.big?(drop) then
                picture.circle(6)
                |> picture.fill(.Rgb((255, 200, 60)))
                |> picture.outline(.Rgb((200, 140, 20)), 1)
            else
                picture.circle(4)
                |> picture.fill(.Rgb((240, 225, 190)))
            end

        Place.moved_to(coin, drop.place)
    end
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    drops.Drop
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    health: Int
    speed:  Float
    size:   Float
    worth:  Int
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5, color: .Gray}
        end
    end
end

struct Enemy
    place:  Place
    kind:   Kind
    health: Int
    stung:  Int

    fn new(place: Place, kind: Kind) -> Enemy
        Enemy{place:, kind:, health: Kind.traits(kind).health, stung: 0}
    end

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

        Enemy.new(edge, kind)
    end

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    /// The enemy with `hits` taken off its health. A hit makes it flash white.
    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    /// Whether the enemy has no health left.
    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

    /// The sand dollar the enemy leaves behind, worth what its kind is worth.
    fn dropped(enemy: Enemy) -> Drop
        Drop{place: enemy.place, worth: Enemy.traits(enemy).worth}
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color =
            if enemy.stung > 0 then
                picture.Color.White
            else
                Enemy.traits(enemy).color
            end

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

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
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
    pickup: Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  2.5,
            range:  110,
            pickup: 25,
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

    /// The enemy the narwhal goes for: a near one, and one its tusk already
    /// points toward. Each degree the tusk would have to turn counts as half a
    /// unit farther away, so the narwhal finishes what it is aiming at unless
    /// another enemy is a good deal nearer.
    fn chosen(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy ->
            Place.distance(enemy.place, narwhal.place) + Narwhal.off(narwhal, enemy.place) * 0.5
        end)
    end

    /// The enemy the narwhal aims at: the one it goes for, if it is in range.
    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.chosen(narwhal, enemies)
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(narwhal.pose.facing, wanted) |> Angle.as_degrees() |> Float.abs()
    end

    /// Whether the tusk points at a place, to within 15 degrees.
    fn aimed_at?(narwhal: Narwhal, at: Place) -> Bool
        Narwhal.off(narwhal, at) <= 15
    end

    /// Where a bubble leaves for a place: the tip of the tusk, 33 from the
    /// narwhal's middle, or the place itself when it is nearer than that.
    fn muzzle(narwhal: Narwhal, at: Place) -> Place
        reach = Float.min(33, Place.distance(at, narwhal.place))

        Place{
            x: narwhal.place.x + Angle.cos(narwhal.pose.facing) * reach,
            y: narwhal.place.y + Angle.sin(narwhal.pose.facing) * reach,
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

    /// The narwhal at its place, in faint rings for its range and its reach.
    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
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

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new()

    assert Narwhal.off(narwhal, Place{x: 50, y: 0}) == 0
    assert Narwhal.off(narwhal, Place{x: -50, y: 0}) == 180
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.

import
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
end

struct Shot
    place: Place
    dx:    Float
    dy:    Float
    life:  Int

    /// A bubble leaving the tusk for `enemy`, which gets there in 8 ticks.
    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        from = Narwhal.muzzle(narwhal, enemy.place)

        Shot{
            place: from,
            dx:    (enemy.place.x - from.x) / 8,
            dy:    (enemy.place.y - from.y) / 8,
            life:  12,
        }
    end

    /// The bubble a tick later, with a tick less to live.
    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    /// Whether the bubble's life is over.
    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    /// Whether the bubble is close enough to the enemy to hit it.
    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end
```

Press **Play**. Beat a crab and swim over the sand dollar it leaves. The
count goes up by 1. A shark's gold coin is worth 5.

## Change it

Make these changes, and play after each.

1. In `fired`, change `if Shot.spent?(moved) then None else Some(moved)`
   to `Some(moved)`. The first bubble that misses flies off the screen
   and on forever. The field is never `None` again, so the narwhal never
   fires again. Put it back.
2. In `Narwhal.new`, change `range: 110` to `range: 300`. The ring grows,
   and the narwhal fires at enemies across the arena. Put back 110.
3. In `Kind.traits`, give the shark `health: 10`. Put back 3.
4. In `Shot.aimed`, change both `/ 8` to `/ 4`. The bubbles fly twice as
   fast, and twice as far before they are spent. Put back 8.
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
    drops.Drop
    enemies.Enemy
    hud
    narwhal.Narwhal
    place.Place
    screen
    shots.Shot
end

// `age` counts the ticks of this run. `runs` are the runs finished since
// the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int
    runs:    List<hud.Run>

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

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target, if its tusk points at it.
    fn fired(game: Game, narwhal: Narwhal) -> Game
        case game.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..game, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, game.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..game, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(game: Game) -> Game
        hit = [..Iter.map(game.enemies, fn enemy -> Enemy.hit(enemy, Game.hits_on(game, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..game,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Game.landed?(game) then None else game.shot,
            drops:   [..game.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(game: Game, enemy: Enemy) -> Int
        case game.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(game: Game) -> Bool
        Iter.any_match?(game.enemies, fn enemy -> Game.hits_on(game, enemy) > 0)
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

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(game: Game, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(game.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(game: Game, narwhal: Narwhal) -> Game
        {..game, drops: [..Iter.filter(game.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(game: Game) -> Option<Place>
        Narwhal.chosen(game.narwhal, game.enemies) |> Option.map(.place)
    end
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    Game{narwhal: Narwhal.new(), dollars: 0, enemies: [], shot: None, drops: [], age: 0, runs:}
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
// enemies advance, the narwhal fires, the shot lands, enemies bite, and the
// narwhal gathers what is in reach.
fn played(game: Game, input: Input) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Game.aim(game))

    clashed =
        game
        |> Game.ticked()
        |> Game.joined()
        |> Game.advanced(narwhal)
        |> Game.fired(narwhal)
        |> Game.struck()

    bitten = Narwhal.bitten(narwhal, Iter.count(Game.biting(clashed, narwhal)))
    dollars = game.dollars + total(Game.in_reach(clashed, narwhal))

    cleared =
        clashed
        |> Game.bitten(narwhal)
        |> Game.gathered(narwhal)

    after = {..cleared, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, runs: [..game.runs, hud.Run{dollars:, seconds: after.age / 60}]}
    else
        after
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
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
    bubble =
        case game.shot
            Some(shot) -> Shot.draw(shot)
            None       -> picture.empty
        end

    [
        screen.floor(),
        ..Iter.map(game.drops, Drop.draw),
        ..Iter.map(game.enemies, fn enemy -> Enemy.draw(enemy, game.narwhal)),
        bubble,
        Narwhal.draw(game.narwhal),
        draw_top(game),
    ]
    |> picture.group()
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    game = {..fresh([]), enemies: [crab]}

    assert Game.fired(game, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    game = {..fresh([]), drops: [near, far]}

    assert Game.in_reach(game, narwhal) == [near]
    assert Game.gathered(game, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    game = {..fresh([]), enemies: [one, two]}
    moved = Game.advanced(game, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal), Enemy.stepped(two, narwhal)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    game = {..fresh([]), enemies: [near, far]}

    assert Game.bitten(game, narwhal).enemies == [far]
end

// FILE: drops.nomi
//# A sand dollar lying in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Drop
    place: Place
    worth: Int

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1
    end

    fn draw(drop: Drop) -> Picture
        coin =
            if Drop.big?(drop) then
                picture.circle(6)
                |> picture.fill(.Rgb((255, 200, 60)))
                |> picture.outline(.Rgb((200, 140, 20)), 1)
            else
                picture.circle(4)
                |> picture.fill(.Rgb((240, 225, 190)))
            end

        Place.moved_to(coin, drop.place)
    end
end

// FILE: enemies.nomi
//# The enemies: the kinds there are, what each kind is like, and one enemy
//# in the arena.

import
    std::picture.{self, Picture}
    drops.Drop
    narwhal.Narwhal
    place.Place
    screen
end

struct Traits
    health: Int
    speed:  Float
    size:   Float
    worth:  Int
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5, color: .Gray}
        end
    end
end

struct Enemy
    place:  Place
    kind:   Kind
    health: Int
    stung:  Int

    fn new(place: Place, kind: Kind) -> Enemy
        Enemy{place:, kind:, health: Kind.traits(kind).health, stung: 0}
    end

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

        Enemy.new(edge, kind)
    end

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its kind's speed.
    fn stepped(enemy: Enemy, narwhal: Narwhal) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    /// Whether the enemy is near enough to the narwhal to bite it.
    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    /// The enemy with `hits` taken off its health. A hit makes it flash white.
    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    /// Whether the enemy has no health left.
    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

    /// The sand dollar the enemy leaves behind, worth what its kind is worth.
    fn dropped(enemy: Enemy) -> Drop
        Drop{place: enemy.place, worth: Enemy.traits(enemy).worth}
    end

    fn draw(enemy: Enemy, narwhal: Narwhal) -> Picture
        color =
            if enemy.stung > 0 then
                picture.Color.White
            else
                Enemy.traits(enemy).color
            end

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

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Enemy.arriving(n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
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
    pickup: Float

    /// A narwhal in the middle of the arena, as a game starts.
    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  2.5,
            range:  110,
            pickup: 25,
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

    /// The enemy the narwhal goes for: a near one, and one its tusk already
    /// points toward. Each degree the tusk would have to turn counts as half a
    /// unit farther away, so the narwhal finishes what it is aiming at unless
    /// another enemy is a good deal nearer.
    fn chosen(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        Iter.min_by(enemies, fn enemy ->
            Place.distance(enemy.place, narwhal.place) + Narwhal.off(narwhal, enemy.place) * 0.5
        end)
    end

    /// The enemy the narwhal aims at: the one it goes for, if it is in range.
    fn target(narwhal: Narwhal, enemies: List<Enemy>) -> Option<Enemy>
        case Narwhal.chosen(narwhal, enemies)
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

    /// The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(narwhal.pose.facing, wanted) |> Angle.as_degrees() |> Float.abs()
    end

    /// Whether the tusk points at a place, to within 15 degrees.
    fn aimed_at?(narwhal: Narwhal, at: Place) -> Bool
        Narwhal.off(narwhal, at) <= 15
    end

    /// Where a bubble leaves for a place: the tip of the tusk, 33 from the
    /// narwhal's middle, or the place itself when it is nearer than that.
    fn muzzle(narwhal: Narwhal, at: Place) -> Place
        reach = Float.min(33, Place.distance(at, narwhal.place))

        Place{
            x: narwhal.place.x + Angle.cos(narwhal.pose.facing) * reach,
            y: narwhal.place.y + Angle.sin(narwhal.pose.facing) * reach,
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

    /// The narwhal at its place, in faint rings for its range and its reach.
    fn draw(narwhal: Narwhal) -> Picture
        ring =
            picture.circle(narwhal.range)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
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

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new()
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new()

    assert Narwhal.off(narwhal, Place{x: 50, y: 0}) == 0
    assert Narwhal.off(narwhal, Place{x: -50, y: 0}) == 180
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

    /// One tick of swimming at the drift now.
    fn swum(pose: Pose, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        {..pose, age: pose.age + 1, stroke: pose.stroke + beat}
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    fn turned(pose: Pose, wanted: Option<Angle>) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle"5deg")
                None        -> pose.facing
            end

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        {..pose, facing:, roll: pose.roll + (upright - pose.roll) * 25%}
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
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

// FILE: shots.nomi
//# A shot from the narwhal's tusk.

import
    std::picture.{self, Picture}
    enemies.Enemy
    narwhal.Narwhal
    place.Place
end

struct Shot
    place: Place
    dx:    Float
    dy:    Float
    life:  Int

    /// A bubble leaving the tusk for `enemy`, which gets there in 8 ticks.
    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        from = Narwhal.muzzle(narwhal, enemy.place)

        Shot{
            place: from,
            dx:    (enemy.place.x - from.x) / 8,
            dy:    (enemy.place.y - from.y) / 8,
            life:  12,
        }
    end

    /// The bubble a tick later, with a tick less to live.
    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    /// Whether the bubble's life is over.
    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    /// Whether the bubble is close enough to the enemy to hit it.
    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end
```

## Predict it

Decide what the four lines print, then press **Show me**.

```nomi-run predict
fn main()
    dbg Option.map(String.to_int("0"), fn n -> n + 5)
    dbg Option.map(String.to_int("O"), fn n -> n + 5)
    dbg Option.map(Iter.first([3, 1, 2]), fn n -> n * 10)
    dbg Option.map(Iter.first([3, 1, 2]), fn n -> n > 5)
end
```
<!-- expect
dbg line 2: Option.map(String.to_int("0"), fn n -> n + 5) = Some(5)
dbg line 3: Option.map(String.to_int("O"), fn n -> n + 5) = None
dbg line 4: Option.map(Iter.first([3, 1, 2]), fn n -> n * 10) = Some(30)
dbg line 5: Option.map(Iter.first([3, 1, 2]), fn n -> n > 5) = Some(False)
-->

`"0"` is a number, so the first line is `Some(5)`. A `Some` can hold 0,
and that is not `None`. `"O"` is the letter, not a digit, so the second
is `None`. The last is `Some(False)`: the lambda answers a `Bool`, so the
`Option` holds a `Bool`. `Option.map` can change the type inside, as `aim`
changed an enemy into a place.

## Your turn

### The first, doubled

`first_doubled` should hand back the first number of a list, doubled. A
list may be empty, so it hands back an `Option`. It forgets to double. Fix
it until both tests pass.

```nomi-run lesson
// The first number of the list, doubled, if the list has one.
fn first_doubled(numbers: List<Int>) -> Option<Int>
    Iter.first(numbers)
end

// The checks below run when you press Check. You don't need to change them.
test "the first number is doubled"
    assert first_doubled([4, 9, 2]) == Some(8)
end

test "an empty list has no first number"
    assert first_doubled([]) == None
end
```

```nomi-hint
Iter.first gives an Option<Int>. Option.map can change the number inside it.
```

```nomi-hint
Pipe Iter.first(numbers) into Option.map(fn n -> n * 2).
```

```nomi-solution
// The first number of the list, doubled, if the list has one.
fn first_doubled(numbers: List<Int>) -> Option<Int>
    Iter.first(numbers) |> Option.map(fn n -> n * 2)
end

// The checks below run when you press Check. You don't need to change them.
test "the first number is doubled"
    assert first_doubled([4, 9, 2]) == Some(8)
end

test "an empty list has no first number"
    assert first_doubled([]) == None
end
```

### A bubble that pops

`risen` moves a bubble up by 10, when there is a bubble. A bubble that
goes above 100 should pop, and then there is none. This one never pops.
Fix it until all three tests pass.

```nomi-run lesson
struct Bubble
    x: Float
    y: Float
end

// The bubble one tick later, 10 higher. A bubble that rises above 100 pops,
// and then there is none.
fn risen(bubble: Option<Bubble>) -> Option<Bubble>
    Option.map(bubble, fn b -> {..b, y: b.y + 10})
end

// The checks below run when you press Check. You don't need to change them.
test "a bubble rises"
    assert risen(Some(Bubble{x: 5, y: 0})) == Some(Bubble{x: 5, y: 10})
end

test "no bubble stays no bubble"
    assert risen(None) == None
end

test "a bubble that rises above 100 pops"
    assert risen(Some(Bubble{x: 5, y: 95})) == None
end
```

```nomi-hint
Option.map hands back a Some for every Some. To end with None, use a case on bubble.
```

```nomi-hint
In the Some(b) arm, make the risen bubble, then answer None if its y is over 100, else Some of it. The None arm answers None.
```

```nomi-solution
struct Bubble
    x: Float
    y: Float
end

// The bubble one tick later, 10 higher. A bubble that rises above 100 pops,
// and then there is none.
fn risen(bubble: Option<Bubble>) -> Option<Bubble>
    case bubble
        Some(b) ->
            up = {..b, y: b.y + 10}

            if up.y > 100 then None else Some(up)

        None ->
            None
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a bubble rises"
    assert risen(Some(Bubble{x: 5, y: 0})) == Some(Bubble{x: 5, y: 10})
end

test "no bubble stays no bubble"
    assert risen(None) == None
end

test "a bubble that rises above 100 pops"
    assert risen(Some(Bubble{x: 5, y: 95})) == None
end
```

### Fire when none is in flight

`fired` is the game's firing on its own. A shot in flight should stay,
and with none in flight the narwhal fires at its target, if it has one.
This one fires whenever there is a target. Fix it until all three tests
pass.

```nomi-run lesson
struct Place
    x: Float
    y: Float
end

struct Shot
    from: Place
    to:   Place
end

// The shot after the narwhal at `narwhal` has had its chance to fire. A shot
// in flight stays. With none in flight, the narwhal fires at its target, if
// it has one.
fn fired(shot: Option<Shot>, narwhal: Place, target: Option<Place>) -> Option<Shot>
    case target
        Some(place) -> Some(Shot{from: narwhal, to: place})
        None        -> shot
    end
end

// The checks below run when you press Check. You don't need to change them.
test "with none in flight, the narwhal fires at its target"
    home = Place{x: 0, y: 0}
    crab = Place{x: 60, y: 20}

    assert fired(None, home, Some(crab)) == Some(Shot{from: home, to: crab})
end

test "with no target, the narwhal does not fire"
    assert fired(None, Place{x: 0, y: 0}, None) == None
end

test "a shot in flight is kept"
    home = Place{x: 0, y: 0}
    old = Shot{from: home, to: Place{x: -50, y: 0}}

    assert fired(Some(old), home, Some(Place{x: 60, y: 20})) == Some(old)
    assert fired(Some(old), home, None) == Some(old)
end
```

```nomi-hint
Ask about the shot first, with a case on shot. Only the None arm should look at the target.
```

```nomi-hint
Some(flying) -> Some(flying), and None -> Option.map(target, fn place -> Shot{from: narwhal, to: place}).
```

```nomi-solution
struct Place
    x: Float
    y: Float
end

struct Shot
    from: Place
    to:   Place
end

// The shot after the narwhal at `narwhal` has had its chance to fire. A shot
// in flight stays. With none in flight, the narwhal fires at its target, if
// it has one.
fn fired(shot: Option<Shot>, narwhal: Place, target: Option<Place>) -> Option<Shot>
    case shot
        Some(flying) -> Some(flying)
        None         -> Option.map(target, fn place -> Shot{from: narwhal, to: place})
    end
end

// The checks below run when you press Check. You don't need to change them.
test "with none in flight, the narwhal fires at its target"
    home = Place{x: 0, y: 0}
    crab = Place{x: 60, y: 20}

    assert fired(None, home, Some(crab)) == Some(Shot{from: home, to: crab})
end

test "with no target, the narwhal does not fire"
    assert fired(None, Place{x: 0, y: 0}, None) == None
end

test "a shot in flight is kept"
    home = Place{x: 0, y: 0}
    old = Shot{from: home, to: Place{x: -50, y: 0}}

    assert fired(Some(old), home, Some(Place{x: 60, y: 20})) == Some(old)
    assert fired(Some(old), home, None) == Some(old)
end
```

## What you learned

The narwhal fires bubbles now. Enemies take hits, flash and are beaten,
and leave sand dollars worth 1 or 5.

- An `Option` can be a field of a struct. `shot: Option<Shot>` holds one
  shot, or none.
- `Option.map` calls a function with the value inside a `Some` and wraps
  the answer in `Some`. `None` stays `None`, and the function is not
  called.
- `Option.filter` keeps a `Some` only when its function answers `True`.
- It takes the place of a `case` whose arms are `Some(x) -> Some(...)`
  and `None -> None`.
- A `case` on the field decides what each tick does: move the shot when
  there is one, fire when there is none.
- To put a value in an `Option` field, wrap it, `Some(moved)`. To empty
  the field, set it to `None`.
- `.place` is a function that hands back a value's `place`.
- `picture.empty` is a picture of nothing.

Next: [Wave after wave](/book/wave-after-wave/), where enemies come in
waves with a rest between them, from an enum whose kinds carry values.
