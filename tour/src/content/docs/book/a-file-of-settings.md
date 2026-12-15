---
title: "30. A file of settings"
description: "Learn Programming with Nomi, chapter 30: read the game's numbers from a file, cut its text into lines and words, give each way the file can be wrong a name, and fall back on the built-in numbers."
---

The narwhal's hearts, speed and range are numbers written in the code. In
this chapter they move to a file, `tusk.txt`, which a player can change
without reading any code. Anything can be in a file, so reading it gives
a `Result`, and each way the file can be wrong gets a name.

Start with the game you finished in chapter 29, with one more tab,
`settings.nomi`, which holds only its first line for now. Press **Play**,
click the picture and play a wave. The narwhal starts with five hearts.

```nomi-run build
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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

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
<!-- expect
ok a new game waits at the start screen
ok Enter at the start screen begins wave 1 with every heart
ok without Enter the start screen stays
ok an Enter held down from before does not start the game
ok Enter at game over goes back to the start screen
ok an Enter still held after game over leaves the start screen waiting
ok holding a number key buys once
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
ok the shop offers three things
ok buying takes the price, marks the offer sold and changes the narwhal
ok the shop says how much more is needed
ok there is no fourth offer
ok each item changes one thing about the narwhal
ok enemies arrive sooner each wave, and never sooner than every 8 ticks
ok the first wave has no sharks
ok an enemy arrives when the gap says so
ok every sixth newcomer of wave 2 is a shark
ok every arriving enemy starts outside the arena
test result: ok. 47 passed, 0 failed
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

## The numbers in one place

Three of the narwhal's numbers are ones a player might want to change:
its hearts, its speed and its range. They sit in `Narwhal.new`. First,
put them together in a struct of their own. Open `settings.nomi` and add
this under its first line:

```nomi
struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end
end
```

`built_in` hands back the numbers the game has always had. The game will
use them when there is no file, and when the file is wrong.

`Narwhal.new` takes its numbers from the settings. In `narwhal.nomi`, add
`settings.Settings` to the import. Change the first line of `new`, and
three of its fields:

```nomi
    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
```

```nomi
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
```

The game keeps its settings for the run after a game over. In `main.nomi`, add `settings.Settings` to the
import. `Game` gets a `settings` field, and `fresh` takes the settings to
start with:

```nomi
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end
```

```nomi
//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
        dollars: 0,
        wave:    first,
        phase:   .Start(0),
        runs:,
    }
end
```

`main` now starts the game with `fresh(Settings.built_in(), [])`, and the
`.Over` arm of `step` goes back to the start screen with
`fresh(game.settings, game.runs)`.

In the tests of `main.nomi`, `narwhal.nomi`, `enemies.nomi`, `fight.nomi`
and `shop.nomi`, each `Narwhal.new()` becomes
`Narwhal.new(Settings.built_in())`, and each `fresh([])` becomes
`fresh(Settings.built_in(), [])`, so the tests use the built-in numbers
whatever `tusk.txt` says. The last three files import
`settings.Settings` too. Nomi points at each call you miss.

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
    settings.Settings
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
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end

fn main()
    canvas.run(fresh(Settings.built_in(), []), step, scene)
end

//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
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
        .Over -> if controls.confirm then fresh(game.settings, game.runs) else game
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
    game = step(fresh(Settings.built_in(), []), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), []), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), []), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), []),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh(Settings.built_in(), []), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh(Settings.built_in(), []), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new(Settings.built_in())
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new(Settings.built_in())
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new(Settings.built_in())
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
    settings.Settings
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float
    pickup: Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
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
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

    far = Narwhal.steered({..Narwhal.new(Settings.built_in()), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new(Settings.built_in())

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
end

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
    settings.Settings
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
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(Settings.built_in()), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(Settings.built_in()), 99) is Err(.NoSuchOffer)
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
    narwhal = Narwhal.new(Settings.built_in())
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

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

Press **Play**. The game plays as before.

## Reading a file

### Outside the program

Nomi checks your code before it runs. A file is read while the program
runs, and a player may have typed anything in it, or deleted it. So
reading a file can fail, and `fs.read_text` hands back a `Result`, as `Shop.buy`
does: `Ok` with the file's text, or `Err` with what went wrong.

This program has a file of its own, in its second tab, `tusk.txt`:

```nomi-run
// FILE: main.nomi
import std::fs

fn main()
    dbg fs.read_text("tusk.txt")
    dbg fs.read_text("tusk.text")
    dbg lines_of("tusk.txt")
end

// The lines of the file at `path`, or none when it cannot be read.
fn lines_of(path: String) -> List<String>
    case fs.read_text(path)
        Ok(text) -> String.lines(text)
        Err(_)   -> []
    end
