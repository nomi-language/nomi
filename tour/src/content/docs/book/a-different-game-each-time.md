---
title: "40. A different game each time"
description: "Learn Programming with Nomi, chapter 40: draw numbers from a seed with std::random, where the same seed always gives the same draw, and put small draws together into one, then give Tusk's enemies new places every wave and its shop a shuffled shelf."
---

Play Tusk a few times and you start to know it by heart. The first crab
of every wave comes in on the right, the next at the bottom, then on the
left and at the top, round and round, each at the same place along its
edge as the time before. After wave 1 the shop offers a Spyglass, Hot
sauce and a Shell, in every game. A player who has played often wins by
memory.

The game was built that way on purpose. When the same keys always give
the same game, a test can say exactly what happens, and a bug happens
the same way every time you look for it, as it did in
[chapter 33](/book/finding-the-bug/).

In this chapter Tusk draws where each enemy comes in, and which cards
the shop offers, so that each wave and each game is different. Its
tests stay exact. You learn how a program makes numbers that look
random, why the same start always gives the same numbers, and how to put
small draws together into one.

## A seed, and a draw

A computer cannot pick a number out of the air. It works out numbers
that look random from a starting number, the **seed**, with a
calculation that jumbles it. From the same seed it works out the same
numbers, every time.

Nomi's file `std::random` holds this. A `Generator` describes how to
make a value. `Generator.int(1..=6)` describes a clam that holds from 1
to 6 pearls: a whole number from 1 to 6. It makes nothing by itself.
`Generator.step` runs it with a seed and hands back a tuple of two
things: the value, and the next seed.

This program opens a clam three times. Decide which of the three lines
print the same number, then press **Show me**.

```nomi-run predict
import std::random.{Generator, Seed}

fn main()
    clam = Generator.int(1..=6)
    seed = Seed.from_int(7)

    (pearls, next) = Generator.step(clam, seed)
    (again, _) = Generator.step(clam, seed)
    (later, _) = Generator.step(clam, next)

    dbg pearls
    dbg again
    dbg later
end
```
<!-- expect
dbg line 11: pearls = 4
dbg line 12: again = 4
dbg line 13: later = 1
-->

`pearls` and `again` are the same number. They come from the same clam
and the same seed, so they are the same draw. `later` comes from `next`,
the seed the first draw handed back, so it is a new draw.

- `Seed.from_int(7)` makes a seed from a number. Any number will do, and
  each gives its own draws.
- `(pearls, next) = ...` takes the tuple apart, as in
  [chapter 25](/book/a-table/). `_` drops the seed that `again` hands
  back, since nothing uses it.
- Nothing is hidden, and nothing changes behind your back.
  `Generator.step` is a function like `Place.distance`: the same inputs
  give the same answer. To get a new draw, you pass on the new seed.

That is why a draw can be tested. A test makes its seed with
`Seed.from_int`, and gets the same draw on every run. A game wants a
different draw each time it starts. It asks the computer for a seed once,
when it starts, and from there passes seeds along as this program does.

Change 7 to 8. The draws change, and the first two are still the same.
Change `1..=6` to `1..=20`, a clam that holds up to twenty pearls. Then
put back 7 and `1..=6`.

## A different game for Tusk

Start with the game you finished in
[chapter 39](/book/a-controller/). Press **Play** and play
two waves. Watch where the crabs come in. Then lose, play again and
watch the first wave.

```nomi-run build
// FILE: main.nomi
//# The game: its state, what one tick does to it, and what it looks like.
//# Start at `main`, then read `step` and `scene`.

import
    std::angle.Angle
    std::canvas.{self, Input}
    std::io
    std::picture.{self, Picture}
    std::sound.Playing
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
    shop.Shop
    sounds
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
    Playing Fight
    Shopping Shop
    Over Int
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

    canvas.run(
        (fresh(settings, []), 0),
        fn (game, tick), input -> (step(game, input), tick + 1),
        fn (game, _) -> scene(game),
        sound: fn (game, tick) -> heard(game, tick),
    )
end

// Nothing sounds at the start screen. The theme plays in a fight, under
// the fight's own sounds, and in the shop. It stops when the game is over,
// and the knell plays.
fn heard(game: Game, tick: Int) -> List<Playing>
    case game.phase
        .Start(_)       -> []
        .Playing(fight) -> [sounds.music(tick), ..sounds.heard(fight, tick)]
        .Shopping(_)    -> [sounds.music(tick)]
        .Over(waited)   -> sounds.ending(waited, tick)
    end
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
        .Start(_) when Controls.play?(controls) -> started(game)
        .Start(waited)                          -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
        .Playing(fight)                         -> fought(game, fight, controls)
        .Shopping(shop)                         -> shopped(game, shop, controls)
        .Over(_) when Controls.play?(controls)  -> fresh(game.settings, game.runs)
        .Over(waited)                           -> {..game, phase: .Over(waited + 1)}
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
        {..after, phase: .Over(0), runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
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

// A tap on a card buys it, as its key does. A tap on the Next wave button
// starts the next wave, as Enter does.
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    tapped_card = Option.flat_map(controls.tapped, Shop.slot_at)
    tapped_button = Option.map(controls.tapped, Shop.on_button?) == Some(True)

    if controls.confirm or tapped_button then
        next_wave(game)
    else
        case Option.otherwise(controls.buy, tapped_card)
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
        .Over(_)        -> draw_over(game)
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

        picture.text("Press Enter or tap to play", size: 18)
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
        phase:   .Over(0),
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
    over = {..fresh(Settings.built_in(), []), phase: .Over(0)}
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

// A tap at `x`, `y`: the pointer pressed there on this tick.
fn press_at(x: Float, y: Float) -> Input
    {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: x, pointer_y: y}
end

// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
end

test "a tap anywhere starts the game, and at game over goes back to the start screen"
    start = fresh(Settings.built_in(), [])
    over = {..start, phase: .Over(0)}

    assert step(start, press_at(110, 8)).phase is .Playing(_)
    assert step(over, press_at(-50, 90)).phase is .Start(_)
end

test "a tap on a card buys that card, as its key does"
    assert step(shopping(), press_at(-110, 8)).dollars == 91.50
    assert step(shopping(), press_at(0, 8)).dollars == 87.00
    assert step(shopping(), press_at(110, 8)).dollars == 93.00
    assert step(shopping(), {..canvas.idle, keys_pressed: [.Digit3]}).dollars == 93.00
end

test "a tap between the cards buys nothing and stays in the shop"
    game = step(shopping(), press_at(55, 8))

    assert game.dollars == 99.00
    assert game.phase is .Shopping(_)
end

test "a tap on the Next wave button starts the next wave"
    game = step(shopping(), press_at(120, -78))

    assert game.phase is .Playing(_)
    assert game.wave.number == 2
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

// How big a card is.
once wide: Float = 100
once high: Float = 124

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

    picture.rectangle(wide, high)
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
//# The keys, the pointer and a controller. `Controls.read` is the only
//# function that names one.

import
    std::canvas.{self, Button, Controller, Input, Key, Stick}
    place.Place
end

// What the player is asking for this tick. `read` is the only function in
// the game that names a key, the pointer or a controller. `tapped` is where
// the pointer was pressed, on the tick it was pressed, and `toward` is where
// it is while it is held.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool
    tapped:  Option<Place>
    toward:  Option<Place>

    /// What the player asks for this tick, from keys, pointer and controller.
    fn read(input: Input) -> Controls
        pointer = Place{x: input.pointer_x, y: input.pointer_y}
        pad = first_controller(input)
        stick = leaning(pad)

        Controls{
            across:  stronger(axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]), stick.x),
            up:      stronger(axis(input, [.ArrowUp, .W], [.ArrowDown, .S]), stick.y),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]) or pad_pressed?(pad, [.South, .Start]),
            tapped:  if input.pointer_pressed then Some(pointer) else None,
            toward:  if input.pointer_down then Some(pointer) else None,
        }
    end

    /// Enter, South or Start, or a tap anywhere. It starts a game, and at game
    /// over it goes back to the start screen.
    fn play?(controls: Controls) -> Bool
        controls.confirm or controls.tapped is Some(_)
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

// The first controller connected, or one at rest when there is none.
fn first_controller(input: Input) -> Controller
    Iter.first(input.controllers) |> Option.with_default(Controller.idle)
end

// Where a controller asks to swim: its left stick, or its D-pad, whichever
// leans farther. A controller at rest leans nowhere.
fn leaning(pad: Controller) -> Stick
    Stick{
        x: stronger(pad.left.x, dpad(pad, .DpadRight, .DpadLeft)),
        y: stronger(pad.left.y, dpad(pad, .DpadUp, .DpadDown)),
    }
end

// 1 while the D-pad's `forward` arrow is held, -1 for `back`, 0 for both or
// neither, as `axis` does for keys.
fn dpad(pad: Controller, forward: Button, back: Button) -> Float
    ahead = if Set.contains?(pad.buttons, forward) then 1.0 else 0.0
    behind = if Set.contains?(pad.buttons, back) then 1.0 else 0.0

    ahead - behind
end

// Of two ways to go, the one farther from 0.
fn stronger(one: Float, other: Float) -> Float
    if Float.abs(other) > Float.abs(one) then other else one
end

// The card a number key or a face button asks to buy: 1 or West the first,
// 2 or North the second, and 3 or East the third.
//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//! assert slot(pressing(.West)) == Some(0)
//! assert slot(pressing(.North)) == Some(1)
//! assert slot(pressing(.East)) == Some(2)
//! assert slot(pressing(.South)) == None
//
fn slot(input: Input) -> Option<Int>
    pad = first_controller(input)

    if pressed?(input, [.Digit1]) or pad_pressed?(pad, [.West]) then
        Some(0)
    else if pressed?(input, [.Digit2]) or pad_pressed?(pad, [.North]) then
        Some(1)
    else if pressed?(input, [.Digit3]) or pad_pressed?(pad, [.East]) then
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

// True on the tick a button of `buttons` goes down, as `pressed?` is for
// keys.
fn pad_pressed?(pad: Controller, buttons: List<Button>) -> Bool
    Iter.any_match?(buttons, fn button -> Set.contains?(pad.buttons_pressed, button))
end

// The first controller with `button` pressed on this tick, for the tests.
fn pressing(button: Button) -> Input
    pad = {..Controller.idle, buttons: [button], buttons_pressed: [button]}

    {..canvas.idle, controllers: [pad]}
end

test "a press is a tap where the pointer is, on its first tick only"
    press = {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: 110, pointer_y: 8}

    assert Controls.read(press).tapped == Some(Place{x: 110, y: 8})
    assert Controls.read({..press, pointer_pressed: False}).tapped == None
end

test "a held pointer is a place to swim toward, and one let go is none"
    held = {..canvas.idle, pointer_down: True, pointer_x: -40, pointer_y: 25}

    assert Controls.read(held).toward == Some(Place{x: -40, y: 25})
    assert Controls.read(canvas.idle).toward == None
end

test "with no controller, the keys steer as before"
    right = {..canvas.idle, keys: [.ArrowRight]}

    assert Controls.read(right).across == 1
    assert Controls.read(right).up == 0
    assert Controls.read(canvas.idle).across == 0
end

test "the left stick steers, as far as it leans"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: -0.25}}
    tilted = Controls.read({..canvas.idle, controllers: [pad]})

    assert tilted.across == 0.5
    assert tilted.up == -0.25
end

test "of a key and the stick, the one farther from 0 wins"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: 0.5}}
    both = Controls.read({..canvas.idle, keys: [.ArrowLeft], controllers: [pad]})

    assert both.across == -1
    assert both.up == 0.5
end

test "the D-pad steers as the arrow keys do"
    pad = {..Controller.idle, buttons: [.DpadLeft, .DpadUp]}
    held = Controls.read({..canvas.idle, controllers: [pad]})

    assert held.across == -1
    assert held.up == 1
end

test "South or Start confirms, on its first tick only"
    held = {..Controller.idle, buttons: [.South]}

    assert Controls.read(pressing(.South)).confirm
    assert Controls.read(pressing(.Start)).confirm
    assert not Controls.read({..canvas.idle, controllers: [held]}).confirm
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
        screen.words("Press Enter or tap to continue", .Small, .White, 0, -78),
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

        // The narwhal gets to the drift it wants a little at a time, so it
        // glides to a stop when the keys or the pointer are let go.
        drift = Drift.eased(narwhal.drift, Narwhal.wanted(narwhal, controls), 15%)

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

    // The keys say how fast to go. With no key held, a held pointer pulls
    // the narwhal toward it at its speed, until it is closer than 4.
    fn wanted(narwhal: Narwhal, controls: Controls) -> Drift
        keys = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}

        case controls.toward
            Some(to) when keys == Drift.still() and Place.distance(narwhal.place, to) >= 4 ->
                next = Place.toward(narwhal.place, to, narwhal.speed)
                Drift{across: next.x - narwhal.place.x, up: next.y - narwhal.place.y}

            _ ->
                keys
        end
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

// No key held and no pointer: the tests below change the fields they need.
once nothing_held: Controls = Controls{
    across:  0,
    up:      0,
    buy:     None,
    confirm: False,
    tapped:  None,
    toward:  None,
}

test "the narwhal glides: it speeds up over several ticks"
    right = {..nothing_held, across: 1}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..nothing_held, across: 1}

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

test "a held pointer pulls the narwhal toward it"
    held = {..nothing_held, toward: Some(Place{x: 100, y: 0})}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), held)
    two = Narwhal.steered(one, held)

    assert one.place.x > 0 and one.place.y == 0
    assert two.place.x > one.place.x
end

test "the narwhal comes to rest at the pointer"
    held = {..nothing_held, toward: Some(Place{x: 60, y: -30})}

    there = Iter.reduce(0..300, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, held)
    end)

    assert Place.distance(there.place, Place{x: 60, y: -30}) < 4
    assert Narwhal.steered(there, held).place == there.place
end

test "a held key beats the pointer"
    both = {..nothing_held, across: 1, toward: Some(Place{x: -100, y: 0})}

    assert Narwhal.steered(Narwhal.new(Settings.built_in()), both).place.x > 0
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

/// Whether `place` is on the rectangle `width` across and `height` high
/// whose middle is `center`. A place on its edge is on it.
fn inside?(place: Place, center: Place, width: Float, height: Float) -> Bool
    Float.abs(place.x - center.x) <= width / 2 and Float.abs(place.y - center.y) <= height / 2
end

test "a place is inside a rectangle, on its edge too, and not outside it"
    middle = Place{x: 10, y: 20}

    assert inside?(Place{x: 12, y: 17}, middle, 40, 20)
    assert inside?(Place{x: 30, y: 20}, middle, 40, 20)
    assert not inside?(Place{x: 10, y: 31}, middle, 40, 20)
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
    place.{Place, inside?}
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

    /// The slot of the card at `place`, or `None` for a place on no card.
    //! assert Shop.slot_at(Place{x: -110, y: 8}) == Some(0)
    //! assert Shop.slot_at(Place{x: 0, y: 60}) == Some(1)
    //! assert Shop.slot_at(Place{x: 150, y: -40}) == Some(2)
    //! assert Shop.slot_at(Place{x: 55, y: 8}) == None
    //! assert Shop.slot_at(Place{x: 0, y: -70}) == None
    //
    fn slot_at(place: Place) -> Option<Int>
        Iter.find(0..3, fn slot -> inside?(place, spot(slot), cards.wide, cards.high))
    end

    /// Whether `place` is on the Next wave button.
    fn on_button?(place: Place) -> Bool
        inside?(place, button, button_wide, button_high)
    end

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
                |> Place.moved_to(spot(slot))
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
            next_button(),
            screen.words(
                "Tap a card or press 1, 2 or 3.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// The middle of the card in each slot: the three in a row, 110 apart.
fn spot(slot: Int) -> Place
    Place{x: Int.to_float(slot - 1) * 110, y: 8}
end

// The middle of the Next wave button.
once button: Place = Place{x: 120, y: -78}

// How big the button is.
once button_wide: Float = 80
once button_high: Float = 24

fn next_button() -> Picture
    [
        picture.rectangle(button_wide, button_high)
        |> picture.fill(.Rgb((40, 110, 80)))
        |> picture.outline(.Rgb((140, 230, 150)), 2),

        screen.words("Next wave", .Medium, .White, 0, 0),
    ]
    |> picture.group()
    |> Place.moved_to(button)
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

// FILE: sounds.nomi
//# What the game sounds like. Each sound is made here, and `heard` says
//# which are sounding in a fight at a tick.

import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Playing, Sound}
    cues.{Cue, Mark}
    fight.Fight
    place.Place
    waves.Wave
end

fn shot() -> Sound
    sound.tone(Pitch"700hz", Duration"90ms")
    |> sound.slide(Pitch"300hz")
    |> sound.fading(Duration"90ms")
    |> sound.volume(12%)
end

fn pop() -> Sound
    sound.mix([
        sound.noise(Duration"120ms") |> sound.fading(Duration"120ms") |> sound.volume(25%),

        sound.tone(Pitch"220hz", Duration"140ms", .Triangle)
        |> sound.slide(Pitch"80hz")
        |> sound.fading(Duration"140ms")
        |> sound.volume(40%),
    ])
end

fn gain() -> Sound
    sound.sequence([
        sound.tone(Pitch"E6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
        sound.tone(Pitch"A6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
    ])
    |> sound.volume(15%)
end

fn ouch() -> Sound
    sound.tone(Pitch"200hz", Duration"250ms", .Saw)
    |> sound.slide(Pitch"90hz")
    |> sound.fading(Duration"250ms")
    |> sound.volume(30%)
end

fn fanfare() -> Sound
    sound.sequence([
        sound.tone(Pitch"C4", Duration"110ms", .Triangle) |> sound.volume(35%),
        sound.tone(Pitch"G4", Duration"110ms", .Triangle) |> sound.volume(35%),

        sound.tone(Pitch"C5", Duration"220ms", .Triangle)
        |> sound.fading(Duration"150ms")
        |> sound.volume(35%),
    ])
end

fn knell() -> Sound
    sound.sequence([
        sound.tone(Pitch"G4", Duration"150ms", .Triangle),
        sound.tone(Pitch"E4", Duration"150ms", .Triangle),
        sound.tone(Pitch"C4", Duration"150ms", .Triangle),
        sound.tone(Pitch"A3", Duration"550ms", .Triangle) |> sound.fading(Duration"450ms"),
    ])
    |> sound.volume(35%)
end

fn note(pitch: Pitch, lasting: Duration, wave: sound.Wave) -> Sound
    sound.tone(pitch, lasting, wave) |> sound.fading(lasting)
end

// Sixteen notes of 250 ms over eight of 500 ms: four seconds, 240 ticks.
//! assert sound.length(theme()) == Duration"4s"
//
fn theme() -> Sound
    melody =
        [
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"C5",
            Pitch"D5",
            Pitch"C5",
            Pitch"B4",
            Pitch"G4",
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"A5",
            Pitch"G5",
            Pitch"E5",
            Pitch"D5",
            Pitch"B4",
        ]
        |> Iter.map(fn pitch -> note(pitch, Duration"250ms", .Triangle))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(8%)

    bass =
        [Pitch"A2", Pitch"A2", Pitch"G2", Pitch"G2", Pitch"F2", Pitch"F2", Pitch"E2", Pitch"E2"]
        |> Iter.map(fn pitch -> note(pitch, Duration"500ms", .Sine))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(12%)

    sound.mix([melody, bass])
end

fn of(mark: Mark) -> Sound
    case mark
        .Pop(_)  -> pop()
        .Gain(_) -> gain()
        .Ouch    -> ouch()
    end
end

/// The sounds of the fight at `tick`.
/// The fanfare began `fight.age` ticks ago, and plays for the fight's first
/// 30 ticks. A cue began `age` ticks ago, and a shot when its life was 12.
fn heard(fight: Fight, tick: Int) -> List<Playing>
    start = if fight.age < 30 then [sound.at(fanfare(), tick - fight.age)] else []

    [
        ..start,
        ..Iter.map(fight.cues, fn cue -> sound.at(of(cue.mark), tick - cue.age)),
        ..Iter.map(fight.shots, fn flying -> sound.at(shot(), tick - (12 - flying.life)))
    ]
end

/// The theme starts again every 240 ticks.
//! assert music(239).began == 0
//! assert music(240).began == 240
//
fn music(tick: Int) -> Playing
    sound.at(theme(), tick - Int.remainder(tick, 240))
end

/// The knell began when the game ended, `waited` ticks ago, and lasts one
/// second, 60 ticks.
//! assert ending(10, 100) == [sound.at(knell(), 90)]
//! assert ending(60, 100) == []
//! assert sound.length(knell()) == Duration"1s"
//
fn ending(waited: Int, tick: Int) -> List<Playing>
    if waited < 60 then [sound.at(knell(), tick - waited)] else []
end

test "a fight's fanfare began when the fight did"
    fight = {..Fight.new(Wave.at(1)), age: 10}

    assert heard(fight, 100) == [sound.at(fanfare(), 90)]
end

test "after its first 30 ticks, a fight with nothing happening is silent"
    fight = {..Fight.new(Wave.at(1)), age: 30}

    assert heard(fight, 100) == []
end

test "a cue three ticks old began three ticks ago"
    bite = Cue{place: Place{x: 0, y: 0}, mark: .Ouch, age: 3}
    fight = {..Fight.new(Wave.at(1)), age: 30, cues: [bite]}

    assert heard(fight, 100) == [sound.at(ouch(), 97)]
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
ok a tap anywhere starts the game, and at game over goes back to the start screen
ok a tap on a card buys that card, as its key does
ok a tap between the cards buys nothing and stays in the shop
ok a tap on the Next wave button starts the next wave
ok the start screen counts the ticks it waits
ok a bubble rises a third of a unit a tick and comes back in at the bottom
ok the waiting narwhal floats up and back
ok key 1 picks the first card, key 2 the second and key 3 the third
ok a press is a tap where the pointer is, on its first tick only
ok a held pointer is a place to swim toward, and one let go is none
ok with no controller, the keys steer as before
ok the left stick steers, as far as it leans
ok of a key and the stick, the one farther from 0 wins
ok the D-pad steers as the arrow keys do
ok South or Start confirms, on its first tick only
ok West, North and East pick the first, second and third card
ok a shark takes three hits to beat
ok a crab touches the narwhal closer than 19, and not at 19
ok an enemy leaves a sand dollar where it was, worth what its kind is worth
ok an enemy grows a tick older each step
ok a shark right of the narwhal rolls over, a quarter of the way each step
ok an enemy near the narwhal opens up a quarter of the way each step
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
ok a cue ages each tick, and one at the end of its life is gone
ok a beaten enemy leaves a pop where it was
ok the board keeps the three runs that got farthest
ok the hearts are as many as the health
ok each effect changes one thing about the narwhal
ok a pinwheel makes the narwhal turn a quarter faster
ok an effect says what it does
ok the narwhal glides: it speeds up over several ticks
ok the narwhal stays in the arena
ok bites take hearts, and none left is the end
ok of two enemies as near, the narwhal goes for the one its tusk points toward
ok an enemy 10 nearer but a quarter turn to the side does not take over
ok an enemy 80 nearer takes over, a quarter turn to the side
ok the tusk is 0 degrees off straight ahead and 180 off behind
ok the narwhal aims with its head, not its body
ok a held pointer pulls the narwhal toward it
ok the narwhal comes to rest at the pointer
ok a held key beats the pointer
ok between keeps a number inside its limits
ok a place is inside a rectangle, on its edge too, and not outside it
ok toward moves no farther than the pace, and stops on arrival
ok an eased drift goes a share of the way
ok the swing starts at -10, reaches 10 halfway round and comes back
ok the narwhal blinks for 6 ticks of every 60
ok the nose does not curl and the tail end curls the whole pull
ok a turn goes 5 degrees a tick and stops at the angle wanted
ok with nothing to aim at, the narwhal keeps facing where it was
ok the tail beats only while the narwhal moves
ok the lean eases toward a turn and back to 0
ok the head never turns more than 35 degrees from the body
ok turning a quarter turn, the head is nearer the target than the body after 3 ticks
ok with nothing wanted, the head turns back to the body
ok with no nod, the bend leaves a point where it was
ok a point behind the bend stays where it was, however far the head turns
ok a quicker narwhal turns farther each tick and curls no harder
ok the file's lines change the built-in settings
ok an empty file gives the built-in settings
ok each kind of bad line is named
ok reading stops at the first bad line
ok the shop of wave 1 offers three things, the first at 25% off
ok prices rise by a quarter each wave
ok buying takes the price, marks the offer sold and changes the narwhal
ok the shop says how much more is needed
ok there is no fourth offer
ok a place on a card is that card's slot, and one between cards is none
ok a shot touches an enemy closer than its size and 8, and not at it
ok a fight's fanfare began when the fight did
ok after its first 30 ticks, a fight with nothing happening is silent
ok a cue three ticks old began three ticks ago
ok the theme is four seconds long
ok the theme starts again every 240 ticks
ok the knell began when the game ended, and is over after 60 ticks
ok enemies arrive sooner each wave, and never sooner than every 8 ticks
ok the first wave has no sharks
ok an enemy arrives when the gap says so
ok every sixth newcomer of wave 2 is a shark
ok newcomers take turns at the top, right, bottom and left edges
ok every arriving enemy starts outside the arena
ok every wave's gap is at least 1, over the first 50 waves
test result: ok. 102 passed, 0 failed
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
Move{x: -22.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 22.0, y: 0.0}
Save
Move{x: -22.0, y: 0.6159169550173011}
Save
Turn{degrees: -17.67766952966369}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Save
Move{x: 4.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: -4.0, y: 0.0}
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(-3.0, 1.7), (25.0, 0.0), (-3.0, -1.7)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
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
Restore
Restore
Restore
Restore
Curve{points: [(11.0, 0.0), (10.2, 3.5988927335640137), (8.0, 6.484429065743945), (4.800000000000001, 8.53349480968858), (1.0, 9.326989619377162), (-3.5, 9.036245674740485), (-8.0, 7.875432525951557), (-12.0, 6.18477508650519), (-16.0, 4.2387543252595155), (-23.0, 1.5), (-23.5, -1.0592560553633215), (-17.0, -3.856401384083045), (-12.5, -5.85544982698962), (-8.0, -7.624567474048443), (-3.5, -8.763754325259516), (1.0, -9.173010380622838), (4.800000000000001, -8.36650519031142), (8.0, -6.515570934256055), (10.2, -3.6011072664359864)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 2.0, y: 6.0}
Save
Move{x: -2.0, y: -6.2923875432525955}
Save
Turn{degrees: 5.0}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Save
Move{x: 4.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: -4.0, y: 0.0}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 0.6, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Restore
Restore
Text{words: "Press Enter or tap to play", size: 18.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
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
Move{x: -22.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 22.0, y: 0.0}
Save
Move{x: -22.0, y: 3.8322478974258654}
Save
Turn{degrees: -1.5308084989341894e-15}
Curve{points: [(1.0, 0.0), (-5.0, 5.5), (-10.0, 7.0), (-7.0, 1.5), (-9.0, -4.5), (-5.0, -6.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Save
Move{x: 4.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: -4.0, y: 0.0}
Save
Move{x: 8.0, y: 1.0}
Polygon{points: [(-3.0, 1.7), (25.0, 0.0), (-3.0, -1.7)], fill: Some(Paint{red: 240, green: 232, blue: 208}), outline: None}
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
Restore
Restore
Restore
Restore
Curve{points: [(11.0, 0.0), (10.2, 3.600782955605466), (8.0, 6.511010313201867), (4.800000000000001, 8.647026271053306), (1.0, 9.622336813354075), (-3.5, 9.657213150076942), (-8.0, 8.941635896208208), (-12.0, 7.747161742643051), (-16.0, 6.391835369351199), (-23.0, 4.914213562373095), (-23.5, 2.456113920946865), (-17.0, -1.5408793833040604), (-12.5, -4.224394948252127), (-8.0, -6.558364103791793), (-3.5, -8.14278684992306), (1.0, -8.877663186645925), (4.800000000000001, -8.252973728946694), (8.0, -6.488989686798133), (10.2, -3.599217044394534)], fill: Some(Paint{red: 125, green: 170, blue: 230}), outline: None}
Save
Move{x: -2.0, y: -6.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: 2.0, y: 6.0}
Save
Move{x: -2.0, y: -5.793250785431615}
Save
Turn{degrees: -3.5355339059327373}
Curve{points: [(1.0, 0.0), (-3.0, -5.0), (-7.0, -7.5), (-2.0, -6.5), (4.0, -2.5)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Save
Move{x: 4.0, y: 0.0}
Save
Turn{degrees: 0.0}
Save
Scale{wide: 1.0, tall: 1.0}
Save
Move{x: -4.0, y: 0.0}
Save
Move{x: 5.0, y: 3.0}
Oval{width: 2.6, height: 3.2, fill: Some(Paint{red: 20, green: 30, blue: 48}), outline: None}
Restore
Restore
Restore
Restore
Restore
Restore
Restore
Restore
Text{words: "Press Enter or tap to play", size: 18.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: None}
reads input
-->

### Where the enemies come in

`Wave.newcomer` places the `n`th newcomer of a wave from `n` alone: the
edge from the remainder of `n` divided by 4, and the place along it from
`n` times 137, or times 89 on the sides. In this step a wave draws a
place for each of its newcomers instead, all at once, when its fight
begins. How many come, how often and which of them are sharks stay as
they are, so a wave is as hard as it was. Only the places change.

The draw is one generator, built from three small ones, each from the
one before.

**One place.** A newcomer comes in on one of four edges, somewhere along
it. `Generator.float(0.0..1.0)` draws a share of the way along, a
`Float` from 0 up to 1. Then the edge is drawn, and the share says where
on it. `Generator.flat_map` does that. It is like `Option.flat_map` from
[chapter 32](/book/types-that-rule-things-out/): it hands the value it
drew to a function, and the function gives back another generator, to
draw from next. Here the function makes the four places at that share,
one on each edge, and `Generator.uniform` draws one of the four, each as
likely as the others.

**A list of places.** `Generator.list(gen, count)` draws from `gen`
`count` times and hands back the list.

How many places does a wave need? A fight's age goes up by 1 each tick,
and a newcomer arrives each time the age is a whole number of gaps: at
`gap`, at twice `gap`, and so on, up to the wave's `length`. So
`length / gap` newcomers arrive. Wave 1 has 900 / 60, which is 15. A wave
with the shortest gap, 8, has 112. The wave draws exactly that many
places, so no newcomer is ever without one, and the count follows the
wave's own numbers when they change.

**A wave with places.** `Generator.map` is like `Option.map`: it changes
what a generator hands back, and draws nothing more. Here it puts the
list of places into the wave.

In `waves.nomi`, change the first lines and add `std::random` to the
imports:

```nomi
//# A wave: how long it lasts, how often enemies arrive, which kinds, and
//# where each one comes in.

