---
title: "29. It worked, or why not"
description: "Learn Programming with Nomi, chapter 29: open a shop between waves where buying hands back a Result, Ok with the purchase or Err with the reason it was refused, and pass a failure up with try."
---

When a wave ends, the game rests for three seconds and the next wave
starts. In this chapter a shop opens there instead, and you spend your
sand dollars on things that make the narwhal stronger. Buying can fail,
and the shop says why. An `Option` says that a value may be missing. A
`Result` also says why.

Start with the game you finished in chapter 28, with two more tabs,
`controls.nomi` and `shop.nomi`. Each holds only its first line so far.
Press **Play**, click the picture and play through the first wave.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, resting
// before the next wave, or over. `Start` counts up the ticks it has
// waited, and `Resting` counts down the ticks of the rest.
enum Phase
    Start Int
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

//! assert fresh([]).phase is .Start(_)
//
fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    case game.phase
        .Start(_) when Set.contains?(input.keys_pressed, .Enter) -> started(game)
        .Start(waited) -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> {..game, phase: .Resting(180)}
        .Playing(fight) -> fought(game, fight, input)
        .Resting(0) -> next_wave(game)
        .Resting(left) -> {..game, phase: .Resting(left - 1)}
        .Over -> if Set.contains?(input.keys_pressed, .Enter) then fresh(game.runs) else game
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    {..game, phase: .Playing(Fight.new(game.wave))}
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
        .Start(waited)  -> draw_start(waited)
        .Playing(fight) -> draw_playing(game, fight)
        .Resting(_)     -> draw_resting(game)
        .Over           -> draw_over(game)
    end
end

// The screen you drew in chapter 4, with a line that says how to play.
fn draw_start(waited: Int) -> Picture
    [
        screen.floor(),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, risen(70, waited)),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, risen(30, waited)),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        // The narwhal is as old as the wait, so it blinks and beats its tail.
        // Its eye is shut for the first ticks: it wakes when the game runs.
        Pose.draw({..Pose.fresh(), age: waited, stroke: waited / 2})
        |> picture.scale(220%)
        |> picture.move(0, -52 + bob(waited)),

        picture.text("Press Enter to play", size: 18)
        |> picture.fill(.White),
    ]
    |> picture.group()
end

// How high a bubble is that began at `from` and has risen for `waited`
// ticks, a third of a unit a tick. Past the top of the screen, at 150, it
// comes back in at the bottom, at -80.
//! assert risen(70, 0) == 70
//! assert risen(70, 30) == 80
//! assert risen(70, 240) == -80
//
fn risen(from: Float, waited: Int) -> Float
    climbed = from + 80 + Int.to_float(waited) / 3

    climbed - Float.floor_div(climbed, 230) * 230 - 80
end

// How far the waiting narwhal floats above or below its place: up and down
// 3 units, once every 120 ticks.
//! assert bob(0) == 0
//! assert Float.equal_within?(bob(30), 3, 0.001)
//! assert Float.equal_within?(bob(60), 0, 0.001)
//
fn bob(waited: Int) -> Float
    3 * Angle.sin(Angle.turns(Int.to_float(waited) / 120))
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