end

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```
<!-- expect
dbg line 4: fs.read_text("tusk.txt") = Ok("hearts 5\nspeed 1.5\nrange 110\n")
dbg line 5: fs.read_text("tusk.text") = Err(NotFound{path: "tusk.text"})
dbg line 6: lines_of("tusk.txt") = ["hearts 5", "speed 1.5", "range 110"]
-->

- `std::fs` is Nomi's file for reading and writing files.
- The first line reads `tusk.txt`. Its text comes in an `Ok`. `\n` is how
  `dbg` shows the end of a line.
- The second asks for `tusk.text`, which is not there. The `Err` says
  `NotFound`, and which path.
- `String.lines` cuts a text into its lines, as `String.words` cuts it
  into words. The ends of the lines are gone.

`lines_of` has a flaw: a missing file and an empty one both give no
lines, and nobody learns why. The game will give each way the file can
be wrong a name.

### A line, cut in two

A line of `tusk.txt` is a name and a number, as in `speed 1.5`.
`String.words` cuts it into a list of two words, and a `case` can ask
what shape that list has:

```nomi-run
fn main()
    dbg String.words("speed 1.5")
    dbg described("speed 1.5")
    dbg described("   ")
    dbg described("speed")
    dbg described("speed is 1.5")
end

fn described(line: String) -> String
    case String.words(line)
        []           -> "an empty line"
        [name, text] -> "${name} is set to ${text}"
        _            -> "not a name and a number"
    end
end
```
<!-- expect
dbg line 2: String.words("speed 1.5") = ["speed", "1.5"]
dbg line 3: described("speed 1.5") = "speed is set to 1.5"
dbg line 4: described("   ") = "an empty line"
dbg line 5: described("speed") = "not a name and a number"
dbg line 6: described("speed is 1.5") = "not a name and a number"
-->

The arms of this `case` are **list patterns**. `[]` matches a list with
no items. `[name, text]` matches a list of exactly two items and names
them. Any other list goes to `_`. A list pattern can hold a
value too: `["speed", text]` matches only two words whose first is
`speed`.

## What can be wrong

### A name for each problem

Here is each way `tusk.txt` can be wrong, as an enum. Add it to
`settings.nomi`, below `Settings`:

```nomi
enum Problem
    NoFile
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
    NoHearts

    /// The problem, in a sentence for the player.
    fn words(problem: Problem) -> String
        case problem
            .NoFile                   -> "There is no tusk.txt."
            .NoSuchSetting(name)      -> "tusk.txt has no setting called ${name}."
            .NotANameAndANumber(line) -> "tusk.txt: `${line}` is not a name and a number."
            .NotANumber(line)         -> "tusk.txt: `${line}` does not end in a number."
            .NoHearts                 -> "tusk.txt: a narwhal needs at least 1 heart."
        end
    end
end
```

`NoSuchSetting` carries the name the game does not know, such as `sped`.
The two kinds about a line carry the line. `words` uses what each kind
carries, so the player reads which line is wrong.

### One line

A number in a file is text. `String.to_int` turns text into an `Int`,
and `String.to_float` turns it into a `Float`. Each hands back an
`Option`, since the text may not be a number, and `Option.to_result`
turns its `None` into a problem with a name. Add these two functions at
the end of `settings.nomi`:

```nomi
fn number(text: String, line: String) -> Result<Float, Problem>
    String.to_float(text) |> Option.to_result(Problem.NotANumber(line))
end

/// The number of hearts in `text`, or the problem with `line`.
fn hearts(text: String, line: String) -> Result<Int, Problem>
    count = String.to_int(text) |> try Option.to_result(Problem.NotANumber(line))

    if count < 1 then Err(.NoHearts) else Ok(count)
end
```

`hearts` puts `try` in front of the step, as `Shop.buy` does: a problem
goes back at once, and the last line does not run. A count below 1 is a
problem of its own.

Now `changed`, which applies one line to the settings. Add it to
`Settings`, below `built_in`:

```nomi
    // A line is a name and a number, as in `speed 1.5`. An empty line
    // changes nothing.
    fn changed(settings: Settings, line: String) -> Result<Settings, Problem>
        case String.words(line)
            []               -> Ok(settings)
            ["hearts", text] -> Ok({..settings, hearts: try hearts(text, line)})
            ["speed", text]  -> Ok({..settings, speed: try number(text, line)})
            ["range", text]  -> Ok({..settings, range: try number(text, line)})
            [name, _]        -> Err(.NoSuchSetting(name))
            _                -> Err(.NotANameAndANumber(line))
        end
    end
