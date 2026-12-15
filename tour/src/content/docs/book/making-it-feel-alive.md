---
title: "36. Making it feel alive"
description: "Learn Programming with Nomi, chapter 36: make every event in the game show, with cues that are drawn and then age away and with looks that ease toward where they should be, and give the narwhal a head that turns ahead of its body."
---

Part 5, the last part, begins here. The game's rules are finished. These
four chapters make it look, sound and play like a real game.

Much of what happens in Tusk is hard to see. A beaten crab is gone from
one tick to the next, and a bite shows only as one heart fewer. In this
chapter every event shows, and only one rule changes: near the end, the
narwhal learns to turn its head, and aims with it.

A **cue** is a short-lived thing in the game's state that is drawn and
then ages away. **Easing** moves a number part of the way toward where it
should be each tick, so nothing snaps. You met easing in chapter 17, when
the narwhal learned to glide.

Start with the game you finished in chapter 35, with one more tab,
`cues.nomi`, which holds only its first lines for now. Press **Play**,
click the picture and play a wave.

```nomi-run build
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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

// FILE: drops.nomi
//# A sand dollar lying in the arena.

import
    std::picture.{self, Picture}
    narwhal.Narwhal
    place.Place
end

struct Drop
    place: Place
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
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

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

// FILE: fight.nomi
//# One wave's fight: the enemies, shots and sand dollars in the arena,
//# and what one tick does to them.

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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,
            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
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

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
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
    reload: Float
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
            reload: 30,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net]
        skip = NonNegativeInt.option_from(Int.remainder(number, 5)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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
ok key 1 picks the first card, key 2 the second and key 3 the third
ok a shark takes three hits to beat
ok a crab touches the narwhal closer than 19, and not at 19
ok an enemy leaves a sand dollar where it was, worth what its kind is worth
ok with no shots and no enemies nothing lands
ok a shot hits the enemy it touches and no other
ok two shots on one enemy are two hits
ok a shot that lands is gone and one that misses flies on
ok a new shot joins those in flight, and a shot at the end of its life is gone
ok nothing fires while reloading, and one fires when the reload ends
ok nothing fires with no enemy in range
ok a narwhal pointing at its target fires
ok a narwhal pointing away does not fire, and turns toward its target
ok a bubble starts at the tip of the tusk
ok a bubble for an enemy nearer than the tip starts at the enemy's distance
ok a sand dollar in reach is gathered and one out of reach is not
ok every crab takes its step each tick
ok a crab that touches the narwhal bites and is gone
ok the board keeps the three runs that got farthest
ok the hearts are as many as the health
ok each effect changes one thing about the narwhal
ok an effect says what it does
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
ok the shop of wave 1 offers three things, the first at 25% off
ok prices rise by a quarter each wave
ok buying takes the price, marks the offer sold and changes the narwhal
ok the shop says how much more is needed
ok there is no fourth offer
ok a shot touches an enemy closer than its size and 8, and not at it
ok enemies arrive sooner each wave, and never sooner than every 8 ticks
ok the first wave has no sharks
ok an enemy arrives when the gap says so
ok every sixth newcomer of wave 2 is a shark
ok newcomers take turns at the top, right, bottom and left edges
ok every arriving enemy starts outside the arena
ok every wave's gap is at least 1, over the first 50 waves
test result: ok. 65 passed, 0 failed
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

## Cues

### A thing that ages

A cue has a place, a mark that says what it shows, and an age in ticks.
Open `cues.nomi` and add this under its first lines:

```nomi
import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end
end
```

- A `Pop` is shown where an enemy was beaten, and carries its size. A
  `Gain` is shown where a sand dollar was picked up, and carries its
  worth. `Ouch` is a bite, and carries nothing.
- `new` makes a cue of age 0, and `aged` is the cue one tick older.
- `over?` answers `True` once a cue is 20 ticks old, a third of a second.

### Drawing by age

Add `draw` to `Cue`, below `over?`:

```nomi
    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
```

`picture.fade` hides a picture by its amount: 0 leaves it solid and 1
hides it. `age / 20` goes from 0 when a cue starts to 1 when it is over,
so each cue fades away over its life.

- The pop is a ring that starts at the enemy's size and grows by 1 each
  tick. `.Transparent` fills it with nothing, so only its outline shows.
- The gain is the amount, such as `+1.00`, rising by 1 each tick.
- The flash covers the whole arena in red, so its place does not matter.
  It starts 60% faded, so the arena shows through.

### A list of cues

A fight can have several cues at once, or none, so they are a list. In
`fight.nomi`, add `cues.Cue` to the import, `cues: List<Cue>` to `Fight`
below `drops`, and `cues: [],` to `Fight.new` after `drops: [],`.

Each tick, every cue gets a tick older and the ones that are over go.
That is a map and then a filter, in `ticked`, where time passes. Change
`ticked` to this:

```nomi
    fn ticked(fight: Fight) -> Fight
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
    end
```

The map comes first: a cue at 19 becomes 20, and then the filter drops
it. The other way around, it would live a tick past its end.

### Where a cue starts

A cue is added in the function where its event happens. In `struck`, each
beaten enemy leaves a sand dollar, and now a pop too. Add this line below
`drops:`:

```nomi
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
```

In `gathered`, each sand dollar in reach leaves a gain. Change it to
this:

```nomi
    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end
```

A bite makes one flash, however many enemies bite on the same tick.
Change `bitten` to this:

```nomi
    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end
```

`ouch` is a list of one cue when something bites, and an empty list when
nothing does, so it goes into the cues with `..` either way.

Last, `Fight.draw` draws the cues on top of the rest. Put a comma at the
end of the line that draws the shots, and add this line below it:

```nomi
            ..Iter.map(fight.cues, Cue.draw)
```

The cues are code too, so they get tests of their own. Add these two at
the end of `fight.nomi`. The first holds the order in `ticked`: a cue at
19 is gone, and a young one stays, a tick older. The second holds where a
pop starts: a crab that one shot beats leaves a ring of its size, 9, at
its place.

```nomi
test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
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

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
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
    reload: Float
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
            reload: 30,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net]
        skip = NonNegativeInt.option_from(Int.remainder(number, 5)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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

Press **Play**. A white ring spreads where a crab was beaten, a gold
`+1.00` rises when you pick up its sand dollar, and the arena flashes red
when an enemy bites.

### The tests still pass

In the output, all 63 tests pass. Two are new, and you changed none of
the other 61. A cue only adds something to draw: no enemy, heart or sand
dollar depends on one. A change made for looks should move no rule, and
the tests are the proof that it did not.

## A body that bends

### Easing, again

The narwhal already eases twice. In `Narwhal.steered`, its drift goes
15% of the way to the drift the keys ask for, so it glides. In
`Pose.turned`, its roll goes 25% of the way to upright. Both have this
shape:

```nomi
now + (wanted - now) * share
```

`wanted - now` is the gap, and each tick closes a share of it. While the
gap is big the number moves fast, and as it shrinks the moves shrink
too, so the number never quite arrives.

### How far it turned

A turning narwhal should curl its body toward the turn. `Pose` gets a
new field, `lean`: how far the tail end is pulled to the side. This
step's code is ready-made: press **Reset to this step** above your
program, and then **Are you sure?**. Then read `turned` in `pose.nomi`.
The lines from `turn` down are new:

```nomi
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

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        bent = turn * 2.4
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: pose.roll + (upright - pose.roll) * 25%,
            lean: pose.lean + (bent - pose.lean) * share,
        }
    end
```

- `Angle.difference` is the short way around from the old facing to the
  new one, more than 0 counterclockwise and less than 0 clockwise.
  `Angle.as_degrees` makes it a `Float`.
- The narwhal turns at most 5 degrees a tick, so `bent`, 2.4 times the
  turn, is at most 12.
- `lean` eases toward `bent`. `Float.abs` is a number without its sign,
  so the `if` asks which bend is bigger, on either side. While the curl
  grows, the share is 35% and the body curls quickly. While it shrinks,
  the share is 8% and it straightens slowly.

The rest of the step draws the lean. `body`, `flipper` and `tail` add it
to the pull that already bends the body with each beat of the tail, and
a narwhal facing left, drawn mirrored, gets its lean the other way
around. A new test checks that the lean eases toward a turn and back to
0.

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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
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

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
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
    reload: Float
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
            reload: 30,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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
    lean:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1, lean: 0}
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

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        bent = turn * 2.4
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: pose.roll + (upright - pose.roll) * 25%,
            lean: pose.lean + (bent - pose.lean) * share,
        }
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

        // Mirrored, the narwhal's up is down, so the curl is drawn the other
        // way to stay on the turn's side.
        curled = if thick < 0 then 0 - pose.lean else pose.lean

        [
            tail(pose.stroke, curled),
            tusk(),
            body(pose.stroke, curled),
            flipper(pose.stroke, curled),
            eye(pose.age),
        ]
        |> picture.group()
        |> picture.stretch(1, thick)
        |> picture.turn(pose.facing)
    end
end

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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

fn tail(tick: Int, lean: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The tail swings from its base, and tips over by the slope of the curl
    // where it joins the body, so the curve carries on through it.
    tip = Angle.atan(lean * 0.057) |> Angle.as_degrees()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5 - tip))
    |> picture.move(-22, 2.5 + curl(-22, pull))
end

fn body(tick: Int, lean: Float) -> Picture
    pull = swing(tick) / 5 + lean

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

fn flipper(tick: Int, lean: Float) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5 + lean))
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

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

test "the lean eases toward a turn and back to 0"
    turning = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    easing = Pose.turned(turning, None)
    settled = Iter.reduce(1..=100, easing, fn pose, _ -> Pose.turned(pose, None))

    assert turning.lean > 0 and turning.lean < 12
    assert easing.lean > 0 and easing.lean < turning.lean
    assert Float.equal_within?(settled.lean, 0, 0.01)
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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net]
        skip = NonNegativeInt.option_from(Int.remainder(number, 5)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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

Press **Play**, and swim past a crab so that the tusk swings around to
follow it. The body curls into the turn and straightens out after it.

## Speeding up and slowing down

The narwhal should stretch long and thin as it sets off, and bunch up
short and fat as it stops. This step's code is ready-made: press **Reset
to this step** above your program, and then **Are you sure?**. Then read
`swum` in `pose.nomi`. It now takes the drift a tick ago as well as the
drift now, which `Narwhal.steered` hands it:

```nomi
    /// One tick of swimming, from the drift a tick ago to the drift now.
    fn swum(pose: Pose, before: Drift, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        // Speeding up stretches the narwhal and braking bunches it up: `surge`
        // follows how much faster it is than a tick ago: up to 30% longer, and
        // up to 15% shorter.
        quicker = between((Drift.speed(now) - Drift.speed(before)) * 2.5, -0.15, 0.3)

        {
            ..pose,
            age:    pose.age + 1,
            stroke: pose.stroke + beat,
            surge:  pose.surge + (quicker - pose.surge) * 18%,
        }
    end
```

The change in speed is above 0 while the narwhal speeds up and below 0
while it slows down. Held between -0.15 and 0.3, it is how much to
stretch, and the new field `surge` eases 18% of the way there each
tick. `Pose.draw` puts the surge into the stretch the roll already
uses:

```nomi
        |> picture.stretch(1 + pose.surge, thick * (1 - pose.surge))
```

A surge of 0.2 draws the narwhal 120% as long and 80% as thick. Braking,
at -0.1, draws it 90% as long and 110% as thick. The tail also beats
harder while the surge is above 0.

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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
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

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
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
    reload: Float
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
            reload: 30,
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
            pose: Pose.swum(narwhal.pose, narwhal.drift, drift),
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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
//# How the narwhal looks from one tick to the next: which way it faces, how
//# far through a tail beat it is, and how its body bends and stretches. None
//# of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.{Drift, between}
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float
    lean:   Float
    surge:  Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1, lean: 0, surge: 0}
    end

    /// One tick of swimming, from the drift a tick ago to the drift now.
    fn swum(pose: Pose, before: Drift, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        // Speeding up stretches the narwhal and braking bunches it up: `surge`
        // follows how much faster it is than a tick ago: up to 30% longer, and
        // up to 15% shorter.
        quicker = between((Drift.speed(now) - Drift.speed(before)) * 2.5, -0.15, 0.3)

        {
            ..pose,
            age:    pose.age + 1,
            stroke: pose.stroke + beat,
            surge:  pose.surge + (quicker - pose.surge) * 18%,
        }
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

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        bent = turn * 2.4
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: pose.roll + (upright - pose.roll) * 25%,
            lean: pose.lean + (bent - pose.lean) * share,
        }
    end

    /// The narwhal at 0, 0, pointing its tusk along its facing.
    fn draw(pose: Pose) -> Picture
        // While it speeds up, the tail beats up to 90% harder.
        kick = 1 + between(pose.surge, 0, 0.3) * 3

        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image. It is never drawn thinner than 70%: a flat
        // picture squeezed to nothing is a line, and a real narwhal rolling
        // over is not. The tusk stays on the line it points along. A surge
        // makes it longer and thinner; braking, shorter and fatter.
        thick =
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
            end

        // Mirrored, the narwhal's up is down, so the curl is drawn the other
        // way to stay on the turn's side.
        curled = if thick < 0 then 0 - pose.lean else pose.lean

        [
            tail(pose.stroke, curled, kick),
            tusk(),
            body(pose.stroke, curled),
            flipper(pose.stroke, curled),
            eye(pose.age),
        ]
        |> picture.group()
        |> picture.stretch(1 + pose.surge, thick * (1 - pose.surge))
        |> picture.turn(pose.facing)
    end