test "Enter at the start screen begins wave 1 with every heart"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    game = step(fresh([]), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
end

test "without Enter the start screen stays"
    assert step(fresh([]), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh([]), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh([]),
        narwhal: Narwhal.bitten(Narwhal.new(), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh([]), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh([]), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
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

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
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

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    /// Whether the wave's time is up.
    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    /// The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    /// One tick. The stages run in this order: time passes, an enemy may
    /// arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    /// bite, and the narwhal gathers what is in reach.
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
    // one at its target, if its tusk points at it.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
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

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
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

/// The top row: the hearts, the wave and the sand dollars.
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

/// A bar under the wave's name. `left` is the share of the wave still to
/// come, from 1 down to 0.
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

/// The game-over screen, with the wave the narwhal reached and the best runs.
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
        screen.words("Press Enter to continue", .Small, .White, 0, -78),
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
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

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    //! assert Wave.gap_at(1) == 60
    //! assert Wave.gap_at(2) == 54
    //! assert Wave.gap_at(40) == 8
    //
    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    /// The enemy that arrives on tick `age` of the wave, if one does.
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
ok a new game waits at the start screen
ok Enter at the start screen begins wave 1 with every heart
ok without Enter the start screen stays
ok an Enter held down from before does not start the game
ok Enter at game over goes back to the start screen
ok an Enter still held after game over leaves the start screen waiting
ok the start screen counts the ticks it waits
ok a bubble rises a third of a unit a tick and comes back in at the bottom
ok the waiting narwhal floats up and back
ok a crab touches the narwhal closer than 19, and not at 19
ok an enemy leaves a sand dollar where it was, worth what its kind is worth
ok a narwhal pointing at its target fires
ok a narwhal pointing away does not fire, and turns toward its target
ok a bubble starts at the tip of the tusk
ok a bubble for an enemy nearer than the tip starts at the enemy's distance
ok a sand dollar in reach is gathered and one out of reach is not
ok every crab takes its step each tick
ok a crab that touches the narwhal bites and is gone
ok the board keeps the three runs that got farthest
ok the hearts are as many as the health
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok bites take hearts, and none left is the end
ok of two enemies as near, the narwhal goes for the one its tusk points toward
ok an enemy 10 nearer but a quarter turn to the side does not take over
ok an enemy 80 nearer takes over, a quarter turn to the side
ok the tusk is 0 degrees off straight ahead and 180 off behind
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
test result: ok. 41 passed, 0 failed
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -130.0, y: 70.0}
Circle{radius: 10.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 150.0, y: 30.0}
Circle{radius: 6.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -52.0}
Save
Scale{wide: 2.2, tall: 2.2}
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
Restore
Text{words: "Press Enter to play", size: 18.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Move{x: 0.0, y: -115.0}
Rectangle{width: 400.0, height: 70.0, fill: Some(Paint{red: 214, green: 190, blue: 140}), outline: None}
Restore
Save
Move{x: -130.0, y: 80.0}
Circle{radius: 10.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 150.0, y: 40.0}
Circle{radius: 6.0, fill: Some(Paint{red: 90, green: 140, blue: 180}), outline: None}
Restore
Save
Move{x: 0.0, y: 50.0}
Text{words: "Tusk", size: 84.0, face: Sans, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 240, green: 225, blue: 190}), outline: None}
Restore
Save
Move{x: 0.0, y: -49.0}
Save
Scale{wide: 2.2, tall: 2.2}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: -22.0, y: 3.8322478974258654}
Save
Turn{degrees: -1.5308084989341894e-15}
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
Curve{points: [(11.0, 0.0), (8.0, 6.511010313201867), (1.0, 9.622336813354075), (-8.0, 8.941635896208208), (-16.0, 6.391835369351199), (-23.0, 4.914213562373095), (-23.5, 2.456113920946865), (-17.0, -1.5408793833040604), (-8.0, -6.558364103791793), (1.0, -8.877663186645925), (8.0, -6.488989686798133)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -5.793250785431615}
Save
Turn{degrees: -3.5355339059327373}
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
Restore
Text{words: "Press Enter to play", size: 18.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
reads input
-->

## One place for the keys

The shop is worked with keys: 1, 2 and 3 buy a card, and Enter starts
the next wave. Keys are read in two files now, `narwhal.nomi` for the
arrows and `main.nomi` for Enter, so this step gathers them in one
place, `controls.nomi`. None of it is new, so it is ready-made: press
**Reset to this step** above your program, and then **Are you sure?**.
Then read `controls.nomi`:

- `Controls` is what the player asks for on one tick: how far to swim
  across and up, which card to buy, if any, and whether Enter was
  pressed. `Controls.read` makes it from the keys.
- `down?` asks whether a key is held, and `pressed?` whether it went down
  on this tick. Swimming lasts as long as an arrow is held, so `axis`
  uses `down?`. A card is bought once per press, and Enter acts once, so
  `slot` and `confirm` use `pressed?`.
- `slot` hands back the place of the card a number key asks for, counted
  from 0 as `Iter.with_index` counts, or `None` when no number key was
  pressed. It is an `Option<Int>`.
- `step` reads the controls once and hands them on. To play with other
  keys, you change `Controls.read` and nothing else.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, resting
// before the next wave, or over. `Resting` counts down the ticks of the
// rest.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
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

//! assert fresh([]).phase is .Start(_)
//
fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when controls.confirm -> started(game)
        .Start(waited) -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> {..game, phase: .Resting(180)}
        .Playing(fight) -> fought(game, fight, controls)
        .Resting(0) -> next_wave(game)
        .Resting(left) -> {..game, phase: .Resting(left - 1)}
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    {..game, phase: .Playing(Fight.new(game.wave))}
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
        .Start(waited)  -> draw_start(waited)
        .Playing(fight) -> draw_playing(game, fight)
        .Resting(_)     -> draw_resting(game)
        .Over           -> draw_over(game)
    end
end

// The screen you drew in chapter 4, with a line that says how to play.
fn draw_start(waited: Int) -> Picture
    [
        screen.floor(),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, risen(70, waited)),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, risen(30, waited)),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        // The narwhal is as old as the wait, so it blinks and beats its tail.
        // Its eye is shut for the first ticks: it wakes when the game runs.
        Pose.draw({..Pose.fresh(), age: waited, stroke: waited / 2})
        |> picture.scale(220%)
        |> picture.move(0, -52 + bob(waited)),

        picture.text("Press Enter to play", size: 18)
        |> picture.fill(.White),
    ]
    |> picture.group()