```

- `[]` is an empty line. It changes nothing, so a player may leave blank
  lines in the file.
- `["hearts", text]` matches `hearts 3`. `try hearts(text, line)` is the
  count, or the problem, which `try` hands back from `changed`.
- `[name, _]` comes after the three names the game knows, so it matches
  two words whose first word is none of them, such as `sped 2`.
- `_` is the rest: one word, or three or more.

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
    settings.Settings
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
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end

fn main()
    canvas.run(fresh(Settings.built_in(), []), step, scene)
end

//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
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
        .Over -> if controls.confirm then fresh(game.settings, game.runs) else game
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
    game = step(fresh(Settings.built_in(), []), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), []), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), []), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), []),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh(Settings.built_in(), []), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh(Settings.built_in(), []), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new(Settings.built_in())
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new(Settings.built_in())
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new(Settings.built_in())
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
    settings.Settings
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float
    pickup: Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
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
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

    far = Narwhal.steered({..Narwhal.new(Settings.built_in()), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new(Settings.built_in())

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
end

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end

    // A line is a name and a number, as in `speed 1.5`. An empty line
    // changes nothing.
    fn changed(settings: Settings, line: String) -> Result<Settings, Problem>
        case String.words(line)
            []               -> Ok(settings)
            ["hearts", text] -> Ok({..settings, hearts: try hearts(text, line)})
            ["speed", text]  -> Ok({..settings, speed: try number(text, line)})
            ["range", text]  -> Ok({..settings, range: try number(text, line)})
            [name, _]        -> Err(.NoSuchSetting(name))
            _                -> Err(.NotANameAndANumber(line))
        end
    end
end

enum Problem
    NoFile
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
    NoHearts

    /// The problem, in a sentence for the player.
    fn words(problem: Problem) -> String
        case problem
            .NoFile                   -> "There is no tusk.txt."
            .NoSuchSetting(name)      -> "tusk.txt has no setting called ${name}."
            .NotANameAndANumber(line) -> "tusk.txt: `${line}` is not a name and a number."
            .NotANumber(line)         -> "tusk.txt: `${line}` does not end in a number."
            .NoHearts                 -> "tusk.txt: a narwhal needs at least 1 heart."
        end
    end
end

fn number(text: String, line: String) -> Result<Float, Problem>
    String.to_float(text) |> Option.to_result(Problem.NotANumber(line))
end

/// The number of hearts in `text`, or the problem with `line`.
fn hearts(text: String, line: String) -> Result<Int, Problem>
    count = String.to_int(text) |> try Option.to_result(Problem.NotANumber(line))

    if count < 1 then Err(.NoHearts) else Ok(count)
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
    settings.Settings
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
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(Settings.built_in()), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(Settings.built_in()), 99) is Err(.NoSuchOffer)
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
    narwhal = Narwhal.new(Settings.built_in())
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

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

Nothing calls `changed` yet, so the game plays as before.

## Every line

`changed` applies one line, and the file has several. Each line starts
from the settings the line before it left. `Iter.reduce_ok` does this.
It starts from a value and calls a function with that value and the
first item, then with the answer and the second item, and so on to the
end. The function hands back a `Result`, and `reduce_ok` stops at the
first `Err` and hands it back. With no problem, it hands back the last
answer in an `Ok`.

Add `import std::fs` under the first line of `settings.nomi`, and add
`load` and `read` to `Settings`, below `built_in`:

```nomi
    /// The settings in tusk.txt, or the reason they could not be used.
    fn load() -> Result<Settings, Problem>
        case fs.read_text("tusk.txt")
            Ok(text) -> Settings.read(text)
            Err(_)   -> Err(.NoFile)
        end
    end

    // Each line changes one of the built-in settings. The first line that
    // cannot be used ends the reading with its problem.
    //! assert Settings.read("") == Ok(Settings.built_in())
    //! assert Settings.read("speed fast") is Err(.NotANumber("speed fast"))
    //! assert Settings.read("size 3") is Err(.NoSuchSetting("size"))
    //! assert Settings.read("speed") is Err(.NotANameAndANumber("speed"))
    //! assert Settings.read("hearts 0") is Err(.NoHearts)
    //! assert Settings.read("speed fast\nsize 3") is Err(.NotANumber(_))
    //
    fn read(text: String) -> Result<Settings, Problem>
        text
        |> String.lines()
        |> Iter.reduce_ok(Settings.built_in(), Settings.changed)
    end
```

- `read` starts from the built-in settings, and each line changes them.
  A file that names only `hearts` leaves the speed and range as they
  were.
- `load` reads the file and hands its text to `read`. Without a file,
  the answer is `.NoFile`: the player needs only to know that the game
  found no `tusk.txt`.

The tests of `read` hand it a text in place of a file, so they need no
file at all. Those that ask one thing of one text are the `//!` lines
above `read`. `\n` in a text is the end of a line, and in the last one,
the problem is the first bad line's. One test reads three settings back
from one text and checks each, so it goes at the end of `settings.nomi`:

```nomi
test "the file's lines change the built-in settings"
    assert Ok(settings) = Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end
```

Its text has three lines, the second empty.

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
    settings.Settings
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
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end

fn main()
    canvas.run(fresh(Settings.built_in(), []), step, scene)
end

