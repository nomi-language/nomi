---
title: "29. It worked, or why not"
description: "Learn Programming with Nomi, chapter 29: open a shop between waves where buying hands back a Result, Ok with the purchase or Err with the reason it was refused, and pass a failure up with ?."
---

When a wave ends, the game rests for three seconds and the next wave
starts. In this chapter a shop opens there instead, and you spend your
sand dollars on things that make the narwhal stronger. Buying can fail,
and the shop says why. An `Option` says that a value may be missing. A
`Result` also says why.

Start with the game you finished in chapter 28, with two more tabs,
`controls.nomi` and `shop.nomi`. Each holds only its first line so far.
Press **Play**, click the picture and play through the first wave.
Between waves a card names the next wave for three seconds.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    fight.Fight
    hud
    narwhal.Narwhal
    screen
    waves.Wave
end

// Where the game is: in a wave's fight, resting before the next wave, or
// over. `Resting` counts down the ticks of the rest.
enum Phase
    Playing Fight
    Resting Int
    Over
end

// `runs` are the runs finished since the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    wave:    Wave
    phase:   Phase
    runs:    List<hud.Run>
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Playing(Fight.new(first)),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    case game.phase
        .Playing(fight) when Fight.done?(fight) -> {..game, phase: .Resting(180)}
        .Playing(fight) -> fought(game, fight, input)
        .Resting(0) -> next_wave(game)
        .Resting(left) -> {..game, phase: .Resting(left - 1)}
        .Over -> if Set.contains?(input.keys, .Enter) then fresh(game.runs) else game
    end
end