end

// How high a bubble is that began at `from` and has risen for `waited`
// ticks, a third of a unit a tick. Past the top of the screen, at 150, it
// comes back in at the bottom, at -80.
//! assert risen(70, 0) == 70
//! assert risen(70, 30) == 80
//! assert risen(70, 240) == -80
//
fn risen(from: Float, waited: Int) -> Float
    climbed = from + 80 + Int.to_float(waited) / 3

    climbed - Float.floor_div(climbed, 230) * 230 - 80
end

// How far the waiting narwhal floats above or below its place: up and down
// 3 units, once every 120 ticks.
//! assert bob(0) == 0
//! assert Float.equal_within?(bob(30), 3, 0.001)
//! assert Float.equal_within?(bob(60), 0, 0.001)
//
fn bob(waited: Int) -> Float
    3 * Angle.sin(Angle.turns(Int.to_float(waited) / 120))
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

test "Enter at the start screen begins wave 1 with every heart"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    game = step(fresh([]), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
end

test "without Enter the start screen stays"
    assert step(fresh([]), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh([]), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh([]),
        narwhal: Narwhal.bitten(Narwhal.new(), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh([]), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh([]), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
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

    /// What the player asks for this tick, from the keys.
    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]),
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
    if pressed?(input, [.Digit1]) then
        Some(0)
    else if pressed?(input, [.Digit2]) then
        Some(1)
    else if pressed?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

// True while a key of `keys` is held.
fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
end

// True on the tick a key of `keys` goes down. A key held down counts only
// on that first tick.
fn pressed?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys_pressed, key))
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

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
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

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    /// Whether the wave's time is up.
    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    /// The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    /// One tick. The stages run in this order: time passes, an enemy may
    /// arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    /// bite, and the narwhal gathers what is in reach.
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
    // one at its target, if its tusk points at it.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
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

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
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

/// The top row: the hearts, the wave and the sand dollars.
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

/// A bar under the wave's name. `left` is the share of the wave still to
/// come, from 1 down to 0.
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

/// The game-over screen, with the wave the narwhal reached and the best runs.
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
        screen.words("Press Enter to continue", .Small, .White, 0, -78),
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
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

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    //! assert Wave.gap_at(1) == 60
    //! assert Wave.gap_at(2) == 54
    //! assert Wave.gap_at(40) == 8
    //
    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    /// The enemy that arrives on tick `age` of the wave, if one does.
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

`Item.applied` is what an item does: Flippers swim a fifth faster, a
Spyglass aims a fifth farther, and a Shell gives two more hearts.

A thing is only worth buying if you start without enough of it. The
narwhal swam at 2.5, faster than everything, so nobody would pay for
Flippers. In `Narwhal.new`, in `narwhal.nomi`, change `speed: 2.5` to
`speed: 1.5`. A crab swims at 1.2, so now the narwhal stays only a
little ahead of one.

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

    /// The shop with its three offers, none of them sold.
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
the place of the countdown you wrote in chapter 28, and `Shopping`
carries the shop, as `Playing` carries the fight:

```nomi
// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
enum Phase
    Start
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

The drawing is long and has nothing new, so it is ready-made, with a
test of the items: press **Reset to this step** above your program, and
then **Are you sure?**. Then read `Offer.draw`, which draws one card,
faded once it is sold, and `Shop.draw`, which puts the three in a row
with the purse under them.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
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

//! assert fresh([]).phase is .Start(_)
//
fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when controls.confirm -> started(game)
        .Start(waited) -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(_) -> if controls.confirm then next_wave(game) else game
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    {..game, phase: .Playing(Fight.new(game.wave))}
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
        .Start(waited)  -> draw_start(waited)
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

// The screen you drew in chapter 4, with a line that says how to play.
fn draw_start(waited: Int) -> Picture
    [
        screen.floor(),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, risen(70, waited)),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, risen(30, waited)),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        // The narwhal is as old as the wait, so it blinks and beats its tail.
        // Its eye is shut for the first ticks: it wakes when the game runs.
        Pose.draw({..Pose.fresh(), age: waited, stroke: waited / 2})
        |> picture.scale(220%)
        |> picture.move(0, -52 + bob(waited)),

        picture.text("Press Enter to play", size: 18)
        |> picture.fill(.White),
    ]
    |> picture.group()
end

// How high a bubble is that began at `from` and has risen for `waited`
// ticks, a third of a unit a tick. Past the top of the screen, at 150, it
// comes back in at the bottom, at -80.
//! assert risen(70, 0) == 70
//! assert risen(70, 30) == 80
//! assert risen(70, 240) == -80
//
fn risen(from: Float, waited: Int) -> Float
    climbed = from + 80 + Int.to_float(waited) / 3

    climbed - Float.floor_div(climbed, 230) * 230 - 80
end

// How far the waiting narwhal floats above or below its place: up and down
// 3 units, once every 120 ticks.
//! assert bob(0) == 0
//! assert Float.equal_within?(bob(30), 3, 0.001)
//! assert Float.equal_within?(bob(60), 0, 0.001)
//
fn bob(waited: Int) -> Float
    3 * Angle.sin(Angle.turns(Int.to_float(waited) / 120))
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

test "Enter at the start screen begins wave 1 with every heart"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    game = step(fresh([]), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
end

test "without Enter the start screen stays"
    assert step(fresh([]), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh([]), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh([]),
        narwhal: Narwhal.bitten(Narwhal.new(), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh([]), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh([]), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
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

    /// What the player asks for this tick, from the keys.
    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]),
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
    if pressed?(input, [.Digit1]) then
        Some(0)
    else if pressed?(input, [.Digit2]) then
        Some(1)
    else if pressed?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

// True while a key of `keys` is held.
fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
end

// True on the tick a key of `keys` goes down. A key held down counts only
// on that first tick.
fn pressed?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys_pressed, key))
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

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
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

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    /// Whether the wave's time is up.
    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    /// The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    /// One tick. The stages run in this order: time passes, an enemy may
    /// arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    /// bite, and the narwhal gathers what is in reach.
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
    // one at its target, if its tusk points at it.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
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

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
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

/// The top row: the hearts, the wave and the sand dollars.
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

/// A bar under the wave's name. `left` is the share of the wave still to
/// come, from 1 down to 0.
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

/// The game-over screen, with the wave the narwhal reached and the best runs.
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
        screen.words("Press Enter to continue", .Small, .White, 0, -78),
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// One tick of swimming the way the player steers, kept inside the walls.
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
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

    /// The shop with its three offers, none of them sold.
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

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    //! assert Wave.gap_at(1) == 60
    //! assert Wave.gap_at(2) == 54
    //! assert Wave.gap_at(40) == 8
    //
    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    /// The enemy that arrives on tick `age` of the wave, if one does.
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

The first type in the angle brackets is what you get when it works, and
the second is the reason when it does not.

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

`Iter.get` hands back the offer at that place as an `Option`. With
none, `buy` refuses with `NoSuchOffer`. With one, it checks the other two
reasons, and only then makes the purchase. It works, but the part that
matters most sits two levels in, under the `Some` arm.

### Passing a failure up with `try`

`Option.to_result` turns an `Option` into a `Result`: `Some(offer)`
becomes `Ok(offer)`, and `None` becomes `Err` with the reason you give
it.

Given that `Result`, `buy` wants to say: if it is an `Err`, stop here and
hand the failure to whoever called `buy`. The word `try` says that:

- On `Ok`, it hands over the value inside, and the function goes on.
- On `Err`, the function stops there and hands that `Err` back to its
  caller. The failure is passed up.

`try` works only in a function that hands back a `Result`, since the
`Err` becomes its answer. In a pipeline it goes in front of the step
that can fail, as in `buy` below. Elsewhere it goes in front of a call
that can fail: `try half(n)`. Put this `buy` in `Shop`, below `open`:

```nomi
    /// The purchase of the offer in `slot`, or why the shop refuses it.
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

Add `refused` to `Shop`, below `buy`, so a refusal shows. When you are
short, the notice says by how many:

```nomi
    /// The shop after a refused buy, with a notice if money was short.
    fn refused(shop: Shop, why: Refusal) -> Shop
        case why
            .NotEnough(more) -> {..shop, notice: "You need ${more} more"}
            _                -> shop
        end
    end
```

The other reasons leave the shop as it was. Press a card's key again
after you buy it, and the shop refuses with `AlreadySold`. The notice
keeps saying what you bought.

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
so a test can name the reason it expects. Add this test to `shop.nomi`,
below the first test:

```nomi
test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new()
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end
```