//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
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
        .Over -> if controls.confirm then fresh(game.settings, game.runs) else game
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
    game = step(fresh(Settings.built_in(), []), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), []), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), []), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), []),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh(Settings.built_in(), []), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh(Settings.built_in(), []), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new(Settings.built_in())
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new(Settings.built_in())
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new(Settings.built_in())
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
    settings.Settings
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float
    pickup: Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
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
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

    far = Narwhal.steered({..Narwhal.new(Settings.built_in()), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new(Settings.built_in())

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
end

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

import std::fs

struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end

    /// The settings in tusk.txt, or the reason they could not be used.
    fn load() -> Result<Settings, Problem>
        case fs.read_text("tusk.txt")
            Ok(text) -> Settings.read(text)
            Err(_)   -> Err(.NoFile)
        end
    end

    // Each line changes one of the built-in settings. The first line that
    // cannot be used ends the reading with its problem.
    //! assert Settings.read("") == Ok(Settings.built_in())
    //! assert Settings.read("speed fast") is Err(.NotANumber("speed fast"))
    //! assert Settings.read("size 3") is Err(.NoSuchSetting("size"))
    //! assert Settings.read("speed") is Err(.NotANameAndANumber("speed"))
    //! assert Settings.read("hearts 0") is Err(.NoHearts)
    //! assert Settings.read("speed fast\nsize 3") is Err(.NotANumber(_))
    //
    fn read(text: String) -> Result<Settings, Problem>
        text
        |> String.lines()
        |> Iter.reduce_ok(Settings.built_in(), Settings.changed)
    end

    // A line is a name and a number, as in `speed 1.5`. An empty line
    // changes nothing.
    fn changed(settings: Settings, line: String) -> Result<Settings, Problem>
        case String.words(line)
            []               -> Ok(settings)
            ["hearts", text] -> Ok({..settings, hearts: try hearts(text, line)})
            ["speed", text]  -> Ok({..settings, speed: try number(text, line)})
            ["range", text]  -> Ok({..settings, range: try number(text, line)})
            [name, _]        -> Err(.NoSuchSetting(name))
            _                -> Err(.NotANameAndANumber(line))
        end
    end
end

enum Problem
    NoFile
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
    NoHearts

    /// The problem, in a sentence for the player.
    fn words(problem: Problem) -> String
        case problem
            .NoFile                   -> "There is no tusk.txt."
            .NoSuchSetting(name)      -> "tusk.txt has no setting called ${name}."
            .NotANameAndANumber(line) -> "tusk.txt: `${line}` is not a name and a number."
            .NotANumber(line)         -> "tusk.txt: `${line}` does not end in a number."
            .NoHearts                 -> "tusk.txt: a narwhal needs at least 1 heart."
        end
    end
end

fn number(text: String, line: String) -> Result<Float, Problem>
    String.to_float(text) |> Option.to_result(Problem.NotANumber(line))
end

/// The number of hearts in `text`, or the problem with `line`.
fn hearts(text: String, line: String) -> Result<Int, Problem>
    count = String.to_int(text) |> try Option.to_result(Problem.NotANumber(line))

    if count < 1 then Err(.NoHearts) else Ok(count)
end

test "the file's lines change the built-in settings"
    assert Ok(settings) = Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
    settings.Settings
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
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(Settings.built_in()), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(Settings.built_in()), 99) is Err(.NoSuchOffer)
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
    narwhal = Narwhal.new(Settings.built_in())
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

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

Press **Play**. In the output, the four new tests pass.

## When the file is wrong

`main` decides what a problem means for the game. It could pass the
problem up with `try`, but nothing is above `main`: the program would
stop with an error, and nobody would play. So `main` handles the `Err`:
it prints the problem in words and plays with the built-in numbers.

In `main.nomi`, add `std::io` to the import, and change
`settings.Settings` to `settings.{Problem, Settings}`. Change `main` to
this:

```nomi
fn main()
    settings =
        case Settings.load()
            Ok(settings) ->
                settings

            Err(problem) ->
                io.print("${Problem.words(problem)} Using the built-in numbers.")
                Settings.built_in()
        end

    canvas.run(fresh(settings, []), step, scene)
end
```

The `Err` arm prints, and its last line, `Settings.built_in()`, is its
answer. Both arms hand back a `Settings`, so `settings` is the file's
numbers or the built-in ones.

<!-- edit here -->

```nomi-step
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::io
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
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
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end

fn main()
    settings =
        case Settings.load()
            Ok(settings) ->
                settings

            Err(problem) ->
                io.print("${Problem.words(problem)} Using the built-in numbers.")
                Settings.built_in()
        end

    canvas.run(fresh(settings, []), step, scene)
end

//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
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
        .Over -> if controls.confirm then fresh(game.settings, game.runs) else game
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
    game = step(fresh(Settings.built_in(), []), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), []), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), []), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), []),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh(Settings.built_in(), []), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh(Settings.built_in(), []), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new(Settings.built_in())
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new(Settings.built_in())
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new(Settings.built_in())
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
    settings.Settings
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float
    pickup: Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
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
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

    far = Narwhal.steered({..Narwhal.new(Settings.built_in()), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new(Settings.built_in())

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
end

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

import std::fs

struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end

    /// The settings in tusk.txt, or the reason they could not be used.
    fn load() -> Result<Settings, Problem>
        case fs.read_text("tusk.txt")
            Ok(text) -> Settings.read(text)
            Err(_)   -> Err(.NoFile)
        end
    end

    // Each line changes one of the built-in settings. The first line that
    // cannot be used ends the reading with its problem.
    //! assert Settings.read("") == Ok(Settings.built_in())
    //! assert Settings.read("speed fast") is Err(.NotANumber("speed fast"))
    //! assert Settings.read("size 3") is Err(.NoSuchSetting("size"))
    //! assert Settings.read("speed") is Err(.NotANameAndANumber("speed"))
    //! assert Settings.read("hearts 0") is Err(.NoHearts)
    //! assert Settings.read("speed fast\nsize 3") is Err(.NotANumber(_))
    //
    fn read(text: String) -> Result<Settings, Problem>
        text
        |> String.lines()
        |> Iter.reduce_ok(Settings.built_in(), Settings.changed)
    end

    // A line is a name and a number, as in `speed 1.5`. An empty line
    // changes nothing.
    fn changed(settings: Settings, line: String) -> Result<Settings, Problem>
        case String.words(line)
            []               -> Ok(settings)
            ["hearts", text] -> Ok({..settings, hearts: try hearts(text, line)})
            ["speed", text]  -> Ok({..settings, speed: try number(text, line)})
            ["range", text]  -> Ok({..settings, range: try number(text, line)})
            [name, _]        -> Err(.NoSuchSetting(name))
            _                -> Err(.NotANameAndANumber(line))
        end
    end
end

enum Problem
    NoFile
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
    NoHearts

    /// The problem, in a sentence for the player.
    fn words(problem: Problem) -> String
        case problem
            .NoFile                   -> "There is no tusk.txt."
            .NoSuchSetting(name)      -> "tusk.txt has no setting called ${name}."
            .NotANameAndANumber(line) -> "tusk.txt: `${line}` is not a name and a number."
            .NotANumber(line)         -> "tusk.txt: `${line}` does not end in a number."
            .NoHearts                 -> "tusk.txt: a narwhal needs at least 1 heart."
        end
    end
end

fn number(text: String, line: String) -> Result<Float, Problem>
    String.to_float(text) |> Option.to_result(Problem.NotANumber(line))
end

/// The number of hearts in `text`, or the problem with `line`.
fn hearts(text: String, line: String) -> Result<Int, Problem>
    count = String.to_int(text) |> try Option.to_result(Problem.NotANumber(line))

    if count < 1 then Err(.NoHearts) else Ok(count)
end

test "the file's lines change the built-in settings"
    assert Ok(settings) = Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
    settings.Settings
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
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(Settings.built_in()), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(Settings.built_in()), 99) is Err(.NoSuchOffer)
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
    narwhal = Narwhal.new(Settings.built_in())
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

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

Press **Play**. The output says
`There is no tusk.txt. Using the built-in numbers.` Your program has no
`tusk.txt` beside it, so `load` hands back `Err(.NoFile)`, and the
narwhal has its five hearts.

## The game with its file

Here is the same game with `tusk.txt` as its last tab. Press **Play**.
The file is right, so the output prints no problem, and the game plays
with the file's numbers.

```nomi-run
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::io
    std::picture.{self, Picture}
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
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
    settings: Settings
    narwhal:  Narwhal
    dollars:  Int
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
end

fn main()
    settings =
        case Settings.load()
            Ok(settings) ->
                settings

            Err(problem) ->
                io.print("${Problem.words(problem)} Using the built-in numbers.")
                Settings.built_in()
        end

    canvas.run(fresh(settings, []), step, scene)
end

//! assert fresh(Settings.built_in(), []).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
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
        .Over -> if controls.confirm then fresh(game.settings, game.runs) else game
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
    game = step(fresh(Settings.built_in(), []), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), []), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), []), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), []),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over,
        runs:    [hud.Run{wave: 3, dollars: 12}],
    }

    game = step(over, {..canvas.idle, keys_pressed: [.Enter]})

    assert game.phase is .Start(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
    assert game.runs is [hud.Run{wave: 3, ..}]
end

test "an Enter still held after game over leaves the start screen waiting"
    held = {..canvas.idle, keys: [.Enter]}
    over = {..fresh(Settings.built_in(), []), phase: .Over}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    shopping = {..fresh(Settings.built_in(), []), dollars: 99, phase: .Shopping(Shop.open())}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())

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
    settings.Settings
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
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == Some(Shot.aimed(narwhal, crab))
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shot == None
    assert Narwhal.turned(narwhal, Some(crab.place)).pose.facing != narwhal.pose.facing