import
    std::random.{Generator, Seed}
    enemies.{Enemy, Kind}
    place.Place
    screen
end
```

Give `Wave` a comment and a field for its places, and change the type of
`length`:

```nomi
// `places` are where the wave's newcomers come in, in the order they
// arrive. `Wave.at` has none yet, and `Wave.drawn` draws them.
struct Wave
    number: Int
    length: PositiveInt
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>
    places: List<Place>
```

`Generator.list` needs a count that is never below zero, a
`NonNegativeInt`. `gap` is a `PositiveInt` already, from
[chapter 32](/book/types-that-rule-things-out/). `length` was a plain
`Int`, which could be below zero, so Nomi would refuse `length / gap` as
a count. A wave always lasts a while, so now `length` is a `PositiveInt`
too. A `PositiveInt` divided by a `PositiveInt` is never below zero, and
Nomi knows it.

In `Wave.at`, add `places: [],` below the line for `sharks`. Then add
`drawn` and `entry` below `at`:

```nomi
    /// Wave `number`, with a place drawn for each newcomer. A newcomer
    /// arrives every `gap` ticks, so `length / gap` of them arrive.
    fn drawn(number: Int) -> Generator<Wave>
        wave = Wave.at(number)

        Wave.entry()
        |> Generator.list(wave.length / wave.gap)
        |> Generator.map(fn places -> {..wave, places:})
    end

    // Where one newcomer comes in: a share of the way along an edge, then
    // one of the four edges, right outside the arena.
    fn entry() -> Generator<Place>
        Generator.float(0.0..1.0)
        |> Generator.flat_map(fn share ->
            across = (share - 0.5) * screen.wide
            up = (share - 0.5) * screen.high
            side = screen.wide / 2 + 15
            top = screen.high / 2 + 15

            Generator.uniform([
                Place{x: across, y: top},
                Place{x: side, y: up},
                Place{x: across, y: -top},
                Place{x: -side, y: up},
            ])
        end)
    end
```

- In `entry`, `across` turns the share into a place along the top or
  bottom edge, from -200 to 200, and `up` into one along a side, from
  -150 to 150. `side` and `top` are 15 past the arena's edges, where
  `newcomer` put enemies before.
- `Generator.uniform` takes a list that is never empty. A list written
  out with values in it never is.
- `drawn` reads as a pipeline: one place, then a list of them, then a
  wave that holds them. Nothing is drawn until the game steps it.

Change `arrival` and `newcomer` to this:

```nomi
    /// The newcomer of this tick, if one arrives. The first comes in at the
    /// first place, the second at the second, and so on.
    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        n = age / wave.gap

        if Int.remainder(age, wave.gap) == 0 then
            Iter.get(wave.places, n - 1) |> Option.map(fn place -> Wave.newcomer(wave, n, place))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int, place: Place) -> Enemy
        kind =
            case wave.sharks
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        Enemy.new(place, kind)
    end
```

- `n` counts the newcomers from 1, as before. The first one's place is
  first in the list, at 0, so `Iter.get` asks for `n - 1`.
- `Iter.get` hands back an `Option`, as it does in `Shop.buy`.
  `Option.map` makes the newcomer when there is a place, and with the
  count drawn there always is.
- `newcomer` still chooses the kind from `n`, so every sixth newcomer of
  wave 2 is still a shark. Its place is an input now, and the lines that
  worked it out are gone.

### The game holds the seed

The game draws, so the game holds the seed. In `main.nomi`, add
`std::random.{Generator, Seed}` to the imports, below `std::picture`.
Change the comment above `Game`, and add a field below `runs`:

```nomi
// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened. `seed` is where the
// next draw starts: each draw hands back a new one, and the game keeps it.
```

```nomi
    seed:     Seed
```

In `fresh`, add a line below `runs:,`:

```nomi
        seed: Seed.from_int(1),
```

For now every game starts from seed 1. A later step changes that.

A wave begins in two places, `started` and `next_wave`. Both now draw
the wave and keep the seed. Change them, and add `wave_begun` below
`next_wave`:

```nomi
// Wave 1 begins.
fn started(game: Game) -> Game
    wave_begun(game, game.wave.number)
end
```

```nomi
fn next_wave(game: Game) -> Game
    wave_begun(game, game.wave.number + 1)
end

// Wave `number` begins. Where its enemies come in is drawn from the game's
// seed, and the game keeps the seed the draw hands back.
fn wave_begun(game: Game, number: Int) -> Game
    (wave, seed) = Generator.step(Wave.drawn(number), game.seed)

    {..game, wave:, phase: .Playing(Fight.new(wave)), seed:}
end
```

`Generator.step` draws the whole wave in one step and hands back the
next seed with it. The game keeps both, so the next draw starts from a
new seed, and the next wave comes in at new places.

### Testing a draw

A test of something random picks its seed. Then the draw is the same on
every run, and the test can check a rule that holds for every seed, or
compare two draws. In `waves.nomi`, add two functions above the tests:

```nomi
// Wave `number`, drawn from `Seed.from_int(n)`.
fn drawn_from(number: Int, n: Int) -> Wave
    (wave, _) = Generator.step(Wave.drawn(number), Seed.from_int(n))
    wave
end

// The kind of newcomer that arrives on each tick of `wave`, or `None`.
fn kinds(wave: Wave) -> List<Option<Kind>>
    [..Iter.map(1..=wave.length, fn age -> Wave.arrival(wave, age) |> Option.map(.kind))]
end
```

`kinds` plays a wave's whole length and lists, for each tick, the kind
of the newcomer that arrives, or `None`.

Four tests change. In "an enemy arrives when the gap says so", the wave
needs places:

```nomi
    wave = drawn_from(1, 1)
```

The test of sharks gives `newcomer` a place. Any place will do:

```nomi
test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)
    somewhere = Place{x: 0, y: 0}

    assert Wave.newcomer(wave, 6, somewhere).kind is .Shark
    assert Wave.newcomer(wave, 7, somewhere).kind is .Crab
end
```

The test that newcomers take turns at the edges no longer holds, since
they do not. What still holds is that they come in at all four. Wave 20
has 112 newcomers, so it checks that. The test that every enemy starts
outside the arena becomes stricter: each starts on one of the four
edges, 15 outside. Replace both tests with these:

```nomi
test "newcomers come in at the top, right, bottom and left edges"
    places = drawn_from(20, 1).places

    assert Iter.any_match?(places, fn place -> place.y > screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x > screen.wide / 2)
    assert Iter.any_match?(places, fn place -> place.y < -screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x < -screen.wide / 2)
end

test "every arriving enemy starts on an edge, right outside the arena"
    side = screen.wide / 2 + 15
    top = screen.high / 2 + 15

    assert Iter.all_match?(drawn_from(20, 1).places, fn place ->
        on_top_or_bottom = Float.abs(place.y) == top and Float.abs(place.x) <= screen.wide / 2
        on_a_side = Float.abs(place.x) == side and Float.abs(place.y) <= screen.high / 2
        on_top_or_bottom or on_a_side
    end)
end
```

Add four tests below them:

```nomi
test "the same seed gives the same wave"
    assert drawn_from(3, 7) == drawn_from(3, 7)
end

test "two seeds give different places"
    assert drawn_from(3, 1).places != drawn_from(3, 2).places
end

test "every newcomer of a wave has a place, and none is left over"
    wave = drawn_from(4, 1)
    arrived = Iter.count(Iter.filter(kinds(wave), fn kind -> kind is Some(_)))

    assert arrived == wave.length / wave.gap
    assert Iter.count(wave.places) == arrived
end

test "the seed changes where newcomers come in, and not when or which kind"
    assert kinds(drawn_from(4, 1)) == kinds(drawn_from(4, 2))
end
```

- The first says a seed decides the whole wave. The second says another
  seed gives another wave.
- The third counts the newcomers that arrive over the wave's length, and
  checks that there is a place for each and none to spare.
- The last plays the same wave from two seeds. At every tick the same
  kind arrives, or nothing does, so the seed changed no rule of the
  wave.

Last, a test that the game keeps its seed. Add it to `main.nomi`, above
the test "without Enter the start screen stays":

```nomi
test "wave 1 drawn again, from the seed the game kept, comes in at new places"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), []), enter)
    again = started(first)

    assert again.wave.number == 1
    assert again.wave.places != first.wave.places