Two refusals need nothing set up first, so their tests can sit above
`buy`, under its doc comment:

```nomi
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
    //
```

`assert Ok(purchase) = ...` checks that the buy worked and names what
is inside the `Ok`. If the buy is refused, the test fails on that line.
The Shell, in place 2, costs 6, so 10 sand dollars leave 4. The
Spyglass costs 10, so 8 is 2 short. The cards are in places 0, 1 and 2,
so place 3 has none.

A number key counts on the tick it goes down, so holding it down buys
one card. Add this test at the end of `main.nomi`. Its first step
presses 1, and its second holds 1 down:

```nomi
test "holding a number key buys once"
    shopping = {..fresh([]), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end
```

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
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

//! assert fresh([]).phase is .Start(_)
//
fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when controls.confirm -> started(game)
        .Start(waited) -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(shop) -> shopped(game, shop, controls)
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    {..game, phase: .Playing(Fight.new(game.wave))}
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
        .Start(waited)  -> draw_start(waited)
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

// The screen you drew in chapter 4, with a line that says how to play.
fn draw_start(waited: Int) -> Picture
    [
        screen.floor(),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, risen(70, waited)),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, risen(30, waited)),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        // The narwhal is as old as the wait, so it blinks and beats its tail.
        // Its eye is shut for the first ticks: it wakes when the game runs.
        Pose.draw({..Pose.fresh(), age: waited, stroke: waited / 2})
        |> picture.scale(220%)
        |> picture.move(0, -52 + bob(waited)),

        picture.text("Press Enter to play", size: 18)
        |> picture.fill(.White),
    ]
    |> picture.group()
end

// How high a bubble is that began at `from` and has risen for `waited`
// ticks, a third of a unit a tick. Past the top of the screen, at 150, it
// comes back in at the bottom, at -80.
//! assert risen(70, 0) == 70
//! assert risen(70, 30) == 80
//! assert risen(70, 240) == -80
//
fn risen(from: Float, waited: Int) -> Float
    climbed = from + 80 + Int.to_float(waited) / 3

    climbed - Float.floor_div(climbed, 230) * 230 - 80
end

// How far the waiting narwhal floats above or below its place: up and down
// 3 units, once every 120 ticks.
//! assert bob(0) == 0
//! assert Float.equal_within?(bob(30), 3, 0.001)
//! assert Float.equal_within?(bob(60), 0, 0.001)
//
fn bob(waited: Int) -> Float
    3 * Angle.sin(Angle.turns(Int.to_float(waited) / 120))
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

test "Enter at the start screen begins wave 1 with every heart"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    game = step(fresh([]), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
end

test "without Enter the start screen stays"
    assert step(fresh([]), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh([]), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh([]),
        narwhal: Narwhal.bitten(Narwhal.new(), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh([]), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh([]), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh([]), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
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

    /// What the player asks for this tick, from the keys.
    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]),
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
    if pressed?(input, [.Digit1]) then
        Some(0)
    else if pressed?(input, [.Digit2]) then
        Some(1)
    else if pressed?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

// True while a key of `keys` is held.
fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
end

// True on the tick a key of `keys` goes down. A key held down counts only
// on that first tick.
fn pressed?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys_pressed, key))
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

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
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

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    /// Whether the wave's time is up.
    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    /// The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    /// One tick. The stages run in this order: time passes, an enemy may
    /// arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    /// bite, and the narwhal gathers what is in reach.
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
    // one at its target, if its tusk points at it.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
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

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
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

/// The top row: the hearts, the wave and the sand dollars.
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

/// A bar under the wave's name. `left` is the share of the wave still to
/// come, from 1 down to 0.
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

/// The game-over screen, with the wave the narwhal reached and the best runs.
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
        screen.words("Press Enter to continue", .Small, .White, 0, -78),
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// One tick of swimming the way the player steers, kept inside the walls.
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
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

    /// The shop with its three offers, none of them sold.
    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
    //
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

    /// The shop after a refused buy, with a notice if money was short.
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

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    //! assert Wave.gap_at(1) == 60
    //! assert Wave.gap_at(2) == 54
    //! assert Wave.gap_at(40) == 8
    //
    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    /// The enemy that arrives on tick `age` of the wave, if one does.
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
4. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    shop.Shop
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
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

//! assert fresh([]).phase is .Start(_)
//
fn fresh(runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        narwhal: Narwhal.new(),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when controls.confirm -> started(game)
        .Start(waited) -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game)
        .Playing(fight) -> fought(game, fight, controls)
        .Shopping(shop) -> shopped(game, shop, controls)
        .Over -> if controls.confirm then fresh(game.runs) else game
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    {..game, phase: .Playing(Fight.new(game.wave))}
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
        .Start(waited)  -> draw_start(waited)
        .Playing(fight) -> draw_playing(game, fight)
        .Shopping(shop) -> draw_shopping(game, shop)
        .Over           -> draw_over(game)
    end