fn fought(game: Game, fight: Fight, input: Input) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(input)
        |> Narwhal.turned(Fight.aim(fight, game.narwhal))

    outcome = Fight.step(fight, narwhal)
    bitten = Narwhal.bitten(narwhal, outcome.bites)

    dollars = game.dollars + outcome.found
    after = {..game, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, dollars:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

fn next_wave(game: Game) -> Game
    coming = Wave.at(game.wave.number + 1)

    {..game, wave: coming, phase: .Playing(Fight.new(coming))}
end

// The picture of the game. Each phase has its own function below.
fn scene(game: Game) -> Picture
    case game.phase
        .Playing(fight) -> draw_playing(game, fight)
        .Resting(_)     -> draw_resting(game)
        .Over           -> draw_over(game)
    end
end

fn draw_playing(game: Game, fight: Fight) -> Picture
    [
        screen.floor(),
        Fight.draw(fight, game.narwhal),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.clock(Fight.time_left(fight)),
    ]
    |> picture.group()
end

// The rest between waves names the wave to come.
fn draw_resting(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        screen.card(230, 90),
        screen.words("Wave ${game.wave.number + 1}", .Large, .Rgb((255, 200, 60)), 0, 8),
        screen.words("Get ready", .Small, .White, 0, -22),
    ]
    |> picture.group()
end

fn draw_over(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.wave.number, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.wave.number, game.dollars)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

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

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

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

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
end

// FILE: fight.nomi
//# One wave's fight: the enemies, the shot and the sand dollars in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    shots.Shot
    waves.Wave
end

// What one tick of a fight gives back: the fight after it, how many times
// the narwhal was bitten and the sand dollars the narwhal picked up.
struct Outcome
    fight: Fight
    bites: Int
    found: Int
end

struct Fight
    wave:    Wave
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int

    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    // The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    // One tick. The stages run in this order: time passes, an enemy may
    // arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    // bite, and the narwhal gathers what is in reach.
    fn step(fight: Fight, narwhal: Narwhal) -> Outcome
        clashed =
            fight
            |> Fight.ticked()
            |> Fight.joined()
            |> Fight.advanced(narwhal)
            |> Fight.fired(narwhal)
            |> Fight.struck()

        Outcome{
            fight: clashed |> Fight.bitten(narwhal) |> Fight.gathered(narwhal),
            bites: Iter.count(Fight.biting(clashed, narwhal)),
            found: total(Fight.in_reach(clashed, narwhal)),
        }
    end

    fn ticked(fight: Fight) -> Fight
        {..fight, age: fight.age + 1}
    end

    fn joined(fight: Fight) -> Fight
        case Wave.arrival(fight.wave, fight.age)
            Some(enemy) -> {..fight, enemies: [..fight.enemies, enemy]}
            None        -> fight
        end
    end

    fn advanced(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.map(fight.enemies, fn enemy ->
                    Enemy.stepped(enemy, narwhal, fight.wave.boost)
                end)
            ],
        }
    end

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..fight, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Fight.landed?(fight) then None else fight.shot,
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        case fight.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(fight: Fight) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Fight.hits_on(fight, enemy) > 0)
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {..fight, drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.nearest(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        bubble =
            case fight.shot
                Some(shot) -> Shot.draw(shot)
                None       -> picture.empty
            end

        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            bubble,
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [near, far]}

    assert Fight.bitten(fight, narwhal).enemies == [far]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it had.
struct Run
    wave:    Int
    dollars: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw(health: Int, wave: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words("Wave ${wave}", .Medium, .White, 0, row),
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

// A bar under the wave's name. `left` is the share of the wave still to
// come, from 1 down to 0.
fn clock(left: Float) -> Picture
    track =
        picture.rectangle(70, 4)
        |> picture.fill(.White)
        |> picture.fade(80%)

    bar =
        picture.rectangle(70 * left, 4)
        |> picture.fill(.Rgb((120, 200, 255)))
        |> picture.move(-35 * (1 - left), 0)

    picture.group([track, bar])
    |> picture.move(0, row - 11)
end

// The best three runs, the farthest wave first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.dollars))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.dollars}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

fn game_over(wave: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You reached", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words("Wave ${wave}", .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs that got farthest"
    runs = [
        Run{wave: 2, dollars: 9},
        Run{wave: 7, dollars: 80},
        Run{wave: 4, dollars: 30},
        Run{wave: 4, dollars: 41},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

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
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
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

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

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

    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        Shot{
            place: narwhal.place,
            dx:    (enemy.place.x - narwhal.place.x) / 8,
            dy:    (enemy.place.y - narwhal.place.y) / 8,
            life:  12,
        }
    end

    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive and which kinds.

import
    enemies.{Enemy, Kind}
    place.Place
    screen
end

struct Wave
    number: Int
    length: Int
    gap:    Int
    boost:  Float
    sharks: Option<Int>

    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        gap = wave.gap

        if gap != 0 and Int.remainder(age, gap) == 0 then
            Some(Wave.newcomer(wave, age / gap))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind =
            case wave.sharks
                Some(every) when every != 0 and Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        edge =
            case Int.remainder(n, 4)
                0 -> Place{x: across, y: top}
                1 -> Place{x: side, y: up}
                2 -> Place{x: across, y: -top}
                _ -> Place{x: -side, y: up}
            end

        Enemy.new(edge, kind)
    end
end

test "enemies arrive sooner each wave, and never sooner than every 8 ticks"
    assert Wave.gap_at(1) == 60
    assert Wave.gap_at(2) == 54
    assert Wave.gap_at(40) == 8
end

test "the first wave has no sharks"
    assert Wave.sharks_at(1) is None
    assert Wave.sharks_at(2) is Some(6)
end

test "an enemy arrives when the gap says so"
    wave = Wave.at(1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)

    assert Wave.newcomer(wave, 6).kind is .Shark
    assert Wave.newcomer(wave, 7).kind is .Crab
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Wave.newcomer(Wave.at(1), n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end
```
<!-- expect
ok a crab touches the narwhal closer than 19, and not at 19
ok an enemy leaves a sand dollar where it was, worth what its kind is worth
ok a sand dollar in reach is gathered and one out of reach is not
ok every crab takes its step each tick
ok a crab that touches the narwhal bites and is gone
ok the board keeps the three runs that got farthest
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
ok enemies arrive sooner each wave, and never sooner than every 8 ticks
ok the first wave has no sharks
ok an enemy arrives when the gap says so
ok every sixth newcomer of wave 2 is a shark
ok every arriving enemy starts outside the arena
test result: ok. 24 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Opacity{amount: 0.050000000000000044}
Circle{radius: 110.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Opacity{amount: 0.050000000000000044}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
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
Text{words: "Wave 1", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Save
Opacity{amount: 0.19999999999999996}
Rectangle{width: 70.0, height: 4.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -0.0, y: 0.0}
Rectangle{width: 70.0, height: 4.0, fill: Some(Paint{red: 120, green: 200, blue: 255}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: 0.0}
Save
Opacity{amount: 0.050000000000000044}
Circle{radius: 110.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Opacity{amount: 0.050000000000000044}
Circle{radius: 25.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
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
Text{words: "Wave 1", fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Save
Move{x: 0.0, y: 125.0}
Save
Opacity{amount: 0.19999999999999996}
Rectangle{width: 70.0, height: 4.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
Restore
Save
Move{x: -1.1666666666666665, y: 0.0}
Rectangle{width: 67.66666666666667, height: 4.0, fill: Some(Paint{red: 120, green: 200, blue: 255}), outline: None}
Restore
Restore
reads input
-->

## One place for the keys

The shop is worked with keys: 1, 2 and 3 buy a card, and Enter starts
the next wave. Keys are read in two files now, `narwhal.nomi` for the
arrows and `main.nomi` for Enter. Before adding more, gather them in one
place.

`Controls` is what the player asks for on one tick: how far to swim
across and up, which card to buy, if any, and whether Enter is down. Add
this to `controls.nomi`, under its first line. `axis` and `down?` are the
two functions at the end of `narwhal.nomi`, so cut them from there.

```nomi
import std::canvas.{Input, Key}

// What the player is asking for this tick. `read` is the only function in
// the game that names a key.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool

    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: down?(input, [.Enter]),
        }
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn slot(input: Input) -> Option<Int>
    if down?(input, [.Digit1]) then
        Some(0)
    else if down?(input, [.Digit2]) then
        Some(1)
    else if down?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
end
```

`slot` hands back the place of the card a number key asks for, counted
from 0 as `Iter.with_index` counts, or `None` when no number key is
down.

In `narwhal.nomi`, the import of `std::canvas` goes, and
`controls.Controls` comes in after `std::picture`. `steered` takes the
controls and reads its two numbers from them:

```nomi
    fn steered(narwhal: Narwhal, controls: Controls) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        wanted = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}
        drift = Drift.eased(narwhal.drift, wanted, 15%)
```

In the two tests that swim right, change the line that makes `right` to
this:

```nomi
    right = Controls{across: 1, up: 0, buy: None, confirm: False}
```

In `main.nomi`, import `controls.Controls` above `fight.Fight`. `step`
reads the controls once, at the top, and hands them on:

```nomi
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Playing(fight) when Fight.done?(fight) -> {..game, phase: .Resting(180)}
        .Playing(fight) -> fought(game, fight, controls)
        .Resting(0) -> next_wave(game)
        .Resting(left) -> {..game, phase: .Resting(left - 1)}
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end
```

`fought` takes `controls: Controls` in place of `input: Input`, and
hands them to `Narwhal.steered`. To play with other keys now, you change
`Controls.read` and nothing else.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    screen
    waves.Wave
end

// Where the game is: in a wave's fight, resting before the next wave, or
// over. `Resting` counts down the ticks of the rest.
enum Phase
    Playing Fight
    Resting Int
    Over
end

// `runs` are the runs finished since the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    wave:    Wave
    phase:   Phase
    runs:    List<hud.Run>
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Playing(Fight.new(first)),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Playing(fight) when Fight.done?(fight) -> {..game, phase: .Resting(180)}
        .Playing(fight) -> fought(game, fight, controls)
        .Resting(0) -> next_wave(game)
        .Resting(left) -> {..game, phase: .Resting(left - 1)}
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

fn fought(game: Game, fight: Fight, controls: Controls) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(controls)
        |> Narwhal.turned(Fight.aim(fight, game.narwhal))

    outcome = Fight.step(fight, narwhal)
    bitten = Narwhal.bitten(narwhal, outcome.bites)

    dollars = game.dollars + outcome.found
    after = {..game, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, dollars:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

fn next_wave(game: Game) -> Game
    coming = Wave.at(game.wave.number + 1)

    {..game, wave: coming, phase: .Playing(Fight.new(coming))}
end

// The picture of the game. Each phase has its own function below.
fn scene(game: Game) -> Picture
    case game.phase
        .Playing(fight) -> draw_playing(game, fight)
        .Resting(_)     -> draw_resting(game)
        .Over           -> draw_over(game)
    end
end

fn draw_playing(game: Game, fight: Fight) -> Picture
    [
        screen.floor(),
        Fight.draw(fight, game.narwhal),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.clock(Fight.time_left(fight)),
    ]
    |> picture.group()
end

// The rest between waves names the wave to come.
fn draw_resting(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        screen.card(230, 90),
        screen.words("Wave ${game.wave.number + 1}", .Large, .Rgb((255, 200, 60)), 0, 8),
        screen.words("Get ready", .Small, .White, 0, -22),
    ]
    |> picture.group()
end

fn draw_over(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.wave.number, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.wave.number, game.dollars)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{Input, Key}

// What the player is asking for this tick. `read` is the only function in
// the game that names a key.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool

    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: down?(input, [.Enter]),
        }
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn slot(input: Input) -> Option<Int>
    if down?(input, [.Digit1]) then
        Some(0)
    else if down?(input, [.Digit2]) then
        Some(1)
    else if down?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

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

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
end

// FILE: fight.nomi
//# One wave's fight: the enemies, the shot and the sand dollars in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    shots.Shot
    waves.Wave
end

// What one tick of a fight gives back: the fight after it, how many times
// the narwhal was bitten and the sand dollars the narwhal picked up.
struct Outcome
    fight: Fight
    bites: Int
    found: Int
end

struct Fight
    wave:    Wave
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int

    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    // The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    // One tick. The stages run in this order: time passes, an enemy may
    // arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    // bite, and the narwhal gathers what is in reach.
    fn step(fight: Fight, narwhal: Narwhal) -> Outcome
        clashed =
            fight
            |> Fight.ticked()
            |> Fight.joined()
            |> Fight.advanced(narwhal)
            |> Fight.fired(narwhal)
            |> Fight.struck()

        Outcome{
            fight: clashed |> Fight.bitten(narwhal) |> Fight.gathered(narwhal),
            bites: Iter.count(Fight.biting(clashed, narwhal)),
            found: total(Fight.in_reach(clashed, narwhal)),
        }
    end

    fn ticked(fight: Fight) -> Fight
        {..fight, age: fight.age + 1}
    end

    fn joined(fight: Fight) -> Fight
        case Wave.arrival(fight.wave, fight.age)
            Some(enemy) -> {..fight, enemies: [..fight.enemies, enemy]}
            None        -> fight
        end
    end

    fn advanced(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.map(fight.enemies, fn enemy ->
                    Enemy.stepped(enemy, narwhal, fight.wave.boost)
                end)
            ],
        }
    end

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..fight, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Fight.landed?(fight) then None else fight.shot,
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        case fight.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(fight: Fight) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Fight.hits_on(fight, enemy) > 0)
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {..fight, drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.nearest(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        bubble =
            case fight.shot
                Some(shot) -> Shot.draw(shot)
                None       -> picture.empty
            end

        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            bubble,
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [near, far]}

    assert Fight.bitten(fight, narwhal).enemies == [far]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it had.
struct Run
    wave:    Int
    dollars: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw(health: Int, wave: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words("Wave ${wave}", .Medium, .White, 0, row),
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

// A bar under the wave's name. `left` is the share of the wave still to
// come, from 1 down to 0.
fn clock(left: Float) -> Picture
    track =
        picture.rectangle(70, 4)
        |> picture.fill(.White)
        |> picture.fade(80%)

    bar =
        picture.rectangle(70 * left, 4)
        |> picture.fill(.Rgb((120, 200, 255)))
        |> picture.move(-35 * (1 - left), 0)

    picture.group([track, bar])
    |> picture.move(0, row - 11)
end

// The best three runs, the farthest wave first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.dollars))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.dollars}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

fn game_over(wave: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You reached", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words("Wave ${wave}", .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs that got farthest"
    runs = [
        Run{wave: 2, dollars: 9},
        Run{wave: 7, dollars: 80},
        Run{wave: 4, dollars: 30},
        Run{wave: 4, dollars: 41},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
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
    std::picture.{self, Picture}
    controls.Controls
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

    fn steered(narwhal: Narwhal, controls: Controls) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        wanted = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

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

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
    end
end

test "the narwhal glides: it speeds up over several ticks"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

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
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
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

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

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

    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        Shot{
            place: narwhal.place,
            dx:    (enemy.place.x - narwhal.place.x) / 8,
            dy:    (enemy.place.y - narwhal.place.y) / 8,
            life:  12,
        }
    end

    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive and which kinds.

import
    enemies.{Enemy, Kind}
    place.Place
    screen
end

struct Wave
    number: Int
    length: Int
    gap:    Int
    boost:  Float
    sharks: Option<Int>

    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        gap = wave.gap

        if gap != 0 and Int.remainder(age, gap) == 0 then
            Some(Wave.newcomer(wave, age / gap))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind =
            case wave.sharks
                Some(every) when every != 0 and Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        edge =
            case Int.remainder(n, 4)
                0 -> Place{x: across, y: top}
                1 -> Place{x: side, y: up}
                2 -> Place{x: across, y: -top}
                _ -> Place{x: -side, y: up}
            end

        Enemy.new(edge, kind)
    end
end

test "enemies arrive sooner each wave, and never sooner than every 8 ticks"
    assert Wave.gap_at(1) == 60
    assert Wave.gap_at(2) == 54
    assert Wave.gap_at(40) == 8
end

test "the first wave has no sharks"
    assert Wave.sharks_at(1) is None
    assert Wave.sharks_at(2) is Some(6)
end

test "an enemy arrives when the gap says so"
    wave = Wave.at(1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)

    assert Wave.newcomer(wave, 6).kind is .Shark
    assert Wave.newcomer(wave, 7).kind is .Crab
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Wave.newcomer(Wave.at(1), n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end
```

Press **Play**. The game plays as before.

## A shop between waves

### What the shop sells

The shop sells three things. In `shop.nomi`, under its first line, add
the imports and the items:

```nomi
import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
end

// The things the shop sells and what each one does to the narwhal.
enum Item
    Flippers
    Spyglass
    Shell

    fn name(item: Item) -> String
        case item
            .Flippers -> "Flippers"
            .Spyglass -> "Spyglass"
            .Shell    -> "Shell"
        end
    end

    fn price(item: Item) -> Int
        case item
            .Flippers -> 8
            .Spyglass -> 10
            .Shell    -> 6
        end
    end

    fn applied(item: Item, narwhal: Narwhal) -> Narwhal
        case item
            .Flippers -> {..narwhal, speed: narwhal.speed * 1.2}
            .Spyglass -> {..narwhal, range: narwhal.range * 1.2}
            .Shell    -> {..narwhal, health: narwhal.health + 2}
        end
    end
end
```

`Item.applied` is what an item does. Flippers make the narwhal swim a
fifth faster, the Spyglass makes its tusk aim a fifth farther, and a
Shell gives it two more hearts.

A thing in a shop is only worth buying if you start without enough of
it. Until now the narwhal swam at 2.5, which outruns everything, so
nobody would pay to swim faster. In `Narwhal.new`, in `narwhal.nomi`,
change `speed: 2.5` to `speed: 1.5`. A crab swims at 1.2, so the narwhal
now only stays a little ahead of one, and the Flippers earn their price.

An item on sale is an **offer**, and an offer can be sold. The shop is
its offers. Add these below `Item`:

```nomi
struct Offer
    item: Item
    sold: Bool

    fn price(offer: Offer) -> Int
        Item.price(offer.item)
    end
end

struct Shop
    offers: List<Offer>

    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:}
    end
end
```

`shelf` names its type so that Nomi knows which enum `.Flippers` is from.

### The shop's phase

In `main.nomi`, import `shop.Shop` above `waves.Wave`. The shop takes
the place of the rest in `Phase`, and it carries the shop, as `Playing`
carries the fight:

```nomi
// Where the game is: in a wave's fight, in the shop between waves, or over.
enum Phase
    Playing Fight
    Shopping Shop
    Over
end
```

In `step`, the two `.Resting` arms go. The first arm opens the shop, and
Enter leaves it:

```nomi
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(_) -> if controls.confirm then next_wave(game) else game
```

Add `shop_opened` above `next_wave`:

```nomi
// The wave is over.
fn shop_opened(game: Game) -> Game
    {..game, phase: .Shopping(Shop.open())}
end
```

In `scene`, the arm `.Shopping(shop) -> draw_shopping(game, shop)`
takes the place of the `.Resting` arm, and `draw_shopping` takes the
place of `draw_resting`.

The drawing is long and has nothing new. `Offer.draw` draws one card:
a frame, a white circle with the key that buys it, the item's name and
its price. A sold card says "Sold" in place of the key and price, and
is faded. `Shop.draw` puts the three cards in a row on a bigger card,
with the purse under them and a line saying which keys to press. The
drawing and a test of the items are in the program at this step: press
**Reset to this step** above your program, and then **Are you sure?**.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: in a wave's fight, in the shop between waves, or over.
enum Phase
    Playing Fight
    Shopping Shop
    Over
end

// `runs` are the runs finished since the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    wave:    Wave
    phase:   Phase
    runs:    List<hud.Run>
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Playing(Fight.new(first)),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(_) -> if controls.confirm then next_wave(game) else game
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

fn fought(game: Game, fight: Fight, controls: Controls) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(controls)
        |> Narwhal.turned(Fight.aim(fight, game.narwhal))

    outcome = Fight.step(fight, narwhal)
    bitten = Narwhal.bitten(narwhal, outcome.bites)

    dollars = game.dollars + outcome.found
    after = {..game, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, dollars:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over.
fn shop_opened(game: Game) -> Game
    {..game, phase: .Shopping(Shop.open())}
end

fn next_wave(game: Game) -> Game
    coming = Wave.at(game.wave.number + 1)

    {..game, wave: coming, phase: .Playing(Fight.new(coming))}
end

// The picture of the game. Each phase has its own function below.
fn scene(game: Game) -> Picture
    case game.phase
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

fn draw_playing(game: Game, fight: Fight) -> Picture
    [
        screen.floor(),
        Fight.draw(fight, game.narwhal),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.clock(Fight.time_left(fight)),
    ]
    |> picture.group()
end

fn draw_shopping(game: Game, shop: Shop) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        Shop.draw(shop, game.dollars, game.wave.number + 1),
    ]
    |> picture.group()
end

fn draw_over(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.wave.number, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.wave.number, game.dollars)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{Input, Key}

// What the player is asking for this tick. `read` is the only function in
// the game that names a key.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool

    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: down?(input, [.Enter]),
        }
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn slot(input: Input) -> Option<Int>
    if down?(input, [.Digit1]) then
        Some(0)
    else if down?(input, [.Digit2]) then
        Some(1)
    else if down?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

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

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
end

// FILE: fight.nomi
//# One wave's fight: the enemies, the shot and the sand dollars in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    shots.Shot
    waves.Wave
end

// What one tick of a fight gives back: the fight after it, how many times
// the narwhal was bitten and the sand dollars the narwhal picked up.
struct Outcome
    fight: Fight
    bites: Int
    found: Int
end

struct Fight
    wave:    Wave
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int

    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    // The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    // One tick. The stages run in this order: time passes, an enemy may
    // arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    // bite, and the narwhal gathers what is in reach.
    fn step(fight: Fight, narwhal: Narwhal) -> Outcome
        clashed =
            fight
            |> Fight.ticked()
            |> Fight.joined()
            |> Fight.advanced(narwhal)
            |> Fight.fired(narwhal)
            |> Fight.struck()

        Outcome{
            fight: clashed |> Fight.bitten(narwhal) |> Fight.gathered(narwhal),
            bites: Iter.count(Fight.biting(clashed, narwhal)),
            found: total(Fight.in_reach(clashed, narwhal)),
        }
    end

    fn ticked(fight: Fight) -> Fight
        {..fight, age: fight.age + 1}
    end

    fn joined(fight: Fight) -> Fight
        case Wave.arrival(fight.wave, fight.age)
            Some(enemy) -> {..fight, enemies: [..fight.enemies, enemy]}
            None        -> fight
        end
    end

    fn advanced(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.map(fight.enemies, fn enemy ->
                    Enemy.stepped(enemy, narwhal, fight.wave.boost)
                end)
            ],
        }
    end

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..fight, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Fight.landed?(fight) then None else fight.shot,
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        case fight.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(fight: Fight) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Fight.hits_on(fight, enemy) > 0)
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {..fight, drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.nearest(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        bubble =
            case fight.shot
                Some(shot) -> Shot.draw(shot)
                None       -> picture.empty
            end

        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            bubble,
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [near, far]}

    assert Fight.bitten(fight, narwhal).enemies == [far]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it had.
struct Run
    wave:    Int
    dollars: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw(health: Int, wave: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words("Wave ${wave}", .Medium, .White, 0, row),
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

// A bar under the wave's name. `left` is the share of the wave still to
// come, from 1 down to 0.
fn clock(left: Float) -> Picture
    track =
        picture.rectangle(70, 4)
        |> picture.fill(.White)
        |> picture.fade(80%)

    bar =
        picture.rectangle(70 * left, 4)
        |> picture.fill(.Rgb((120, 200, 255)))
        |> picture.move(-35 * (1 - left), 0)

    picture.group([track, bar])
    |> picture.move(0, row - 11)
end

// The best three runs, the farthest wave first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.dollars))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.dollars}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

fn game_over(wave: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You reached", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words("Wave ${wave}", .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs that got farthest"
    runs = [
        Run{wave: 2, dollars: 9},
        Run{wave: 7, dollars: 80},
        Run{wave: 4, dollars: 30},
        Run{wave: 4, dollars: 41},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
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
    std::picture.{self, Picture}
    controls.Controls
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

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  1.5,
            range:  110,
            pickup: 25,
        }
    end

    fn steered(narwhal: Narwhal, controls: Controls) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        wanted = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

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

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
    end
end

test "the narwhal glides: it speeds up over several ticks"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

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
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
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

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
end

// The things the shop sells and what each one does to the narwhal.
enum Item
    Flippers
    Spyglass
    Shell

    fn name(item: Item) -> String
        case item
            .Flippers -> "Flippers"
            .Spyglass -> "Spyglass"
            .Shell    -> "Shell"
        end
    end

    fn price(item: Item) -> Int
        case item
            .Flippers -> 8
            .Spyglass -> 10
            .Shell    -> 6
        end
    end

    fn applied(item: Item, narwhal: Narwhal) -> Narwhal
        case item
            .Flippers -> {..narwhal, speed: narwhal.speed * 1.2}
            .Spyglass -> {..narwhal, range: narwhal.range * 1.2}
            .Shell    -> {..narwhal, health: narwhal.health + 2}
        end
    end
end

struct Offer
    item: Item
    sold: Bool

    fn price(offer: Offer) -> Int
        Item.price(offer.item)
    end

    fn draw(offer: Offer, slot: Int) -> Picture
        name = screen.words(Item.name(offer.item), .Medium, .White, 0, 14)

        if offer.sold then
            [frame(), name, screen.words("Sold", .Small, .White, 0, -8)]
            |> picture.group()
            |> picture.fade(60%)
        else
            [
                frame(),
                key(slot),
                name,
                screen.words("${Offer.price(offer)}", .Medium, .White, 0, -28),
            ]
            |> picture.group()
        end
    end
end

struct Shop
    offers: List<Offer>

    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:}
    end

    fn draw(shop: Shop, dollars: Int, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot)
                |> picture.move(Int.to_float(slot - 1) * 110, 8)
            end)
            |> Iter.to_list()
            |> picture.group()

        [
            screen.card(350, 236),

            picture.text("Shop")
            |> picture.scale(65%)
            |> picture.fill(.White)
            |> picture.move(0, 96),

            cards,
            screen.purse(dollars, 0, -70),
            screen.words(
                "Press 1, 2 or 3 to buy.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// A card in the shop.
fn frame() -> Picture
    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
end

// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

test "the shop offers three things"
    shop = Shop.open()
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [8, 10, 6]
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new()

    assert Item.applied(.Shell, narwhal).health == narwhal.health + 2
    assert Item.applied(.Flippers, narwhal).speed == narwhal.speed * 1.2
    assert Item.applied(.Spyglass, narwhal).range == narwhal.range * 1.2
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

    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        Shot{
            place: narwhal.place,
            dx:    (enemy.place.x - narwhal.place.x) / 8,
            dy:    (enemy.place.y - narwhal.place.y) / 8,
            life:  12,
        }
    end

    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive and which kinds.

import
    enemies.{Enemy, Kind}
    place.Place
    screen
end

struct Wave
    number: Int
    length: Int
    gap:    Int
    boost:  Float
    sharks: Option<Int>

    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        gap = wave.gap

        if gap != 0 and Int.remainder(age, gap) == 0 then
            Some(Wave.newcomer(wave, age / gap))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind =
            case wave.sharks
                Some(every) when every != 0 and Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        edge =
            case Int.remainder(n, 4)
                0 -> Place{x: across, y: top}
                1 -> Place{x: side, y: up}
                2 -> Place{x: across, y: -top}
                _ -> Place{x: -side, y: up}
            end

        Enemy.new(edge, kind)
    end
end

test "enemies arrive sooner each wave, and never sooner than every 8 ticks"
    assert Wave.gap_at(1) == 60
    assert Wave.gap_at(2) == 54
    assert Wave.gap_at(40) == 8
end

test "the first wave has no sharks"
    assert Wave.sharks_at(1) is None
    assert Wave.sharks_at(2) is Some(6)
end

test "an enemy arrives when the gap says so"
    wave = Wave.at(1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)

    assert Wave.newcomer(wave, 6).kind is .Shark
    assert Wave.newcomer(wave, 7).kind is .Crab
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Wave.newcomer(Wave.at(1), n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end
```

Press **Play** and finish the first wave. The shop opens. Press Enter,
and the next wave starts.

## Buying, or why not

### Three reasons

Press 1, 2 or 3, and the shop should sell you that card. It can say no
for three reasons: there is no card in that place, the card is sold
already, or you do not have enough sand dollars. The reasons are an
enum. Add it to
`shop.nomi`, above `struct Shop`:

```nomi
enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Int
end
```

`NotEnough` carries a number, how many more sand dollars you need, as
`Playing` carries a fight.

A purchase changes three things: the shop, where the card is now sold,
the narwhal, and the sand dollars you have left. Add this below
`Refusal`:

```nomi
struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Int
end
```

The shop says what happened in a line of its own, its **notice**. Give
`Shop` a second field, `notice: String`, under `offers`, and change the
last line of `open` to `Shop{offers:, notice: ""}`, so a shop opens with
nothing to say. In `Shop.draw`, add this line below `screen.purse`, in
red:

```nomi
            screen.words(shop.notice, .Small, .Rgb((255, 140, 130)), 0, -86),
```

### A Result

`buy` hands back one of two things: a `Purchase`, or the reason there is
none. That is a `Result<Purchase, Refusal>`. A `Result` is one of two
kinds, like an `Option`:

- `Ok(purchase)`: it worked, and here is the purchase.
- `Err(why)`: it did not, and `why` is a `Refusal` that says why.

The first type in the angle brackets is what you get when it works. The
second is the reason when it does not.

Here is `buy` written with what you know. Read it, but do not type it.

```nomi
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Int) -> Result<Purchase, Refusal>
        case Iter.get(shop.offers, slot)
            None ->
                Err(.NoSuchOffer)

            Some(offer) ->
                price = Offer.price(offer)

                if offer.sold then
                    Err(.AlreadySold)
                else if dollars < price then
                    Err(.NotEnough(price - dollars))
                else
                    marked =
                        shop.offers
                        |> Iter.with_index()
                        |> Iter.map(fn (n, each) ->
                            if n == slot then {..each, sold: True} else each
                        end)
                        |> Iter.to_list()

                    Ok(Purchase{
                        shop:    Shop{offers: marked, notice: "Bought the ${Item.name(offer.item)}"},
                        narwhal: Item.applied(offer.item, narwhal),
                        dollars: dollars - price,
                    })
                end
        end
    end
```

- `Iter.get(shop.offers, slot)` hands back the offer at that place as
  an `Option`, since there may be none.
- With no offer, `buy` refuses with `NoSuchOffer`. With one, it checks
  the other two reasons in turn, and makes the purchase, `Ok(...)`, only
  when neither holds. `marked` is the offers with the bought one sold.

It works, but the part that matters most sits two levels in, under the
`Some` arm. A function that looked up two things would go a level
deeper again.

### Passing a failure up with `try`

`Option.to_result` turns an `Option` into a `Result`: `Some(offer)`
becomes `Ok(offer)`, and `None` becomes `Err` with the reason you give
it. `buy` wants to say: if this failed, stop here and hand the failure
to whoever called us. The word `try` in front of the step says that:

- On `Ok`, it hands over the value inside, and the function goes on.
- On `Err`, the function stops there and hands that `Err` back to its
  caller. The failure is passed up.

`try` works only in a function that hands back a `Result`, since the
`Err` becomes its answer. Put this `buy` in `Shop`, below `open`:

```nomi
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Int) -> Result<Purchase, Refusal>
        offer = Iter.get(shop.offers, slot) |> try Option.to_result(Refusal.NoSuchOffer)
        price = Offer.price(offer)

        if offer.sold then
            Err(.AlreadySold)
        else if dollars < price then
            Err(.NotEnough(price - dollars))
        else
            marked =
                shop.offers
                |> Iter.with_index()
                |> Iter.map(fn (n, each) -> if n == slot then {..each, sold: True} else each)
                |> Iter.to_list()

            Ok(Purchase{
                shop:    Shop{offers: marked, notice: "Bought the ${Item.name(offer.item)}"},
                narwhal: Item.applied(offer.item, narwhal),
                dollars: dollars - price,
            })
        end
    end
```

The first line says: get the offer, or stop here with `NoSuchOffer`.
After it, `offer` is an `Offer`, not an `Option`, and the rest of `buy`
is no deeper than the function. `Refusal.NoSuchOffer` needs its whole
name, because `Option.to_result` takes a reason of any type, so nothing
tells Nomi which enum the dot would mean.

### What the game does with the answer

A refusal should show on the screen. Add `refused` to `Shop`, below
`buy`. When you are short, the notice says by how many:

```nomi
    fn refused(shop: Shop, why: Refusal) -> Shop
        case why
            .NotEnough(more) -> {..shop, notice: "You need ${more} more"}
            _                -> shop
        end
    end
```

The other reasons leave the shop as it was. A key stays down for
several ticks, so the first tick buys the card and the next ones are
refused with `AlreadySold`, which keeps the notice saying what you
bought.

In `main.nomi`, the `.Shopping` arm in `step` becomes
`.Shopping(shop) -> shopped(game, shop, controls)`. Add `shopped` below
`shop_opened`, and `bought` below `next_wave`:

```nomi
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    if controls.confirm then
        next_wave(game)
    else
        case controls.buy
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end
```

```nomi
fn bought(game: Game, shop: Shop, slot: Int) -> Game
    case Shop.buy(shop, slot, game.narwhal, game.dollars)
        Ok(purchase) ->
            {
                ..game,
                narwhal: purchase.narwhal,
                dollars: purchase.dollars,
                phase:   .Shopping(purchase.shop),
            }

        Err(why) ->
            {..game, phase: .Shopping(Shop.refused(shop, why))}
    end
end
```

A `case` on a `Result` needs an arm for `Ok` and one for `Err`, as one
on an `Option` needs `Some` and `None`. On `Ok`, the game takes the
purchase's narwhal, sand dollars and shop. On `Err`, it keeps them all
and shows the refusal.

### Testing each reason

`is` asks whether a `Result` is a certain kind, as it does for an enum,
so a test can name the reason it expects. Add these to `shop.nomi`,
below the first test:

```nomi
test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new()
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "the shop says how much more is needed"
    assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
end

test "there is no fourth offer"
    assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
end
```

`assert Ok(purchase) = ...` checks that the buy worked and names what
is inside the `Ok`. If the buy is refused, the test fails on that line.
The Shell, in place 2, costs 6, so 10 sand dollars leave 4. The
Spyglass costs 10, so 8 is 2 short. The cards are in places 0, 1 and 2,
so place 3 has none.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: in a wave's fight, in the shop between waves, or over.
enum Phase
    Playing Fight
    Shopping Shop
    Over
end

// `runs` are the runs finished since the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    wave:    Wave
    phase:   Phase
    runs:    List<hud.Run>
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Playing(Fight.new(first)),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(shop) -> shopped(game, shop, controls)
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

fn fought(game: Game, fight: Fight, controls: Controls) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(controls)
        |> Narwhal.turned(Fight.aim(fight, game.narwhal))

    outcome = Fight.step(fight, narwhal)
    bitten = Narwhal.bitten(narwhal, outcome.bites)

    dollars = game.dollars + outcome.found
    after = {..game, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, dollars:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over.
fn shop_opened(game: Game) -> Game
    {..game, phase: .Shopping(Shop.open())}
end

fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    if controls.confirm then
        next_wave(game)
    else
        case controls.buy
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    coming = Wave.at(game.wave.number + 1)

    {..game, wave: coming, phase: .Playing(Fight.new(coming))}
end

fn bought(game: Game, shop: Shop, slot: Int) -> Game
    case Shop.buy(shop, slot, game.narwhal, game.dollars)
        Ok(purchase) ->
            {
                ..game,
                narwhal: purchase.narwhal,
                dollars: purchase.dollars,
                phase:   .Shopping(purchase.shop),
            }

        Err(why) ->
            {..game, phase: .Shopping(Shop.refused(shop, why))}
    end
end

// The picture of the game. Each phase has its own function below.
fn scene(game: Game) -> Picture
    case game.phase
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

fn draw_playing(game: Game, fight: Fight) -> Picture
    [
        screen.floor(),
        Fight.draw(fight, game.narwhal),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.clock(Fight.time_left(fight)),
    ]
    |> picture.group()
end

fn draw_shopping(game: Game, shop: Shop) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        Shop.draw(shop, game.dollars, game.wave.number + 1),
    ]
    |> picture.group()
end

fn draw_over(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.wave.number, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.wave.number, game.dollars)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{Input, Key}

// What the player is asking for this tick. `read` is the only function in
// the game that names a key.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool

    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: down?(input, [.Enter]),
        }
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn slot(input: Input) -> Option<Int>
    if down?(input, [.Digit1]) then
        Some(0)
    else if down?(input, [.Digit2]) then
        Some(1)
    else if down?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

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

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
end

// FILE: fight.nomi
//# One wave's fight: the enemies, the shot and the sand dollars in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    shots.Shot
    waves.Wave
end

// What one tick of a fight gives back: the fight after it, how many times
// the narwhal was bitten and the sand dollars the narwhal picked up.
struct Outcome
    fight: Fight
    bites: Int
    found: Int
end

struct Fight
    wave:    Wave
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int

    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    // The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    // One tick. The stages run in this order: time passes, an enemy may
    // arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    // bite, and the narwhal gathers what is in reach.
    fn step(fight: Fight, narwhal: Narwhal) -> Outcome
        clashed =
            fight
            |> Fight.ticked()
            |> Fight.joined()
            |> Fight.advanced(narwhal)
            |> Fight.fired(narwhal)
            |> Fight.struck()

        Outcome{
            fight: clashed |> Fight.bitten(narwhal) |> Fight.gathered(narwhal),
            bites: Iter.count(Fight.biting(clashed, narwhal)),
            found: total(Fight.in_reach(clashed, narwhal)),
        }
    end

    fn ticked(fight: Fight) -> Fight
        {..fight, age: fight.age + 1}
    end

    fn joined(fight: Fight) -> Fight
        case Wave.arrival(fight.wave, fight.age)
            Some(enemy) -> {..fight, enemies: [..fight.enemies, enemy]}
            None        -> fight
        end
    end

    fn advanced(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.map(fight.enemies, fn enemy ->
                    Enemy.stepped(enemy, narwhal, fight.wave.boost)
                end)
            ],
        }
    end

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..fight, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Fight.landed?(fight) then None else fight.shot,
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        case fight.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(fight: Fight) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Fight.hits_on(fight, enemy) > 0)
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {..fight, drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.nearest(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        bubble =
            case fight.shot
                Some(shot) -> Shot.draw(shot)
                None       -> picture.empty
            end

        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            bubble,
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [near, far]}

    assert Fight.bitten(fight, narwhal).enemies == [far]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it had.
struct Run
    wave:    Int
    dollars: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw(health: Int, wave: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words("Wave ${wave}", .Medium, .White, 0, row),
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

// A bar under the wave's name. `left` is the share of the wave still to
// come, from 1 down to 0.
fn clock(left: Float) -> Picture
    track =
        picture.rectangle(70, 4)
        |> picture.fill(.White)
        |> picture.fade(80%)

    bar =
        picture.rectangle(70 * left, 4)
        |> picture.fill(.Rgb((120, 200, 255)))
        |> picture.move(-35 * (1 - left), 0)

    picture.group([track, bar])
    |> picture.move(0, row - 11)
end

// The best three runs, the farthest wave first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.dollars))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.dollars}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

fn game_over(wave: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You reached", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words("Wave ${wave}", .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs that got farthest"
    runs = [
        Run{wave: 2, dollars: 9},
        Run{wave: 7, dollars: 80},
        Run{wave: 4, dollars: 30},
        Run{wave: 4, dollars: 41},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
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
    std::picture.{self, Picture}
    controls.Controls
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

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  1.5,
            range:  110,
            pickup: 25,
        }
    end

    fn steered(narwhal: Narwhal, controls: Controls) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        wanted = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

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

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
    end
end

test "the narwhal glides: it speeds up over several ticks"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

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
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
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

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
end

// The things the shop sells and what each one does to the narwhal.
enum Item
    Flippers
    Spyglass
    Shell

    fn name(item: Item) -> String
        case item
            .Flippers -> "Flippers"
            .Spyglass -> "Spyglass"
            .Shell    -> "Shell"
        end
    end

    fn price(item: Item) -> Int
        case item
            .Flippers -> 8
            .Spyglass -> 10
            .Shell    -> 6
        end
    end

    fn applied(item: Item, narwhal: Narwhal) -> Narwhal
        case item
            .Flippers -> {..narwhal, speed: narwhal.speed * 1.2}
            .Spyglass -> {..narwhal, range: narwhal.range * 1.2}
            .Shell    -> {..narwhal, health: narwhal.health + 2}
        end
    end
end

struct Offer
    item: Item
    sold: Bool

    fn price(offer: Offer) -> Int
        Item.price(offer.item)
    end

    fn draw(offer: Offer, slot: Int) -> Picture
        name = screen.words(Item.name(offer.item), .Medium, .White, 0, 14)

        if offer.sold then
            [frame(), name, screen.words("Sold", .Small, .White, 0, -8)]
            |> picture.group()
            |> picture.fade(60%)
        else
            [
                frame(),
                key(slot),
                name,
                screen.words("${Offer.price(offer)}", .Medium, .White, 0, -28),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Int
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Int
end

struct Shop
    offers: List<Offer>
    notice: String

    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Int) -> Result<Purchase, Refusal>
        offer = Iter.get(shop.offers, slot) |> try Option.to_result(Refusal.NoSuchOffer)
        price = Offer.price(offer)

        if offer.sold then
            Err(.AlreadySold)
        else if dollars < price then
            Err(.NotEnough(price - dollars))
        else
            marked =
                shop.offers
                |> Iter.with_index()
                |> Iter.map(fn (n, each) -> if n == slot then {..each, sold: True} else each)
                |> Iter.to_list()

            Ok(Purchase{
                shop:    Shop{offers: marked, notice: "Bought the ${Item.name(offer.item)}"},
                narwhal: Item.applied(offer.item, narwhal),
                dollars: dollars - price,
            })
        end
    end

    fn refused(shop: Shop, why: Refusal) -> Shop
        case why
            .NotEnough(more) -> {..shop, notice: "You need ${more} more"}
            _                -> shop
        end
    end

    fn draw(shop: Shop, dollars: Int, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot)
                |> picture.move(Int.to_float(slot - 1) * 110, 8)
            end)
            |> Iter.to_list()
            |> picture.group()

        [
            screen.card(350, 236),

            picture.text("Shop")
            |> picture.scale(65%)
            |> picture.fill(.White)
            |> picture.move(0, 96),

            cards,
            screen.purse(dollars, 0, -70),
            screen.words(shop.notice, .Small, .Rgb((255, 140, 130)), 0, -86),
            screen.words(
                "Press 1, 2 or 3 to buy.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// A card in the shop.
fn frame() -> Picture
    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
end

// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

test "the shop offers three things"
    shop = Shop.open()
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [8, 10, 6]
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new()
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "the shop says how much more is needed"
    assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
end

test "there is no fourth offer"
    assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new()

    assert Item.applied(.Shell, narwhal).health == narwhal.health + 2
    assert Item.applied(.Flippers, narwhal).speed == narwhal.speed * 1.2
    assert Item.applied(.Spyglass, narwhal).range == narwhal.range * 1.2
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

    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        Shot{
            place: narwhal.place,
            dx:    (enemy.place.x - narwhal.place.x) / 8,
            dy:    (enemy.place.y - narwhal.place.y) / 8,
            life:  12,
        }
    end

    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive and which kinds.

import
    enemies.{Enemy, Kind}
    place.Place
    screen
end

struct Wave
    number: Int
    length: Int
    gap:    Int
    boost:  Float
    sharks: Option<Int>

    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        gap = wave.gap

        if gap != 0 and Int.remainder(age, gap) == 0 then
            Some(Wave.newcomer(wave, age / gap))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind =
            case wave.sharks
                Some(every) when every != 0 and Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        edge =
            case Int.remainder(n, 4)
                0 -> Place{x: across, y: top}
                1 -> Place{x: side, y: up}
                2 -> Place{x: across, y: -top}
                _ -> Place{x: -side, y: up}
            end

        Enemy.new(edge, kind)
    end
end

test "enemies arrive sooner each wave, and never sooner than every 8 ticks"
    assert Wave.gap_at(1) == 60
    assert Wave.gap_at(2) == 54
    assert Wave.gap_at(40) == 8
end

test "the first wave has no sharks"
    assert Wave.sharks_at(1) is None
    assert Wave.sharks_at(2) is Some(6)
end

test "an enemy arrives when the gap says so"
    wave = Wave.at(1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)

    assert Wave.newcomer(wave, 6).kind is .Shark
    assert Wave.newcomer(wave, 7).kind is .Crab
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Wave.newcomer(Wave.at(1), n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end
```

Press **Play**. Finish a wave and press 2. With fewer than 10 sand
dollars, the shop says how many more you need. Press 3 for a Shell, and
two hearts join the top row.

## Change it

Make these changes, and press **Play** after each. With `health: 50` in
`Narwhal.new`, you can finish waves without trying.

1. In `Item.price`, change the Spyglass's 10 to 99. Press 2 in the
   shop: you need a lot more. Put back 10.
2. In `refused`, add an arm above `_`:
   `.AlreadySold -> {..shop, notice: "That one is sold"}`. Buy a card.
   The notice says "That one is sold" at once, because the key is still
   down on the next tick. Take the arm out.
3. In `buy`, delete the `try` in the first line. The program
   does not run: `Offer.price` expected an `Offer` and got a
   `Result<Offer, Refusal>`. Put the `try` back.
4. In `Controls.read`, change `[.Enter]` to `[.Enter, .Space]`. The
   space bar now starts the next wave, and a new game after the last.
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
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: in a wave's fight, in the shop between waves, or over.
enum Phase
    Playing Fight
    Shopping Shop
    Over
end

// `runs` are the runs finished since the page was opened.
struct Game
    narwhal: Narwhal
    dollars: Int
    wave:    Wave
    phase:   Phase
    runs:    List<hud.Run>
end

fn main()
    canvas.run(fresh([]), step, scene)
end

fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Playing(Fight.new(first)),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(shop) -> shopped(game, shop, controls)
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

fn fought(game: Game, fight: Fight, controls: Controls) -> Game
    narwhal =
        game.narwhal
        |> Narwhal.steered(controls)
        |> Narwhal.turned(Fight.aim(fight, game.narwhal))

    outcome = Fight.step(fight, narwhal)
    bitten = Narwhal.bitten(narwhal, outcome.bites)

    dollars = game.dollars + outcome.found
    after = {..game, narwhal: bitten, dollars:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, dollars:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over.
fn shop_opened(game: Game) -> Game
    {..game, phase: .Shopping(Shop.open())}
end

fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    if controls.confirm then
        next_wave(game)
    else
        case controls.buy
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    coming = Wave.at(game.wave.number + 1)

    {..game, wave: coming, phase: .Playing(Fight.new(coming))}
end

fn bought(game: Game, shop: Shop, slot: Int) -> Game
    case Shop.buy(shop, slot, game.narwhal, game.dollars)
        Ok(purchase) ->
            {
                ..game,
                narwhal: purchase.narwhal,
                dollars: purchase.dollars,
                phase:   .Shopping(purchase.shop),
            }

        Err(why) ->
            {..game, phase: .Shopping(Shop.refused(shop, why))}
    end
end

// The picture of the game. Each phase has its own function below.
fn scene(game: Game) -> Picture
    case game.phase
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

fn draw_playing(game: Game, fight: Fight) -> Picture
    [
        screen.floor(),
        Fight.draw(fight, game.narwhal),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.clock(Fight.time_left(fight)),
    ]
    |> picture.group()
end

fn draw_shopping(game: Game, shop: Shop) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        Shop.draw(shop, game.dollars, game.wave.number + 1),
    ]
    |> picture.group()
end

fn draw_over(game: Game) -> Picture
    [
        screen.floor(),
        Narwhal.draw(game.narwhal),
        draw_top(game),
        hud.game_over(game.wave.number, game.runs),
    ]
    |> picture.group()
end

fn draw_top(game: Game) -> Picture
    hud.draw(game.narwhal.health, game.wave.number, game.dollars)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{Input, Key}

// What the player is asking for this tick. `read` is the only function in
// the game that names a key.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool

    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: down?(input, [.Enter]),
        }
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

fn slot(input: Input) -> Option<Int>
    if down?(input, [.Digit1]) then
        Some(0)
    else if down?(input, [.Digit2]) then
        Some(1)
    else if down?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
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

    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
        }
    end

    fn touching?(enemy: Enemy, narwhal: Narwhal) -> Bool
        Place.distance(enemy.place, narwhal.place) < Enemy.traits(enemy).size + 10
    end

    fn hit(enemy: Enemy, hits: Int) -> Enemy
        if hits > 0 then {..enemy, health: enemy.health - hits, stung: 8} else enemy
    end

    fn beaten?(enemy: Enemy) -> Bool
        enemy.health <= 0
    end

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

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1}
    assert Enemy.dropped(shark).worth == 5