end
```

If `wave_begun` forgot the seed it drew with, `again` would draw from
the same seed as `first`, and come in at the same places.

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
    std::random.{Generator, Seed}
    std::sound.Playing
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
    shop.Shop
    sounds
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
    Playing Fight
    Shopping Shop
    Over Int
end

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened. `seed` is where the
// next draw starts: each draw hands back a new one, and the game keeps it.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
    seed:     Seed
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

    canvas.run(
        (fresh(settings, []), 0),
        fn (game, tick), input -> (step(game, input), tick + 1),
        fn (game, _) -> scene(game),
        sound: fn (game, tick) -> heard(game, tick),
    )
end

// Nothing sounds at the start screen. The theme plays in a fight, under
// the fight's own sounds, and in the shop. It stops when the game is over,
// and the knell plays.
fn heard(game: Game, tick: Int) -> List<Playing>
    case game.phase
        .Start(_)       -> []
        .Playing(fight) -> [sounds.music(tick), ..sounds.heard(fight, tick)]
        .Shopping(_)    -> [sounds.music(tick)]
        .Over(waited)   -> sounds.ending(waited, tick)
    end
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
        seed: Seed.from_int(1),
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when Controls.play?(controls) -> started(game)
        .Start(waited)                          -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
        .Playing(fight)                         -> fought(game, fight, controls)
        .Shopping(shop)                         -> shopped(game, shop, controls)
        .Over(_) when Controls.play?(controls)  -> fresh(game.settings, game.runs)
        .Over(waited)                           -> {..game, phase: .Over(waited + 1)}
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    wave_begun(game, game.wave.number)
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
        {..after, phase: .Over(0), runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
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

// A tap on a card buys it, as its key does. A tap on the Next wave button
// starts the next wave, as Enter does.
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    tapped_card = Option.flat_map(controls.tapped, Shop.slot_at)
    tapped_button = Option.map(controls.tapped, Shop.on_button?) == Some(True)

    if controls.confirm or tapped_button then
        next_wave(game)
    else
        case Option.otherwise(controls.buy, tapped_card)
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    wave_begun(game, game.wave.number + 1)
end

// Wave `number` begins. Where its enemies come in is drawn from the game's
// seed, and the game keeps the seed the draw hands back.
fn wave_begun(game: Game, number: Int) -> Game
    (wave, seed) = Generator.step(Wave.drawn(number), game.seed)

    {..game, wave:, phase: .Playing(Fight.new(wave)), seed:}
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
        .Over(_)        -> draw_over(game)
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

        picture.text("Press Enter or tap to play", size: 18)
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

test "wave 1 drawn again, from the seed the game kept, comes in at new places"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), []), enter)
    again = started(first)

    assert again.wave.number == 1
    assert again.wave.places != first.wave.places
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
        phase:   .Over(0),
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
    over = {..fresh(Settings.built_in(), []), phase: .Over(0)}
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

// A tap at `x`, `y`: the pointer pressed there on this tick.
fn press_at(x: Float, y: Float) -> Input
    {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: x, pointer_y: y}
end

// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {..fresh(Settings.built_in(), []), dollars: 99.00, phase: .Shopping(Shop.open(1))}
end

test "a tap anywhere starts the game, and at game over goes back to the start screen"
    start = fresh(Settings.built_in(), [])
    over = {..start, phase: .Over(0)}

    assert step(start, press_at(110, 8)).phase is .Playing(_)
    assert step(over, press_at(-50, 90)).phase is .Start(_)
end

test "a tap on a card buys that card, as its key does"
    assert step(shopping(), press_at(-110, 8)).dollars == 91.50
    assert step(shopping(), press_at(0, 8)).dollars == 87.00
    assert step(shopping(), press_at(110, 8)).dollars == 93.00
    assert step(shopping(), {..canvas.idle, keys_pressed: [.Digit3]}).dollars == 93.00
end

test "a tap between the cards buys nothing and stays in the shop"
    game = step(shopping(), press_at(55, 8))

    assert game.dollars == 99.00
    assert game.phase is .Shopping(_)
end

test "a tap on the Next wave button starts the next wave"
    game = step(shopping(), press_at(120, -78))

    assert game.phase is .Playing(_)
    assert game.wave.number == 2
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

// How big a card is.
once wide: Float = 100
once high: Float = 124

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

    picture.rectangle(wide, high)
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
//# The keys, the pointer and a controller. `Controls.read` is the only
//# function that names one.

import
    std::canvas.{self, Button, Controller, Input, Key, Stick}
    place.Place
end

// What the player is asking for this tick. `read` is the only function in
// the game that names a key, the pointer or a controller. `tapped` is where
// the pointer was pressed, on the tick it was pressed, and `toward` is where
// it is while it is held.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool
    tapped:  Option<Place>
    toward:  Option<Place>

    /// What the player asks for this tick, from keys, pointer and controller.
    fn read(input: Input) -> Controls
        pointer = Place{x: input.pointer_x, y: input.pointer_y}
        pad = first_controller(input)
        stick = leaning(pad)

        Controls{
            across:  stronger(axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]), stick.x),
            up:      stronger(axis(input, [.ArrowUp, .W], [.ArrowDown, .S]), stick.y),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]) or pad_pressed?(pad, [.South, .Start]),
            tapped:  if input.pointer_pressed then Some(pointer) else None,
            toward:  if input.pointer_down then Some(pointer) else None,
        }
    end

    /// Enter, South or Start, or a tap anywhere. It starts a game, and at game
    /// over it goes back to the start screen.
    fn play?(controls: Controls) -> Bool
        controls.confirm or controls.tapped is Some(_)
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

// The first controller connected, or one at rest when there is none.
fn first_controller(input: Input) -> Controller
    Iter.first(input.controllers) |> Option.with_default(Controller.idle)
end

// Where a controller asks to swim: its left stick, or its D-pad, whichever
// leans farther. A controller at rest leans nowhere.
fn leaning(pad: Controller) -> Stick
    Stick{
        x: stronger(pad.left.x, dpad(pad, .DpadRight, .DpadLeft)),
        y: stronger(pad.left.y, dpad(pad, .DpadUp, .DpadDown)),
    }
end

// 1 while the D-pad's `forward` arrow is held, -1 for `back`, 0 for both or
// neither, as `axis` does for keys.
fn dpad(pad: Controller, forward: Button, back: Button) -> Float
    ahead = if Set.contains?(pad.buttons, forward) then 1.0 else 0.0
    behind = if Set.contains?(pad.buttons, back) then 1.0 else 0.0

    ahead - behind
end

// Of two ways to go, the one farther from 0.
fn stronger(one: Float, other: Float) -> Float
    if Float.abs(other) > Float.abs(one) then other else one
end

// The card a number key or a face button asks to buy: 1 or West the first,
// 2 or North the second, and 3 or East the third.
//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//! assert slot(pressing(.West)) == Some(0)
//! assert slot(pressing(.North)) == Some(1)
//! assert slot(pressing(.East)) == Some(2)
//! assert slot(pressing(.South)) == None
//
fn slot(input: Input) -> Option<Int>
    pad = first_controller(input)

    if pressed?(input, [.Digit1]) or pad_pressed?(pad, [.West]) then
        Some(0)
    else if pressed?(input, [.Digit2]) or pad_pressed?(pad, [.North]) then
        Some(1)
    else if pressed?(input, [.Digit3]) or pad_pressed?(pad, [.East]) then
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

// True on the tick a button of `buttons` goes down, as `pressed?` is for
// keys.
fn pad_pressed?(pad: Controller, buttons: List<Button>) -> Bool
    Iter.any_match?(buttons, fn button -> Set.contains?(pad.buttons_pressed, button))
end

// The first controller with `button` pressed on this tick, for the tests.
fn pressing(button: Button) -> Input
    pad = {..Controller.idle, buttons: [button], buttons_pressed: [button]}

    {..canvas.idle, controllers: [pad]}
end

test "a press is a tap where the pointer is, on its first tick only"
    press = {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: 110, pointer_y: 8}

    assert Controls.read(press).tapped == Some(Place{x: 110, y: 8})
    assert Controls.read({..press, pointer_pressed: False}).tapped == None
end

test "a held pointer is a place to swim toward, and one let go is none"
    held = {..canvas.idle, pointer_down: True, pointer_x: -40, pointer_y: 25}

    assert Controls.read(held).toward == Some(Place{x: -40, y: 25})
    assert Controls.read(canvas.idle).toward == None
end

test "with no controller, the keys steer as before"
    right = {..canvas.idle, keys: [.ArrowRight]}

    assert Controls.read(right).across == 1
    assert Controls.read(right).up == 0
    assert Controls.read(canvas.idle).across == 0
end

test "the left stick steers, as far as it leans"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: -0.25}}
    tilted = Controls.read({..canvas.idle, controllers: [pad]})

    assert tilted.across == 0.5
    assert tilted.up == -0.25
end

test "of a key and the stick, the one farther from 0 wins"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: 0.5}}
    both = Controls.read({..canvas.idle, keys: [.ArrowLeft], controllers: [pad]})

    assert both.across == -1
    assert both.up == 0.5
end

test "the D-pad steers as the arrow keys do"
    pad = {..Controller.idle, buttons: [.DpadLeft, .DpadUp]}
    held = Controls.read({..canvas.idle, controllers: [pad]})

    assert held.across == -1
    assert held.up == 1
end

test "South or Start confirms, on its first tick only"
    held = {..Controller.idle, buttons: [.South]}

    assert Controls.read(pressing(.South)).confirm
    assert Controls.read(pressing(.Start)).confirm
    assert not Controls.read({..canvas.idle, controllers: [held]}).confirm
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
        screen.words("Press Enter or tap to continue", .Small, .White, 0, -78),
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

        // The narwhal gets to the drift it wants a little at a time, so it
        // glides to a stop when the keys or the pointer are let go.
        drift = Drift.eased(narwhal.drift, Narwhal.wanted(narwhal, controls), 15%)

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

    // The keys say how fast to go. With no key held, a held pointer pulls
    // the narwhal toward it at its speed, until it is closer than 4.
    fn wanted(narwhal: Narwhal, controls: Controls) -> Drift
        keys = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}

        case controls.toward
            Some(to) when keys == Drift.still() and Place.distance(narwhal.place, to) >= 4 ->
                next = Place.toward(narwhal.place, to, narwhal.speed)
                Drift{across: next.x - narwhal.place.x, up: next.y - narwhal.place.y}

            _ ->
                keys
        end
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

// No key held and no pointer: the tests below change the fields they need.
once nothing_held: Controls = Controls{
    across:  0,
    up:      0,
    buy:     None,
    confirm: False,
    tapped:  None,
    toward:  None,
}

test "the narwhal glides: it speeds up over several ticks"
    right = {..nothing_held, across: 1}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..nothing_held, across: 1}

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

test "a held pointer pulls the narwhal toward it"
    held = {..nothing_held, toward: Some(Place{x: 100, y: 0})}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), held)
    two = Narwhal.steered(one, held)

    assert one.place.x > 0 and one.place.y == 0
    assert two.place.x > one.place.x
end

test "the narwhal comes to rest at the pointer"
    held = {..nothing_held, toward: Some(Place{x: 60, y: -30})}

    there = Iter.reduce(0..300, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, held)
    end)

    assert Place.distance(there.place, Place{x: 60, y: -30}) < 4
    assert Narwhal.steered(there, held).place == there.place
end

test "a held key beats the pointer"
    both = {..nothing_held, across: 1, toward: Some(Place{x: -100, y: 0})}

    assert Narwhal.steered(Narwhal.new(Settings.built_in()), both).place.x > 0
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

/// Whether `place` is on the rectangle `width` across and `height` high
/// whose middle is `center`. A place on its edge is on it.
fn inside?(place: Place, center: Place, width: Float, height: Float) -> Bool
    Float.abs(place.x - center.x) <= width / 2 and Float.abs(place.y - center.y) <= height / 2
end

test "a place is inside a rectangle, on its edge too, and not outside it"
    middle = Place{x: 10, y: 20}

    assert inside?(Place{x: 12, y: 17}, middle, 40, 20)
    assert inside?(Place{x: 30, y: 20}, middle, 40, 20)
    assert not inside?(Place{x: 10, y: 31}, middle, 40, 20)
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
    place.{Place, inside?}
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

    /// The slot of the card at `place`, or `None` for a place on no card.
    //! assert Shop.slot_at(Place{x: -110, y: 8}) == Some(0)
    //! assert Shop.slot_at(Place{x: 0, y: 60}) == Some(1)
    //! assert Shop.slot_at(Place{x: 150, y: -40}) == Some(2)
    //! assert Shop.slot_at(Place{x: 55, y: 8}) == None
    //! assert Shop.slot_at(Place{x: 0, y: -70}) == None
    //
    fn slot_at(place: Place) -> Option<Int>
        Iter.find(0..3, fn slot -> inside?(place, spot(slot), cards.wide, cards.high))
    end

    /// Whether `place` is on the Next wave button.
    fn on_button?(place: Place) -> Bool
        inside?(place, button, button_wide, button_high)
    end

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
                |> Place.moved_to(spot(slot))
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
            next_button(),
            screen.words(
                "Tap a card or press 1, 2 or 3.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// The middle of the card in each slot: the three in a row, 110 apart.
fn spot(slot: Int) -> Place
    Place{x: Int.to_float(slot - 1) * 110, y: 8}
end

// The middle of the Next wave button.
once button: Place = Place{x: 120, y: -78}

// How big the button is.
once button_wide: Float = 80
once button_high: Float = 24

fn next_button() -> Picture
    [
        picture.rectangle(button_wide, button_high)
        |> picture.fill(.Rgb((40, 110, 80)))
        |> picture.outline(.Rgb((140, 230, 150)), 2),

        screen.words("Next wave", .Medium, .White, 0, 0),
    ]
    |> picture.group()
    |> Place.moved_to(button)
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

// FILE: sounds.nomi
//# What the game sounds like. Each sound is made here, and `heard` says
//# which are sounding in a fight at a tick.

import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Playing, Sound}
    cues.{Cue, Mark}
    fight.Fight
    place.Place
    waves.Wave
end

fn shot() -> Sound
    sound.tone(Pitch"700hz", Duration"90ms")
    |> sound.slide(Pitch"300hz")
    |> sound.fading(Duration"90ms")
    |> sound.volume(12%)
end

fn pop() -> Sound
    sound.mix([
        sound.noise(Duration"120ms") |> sound.fading(Duration"120ms") |> sound.volume(25%),

        sound.tone(Pitch"220hz", Duration"140ms", .Triangle)
        |> sound.slide(Pitch"80hz")
        |> sound.fading(Duration"140ms")
        |> sound.volume(40%),
    ])
end

fn gain() -> Sound
    sound.sequence([
        sound.tone(Pitch"E6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
        sound.tone(Pitch"A6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
    ])
    |> sound.volume(15%)
end

fn ouch() -> Sound
    sound.tone(Pitch"200hz", Duration"250ms", .Saw)
    |> sound.slide(Pitch"90hz")
    |> sound.fading(Duration"250ms")
    |> sound.volume(30%)
end

fn fanfare() -> Sound
    sound.sequence([
        sound.tone(Pitch"C4", Duration"110ms", .Triangle) |> sound.volume(35%),
        sound.tone(Pitch"G4", Duration"110ms", .Triangle) |> sound.volume(35%),

        sound.tone(Pitch"C5", Duration"220ms", .Triangle)
        |> sound.fading(Duration"150ms")
        |> sound.volume(35%),
    ])
end

fn knell() -> Sound
    sound.sequence([
        sound.tone(Pitch"G4", Duration"150ms", .Triangle),
        sound.tone(Pitch"E4", Duration"150ms", .Triangle),
        sound.tone(Pitch"C4", Duration"150ms", .Triangle),
        sound.tone(Pitch"A3", Duration"550ms", .Triangle) |> sound.fading(Duration"450ms"),
    ])
    |> sound.volume(35%)
end

fn note(pitch: Pitch, lasting: Duration, wave: sound.Wave) -> Sound
    sound.tone(pitch, lasting, wave) |> sound.fading(lasting)
end

// Sixteen notes of 250 ms over eight of 500 ms: four seconds, 240 ticks.
//! assert sound.length(theme()) == Duration"4s"
//
fn theme() -> Sound
    melody =
        [
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"C5",
            Pitch"D5",
            Pitch"C5",
            Pitch"B4",
            Pitch"G4",
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"A5",
            Pitch"G5",
            Pitch"E5",
            Pitch"D5",
            Pitch"B4",
        ]
        |> Iter.map(fn pitch -> note(pitch, Duration"250ms", .Triangle))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(8%)

    bass =
        [Pitch"A2", Pitch"A2", Pitch"G2", Pitch"G2", Pitch"F2", Pitch"F2", Pitch"E2", Pitch"E2"]
        |> Iter.map(fn pitch -> note(pitch, Duration"500ms", .Sine))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(12%)

    sound.mix([melody, bass])
end

fn of(mark: Mark) -> Sound
    case mark
        .Pop(_)  -> pop()
        .Gain(_) -> gain()
        .Ouch    -> ouch()
    end
end

/// The sounds of the fight at `tick`.
/// The fanfare began `fight.age` ticks ago, and plays for the fight's first
/// 30 ticks. A cue began `age` ticks ago, and a shot when its life was 12.
fn heard(fight: Fight, tick: Int) -> List<Playing>
    start = if fight.age < 30 then [sound.at(fanfare(), tick - fight.age)] else []

    [
        ..start,
        ..Iter.map(fight.cues, fn cue -> sound.at(of(cue.mark), tick - cue.age)),
        ..Iter.map(fight.shots, fn flying -> sound.at(shot(), tick - (12 - flying.life)))
    ]
end

/// The theme starts again every 240 ticks.
//! assert music(239).began == 0
//! assert music(240).began == 240
//
fn music(tick: Int) -> Playing
    sound.at(theme(), tick - Int.remainder(tick, 240))
end

/// The knell began when the game ended, `waited` ticks ago, and lasts one
/// second, 60 ticks.
//! assert ending(10, 100) == [sound.at(knell(), 90)]
//! assert ending(60, 100) == []
//! assert sound.length(knell()) == Duration"1s"
//
fn ending(waited: Int, tick: Int) -> List<Playing>
    if waited < 60 then [sound.at(knell(), tick - waited)] else []
end

test "a fight's fanfare began when the fight did"
    fight = {..Fight.new(Wave.at(1)), age: 10}

    assert heard(fight, 100) == [sound.at(fanfare(), 90)]
end

test "after its first 30 ticks, a fight with nothing happening is silent"
    fight = {..Fight.new(Wave.at(1)), age: 30}

    assert heard(fight, 100) == []
end

test "a cue three ticks old began three ticks ago"
    bite = Cue{place: Place{x: 0, y: 0}, mark: .Ouch, age: 3}
    fight = {..Fight.new(Wave.at(1)), age: 30, cues: [bite]}

    assert heard(fight, 100) == [sound.at(ouch(), 97)]
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive, which kinds, and
//# where each one comes in.

import
    std::random.{Generator, Seed}
    enemies.{Enemy, Kind}
    place.Place
    screen
end

// `places` are where the wave's newcomers come in, in the order they
// arrive. `Wave.at` has none yet, and `Wave.drawn` draws them.
struct Wave
    number: Int
    length: PositiveInt
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>
    places: List<Place>

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
            places: [],
        }
    end

    /// Wave `number`, with a place drawn for each newcomer. A newcomer
    /// arrives every `gap` ticks, so `length / gap` of them arrive.
    fn drawn(number: Int) -> Generator<Wave>
        wave = Wave.at(number)

        Wave.entry()
        |> Generator.list(wave.length / wave.gap)
        |> Generator.map(fn places -> {..wave, places:})
    end

    // Where one newcomer comes in: a share of the way along an edge, then
    // one of the four edges, right outside the arena.
    fn entry() -> Generator<Place>
        Generator.float(0.0..1.0)
        |> Generator.flat_map(fn share ->
            across = (share - 0.5) * screen.wide
            up = (share - 0.5) * screen.high
            side = screen.wide / 2 + 15
            top = screen.high / 2 + 15

            Generator.uniform([
                Place{x: across, y: top},
                Place{x: side, y: up},
                Place{x: across, y: -top},
                Place{x: -side, y: up},
            ])
        end)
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

    /// The newcomer of this tick, if one arrives. The first comes in at the
    /// first place, the second at the second, and so on.
    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        n = age / wave.gap

        if Int.remainder(age, wave.gap) == 0 then
            Iter.get(wave.places, n - 1) |> Option.map(fn place -> Wave.newcomer(wave, n, place))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int, place: Place) -> Enemy
        kind =
            case wave.sharks
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        Enemy.new(place, kind)
    end
end

// Wave `number`, drawn from `Seed.from_int(n)`.
fn drawn_from(number: Int, n: Int) -> Wave
    (wave, _) = Generator.step(Wave.drawn(number), Seed.from_int(n))
    wave
end

// The kind of newcomer that arrives on each tick of `wave`, or `None`.
fn kinds(wave: Wave) -> List<Option<Kind>>
    [..Iter.map(1..=wave.length, fn age -> Wave.arrival(wave, age) |> Option.map(.kind))]
end

test "an enemy arrives when the gap says so"
    wave = drawn_from(1, 1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)
    somewhere = Place{x: 0, y: 0}

    assert Wave.newcomer(wave, 6, somewhere).kind is .Shark
    assert Wave.newcomer(wave, 7, somewhere).kind is .Crab
end

test "newcomers come in at the top, right, bottom and left edges"
    places = drawn_from(20, 1).places

    assert Iter.any_match?(places, fn place -> place.y > screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x > screen.wide / 2)
    assert Iter.any_match?(places, fn place -> place.y < -screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x < -screen.wide / 2)
end

test "every arriving enemy starts on an edge, right outside the arena"
    side = screen.wide / 2 + 15
    top = screen.high / 2 + 15

    assert Iter.all_match?(drawn_from(20, 1).places, fn place ->
        on_top_or_bottom = Float.abs(place.y) == top and Float.abs(place.x) <= screen.wide / 2
        on_a_side = Float.abs(place.x) == side and Float.abs(place.y) <= screen.high / 2
        on_top_or_bottom or on_a_side
    end)
end

test "the same seed gives the same wave"
    assert drawn_from(3, 7) == drawn_from(3, 7)
end

test "two seeds give different places"
    assert drawn_from(3, 1).places != drawn_from(3, 2).places
end

test "every newcomer of a wave has a place, and none is left over"
    wave = drawn_from(4, 1)
    arrived = Iter.count(Iter.filter(kinds(wave), fn kind -> kind is Some(_)))

    assert arrived == wave.length / wave.gap
    assert Iter.count(wave.places) == arrived
end

test "the seed changes where newcomers come in, and not when or which kind"
    assert kinds(drawn_from(4, 1)) == kinds(drawn_from(4, 2))
end

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```