end

// The screen you drew in chapter 4, with a line that says how to play.
fn draw_start(waited: Int) -> Picture
    [
        screen.floor(),

        picture.rectangle(400, 70)
        |> picture.fill(.Rgb((214, 190, 140)))
        |> picture.move(0, -115),

        picture.circle(10)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(-130, risen(70, waited)),

        picture.circle(6)
        |> picture.fill(.Rgb((90, 140, 180)))
        |> picture.move(150, risen(30, waited)),

        picture.text("Tusk", size: 84, weight: .Bold)
        |> picture.fill(.Rgb((240, 225, 190)))
        |> picture.move(0, 50),

        // The narwhal is as old as the wait, so it blinks and beats its tail.
        // Its eye is shut for the first ticks: it wakes when the game runs.
        Pose.draw({..Pose.fresh(), age: waited, stroke: waited / 2})
        |> picture.scale(220%)
        |> picture.move(0, -52 + bob(waited)),

        picture.text("Press Enter to play", size: 18)
        |> picture.fill(.White),
    ]
    |> picture.group()
end

// How high a bubble is that began at `from` and has risen for `waited`
// ticks, a third of a unit a tick. Past the top of the screen, at 150, it
// comes back in at the bottom, at -80.
//! assert risen(70, 0) == 70
//! assert risen(70, 30) == 80
//! assert risen(70, 240) == -80
//
fn risen(from: Float, waited: Int) -> Float
    climbed = from + 80 + Int.to_float(waited) / 3

    climbed - Float.floor_div(climbed, 230) * 230 - 80
end

// How far the waiting narwhal floats above or below its place: up and down
// 3 units, once every 120 ticks.
//! assert bob(0) == 0
//! assert Float.equal_within?(bob(30), 3, 0.001)
//! assert Float.equal_within?(bob(60), 0, 0.001)
//
fn bob(waited: Int) -> Float
    3 * Angle.sin(Angle.turns(Int.to_float(waited) / 120))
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

test "Enter at the start screen begins wave 1 with every heart"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    game = step(fresh([]), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
end

test "without Enter the start screen stays"
    assert step(fresh([]), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh([]), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh([]),
        narwhal: Narwhal.bitten(Narwhal.new(), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new().health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh([]), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh([]), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh([]), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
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

    /// What the player asks for this tick, from the keys.
    fn read(input: Input) -> Controls
        Controls{
            across:  axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]),
            up:      axis(input, [.ArrowUp, .W], [.ArrowDown, .S]),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]),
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
    if pressed?(input, [.Digit1]) then
        Some(0)
    else if pressed?(input, [.Digit2]) then
        Some(1)
    else if pressed?(input, [.Digit3]) then
        Some(2)
    else
        None
    end
end

// True while a key of `keys` is held.
fn down?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys, key))
end

// True on the tick a key of `keys` goes down. A key held down counts only
// on that first tick.
fn pressed?(input: Input, keys: List<Key>) -> Bool
    Iter.any_match?(keys, fn key -> Set.contains?(input.keys_pressed, key))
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

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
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

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shot: None, drops: [], age: 0}
    end

    /// Whether the wave's time is up.
    fn done?(fight: Fight) -> Bool
        fight.age >= fight.wave.length
    end

    /// The share of the wave still to come, from 1 down to 0.
    fn time_left(fight: Fight) -> Float
        1 - Int.to_float(fight.age) / Int.to_float(fight.wave.length)
    end

    /// One tick. The stages run in this order: time passes, an enemy may
    /// arrive, the enemies advance, the narwhal fires, the shot lands, enemies
    /// bite, and the narwhal gathers what is in reach.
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
    // one at its target, if its tusk points at it.
    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        case fight.shot
            Some(shot) ->
                moved = Shot.moved(shot)

                {..fight, shot: if Shot.spent?(moved) then None else Some(moved)}

            None ->
                aimed =
                    Narwhal.target(narwhal, fight.enemies)
                    |> Option.filter(fn enemy -> Narwhal.aimed_at?(narwhal, enemy.place))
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

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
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

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new()
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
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

/// The top row: the hearts, the wave and the sand dollars.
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

/// A bar under the wave's name. `left` is the share of the wave still to
/// come, from 1 down to 0.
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