end

test "a bubble starts at the tip of the tusk"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 33, y: 0}
end

test "a bubble for an enemy nearer than the tip starts at the enemy's distance"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 20, y: 0}, .Crab)

    assert Shot.aimed(narwhal, crab).place == Place{x: 20, y: 0}
end

test "a sand dollar in reach is gathered and one out of reach is not"
    narwhal = Narwhal.new(Settings.built_in())
    near = Drop{place: Place{x: 20, y: 0}, worth: 1}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1}
    fight = {..Fight.new(Wave.at(1)), drops: [near, far]}

    assert Fight.in_reach(fight, narwhal) == [near]
    assert Fight.gathered(fight, narwhal).drops == [far]
end

test "every crab takes its step each tick"
    narwhal = Narwhal.new(Settings.built_in())
    one = Enemy.new(Place{x: 50, y: 0}, .Crab)
    two = Enemy.new(Place{x: 100, y: 50}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [one, two]}
    moved = Fight.advanced(fight, narwhal)

    assert moved.enemies == [Enemy.stepped(one, narwhal, 1), Enemy.stepped(two, narwhal, 1)]
end

test "a crab that touches the narwhal bites and is gone"
    narwhal = Narwhal.new(Settings.built_in())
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
    settings.Settings
end

struct Narwhal
    place:  Place
    drift:  Drift
    pose:   Pose
    health: Int
    speed:  Float
    range:  Float
    pickup: Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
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
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = Controls{across: 1, up: 0, buy: None, confirm: False}

    far = Narwhal.steered({..Narwhal.new(Settings.built_in()), place: Place{x: 500, y: 0}}, right)

    assert far.place.x == screen.wide / 2 - 12