Press **Play** and play two waves. The crabs come from new places in
each, and never in turns. In the output, all 102 tests pass. Lose and
play again, though, and the first wave is the one you saw before: every
game still starts from seed 1.

### A shuffled shop

`Shop.open` picks its three cards by the wave's number: it skips as
many of the six items as the remainder of the number divided by 6. In
this step the shop shuffles the six and offers the first three.
`Generator.shuffle` draws a new order of a list, each order as likely
as any other. The first three of a shuffled shelf are three different
items, any three of the six.

The prices do not change. They come from the items, the wave's number
and the slot, so `open` splits in two: `stocked` makes the shop from
the items it is given, and `open` draws which items. In `shop.nomi`,
add `std::random.{Generator, Seed}` to the imports, below
`std::picture`, and change `open` to these two:

```nomi
    /// The shop after wave `number`: three of the six items, in an order
    /// drawn from the seed.
    fn open(number: Int) -> Generator<Shop>
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]

        Generator.shuffle(shelf)
        |> Generator.map(fn order -> Shop.stocked(number, [..Iter.take(order, 3)]))
    end

    /// A shop that offers `items` after wave `number`, the first at 25% off.
    fn stocked(number: Int, items: List<Item>) -> Shop
        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            items
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end
```

- `open` hands back a `Generator<Shop>`, a shop not drawn yet, as
  `Wave.drawn` hands back a wave. The game steps it.
- `Generator.map` hands the shuffled list to the function, which takes
  the first three with `Iter.take` and stocks the shop with them.
- `stocked` is the old `open` without the choosing. The line for `skip`
  and the lines that skipped are gone.

The tests of buying used `Shop.open(1)`. They test buying, not the
shuffle, so they get three cards picked by hand: the three that
`Shop.open(1)` offered before. Add this above the tests:

```nomi
// Three cards for the tests below, as a shop after wave 1 might offer them.
once sample: Shop = Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])
```

In the first test, the shop is the sample. Change its first two lines to
one:

```nomi
    prices = sample.offers |> Iter.map(Offer.price) |> Iter.to_list()
```

In the other three tests that call `Shop.open(1)`, change it to
`sample`. The shorter call fits on one line:

```nomi
    purchase = must Shop.buy(sample, 2, narwhal, 10.00)
```

```nomi
    assert Shop.buy(sample, 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
```

```nomi
    assert Shop.buy(sample, 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
```

Then test the shuffle. Add these at the end of `shop.nomi`:

```nomi
// The items of the shop after wave 1, drawn from `Seed.from_int(n)`.
fn items_from(n: Int) -> List<Item>
    (shop, _) = Generator.step(Shop.open(1), Seed.from_int(n))
    [..Iter.map(shop.offers, .item)]
end

test "the shop offers three different items"
    assert Iter.all_match?(1..=20, fn n -> Iter.count(Iter.to_set(items_from(n))) == 3)
end

test "the same seed gives the same shop"
    assert items_from(4) == items_from(4)
end

test "two seeds can give different shops"
    assert items_from(1) != items_from(2)
end
```

- A set holds each value once, as in
  [chapter 22](/book/lists-from-numbers/). A shop with an item twice
  would make a set of fewer than 3. The first test tries twenty seeds.
- Six items give 120 shops of three in order, so two seeds give the same
  shop about one time in 120. The last test says "can": it names two
  seeds that give different shops.

In `main.nomi`, `shop_opened` draws the shop from the game's seed and
keeps the next one. Change it to this:

```nomi
// The wave is over. Sand dollars left in the arena pay half. The shop's
// cards are drawn from the game's seed.
fn shop_opened(game: Game, fight: Fight) -> Game
    (shop, seed) = Generator.step(Shop.open(game.wave.number), game.seed)

    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(shop),
        seed:,
    }
end
```

`shopping`, the shop that the tests of tapping use, gets the sample's
three cards, so those tests still know what each card costs:

```nomi
// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {
        ..fresh(Settings.built_in(), []),
        dollars: 99.00,
        phase:   .Shopping(Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])),
    }
end
```

The test "holding a number key buys once" opened its own shop with
`Shop.open(1)`, which is a draw now. Make it use `shopping` too:

```nomi
test "holding a number key buys once"
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping(), {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping().dollars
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
    std::io
    std::picture.{self, Picture}
    std::random.{Generator, Seed}
    std::sound.Playing
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
    shop.Shop
    sounds
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
    Playing Fight
    Shopping Shop
    Over Int
end

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened. `seed` is where the
// next draw starts: each draw hands back a new one, and the game keeps it.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
    seed:     Seed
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

    canvas.run(
        (fresh(settings, []), 0),
        fn (game, tick), input -> (step(game, input), tick + 1),
        fn (game, _) -> scene(game),
        sound: fn (game, tick) -> heard(game, tick),
    )
end

// Nothing sounds at the start screen. The theme plays in a fight, under
// the fight's own sounds, and in the shop. It stops when the game is over,
// and the knell plays.
fn heard(game: Game, tick: Int) -> List<Playing>
    case game.phase
        .Start(_)       -> []
        .Playing(fight) -> [sounds.music(tick), ..sounds.heard(fight, tick)]
        .Shopping(_)    -> [sounds.music(tick)]
        .Over(waited)   -> sounds.ending(waited, tick)
    end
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
        seed: Seed.from_int(1),
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when Controls.play?(controls) -> started(game)
        .Start(waited)                          -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
        .Playing(fight)                         -> fought(game, fight, controls)
        .Shopping(shop)                         -> shopped(game, shop, controls)
        .Over(_) when Controls.play?(controls)  -> fresh(game.settings, game.runs)
        .Over(waited)                           -> {..game, phase: .Over(waited + 1)}
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    wave_begun(game, game.wave.number)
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
        {..after, phase: .Over(0), runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half. The shop's
// cards are drawn from the game's seed.
fn shop_opened(game: Game, fight: Fight) -> Game
    (shop, seed) = Generator.step(Shop.open(game.wave.number), game.seed)

    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(shop),
        seed:,
    }
end

// A tap on a card buys it, as its key does. A tap on the Next wave button
// starts the next wave, as Enter does.
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    tapped_card = Option.flat_map(controls.tapped, Shop.slot_at)
    tapped_button = Option.map(controls.tapped, Shop.on_button?) == Some(True)

    if controls.confirm or tapped_button then
        next_wave(game)
    else
        case Option.otherwise(controls.buy, tapped_card)
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    wave_begun(game, game.wave.number + 1)
end

// Wave `number` begins. Where its enemies come in is drawn from the game's
// seed, and the game keeps the seed the draw hands back.
fn wave_begun(game: Game, number: Int) -> Game
    (wave, seed) = Generator.step(Wave.drawn(number), game.seed)

    {..game, wave:, phase: .Playing(Fight.new(wave)), seed:}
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
        .Over(_)        -> draw_over(game)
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

        picture.text("Press Enter or tap to play", size: 18)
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

test "wave 1 drawn again, from the seed the game kept, comes in at new places"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), []), enter)
    again = started(first)

    assert again.wave.number == 1
    assert again.wave.places != first.wave.places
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
        phase:   .Over(0),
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
    over = {..fresh(Settings.built_in(), []), phase: .Over(0)}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping(), {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping().dollars
    assert step(bought, held).dollars == bought.dollars
end

// A tap at `x`, `y`: the pointer pressed there on this tick.
fn press_at(x: Float, y: Float) -> Input
    {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: x, pointer_y: y}
end

// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {
        ..fresh(Settings.built_in(), []),
        dollars: 99.00,
        phase:   .Shopping(Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])),
    }
end

test "a tap anywhere starts the game, and at game over goes back to the start screen"
    start = fresh(Settings.built_in(), [])
    over = {..start, phase: .Over(0)}

    assert step(start, press_at(110, 8)).phase is .Playing(_)
    assert step(over, press_at(-50, 90)).phase is .Start(_)
end

test "a tap on a card buys that card, as its key does"
    assert step(shopping(), press_at(-110, 8)).dollars == 91.50
    assert step(shopping(), press_at(0, 8)).dollars == 87.00
    assert step(shopping(), press_at(110, 8)).dollars == 93.00
    assert step(shopping(), {..canvas.idle, keys_pressed: [.Digit3]}).dollars == 93.00
end

test "a tap between the cards buys nothing and stays in the shop"
    game = step(shopping(), press_at(55, 8))

    assert game.dollars == 99.00
    assert game.phase is .Shopping(_)
end

test "a tap on the Next wave button starts the next wave"
    game = step(shopping(), press_at(120, -78))

    assert game.phase is .Playing(_)
    assert game.wave.number == 2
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

// How big a card is.
once wide: Float = 100
once high: Float = 124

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

    picture.rectangle(wide, high)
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
//# The keys, the pointer and a controller. `Controls.read` is the only
//# function that names one.

import
    std::canvas.{self, Button, Controller, Input, Key, Stick}
    place.Place
end

// What the player is asking for this tick. `read` is the only function in
// the game that names a key, the pointer or a controller. `tapped` is where
// the pointer was pressed, on the tick it was pressed, and `toward` is where
// it is while it is held.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool
    tapped:  Option<Place>
    toward:  Option<Place>

    /// What the player asks for this tick, from keys, pointer and controller.
    fn read(input: Input) -> Controls
        pointer = Place{x: input.pointer_x, y: input.pointer_y}
        pad = first_controller(input)
        stick = leaning(pad)

        Controls{
            across:  stronger(axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]), stick.x),
            up:      stronger(axis(input, [.ArrowUp, .W], [.ArrowDown, .S]), stick.y),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]) or pad_pressed?(pad, [.South, .Start]),
            tapped:  if input.pointer_pressed then Some(pointer) else None,
            toward:  if input.pointer_down then Some(pointer) else None,
        }
    end

    /// Enter, South or Start, or a tap anywhere. It starts a game, and at game
    /// over it goes back to the start screen.
    fn play?(controls: Controls) -> Bool
        controls.confirm or controls.tapped is Some(_)
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

// The first controller connected, or one at rest when there is none.
fn first_controller(input: Input) -> Controller
    Iter.first(input.controllers) |> Option.with_default(Controller.idle)
end

// Where a controller asks to swim: its left stick, or its D-pad, whichever
// leans farther. A controller at rest leans nowhere.
fn leaning(pad: Controller) -> Stick
    Stick{
        x: stronger(pad.left.x, dpad(pad, .DpadRight, .DpadLeft)),
        y: stronger(pad.left.y, dpad(pad, .DpadUp, .DpadDown)),
    }
end

// 1 while the D-pad's `forward` arrow is held, -1 for `back`, 0 for both or
// neither, as `axis` does for keys.
fn dpad(pad: Controller, forward: Button, back: Button) -> Float
    ahead = if Set.contains?(pad.buttons, forward) then 1.0 else 0.0
    behind = if Set.contains?(pad.buttons, back) then 1.0 else 0.0

    ahead - behind
end

// Of two ways to go, the one farther from 0.
fn stronger(one: Float, other: Float) -> Float
    if Float.abs(other) > Float.abs(one) then other else one
end

// The card a number key or a face button asks to buy: 1 or West the first,
// 2 or North the second, and 3 or East the third.
//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//! assert slot(pressing(.West)) == Some(0)
//! assert slot(pressing(.North)) == Some(1)
//! assert slot(pressing(.East)) == Some(2)
//! assert slot(pressing(.South)) == None
//
fn slot(input: Input) -> Option<Int>
    pad = first_controller(input)

    if pressed?(input, [.Digit1]) or pad_pressed?(pad, [.West]) then
        Some(0)
    else if pressed?(input, [.Digit2]) or pad_pressed?(pad, [.North]) then
        Some(1)
    else if pressed?(input, [.Digit3]) or pad_pressed?(pad, [.East]) then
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

// True on the tick a button of `buttons` goes down, as `pressed?` is for
// keys.
fn pad_pressed?(pad: Controller, buttons: List<Button>) -> Bool
    Iter.any_match?(buttons, fn button -> Set.contains?(pad.buttons_pressed, button))
end

// The first controller with `button` pressed on this tick, for the tests.
fn pressing(button: Button) -> Input
    pad = {..Controller.idle, buttons: [button], buttons_pressed: [button]}

    {..canvas.idle, controllers: [pad]}
end

test "a press is a tap where the pointer is, on its first tick only"
    press = {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: 110, pointer_y: 8}

    assert Controls.read(press).tapped == Some(Place{x: 110, y: 8})
    assert Controls.read({..press, pointer_pressed: False}).tapped == None
end

test "a held pointer is a place to swim toward, and one let go is none"
    held = {..canvas.idle, pointer_down: True, pointer_x: -40, pointer_y: 25}

    assert Controls.read(held).toward == Some(Place{x: -40, y: 25})
    assert Controls.read(canvas.idle).toward == None
end

test "with no controller, the keys steer as before"
    right = {..canvas.idle, keys: [.ArrowRight]}

    assert Controls.read(right).across == 1
    assert Controls.read(right).up == 0
    assert Controls.read(canvas.idle).across == 0
end

test "the left stick steers, as far as it leans"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: -0.25}}
    tilted = Controls.read({..canvas.idle, controllers: [pad]})

    assert tilted.across == 0.5
    assert tilted.up == -0.25
end

test "of a key and the stick, the one farther from 0 wins"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: 0.5}}
    both = Controls.read({..canvas.idle, keys: [.ArrowLeft], controllers: [pad]})

    assert both.across == -1
    assert both.up == 0.5
end

test "the D-pad steers as the arrow keys do"
    pad = {..Controller.idle, buttons: [.DpadLeft, .DpadUp]}
    held = Controls.read({..canvas.idle, controllers: [pad]})

    assert held.across == -1
    assert held.up == 1
end

test "South or Start confirms, on its first tick only"
    held = {..Controller.idle, buttons: [.South]}

    assert Controls.read(pressing(.South)).confirm
    assert Controls.read(pressing(.Start)).confirm
    assert not Controls.read({..canvas.idle, controllers: [held]}).confirm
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
        screen.words("Press Enter or tap to continue", .Small, .White, 0, -78),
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

        // The narwhal gets to the drift it wants a little at a time, so it
        // glides to a stop when the keys or the pointer are let go.
        drift = Drift.eased(narwhal.drift, Narwhal.wanted(narwhal, controls), 15%)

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

    // The keys say how fast to go. With no key held, a held pointer pulls
    // the narwhal toward it at its speed, until it is closer than 4.
    fn wanted(narwhal: Narwhal, controls: Controls) -> Drift
        keys = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}

        case controls.toward
            Some(to) when keys == Drift.still() and Place.distance(narwhal.place, to) >= 4 ->
                next = Place.toward(narwhal.place, to, narwhal.speed)
                Drift{across: next.x - narwhal.place.x, up: next.y - narwhal.place.y}

            _ ->
                keys
        end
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

// No key held and no pointer: the tests below change the fields they need.
once nothing_held: Controls = Controls{
    across:  0,
    up:      0,
    buy:     None,
    confirm: False,
    tapped:  None,
    toward:  None,
}

test "the narwhal glides: it speeds up over several ticks"
    right = {..nothing_held, across: 1}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..nothing_held, across: 1}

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

test "a held pointer pulls the narwhal toward it"
    held = {..nothing_held, toward: Some(Place{x: 100, y: 0})}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), held)
    two = Narwhal.steered(one, held)

    assert one.place.x > 0 and one.place.y == 0
    assert two.place.x > one.place.x
end

test "the narwhal comes to rest at the pointer"
    held = {..nothing_held, toward: Some(Place{x: 60, y: -30})}

    there = Iter.reduce(0..300, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, held)
    end)

    assert Place.distance(there.place, Place{x: 60, y: -30}) < 4
    assert Narwhal.steered(there, held).place == there.place
end

test "a held key beats the pointer"
    both = {..nothing_held, across: 1, toward: Some(Place{x: -100, y: 0})}

    assert Narwhal.steered(Narwhal.new(Settings.built_in()), both).place.x > 0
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

/// Whether `place` is on the rectangle `width` across and `height` high
/// whose middle is `center`. A place on its edge is on it.
fn inside?(place: Place, center: Place, width: Float, height: Float) -> Bool
    Float.abs(place.x - center.x) <= width / 2 and Float.abs(place.y - center.y) <= height / 2
end

test "a place is inside a rectangle, on its edge too, and not outside it"
    middle = Place{x: 10, y: 20}

    assert inside?(Place{x: 12, y: 17}, middle, 40, 20)
    assert inside?(Place{x: 30, y: 20}, middle, 40, 20)
    assert not inside?(Place{x: 10, y: 31}, middle, 40, 20)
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
    std::random.{Generator, Seed}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    place.{Place, inside?}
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

    /// The shop after wave `number`: three of the six items, in an order
    /// drawn from the seed.
    fn open(number: Int) -> Generator<Shop>
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]

        Generator.shuffle(shelf)
        |> Generator.map(fn order -> Shop.stocked(number, [..Iter.take(order, 3)]))
    end

    /// A shop that offers `items` after wave `number`, the first at 25% off.
    fn stocked(number: Int, items: List<Item>) -> Shop
        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            items
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(sample, 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(sample, 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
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

    /// The slot of the card at `place`, or `None` for a place on no card.
    //! assert Shop.slot_at(Place{x: -110, y: 8}) == Some(0)
    //! assert Shop.slot_at(Place{x: 0, y: 60}) == Some(1)
    //! assert Shop.slot_at(Place{x: 150, y: -40}) == Some(2)
    //! assert Shop.slot_at(Place{x: 55, y: 8}) == None
    //! assert Shop.slot_at(Place{x: 0, y: -70}) == None
    //
    fn slot_at(place: Place) -> Option<Int>
        Iter.find(0..3, fn slot -> inside?(place, spot(slot), cards.wide, cards.high))
    end

    /// Whether `place` is on the Next wave button.
    fn on_button?(place: Place) -> Bool
        inside?(place, button, button_wide, button_high)
    end

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
                |> Place.moved_to(spot(slot))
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
            next_button(),
            screen.words(
                "Tap a card or press 1, 2 or 3.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// The middle of the card in each slot: the three in a row, 110 apart.
fn spot(slot: Int) -> Place
    Place{x: Int.to_float(slot - 1) * 110, y: 8}
end

// The middle of the Next wave button.
once button: Place = Place{x: 120, y: -78}

// How big the button is.
once button_wide: Float = 80
once button_high: Float = 24

fn next_button() -> Picture
    [
        picture.rectangle(button_wide, button_high)
        |> picture.fill(.Rgb((40, 110, 80)))
        |> picture.outline(.Rgb((140, 230, 150)), 2),

        screen.words("Next wave", .Medium, .White, 0, 0),
    ]
    |> picture.group()
    |> Place.moved_to(button)
end

// Three cards for the tests below, as a shop after wave 1 might offer them.
once sample: Shop = Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])

test "the shop of wave 1 offers three things, the first at 25% off"
    prices = sample.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(sample, 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

// The items of the shop after wave 1, drawn from `Seed.from_int(n)`.
fn items_from(n: Int) -> List<Item>
    (shop, _) = Generator.step(Shop.open(1), Seed.from_int(n))
    [..Iter.map(shop.offers, .item)]
end

test "the shop offers three different items"
    assert Iter.all_match?(1..=20, fn n -> Iter.count(Iter.to_set(items_from(n))) == 3)
end

test "the same seed gives the same shop"
    assert items_from(4) == items_from(4)
end

test "two seeds can give different shops"
    assert items_from(1) != items_from(2)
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

// FILE: sounds.nomi
//# What the game sounds like. Each sound is made here, and `heard` says
//# which are sounding in a fight at a tick.

import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Playing, Sound}
    cues.{Cue, Mark}
    fight.Fight
    place.Place
    waves.Wave
end

fn shot() -> Sound
    sound.tone(Pitch"700hz", Duration"90ms")
    |> sound.slide(Pitch"300hz")
    |> sound.fading(Duration"90ms")
    |> sound.volume(12%)
end

fn pop() -> Sound
    sound.mix([
        sound.noise(Duration"120ms") |> sound.fading(Duration"120ms") |> sound.volume(25%),

        sound.tone(Pitch"220hz", Duration"140ms", .Triangle)
        |> sound.slide(Pitch"80hz")
        |> sound.fading(Duration"140ms")
        |> sound.volume(40%),
    ])
end

fn gain() -> Sound
    sound.sequence([
        sound.tone(Pitch"E6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
        sound.tone(Pitch"A6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
    ])
    |> sound.volume(15%)
end

fn ouch() -> Sound
    sound.tone(Pitch"200hz", Duration"250ms", .Saw)
    |> sound.slide(Pitch"90hz")
    |> sound.fading(Duration"250ms")
    |> sound.volume(30%)
end

fn fanfare() -> Sound
    sound.sequence([
        sound.tone(Pitch"C4", Duration"110ms", .Triangle) |> sound.volume(35%),
        sound.tone(Pitch"G4", Duration"110ms", .Triangle) |> sound.volume(35%),

        sound.tone(Pitch"C5", Duration"220ms", .Triangle)
        |> sound.fading(Duration"150ms")
        |> sound.volume(35%),
    ])
end

fn knell() -> Sound
    sound.sequence([
        sound.tone(Pitch"G4", Duration"150ms", .Triangle),
        sound.tone(Pitch"E4", Duration"150ms", .Triangle),
        sound.tone(Pitch"C4", Duration"150ms", .Triangle),
        sound.tone(Pitch"A3", Duration"550ms", .Triangle) |> sound.fading(Duration"450ms"),
    ])
    |> sound.volume(35%)
end

fn note(pitch: Pitch, lasting: Duration, wave: sound.Wave) -> Sound
    sound.tone(pitch, lasting, wave) |> sound.fading(lasting)
end

// Sixteen notes of 250 ms over eight of 500 ms: four seconds, 240 ticks.
//! assert sound.length(theme()) == Duration"4s"
//
fn theme() -> Sound
    melody =
        [
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"C5",
            Pitch"D5",
            Pitch"C5",
            Pitch"B4",
            Pitch"G4",
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"A5",
            Pitch"G5",
            Pitch"E5",
            Pitch"D5",
            Pitch"B4",
        ]
        |> Iter.map(fn pitch -> note(pitch, Duration"250ms", .Triangle))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(8%)

    bass =
        [Pitch"A2", Pitch"A2", Pitch"G2", Pitch"G2", Pitch"F2", Pitch"F2", Pitch"E2", Pitch"E2"]
        |> Iter.map(fn pitch -> note(pitch, Duration"500ms", .Sine))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(12%)

    sound.mix([melody, bass])
end

fn of(mark: Mark) -> Sound
    case mark
        .Pop(_)  -> pop()
        .Gain(_) -> gain()
        .Ouch    -> ouch()
    end
end

/// The sounds of the fight at `tick`.
/// The fanfare began `fight.age` ticks ago, and plays for the fight's first
/// 30 ticks. A cue began `age` ticks ago, and a shot when its life was 12.
fn heard(fight: Fight, tick: Int) -> List<Playing>
    start = if fight.age < 30 then [sound.at(fanfare(), tick - fight.age)] else []

    [
        ..start,
        ..Iter.map(fight.cues, fn cue -> sound.at(of(cue.mark), tick - cue.age)),
        ..Iter.map(fight.shots, fn flying -> sound.at(shot(), tick - (12 - flying.life)))
    ]
end

/// The theme starts again every 240 ticks.
//! assert music(239).began == 0
//! assert music(240).began == 240
//
fn music(tick: Int) -> Playing
    sound.at(theme(), tick - Int.remainder(tick, 240))
end

/// The knell began when the game ended, `waited` ticks ago, and lasts one
/// second, 60 ticks.
//! assert ending(10, 100) == [sound.at(knell(), 90)]
//! assert ending(60, 100) == []
//! assert sound.length(knell()) == Duration"1s"
//
fn ending(waited: Int, tick: Int) -> List<Playing>
    if waited < 60 then [sound.at(knell(), tick - waited)] else []
end

test "a fight's fanfare began when the fight did"
    fight = {..Fight.new(Wave.at(1)), age: 10}

    assert heard(fight, 100) == [sound.at(fanfare(), 90)]
end

test "after its first 30 ticks, a fight with nothing happening is silent"
    fight = {..Fight.new(Wave.at(1)), age: 30}

    assert heard(fight, 100) == []
end

test "a cue three ticks old began three ticks ago"
    bite = Cue{place: Place{x: 0, y: 0}, mark: .Ouch, age: 3}
    fight = {..Fight.new(Wave.at(1)), age: 30, cues: [bite]}

    assert heard(fight, 100) == [sound.at(ouch(), 97)]
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive, which kinds, and
//# where each one comes in.

import
    std::random.{Generator, Seed}
    enemies.{Enemy, Kind}
    place.Place
    screen
end

// `places` are where the wave's newcomers come in, in the order they
// arrive. `Wave.at` has none yet, and `Wave.drawn` draws them.
struct Wave
    number: Int
    length: PositiveInt
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>
    places: List<Place>

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
            places: [],
        }
    end

    /// Wave `number`, with a place drawn for each newcomer. A newcomer
    /// arrives every `gap` ticks, so `length / gap` of them arrive.
    fn drawn(number: Int) -> Generator<Wave>
        wave = Wave.at(number)

        Wave.entry()
        |> Generator.list(wave.length / wave.gap)
        |> Generator.map(fn places -> {..wave, places:})
    end

    // Where one newcomer comes in: a share of the way along an edge, then
    // one of the four edges, right outside the arena.
    fn entry() -> Generator<Place>
        Generator.float(0.0..1.0)
        |> Generator.flat_map(fn share ->
            across = (share - 0.5) * screen.wide
            up = (share - 0.5) * screen.high
            side = screen.wide / 2 + 15
            top = screen.high / 2 + 15

            Generator.uniform([
                Place{x: across, y: top},
                Place{x: side, y: up},
                Place{x: across, y: -top},
                Place{x: -side, y: up},
            ])
        end)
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

    /// The newcomer of this tick, if one arrives. The first comes in at the
    /// first place, the second at the second, and so on.
    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        n = age / wave.gap

        if Int.remainder(age, wave.gap) == 0 then
            Iter.get(wave.places, n - 1) |> Option.map(fn place -> Wave.newcomer(wave, n, place))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int, place: Place) -> Enemy
        kind =
            case wave.sharks
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        Enemy.new(place, kind)
    end
end

// Wave `number`, drawn from `Seed.from_int(n)`.
fn drawn_from(number: Int, n: Int) -> Wave
    (wave, _) = Generator.step(Wave.drawn(number), Seed.from_int(n))
    wave
end

// The kind of newcomer that arrives on each tick of `wave`, or `None`.
fn kinds(wave: Wave) -> List<Option<Kind>>
    [..Iter.map(1..=wave.length, fn age -> Wave.arrival(wave, age) |> Option.map(.kind))]
end

test "an enemy arrives when the gap says so"
    wave = drawn_from(1, 1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)
    somewhere = Place{x: 0, y: 0}

    assert Wave.newcomer(wave, 6, somewhere).kind is .Shark
    assert Wave.newcomer(wave, 7, somewhere).kind is .Crab
end

test "newcomers come in at the top, right, bottom and left edges"
    places = drawn_from(20, 1).places

    assert Iter.any_match?(places, fn place -> place.y > screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x > screen.wide / 2)
    assert Iter.any_match?(places, fn place -> place.y < -screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x < -screen.wide / 2)
end

test "every arriving enemy starts on an edge, right outside the arena"
    side = screen.wide / 2 + 15
    top = screen.high / 2 + 15

    assert Iter.all_match?(drawn_from(20, 1).places, fn place ->
        on_top_or_bottom = Float.abs(place.y) == top and Float.abs(place.x) <= screen.wide / 2
        on_a_side = Float.abs(place.x) == side and Float.abs(place.y) <= screen.high / 2
        on_top_or_bottom or on_a_side
    end)
end

test "the same seed gives the same wave"
    assert drawn_from(3, 7) == drawn_from(3, 7)
end

test "two seeds give different places"
    assert drawn_from(3, 1).places != drawn_from(3, 2).places
end

test "every newcomer of a wave has a place, and none is left over"
    wave = drawn_from(4, 1)
    arrived = Iter.count(Iter.filter(kinds(wave), fn kind -> kind is Some(_)))

    assert arrived == wave.length / wave.gap
    assert Iter.count(wave.places) == arrived
end

test "the seed changes where newcomers come in, and not when or which kind"
    assert kinds(drawn_from(4, 1)) == kinds(drawn_from(4, 2))
end

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```