/// The game-over screen, with the wave the narwhal reached and the best runs.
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
        screen.words("Press Enter to continue", .Small, .White, 0, -78),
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

    /// A narwhal in the middle of the arena, as a game starts.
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

    /// One tick of swimming the way the player steers, kept inside the walls.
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
            Some(enemy) when Place.distance(enemy.place, narwhal.place) < narwhal.range ->
                Some(enemy)

            _ ->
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

    /// The shop with its three offers, none of them sold.
    fn open() -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .Shell]

        offers =
            shelf
            |> Iter.map(fn item -> Offer{item:, sold: False})
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(), 99) is Err(.NoSuchOffer)
    //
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

    /// The shop after a refused buy, with a notice if money was short.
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

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
        }
    end

    //! assert Wave.gap_at(1) == 60
    //! assert Wave.gap_at(2) == 54
    //! assert Wave.gap_at(40) == 8
    //
    fn gap_at(number: Int) -> Int
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks))
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<Int>
        case number
            1             -> None
            n when n < 5  -> Some(6)
            n when n < 8  -> Some(5)
            n when n < 11 -> Some(4)
            _             -> Some(3)
        end
    end

    /// The enemy that arrives on tick `age` of the wave, if one does.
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

`quarter(12)` halves twice, to 3. `quarter(10)` halves to 5, and
`half(5)` is an `Err`, which `quarter` hands back. `quarter(7)` stops at
its first line: the `try` passes `half(7)`'s `Err` up. `[4, 8]` has
nothing at place 5, so the last line is an `Err`.

## Your turn

### How many more

`sell` should say how many more sand dollars are needed when too few are
paid. It says a number below zero. Fix it until all three tests pass.

```nomi-run lesson
enum Refusal
    AlreadySold
    NotEnough Int
end

// A card costs `price`. The shop sells it when it is not sold already and
// enough is paid, and hands back the sand dollars left.
fn sell(sold: Bool, price: Int, paid: Int) -> Result<Int, Refusal>
    if sold then
        Err(.AlreadySold)
    else if paid < price then
        Err(.NotEnough(paid - price))
    else
        Ok(paid - price)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "enough is paid"
    assert sell(False, 6, 8) == Ok(2)
end

test "three short"
    assert sell(False, 6, 3) is Err(.NotEnough(3))
end

test "sold already"
    assert sell(True, 6, 8) is Err(.AlreadySold)
end
```

```nomi-hint
Which test fails? 3 is paid for a card that costs 6. How many more are needed?
```

```nomi-hint
The number in NotEnough is the price minus what was paid: price - paid.
```

```nomi-solution
enum Refusal
    AlreadySold
    NotEnough Int
end

// A card costs `price`. The shop sells it when it is not sold already and
// enough is paid, and hands back the sand dollars left.
fn sell(sold: Bool, price: Int, paid: Int) -> Result<Int, Refusal>
    if sold then
        Err(.AlreadySold)
    else if paid < price then
        Err(.NotEnough(price - paid))
    else
        Ok(paid - price)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "enough is paid"
    assert sell(False, 6, 8) == Ok(2)
end

test "three short"
    assert sell(False, 6, 3) is Err(.NotEnough(3))
end

test "sold already"
    assert sell(True, 6, 8) is Err(.AlreadySold)
end
```

### The wrong reason

A shop can keep a card back until a later wave. `offer` should refuse a
card the shop does not have with `NoSuchCard`. It says the card is 0
waves too early. `Iter.find` hands back the first item its function says
`True` to, as an `Option`. Fix `offer` until all three tests pass.

```nomi-run lesson
struct Card
    name: String
    wave: Int
end

enum Refusal
    NoSuchCard
    TooEarly Int
end

// Whether the card called `name` is for sale in wave `wave`. A card for a
// later wave is refused, with how many waves are still to go.
fn offer(cards: List<Card>, name: String, wave: Int) -> Result<String, Refusal>
    card =
        Iter.find(cards, fn card -> card.name == name)
        |> try Option.to_result(Refusal.TooEarly(0))

    if wave < card.wave then
        Err(.TooEarly(card.wave - wave))
    else
        Ok("The ${card.name} is for sale")
    end
end

// The checks below run when you press Check. You don't need to change them.
test "for sale"
    cards = [Card{name: "Shell", wave: 1}]

    assert offer(cards, "Shell", 2) == Ok("The Shell is for sale")
end

test "too early"
    cards = [Card{name: "Spyglass", wave: 4}]

    assert offer(cards, "Spyglass", 2) is Err(.TooEarly(2))
end

test "no such card"
    cards = [Card{name: "Shell", wave: 1}]

    assert offer(cards, "Anchor", 2) is Err(.NoSuchCard)
end
```