end

test "bites take hearts, and none left is the end"
    narwhal = Narwhal.new(Settings.built_in())

    assert Narwhal.bitten(narwhal, 2).health == 3
    assert not Narwhal.beaten?(narwhal)
    assert Narwhal.beaten?(Narwhal.bitten(narwhal, 5))
end

test "of two enemies as near, the narwhal goes for the one its tusk points toward"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 60, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 60}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 10 nearer but a quarter turn to the side does not take over"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 80, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 70}, .Crab)

    assert Narwhal.chosen(narwhal, [beside, ahead]) == Some(ahead)
end

test "an enemy 80 nearer takes over, a quarter turn to the side"
    narwhal = Narwhal.new(Settings.built_in())
    ahead = Enemy.new(Place{x: 100, y: 0}, .Crab)
    beside = Enemy.new(Place{x: 0, y: 20}, .Crab)

    assert Narwhal.chosen(narwhal, [ahead, beside]) == Some(beside)
end

test "the tusk is 0 degrees off straight ahead and 180 off behind"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: settings.nomi
//# The numbers a player may change in tusk.txt, and reading them.

import std::fs

struct Settings
    hearts: Int
    speed:  Float
    range:  Float

    /// The settings the game uses where tusk.txt says nothing.
    fn built_in() -> Settings
        Settings{hearts: 5, speed: 1.5, range: 110}
    end

    /// The settings in tusk.txt, or the reason they could not be used.
    fn load() -> Result<Settings, Problem>
        case fs.read_text("tusk.txt")
            Ok(text) -> Settings.read(text)
            Err(_)   -> Err(.NoFile)
        end
    end

    // Each line changes one of the built-in settings. The first line that
    // cannot be used ends the reading with its problem.
    //! assert Settings.read("") == Ok(Settings.built_in())
    //! assert Settings.read("speed fast") is Err(.NotANumber("speed fast"))
    //! assert Settings.read("size 3") is Err(.NoSuchSetting("size"))
    //! assert Settings.read("speed") is Err(.NotANameAndANumber("speed"))
    //! assert Settings.read("hearts 0") is Err(.NoHearts)
    //! assert Settings.read("speed fast\nsize 3") is Err(.NotANumber(_))
    //
    fn read(text: String) -> Result<Settings, Problem>
        text
        |> String.lines()
        |> Iter.reduce_ok(Settings.built_in(), Settings.changed)
    end

    // A line is a name and a number, as in `speed 1.5`. An empty line
    // changes nothing.
    fn changed(settings: Settings, line: String) -> Result<Settings, Problem>
        case String.words(line)
            []               -> Ok(settings)
            ["hearts", text] -> Ok({..settings, hearts: try hearts(text, line)})
            ["speed", text]  -> Ok({..settings, speed: try number(text, line)})
            ["range", text]  -> Ok({..settings, range: try number(text, line)})
            [name, _]        -> Err(.NoSuchSetting(name))
            _                -> Err(.NotANameAndANumber(line))
        end
    end
end

enum Problem
    NoFile
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
    NoHearts

    /// The problem, in a sentence for the player.
    fn words(problem: Problem) -> String
        case problem
            .NoFile                   -> "There is no tusk.txt."
            .NoSuchSetting(name)      -> "tusk.txt has no setting called ${name}."
            .NotANameAndANumber(line) -> "tusk.txt: `${line}` is not a name and a number."
            .NotANumber(line)         -> "tusk.txt: `${line}` does not end in a number."
            .NoHearts                 -> "tusk.txt: a narwhal needs at least 1 heart."
        end
    end