Press **Play** and play three waves. Each shop offers its own three
cards. In the output, all 105 tests pass.

### A new seed each game

Every game still starts from seed 1, so every game is the same as the
one before it, wave for wave and shop for shop. The game needs a seed
that is new each time it starts.

`Seed.from_os()` asks the computer for one. It is the one function in
`std::random` that does not give the same answer every time, so the game
calls it once, in `main`, and no test calls it. It hands back a `Result`,
since a computer may have no way to give a seed. Then the game says so
and plays from seed 1, as it plays with the built-in numbers when
`tusk.txt` is wrong.

In `main.nomi`, add this to `main`, below the lines that make
`settings`:

```nomi
    seed =
        case Seed.from_os()
            Ok(seed) ->
                seed

            Err(_) ->
                io.print("No seed from this computer. Every game is the same.")
                Seed.from_int(1)
        end
```

The `case` reads the `Result` as `Settings.load`'s is read above it:
`Ok` with the seed, or `Err` with the reason there is none, which the
game does not need, so `_` drops it.

`fresh` takes the seed now, instead of making seed 1. Change the line
that starts the game in `main`, the first line of `fresh`, and the line
in `fresh` for the seed:

```nomi
        (fresh(settings, [], seed), 0),
```

```nomi
//! assert fresh(Settings.built_in(), [], Seed.from_int(1)).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>, seed: Seed) -> Game
```

```nomi
        seed:,
```

A game after game over goes on from the seed the last game ended with,
so it is new too. Add `next_game` below `started`, and change the
first `.Over` arm of `step` to use it:

```nomi
// The next game, waiting at the start screen after game over. It keeps the
// runs so far, and draws on from the seed the last game ended with.
fn next_game(game: Game) -> Game
    fresh(game.settings, game.runs, game.seed)
end
```

```nomi
        .Over(_) when Controls.play?(controls)  -> next_game(game)
```

The tests make games with `fresh`, which needs a third input. They give
it seed 1, so they draw the same on every run. There are ten calls, one
in `shopping` and nine in tests. In each, change
`fresh(Settings.built_in(), [])` to:

```nomi
fresh(Settings.built_in(), [], Seed.from_int(1))
```

Add a test to `main.nomi`, below the test of the Next wave button:

```nomi
test "a new game comes in at new places, from where the last game's seed ended"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), [], Seed.from_int(5)), enter)
    second = step(step({..first, phase: .Over(0)}, enter), enter)

    assert second.wave.number == 1
    assert second.wave.places != first.wave.places
end
```

`first` is wave 1 of a game. `second` is the game over after it, then
Enter twice: once back to the start screen, and once into wave 1 of the
next game. Its places are new, so the next game went on from the seed
the last one left.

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
    std::random.{Generator, Seed}
    std::sound.Playing
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
    shop.Shop
    sounds
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
    Playing Fight
    Shopping Shop
    Over Int
end

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened. `seed` is where the
// next draw starts: each draw hands back a new one, and the game keeps it.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
    seed:     Seed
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

    seed =
        case Seed.from_os()
            Ok(seed) ->
                seed

            Err(_) ->
                io.print("No seed from this computer. Every game is the same.")
                Seed.from_int(1)
        end

    canvas.run(
        (fresh(settings, [], seed), 0),
        fn (game, tick), input -> (step(game, input), tick + 1),
        fn (game, _) -> scene(game),
        sound: fn (game, tick) -> heard(game, tick),
    )
end

// Nothing sounds at the start screen. The theme plays in a fight, under
// the fight's own sounds, and in the shop. It stops when the game is over,
// and the knell plays.
fn heard(game: Game, tick: Int) -> List<Playing>
    case game.phase
        .Start(_)       -> []
        .Playing(fight) -> [sounds.music(tick), ..sounds.heard(fight, tick)]
        .Shopping(_)    -> [sounds.music(tick)]
        .Over(waited)   -> sounds.ending(waited, tick)
    end
end

//! assert fresh(Settings.built_in(), [], Seed.from_int(1)).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>, seed: Seed) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
        dollars: 0.00,
        earned:  0.00,
        wave:    first,
        phase:   .Start(0),
        runs:,
        seed:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when Controls.play?(controls) -> started(game)
        .Start(waited)                          -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
        .Playing(fight)                         -> fought(game, fight, controls)
        .Shopping(shop)                         -> shopped(game, shop, controls)
        .Over(_) when Controls.play?(controls)  -> next_game(game)
        .Over(waited)                           -> {..game, phase: .Over(waited + 1)}
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    wave_begun(game, game.wave.number)
end

// The next game, waiting at the start screen after game over. It keeps the
// runs so far, and draws on from the seed the last game ended with.
fn next_game(game: Game) -> Game
    fresh(game.settings, game.runs, game.seed)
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
        {..after, phase: .Over(0), runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half. The shop's
// cards are drawn from the game's seed.
fn shop_opened(game: Game, fight: Fight) -> Game
    (shop, seed) = Generator.step(Shop.open(game.wave.number), game.seed)

    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(shop),
        seed:,
    }
end

// A tap on a card buys it, as its key does. A tap on the Next wave button
// starts the next wave, as Enter does.
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    tapped_card = Option.flat_map(controls.tapped, Shop.slot_at)
    tapped_button = Option.map(controls.tapped, Shop.on_button?) == Some(True)

    if controls.confirm or tapped_button then
        next_wave(game)
    else
        case Option.otherwise(controls.buy, tapped_card)
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    wave_begun(game, game.wave.number + 1)
end

// Wave `number` begins. Where its enemies come in is drawn from the game's
// seed, and the game keeps the seed the draw hands back.
fn wave_begun(game: Game, number: Int) -> Game
    (wave, seed) = Generator.step(Wave.drawn(number), game.seed)

    {..game, wave:, phase: .Playing(Fight.new(wave)), seed:}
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
        .Over(_)        -> draw_over(game)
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

        picture.text("Press Enter or tap to play", size: 18)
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
    game = step(fresh(Settings.built_in(), [], Seed.from_int(1)), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "wave 1 drawn again, from the seed the game kept, comes in at new places"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), [], Seed.from_int(1)), enter)
    again = started(first)

    assert again.wave.number == 1
    assert again.wave.places != first.wave.places
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), [], Seed.from_int(1)), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), [], Seed.from_int(1)), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), [], Seed.from_int(1)),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over(0),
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
    over = {..fresh(Settings.built_in(), [], Seed.from_int(1)), phase: .Over(0)}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping(), {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping().dollars
    assert step(bought, held).dollars == bought.dollars
end

// A tap at `x`, `y`: the pointer pressed there on this tick.
fn press_at(x: Float, y: Float) -> Input
    {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: x, pointer_y: y}
end

// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {
        ..fresh(Settings.built_in(), [], Seed.from_int(1)),
        dollars: 99.00,
        phase:   .Shopping(Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])),
    }
end

test "a tap anywhere starts the game, and at game over goes back to the start screen"
    start = fresh(Settings.built_in(), [], Seed.from_int(1))
    over = {..start, phase: .Over(0)}

    assert step(start, press_at(110, 8)).phase is .Playing(_)
    assert step(over, press_at(-50, 90)).phase is .Start(_)
end

test "a tap on a card buys that card, as its key does"
    assert step(shopping(), press_at(-110, 8)).dollars == 91.50
    assert step(shopping(), press_at(0, 8)).dollars == 87.00
    assert step(shopping(), press_at(110, 8)).dollars == 93.00
    assert step(shopping(), {..canvas.idle, keys_pressed: [.Digit3]}).dollars == 93.00
end

test "a tap between the cards buys nothing and stays in the shop"
    game = step(shopping(), press_at(55, 8))

    assert game.dollars == 99.00
    assert game.phase is .Shopping(_)
end

test "a tap on the Next wave button starts the next wave"
    game = step(shopping(), press_at(120, -78))

    assert game.phase is .Playing(_)
    assert game.wave.number == 2
end

test "a new game comes in at new places, from where the last game's seed ended"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), [], Seed.from_int(5)), enter)
    second = step(step({..first, phase: .Over(0)}, enter), enter)

    assert second.wave.number == 1
    assert second.wave.places != first.wave.places
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), [], Seed.from_int(1)), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