end

// FILE: fight.nomi
//# One wave's fight: the enemies, the shot and the sand dollars in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    narwhal.Narwhal
    place.Place
    shots.Shot
    waves.Wave
end

// What one tick of a fight gives back: the fight after it, how many times
// the narwhal was bitten and the sand dollars the narwhal picked up.
struct Outcome
    fight: Fight
    bites: Int
    found: Int
end

struct Fight
    wave:    Wave
    enemies: List<Enemy>
    shot:    Option<Shot>
    drops:   List<Drop>
    age:     Int

    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    // The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    // One tick. The stages run in this order: time passes, an enemy may
    // arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    // bite, and the narwhal gathers what is in reach.
    fn step(fight: Fight, narwhal: Narwhal) -> Outcome
        clashed =
            fight
            |> Fight.ticked()
            |> Fight.joined()
            |> Fight.advanced(narwhal)
            |> Fight.fired(narwhal)
            |> Fight.struck()

        Outcome{
            fight: clashed |> Fight.bitten(narwhal) |> Fight.gathered(narwhal),
            bites: Iter.count(Fight.biting(clashed, narwhal)),
            found: total(Fight.in_reach(clashed, narwhal)),
        }
    end

    fn ticked(fight: Fight) -> Fight
        {..fight, age: fight.age + 1}
    end

    fn joined(fight: Fight) -> Fight
        case Wave.arrival(fight.wave, fight.age)
            Some(enemy) -> {..fight, enemies: [..fight.enemies, enemy]}
            None        -> fight
        end
    end

    fn advanced(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.map(fight.enemies, fn enemy ->
                    Enemy.stepped(enemy, narwhal, fight.wave.boost)
                end)
            ],
        }
    end

    // The shot in flight moves on. With none in flight, the narwhal fires
    // one at its target.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.map(fn enemy -> Shot.aimed(narwhal, enemy))

                {..fight, shot: aimed}
        end
    end

    // A shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shot:    if Fight.landed?(fight) then None else fight.shot,
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    // 1 when the shot in flight reaches the enemy, else 0.
    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        case fight.shot
            Some(shot) -> if Shot.hit?(shot, enemy) then 1 else 0
            None       -> 0
        end
    end

    fn landed?(fight: Fight) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Fight.hits_on(fight, enemy) > 0)
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {..fight, drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))]}
    end

    // Where the narwhal's tusk points: at the nearest enemy, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.nearest(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        bubble =
            case fight.shot
                Some(shot) -> Shot.draw(shot)
                None       -> picture.empty
            end

        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            bubble,
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Int
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new()
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new()
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new()
    near = Enemy.new(Place{x: 10, y: 0}, .Crab)
    far = Enemy.new(Place{x: 100, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [near, far]}

    assert Fight.bitten(fight, narwhal).enemies == [far]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it had.
struct Run
    wave:    Int
    dollars: Int
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

fn draw(health: Int, wave: Int, dollars: Int) -> Picture
    [
        hearts(health),
        screen.words("Wave ${wave}", .Medium, .White, 0, row),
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

// A bar under the wave's name. `left` is the share of the wave still to
// come, from 1 down to 0.
fn clock(left: Float) -> Picture
    track =
        picture.rectangle(70, 4)
        |> picture.fill(.White)
        |> picture.fade(80%)

    bar =
        picture.rectangle(70 * left, 4)
        |> picture.fill(.Rgb((120, 200, 255)))
        |> picture.move(-35 * (1 - left), 0)

    picture.group([track, bar])
    |> picture.move(0, row - 11)
end

// The best three runs, the farthest wave first.
fn best(runs: List<Run>) -> List<Run>
    runs
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.dollars))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.dollars}",
            .Small,
            .White,
            0,
            -34 - Int.to_float(n) * 11,
        )
    end)
    |> Iter.to_list()
    |> picture.group()