end

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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

// `lean` is how far a turn curls the body, on top of the swing, and `kick`
// is how much harder the tail beats while the narwhal speeds up.
fn tail(tick: Int, lean: Float, kick: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The tail swings from its base, and tips over by the slope of the curl
    // where it joins the body, so the curve carries on through it.
    tip = Angle.atan(lean * 0.057) |> Angle.as_degrees()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5 * kick - tip))
    |> picture.move(-22, 2.5 + curl(-22, pull))
end

fn body(tick: Int, lean: Float) -> Picture
    pull = swing(tick) / 5 + lean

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

fn flipper(tick: Int, lean: Float) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5 + lean))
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift.still(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

test "the lean eases toward a turn and back to 0"
    turning = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    easing = Pose.turned(turning, None)
    settled = Iter.reduce(1..=100, easing, fn pose, _ -> Pose.turned(pose, None))

    assert turning.lean > 0 and turning.lean < 12
    assert easing.lean > 0 and easing.lean < turning.lean
    assert Float.equal_within?(settled.lean, 0, 0.01)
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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net]
        skip = NonNegativeInt.option_from(Int.remainder(number, 5)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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

Press **Play**. Set off from still, then let go of the keys. The narwhal
stretches as it speeds up, its tail beating hard, and bunches up as it
glides to a stop.

## The head leads

The narwhal turns its whole body, 5 degrees a tick, and fires only once
the body points at its target. A real narwhal can turn its head on its own: most whales' neck bones are
joined into one, but a narwhal's are not.

In `pose.nomi`, add a field to `Pose` below `surge`, and add `neck: 0` at
the end of the pose `fresh` makes:

```nomi
    neck:   Float
```

In `turned`, add these lines below `facing`, and add `neck:,` at the end
of the pose it makes:

```nomi
        // The head swings ahead of the body: up to 35 degrees to either side,
        // and up to 15 degrees a tick, three times as fast as the body turns.
        // `neck` is how far the head is turned from the body, in degrees.
        off =
            case wanted
                Some(angle) -> Angle.difference(facing, angle) |> Angle.as_degrees()
                None        -> 0.0
            end

        neck = pose.neck + between(between(off, -35, 35) - pose.neck, -15 * quick, 15 * quick)
```

- `off` is how far the target is from where the body faces, or 0 when
  there is nothing to aim at, so the head turns back.
- The inner `between` keeps the head within 35 degrees of the body. The
  outer one turns it at most 15 degrees a tick, three times as fast as
  the body.
- `quick` is a new input of `turned`: how many times faster than usual
  the narwhal turns. Add it after `wanted`, as `quick: Float = 1`. The
  `= 1` is what it is when a call leaves it out, so the calls in the
  tests need no change. Change `Angle"5deg"` above to
  `Angle.degrees(5 * quick)`, so the body turns faster too.

Add `aim` to `Pose`, below `turned`:

```nomi
    /// Where the tusk points: the body's facing, turned by the neck.
    fn aim(pose: Pose) -> Angle
        Angle.degrees(Angle.as_degrees(pose.facing) + pose.neck)
    end
```

The tusk is what fires, so the narwhal aims with its head. In
`narwhal.nomi`, `off` and `muzzle` use `narwhal.pose.facing`.
Change each of the three to `Pose.aim(narwhal.pose)`.

Drawing a turned head is ready-made: press **Reset to this step** above
your program, and then **Are you sure?**. Then read `bent`, `turned_by`
and `carried` in `pose.nomi`.

- The neck bends the body along its middle line, from behind the
  shoulders to the head. `turned_by` eases the bend in and out, so the
  back has no corner.
- There is no simple formula for where an eased bend puts the middle
  line, so `bent` walks along it in 8 short steps.
- `draw` stretches each part first and bends it after, so a turned head
  keeps its shape.

The reset also puts a sixth item in the shop, the Pinwheel. Each one
makes the narwhal turn a quarter faster, body and head. Read how it is
made of things you already have:

- In `items.nomi`, `Effect` has one more case, `Nimbler`, and `Item` has
  `Pinwheel`, whose listing costs 11.00.
- `Narwhal` has a field `turn`, which starts at 1. `Nimbler` multiplies
  it, as `Faster` multiplies `speed`.
- `Narwhal.turned` hands it over: `Pose.turned(narwhal.pose, wanted,
  quick: narwhal.turn)`.
- The curl divides by `quick`, so a quicker narwhal curls no harder.

Hot sauce makes the narwhal fire sooner, but it still has to turn to
each target. With a Pinwheel or two, it can use the hot sauce.

Eight new tests check how far and how fast the head turns, the bend,
that the head is what aims, and what a Pinwheel does.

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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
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

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float
    Nimbler Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
            .Nimbler(share)  -> "turns ${percent(share)} faster"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
            .Nimbler(share)  -> {..narwhal, turn: narwhal.turn * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net
    Pinwheel

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
            .Pinwheel -> Listing{name: "Pinwheel", price: 11.00, effect: .Nimbler(25%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
end

test "a pinwheel makes the narwhal turn a quarter faster"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Nimbler(25%), narwhal).turn == narwhal.turn * 1.25
    assert Effect.words(.Nimbler(25%)) == "turns 25% faster"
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
    reload: Float
    pickup: Float
    turn:   Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
            reload: 30,
            pickup: 25,
            turn:   1,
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
            pose: Pose.swum(narwhal.pose, narwhal.drift, drift),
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

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted, quick: narwhal.turn)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(Pose.aim(narwhal.pose), wanted) |> Angle.as_degrees() |> Float.abs()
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
            x: narwhal.place.x + Angle.cos(Pose.aim(narwhal.pose)) * reach,
            y: narwhal.place.y + Angle.sin(Pose.aim(narwhal.pose)) * reach,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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

test "the narwhal aims with its head, not its body"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Place{x: 50, y: 0}
    looking = {..narwhal, pose: {.., facing: Angle"30deg", neck: -30}}
    looking_away = {..narwhal, pose: {.., facing: Angle"30deg"}}

    assert Narwhal.aimed_at?(looking, crab)
    assert not Narwhal.aimed_at?(looking_away, crab)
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
//# How the narwhal looks from one tick to the next: which way it faces, how
//# far through a tail beat it is, and how its body bends and stretches. None
//# of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.{Drift, between}
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float
    lean:   Float
    surge:  Float
    neck:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1, lean: 0, surge: 0, neck: 0}
    end

    /// One tick of swimming, from the drift a tick ago to the drift now.
    fn swum(pose: Pose, before: Drift, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        // Speeding up stretches the narwhal and braking bunches it up: `surge`
        // follows how much faster it is than a tick ago: up to 30% longer, and
        // up to 15% shorter.
        quicker = between((Drift.speed(now) - Drift.speed(before)) * 2.5, -0.15, 0.3)

        {
            ..pose,
            age:    pose.age + 1,
            stroke: pose.stroke + beat,
            surge:  pose.surge + (quicker - pose.surge) * 18%,
        }
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    /// `quick` is how many times faster than usual the narwhal turns.
    fn turned(pose: Pose, wanted: Option<Angle>, quick: Float = 1) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle.degrees(5 * quick))
                None        -> pose.facing
            end

        // The head swings ahead of the body: up to 35 degrees to either side,
        // and up to 15 degrees a tick, three times as fast as the body turns.
        // `neck` is how far the head is turned from the body, in degrees.
        off =
            case wanted
                Some(angle) -> Angle.difference(facing, angle) |> Angle.as_degrees()
                None        -> 0.0
            end

        neck = pose.neck + between(between(off, -35, 35) - pose.neck, -15 * quick, 15 * quick)

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        // A quicker narwhal turns more degrees a tick and curls no harder.
        bent = turn * 2.4 / quick
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: pose.roll + (upright - pose.roll) * 25%,
            lean: pose.lean + (bent - pose.lean) * share,
            neck:,
        }
    end

    /// Where the tusk points: the body's facing, turned by the neck.
    fn aim(pose: Pose) -> Angle
        Angle.degrees(Angle.as_degrees(pose.facing) + pose.neck)
    end

    /// The narwhal at 0, 0, its body along its facing and its tusk along its
    /// aim.
    fn draw(pose: Pose) -> Picture
        // While it speeds up, the tail beats up to 90% harder.
        kick = 1 + between(pose.surge, 0, 0.3) * 3

        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image. It is never drawn thinner than 70%: a flat
        // picture squeezed to nothing is a line, and a real narwhal rolling
        // over is not.
        thick =
            case
                pose.roll < -0.7 -> pose.roll
                pose.roll < 0    -> -0.7
                pose.roll < 0.7  -> 0.7
                _                -> pose.roll
            end

        // Mirrored, the narwhal's up is down, so the curl is drawn the other
        // way to stay on the turn's side.
        curled = if thick < 0 then 0 - pose.lean else pose.lean
        // Each part is stretched first and bent by the neck after, so a turned
        // head keeps its shape. A surge makes the narwhal longer and thinner;
        // braking, shorter and fatter.
        long = 1 + pose.surge
        tall = thick * (1 - pose.surge)
        nod = pose.neck

        [
            tail(pose.stroke, curled, kick) |> carried(-22, 0, nod, long, tall),
            tusk() |> carried(4, 0, nod, long, tall),
            body(pose.stroke, curled, nod, long, tall),
            flipper(pose.stroke, curled) |> carried(-2, -6, nod, long, tall),
            eye(pose.age) |> carried(4, 0, nod, long, tall),
        ]
        |> picture.group()
        |> picture.turn(pose.facing)
    end
end

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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

// `lean` is how far a turn curls the body, on top of the swing, and `kick`
// is how much harder the tail beats while the narwhal speeds up.
fn tail(tick: Int, lean: Float, kick: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The tail swings from its base, and tips over by the slope of the curl
    // where it joins the body, so the curve carries on through it.
    tip = Angle.atan(lean * 0.057) |> Angle.as_degrees()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5 * kick - tip))
    |> picture.move(-22, 2.5 + curl(-22, pull))
end

// The neck bends the body along its middle line, from behind the shoulders
// at -18 to the head at 4, by `nod` degrees in all. The bend eases in and out,
// so the back has no corner where it starts. A point keeps its distance from
// the middle line, so the body stays as thick as it was: the outside of the
// bend spreads and the inside gathers. `long` is how much the narwhal is
// stretched from nose to tail, which stretches the bend too.
//! assert Iter.all_match?([-35.0, 10, 35], fn nod -> bent(-20, 3, nod, 1) == (-20, 3))
//
fn bent(x: Float, y: Float, nod: Float, long: Float) -> (Float, Float)
    from = -18 * long
    span = 22 * long

    // How far into the bend the point is, and how far past either end.
    into = between(x - from, 0, span)
    past = x - from - into
    by = turned_by(into / span, nod)

    // The middle line up to the point, walked in 8 steps, each along the way
    // the line heads at the step's middle.
    step = into / 8
    middles = Iter.map(0..8, fn n -> turned_by((Int.to_float(n) + 0.5) * step / span, nod))
    along = Iter.sum_by(middles, Angle.cos) * step
    across = Iter.sum_by(middles, Angle.sin) * step

    (
        from + along + past * Angle.cos(by) - y * Angle.sin(by),
        across + past * Angle.sin(by) + y * Angle.cos(by),
    )
end

// How far the body has turned a `share` of the way through the bend: slowly
// at first, fastest in the middle, slowly at the end.
fn turned_by(share: Float, nod: Float) -> Angle
    Angle.degrees(nod * share * share * (3 - 2 * share))