```nomi-hint
Which reason does Option.to_result give when Iter.find finds no card?
```

```nomi-hint
Change Refusal.TooEarly(0) to Refusal.NoSuchCard.
```

```nomi-solution
struct Card
    name: String
    wave: Int
end

enum Refusal
    NoSuchCard
    TooEarly Int
end

// Whether the card called `name` is for sale in wave `wave`. A card for a
// later wave is refused, with how many waves are still to go.
fn offer(cards: List<Card>, name: String, wave: Int) -> Result<String, Refusal>
    card =
        Iter.find(cards, fn card -> card.name == name)
        |> try Option.to_result(Refusal.NoSuchCard)

    if wave < card.wave then
        Err(.TooEarly(card.wave - wave))
    else
        Ok("The ${card.name} is for sale")
    end
end

// The checks below run when you press Check. You don't need to change them.
test "for sale"
    cards = [Card{name: "Shell", wave: 1}]

    assert offer(cards, "Shell", 2) == Ok("The Shell is for sale")
end

test "too early"
    cards = [Card{name: "Spyglass", wave: 4}]

    assert offer(cards, "Spyglass", 2) is Err(.TooEarly(2))
end

test "no such card"
    cards = [Card{name: "Shell", wave: 1}]

    assert offer(cards, "Anchor", 2) is Err(.NoSuchCard)
end
```

### Two cards

`both` should hand back what two cards cost together, or the reason
either is refused. `Result.with_default` takes the value out of an `Ok`,
and gives the number you pass for an `Err`, so when the first card is
refused, `both` counts it as 0. Fix it until all three tests pass.

```nomi-run lesson
struct Card
    name:  String
    wave:  Int
    price: Int
end

enum Refusal
    NoSuchCard
    TooEarly Int
end

// What the card called `name` costs in wave `wave`.
fn price(cards: List<Card>, name: String, wave: Int) -> Result<Int, Refusal>
    card =
        Iter.find(cards, fn card -> card.name == name)
        |> try Option.to_result(Refusal.NoSuchCard)

    if wave < card.wave then
        Err(.TooEarly(card.wave - wave))
    else
        Ok(card.price)
    end
end

// What two cards cost together, or the reason one of them is refused.
fn both(cards: List<Card>, first: String, second: String, wave: Int) -> Result<Int, Refusal>
    one = Result.with_default(price(cards, first, wave), 0)
    two = try price(cards, second, wave)

    Ok(one + two)
end

// The checks below run when you press Check. You don't need to change them.
test "both cards"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Shell", "Spyglass", 5) == Ok(16)
end

test "the second card is refused"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Shell", "Spyglass", 2) is Err(.TooEarly(2))
end

test "the first card is refused"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Spyglass", "Shell", 2) is Err(.TooEarly(2))
end
```

```nomi-hint
Result.with_default turns an Err into 0. The second card's line passes its refusal up instead. How?
```

```nomi-hint
Change the first line of both to one = try price(cards, first, wave).
```

```nomi-solution
struct Card
    name:  String
    wave:  Int
    price: Int
end

enum Refusal
    NoSuchCard
    TooEarly Int
end

// What the card called `name` costs in wave `wave`.
fn price(cards: List<Card>, name: String, wave: Int) -> Result<Int, Refusal>
    card =
        Iter.find(cards, fn card -> card.name == name)
        |> try Option.to_result(Refusal.NoSuchCard)

    if wave < card.wave then
        Err(.TooEarly(card.wave - wave))
    else
        Ok(card.price)
    end
end

// What two cards cost together, or the reason one of them is refused.
fn both(cards: List<Card>, first: String, second: String, wave: Int) -> Result<Int, Refusal>
    one = try price(cards, first, wave)
    two = try price(cards, second, wave)

    Ok(one + two)
end

// The checks below run when you press Check. You don't need to change them.
test "both cards"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Shell", "Spyglass", 5) == Ok(16)
end

test "the second card is refused"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Shell", "Spyglass", 2) is Err(.TooEarly(2))
end

test "the first card is refused"
    cards = [Card{name: "Shell", wave: 1, price: 6}, Card{name: "Spyglass", wave: 4, price: 10}]

    assert both(cards, "Spyglass", "Shell", 2) is Err(.TooEarly(2))
end
```

## What you learned

The game gained a shop between waves, which says why when it refuses.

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

Next: [A file of settings](/book/a-file-of-settings/), where the game's
numbers, such as the narwhal's hearts and speed, come from a file you can
edit, and reading a file can fail.