// How big a card is.
once wide: Float = 100
once high: Float = 124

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

    picture.rectangle(wide, high)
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
//# The keys, the pointer and a controller. `Controls.read` is the only
//# function that names one.

import
    std::canvas.{self, Button, Controller, Input, Key, Stick}
    place.Place
end

// What the player is asking for this tick. `read` is the only function in
// the game that names a key, the pointer or a controller. `tapped` is where
// the pointer was pressed, on the tick it was pressed, and `toward` is where
// it is while it is held.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool
    tapped:  Option<Place>
    toward:  Option<Place>

    /// What the player asks for this tick, from keys, pointer and controller.
    fn read(input: Input) -> Controls
        pointer = Place{x: input.pointer_x, y: input.pointer_y}
        pad = first_controller(input)
        stick = leaning(pad)

        Controls{
            across:  stronger(axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]), stick.x),
            up:      stronger(axis(input, [.ArrowUp, .W], [.ArrowDown, .S]), stick.y),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]) or pad_pressed?(pad, [.South, .Start]),
            tapped:  if input.pointer_pressed then Some(pointer) else None,
            toward:  if input.pointer_down then Some(pointer) else None,
        }
    end

    /// Enter, South or Start, or a tap anywhere. It starts a game, and at game
    /// over it goes back to the start screen.
    fn play?(controls: Controls) -> Bool
        controls.confirm or controls.tapped is Some(_)
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

// The first controller connected, or one at rest when there is none.
fn first_controller(input: Input) -> Controller
    Iter.first(input.controllers) |> Option.with_default(Controller.idle)
end

// Where a controller asks to swim: its left stick, or its D-pad, whichever
// leans farther. A controller at rest leans nowhere.
fn leaning(pad: Controller) -> Stick
    Stick{
        x: stronger(pad.left.x, dpad(pad, .DpadRight, .DpadLeft)),
        y: stronger(pad.left.y, dpad(pad, .DpadUp, .DpadDown)),
    }
end

// 1 while the D-pad's `forward` arrow is held, -1 for `back`, 0 for both or
// neither, as `axis` does for keys.
fn dpad(pad: Controller, forward: Button, back: Button) -> Float
    ahead = if Set.contains?(pad.buttons, forward) then 1.0 else 0.0
    behind = if Set.contains?(pad.buttons, back) then 1.0 else 0.0

    ahead - behind
end

// Of two ways to go, the one farther from 0.
fn stronger(one: Float, other: Float) -> Float
    if Float.abs(other) > Float.abs(one) then other else one
end

// The card a number key or a face button asks to buy: 1 or West the first,
// 2 or North the second, and 3 or East the third.
//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//! assert slot(pressing(.West)) == Some(0)
//! assert slot(pressing(.North)) == Some(1)
//! assert slot(pressing(.East)) == Some(2)
//! assert slot(pressing(.South)) == None
//
fn slot(input: Input) -> Option<Int>
    pad = first_controller(input)

    if pressed?(input, [.Digit1]) or pad_pressed?(pad, [.West]) then
        Some(0)
    else if pressed?(input, [.Digit2]) or pad_pressed?(pad, [.North]) then
        Some(1)
    else if pressed?(input, [.Digit3]) or pad_pressed?(pad, [.East]) then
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

// True on the tick a button of `buttons` goes down, as `pressed?` is for
// keys.
fn pad_pressed?(pad: Controller, buttons: List<Button>) -> Bool
    Iter.any_match?(buttons, fn button -> Set.contains?(pad.buttons_pressed, button))
end

// The first controller with `button` pressed on this tick, for the tests.
fn pressing(button: Button) -> Input
    pad = {..Controller.idle, buttons: [button], buttons_pressed: [button]}

    {..canvas.idle, controllers: [pad]}
end

test "a press is a tap where the pointer is, on its first tick only"
    press = {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: 110, pointer_y: 8}

    assert Controls.read(press).tapped == Some(Place{x: 110, y: 8})
    assert Controls.read({..press, pointer_pressed: False}).tapped == None
end

test "a held pointer is a place to swim toward, and one let go is none"
    held = {..canvas.idle, pointer_down: True, pointer_x: -40, pointer_y: 25}

    assert Controls.read(held).toward == Some(Place{x: -40, y: 25})
    assert Controls.read(canvas.idle).toward == None
end

test "with no controller, the keys steer as before"
    right = {..canvas.idle, keys: [.ArrowRight]}

    assert Controls.read(right).across == 1
    assert Controls.read(right).up == 0
    assert Controls.read(canvas.idle).across == 0
end

test "the left stick steers, as far as it leans"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: -0.25}}
    tilted = Controls.read({..canvas.idle, controllers: [pad]})

    assert tilted.across == 0.5
    assert tilted.up == -0.25
end

test "of a key and the stick, the one farther from 0 wins"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: 0.5}}
    both = Controls.read({..canvas.idle, keys: [.ArrowLeft], controllers: [pad]})

    assert both.across == -1
    assert both.up == 0.5
end

test "the D-pad steers as the arrow keys do"
    pad = {..Controller.idle, buttons: [.DpadLeft, .DpadUp]}
    held = Controls.read({..canvas.idle, controllers: [pad]})

    assert held.across == -1
    assert held.up == 1
end

test "South or Start confirms, on its first tick only"
    held = {..Controller.idle, buttons: [.South]}

    assert Controls.read(pressing(.South)).confirm
    assert Controls.read(pressing(.Start)).confirm
    assert not Controls.read({..canvas.idle, controllers: [held]}).confirm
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
        screen.words("Press Enter or tap to continue", .Small, .White, 0, -78),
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

        // The narwhal gets to the drift it wants a little at a time, so it
        // glides to a stop when the keys or the pointer are let go.
        drift = Drift.eased(narwhal.drift, Narwhal.wanted(narwhal, controls), 15%)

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

    // The keys say how fast to go. With no key held, a held pointer pulls
    // the narwhal toward it at its speed, until it is closer than 4.
    fn wanted(narwhal: Narwhal, controls: Controls) -> Drift
        keys = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}

        case controls.toward
            Some(to) when keys == Drift.still() and Place.distance(narwhal.place, to) >= 4 ->
                next = Place.toward(narwhal.place, to, narwhal.speed)
                Drift{across: next.x - narwhal.place.x, up: next.y - narwhal.place.y}

            _ ->
                keys
        end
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

// No key held and no pointer: the tests below change the fields they need.
once nothing_held: Controls = Controls{
    across:  0,
    up:      0,
    buy:     None,
    confirm: False,
    tapped:  None,
    toward:  None,
}

test "the narwhal glides: it speeds up over several ticks"
    right = {..nothing_held, across: 1}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..nothing_held, across: 1}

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

test "a held pointer pulls the narwhal toward it"
    held = {..nothing_held, toward: Some(Place{x: 100, y: 0})}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), held)
    two = Narwhal.steered(one, held)

    assert one.place.x > 0 and one.place.y == 0
    assert two.place.x > one.place.x
end

test "the narwhal comes to rest at the pointer"
    held = {..nothing_held, toward: Some(Place{x: 60, y: -30})}

    there = Iter.reduce(0..300, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, held)
    end)

    assert Place.distance(there.place, Place{x: 60, y: -30}) < 4
    assert Narwhal.steered(there, held).place == there.place
end

test "a held key beats the pointer"
    both = {..nothing_held, across: 1, toward: Some(Place{x: -100, y: 0})}

    assert Narwhal.steered(Narwhal.new(Settings.built_in()), both).place.x > 0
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

/// Whether `place` is on the rectangle `width` across and `height` high
/// whose middle is `center`. A place on its edge is on it.
fn inside?(place: Place, center: Place, width: Float, height: Float) -> Bool
    Float.abs(place.x - center.x) <= width / 2 and Float.abs(place.y - center.y) <= height / 2
end