end

// A part drawn for a narwhal at rest, stretched as the narwhal is and then
// carried to its place on the bent body: the point `x`, `y` it sits at goes
// where the bend sends it, and the part turns as far as the body has turned
// there.
fn carried(part: Picture, x: Float, y: Float, nod: Float, long: Float, tall: Float) -> Picture
    (to_x, to_y) = bent(x * long, y * tall, nod, long)
    share = between((x + 18) / 22, 0, 1)

    // A picture turns where it is, so the part goes in a group, which turns
    // about the group's 0, 0.
    [picture.move(part, 0 - x, 0 - y)]
    |> picture.group()
    |> picture.stretch(long, tall)
    |> picture.turn(turned_by(share, nod))
    |> picture.move(to_x, to_y)
end

fn body(tick: Int, lean: Float, nod: Float, long: Float, tall: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The body at rest. Each point is pulled by the curl at its place,
    // stretched, and then bent by the neck.
    still: List<(Float, Float)> = [
        (11,    0),
        (10.2,  3.6),
        (8,     6.5),
        (4.8,   8.6),
        (1,     9.5),
        (-3.5,  9.4),
        (-8,    8.5),
        (-12,   7.1),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-12.5, -4.9),
        (-8,    -7),
        (-3.5,  -8.4),
        (1,     -9),
        (4.8,   -8.3),
        (8,     -6.5),
        (10.2,  -3.6),
    ]

    still
    |> Iter.map(fn (x, y) -> bent(x * long, (y + curl(x, pull)) * tall, nod, long))
    |> Iter.to_list()
    |> picture.curve()
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int, lean: Float) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5 + lean))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(-3, 1.7), (25, 0), (-3, -1.7)])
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift.still(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

test "the lean eases toward a turn and back to 0"
    turning = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    easing = Pose.turned(turning, None)
    settled = Iter.reduce(1..=100, easing, fn pose, _ -> Pose.turned(pose, None))

    assert turning.lean > 0 and turning.lean < 12
    assert easing.lean > 0 and easing.lean < turning.lean
    assert Float.equal_within?(settled.lean, 0, 0.01)
end

test "the head never turns more than 35 degrees from the body"
    necks =
        Iter.scan(0..40, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"150deg")))
        |> Iter.map(fn pose -> Float.abs(pose.neck))

    assert Iter.all_match?(necks, fn neck -> neck <= 35)
    assert Iter.any_match?(necks, fn neck -> neck == 35)
end

test "turning a quarter turn, the head is nearer the target than the body after 3 ticks"
    three = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    body = Angle.difference(three.facing, Angle"90deg") |> Angle.as_degrees()
    head = Angle.difference(Pose.aim(three), Angle"90deg") |> Angle.as_degrees()

    assert Float.abs(head) < Float.abs(body)
end

test "with nothing wanted, the head turns back to the body"
    turned = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    back = Iter.reduce(0..3, turned, fn pose, _ -> Pose.turned(pose, None))

    assert turned.neck == 35
    assert back.neck == 0
end

test "with no nod, the bend leaves a point where it was"
    (x, y) = bent(3, 2, 0, 1)

    assert Float.equal_within?(x, 3, 0.001)
    assert Float.equal_within?(y, 2, 0.001)
end

test "a quicker narwhal turns farther each tick and curls no harder"
    usual = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    quick = Pose.turned(Pose.fresh(), Some(Angle"90deg"), quick: 2)

    assert usual.facing == Angle"5deg"
    assert quick.facing == Angle"10deg"
    assert Float.equal_within?(quick.lean, usual.lean, 0.001)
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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]
        skip = NonNegativeInt.option_from(Int.remainder(number, 6)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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



## The enemies move too

The narwhal swims, curls and stretches, but the crabs and sharks slide
across the arena without moving a leg. They get the same treatment: a
crab's legs scuttle and its claws open when the narwhal is near, and a
shark's tail sweeps.

Moving takes a clock, so each enemy gets an `age`, as a cue has, one
tick older at each step. Enemies arrive at different times, so their
ages differ and they do not all move together.

This step's code is ready-made: press **Reset to this step** above your
program, and then **Are you sure?**. Then read how a crab's legs move,
in `enemies.nomi`. Each leg is a row of five numbers in a list, `legs`,
and they are drawn like this:

```nomi
    step = pose.swing(age * 4) * 2

    walking =
        legs
        |> Iter.map(fn (x, y, across, up, beat) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.turn(Angle.degrees(step * beat))
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()
```

`step` uses the narwhal's own `swing`, four times as fast. Each leg
turns before it moves, so it turns about where it joins the shell. `beat`
is 1 or -1, so each leg swings the other way from its neighbor.

The rest of the step works the same way: a shark's tail swings from
where it joins the body, a shark turns to face the narwhal and rolls
over so its belly stays down, and an enemy's `gape` eases toward open
while the narwhal is near, so jaws and claws open over a few ticks.
Three new tests check the age, the roll and the gape.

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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    std::angle.Angle
    std::picture.{self, Picture}
    drops.Drop
    narwhal.Narwhal
    place.Place
    pose
    settings.Settings
end

struct Traits
    health: Int
    speed:  Float
    size:   Float
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
        end
    end
end

struct Enemy
    place:  Place
    kind:   Kind
    health: Int
    stung:  Int
    age:    Int
    roll:   Float
    gape:   Float

    fn new(place: Place, kind: Kind) -> Enemy
        Enemy{place:, kind:, health: Kind.traits(kind).health, stung: 0, age: 0, roll: 1, gape: 0}
    end

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        upright = if narwhal.place.x < enemy.place.x then -1.0 else 1.0
        wide = if Place.distance(enemy.place, narwhal.place) < 60 then 1.0 else 0.0

        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
            age:   enemy.age + 1,
            roll:  pose.eased(enemy.roll, upright),
            gape:  pose.eased(enemy.gape, wide),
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
                .Crab ->
                    crab(color, enemy.age, enemy.gape)

                .Shark ->
                    pointed(
                        shark(color, enemy.age, enemy.gape),
                        enemy.roll,
                        enemy.place,
                        narwhal.place,
                    )
            end

        Place.moved_to(shape, enemy.place)
    end
end

// A shape drawn facing right, turned to point from one place at another.
// Rolled over, it is mirrored top to bottom first, so that pointing left
// its belly stays down.
fn pointed(shape: Picture, roll: Float, from: Place, to: Place) -> Picture
    shape
    |> picture.stretch(100%, pose.squeeze(roll))
    |> picture.turn(Angle.atan2(to.y - from.y, to.x - from.x))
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

// A crab scuttles: each leg swings about where it joins the shell, and its
// neighbors swing the other way, which is what `beat` says. The legs swing
// four times as fast as the narwhal's tail. Each claw has two fingers,
// which open as `gape` goes from 0 to 1.
fn crab(color: picture.Color, age: Int, gape: Float) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs: List<(Float, Float, Float, Float, Float)> = [
        (-9, 1,  -6, 1,  1),
        (9,  1,  6,  1,  -1),
        (-8, -2, -6, -2, -1),
        (8,  -2, 6,  -2, 1),
        (-7, -4, -5, -4, 1),
        (7,  -4, 5,  -4, -1),
        (-5, -5, -3, -5, -1),
        (5,  -5, 3,  -5, 1),
    ]

    step = pose.swing(age * 4) * 2

    walking =
        legs
        |> Iter.map(fn (x, y, across, up, beat) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.turn(Angle.degrees(step * beat))
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3, -5, 6),
        (7,  3, 5,  6),
        (-3, 4, 0,  5),
        (3,  4, 0,  5),
    ]

    still =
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
        |> Iter.map(fn x -> picture.move(claw(color, gape), x, 10))
        |> Iter.to_list()
        |> picture.group()

    picture.group([walking, still, claws, shell, eye(-3, 10), eye(3, 10)])
end

// A claw is a palm and two pointed fingers, which turn apart about where
// they join the palm.
fn claw(color: picture.Color, gape: Float) -> Picture
    apart = 4 + 30 * gape

    fingers =
        [1.0, -1.0]
        |> Iter.map(fn side ->
            picture.polygon([(-1.7, 0), (1.7, 0), (0, 8)])
            |> picture.fill(color)
            |> picture.turn(Angle.degrees(apart * side))
            |> picture.move(-1.4 * side, 2.5)
        end)
        |> Iter.to_list()
        |> picture.group()

    palm =
        picture.oval(6, 8)
        |> picture.fill(color)

    picture.group([fingers, palm])
end

// A shark's tail sweeps about where it joins the body, and the whole shark
// rocks a little the other way, a beat late. Its jaw drops as `gape`
// goes from 0 to 1.
fn shark(color: picture.Color, age: Int, gape: Float) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(0, 0), (-11, 12), (-14, 13), (-8, 1), (-12, -9), (-9, -9)])
        |> picture.fill(color)
        |> picture.turn(Angle.degrees(pose.swing(age) * 2))
        |> picture.move(-22, 0)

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

    throat =
        picture.polygon([(0, 0), (12, 1), (11, -6)])
        |> picture.fill(.Rgb((150, 30, 40)))

    teeth =
        picture.polygon([(3, 0.3), (4, -1.5), (5, 0.4), (6, -1.5), (7, 0.5), (8, -1.5), (9, 0.7)])
        |> picture.fill(.White)

    chin =
        picture.curve([(0, 0), (11, 0), (9, -3), (0, -3.5)])
        |> picture.fill(color)

    jaw =
        if gape < 0.05 then
            mouth
        else
            [
                picture.stretch(throat, 100%, gape),
                picture.stretch(teeth, 100%, gape),
                picture.turn(chin, Angle.degrees(-28 * gape)),
            ]
            |> picture.group()
            |> picture.move(14, -3)
        end

    picture.group([tail, fin, flipper, body, under, gills, jaw, eye(17, 3)])
    |> picture.turn(Angle.degrees(pose.swing(age - 5) * -0.3))
end

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

test "an enemy grows a tick older each step"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 100, y: 0}, .Crab)

    assert crab.age == 0
    assert Enemy.stepped(Enemy.stepped(crab, narwhal, 1), narwhal, 1).age == 2
end

test "a shark right of the narwhal rolls over, a quarter of the way each step"
    narwhal = Narwhal.new(Settings.built_in())
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    after = Enemy.stepped(shark, narwhal, 1)

    assert shark.roll == 1
    assert after.roll == 0.5
    assert pose.squeeze(after.roll) == 0.7
end

test "an enemy near the narwhal opens up a quarter of the way each step"
    narwhal = Narwhal.new(Settings.built_in())
    near = Enemy.stepped(Enemy.new(Place{x: 30, y: 0}, .Crab), narwhal, 1)
    far = Enemy.stepped(Enemy.new(Place{x: 150, y: 0}, .Crab), narwhal, 1)

    assert near.gape == 0.25
    assert far.gape == 0