end

fn game_over(wave: Int, runs: List<Run>) -> Picture
    shade =
        picture.rectangle(screen.wide, screen.high)
        |> picture.fill(.Black)
        |> picture.fade(55%)

    [
        shade,
        screen.card(230, 190),
        screen.words("Game over", .Large, .Rgb((255, 120, 110)), 0, 68),
        screen.words("You reached", .Small, .Rgb((170, 190, 215)), 0, 44),
        screen.words("Wave ${wave}", .Large, .Rgb((255, 200, 60)), 0, 22),
        screen.words("Best runs", .Small, .Rgb((170, 190, 215)), 0, -20),
        board(runs),
        screen.words("Press Enter to play again", .Small, .White, 0, -78),
    ]
    |> picture.group()
end

test "the board keeps the three runs that got farthest"
    runs = [
        Run{wave: 2, dollars: 9},
        Run{wave: 7, dollars: 80},
        Run{wave: 4, dollars: 30},
        Run{wave: 4, dollars: 41},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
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
    std::picture.{self, Picture}
    controls.Controls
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

    fn new() -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: 5,
            speed:  1.5,
            range:  110,
            pickup: 25,
        }
    end

    fn steered(narwhal: Narwhal, controls: Controls) -> Narwhal
        side = screen.wide / 2 - 12
        top = screen.high / 2 - 32
        bottom = 12 - screen.high / 2

        // The keys say how fast to go. The narwhal gets there a little at a
        // time, so it glides to a stop when they are let go.
        wanted = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
                None
        end
    end

    // The narwhal turns its tusk toward the place it aims at.
    fn turned(narwhal: Narwhal, aim: Option<Place>) -> Narwhal
        wanted = Option.map(aim, fn at ->
            Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)
        end)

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

        reach =
            picture.circle(narwhal.pickup)
            |> picture.fill(.Black)
            |> picture.fade(95%)

        [ring, reach, Pose.draw(narwhal.pose)]
        |> picture.group()
        |> Place.moved_to(narwhal.place)
    end