end

fn number(text: String, line: String) -> Result<Float, Problem>
    String.to_float(text) |> Option.to_result(Problem.NotANumber(line))
end

/// The number of hearts in `text`, or the problem with `line`.
fn hearts(text: String, line: String) -> Result<Int, Problem>
    count = String.to_int(text) |> try Option.to_result(Problem.NotANumber(line))

    if count < 1 then Err(.NoHearts) else Ok(count)
end

test "the file's lines change the built-in settings"
    assert Ok(settings) = Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    screen
    settings.Settings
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
    //! assert Shop.buy(Shop.open(), 1, Narwhal.new(Settings.built_in()), 8) is Err(.NotEnough(2))
    //! assert Shop.buy(Shop.open(), 3, Narwhal.new(Settings.built_in()), 99) is Err(.NoSuchOffer)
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
    narwhal = Narwhal.new(Settings.built_in())
    assert Ok(purchase) = Shop.buy(Shop.open(), 2, narwhal, 10)

    assert purchase.dollars == 4
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

test "each item changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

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

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```
<!-- expect
ok a new game waits at the start screen
ok Enter at the start screen begins wave 1 with every heart
ok without Enter the start screen stays
ok an Enter held down from before does not start the game
ok Enter at game over goes back to the start screen
ok an Enter still held after game over leaves the start screen waiting
ok holding a number key buys once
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
ok the file's lines change the built-in settings
ok an empty file gives the built-in settings
ok each kind of bad line is named
ok reading stops at the first bad line
ok the shop offers three things
ok buying takes the price, marks the offer sold and changes the narwhal
ok the shop says how much more is needed
ok there is no fourth offer
ok each item changes one thing about the narwhal
ok enemies arrive sooner each wave, and never sooner than every 8 ticks
ok the first wave has no sharks
ok an enemy arrives when the gap says so
ok every sixth newcomer of wave 2 is a shark
ok every arriving enemy starts outside the arena
test result: ok. 51 passed, 0 failed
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

## Change it

Make these changes to `tusk.txt`, the last tab of the game above. Press
**Play** after each, and read the output.

1. Change `hearts 5` to `hearts 9`. Nine hearts sit along the top. Then
   try `hearts 0`. The output says a narwhal needs at least 1 heart, and
   the game plays with five.
2. Change `range` to `rnage`. The output names `rnage`, a setting the
   game does not have.
3. Change `speed 1.5` to `speed fast`, and the output names the line.
   Then try `speed 1.5 2`, three words, and read a different problem.
4. Put the file back as it was: `hearts 5`, `speed 1.5` and `range 110`,
   each on a line of its own. This block has no Reset, so type them.

## Predict it

Decide what the five lines print, then press **Show me**.

```nomi-run predict
fn main()
    dbg String.words("  range   110 ")
    dbg String.to_float("110")
    dbg String.to_float("fast")
    dbg Iter.reduce_ok(["4", "x", "y"], 0, added)
    dbg Iter.reduce_ok([], 0, added)
end

fn added(sum: Int, text: String) -> Result<Int, String>
    n = String.to_int(text) |> try Option.to_result(text)

    Ok(sum + n)
end
```
<!-- expect
dbg line 2: String.words("  range   110 ") = ["range", "110"]
dbg line 3: String.to_float("110") = Some(110.0)
dbg line 4: String.to_float("fast") = None
dbg line 5: Iter.reduce_ok(["4", "x", "y"], 0, added) = Err("x")
dbg line 6: Iter.reduce_ok([], 0, added) = Ok(0)
-->

`String.words` drops the spaces at both ends and between. `"110"` is a
`Float` too, which is why `range 110` works with no `.0`. The fourth line
stops at `"x"`, and `"y"` is never looked at. An empty list has no line
to go wrong, so the last is `Ok(0)`, the value it started from.

## Your turn

### Stop at the first

`total` adds up the numbers on a list of lines. A line that is not a
number should stop the adding, and the answer should name it. This one
skips such lines. Fix it until all three tests pass.

```nomi-run lesson
// The numbers on the lines, added up. The first line that is not a number
// stops the adding, and is named.
fn total(lines: List<String>) -> Result<Int, String>
    Iter.reduce_ok(lines, 0, added)
end

fn added(sum: Int, line: String) -> Result<Int, String>
    case String.to_int(line)
        Some(n) -> Ok(sum + n)
        None    -> Ok(sum)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "numbers are added"
    assert total(["1", "2", "3"]) == Ok(6)
end

test "no lines add up to 0"
    assert total([]) == Ok(0)
end

test "the first line that is not a number is named"
    assert total(["1", "x", "3", "y"]) == Err("x")