end
// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float
    Nimbler Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
            .Nimbler(share)  -> "turns ${percent(share)} faster"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
            .Nimbler(share)  -> {..narwhal, turn: narwhal.turn * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net
    Pinwheel

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
            .Pinwheel -> Listing{name: "Pinwheel", price: 11.00, effect: .Nimbler(25%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
end

test "a pinwheel makes the narwhal turn a quarter faster"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Nimbler(25%), narwhal).turn == narwhal.turn * 1.25
    assert Effect.words(.Nimbler(25%)) == "turns 25% faster"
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
    reload: Float
    pickup: Float
    turn:   Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
            reload: 30,
            pickup: 25,
            turn:   1,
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
            pose: Pose.swum(narwhal.pose, narwhal.drift, drift),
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

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted, quick: narwhal.turn)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(Pose.aim(narwhal.pose), wanted) |> Angle.as_degrees() |> Float.abs()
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
            x: narwhal.place.x + Angle.cos(Pose.aim(narwhal.pose)) * reach,
            y: narwhal.place.y + Angle.sin(Pose.aim(narwhal.pose)) * reach,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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

test "the narwhal aims with its head, not its body"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Place{x: 50, y: 0}
    looking = {..narwhal, pose: {.., facing: Angle"30deg", neck: -30}}
    looking_away = {..narwhal, pose: {.., facing: Angle"30deg"}}

    assert Narwhal.aimed_at?(looking, crab)
    assert not Narwhal.aimed_at?(looking_away, crab)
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
//# How the narwhal looks from one tick to the next: which way it faces, how
//# far through a tail beat it is, and how its body bends and stretches. None
//# of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.{Drift, between}
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float
    lean:   Float
    surge:  Float
    neck:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1, lean: 0, surge: 0, neck: 0}
    end

    /// One tick of swimming, from the drift a tick ago to the drift now.
    fn swum(pose: Pose, before: Drift, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        // Speeding up stretches the narwhal and braking bunches it up: `surge`
        // follows how much faster it is than a tick ago: up to 30% longer, and
        // up to 15% shorter.
        quicker = between((Drift.speed(now) - Drift.speed(before)) * 2.5, -0.15, 0.3)

        {
            ..pose,
            age:    pose.age + 1,
            stroke: pose.stroke + beat,
            surge:  pose.surge + (quicker - pose.surge) * 18%,
        }
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    /// `quick` is how many times faster than usual the narwhal turns.
    fn turned(pose: Pose, wanted: Option<Angle>, quick: Float = 1) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle.degrees(5 * quick))
                None        -> pose.facing
            end

        // The head swings ahead of the body: up to 35 degrees to either side,
        // and up to 15 degrees a tick, three times as fast as the body turns.
        // `neck` is how far the head is turned from the body, in degrees.
        off =
            case wanted
                Some(angle) -> Angle.difference(facing, angle) |> Angle.as_degrees()
                None        -> 0.0
            end

        neck = pose.neck + between(between(off, -35, 35) - pose.neck, -15 * quick, 15 * quick)

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        // A quicker narwhal turns more degrees a tick and curls no harder.
        bent = turn * 2.4 / quick
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: eased(pose.roll, upright),
            lean: pose.lean + (bent - pose.lean) * share,
            neck:,
        }
    end

    /// Where the tusk points: the body's facing, turned by the neck.
    fn aim(pose: Pose) -> Angle
        Angle.degrees(Angle.as_degrees(pose.facing) + pose.neck)
    end

    /// The narwhal at 0, 0, its body along its facing and its tusk along its
    /// aim.
    fn draw(pose: Pose) -> Picture
        // While it speeds up, the tail beats up to 90% harder.
        kick = 1 + between(pose.surge, 0, 0.3) * 3

        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image.
        thick = squeeze(pose.roll)

        // Mirrored, the narwhal's up is down, so the curl is drawn the other
        // way to stay on the turn's side.
        curled = if thick < 0 then 0 - pose.lean else pose.lean
        // Each part is stretched first and bent by the neck after, so a turned
        // head keeps its shape. A surge makes the narwhal longer and thinner;
        // braking, shorter and fatter.
        long = 1 + pose.surge
        tall = thick * (1 - pose.surge)
        nod = pose.neck

        [
            tail(pose.stroke, curled, kick) |> carried(-22, 0, nod, long, tall),
            tusk() |> carried(4, 0, nod, long, tall),
            body(pose.stroke, curled, nod, long, tall),
            flipper(pose.stroke, curled) |> carried(-2, -6, nod, long, tall),
            eye(pose.age) |> carried(4, 0, nod, long, tall),
        ]
        |> picture.group()
        |> picture.turn(pose.facing)
    end
end

/// A number a quarter of the way nearer to where it is heading. Done each
/// tick, it starts fast and settles.
fn eased(now: Float, toward: Float) -> Float
    now + (toward - now) * 25%
end

/// How tall a rolling swimmer is drawn, from its roll. It is never thinner
/// than 70%: a flat picture squeezed to nothing is a line, and a real
/// narwhal rolling over is not.
fn squeeze(roll: Float) -> Float
    case
        roll < -0.7 -> roll
        roll < 0    -> -0.7
        roll < 0.7  -> 0.7
        _           -> roll
    end
end

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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

// `lean` is how far a turn curls the body, on top of the swing, and `kick`
// is how much harder the tail beats while the narwhal speeds up.
fn tail(tick: Int, lean: Float, kick: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The tail swings from its base, and tips over by the slope of the curl
    // where it joins the body, so the curve carries on through it.
    tip = Angle.atan(lean * 0.057) |> Angle.as_degrees()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5 * kick - tip))
    |> picture.move(-22, 2.5 + curl(-22, pull))
end

// The neck bends the body along its middle line, from behind the shoulders
// at -18 to the head at 4, by `nod` degrees in all. The bend eases in and out,
// so the back has no corner where it starts. A point keeps its distance from
// the middle line, so the body stays as thick as it was: the outside of the
// bend spreads and the inside gathers. `long` is how much the narwhal is
// stretched from nose to tail, which stretches the bend too.
//! assert Iter.all_match?([-35.0, 10, 35], fn nod -> bent(-20, 3, nod, 1) == (-20, 3))
//
fn bent(x: Float, y: Float, nod: Float, long: Float) -> (Float, Float)
    from = -18 * long
    span = 22 * long

    // How far into the bend the point is, and how far past either end.
    into = between(x - from, 0, span)
    past = x - from - into
    by = turned_by(into / span, nod)

    // The middle line up to the point, walked in 8 steps, each along the way
    // the line heads at the step's middle.
    step = into / 8
    middles = Iter.map(0..8, fn n -> turned_by((Int.to_float(n) + 0.5) * step / span, nod))
    along = Iter.sum_by(middles, Angle.cos) * step
    across = Iter.sum_by(middles, Angle.sin) * step

    (
        from + along + past * Angle.cos(by) - y * Angle.sin(by),
        across + past * Angle.sin(by) + y * Angle.cos(by),
    )
end

// How far the body has turned a `share` of the way through the bend: slowly
// at first, fastest in the middle, slowly at the end.
fn turned_by(share: Float, nod: Float) -> Angle
    Angle.degrees(nod * share * share * (3 - 2 * share))
end

// A part drawn for a narwhal at rest, stretched as the narwhal is and then
// carried to its place on the bent body: the point `x`, `y` it sits at goes
// where the bend sends it, and the part turns as far as the body has turned
// there.
fn carried(part: Picture, x: Float, y: Float, nod: Float, long: Float, tall: Float) -> Picture
    (to_x, to_y) = bent(x * long, y * tall, nod, long)
    share = between((x + 18) / 22, 0, 1)

    // A picture turns where it is, so the part goes in a group, which turns
    // about the group's 0, 0.
    [picture.move(part, 0 - x, 0 - y)]
    |> picture.group()
    |> picture.stretch(long, tall)
    |> picture.turn(turned_by(share, nod))
    |> picture.move(to_x, to_y)
end

fn body(tick: Int, lean: Float, nod: Float, long: Float, tall: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The body at rest. Each point is pulled by the curl at its place,
    // stretched, and then bent by the neck.
    still: List<(Float, Float)> = [
        (11,    0),
        (10.2,  3.6),
        (8,     6.5),
        (4.8,   8.6),
        (1,     9.5),
        (-3.5,  9.4),
        (-8,    8.5),
        (-12,   7.1),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-12.5, -4.9),
        (-8,    -7),
        (-3.5,  -8.4),
        (1,     -9),
        (4.8,   -8.3),
        (8,     -6.5),
        (10.2,  -3.6),
    ]

    still
    |> Iter.map(fn (x, y) -> bent(x * long, (y + curl(x, pull)) * tall, nod, long))
    |> Iter.to_list()
    |> picture.curve()
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int, lean: Float) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5 + lean))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(-3, 1.7), (25, 0), (-3, -1.7)])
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift.still(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

test "the lean eases toward a turn and back to 0"
    turning = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    easing = Pose.turned(turning, None)
    settled = Iter.reduce(1..=100, easing, fn pose, _ -> Pose.turned(pose, None))

    assert turning.lean > 0 and turning.lean < 12
    assert easing.lean > 0 and easing.lean < turning.lean
    assert Float.equal_within?(settled.lean, 0, 0.01)
end

test "the head never turns more than 35 degrees from the body"
    necks =
        Iter.scan(0..40, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"150deg")))
        |> Iter.map(fn pose -> Float.abs(pose.neck))

    assert Iter.all_match?(necks, fn neck -> neck <= 35)
    assert Iter.any_match?(necks, fn neck -> neck == 35)
end

test "turning a quarter turn, the head is nearer the target than the body after 3 ticks"
    three = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    body = Angle.difference(three.facing, Angle"90deg") |> Angle.as_degrees()
    head = Angle.difference(Pose.aim(three), Angle"90deg") |> Angle.as_degrees()

    assert Float.abs(head) < Float.abs(body)
end

test "with nothing wanted, the head turns back to the body"
    turned = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    back = Iter.reduce(0..3, turned, fn pose, _ -> Pose.turned(pose, None))

    assert turned.neck == 35
    assert back.neck == 0
end

test "with no nod, the bend leaves a point where it was"
    (x, y) = bent(3, 2, 0, 1)

    assert Float.equal_within?(x, 3, 0.001)
    assert Float.equal_within?(y, 2, 0.001)
end