end

test "the narwhal glides: it speeds up over several ticks"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}
    one = Narwhal.steered(Narwhal.new(), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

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
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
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

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
end

// The things the shop sells and what each one does to the narwhal.
enum Item
    Flippers
    Spyglass
    Shell

    fn name(item: Item) -> String
        case item
            .Flippers -> "Flippers"
            .Spyglass -> "Spyglass"
            .Shell    -> "Shell"
        end
    end

    fn price(item: Item) -> Int
        case item
            .Flippers -> 8
            .Spyglass -> 10
            .Shell    -> 6
        end
    end

    fn applied(item: Item, narwhal: Narwhal) -> Narwhal
        case item
            .Flippers -> {..narwhal, speed: narwhal.speed * 1.2}
            .Spyglass -> {..narwhal, range: narwhal.range * 1.2}
            .Shell    -> {..narwhal, health: narwhal.health + 2}
        end
    end
end

struct Offer
    item: Item
    sold: Bool

    fn price(offer: Offer) -> Int
        Item.price(offer.item)
    end

    fn draw(offer: Offer, slot: Int) -> Picture
        name = screen.words(Item.name(offer.item), .Medium, .White, 0, 14)

        if offer.sold then
            [frame(), name, screen.words("Sold", .Small, .White, 0, -8)]
            |> picture.group()
            |> picture.fade(60%)
        else
            [
                frame(),
                key(slot),
                name,
                screen.words("${Offer.price(offer)}", .Medium, .White, 0, -28),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Int
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Int
end

struct Shop
    offers: List<Offer>
    notice: String

    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Int) -> Result<Purchase, Refusal>
        offer = Iter.get(shop.offers, slot) |> try Option.to_result(Refusal.NoSuchOffer)
        price = Offer.price(offer)

        if offer.sold then
            Err(.AlreadySold)
        else if dollars < price then
            Err(.NotEnough(price - dollars))
        else
            marked =
                shop.offers
                |> Iter.with_index()
                |> Iter.map(fn (n, each) -> if n == slot then {..each, sold: True} else each)
                |> Iter.to_list()

            Ok(Purchase{
                shop:    Shop{offers: marked, notice: "Bought the ${Item.name(offer.item)}"},
                narwhal: Item.applied(offer.item, narwhal),
                dollars: dollars - price,
            })
        end
    end

    fn refused(shop: Shop, why: Refusal) -> Shop
        case why
            .NotEnough(more) -> {..shop, notice: "You need ${more} more"}
            _                -> shop
        end
    end

    fn draw(shop: Shop, dollars: Int, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot)
                |> picture.move(Int.to_float(slot - 1) * 110, 8)
            end)
            |> Iter.to_list()
            |> picture.group()

        [
            screen.card(350, 236),

            picture.text("Shop")
            |> picture.scale(65%)
            |> picture.fill(.White)
            |> picture.move(0, 96),

            cards,
            screen.purse(dollars, 0, -70),
            screen.words(shop.notice, .Small, .Rgb((255, 140, 130)), 0, -86),
            screen.words(
                "Press 1, 2 or 3 to buy.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// A card in the shop.
fn frame() -> Picture
    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(.Rgb((90, 130, 170)), 2)
end

// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

test "the shop offers three things"
    shop = Shop.open()
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [8, 10, 6]
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new()
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "the shop says how much more is needed"
    assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
end

test "there is no fourth offer"
    assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new()

    assert Item.applied(.Shell, narwhal).health == narwhal.health + 2
    assert Item.applied(.Flippers, narwhal).speed == narwhal.speed * 1.2
    assert Item.applied(.Spyglass, narwhal).range == narwhal.range * 1.2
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

    fn aimed(narwhal: Narwhal, enemy: Enemy) -> Shot
        Shot{
            place: narwhal.place,
            dx:    (enemy.place.x - narwhal.place.x) / 8,
            dy:    (enemy.place.y - narwhal.place.y) / 8,
            life:  12,
        }
    end

    fn moved(shot: Shot) -> Shot
        {
            ..shot,
            place: Place{x: shot.place.x + shot.dx, y: shot.place.y + shot.dy},
            life:  shot.life - 1,
        }
    end

    fn spent?(shot: Shot) -> Bool
        shot.life <= 0
    end

    fn hit?(shot: Shot, enemy: Enemy) -> Bool
        Place.distance(shot.place, enemy.place) < Enemy.traits(enemy).size + 8
    end

    fn draw(shot: Shot) -> Picture
        picture.circle(3)
        |> picture.fill(.Rgb((200, 235, 255)))
        |> Place.moved_to(shot.place)
    end
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive and which kinds.

import
    enemies.{Enemy, Kind}
    place.Place
    screen
end

struct Wave
    number: Int
    length: Int
    gap:    Int
    boost:  Float
    sharks: Option<Int>

    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        gap = wave.gap

        if gap != 0 and Int.remainder(age, gap) == 0 then
            Some(Wave.newcomer(wave, age / gap))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int) -> Enemy
        across = Float.remainder(Int.to_float(n) * 137, screen.wide) - screen.wide / 2
        up = Float.remainder(Int.to_float(n) * 89, screen.high) - screen.high / 2
        side = screen.wide / 2 + 15
        top = screen.high / 2 + 15

        kind =
            case wave.sharks
                Some(every) when every != 0 and Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        edge =
            case Int.remainder(n, 4)
                0 -> Place{x: across, y: top}
                1 -> Place{x: side, y: up}
                2 -> Place{x: across, y: -top}
                _ -> Place{x: -side, y: up}
            end

        Enemy.new(edge, kind)
    end
end

test "enemies arrive sooner each wave, and never sooner than every 8 ticks"
    assert Wave.gap_at(1) == 60
    assert Wave.gap_at(2) == 54
    assert Wave.gap_at(40) == 8
end

test "the first wave has no sharks"
    assert Wave.sharks_at(1) is None
    assert Wave.sharks_at(2) is Some(6)
end

test "an enemy arrives when the gap says so"
    wave = Wave.at(1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)

    assert Wave.newcomer(wave, 6).kind is .Shark
    assert Wave.newcomer(wave, 7).kind is .Crab
end

test "every arriving enemy starts outside the arena"
    places = [..Iter.map(0..=19, fn n -> Wave.newcomer(Wave.at(1), n).place)]

    assert Iter.all_match?(places, fn place ->
        Float.abs(place.x) > screen.wide / 2 or Float.abs(place.y) > screen.high / 2
    end)
end
```

## Away from the game

This vending machine sells snacks by their code, and refuses for three
reasons.

```nomi-run
import std::io

struct Snack
    code:  String
    name:  String
    price: Int
    left:  Int
end

enum Refusal
    NoSuchCode
    SoldOut
    NotEnough Int
end

// The snack with this code, or the reason the machine will not sell it. An
// `Ok` holds the snack's name and the change.
fn sell(snacks: List<Snack>, code: String, paid: Int) -> Result<(String, Int), Refusal>
    snack =
        Iter.find(snacks, fn snack -> snack.code == code)
        |> try Option.to_result(Refusal.NoSuchCode)

    if snack.left == 0 then
        Err(.SoldOut)
    else if paid < snack.price then
        Err(.NotEnough(snack.price - paid))
    else
        Ok((snack.name, paid - snack.price))
    end
end

// Two snacks, the second paid for with the change from the first.
fn two(snacks: List<Snack>, first: String, second: String, paid: Int) -> Result<Int, Refusal>
    (_, change) = try sell(snacks, first, paid)
    (_, left) = try sell(snacks, second, change)

    Ok(left)
end

fn said(result: Result<(String, Int), Refusal>) -> String
    case result
        Ok((name, change))    -> "Here are your ${name}. Change: ${change}"
        Err(.NoSuchCode)      -> "No snack has that code."
        Err(.SoldOut)         -> "Sold out."
        Err(.NotEnough(more)) -> "Put in ${more} more."
    end
end

fn main()
    snacks = [
        Snack{code: "A1", name: "pretzels", price: 3, left: 4},
        Snack{code: "A2", name: "raisins", price: 2, left: 0},
        Snack{code: "B1", name: "crackers", price: 4, left: 2},
    ]

    io.print(said(sell(snacks, "A1", 5)))
    io.print(said(sell(snacks, "A2", 5)))
    io.print(said(sell(snacks, "B1", 1)))
    io.print(said(sell(snacks, "C9", 5)))

    dbg two(snacks, "A1", "B1", 10)
    dbg two(snacks, "A1", "B1", 5)
end
```
<!-- expect
Here are your pretzels. Change: 2
Sold out.
Put in 3 more.
No snack has that code.
dbg line 61: two(snacks, "A1", "B1", 10) = Ok(3)
dbg line 62: two(snacks, "A1", "B1", 5) = Err(NotEnough(2))
-->

- `sell` finds the snack with `Iter.find`, which hands back an
  `Option`, and turns a missing one into `Err(.NoSuchCode)` with
  `Option.to_result` and `try`, as `buy` does.
- Its `Ok` holds a tuple: the snack's name and the change.
- `two` buys a second snack with the change from the first. Each `try`
  passes a refusal up, so `two` stops at the first snack it cannot buy.
  With 5, the pretzels leave 2, and the crackers cost 4: 2 more.
- `said`'s arms look inside the `Err`, as `Err(.NotEnough(more))`, so
  each reason gets its own words.

## Predict it

This program draws nothing. Decide what the five lines print, then press
**Show me**.

```nomi-run predict
fn main()
    dbg half(10)
    dbg quarter(12)
    dbg quarter(10)
    dbg quarter(7)
    dbg Option.to_result(Iter.get([4, 8], 5), "no such place")
end

fn half(n: Int) -> Result<Int, String>
    if Int.remainder(n, 2) == 0 then
        Ok(n / 2)
    else
        Err("${n} is odd")
    end
end

fn quarter(n: Int) -> Result<Int, String>
    halved = try half(n)

    half(halved)
end
```
<!-- expect
dbg line 2: half(10) = Ok(5)
dbg line 3: quarter(12) = Ok(3)
dbg line 4: quarter(10) = Err("5 is odd")
dbg line 5: quarter(7) = Err("7 is odd")
dbg line 6: Option.to_result(Iter.get([4, 8], 5), "no such place") = Err("no such place")
-->

`quarter(12)` halves 12 to 6, and 6 to 3. `quarter(10)` halves 10 to 5,
and then `half(5)` is an `Err`, which `quarter` hands back as its own
answer. `quarter(7)` stops at its first line: `half(7)` is an `Err`, and
the `try` passes it up before the second half is tried. `[4, 8]` has
nothing at place 5, so the last line is an `Err`.

## Your turn

### How many more

`ticket` should say how many more are needed when too little is paid.
It says a number below zero. Fix it until all three tests pass.

```nomi-run lesson
enum Refusal
    SoldOut
    NotEnough Int
end

// A ticket costs `price`. The booth sells one when any are left and enough
// is paid, and hands back the change.
fn ticket(left: Int, price: Int, paid: Int) -> Result<Int, Refusal>
    if left == 0 then
        Err(.SoldOut)
    else if paid < price then
        Err(.NotEnough(paid - price))
    else
        Ok(paid - price)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "enough is paid"
    assert ticket(10, 5, 8) == Ok(3)
end

test "three short"
    assert ticket(10, 5, 2) is Err(.NotEnough(3))
end

test "none left"
    assert ticket(0, 5, 8) is Err(.SoldOut)
end
```

```nomi-hint
Which test fails? 2 is paid for a ticket that costs 5. How many more are needed?
```

```nomi-hint
The number in NotEnough is the price take away what was paid: price - paid.
```

```nomi-solution
enum Refusal
    SoldOut
    NotEnough Int
end

// A ticket costs `price`. The booth sells one when any are left and enough
// is paid, and hands back the change.
fn ticket(left: Int, price: Int, paid: Int) -> Result<Int, Refusal>
    if left == 0 then
        Err(.SoldOut)
    else if paid < price then
        Err(.NotEnough(price - paid))
    else
        Ok(paid - price)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "enough is paid"
    assert ticket(10, 5, 8) == Ok(3)
end

test "three short"
    assert ticket(10, 5, 2) is Err(.NotEnough(3))
end

test "none left"
    assert ticket(0, 5, 8) is Err(.SoldOut)
end
```

### The wrong reason

`board` should refuse a ride that does not exist with `NoSuchRide`. It
says the rider is too short by 0. Fix it until all three tests pass.

```nomi-run lesson
struct Ride
    name:  String
    least: Int
end

enum Refusal
    NoSuchRide
    TooShort Int
end

// Whether someone `height` centimeters tall may go on the ride called
// `name`. A rider shorter than the ride's `least` is refused, with how many
// centimeters short they are.
fn board(rides: List<Ride>, name: String, height: Int) -> Result<String, Refusal>
    ride =
        Iter.find(rides, fn ride -> ride.name == name)
        |> try Option.to_result(Refusal.TooShort(0))

    if height < ride.least then
        Err(.TooShort(ride.least - height))
    else
        Ok("Enjoy the ${ride.name}!")
    end
end

// The checks below run when you press Check. You don't need to change them.
test "tall enough"
    rides = [Ride{name: "carousel", least: 90}]

    assert board(rides, "carousel", 120) == Ok("Enjoy the carousel!")
end

test "too short"
    rides = [Ride{name: "pirate ship", least: 130}]

    assert board(rides, "pirate ship", 120) is Err(.TooShort(10))
end

test "no such ride"
    rides = [Ride{name: "carousel", least: 90}]

    assert board(rides, "moon swing", 120) is Err(.NoSuchRide)
end
```

```nomi-hint
Which reason does Option.to_result give when Iter.find finds no ride?
```

```nomi-hint
Change Refusal.TooShort(0) to Refusal.NoSuchRide.
```

```nomi-solution
struct Ride
    name:  String
    least: Int
end

enum Refusal
    NoSuchRide
    TooShort Int
end

// Whether someone `height` centimeters tall may go on the ride called
// `name`. A rider shorter than the ride's `least` is refused, with how many
// centimeters short they are.
fn board(rides: List<Ride>, name: String, height: Int) -> Result<String, Refusal>
    ride =
        Iter.find(rides, fn ride -> ride.name == name)
        |> try Option.to_result(Refusal.NoSuchRide)

    if height < ride.least then
        Err(.TooShort(ride.least - height))
    else
        Ok("Enjoy the ${ride.name}!")
    end
end

// The checks below run when you press Check. You don't need to change them.
test "tall enough"
    rides = [Ride{name: "carousel", least: 90}]

    assert board(rides, "carousel", 120) == Ok("Enjoy the carousel!")
end

test "too short"
    rides = [Ride{name: "pirate ship", least: 130}]

    assert board(rides, "pirate ship", 120) is Err(.TooShort(10))
end

test "no such ride"
    rides = [Ride{name: "carousel", least: 90}]

    assert board(rides, "moon swing", 120) is Err(.NoSuchRide)
end
```

### Two rides

`both` should hand back the tickets two rides cost together, or the
reason either ride is refused. When the first ride is refused, it counts
that ride as 0 tickets and goes on. Fix it until all three tests pass.

```nomi-run lesson
struct Ride
    name:    String
    least:   Int
    tickets: Int
end

enum Refusal
    NoSuchRide
    TooShort Int
end

// The tickets one ride costs someone `height` centimeters tall.
fn tickets(rides: List<Ride>, name: String, height: Int) -> Result<Int, Refusal>
    ride =
        Iter.find(rides, fn ride -> ride.name == name)
        |> try Option.to_result(Refusal.NoSuchRide)

    if height < ride.least then
        Err(.TooShort(ride.least - height))
    else
        Ok(ride.tickets)
    end
end

// The tickets two rides cost together, or the reason one of them is refused.
fn both(rides: List<Ride>, first: String, second: String, height: Int) -> Result<Int, Refusal>
    one = Result.with_default(tickets(rides, first, height), 0)
    two = try tickets(rides, second, height)

    Ok(one + two)
end

// The checks below run when you press Check. You don't need to change them.
test "both rides"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "carousel", "pirate ship", 140) == Ok(7)
end