test "a place is inside a rectangle, on its edge too, and not outside it"
    middle = Place{x: 10, y: 20}

    assert inside?(Place{x: 12, y: 17}, middle, 40, 20)
    assert inside?(Place{x: 30, y: 20}, middle, 40, 20)
    assert not inside?(Place{x: 10, y: 31}, middle, 40, 20)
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
    std::random.{Generator, Seed}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    place.{Place, inside?}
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

    /// The shop after wave `number`: three of the six items, in an order
    /// drawn from the seed.
    fn open(number: Int) -> Generator<Shop>
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]

        Generator.shuffle(shelf)
        |> Generator.map(fn order -> Shop.stocked(number, [..Iter.take(order, 3)]))
    end

    /// A shop that offers `items` after wave `number`, the first at 25% off.
    fn stocked(number: Int, items: List<Item>) -> Shop
        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            items
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(sample, 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(sample, 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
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

    /// The slot of the card at `place`, or `None` for a place on no card.
    //! assert Shop.slot_at(Place{x: -110, y: 8}) == Some(0)
    //! assert Shop.slot_at(Place{x: 0, y: 60}) == Some(1)
    //! assert Shop.slot_at(Place{x: 150, y: -40}) == Some(2)
    //! assert Shop.slot_at(Place{x: 55, y: 8}) == None
    //! assert Shop.slot_at(Place{x: 0, y: -70}) == None
    //
    fn slot_at(place: Place) -> Option<Int>
        Iter.find(0..3, fn slot -> inside?(place, spot(slot), cards.wide, cards.high))
    end

    /// Whether `place` is on the Next wave button.
    fn on_button?(place: Place) -> Bool
        inside?(place, button, button_wide, button_high)
    end

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
                |> Place.moved_to(spot(slot))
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
            next_button(),
            screen.words(
                "Tap a card or press 1, 2 or 3.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// The middle of the card in each slot: the three in a row, 110 apart.
fn spot(slot: Int) -> Place
    Place{x: Int.to_float(slot - 1) * 110, y: 8}
end

// The middle of the Next wave button.
once button: Place = Place{x: 120, y: -78}

// How big the button is.
once button_wide: Float = 80
once button_high: Float = 24

fn next_button() -> Picture
    [
        picture.rectangle(button_wide, button_high)
        |> picture.fill(.Rgb((40, 110, 80)))
        |> picture.outline(.Rgb((140, 230, 150)), 2),

        screen.words("Next wave", .Medium, .White, 0, 0),
    ]
    |> picture.group()
    |> Place.moved_to(button)
end

// Three cards for the tests below, as a shop after wave 1 might offer them.
once sample: Shop = Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])

test "the shop of wave 1 offers three things, the first at 25% off"
    prices = sample.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(sample, 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

// The items of the shop after wave 1, drawn from `Seed.from_int(n)`.
fn items_from(n: Int) -> List<Item>
    (shop, _) = Generator.step(Shop.open(1), Seed.from_int(n))
    [..Iter.map(shop.offers, .item)]
end

test "the shop offers three different items"
    assert Iter.all_match?(1..=20, fn n -> Iter.count(Iter.to_set(items_from(n))) == 3)
end

test "the same seed gives the same shop"
    assert items_from(4) == items_from(4)
end

test "two seeds can give different shops"
    assert items_from(1) != items_from(2)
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

// FILE: sounds.nomi
//# What the game sounds like. Each sound is made here, and `heard` says
//# which are sounding in a fight at a tick.

import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Playing, Sound}
    cues.{Cue, Mark}
    fight.Fight
    place.Place
    waves.Wave
end

fn shot() -> Sound
    sound.tone(Pitch"700hz", Duration"90ms")
    |> sound.slide(Pitch"300hz")
    |> sound.fading(Duration"90ms")
    |> sound.volume(12%)
end

fn pop() -> Sound
    sound.mix([
        sound.noise(Duration"120ms") |> sound.fading(Duration"120ms") |> sound.volume(25%),

        sound.tone(Pitch"220hz", Duration"140ms", .Triangle)
        |> sound.slide(Pitch"80hz")
        |> sound.fading(Duration"140ms")
        |> sound.volume(40%),
    ])
end

fn gain() -> Sound
    sound.sequence([
        sound.tone(Pitch"E6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
        sound.tone(Pitch"A6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
    ])
    |> sound.volume(15%)
end

fn ouch() -> Sound
    sound.tone(Pitch"200hz", Duration"250ms", .Saw)
    |> sound.slide(Pitch"90hz")
    |> sound.fading(Duration"250ms")
    |> sound.volume(30%)
end

fn fanfare() -> Sound
    sound.sequence([
        sound.tone(Pitch"C4", Duration"110ms", .Triangle) |> sound.volume(35%),
        sound.tone(Pitch"G4", Duration"110ms", .Triangle) |> sound.volume(35%),

        sound.tone(Pitch"C5", Duration"220ms", .Triangle)
        |> sound.fading(Duration"150ms")
        |> sound.volume(35%),
    ])
end

fn knell() -> Sound
    sound.sequence([
        sound.tone(Pitch"G4", Duration"150ms", .Triangle),
        sound.tone(Pitch"E4", Duration"150ms", .Triangle),
        sound.tone(Pitch"C4", Duration"150ms", .Triangle),
        sound.tone(Pitch"A3", Duration"550ms", .Triangle) |> sound.fading(Duration"450ms"),
    ])
    |> sound.volume(35%)
end

fn note(pitch: Pitch, lasting: Duration, wave: sound.Wave) -> Sound
    sound.tone(pitch, lasting, wave) |> sound.fading(lasting)
end

// Sixteen notes of 250 ms over eight of 500 ms: four seconds, 240 ticks.
//! assert sound.length(theme()) == Duration"4s"
//
fn theme() -> Sound
    melody =
        [
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"C5",
            Pitch"D5",
            Pitch"C5",
            Pitch"B4",
            Pitch"G4",
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"A5",
            Pitch"G5",
            Pitch"E5",
            Pitch"D5",
            Pitch"B4",
        ]
        |> Iter.map(fn pitch -> note(pitch, Duration"250ms", .Triangle))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(8%)

    bass =
        [Pitch"A2", Pitch"A2", Pitch"G2", Pitch"G2", Pitch"F2", Pitch"F2", Pitch"E2", Pitch"E2"]
        |> Iter.map(fn pitch -> note(pitch, Duration"500ms", .Sine))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(12%)

    sound.mix([melody, bass])
end

fn of(mark: Mark) -> Sound
    case mark
        .Pop(_)  -> pop()
        .Gain(_) -> gain()
        .Ouch    -> ouch()
    end
end

/// The sounds of the fight at `tick`.
/// The fanfare began `fight.age` ticks ago, and plays for the fight's first
/// 30 ticks. A cue began `age` ticks ago, and a shot when its life was 12.
fn heard(fight: Fight, tick: Int) -> List<Playing>
    start = if fight.age < 30 then [sound.at(fanfare(), tick - fight.age)] else []

    [
        ..start,
        ..Iter.map(fight.cues, fn cue -> sound.at(of(cue.mark), tick - cue.age)),
        ..Iter.map(fight.shots, fn flying -> sound.at(shot(), tick - (12 - flying.life)))
    ]
end

/// The theme starts again every 240 ticks.
//! assert music(239).began == 0
//! assert music(240).began == 240
//
fn music(tick: Int) -> Playing
    sound.at(theme(), tick - Int.remainder(tick, 240))
end

/// The knell began when the game ended, `waited` ticks ago, and lasts one
/// second, 60 ticks.
//! assert ending(10, 100) == [sound.at(knell(), 90)]
//! assert ending(60, 100) == []
//! assert sound.length(knell()) == Duration"1s"
//
fn ending(waited: Int, tick: Int) -> List<Playing>
    if waited < 60 then [sound.at(knell(), tick - waited)] else []
end

test "a fight's fanfare began when the fight did"
    fight = {..Fight.new(Wave.at(1)), age: 10}

    assert heard(fight, 100) == [sound.at(fanfare(), 90)]
end

test "after its first 30 ticks, a fight with nothing happening is silent"
    fight = {..Fight.new(Wave.at(1)), age: 30}

    assert heard(fight, 100) == []
end

test "a cue three ticks old began three ticks ago"
    bite = Cue{place: Place{x: 0, y: 0}, mark: .Ouch, age: 3}
    fight = {..Fight.new(Wave.at(1)), age: 30, cues: [bite]}

    assert heard(fight, 100) == [sound.at(ouch(), 97)]
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive, which kinds, and
//# where each one comes in.

import
    std::random.{Generator, Seed}
    enemies.{Enemy, Kind}
    place.Place
    screen
end

// `places` are where the wave's newcomers come in, in the order they
// arrive. `Wave.at` has none yet, and `Wave.drawn` draws them.
struct Wave
    number: Int
    length: PositiveInt
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>
    places: List<Place>

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
            places: [],
        }
    end

    /// Wave `number`, with a place drawn for each newcomer. A newcomer
    /// arrives every `gap` ticks, so `length / gap` of them arrive.
    fn drawn(number: Int) -> Generator<Wave>
        wave = Wave.at(number)

        Wave.entry()
        |> Generator.list(wave.length / wave.gap)
        |> Generator.map(fn places -> {..wave, places:})
    end

    // Where one newcomer comes in: a share of the way along an edge, then
    // one of the four edges, right outside the arena.
    fn entry() -> Generator<Place>
        Generator.float(0.0..1.0)
        |> Generator.flat_map(fn share ->
            across = (share - 0.5) * screen.wide
            up = (share - 0.5) * screen.high
            side = screen.wide / 2 + 15
            top = screen.high / 2 + 15

            Generator.uniform([
                Place{x: across, y: top},
                Place{x: side, y: up},
                Place{x: across, y: -top},
                Place{x: -side, y: up},
            ])
        end)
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

    /// The newcomer of this tick, if one arrives. The first comes in at the
    /// first place, the second at the second, and so on.
    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        n = age / wave.gap

        if Int.remainder(age, wave.gap) == 0 then
            Iter.get(wave.places, n - 1) |> Option.map(fn place -> Wave.newcomer(wave, n, place))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int, place: Place) -> Enemy
        kind =
            case wave.sharks
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        Enemy.new(place, kind)
    end
end

// Wave `number`, drawn from `Seed.from_int(n)`.
fn drawn_from(number: Int, n: Int) -> Wave
    (wave, _) = Generator.step(Wave.drawn(number), Seed.from_int(n))
    wave
end

// The kind of newcomer that arrives on each tick of `wave`, or `None`.
fn kinds(wave: Wave) -> List<Option<Kind>>
    [..Iter.map(1..=wave.length, fn age -> Wave.arrival(wave, age) |> Option.map(.kind))]
end

test "an enemy arrives when the gap says so"
    wave = drawn_from(1, 1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)
    somewhere = Place{x: 0, y: 0}

    assert Wave.newcomer(wave, 6, somewhere).kind is .Shark
    assert Wave.newcomer(wave, 7, somewhere).kind is .Crab
end

test "newcomers come in at the top, right, bottom and left edges"
    places = drawn_from(20, 1).places

    assert Iter.any_match?(places, fn place -> place.y > screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x > screen.wide / 2)
    assert Iter.any_match?(places, fn place -> place.y < -screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x < -screen.wide / 2)
end

test "every arriving enemy starts on an edge, right outside the arena"
    side = screen.wide / 2 + 15
    top = screen.high / 2 + 15

    assert Iter.all_match?(drawn_from(20, 1).places, fn place ->
        on_top_or_bottom = Float.abs(place.y) == top and Float.abs(place.x) <= screen.wide / 2
        on_a_side = Float.abs(place.x) == side and Float.abs(place.y) <= screen.high / 2
        on_top_or_bottom or on_a_side
    end)
end

test "the same seed gives the same wave"
    assert drawn_from(3, 7) == drawn_from(3, 7)
end

test "two seeds give different places"
    assert drawn_from(3, 1).places != drawn_from(3, 2).places
end

test "every newcomer of a wave has a place, and none is left over"
    wave = drawn_from(4, 1)
    arrived = Iter.count(Iter.filter(kinds(wave), fn kind -> kind is Some(_)))

    assert arrived == wave.length / wave.gap
    assert Iter.count(wave.places) == arrived
end

test "the seed changes where newcomers come in, and not when or which kind"
    assert kinds(drawn_from(4, 1)) == kinds(drawn_from(4, 2))
end

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```

### Play two games

The game is finished, and this step has no code. In the output, all 106
tests pass. Of the 97 the game had at the start of the chapter, 16
changed: four in `waves.nomi`, three in `shop.nomi`, and nine in
`main.nomi` whose games now need a seed or the sample's cards. The two
about the edges were replaced, since newcomers no longer take turns. The
other fourteen test the rule they tested before, with the seed or the
cards they need.

Press **Play** and play two games. Note where the first crabs of wave 1
come in, and the shop's three cards after it. In the second game, both
are different. Press **Play** again, and the third game is new too.

Make these changes, and press **Play** after each.

1. In `main`, change `Seed.from_os()` to `Ok(Seed.from_int(3))`, the
   `Result` that `from_os` hands back when it works, with seed 3 in it.
   Each press of **Play** starts the same game again, the one seed 3
   gives. This is how you would play one game over and over, to find a
   bug. Put back
   `Seed.from_os()`.
2. In `entry`, change `0.0..1.0` to `0.0..0.25`. Every newcomer comes
   in near one end of its edge, the left end of the top and bottom, and
   the bottom end of the sides. The tests still pass, since each place
   is still on an edge. Put back `0.0..1.0`.
3. In `Shop.open`, change `3` to `2`. The shop offers two cards, and the
   test of three different items fails. Put back 3.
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
    std::io
    std::picture.{self, Picture}
    std::random.{Generator, Seed}
    std::sound.Playing
    controls.Controls
    fight.Fight
    hud
    narwhal.Narwhal
    pose.Pose
    screen
    settings.{Problem, Settings}
    shop.Shop
    sounds
    waves.Wave
end

// Where the game is: at the start screen, in a wave's fight, in the shop
// between waves, or over.
// `Start` counts up the ticks it has waited.
enum Phase
    Start Int
    Playing Fight
    Shopping Shop
    Over Int
end

// `earned` is every sand dollar gathered in this run, spent or not. `runs`
// are the runs finished since the page was opened. `seed` is where the
// next draw starts: each draw hands back a new one, and the game keeps it.
struct Game
    settings: Settings
    narwhal:  Narwhal
    dollars:  Decimal
    earned:   Decimal
    wave:     Wave
    phase:    Phase
    runs:     List<hud.Run>
    seed:     Seed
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

    seed =
        case Seed.from_os()
            Ok(seed) ->
                seed

            Err(_) ->
                io.print("No seed from this computer. Every game is the same.")
                Seed.from_int(1)
        end

    canvas.run(
        (fresh(settings, [], seed), 0),
        fn (game, tick), input -> (step(game, input), tick + 1),
        fn (game, _) -> scene(game),
        sound: fn (game, tick) -> heard(game, tick),
    )
end

// Nothing sounds at the start screen. The theme plays in a fight, under
// the fight's own sounds, and in the shop. It stops when the game is over,
// and the knell plays.
fn heard(game: Game, tick: Int) -> List<Playing>
    case game.phase
        .Start(_)       -> []
        .Playing(fight) -> [sounds.music(tick), ..sounds.heard(fight, tick)]
        .Shopping(_)    -> [sounds.music(tick)]
        .Over(waited)   -> sounds.ending(waited, tick)
    end
end

//! assert fresh(Settings.built_in(), [], Seed.from_int(1)).phase is .Start(_)
//
fn fresh(settings: Settings, runs: List<hud.Run>, seed: Seed) -> Game
    first = Wave.at(1)

    Game{
        settings:,
        narwhal: Narwhal.new(settings),
        dollars: 0.00,
        earned:  0.00,
        wave:    first,
        phase:   .Start(0),
        runs:,
        seed:,
    }
end

// One tick of the game. Each phase has its own function below.
fn step(game: Game, input: Input) -> Game
    controls = Controls.read(input)

    case game.phase
        .Start(_) when Controls.play?(controls) -> started(game)
        .Start(waited)                          -> {..game, phase: .Start(waited + 1)}
        .Playing(fight) when Fight.done?(fight) -> shop_opened(game, fight)
        .Playing(fight)                         -> fought(game, fight, controls)
        .Shopping(shop)                         -> shopped(game, shop, controls)
        .Over(_) when Controls.play?(controls)  -> next_game(game)
        .Over(waited)                           -> {..game, phase: .Over(waited + 1)}
    end
end

// Wave 1 begins.
fn started(game: Game) -> Game
    wave_begun(game, game.wave.number)
end

// The next game, waiting at the start screen after game over. It keeps the
// runs so far, and draws on from the seed the last game ended with.
fn next_game(game: Game) -> Game
    fresh(game.settings, game.runs, game.seed)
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
        {..after, phase: .Over(0), runs: [..game.runs, hud.Run{wave: game.wave.number, earned:}]}
    else
        {..after, phase: .Playing(outcome.fight)}
    end
end

// The wave is over. Sand dollars left in the arena pay half. The shop's
// cards are drawn from the game's seed.
fn shop_opened(game: Game, fight: Fight) -> Game
    (shop, seed) = Generator.step(Shop.open(game.wave.number), game.seed)

    {
        ..game,
        dollars: game.dollars + Decimal.round(Fight.left_over(fight) * 50%, 2, .HalfEven),
        phase:   .Shopping(shop),
        seed:,
    }
end

// A tap on a card buys it, as its key does. A tap on the Next wave button
// starts the next wave, as Enter does.
fn shopped(game: Game, shop: Shop, controls: Controls) -> Game
    tapped_card = Option.flat_map(controls.tapped, Shop.slot_at)
    tapped_button = Option.map(controls.tapped, Shop.on_button?) == Some(True)

    if controls.confirm or tapped_button then
        next_wave(game)
    else
        case Option.otherwise(controls.buy, tapped_card)
            Some(slot) -> bought(game, shop, slot)
            None       -> game
        end
    end
end

fn next_wave(game: Game) -> Game
    wave_begun(game, game.wave.number + 1)
end

// Wave `number` begins. Where its enemies come in is drawn from the game's
// seed, and the game keeps the seed the draw hands back.
fn wave_begun(game: Game, number: Int) -> Game
    (wave, seed) = Generator.step(Wave.drawn(number), game.seed)

    {..game, wave:, phase: .Playing(Fight.new(wave)), seed:}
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
        .Over(_)        -> draw_over(game)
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

        picture.text("Press Enter or tap to play", size: 18)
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
    game = step(fresh(Settings.built_in(), [], Seed.from_int(1)), enter)

    assert game.phase is .Playing(_)
    assert game.wave.number == 1
    assert game.narwhal.health == Narwhal.new(Settings.built_in()).health
end

test "wave 1 drawn again, from the seed the game kept, comes in at new places"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), [], Seed.from_int(1)), enter)
    again = started(first)

    assert again.wave.number == 1
    assert again.wave.places != first.wave.places
end

test "without Enter the start screen stays"
    assert step(fresh(Settings.built_in(), [], Seed.from_int(1)), canvas.idle).phase is .Start(_)
end

test "an Enter held down from before does not start the game"
    held = {..canvas.idle, keys: [.Enter]}

    assert step(fresh(Settings.built_in(), [], Seed.from_int(1)), held).phase is .Start(_)
end

test "Enter at game over goes back to the start screen"
    over = {
        ..fresh(Settings.built_in(), [], Seed.from_int(1)),
        narwhal: Narwhal.bitten(Narwhal.new(Settings.built_in()), 5),
        wave:    Wave.at(3),
        phase:   .Over(0),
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
    over = {..fresh(Settings.built_in(), [], Seed.from_int(1)), phase: .Over(0)}
    back = step(over, {..held, keys_pressed: [.Enter]})

    assert step(back, held).phase is .Start(_)
end

test "holding a number key buys once"
    held = {..canvas.idle, keys: [.Digit1]}
    bought = step(shopping(), {..held, keys_pressed: [.Digit1]})

    assert bought.dollars < shopping().dollars
    assert step(bought, held).dollars == bought.dollars
end

// A tap at `x`, `y`: the pointer pressed there on this tick.
fn press_at(x: Float, y: Float) -> Input
    {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: x, pointer_y: y}
end

// The shop after wave 1, with sand dollars enough for every card.
fn shopping() -> Game
    {
        ..fresh(Settings.built_in(), [], Seed.from_int(1)),
        dollars: 99.00,
        phase:   .Shopping(Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])),
    }
end

test "a tap anywhere starts the game, and at game over goes back to the start screen"
    start = fresh(Settings.built_in(), [], Seed.from_int(1))
    over = {..start, phase: .Over(0)}

    assert step(start, press_at(110, 8)).phase is .Playing(_)
    assert step(over, press_at(-50, 90)).phase is .Start(_)
end

test "a tap on a card buys that card, as its key does"
    assert step(shopping(), press_at(-110, 8)).dollars == 91.50
    assert step(shopping(), press_at(0, 8)).dollars == 87.00
    assert step(shopping(), press_at(110, 8)).dollars == 93.00
    assert step(shopping(), {..canvas.idle, keys_pressed: [.Digit3]}).dollars == 93.00
end

test "a tap between the cards buys nothing and stays in the shop"
    game = step(shopping(), press_at(55, 8))

    assert game.dollars == 99.00
    assert game.phase is .Shopping(_)
end

test "a tap on the Next wave button starts the next wave"
    game = step(shopping(), press_at(120, -78))

    assert game.phase is .Playing(_)
    assert game.wave.number == 2
end

test "a new game comes in at new places, from where the last game's seed ended"
    enter = {..canvas.idle, keys_pressed: [.Enter]}
    first = step(fresh(Settings.built_in(), [], Seed.from_int(5)), enter)
    second = step(step({..first, phase: .Over(0)}, enter), enter)

    assert second.wave.number == 1
    assert second.wave.places != first.wave.places
end

test "the start screen counts the ticks it waits"
    waiting = step(step(fresh(Settings.built_in(), [], Seed.from_int(1)), canvas.idle), canvas.idle)

    assert waiting.phase == .Start(2)
end

// FILE: cards.nomi
//# The pieces one card in the shop is drawn from.

import
    std::picture.{self, Picture}
    screen
end

// How big a card is.
once wide: Float = 100
once high: Float = 124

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

    picture.rectangle(wide, high)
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
//# The keys, the pointer and a controller. `Controls.read` is the only
//# function that names one.

import
    std::canvas.{self, Button, Controller, Input, Key, Stick}
    place.Place
end

// What the player is asking for this tick. `read` is the only function in
// the game that names a key, the pointer or a controller. `tapped` is where
// the pointer was pressed, on the tick it was pressed, and `toward` is where
// it is while it is held.
struct Controls
    across:  Float
    up:      Float
    buy:     Option<Int>
    confirm: Bool
    tapped:  Option<Place>
    toward:  Option<Place>

    /// What the player asks for this tick, from keys, pointer and controller.
    fn read(input: Input) -> Controls
        pointer = Place{x: input.pointer_x, y: input.pointer_y}
        pad = first_controller(input)
        stick = leaning(pad)

        Controls{
            across:  stronger(axis(input, [.ArrowRight, .D], [.ArrowLeft, .A]), stick.x),
            up:      stronger(axis(input, [.ArrowUp, .W], [.ArrowDown, .S]), stick.y),
            buy:     slot(input),
            confirm: pressed?(input, [.Enter]) or pad_pressed?(pad, [.South, .Start]),
            tapped:  if input.pointer_pressed then Some(pointer) else None,
            toward:  if input.pointer_down then Some(pointer) else None,
        }
    end

    /// Enter, South or Start, or a tap anywhere. It starts a game, and at game
    /// over it goes back to the start screen.
    fn play?(controls: Controls) -> Bool
        controls.confirm or controls.tapped is Some(_)
    end
end

// 1 when a key of `forward` is held, -1 for one of `back`, 0 for both or
// neither.
fn axis(input: Input, forward: List<Key>, back: List<Key>) -> Float
    ahead = if down?(input, forward) then 1.0 else 0.0
    behind = if down?(input, back) then 1.0 else 0.0

    ahead - behind
end

// The first controller connected, or one at rest when there is none.
fn first_controller(input: Input) -> Controller
    Iter.first(input.controllers) |> Option.with_default(Controller.idle)
end

// Where a controller asks to swim: its left stick, or its D-pad, whichever
// leans farther. A controller at rest leans nowhere.
fn leaning(pad: Controller) -> Stick
    Stick{
        x: stronger(pad.left.x, dpad(pad, .DpadRight, .DpadLeft)),
        y: stronger(pad.left.y, dpad(pad, .DpadUp, .DpadDown)),
    }
end

// 1 while the D-pad's `forward` arrow is held, -1 for `back`, 0 for both or
// neither, as `axis` does for keys.
fn dpad(pad: Controller, forward: Button, back: Button) -> Float
    ahead = if Set.contains?(pad.buttons, forward) then 1.0 else 0.0
    behind = if Set.contains?(pad.buttons, back) then 1.0 else 0.0

    ahead - behind
end

// Of two ways to go, the one farther from 0.
fn stronger(one: Float, other: Float) -> Float
    if Float.abs(other) > Float.abs(one) then other else one
end

// The card a number key or a face button asks to buy: 1 or West the first,
// 2 or North the second, and 3 or East the third.
//! assert slot({..canvas.idle, keys_pressed: [.Digit1]}) == Some(0)
//! assert slot({..canvas.idle, keys_pressed: [.Digit2]}) == Some(1)
//! assert slot({..canvas.idle, keys_pressed: [.Digit3]}) == Some(2)
//! assert slot(pressing(.West)) == Some(0)
//! assert slot(pressing(.North)) == Some(1)
//! assert slot(pressing(.East)) == Some(2)
//! assert slot(pressing(.South)) == None
//
fn slot(input: Input) -> Option<Int>
    pad = first_controller(input)

    if pressed?(input, [.Digit1]) or pad_pressed?(pad, [.West]) then
        Some(0)
    else if pressed?(input, [.Digit2]) or pad_pressed?(pad, [.North]) then
        Some(1)
    else if pressed?(input, [.Digit3]) or pad_pressed?(pad, [.East]) then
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

// True on the tick a button of `buttons` goes down, as `pressed?` is for
// keys.
fn pad_pressed?(pad: Controller, buttons: List<Button>) -> Bool
    Iter.any_match?(buttons, fn button -> Set.contains?(pad.buttons_pressed, button))
end

// The first controller with `button` pressed on this tick, for the tests.
fn pressing(button: Button) -> Input
    pad = {..Controller.idle, buttons: [button], buttons_pressed: [button]}

    {..canvas.idle, controllers: [pad]}
end

test "a press is a tap where the pointer is, on its first tick only"
    press = {..canvas.idle, pointer_pressed: True, pointer_down: True, pointer_x: 110, pointer_y: 8}

    assert Controls.read(press).tapped == Some(Place{x: 110, y: 8})
    assert Controls.read({..press, pointer_pressed: False}).tapped == None
end

test "a held pointer is a place to swim toward, and one let go is none"
    held = {..canvas.idle, pointer_down: True, pointer_x: -40, pointer_y: 25}

    assert Controls.read(held).toward == Some(Place{x: -40, y: 25})
    assert Controls.read(canvas.idle).toward == None
end

test "with no controller, the keys steer as before"
    right = {..canvas.idle, keys: [.ArrowRight]}

    assert Controls.read(right).across == 1
    assert Controls.read(right).up == 0
    assert Controls.read(canvas.idle).across == 0
end

test "the left stick steers, as far as it leans"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: -0.25}}
    tilted = Controls.read({..canvas.idle, controllers: [pad]})

    assert tilted.across == 0.5
    assert tilted.up == -0.25
end

test "of a key and the stick, the one farther from 0 wins"
    pad = {..Controller.idle, left: Stick{x: 0.5, y: 0.5}}
    both = Controls.read({..canvas.idle, keys: [.ArrowLeft], controllers: [pad]})

    assert both.across == -1
    assert both.up == 0.5
end

test "the D-pad steers as the arrow keys do"
    pad = {..Controller.idle, buttons: [.DpadLeft, .DpadUp]}
    held = Controls.read({..canvas.idle, controllers: [pad]})

    assert held.across == -1
    assert held.up == 1
end

test "South or Start confirms, on its first tick only"
    held = {..Controller.idle, buttons: [.South]}

    assert Controls.read(pressing(.South)).confirm
    assert Controls.read(pressing(.Start)).confirm
    assert not Controls.read({..canvas.idle, controllers: [held]}).confirm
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
        screen.words("Press Enter or tap to continue", .Small, .White, 0, -78),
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

        // The narwhal gets to the drift it wants a little at a time, so it
        // glides to a stop when the keys or the pointer are let go.
        drift = Drift.eased(narwhal.drift, Narwhal.wanted(narwhal, controls), 15%)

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

    // The keys say how fast to go. With no key held, a held pointer pulls
    // the narwhal toward it at its speed, until it is closer than 4.
    fn wanted(narwhal: Narwhal, controls: Controls) -> Drift
        keys = Drift{across: controls.across * narwhal.speed, up: controls.up * narwhal.speed}

        case controls.toward
            Some(to) when keys == Drift.still() and Place.distance(narwhal.place, to) >= 4 ->
                next = Place.toward(narwhal.place, to, narwhal.speed)
                Drift{across: next.x - narwhal.place.x, up: next.y - narwhal.place.y}

            _ ->
                keys
        end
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

// No key held and no pointer: the tests below change the fields they need.
once nothing_held: Controls = Controls{
    across:  0,
    up:      0,
    buy:     None,
    confirm: False,
    tapped:  None,
    toward:  None,
}

test "the narwhal glides: it speeds up over several ticks"
    right = {..nothing_held, across: 1}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), right)
    two = Narwhal.steered(one, right)

    assert one.place.x > 0
    assert two.place.x - one.place.x > one.place.x
end

test "the narwhal stays in the arena"
    right = {..nothing_held, across: 1}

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

test "a held pointer pulls the narwhal toward it"
    held = {..nothing_held, toward: Some(Place{x: 100, y: 0})}
    one = Narwhal.steered(Narwhal.new(Settings.built_in()), held)
    two = Narwhal.steered(one, held)

    assert one.place.x > 0 and one.place.y == 0
    assert two.place.x > one.place.x
end

test "the narwhal comes to rest at the pointer"
    held = {..nothing_held, toward: Some(Place{x: 60, y: -30})}

    there = Iter.reduce(0..300, Narwhal.new(Settings.built_in()), fn narwhal, _ ->
        Narwhal.steered(narwhal, held)
    end)

    assert Place.distance(there.place, Place{x: 60, y: -30}) < 4
    assert Narwhal.steered(there, held).place == there.place
end

test "a held key beats the pointer"
    both = {..nothing_held, across: 1, toward: Some(Place{x: -100, y: 0})}

    assert Narwhal.steered(Narwhal.new(Settings.built_in()), both).place.x > 0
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

/// Whether `place` is on the rectangle `width` across and `height` high
/// whose middle is `center`. A place on its edge is on it.
fn inside?(place: Place, center: Place, width: Float, height: Float) -> Bool
    Float.abs(place.x - center.x) <= width / 2 and Float.abs(place.y - center.y) <= height / 2
end

test "a place is inside a rectangle, on its edge too, and not outside it"
    middle = Place{x: 10, y: 20}

    assert inside?(Place{x: 12, y: 17}, middle, 40, 20)
    assert inside?(Place{x: 30, y: 20}, middle, 40, 20)
    assert not inside?(Place{x: 10, y: 31}, middle, 40, 20)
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
    std::random.{Generator, Seed}
    cards
    items.{Effect, Item}
    narwhal.Narwhal
    place.{Place, inside?}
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

    /// The shop after wave `number`: three of the six items, in an order
    /// drawn from the seed.
    fn open(number: Int) -> Generator<Shop>
        shelf: List<Item> = [.Flippers, .Spyglass, .HotSauce, .Shell, .Net, .Pinwheel]

        Generator.shuffle(shelf)
        |> Generator.map(fn order -> Shop.stocked(number, [..Iter.take(order, 3)]))
    end

    /// A shop that offers `items` after wave `number`, the first at 25% off.
    fn stocked(number: Int, items: List<Item>) -> Shop
        waves_done = NonNegativeInt.option_from(number - 1) |> Option.with_default(0)
        markup = Decimal.pow(1.25, waves_done)

        offers =
            items
            |> Iter.with_index()
            |> Iter.map(fn (slot, item) ->
                Offer{item:, markup:, discount: if slot == 0 then Some(25%) else None, sold: False}
            end)
            |> Iter.to_list()

        Shop{offers:, notice: ""}
    end

    /// The purchase of the offer in `slot`, or why the shop refuses it.
    //! assert Shop.buy(sample, 1, Narwhal.new(Settings.built_in()), 10.00) is Err(.NotEnough(2.00))
    //! assert Shop.buy(sample, 3, Narwhal.new(Settings.built_in()), 99.00) is Err(.NoSuchOffer)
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

    /// The slot of the card at `place`, or `None` for a place on no card.
    //! assert Shop.slot_at(Place{x: -110, y: 8}) == Some(0)
    //! assert Shop.slot_at(Place{x: 0, y: 60}) == Some(1)
    //! assert Shop.slot_at(Place{x: 150, y: -40}) == Some(2)
    //! assert Shop.slot_at(Place{x: 55, y: 8}) == None
    //! assert Shop.slot_at(Place{x: 0, y: -70}) == None
    //
    fn slot_at(place: Place) -> Option<Int>
        Iter.find(0..3, fn slot -> inside?(place, spot(slot), cards.wide, cards.high))
    end

    /// Whether `place` is on the Next wave button.
    fn on_button?(place: Place) -> Bool
        inside?(place, button, button_wide, button_high)
    end

    fn draw(shop: Shop, dollars: Decimal, next_wave: Int) -> Picture
        cards =
            shop.offers
            |> Iter.with_index()
            |> Iter.map(fn (slot, offer) ->
                Offer.draw(offer, slot, dollars)
                |> Place.moved_to(spot(slot))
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
            next_button(),
            screen.words(
                "Tap a card or press 1, 2 or 3.  Enter starts wave ${next_wave}",
                .Medium,
                .White,
                0,
                -102,
            ),
        ]
        |> picture.group()
    end
end

// The middle of the card in each slot: the three in a row, 110 apart.
fn spot(slot: Int) -> Place
    Place{x: Int.to_float(slot - 1) * 110, y: 8}
end

// The middle of the Next wave button.
once button: Place = Place{x: 120, y: -78}

// How big the button is.
once button_wide: Float = 80
once button_high: Float = 24

fn next_button() -> Picture
    [
        picture.rectangle(button_wide, button_high)
        |> picture.fill(.Rgb((40, 110, 80)))
        |> picture.outline(.Rgb((140, 230, 150)), 2),

        screen.words("Next wave", .Medium, .White, 0, 0),
    ]
    |> picture.group()
    |> Place.moved_to(button)
end

// Three cards for the tests below, as a shop after wave 1 might offer them.
once sample: Shop = Shop.stocked(1, [.Spyglass, .HotSauce, .Shell])

test "the shop of wave 1 offers three things, the first at 25% off"
    prices = sample.offers |> Iter.map(Offer.price) |> Iter.to_list()

    assert prices == [7.50, 12.00, 6.00]
end

test "prices rise by a quarter each wave"
    offer = Offer{item: .Shell, markup: 1.25, discount: None, sold: False}

    assert Offer.price(offer) == 7.50
end

test "buying takes the price, marks the offer sold and changes the narwhal"
    narwhal = Narwhal.new(Settings.built_in())
    purchase = must Shop.buy(sample, 2, narwhal, 10.00)

    assert purchase.dollars == 4.00
    assert purchase.narwhal.health == narwhal.health + 2
    assert Shop.buy(purchase.shop, 2, purchase.narwhal, purchase.dollars) is Err(.AlreadySold)
end

// The items of the shop after wave 1, drawn from `Seed.from_int(n)`.
fn items_from(n: Int) -> List<Item>
    (shop, _) = Generator.step(Shop.open(1), Seed.from_int(n))
    [..Iter.map(shop.offers, .item)]
end

test "the shop offers three different items"
    assert Iter.all_match?(1..=20, fn n -> Iter.count(Iter.to_set(items_from(n))) == 3)
end

test "the same seed gives the same shop"
    assert items_from(4) == items_from(4)
end

test "two seeds can give different shops"
    assert items_from(1) != items_from(2)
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

// FILE: sounds.nomi
//# What the game sounds like. Each sound is made here, and `heard` says
//# which are sounding in a fight at a tick.

import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Playing, Sound}
    cues.{Cue, Mark}
    fight.Fight
    place.Place
    waves.Wave
end

fn shot() -> Sound
    sound.tone(Pitch"700hz", Duration"90ms")
    |> sound.slide(Pitch"300hz")
    |> sound.fading(Duration"90ms")
    |> sound.volume(12%)
end

fn pop() -> Sound
    sound.mix([
        sound.noise(Duration"120ms") |> sound.fading(Duration"120ms") |> sound.volume(25%),

        sound.tone(Pitch"220hz", Duration"140ms", .Triangle)
        |> sound.slide(Pitch"80hz")
        |> sound.fading(Duration"140ms")
        |> sound.volume(40%),
    ])
end

fn gain() -> Sound
    sound.sequence([
        sound.tone(Pitch"E6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
        sound.tone(Pitch"A6", Duration"60ms", .Square) |> sound.fading(Duration"60ms"),
    ])
    |> sound.volume(15%)
end

fn ouch() -> Sound
    sound.tone(Pitch"200hz", Duration"250ms", .Saw)
    |> sound.slide(Pitch"90hz")
    |> sound.fading(Duration"250ms")
    |> sound.volume(30%)
end

fn fanfare() -> Sound
    sound.sequence([
        sound.tone(Pitch"C4", Duration"110ms", .Triangle) |> sound.volume(35%),
        sound.tone(Pitch"G4", Duration"110ms", .Triangle) |> sound.volume(35%),

        sound.tone(Pitch"C5", Duration"220ms", .Triangle)
        |> sound.fading(Duration"150ms")
        |> sound.volume(35%),
    ])
end

fn knell() -> Sound
    sound.sequence([
        sound.tone(Pitch"G4", Duration"150ms", .Triangle),
        sound.tone(Pitch"E4", Duration"150ms", .Triangle),
        sound.tone(Pitch"C4", Duration"150ms", .Triangle),
        sound.tone(Pitch"A3", Duration"550ms", .Triangle) |> sound.fading(Duration"450ms"),
    ])
    |> sound.volume(35%)
end

fn note(pitch: Pitch, lasting: Duration, wave: sound.Wave) -> Sound
    sound.tone(pitch, lasting, wave) |> sound.fading(lasting)
end

// Sixteen notes of 250 ms over eight of 500 ms: four seconds, 240 ticks.
//! assert sound.length(theme()) == Duration"4s"
//
fn theme() -> Sound
    melody =
        [
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"C5",
            Pitch"D5",
            Pitch"C5",
            Pitch"B4",
            Pitch"G4",
            Pitch"A4",
            Pitch"C5",
            Pitch"E5",
            Pitch"A5",
            Pitch"G5",
            Pitch"E5",
            Pitch"D5",
            Pitch"B4",
        ]
        |> Iter.map(fn pitch -> note(pitch, Duration"250ms", .Triangle))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(8%)

    bass =
        [Pitch"A2", Pitch"A2", Pitch"G2", Pitch"G2", Pitch"F2", Pitch"F2", Pitch"E2", Pitch"E2"]
        |> Iter.map(fn pitch -> note(pitch, Duration"500ms", .Sine))
        |> Iter.to_list()
        |> sound.sequence()
        |> sound.volume(12%)

    sound.mix([melody, bass])
end

fn of(mark: Mark) -> Sound
    case mark
        .Pop(_)  -> pop()
        .Gain(_) -> gain()
        .Ouch    -> ouch()
    end
end

/// The sounds of the fight at `tick`.
/// The fanfare began `fight.age` ticks ago, and plays for the fight's first
/// 30 ticks. A cue began `age` ticks ago, and a shot when its life was 12.
fn heard(fight: Fight, tick: Int) -> List<Playing>
    start = if fight.age < 30 then [sound.at(fanfare(), tick - fight.age)] else []

    [
        ..start,
        ..Iter.map(fight.cues, fn cue -> sound.at(of(cue.mark), tick - cue.age)),
        ..Iter.map(fight.shots, fn flying -> sound.at(shot(), tick - (12 - flying.life)))
    ]
end

/// The theme starts again every 240 ticks.
//! assert music(239).began == 0
//! assert music(240).began == 240
//
fn music(tick: Int) -> Playing
    sound.at(theme(), tick - Int.remainder(tick, 240))
end

/// The knell began when the game ended, `waited` ticks ago, and lasts one
/// second, 60 ticks.
//! assert ending(10, 100) == [sound.at(knell(), 90)]
//! assert ending(60, 100) == []
//! assert sound.length(knell()) == Duration"1s"
//
fn ending(waited: Int, tick: Int) -> List<Playing>
    if waited < 60 then [sound.at(knell(), tick - waited)] else []
end

test "a fight's fanfare began when the fight did"
    fight = {..Fight.new(Wave.at(1)), age: 10}

    assert heard(fight, 100) == [sound.at(fanfare(), 90)]
end

test "after its first 30 ticks, a fight with nothing happening is silent"
    fight = {..Fight.new(Wave.at(1)), age: 30}

    assert heard(fight, 100) == []
end

test "a cue three ticks old began three ticks ago"
    bite = Cue{place: Place{x: 0, y: 0}, mark: .Ouch, age: 3}
    fight = {..Fight.new(Wave.at(1)), age: 30, cues: [bite]}

    assert heard(fight, 100) == [sound.at(ouch(), 97)]
end

// FILE: waves.nomi
//# A wave: how long it lasts, how often enemies arrive, which kinds, and
//# where each one comes in.

import
    std::random.{Generator, Seed}
    enemies.{Enemy, Kind}
    place.Place
    screen
end

// `places` are where the wave's newcomers come in, in the order they
// arrive. `Wave.at` has none yet, and `Wave.drawn` draws them.
struct Wave
    number: Int
    length: PositiveInt
    gap:    PositiveInt
    boost:  Float
    sharks: Option<PositiveInt>
    places: List<Place>

    /// Wave `number`, a little harder than the wave before it.
    fn at(number: Int) -> Wave
        Wave{
            number:,
            length: 900,
            gap:    Wave.gap_at(number),
            boost:  1 + Int.to_float(number - 1) / 10,
            sharks: Wave.sharks_at(number),
            places: [],
        }
    end

    /// Wave `number`, with a place drawn for each newcomer. A newcomer
    /// arrives every `gap` ticks, so `length / gap` of them arrive.
    fn drawn(number: Int) -> Generator<Wave>
        wave = Wave.at(number)

        Wave.entry()
        |> Generator.list(wave.length / wave.gap)
        |> Generator.map(fn places -> {..wave, places:})
    end

    // Where one newcomer comes in: a share of the way along an edge, then
    // one of the four edges, right outside the arena.
    fn entry() -> Generator<Place>
        Generator.float(0.0..1.0)
        |> Generator.flat_map(fn share ->
            across = (share - 0.5) * screen.wide
            up = (share - 0.5) * screen.high
            side = screen.wide / 2 + 15
            top = screen.high / 2 + 15

            Generator.uniform([
                Place{x: across, y: top},
                Place{x: side, y: up},
                Place{x: across, y: -top},
                Place{x: -side, y: up},
            ])
        end)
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

    /// The newcomer of this tick, if one arrives. The first comes in at the
    /// first place, the second at the second, and so on.
    fn arrival(wave: Wave, age: Int) -> Option<Enemy>
        n = age / wave.gap

        if Int.remainder(age, wave.gap) == 0 then
            Iter.get(wave.places, n - 1) |> Option.map(fn place -> Wave.newcomer(wave, n, place))
        else
            None
        end
    end

    fn newcomer(wave: Wave, n: Int, place: Place) -> Enemy
        kind =
            case wave.sharks
                Some(every) when Int.remainder(n, every) == 0 -> Kind.Shark
                _ -> Kind.Crab
            end

        Enemy.new(place, kind)
    end
end

// Wave `number`, drawn from `Seed.from_int(n)`.
fn drawn_from(number: Int, n: Int) -> Wave
    (wave, _) = Generator.step(Wave.drawn(number), Seed.from_int(n))
    wave
end

// The kind of newcomer that arrives on each tick of `wave`, or `None`.
fn kinds(wave: Wave) -> List<Option<Kind>>
    [..Iter.map(1..=wave.length, fn age -> Wave.arrival(wave, age) |> Option.map(.kind))]
end

test "an enemy arrives when the gap says so"
    wave = drawn_from(1, 1)

    assert Wave.arrival(wave, 60) is Some(_)
    assert Wave.arrival(wave, 61) is None
end

test "every sixth newcomer of wave 2 is a shark"
    wave = Wave.at(2)
    somewhere = Place{x: 0, y: 0}

    assert Wave.newcomer(wave, 6, somewhere).kind is .Shark
    assert Wave.newcomer(wave, 7, somewhere).kind is .Crab
end

test "newcomers come in at the top, right, bottom and left edges"
    places = drawn_from(20, 1).places

    assert Iter.any_match?(places, fn place -> place.y > screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x > screen.wide / 2)
    assert Iter.any_match?(places, fn place -> place.y < -screen.high / 2)
    assert Iter.any_match?(places, fn place -> place.x < -screen.wide / 2)
end

test "every arriving enemy starts on an edge, right outside the arena"
    side = screen.wide / 2 + 15
    top = screen.high / 2 + 15

    assert Iter.all_match?(drawn_from(20, 1).places, fn place ->
        on_top_or_bottom = Float.abs(place.y) == top and Float.abs(place.x) <= screen.wide / 2
        on_a_side = Float.abs(place.x) == side and Float.abs(place.y) <= screen.high / 2
        on_top_or_bottom or on_a_side
    end)
end

test "the same seed gives the same wave"
    assert drawn_from(3, 7) == drawn_from(3, 7)
end

test "two seeds give different places"
    assert drawn_from(3, 1).places != drawn_from(3, 2).places
end

test "every newcomer of a wave has a place, and none is left over"
    wave = drawn_from(4, 1)
    arrived = Iter.count(Iter.filter(kinds(wave), fn kind -> kind is Some(_)))

    assert arrived == wave.length / wave.gap
    assert Iter.count(wave.places) == arrived
end

test "the seed changes where newcomers come in, and not when or which kind"
    assert kinds(drawn_from(4, 1)) == kinds(drawn_from(4, 2))
end

// FILE: tusk.txt
hearts 5
speed 1.5
range 110
```

## Your turn

### Two clams

`two_clams` should open two clams and add their pearls. Each clam holds
from 1 to 6. It gives totals from 2 to 12, but a 2 comes up as often as
a 7, and with two real clams it would not: a 7 comes six ways, 1 and 6,
2 and 5 and so on, and a 2 only from 1 and 1. Fix `two_clams` until both
tests pass.

```nomi-run lesson
import std::random.{Generator, Seed}

// The pearls in two clams, each holding from 1 to 6.
fn two_clams() -> Generator<Int>
    Generator.int(2..=12)
end

// The pearls in two clams opened from `Seed.from_int(n)`.
fn opened(n: Int) -> Int
    (total, _) = Generator.step(two_clams(), Seed.from_int(n))
    total
end

// The totals of two clams opened from 600 seeds.
fn totals() -> List<Int>
    [..Iter.map(0..600, opened)]
end

// The checks below run when you press Check. You don't need to change them.
test "two clams hold 2 to 12"
    assert Iter.all_match?(totals(), fn total -> total >= 2 and total <= 12)
end

test "a 7 comes up more than three times as often as a 2"
    sevens = Iter.count(Iter.filter(totals(), fn total -> total == 7))
    twos = Iter.count(Iter.filter(totals(), fn total -> total == 2))

    assert sevens > 3 * twos
end
```

```nomi-hint
Generator.int(2..=12) makes every total as likely as the others. Draw each clam on its own, from 1 to 6, and add them.
```

```nomi-hint
Draw the first clam, then use Generator.flat_map to draw the second. Inside, Generator.map adds the first clam's pearls to the second's.
```

```nomi-solution
import std::random.{Generator, Seed}

// The pearls in two clams, each holding from 1 to 6.
fn two_clams() -> Generator<Int>
    Generator.int(1..=6)
    |> Generator.flat_map(fn first ->
        Generator.int(1..=6) |> Generator.map(fn second -> first + second)
    end)
end

// The pearls in two clams opened from `Seed.from_int(n)`.
fn opened(n: Int) -> Int
    (total, _) = Generator.step(two_clams(), Seed.from_int(n))
    total
end

// The totals of two clams opened from 600 seeds.
fn totals() -> List<Int>
    [..Iter.map(0..600, opened)]
end

// The checks below run when you press Check. You don't need to change them.
test "two clams hold 2 to 12"
    assert Iter.all_match?(totals(), fn total -> total >= 2 and total <= 12)
end

test "a 7 comes up more than three times as often as a 2"
    sevens = Iter.count(Iter.filter(totals(), fn total -> total == 7))
    twos = Iter.count(Iter.filter(totals(), fn total -> total == 2))

    assert sevens > 3 * twos
end
```

## What you learned

- A program makes numbers that look random from a seed. The same seed
  always gives the same numbers.
- A `Generator` describes a draw, and `Generator.step` makes it: the
  value, and the next seed to draw from.
- `Generator.map`, `Generator.flat_map` and `Generator.list` build one
  generator from smaller ones, so a whole wave is drawn in one step.
- `Generator.uniform` draws one value of a list, and `Generator.shuffle`
  draws a new order of a list.
- A test of a draw picks its seed with `Seed.from_int`, and checks a rule
  that holds for every seed, or compares the draws of two seeds.
- A game asks the computer for one seed with `Seed.from_os` when it
  starts, and passes the seed along from there.

## What you learned in Part 5

- Cues and easing make every event show, and change no rule
  ([chapter 36](/book/making-it-feel-alive/)).
- A sound is a value, and each tick the game lists what is sounding
  ([chapter 37](/book/what-it-sounds-like/)).
- The pointer is input too, and a tap is a place tested against a
  rectangle ([chapter 38](/book/a-pointer-and-a-finger/)).
- A controller is one more source of input, read in one place
  ([chapter 39](/book/a-controller/)).
- A draw is worked out from a seed, so a game can be different each time
  and its tests still exact (this chapter).

With them Tusk plays like a real game: every hit, pop and turn shows and
sounds, a tune plays under it all, it plays with keys, a mouse, one
finger or a controller, and no two games are the same.

## Where to go from here

This is the end of the book. You started with one circle and finished
with a game of eighteen Nomi files and a file of settings, which you
wrote, tested and fixed. The whole of it is on the next page,
[The finished game](/book/the-finished-game/), to play and to read, with
changes to try.

The Language Tour covers every idea in this book in full, and many the
book left out. Start with
[Pattern Matching, Option & Result](/pattern-matching/),
[Validated Types & Subtypes](/validated-types-and-subtypes/) and
[Testing](/testing/).