test "a quicker narwhal turns farther each tick and curls no harder"
    usual = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    quick = Pose.turned(Pose.fresh(), Some(Angle"90deg"), quick: 2)

    assert usual.facing == Angle"5deg"
    assert quick.facing == Angle"10deg"
    assert Float.equal_within?(quick.lean, usual.lean, 0.001)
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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]
        skip = NonNegativeInt.option_from(Int.remainder(number, 6)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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

Press **Play**. The crabs scuttle toward the narwhal and open their
claws as they close in. From wave 2, the sharks sweep their tails, turn
to face the narwhal and open their jaws.

## Change it

Make these changes, and press **Play** after each.

1. In `Pose.turned`, change `turn * 2.4` to `turn * 12`. Every turn
   bends the narwhal into a hook. Then make it `turn * 0`: the narwhal
   turns stiff as a board, as in chapter 35. Put back 2.4.
2. In `Pose.swum`, change `* 2.5, -0.15, 0.3` to `* 10, -0.8, 0.8`. The
   narwhal stretches into a noodle when it sets off and squashes flat
   when it stops. Then make it `* 2.5, 0, 0`: it never stretches. Put
   back `* 2.5, -0.15, 0.3`.
3. In `Cue.over?`, change 20 to 1: every cue shows for one tick, too
   short to see. Then make it 120, and in the `.Pop` arm of `Cue.draw`,
   change `age / 20` to `age / 120`: rings swell across the arena and
   pile up. Put back both 20s.
4. In `Fight.draw`, delete the line that draws the cues. The fight looks
   as it did in chapter 35, and it plays exactly the same. Put it back.
5. Press **Reset to this step** above your program, and then **Are you
   sure?**. Your program is back as it was before these changes.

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

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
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
        dollars: 0.00,
        earned:  0.00,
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
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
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

    earned = game.earned + outcome.found
    after = {..game, narwhal: bitten, dollars: game.dollars + outcome.found, earned:}

    if Narwhal.beaten?(bitten) then
        {..after, phase: .Over, runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half.
fn shop_opened(game: Game, fight: Fight) -> Game
    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(Shop.open(game.wave.number)),
    }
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
        runs:    [hud.Run{wave: 3, earned: 12.00}],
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
    shopping = {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping, {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping.dollars
    assert step(bought, held).dollars == bought.dollars
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), []), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

once gold: picture.Color = .Rgb((255, 200, 60))
once pale: picture.Color = .Rgb((170, 205, 235))

/// The card itself. One with a discount has a gold edge.
fn frame(discount: Option<Decimal>) -> Picture
    edge =
        if discount is Some(_) then
            gold
        else
            picture.Color.Rgb((90, 130, 170))
        end

    picture.rectangle(100, 124)
    |> picture.fill(.Rgb((30, 62, 98)))
    |> picture.outline(edge, 2)
end

/// The key that buys the card in this slot: 1, 2 or 3.
fn key(slot: Int) -> Picture
    [
        picture.circle(10) |> picture.fill(.White),
        picture.text("${slot + 1}") |> picture.scale(45%) |> picture.fill(.Black),
    ]
    |> picture.group()
    |> picture.move(0, 42)
end

/// The price: green when the player can pay it, red when not.
fn price(amount: Decimal, affordable: Bool) -> Picture
    color =
        if affordable then
            picture.Color.Rgb((140, 230, 150))
        else
            picture.Color.Rgb((255, 140, 130))
        end

    picture.text("${amount}")
    |> picture.scale(55%)
    |> picture.fill(color)
    |> picture.move(0, -28)
end

/// "25% off", under the price of a card with a discount.
fn badge(discount: Option<Decimal>) -> Picture
    case discount
        Some(share) ->
            screen.words("${Decimal.format_percent(share, Locale"en")} off", .Small, gold, 0, -46)

        None ->
            picture.empty
    end
end

/// A card that has been bought: dimmed, with its name and "Sold".
fn sold(name: Picture, discount: Option<Decimal>) -> Picture
    [frame(discount), name, screen.words("Sold", .Small, .White, 0, -8)]
    |> picture.group()
    |> picture.fade(60%)
end

// FILE: controls.nomi
//# The keys. `Controls.read` is the only function that names one.

import std::canvas.{self, Input, Key}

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

//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//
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

// FILE: cues.nomi
//# Short marks that show something just happened: an enemy beaten, a sand
//# dollar picked up, a bite.

import
    std::picture.{self, Picture}
    drops.Drop
    enemies.Enemy
    place.Place
    screen
end

enum Mark
    Pop Float
    Gain Decimal
    Ouch
end

struct Cue
    place: Place
    mark:  Mark
    age:   Int

    fn new(place: Place, mark: Mark) -> Cue
        Cue{place:, mark:, age: 0}
    end

    /// The ring where a beaten enemy was.
    fn pop(enemy: Enemy) -> Cue
        Cue.new(enemy.place, .Pop(Enemy.traits(enemy).size))
    end

    /// The amount that rises from a sand dollar picked up.
    fn gain(drop: Drop) -> Cue
        Cue.new(drop.place, .Gain(drop.worth))
    end

    fn aged(cue: Cue) -> Cue
        {..cue, age: cue.age + 1}
    end

    /// Whether the cue has been on screen for its 20 ticks.
    fn over?(cue: Cue) -> Bool
        cue.age >= 20
    end

    fn draw(cue: Cue) -> Picture
        age = Int.to_float(cue.age)

        case cue.mark
            .Pop(size) ->
                picture.circle(size + age)
                |> picture.fill(.Transparent)
                |> picture.outline(.White, 2)
                |> Place.moved_to(cue.place)
                |> picture.fade(age / 20)

            .Gain(worth) ->
                picture.text("+${worth}")
                |> picture.scale(40%)
                |> picture.fill(.Rgb((255, 215, 90)))
                |> picture.move(cue.place.x, cue.place.y + 8 + age)
                |> picture.fade(age / 20)

            .Ouch ->
                picture.rectangle(screen.wide, screen.high)
                |> picture.fill(.Red)
                |> picture.fade(60% + age / 50)
        end
    end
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
    worth: Decimal

    /// Whether the narwhal is close enough to pick the sand dollar up.
    fn near?(drop: Drop, narwhal: Narwhal) -> Bool
        Place.distance(drop.place, narwhal.place) < narwhal.pickup
    end

    fn big?(drop: Drop) -> Bool
        drop.worth > 1.00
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
    std::angle.Angle
    std::picture.{self, Picture}
    drops.Drop
    narwhal.Narwhal
    place.Place
    pose
    settings.Settings
end

struct Traits
    health: Int
    speed:  Float
    size:   Float
    worth:  Decimal
    color:  picture.Color
end

enum Kind
    Crab
    Shark

    fn traits(kind: Kind) -> Traits
        case kind
            .Crab  -> Traits{health: 1, speed: 1.2, size: 9, worth: 1.00, color: .Orange}
            .Shark -> Traits{health: 3, speed: 0.7, size: 22, worth: 5.00, color: .Gray}
        end
    end
end

struct Enemy
    place:  Place
    kind:   Kind
    health: Int
    stung:  Int
    age:    Int
    roll:   Float
    gape:   Float

    fn new(place: Place, kind: Kind) -> Enemy
        Enemy{place:, kind:, health: Kind.traits(kind).health, stung: 0, age: 0, roll: 1, gape: 0}
    end

    /// What every enemy of this one's kind is like.
    fn traits(enemy: Enemy) -> Traits
        Kind.traits(enemy.kind)
    end

    /// The enemy a tick later, nearer the narwhal at its speed times `boost`.
    fn stepped(enemy: Enemy, narwhal: Narwhal, boost: Float) -> Enemy
        upright = if narwhal.place.x < enemy.place.x then -1.0 else 1.0
        wide = if Place.distance(enemy.place, narwhal.place) < 60 then 1.0 else 0.0

        {
            ..enemy,
            place: Place.toward(enemy.place, narwhal.place, Enemy.traits(enemy).speed * boost),
            stung: if enemy.stung > 0 then enemy.stung - 1 else 0,
            age:   enemy.age + 1,
            roll:  pose.eased(enemy.roll, upright),
            gape:  pose.eased(enemy.gape, wide),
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
                .Crab ->
                    crab(color, enemy.age, enemy.gape)

                .Shark ->
                    pointed(
                        shark(color, enemy.age, enemy.gape),
                        enemy.roll,
                        enemy.place,
                        narwhal.place,
                    )
            end

        Place.moved_to(shape, enemy.place)
    end
end

// A shape drawn facing right, turned to point from one place at another.
// Rolled over, it is mirrored top to bottom first, so that pointing left
// its belly stays down.
fn pointed(shape: Picture, roll: Float, from: Place, to: Place) -> Picture
    shape
    |> picture.stretch(100%, pose.squeeze(roll))
    |> picture.turn(Angle.atan2(to.y - from.y, to.x - from.x))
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

// A crab scuttles: each leg swings about where it joins the shell, and its
// neighbors swing the other way, which is what `beat` says. The legs swing
// four times as fast as the narwhal's tail. Each claw has two fingers,
// which open as `gape` goes from 0 to 1.
fn crab(color: picture.Color, age: Int, gape: Float) -> Picture
    shell =
        picture.curve([(-9, 0), (-6, 5), (6, 5), (9, 0), (6, -5), (-6, -5)])
        |> picture.fill(color)

    legs: List<(Float, Float, Float, Float, Float)> = [
        (-9, 1,  -6, 1,  1),
        (9,  1,  6,  1,  -1),
        (-8, -2, -6, -2, -1),
        (8,  -2, 6,  -2, 1),
        (-7, -4, -5, -4, 1),
        (7,  -4, 5,  -4, -1),
        (-5, -5, -3, -5, -1),
        (5,  -5, 3,  -5, 1),
    ]

    step = pose.swing(age * 4) * 2

    walking =
        legs
        |> Iter.map(fn (x, y, across, up, beat) ->
            picture.line(across, up)
            |> picture.outline(color, 2)
            |> picture.turn(Angle.degrees(step * beat))
            |> picture.move(x, y)
        end)
        |> Iter.to_list()
        |> picture.group()

    limbs: List<(Float, Float, Float, Float)> = [
        (-7, 3, -5, 6),
        (7,  3, 5,  6),
        (-3, 4, 0,  5),
        (3,  4, 0,  5),
    ]

    still =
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
        |> Iter.map(fn x -> picture.move(claw(color, gape), x, 10))
        |> Iter.to_list()
        |> picture.group()

    picture.group([walking, still, claws, shell, eye(-3, 10), eye(3, 10)])
end

// A claw is a palm and two pointed fingers, which turn apart about where
// they join the palm.
fn claw(color: picture.Color, gape: Float) -> Picture
    apart = 4 + 30 * gape

    fingers =
        [1.0, -1.0]
        |> Iter.map(fn side ->
            picture.polygon([(-1.7, 0), (1.7, 0), (0, 8)])
            |> picture.fill(color)
            |> picture.turn(Angle.degrees(apart * side))
            |> picture.move(-1.4 * side, 2.5)
        end)
        |> Iter.to_list()
        |> picture.group()

    palm =
        picture.oval(6, 8)
        |> picture.fill(color)

    picture.group([fingers, palm])
end

// A shark's tail sweeps about where it joins the body, and the whole shark
// rocks a little the other way, a beat late. Its jaw drops as `gape`
// goes from 0 to 1.
fn shark(color: picture.Color, age: Int, gape: Float) -> Picture
    belly = picture.Color.Rgb((225, 230, 235))

    tail =
        picture.curve([(0, 0), (-11, 12), (-14, 13), (-8, 1), (-12, -9), (-9, -9)])
        |> picture.fill(color)
        |> picture.turn(Angle.degrees(pose.swing(age) * 2))
        |> picture.move(-22, 0)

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

    throat =
        picture.polygon([(0, 0), (12, 1), (11, -6)])
        |> picture.fill(.Rgb((150, 30, 40)))

    teeth =
        picture.polygon([(3, 0.3), (4, -1.5), (5, 0.4), (6, -1.5), (7, 0.5), (8, -1.5), (9, 0.7)])
        |> picture.fill(.White)

    chin =
        picture.curve([(0, 0), (11, 0), (9, -3), (0, -3.5)])
        |> picture.fill(color)

    jaw =
        if gape < 0.05 then
            mouth
        else
            [
                picture.stretch(throat, 100%, gape),
                picture.stretch(teeth, 100%, gape),
                picture.turn(chin, Angle.degrees(-28 * gape)),
            ]
            |> picture.group()
            |> picture.move(14, -3)
        end

    picture.group([tail, fin, flipper, body, under, gills, jaw, eye(17, 3)])
    |> picture.turn(Angle.degrees(pose.swing(age - 5) * -0.3))
end

test "a shark takes three hits to beat"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    one = Enemy.hit(shark, 1)
    two = Enemy.hit(one, 1)
    three = Enemy.hit(two, 1)

    assert two.health == 1
    assert Enemy.beaten?(three)
end

test "a crab touches the narwhal closer than 19, and not at 19"
    narwhal = Narwhal.new(Settings.built_in())

    assert Enemy.touching?(Enemy.new(Place{x: 18.9, y: 0}, .Crab), narwhal)
    assert not Enemy.touching?(Enemy.new(Place{x: 19, y: 0}, .Crab), narwhal)
end

test "an enemy leaves a sand dollar where it was, worth what its kind is worth"
    crab = Enemy.new(Place{x: 10, y: 20}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)

    assert Enemy.dropped(crab) == Drop{place: Place{x: 10, y: 20}, worth: 1.00}
    assert Enemy.dropped(shark).worth == 5.00
end

test "an enemy grows a tick older each step"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 100, y: 0}, .Crab)

    assert crab.age == 0
    assert Enemy.stepped(Enemy.stepped(crab, narwhal, 1), narwhal, 1).age == 2
end

test "a shark right of the narwhal rolls over, a quarter of the way each step"
    narwhal = Narwhal.new(Settings.built_in())
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    after = Enemy.stepped(shark, narwhal, 1)

    assert shark.roll == 1
    assert after.roll == 0.5
    assert pose.squeeze(after.roll) == 0.7
end

test "an enemy near the narwhal opens up a quarter of the way each step"
    narwhal = Narwhal.new(Settings.built_in())
    near = Enemy.stepped(Enemy.new(Place{x: 30, y: 0}, .Crab), narwhal, 1)
    far = Enemy.stepped(Enemy.new(Place{x: 150, y: 0}, .Crab), narwhal, 1)

    assert near.gape == 0.25
    assert far.gape == 0
end
// FILE: fight.nomi
//# One wave's fight: the enemies, shots, sand dollars and cues in the
//# arena, and what one tick does to them.

import
    std::picture.{self, Picture}
    cues.Cue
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
    found: Decimal
end