test "the second ride refuses"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "carousel", "pirate ship", 120) is Err(.TooShort(10))
end

test "the first ride refuses"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "pirate ship", "carousel", 120) is Err(.TooShort(10))
end
```

```nomi-hint
Result.with_default turns an Err into 0. The second ride's line passes its refusal up instead. How?
```

```nomi-hint
Change the first line of both to one = try tickets(rides, first, height).
```

```nomi-solution
struct Ride
    name:    String
    least:   Int
    tickets: Int
end

enum Refusal
    NoSuchRide
    TooShort Int
end

// The tickets one ride costs someone `height` centimeters tall.
fn tickets(rides: List<Ride>, name: String, height: Int) -> Result<Int, Refusal>
    ride =
        Iter.find(rides, fn ride -> ride.name == name)
        |> try Option.to_result(Refusal.NoSuchRide)

    if height < ride.least then
        Err(.TooShort(ride.least - height))
    else
        Ok(ride.tickets)
    end
end

// The tickets two rides cost together, or the reason one of them is refused.
fn both(rides: List<Ride>, first: String, second: String, height: Int) -> Result<Int, Refusal>
    one = try tickets(rides, first, height)
    two = try tickets(rides, second, height)

    Ok(one + two)
end

// The checks below run when you press Check. You don't need to change them.
test "both rides"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "carousel", "pirate ship", 140) == Ok(7)
end