end
```

```nomi-hint
added hands back an Ok for every line, so reduce_ok never stops.
```

```nomi-hint
In the None arm, hand back Err(line).
```

```nomi-solution
// The numbers on the lines, added up. The first line that is not a number
// stops the adding, and is named.
fn total(lines: List<String>) -> Result<Int, String>
    Iter.reduce_ok(lines, 0, added)
end

fn added(sum: Int, line: String) -> Result<Int, String>
    case String.to_int(line)
        Some(n) -> Ok(sum + n)
        None    -> Err(line)
    end
end

// The checks below run when you press Check. You don't need to change them.
test "numbers are added"
    assert total(["1", "2", "3"]) == Ok(6)
end

test "no lines add up to 0"
    assert total([]) == Ok(0)
end

test "the first line that is not a number is named"
    assert total(["1", "x", "3", "y"]) == Err("x")
end
```

### Prices from a file

`changed` applies one line of the shop's price file, such as `shell 6`.
A line such as `anchor 5` should be named as a thing the shop does not
sell. This one calls it a line that is not a name and a number. Fix it
until all three tests pass.

```nomi-run lesson
enum Problem
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
end

struct Prices
    shell:    Int
    flippers: Int
end

fn number(text: String, line: String) -> Result<Int, Problem>
    String.to_int(text) |> Option.to_result(Problem.NotANumber(line))
end

// One line of the price file, such as `shell 6`, applied to the prices.
fn changed(prices: Prices, line: String) -> Result<Prices, Problem>
    case String.words(line)
        ["shell", text]    -> Ok({..prices, shell: try number(text, line)})
        ["flippers", text] -> Ok({..prices, flippers: try number(text, line)})
        _                  -> Err(.NotANameAndANumber(line))
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a line changes its price"
    usual = Prices{shell: 6, flippers: 8}

    assert changed(usual, "flippers 9") == Ok(Prices{shell: 6, flippers: 9})
    assert changed(usual, "shell 5") == Ok(Prices{shell: 5, flippers: 8})
end

test "a thing the shop does not sell is named"
    assert changed(Prices{shell: 6, flippers: 8}, "anchor 5") == Err(.NoSuchSetting("anchor"))
end

test "a line that is not a name and a number is named"
    assert changed(Prices{shell: 6, flippers: 8}, "shell") == Err(.NotANameAndANumber("shell"))
end
```

```nomi-hint
Add an arm for two words whose first word is neither shell nor flippers.
```

```nomi-hint
Put [name, _] -> Err(.NoSuchSetting(name)) after the flippers arm and before _.
```

```nomi-solution
enum Problem
    NoSuchSetting String
    NotANameAndANumber String
    NotANumber String
end

struct Prices
    shell:    Int
    flippers: Int
end

fn number(text: String, line: String) -> Result<Int, Problem>
    String.to_int(text) |> Option.to_result(Problem.NotANumber(line))
end

// One line of the price file, such as `shell 6`, applied to the prices.
fn changed(prices: Prices, line: String) -> Result<Prices, Problem>
    case String.words(line)
        ["shell", text]    -> Ok({..prices, shell: try number(text, line)})
        ["flippers", text] -> Ok({..prices, flippers: try number(text, line)})
        [name, _]          -> Err(.NoSuchSetting(name))
        _                  -> Err(.NotANameAndANumber(line))
    end
end

// The checks below run when you press Check. You don't need to change them.
test "a line changes its price"
    usual = Prices{shell: 6, flippers: 8}

    assert changed(usual, "flippers 9") == Ok(Prices{shell: 6, flippers: 9})
    assert changed(usual, "shell 5") == Ok(Prices{shell: 5, flippers: 8})
end

test "a thing the shop does not sell is named"
    assert changed(Prices{shell: 6, flippers: 8}, "anchor 5") == Err(.NoSuchSetting("anchor"))
end

test "a line that is not a name and a number is named"
    assert changed(Prices{shell: 6, flippers: 8}, "shell") == Err(.NotANameAndANumber("shell"))
end
```

## What you learned

The game reads its numbers from `tusk.txt` when it has one, and says
what is wrong with a file it cannot use. Your copy has no `tusk.txt`, so
it plays with the built-in numbers.

- Your code is checked before it runs, and a file is not. Reading a file
  can fail, so `fs.read_text` hands back a `Result`.
- `String.lines` cuts a text into lines, and `String.words` cuts a line
  into words.
- A **list pattern** matches a list by its shape: `[]` for no items,
  `[name, text]` for two, `["speed", text]` for two that start with
  `speed`.
- `String.to_int` and `String.to_float` give an `Option`, and
  `Option.to_result` turns its `None` into a named problem.
- An enum of problems gives each way the input can be wrong a name.
- `Iter.reduce_ok` goes through a list with a function that may fail,
  and stops at the first `Err`.
- `main` handles the `Err`: it tells the player and goes on with numbers
  it trusts.

Next: [Choosing tests](/book/choosing-tests/), where the narwhal fires
many bubbles at once, and the tests for them are written first.