struct Fight
    wave:     Wave
    enemies:  List<Enemy>
    shots:    List<Shot>
    drops:    List<Drop>
    cues:     List<Cue>
    age:      Int
    cooldown: Float

    /// A fight in `wave`, with nothing in the water yet.
    fn new(wave: Wave) -> Fight
        Fight{wave:, enemies: [], shots: [], drops: [], cues: [], age: 0, cooldown: 0}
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
    /// arrive, the enemies advance, the narwhal fires, shots land, enemies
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
        {
            ..fight,

            cues: fight.cues
            |> Iter.map(Cue.aged)
            |> Iter.filter(fn cue -> not Cue.over?(cue))
            |> Iter.to_list(),

            age:      fight.age + 1,
            cooldown: if fight.cooldown > 0 then fight.cooldown - 1 else 0,
        }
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

    fn fired(fight: Fight, narwhal: Narwhal) -> Fight
        flying =
            fight.shots
            |> Iter.map(Shot.moved)
            |> Iter.filter(fn shot -> not Shot.spent?(shot))
            |> Iter.to_list()

        case Narwhal.target(narwhal, fight.enemies)
            Some(enemy) when fight.cooldown == 0 and Narwhal.aimed_at?(narwhal, enemy.place) ->
                {..fight, shots: [..flying, Shot.aimed(narwhal, enemy)], cooldown: narwhal.reload}

            _ ->
                {..fight, shots: flying}
        end
    end

    // Every shot that reaches an enemy hits it and is gone. A beaten enemy
    // leaves a sand dollar and a cue.
    fn struck(fight: Fight) -> Fight
        hit = [..Iter.map(fight.enemies, fn enemy -> Enemy.hit(enemy, Fight.hits_on(fight, enemy)))]
        beaten = [..Iter.filter(hit, Enemy.beaten?)]

        {
            ..fight,
            enemies: [..Iter.filter(hit, fn enemy -> not Enemy.beaten?(enemy))],
            shots:   [..Iter.filter(fight.shots, fn shot -> not Fight.landed?(fight, shot))],
            drops:   [..fight.drops, ..Iter.map(beaten, Enemy.dropped)],
            cues:    [..fight.cues, ..Iter.map(beaten, Cue.pop)],
        }
    end

    fn hits_on(fight: Fight, enemy: Enemy) -> Int
        Iter.count(Iter.filter(fight.shots, fn shot -> Shot.hit?(shot, enemy)))
    end

    fn landed?(fight: Fight, shot: Shot) -> Bool
        Iter.any_match?(fight.enemies, fn enemy -> Shot.hit?(shot, enemy))
    end

    // The enemies touching the narwhal. Each bites once and is gone.
    fn biting(fight: Fight, narwhal: Narwhal) -> List<Enemy>
        [..Iter.filter(fight.enemies, fn enemy -> Enemy.touching?(enemy, narwhal))]
    end

    fn bitten(fight: Fight, narwhal: Narwhal) -> Fight
        ouch =
            if Iter.empty?(Fight.biting(fight, narwhal)) then
                []
            else
                [Cue.new(narwhal.place, .Ouch)]
            end

        {
            ..fight,
            enemies: [
                ..Iter.filter(fight.enemies, fn enemy -> not Enemy.touching?(enemy, narwhal))
            ],
            cues: [..fight.cues, ..ouch],
        }
    end

    // The sand dollars close enough for the narwhal to pick up.
    fn in_reach(fight: Fight, narwhal: Narwhal) -> List<Drop>
        [..Iter.filter(fight.drops, fn drop -> Drop.near?(drop, narwhal))]
    end

    fn gathered(fight: Fight, narwhal: Narwhal) -> Fight
        {
            ..fight,
            drops: [..Iter.filter(fight.drops, fn drop -> not Drop.near?(drop, narwhal))],
            cues:  [..fight.cues, ..Iter.map(Fight.in_reach(fight, narwhal), Cue.gain)],
        }
    end

    /// What the sand dollars still lying in the arena are worth.
    fn left_over(fight: Fight) -> Decimal
        total(fight.drops)
    end

    /// Where the narwhal's tusk points: at the enemy it has chosen, if there is one.
    fn aim(fight: Fight, narwhal: Narwhal) -> Option<Place>
        Narwhal.chosen(narwhal, fight.enemies) |> Option.map(.place)
    end

    fn draw(fight: Fight, narwhal: Narwhal) -> Picture
        [
            ..Iter.map(fight.drops, Drop.draw),
            ..Iter.map(fight.enemies, fn enemy -> Enemy.draw(enemy, narwhal)),
            ..Iter.map(fight.shots, Shot.draw),
            ..Iter.map(fight.cues, Cue.draw)
        ]
        |> picture.group()
    end
end

fn total(drops: List<Drop>) -> Decimal
    drops
    |> Iter.map(fn drop -> drop.worth)
    |> Iter.sum()
end

test "with no shots and no enemies nothing lands"
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: -50, y: 0}, dx: 0, dy: 0, life: 12}
    unshot = {..empty, enemies: [crab]}
    unopposed = {..empty, shots: [shot]}

    assert Fight.struck(empty) == empty
    assert Fight.hits_on(unshot, crab) == 0
    assert Fight.struck(unshot).enemies == [crab]
    assert Fight.struck(unopposed).shots == [shot]
end

test "a shot hits the enemy it touches and no other"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 100, y: 0}, .Shark)
    shot = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab, shark], shots: [shot]}

    assert Fight.hits_on(fight, crab) == 1
    assert Fight.hits_on(fight, shark) == 0
end

test "two shots on one enemy are two hits"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    left = Shot{place: Place{x: -5, y: 0}, dx: 0, dy: 0, life: 12}
    right = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [left, right]}

    assert Fight.hits_on(fight, shark) == 2
end

test "a shot that lands is gone and one that misses flies on"
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    near = Shot{place: Place{x: 5, y: 0}, dx: 0, dy: 0, life: 12}
    far = Shot{place: Place{x: 100, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [shark], shots: [near, far]}

    assert Fight.landed?(fight, near)
    assert not Fight.landed?(fight, far)
    assert Fight.struck(fight).shots == [far]
end

test "a new shot joins those in flight, and a shot at the end of its life is gone"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    flying = Shot{place: Place{x: 0, y: 0}, dx: 1, dy: 0, life: 12}
    last = Shot{place: Place{x: 0, y: 0}, dx: -1, dy: 0, life: 1}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [flying, last]}

    assert Fight.fired(fight, narwhal).shots == [Shot.moved(flying), Shot.aimed(narwhal, crab)]
end

test "nothing fires while reloading, and one fires when the reload ends"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    loading = {..Fight.new(Wave.at(1)), enemies: [crab], cooldown: 2}
    waiting = loading |> Fight.ticked() |> Fight.fired(narwhal)
    ready = waiting |> Fight.ticked() |> Fight.fired(narwhal)

    assert waiting.shots == []
    assert ready.shots == [Shot.aimed(narwhal, crab)]
    assert ready.cooldown == narwhal.reload
end

test "nothing fires with no enemy in range"
    narwhal = Narwhal.new(Settings.built_in())
    empty = Fight.new(Wave.at(1))
    crab = Enemy.new(Place{x: 200, y: 0}, .Crab)
    beyond = {..empty, enemies: [crab]}

    assert Fight.fired(empty, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).shots == []
    assert Fight.fired(beyond, narwhal).cooldown == 0
end

test "a narwhal pointing at its target fires"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == [Shot.aimed(narwhal, crab)]
end

test "a narwhal pointing away does not fire, and turns toward its target"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Enemy.new(Place{x: -50, y: 0}, .Crab)
    fight = {..Fight.new(Wave.at(1)), enemies: [crab]}

    assert Fight.fired(fight, narwhal).shots == []
    assert Fight.fired(fight, narwhal).cooldown == 0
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
    near = Drop{place: Place{x: 20, y: 0}, worth: 1.00}
    far = Drop{place: Place{x: 30, y: 0}, worth: 1.00}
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

test "a cue ages each tick, and one at the end of its life is gone"
    young = Cue.new(Place{x: 0, y: 0}, .Ouch)
    old = {..young, age: 19}
    fight = {..Fight.new(Wave.at(1)), cues: [young, old]}

    assert Fight.ticked(fight).cues == [Cue.aged(young)]
end

test "a beaten enemy leaves a pop where it was"
    crab = Enemy.new(Place{x: 50, y: 0}, .Crab)
    shot = Shot{place: Place{x: 50, y: 0}, dx: 0, dy: 0, life: 12}
    fight = {..Fight.new(Wave.at(1)), enemies: [crab], shots: [shot]}

    assert Fight.struck(fight).cues == [Cue.new(Place{x: 50, y: 0}, .Pop(9))]
end

// FILE: hud.nomi
//# The row along the top of the arena: hearts, the wave and its clock, and
//# the sand dollars. The game over card is here too.

import
    std::picture.{self, Picture}
    screen
end

// A finished run: the wave it reached and the sand dollars it gathered.
struct Run
    wave:   Int
    earned: Decimal
end

// How far the top row sits above the middle of the screen.
once row: Float = screen.high / 2 - 14

/// The top row: the hearts, the wave and the sand dollars.
fn draw(health: Int, wave: Int, dollars: Decimal) -> Picture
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
    |> Iter.sort_by(.Descending, fn run -> (run.wave, run.earned))
    |> Iter.take(3)
    |> Iter.to_list()
end

fn board(runs: List<Run>) -> Picture
    best(runs)
    |> Iter.with_index()
    |> Iter.map(fn (n, run) ->
        screen.words(
            "${n + 1}.  Wave ${run.wave}   ${run.earned}",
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
        Run{wave: 2, earned: 9.00},
        Run{wave: 7, earned: 80.00},
        Run{wave: 4, earned: 30.00},
        Run{wave: 4, earned: 41.50},
    ]

    assert Iter.map(best(runs), fn run -> run.wave) |> Iter.to_list() == [7, 4, 4]
    assert Iter.map(best(runs), fn run -> run.earned) |> Iter.to_list() == [80.00, 41.50, 30.00]
end

test "the hearts are as many as the health"
    shapes = picture.steps(hearts(3))

    assert Iter.count(Iter.filter(shapes, fn step -> step is .Polygon{..})) == 3
    assert picture.steps(hearts(0)) == []
end

// FILE: items.nomi
//# The things the shop sells and what each one does to the narwhal.

import
    narwhal.Narwhal
    settings.Settings
end

enum Effect
    Faster Float
    Farther Float
    Sooner Float
    Tougher Int
    Wider Float
    Nimbler Float

    /// What the effect does, in a few words for its card.
    //! assert Effect.words(.Tougher(2)) == "+2 health"
    //! assert Effect.words(.Faster(20%)) == "+20% speed"
    //
    fn words(effect: Effect) -> String
        case effect
            .Faster(share)   -> "+${percent(share)} speed"
            .Farther(share)  -> "+${percent(share)} range"
            .Sooner(share)   -> "fires ${percent(share)} sooner"
            .Tougher(hearts) -> "+${hearts} health"
            .Wider(share)    -> "+${percent(share)} pickup"
            .Nimbler(share)  -> "turns ${percent(share)} faster"
        end
    end

    /// The narwhal, with the one thing the effect changes changed.
    fn applied(effect: Effect, narwhal: Narwhal) -> Narwhal
        case effect
            .Faster(share)   -> {..narwhal, speed: narwhal.speed * (1 + share)}
            .Farther(share)  -> {..narwhal, range: narwhal.range * (1 + share)}
            .Sooner(share)   -> {..narwhal, reload: narwhal.reload * (1 - share)}
            .Tougher(hearts) -> {..narwhal, health: narwhal.health + hearts}
            .Wider(share)    -> {..narwhal, pickup: narwhal.pickup * (1 + share)}
            .Nimbler(share)  -> {..narwhal, turn: narwhal.turn * (1 + share)}
        end
    end
end

struct Listing
    name:   String
    price:  Decimal
    effect: Effect
end

enum Item
    Flippers
    Spyglass
    HotSauce
    Shell
    Net
    Pinwheel

    /// The item's name, its price and what it does.
    fn listing(item: Item) -> Listing
        case item
            .Flippers -> Listing{name: "Flippers", price: 8.00, effect: .Faster(20%)}
            .Spyglass -> Listing{name: "Spyglass", price: 10.00, effect: .Farther(20%)}
            .HotSauce -> Listing{name: "Hot sauce", price: 12.00, effect: .Sooner(20%)}
            .Shell    -> Listing{name: "Shell", price: 6.00, effect: .Tougher(2)}
            .Net      -> Listing{name: "Net", price: 5.00, effect: .Wider(30%)}
            .Pinwheel -> Listing{name: "Pinwheel", price: 11.00, effect: .Nimbler(25%)}
        end
    end
end

fn percent(share: Float) -> String
    Float.format_percent(share, Locale"en")
end

test "each effect changes one thing about the narwhal"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Tougher(2), narwhal).health == narwhal.health + 2
    assert Effect.applied(.Faster(20%), narwhal).speed == narwhal.speed * 1.2
    assert Effect.applied(.Sooner(20%), narwhal).reload == narwhal.reload * 0.8
end