test "the second ride refuses"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "carousel", "pirate ship", 120) is Err(.TooShort(10))
end

test "the first ride refuses"
    rides = [
        Ride{name: "carousel", least: 90, tickets: 2},
        Ride{name: "pirate ship", least: 130, tickets: 5},
    ]

    assert both(rides, "pirate ship", "carousel", 120) is Err(.TooShort(10))
end
```

## What you learned

- A `Result` is `Ok` with a value, or `Err` with the reason there is
  none. `Result<Purchase, Refusal>` names both types.
- The reasons can be an enum you write, such as `Refusal`, and a reason
  can carry a value, such as how many more sand dollars you need.
- `Option.to_result` turns a missing value into an `Err` with a reason.
- `try` in front of a `Result` hands over the value inside an `Ok`. On
  an `Err`, the function stops and passes the `Err` up to its caller.
- A `case` on a `Result` has an arm for `Ok` and one for `Err`.
- `is Err(.NotEnough(2))` in a test checks the reason.
  `assert Ok(purchase) = ...` checks that something worked and names
  what it gave.
- With one function that reads every key, `Controls.read`, changing a
  key is one edit.

Next: [A file of settings](/book/a-file-of-settings/), where the game's
numbers, such as the narwhal's hearts and speed, come from a file you can
edit, and reading a file can fail.