test "a pinwheel makes the narwhal turn a quarter faster"
    narwhal = Narwhal.new(Settings.built_in())

    assert Effect.applied(.Nimbler(25%), narwhal).turn == narwhal.turn * 1.25
    assert Effect.words(.Nimbler(25%)) == "turns 25% faster"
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
    reload: Float
    pickup: Float
    turn:   Float

    /// A narwhal in the middle of the arena, as `settings` says it starts.
    fn new(settings: Settings) -> Narwhal
        Narwhal{
            place:  Place{x: 0, y: 0},
            drift:  Drift.still(),
            pose:   Pose.fresh(),
            health: settings.hearts,
            speed:  settings.speed,
            range:  settings.range,
            reload: 30,
            pickup: 25,
            turn:   1,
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
            pose: Pose.swum(narwhal.pose, narwhal.drift, drift),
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

        {..narwhal, pose: Pose.turned(narwhal.pose, wanted, quick: narwhal.turn)}
    end

    // How many degrees the tusk is from pointing at a place.
    fn off(narwhal: Narwhal, at: Place) -> Float
        wanted = Angle.atan2(at.y - narwhal.place.y, at.x - narwhal.place.x)

        Angle.difference(Pose.aim(narwhal.pose), wanted) |> Angle.as_degrees() |> Float.abs()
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
            x: narwhal.place.x + Angle.cos(Pose.aim(narwhal.pose)) * reach,
            y: narwhal.place.y + Angle.sin(Pose.aim(narwhal.pose)) * reach,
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

    far = Iter.reduce(0..600, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, right)
    end)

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

test "the narwhal aims with its head, not its body"
    narwhal = Narwhal.new(Settings.built_in())
    crab = Place{x: 50, y: 0}
    looking = {..narwhal, pose: {.., facing: Angle"30deg", neck: -30}}
    looking_away = {..narwhal, pose: {.., facing: Angle"30deg"}}

    assert Narwhal.aimed_at?(looking, crab)
    assert not Narwhal.aimed_at?(looking_away, crab)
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
//# How the narwhal looks from one tick to the next: which way it faces, how
//# far through a tail beat it is, and how its body bends and stretches. None
//# of it changes the game's rules.

import
    std::angle.Angle
    std::picture.{self, Picture}
    place.{Drift, between}
end

struct Pose
    age:    Int
    stroke: Int
    facing: Angle
    roll:   Float
    lean:   Float
    surge:  Float
    neck:   Float

    fn fresh() -> Pose
        Pose{age: 0, stroke: 0, facing: Angle"0deg", roll: 1, lean: 0, surge: 0, neck: 0}
    end

    /// One tick of swimming, from the drift a tick ago to the drift now.
    fn swum(pose: Pose, before: Drift, now: Drift) -> Pose
        // The tail beats only while the narwhal moves.
        beat = if Drift.speed(now) > 0.2 then 1 else 0

        // Speeding up stretches the narwhal and braking bunches it up: `surge`
        // follows how much faster it is than a tick ago: up to 30% longer, and
        // up to 15% shorter.
        quicker = between((Drift.speed(now) - Drift.speed(before)) * 2.5, -0.15, 0.3)

        {
            ..pose,
            age:    pose.age + 1,
            stroke: pose.stroke + beat,
            surge:  pose.surge + (quicker - pose.surge) * 18%,
        }
    end

    /// One tick of turning toward the angle that is wanted, if there is one,
    /// the short way around. The roll is 1 when the narwhal is upright and -1
    /// when it is mirrored; facing left it rolls over, a quarter of the way
    /// each tick, so it never swims on its back.
    /// `quick` is how many times faster than usual the narwhal turns.
    fn turned(pose: Pose, wanted: Option<Angle>, quick: Float = 1) -> Pose
        facing =
            case wanted
                Some(angle) -> Angle.toward(pose.facing, angle, Angle.degrees(5 * quick))
                None        -> pose.facing
            end

        // The head swings ahead of the body: up to 35 degrees to either side,
        // and up to 15 degrees a tick, three times as fast as the body turns.
        // `neck` is how far the head is turned from the body, in degrees.
        off =
            case wanted
                Some(angle) -> Angle.difference(facing, angle) |> Angle.as_degrees()
                None        -> 0.0
            end

        neck = pose.neck + between(between(off, -35, 35) - pose.neck, -15 * quick, 15 * quick)

        upright = if Angle.cos(facing) < 0 then -1.0 else 1.0

        // Turning curls the body toward the turn: `lean` is how far the tail
        // end is pulled to the turn's side, up to 12, from how many degrees
        // the narwhal turned this tick. It curls quickly and straightens
        // slowly.
        turn = Angle.difference(pose.facing, facing) |> Angle.as_degrees()
        // A quicker narwhal turns more degrees a tick and curls no harder.
        bent = turn * 2.4 / quick
        share: Float = if Float.abs(bent) > Float.abs(pose.lean) then 35% else 8%

        {
            ..pose,
            facing:,
            roll: eased(pose.roll, upright),
            lean: pose.lean + (bent - pose.lean) * share,
            neck:,
        }
    end

    /// Where the tusk points: the body's facing, turned by the neck.
    fn aim(pose: Pose) -> Angle
        Angle.degrees(Angle.as_degrees(pose.facing) + pose.neck)
    end

    /// The narwhal at 0, 0, its body along its facing and its tusk along its
    /// aim.
    fn draw(pose: Pose) -> Picture
        // While it speeds up, the tail beats up to 90% harder.
        kick = 1 + between(pose.surge, 0, 0.3) * 3

        // The roll squeezes the narwhal from top to bottom and brings it back
        // as its mirror image.
        thick = squeeze(pose.roll)

        // Mirrored, the narwhal's up is down, so the curl is drawn the other
        // way to stay on the turn's side.
        curled = if thick < 0 then 0 - pose.lean else pose.lean
        // Each part is stretched first and bent by the neck after, so a turned
        // head keeps its shape. A surge makes the narwhal longer and thinner;
        // braking, shorter and fatter.
        long = 1 + pose.surge
        tall = thick * (1 - pose.surge)
        nod = pose.neck

        [
            tail(pose.stroke, curled, kick) |> carried(-22, 0, nod, long, tall),
            tusk() |> carried(4, 0, nod, long, tall),
            body(pose.stroke, curled, nod, long, tall),
            flipper(pose.stroke, curled) |> carried(-2, -6, nod, long, tall),
            eye(pose.age) |> carried(4, 0, nod, long, tall),
        ]
        |> picture.group()
        |> picture.turn(pose.facing)
    end
end

/// A number a quarter of the way nearer to where it is heading. Done each
/// tick, it starts fast and settles.
fn eased(now: Float, toward: Float) -> Float
    now + (toward - now) * 25%
end

/// How tall a rolling swimmer is drawn, from its roll. It is never thinner
/// than 70%: a flat picture squeezed to nothing is a line, and a real
/// narwhal rolling over is not.
fn squeeze(roll: Float) -> Float
    case
        roll < -0.7 -> roll
        roll < 0    -> -0.7
        roll < 0.7  -> 0.7
        _           -> roll
    end
end

/// How far the tail swings at `tick`: from -10 to 10 and back every 40 ticks.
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

// `lean` is how far a turn curls the body, on top of the swing, and `kick`
// is how much harder the tail beats while the narwhal speeds up.
fn tail(tick: Int, lean: Float, kick: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The tail swings from its base, and tips over by the slope of the curl
    // where it joins the body, so the curve carries on through it.
    tip = Angle.atan(lean * 0.057) |> Angle.as_degrees()

    picture.curve([(1, 0), (-5, 5.5), (-10, 7), (-7, 1.5), (-9, -4.5), (-5, -6)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(swing(tick - 5) * 2.5 * kick - tip))
    |> picture.move(-22, 2.5 + curl(-22, pull))
end

// The neck bends the body along its middle line, from behind the shoulders
// at -18 to the head at 4, by `nod` degrees in all. The bend eases in and out,
// so the back has no corner where it starts. A point keeps its distance from
// the middle line, so the body stays as thick as it was: the outside of the
// bend spreads and the inside gathers. `long` is how much the narwhal is
// stretched from nose to tail, which stretches the bend too.
//! assert Iter.all_match?([-35.0, 10, 35], fn nod -> bent(-20, 3, nod, 1) == (-20, 3))
//
fn bent(x: Float, y: Float, nod: Float, long: Float) -> (Float, Float)
    from = -18 * long
    span = 22 * long

    // How far into the bend the point is, and how far past either end.
    into = between(x - from, 0, span)
    past = x - from - into
    by = turned_by(into / span, nod)

    // The middle line up to the point, walked in 8 steps, each along the way
    // the line heads at the step's middle.
    step = into / 8
    middles = Iter.map(0..8, fn n -> turned_by((Int.to_float(n) + 0.5) * step / span, nod))
    along = Iter.sum_by(middles, Angle.cos) * step
    across = Iter.sum_by(middles, Angle.sin) * step

    (
        from + along + past * Angle.cos(by) - y * Angle.sin(by),
        across + past * Angle.sin(by) + y * Angle.cos(by),
    )
end

// How far the body has turned a `share` of the way through the bend: slowly
// at first, fastest in the middle, slowly at the end.
fn turned_by(share: Float, nod: Float) -> Angle
    Angle.degrees(nod * share * share * (3 - 2 * share))
end

// A part drawn for a narwhal at rest, stretched as the narwhal is and then
// carried to its place on the bent body: the point `x`, `y` it sits at goes
// where the bend sends it, and the part turns as far as the body has turned
// there.
fn carried(part: Picture, x: Float, y: Float, nod: Float, long: Float, tall: Float) -> Picture
    (to_x, to_y) = bent(x * long, y * tall, nod, long)
    share = between((x + 18) / 22, 0, 1)

    // A picture turns where it is, so the part goes in a group, which turns
    // about the group's 0, 0.
    [picture.move(part, 0 - x, 0 - y)]
    |> picture.group()
    |> picture.stretch(long, tall)
    |> picture.turn(turned_by(share, nod))
    |> picture.move(to_x, to_y)
end

fn body(tick: Int, lean: Float, nod: Float, long: Float, tall: Float) -> Picture
    pull = swing(tick) / 5 + lean

    // The body at rest. Each point is pulled by the curl at its place,
    // stretched, and then bent by the neck.
    still: List<(Float, Float)> = [
        (11,    0),
        (10.2,  3.6),
        (8,     6.5),
        (4.8,   8.6),
        (1,     9.5),
        (-3.5,  9.4),
        (-8,    8.5),
        (-12,   7.1),
        (-16,   5.5),
        (-23,   3.5),
        (-23.5, 1),
        (-17,   -2.5),
        (-12.5, -4.9),
        (-8,    -7),
        (-3.5,  -8.4),
        (1,     -9),
        (4.8,   -8.3),
        (8,     -6.5),
        (10.2,  -3.6),
    ]

    still
    |> Iter.map(fn (x, y) -> bent(x * long, (y + curl(x, pull)) * tall, nod, long))
    |> Iter.to_list()
    |> picture.curve()
    |> picture.fill(.Rgb((125, 170, 230)))
end

fn flipper(tick: Int, lean: Float) -> Picture
    picture.curve([(1, 0), (-3, -5), (-7, -7.5), (-2, -6.5), (4, -2.5)])
    |> picture.fill(.Rgb((95, 140, 205)))
    |> picture.turn(Angle.degrees(0 - swing(tick) * 0.5))
    |> picture.move(-2, -6 + curl(-2, swing(tick) / 5 + lean))
end

fn tusk() -> Picture
    horn =
        picture.polygon([(-3, 1.7), (25, 0), (-3, -1.7)])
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
    there = Iter.reduce(0..30, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))

    assert first.facing == Angle"5deg"
    assert there.facing == Angle"90deg"
end

test "with nothing to aim at, the narwhal keeps facing where it was"
    pose = Pose.turned(Pose.fresh(), Some(Angle"90deg"))

    assert Pose.turned(pose, None).facing == pose.facing
end

test "the tail beats only while the narwhal moves"
    still = Pose.swum(Pose.fresh(), Drift.still(), Drift.still())
    moving = Pose.swum(Pose.fresh(), Drift.still(), Drift{across: 1, up: 0})

    assert still.stroke == 0
    assert moving.stroke == 1
    assert still.age == 1
end

test "the lean eases toward a turn and back to 0"
    turning = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    easing = Pose.turned(turning, None)
    settled = Iter.reduce(1..=100, easing, fn pose, _ -> Pose.turned(pose, None))

    assert turning.lean > 0 and turning.lean < 12
    assert easing.lean > 0 and easing.lean < turning.lean
    assert Float.equal_within?(settled.lean, 0, 0.01)
end

test "the head never turns more than 35 degrees from the body"
    necks =
        Iter.scan(0..40, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"150deg")))
        |> Iter.map(fn pose -> Float.abs(pose.neck))

    assert Iter.all_match?(necks, fn neck -> neck <= 35)
    assert Iter.any_match?(necks, fn neck -> neck == 35)
end

test "turning a quarter turn, the head is nearer the target than the body after 3 ticks"
    three = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    body = Angle.difference(three.facing, Angle"90deg") |> Angle.as_degrees()
    head = Angle.difference(Pose.aim(three), Angle"90deg") |> Angle.as_degrees()

    assert Float.abs(head) < Float.abs(body)
end

test "with nothing wanted, the head turns back to the body"
    turned = Iter.reduce(0..3, Pose.fresh(), fn pose, _ -> Pose.turned(pose, Some(Angle"90deg")))
    back = Iter.reduce(0..3, turned, fn pose, _ -> Pose.turned(pose, None))

    assert turned.neck == 35
    assert back.neck == 0
end

test "with no nod, the bend leaves a point where it was"
    (x, y) = bent(3, 2, 0, 1)

    assert Float.equal_within?(x, 3, 0.001)
    assert Float.equal_within?(y, 2, 0.001)
end

test "a quicker narwhal turns farther each tick and curls no harder"
    usual = Pose.turned(Pose.fresh(), Some(Angle"90deg"))
    quick = Pose.turned(Pose.fresh(), Some(Angle"90deg"), quick: 2)

    assert usual.facing == Angle"5deg"
    assert quick.facing == Angle"10deg"
    assert Float.equal_within?(quick.lean, usual.lean, 0.001)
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
fn purse(dollars: Decimal, x: Float, y: Float) -> Picture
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
    //! assert must Settings.read("") == Settings.built_in()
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
    settings = must Settings.read("hearts 3\n\nspeed 2.5\n")

    assert settings.hearts == 3
    assert settings.speed == 2.5
    assert settings.range == Settings.built_in().range
end

// FILE: shop.nomi
//# The shop between waves: three offers, their prices, and buying one.

import
    std::picture.{self, Picture}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    screen
    settings.Settings
end

struct Offer
    item:     Item
    markup:   Decimal
    discount: Option<Decimal>
    sold:     Bool

    fn price(offer: Offer) -> Decimal
        marked = Item.listing(offer.item).price * offer.markup

        case offer.discount
            Some(share) -> Decimal.round(marked * (1 - share), 2, .HalfEven)
            None        -> Decimal.round(marked, 2, .HalfEven)
        end
    end

    fn draw(offer: Offer, slot: Int, dollars: Decimal) -> Picture
        listing = Item.listing(offer.item)
        price = Offer.price(offer)
        name = screen.words(listing.name, .Medium, .White, 0, 14)

        if offer.sold then
            cards.sold(name, offer.discount)
        else
            [
                cards.frame(offer.discount),
                cards.key(slot),
                name,
                screen.words(Effect.words(listing.effect), .Small, cards.pale, 0, -4),
                cards.price(price, dollars >= price),
                cards.badge(offer.discount),
            ]
            |> picture.group()
        end
    end
end

enum Refusal
    NoSuchOffer
    AlreadySold
    NotEnough Decimal
end

struct Purchase
    shop:    Shop
    narwhal: Narwhal
    dollars: Decimal
end

struct Shop
    offers: List<Offer>
    notice: String

    /// The shop after wave `number`, with its three offers.
    fn open(number: Int) -> Shop
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]
        skip = NonNegativeInt.option_from(Int.remainder(number, 6)) |> Option.with_default(0)

        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            shelf
            |> Iter.concat(shelf)
            |> Iter.drop(skip)
            |> Iter.take(3)
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(Shop.open(1), 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(Shop.open(1), 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
    //
    fn buy(shop: Shop, slot: Int, narwhal: Narwhal, dollars: Decimal) -> Result<Purchase, Refusal>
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
                shop: Shop{offers: marked, notice: "Bought the ${Item.listing(offer.item).name}"},
                narwhal: Effect.applied(Item.listing(offer.item).effect, narwhal),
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

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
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

test "the shop of wave 1 offers three things, the first at 25% off"
    shop = Shop.open(1)
    prices = shop.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(Shop.open(1), 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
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

test "a shot touches an enemy closer than its size and 8, and not at it"
    crab = Enemy.new(Place{x: 0, y: 0}, .Crab)
    shark = Enemy.new(Place{x: 0, y: 0}, .Shark)
    at = fn x: Float -> Shot{place: Place{x:, y: 0}, dx: 0, dy: 0, life: 12}

    assert Shot.hit?(at(16.9), crab)
    assert not Shot.hit?(at(17), crab)
    assert Shot.hit?(at(29.9), shark)
    assert not Shot.hit?(at(30), shark)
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
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>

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
    //! assert Iter.all_match?(1..=50, fn number -> Wave.gap_at(number) >= 1)
    //
    fn gap_at(number: Int) -> PositiveInt
        ticks = 60 * Float.pow(90%, Int.to_float(number - 1))

        case Float.to_int(Float.round(ticks)) |> Option.flat_map(PositiveInt.option_from)
            Some(gap) when gap > 8 -> gap
            _                      -> 8
        end
    end

    //! assert Wave.sharks_at(1) is None
    //! assert Wave.sharks_at(2) is Some(6)
    //
    fn sharks_at(number: Int) -> Option<PositiveInt>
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
        if Int.remainder(age, wave.gap) == 0 then
            Some(Wave.newcomer(wave, age / wave.gap))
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
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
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

test "newcomers take turns at the top, right, bottom and left edges"
    wave = Wave.at(1)

    assert Wave.newcomer(wave, 0).place.y > screen.high / 2
    assert Wave.newcomer(wave, 1).place.x > screen.wide / 2
    assert Wave.newcomer(wave, 2).place.y < -screen.high / 2
    assert Wave.newcomer(wave, 3).place.x < -screen.wide / 2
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

## Predict it

This program draws nothing. Decide what the four lines print, then press
**Show me**.

```nomi-run predict
fn main()
    dbg eased(0, 100, 50%)
    dbg eased(50, 100, 50%)
    dbg eased(0, 100, 100%)
    dbg eased(100, 0, 50%)
end

fn eased(now: Float, wanted: Float, share: Float) -> Float
    now + (wanted - now) * share
end
```
<!-- expect
dbg line 2: eased(0, 100, 50%) = 50.0
dbg line 3: eased(50, 100, 50%) = 75.0
dbg line 4: eased(0, 100, 100%) = 100.0
dbg line 5: eased(100, 0, 50%) = 50.0
-->

Half the way from 0 to 100 is 50. From 50, half the gap is 25, so the
second line is 75. A share of 100% closes the whole gap at once, so the
third is 100: a snap, not an ease. The last goes down: the gap is -100,
half of it is -50, and 100 eases to 50.

## Your turn

### Older, then gone

`aged` should make each cue a tick older and drop the ones that reach
20, as `Fight.ticked` does. A cue at 19 stays one tick too long. Fix it
until all three tests pass.

```nomi-run lesson
struct Cue
    mark: String
    age:  Int
end

// The cues one tick later: each a tick older, and those that reach 20 gone.
fn aged(cues: List<Cue>) -> List<Cue>
    cues
    |> Iter.filter(fn cue -> cue.age < 20)
    |> Iter.map(fn cue -> {..cue, age: cue.age + 1})
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "each cue is a tick older"
    cues = [Cue{mark: "pop", age: 0}, Cue{mark: "ouch", age: 7}]

    assert aged(cues) == [Cue{mark: "pop", age: 1}, Cue{mark: "ouch", age: 8}]
end

test "a cue that reaches 20 is gone"
    assert aged([Cue{mark: "pop", age: 19}]) == []
end

test "no cues stay no cues"
    assert aged([]) == []
end
```

```nomi-hint
The filter looks at each cue before it is a tick older. A cue at 19 passes, and the map then makes it 20.
```

```nomi-hint
Swap the two steps: Iter.map first, then Iter.filter.
```

```nomi-solution
struct Cue
    mark: String
    age:  Int
end

// The cues one tick later: each a tick older, and those that reach 20 gone.
fn aged(cues: List<Cue>) -> List<Cue>
    cues
    |> Iter.map(fn cue -> {..cue, age: cue.age + 1})
    |> Iter.filter(fn cue -> cue.age < 20)
    |> Iter.to_list()
end

// The checks below run when you press Check. You don't need to change them.
test "each cue is a tick older"
    cues = [Cue{mark: "pop", age: 0}, Cue{mark: "ouch", age: 7}]

    assert aged(cues) == [Cue{mark: "pop", age: 1}, Cue{mark: "ouch", age: 8}]
end

test "a cue that reaches 20 is gone"
    assert aged([Cue{mark: "pop", age: 19}]) == []
end

test "no cues stay no cues"
    assert aged([]) == []
end
```

### A share of the gap

`eased` should move `now` a share of the way to `wanted`. From 0 it
works. From 80 it goes past 100. Fix it until all three tests pass.

```nomi-run lesson
// A share of the way from `now` to `wanted`.
fn eased(now: Float, wanted: Float, share: Float) -> Float
    now + wanted * share
end

// The checks below run when you press Check. You don't need to change them.
test "from 0, a quarter of the way to 100 is 25"
    assert eased(0, 100, 25%) == 25
end

test "from 80, a quarter of the way to 100 is 85"
    assert eased(80, 100, 25%) == 85
end

test "a number already there stays there"
    assert eased(100, 100, 25%) == 100
end
```

```nomi-hint
A quarter of the way is a quarter of the gap that is left, not a quarter of where you are going. From 80, the gap to 100 is 20.
```

```nomi-hint
Multiply the gap, (wanted - now), by the share.
```

```nomi-solution
// A share of the way from `now` to `wanted`.
fn eased(now: Float, wanted: Float, share: Float) -> Float
    now + (wanted - now) * share
end

// The checks below run when you press Check. You don't need to change them.
test "from 0, a quarter of the way to 100 is 25"
    assert eased(0, 100, 25%) == 25
end

test "from 80, a quarter of the way to 100 is 85"
    assert eased(80, 100, 25%) == 85
end

test "a number already there stays there"
    assert eased(100, 100, 25%) == 100
end
```

### A pop that fades

This program pops a ring every 40 ticks. The goal's ring fades as it
grows. This one stays solid, then vanishes at once. Make yours match the
goal.

```nomi-run lesson
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    age = Int.to_float(Int.remainder(tick, 40))

    [water(), pop(age)]
    |> picture.group()
end

// A ring that grows 2 a tick as it ages.
fn pop(age: Float) -> Picture
    picture.circle(10 + age * 2)
    |> picture.fill(.Transparent)
    |> picture.outline(.White, 3)
end

fn water() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Circle{radius: 10.0, fill: None, outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 3.0})}
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Circle{radius: 70.0, fill: None, outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 3.0})}
-->

```nomi-hint
picture.fade hides a picture by its amount: 0 leaves it solid and 1 hides it. The ring should be solid at age 0 and gone at age 40.
```

```nomi-hint
Add |> picture.fade(age / 40) as the last line of pop.
```

```nomi-solution
import
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    canvas.animate(scene)
end

fn scene(tick: Int) -> Picture
    age = Int.to_float(Int.remainder(tick, 40))

    [water(), pop(age)]
    |> picture.group()
end

// A ring that grows 2 a tick as it ages.
fn pop(age: Float) -> Picture
    picture.circle(10 + age * 2)
    |> picture.fill(.Transparent)
    |> picture.outline(.White, 3)
    |> picture.fade(age / 40)
end

fn water() -> Picture
    picture.rectangle(400, 300)
    |> picture.fill(.Rgb((18, 48, 78)))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Opacity{amount: 1.0}
Circle{radius: 10.0, fill: None, outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 3.0})}
Restore
later frame:
Stage{width: 400, height: 300}
Rectangle{width: 400.0, height: 300.0, fill: Some(Paint{red: 18, green: 48, blue: 78}), outline: None}
Save
Opacity{amount: 0.25}
Circle{radius: 70.0, fill: None, outline: Some(Outline{color: Paint{red: 255, green: 255, blue: 255}, thickness: 3.0})}
Restore
-->

## What you learned

- A game feels alive when every event shows. Showing an event changes no
  rule, and the tests you already had are the proof.
- A cue is a short-lived value in the state. It starts at age 0 where
  its event happens, is drawn by its age, and goes when it is over. A
  list of cues is aged with a map, then cleared with a filter.
- Easing is `now + (wanted - now) * share`. Each tick closes a share of
  the gap, so the number moves fast when far, slowly when near, and never
  quite arrives.

The game plays by the same rules as before, but for a narwhal that aims
with its head, and now shows every event: rings, rising amounts, a red
flash, a narwhal that curls, stretches and turns its head, and enemies
that move.

Next: [What it sounds like](/book/what-it-sounds-like/): a whistle for
each bubble, a pop, a chime and a growl, and a tune under the game.
