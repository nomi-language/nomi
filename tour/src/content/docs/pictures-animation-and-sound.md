---
title: "Pictures, Animation & Sound"
description: "Draw pictures, animate them, read the keyboard and the pointer, and make sounds with std::picture, std::canvas and std::sound, all as values a test can check."
---

Three modules draw and play. [`std::picture`](/reference/picture/) builds
pictures, [`std::sound`](/reference/sound/) builds sounds, and
[`std::canvas`](/reference/canvas/) puts them on a screen and reads the
keyboard and the pointer. A picture and a sound are values made with
pipelines, and making one draws or plays nothing. A program hands the
runtime pure functions, and each tick the runtime asks them for the next
picture and for what is sounding. So a test checks every part of a game
with plain assertions.

Only a browser has a screen. On this site a block that draws shows its
picture above its output. On your machine, `nomi run game.nomi` serves a
program that draws as a page and opens it in your browser
([Building & Shipping](/building-and-shipping/#web-pages)).

## A picture is a value

A picture starts as a shape centered on 0, 0: a `circle`, `oval`,
`rectangle`, `line`, `polygon`, `curve` or `text`. Each change is a
function that takes a picture and returns a new one, so a picture reads as
a pipeline. `fill` and `outline` color it, `move` places it, and `turn`
turns it by an `Angle` from std::angle. `group` puts pictures together,
each drawn over the ones before it. `canvas.show` draws one:

```nomi-run
import
    std::angle.Angle
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    canvas.show(house())
end

fn house() -> Picture
    walls = picture.rectangle(120, 80) |> picture.fill(.White) |> picture.outline(.Black)
    roof = picture.polygon([(-75, 40), (75, 40), (0, 100)]) |> picture.fill(.Red)
    door = picture.rectangle(24, 44) |> picture.fill(.Brown) |> picture.move(-25, -18)

    window =
        picture.rectangle(22, 22)
        |> picture.fill(.Yellow)
        |> picture.outline(.Black, thickness: 3)
        |> picture.turn(Angle"45deg")
        |> picture.move(30, 5)

    picture.group([walls, roof, door, window])
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Rectangle{width: 120.0, height: 80.0, fill: Some(Paint{red: 255, green: 255, blue: 255}), outline: Some(Outline{color: Paint{red: 0, green: 0, blue: 0}, thickness: 2.0})}
Polygon{points: [(-75.0, 40.0), (75.0, 40.0), (0.0, 100.0)], fill: Some(Paint{red: 255, green: 0, blue: 0}), outline: None}
Save
Move{x: -25.0, y: -18.0}
Rectangle{width: 24.0, height: 44.0, fill: Some(Paint{red: 165, green: 42, blue: 42}), outline: None}
Restore
Save
Move{x: 30.0, y: 5.0}
Save
Turn{degrees: 45.0}
Rectangle{width: 22.0, height: 22.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: Some(Outline{color: Paint{red: 0, green: 0, blue: 0}, thickness: 3.0})}
Restore
Restore
-->

The stage is 400 by 300 units with 0, 0 at its center, and `y` grows
upward, as on a graph. A number written in a call is a `Float`, so
`move(-25, -18)` needs no `.0`. `Angle"45deg"` is checked when the program
compiles, and `Angle.degrees(x)` builds an angle from a value. A picture
turns around its own 0, 0, so the window turns in place and then moves to
its spot, and writing `turn` after `move` puts it in the same place.

`scale`, `stretch`, `flip` and `fade` are the other changes. A percent is a
`Float` where one is expected, so `scale(300%)` makes a picture three times
as big.

## Text

`picture.text` draws words, or an emoji, centered on 0, 0. Its named
parameters set how tall the letters are in units (`size`), the kind of font
(`face`: `.Sans`, `.Serif` or `.Monospace`), how heavy they are (`weight`)
and which edge of each line sits at 0 across (`anchor`). A line break in
the words starts a new line:

```nomi-run
import
    std::canvas
    std::picture
end

fn main()
    picture.group([
        picture.text("Starship", size: 64, face: .Serif, weight: .Bold) |> picture.move(0, 20),
        picture.text("press space\nto start", size: 18, anchor: .Left) |> picture.move(-180, -100),
        picture.text("Score: 120", face: .Monospace, anchor: .Right) |> picture.move(185, 125),
    ])
    |> canvas.show()
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 20.0}
Text{words: "Starship", size: 64.0, face: Serif, weight: Bold, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: -180.0, y: -100.0}
Text{words: "press space\nto start", size: 18.0, face: Sans, weight: Regular, italic?: False, anchor: Left, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
Save
Move{x: 185.0, y: 125.0}
Text{words: "Score: 120", size: 24.0, face: Monospace, weight: Regular, italic?: False, anchor: Right, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
-->

`.Right` keeps the score against the stage's right edge however many digits
it grows to, and `.Left` lines up the note's two lines on their left edges.
No font ships with Nomi. A picture names the kind of font and the host
draws it with its own, so letters differ a little between machines.

## Animation

`canvas.animate` takes a function from a count of ticks to a picture.
Ticks come 60 times a second, counting from 0, and each tick shows the
picture for that count:

```nomi-run
import
    std::angle.Angle
    std::canvas
    std::picture.{self, Picture}
end

fn main()
    canvas.animate(orbit)
end

fn orbit(tick: Int) -> Picture
    sun = picture.circle(30) |> picture.fill(.Yellow)
    earth = picture.circle(10) |> picture.fill(.Blue) |> picture.move(110, 0)

    picture.group([sun, picture.group([earth]) |> picture.turn(Angle.degrees(Int.to_float(tick)))])
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Circle{radius: 30.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Save
Turn{degrees: 0.0}
Save
Move{x: 110.0, y: 0.0}
Circle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 255}), outline: None}
Restore
Restore
later frame:
Stage{width: 400, height: 300}
Circle{radius: 30.0, fill: Some(Paint{red: 255, green: 255, blue: 0}), outline: None}
Save
Turn{degrees: 30.0}
Save
Move{x: 110.0, y: 0.0}
Circle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 255}), outline: None}
Restore
Restore
-->

The earth is moved 110 units to the right inside a group, and the group
turns. A group turns around its own 0, 0, so the earth circles the sun at a
degree a tick, once every six seconds. The tick is an `Int`, and a length
or an angle made from it needs `Int.to_float`. `orbit` is an ordinary
function, so a test can call `orbit(90)` and check what it draws.

## State and input

A game keeps state from one tick to the next.
`canvas.run(start, step, scene)` takes a starting state and two functions. At each tick it passes
the state and that tick's `Input` to `step`, and shows `scene` of the state
`step` returns. Click the picture below and hold the arrow keys, or press
the pointer and drag:

```nomi-run
import
    std::canvas.{self, Input, Key}
    std::picture.{self, Picture}
end

struct Ship
    x: Float
    y: Float
end

fn main()
    canvas.run(Ship{x: 0, y: 0}, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    if input.pointer_down then return Ship{x: input.pointer_x, y: input.pointer_y}

    held = fn key: Key -> if Set.contains?(input.keys, key) then 4.0 else 0.0
    x = ship.x + held(.ArrowRight) - held(.ArrowLeft)
    y = ship.y + held(.ArrowUp) - held(.ArrowDown)
    Ship{x:, y:}
end

fn scene(ship: Ship) -> Picture
    picture.text("🚀", size: 40) |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 0.0}
Text{words: "🚀", size: 40.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 0.0}
Text{words: "🚀", size: 40.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
reads input
-->

`input.keys` is a `Set<Key>` of the keys held down, and `input.keys_pressed` the keys that
went down since the tick before, so a press acts once. A key is named for its place on the
keyboard, so `.W` is the key above `.S` on every layout. `pointer_x` and `pointer_y` are
where the mouse or the finger is, in stage units. `pointer_down` says the button is held,
and `pointer_pressed` says it went down since the tick before.

`input.controllers` lists each game controller connected, in order of its `slot`. A browser
lists one only after a button on it is pressed. `left` and `right` are its sticks, each a
`Stick` whose `x` and `y` run from -1 to 1, with y up as in a picture. `buttons` and
`buttons_pressed` are sets of `Button`, named by where each sits, so `.South` is the bottom
face button on every controller. `left_trigger` and `right_trigger` say how far each trigger
is pressed, from 0 to 1. Tilt a controller's left stick to steer this rocket, and press South
to bring it back:

```nomi-run
import
    std::canvas.{self, Input}
    std::picture.{self, Picture}
end

struct Ship
    x: Float
    y: Float
end

fn main()
    canvas.run(Ship{x: 0, y: 0}, step, scene)
end

fn step(ship: Ship, input: Input) -> Ship
    case input.controllers
        [] ->
            ship

        [pad, ..] ->
            if Set.contains?(pad.buttons_pressed, .South) then return Ship{x: 0, y: 0}

            Ship{x: ship.x + 4 * pad.left.x, y: ship.y + 4 * pad.left.y}
    end
end

fn scene(ship: Ship) -> Picture
    picture.text("🚀", size: 40) |> picture.move(ship.x, ship.y)
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 0.0}
Text{words: "🚀", size: 40.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Move{x: 0.0, y: 0.0}
Text{words: "🚀", size: 40.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
reads input
-->

`step` and `scene` are pure: each computes its answer from its arguments
and changes nothing. Showing frames and reading input is `canvas.run`'s
job, and the display is the program's only effect. For a stage of another
shape, pass `stage: Stage{width: 640, height: 360}` before `scene`.

## A sound is a value

std::sound builds sounds the way std::picture builds pictures.
`sound.tone` is a note: a `Pitch` from std::pitch, a `Duration`, and a
wave. `Pitch"A4"` is the A above middle C, and `Pitch"440hz"` is the same
note by its frequency. The wave gives the tone its color: `.Sine`, the
default, is pure and soft, `.Triangle` a little brighter, `.Square` hollow
and buzzy, and `.Saw` harsh. `sound.noise` is a hiss.

Pipelines shape a sound. `fading` lets it die away over its last stretch,
`slide` glides each tone in it to another pitch, and `volume(20%)` makes it
quieter. `sequence` plays sounds one after another and `mix` plays them at
once. `sound.play` hands one sound to the page, which shows a player for it
where a picture would go:

```nomi-run
import
    std::duration.Duration
    std::pitch.Pitch
    std::sound.{self, Sound}
end

fn main()
    sound.play(fanfare())
end

fn note(pitch: Pitch, lasting: Duration) -> Sound
    sound.tone(pitch, lasting, .Triangle) |> sound.fading(lasting)
end

fn fanfare() -> Sound
    melody = sound.sequence([
        note(Pitch"C5", Duration"150ms"),
        note(Pitch"E5", Duration"150ms"),
        note(Pitch"G5", Duration"400ms"),
    ])

    bass =
        sound.tone(Pitch"C2", Duration"700ms", .Square)
        |> sound.slide(Pitch"C3")
        |> sound.volume(20%)

    hiss = sound.noise(Duration"300ms") |> sound.fading(Duration"300ms") |> sound.volume(10%)

    sound.mix([melody, bass, hiss])
end
```
<!-- expect
sound:
seconds: 0.7
Voice{start: 0.0, length: 0.15, source: "triangle", hertz: 523.2511306011972, slide_to: None, volume: 1.0, gains: [[(0.0, 1.0), (0.0, 1.0), (0.15, 0.0)]]}
Voice{start: 0.0, length: 0.7, source: "square", hertz: 65.40639132514966, slide_to: Some(130.8127826502993), volume: 0.2, gains: []}
Voice{start: 0.0, length: 0.3, source: "noise", hertz: 0.0, slide_to: None, volume: 0.1, gains: [[(0.0, 1.0), (0.0, 1.0), (0.3, 0.0)]]}
Voice{start: 0.15, length: 0.15, source: "triangle", hertz: 659.2551138257398, slide_to: None, volume: 1.0, gains: [[(0.15, 1.0), (0.15, 1.0), (0.3, 0.0)]]}
Voice{start: 0.3, length: 0.4, source: "triangle", hertz: 783.9908719634985, slide_to: None, volume: 1.0, gains: [[(0.3, 1.0), (0.3, 1.0), (0.7, 0.0)]]}
-->

The melody is three notes in a row, 700 milliseconds in all. Under it the
bass slides up an octave, and a quiet hiss sounds under the first notes. A
mix lasts as long as its longest sound, and a sequence as long as its
sounds added together.

## Sound in a program

A game makes many sounds, and each starts when something happens.
`canvas.run` takes one more function, named `sound:`, here
`heard`, which answers what is sounding in a state. It answers a list of
`Playing` values, each a sound and the tick it began at, made with
`sound.at`. Click the bell:

```nomi-run
import
    std::angle.Angle
    std::canvas.{self, Input}
    std::duration.Duration
    std::picture.{self, Picture}
    std::pitch.Pitch
    std::sound.{self, Playing}
end

struct Bell
    tick:   Int
    struck: Option<Int>
end

fn main()
    canvas.run(Bell{tick: 0, struck: None}, step, scene, sound: heard)
end

fn step(bell: Bell, input: Input) -> Bell
    tick = bell.tick + 1
    Bell{tick:, struck: if input.pointer_pressed then Some(tick) else bell.struck}
end

fn heard(bell: Bell) -> List<Playing>
    case bell.struck
        Some(tick) ->
            ring = sound.tone(Pitch"E5", Duration"600ms") |> sound.fading(Duration"600ms")
            [sound.at(ring, tick)]

        None ->
            []
    end
end

fn scene(bell: Bell) -> Picture
    ringing? = if Some(tick) = bell.struck then bell.tick - tick < 36 else False
    picture.text("🔔", size: 80) |> picture.turn(Angle.degrees(if ringing? then 15 else 0))
end
```
<!-- expect
first frame:
Stage{width: 400, height: 300}
Save
Turn{degrees: 0.0}
Text{words: "🔔", size: 80.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
later frame:
Stage{width: 400, height: 300}
Save
Turn{degrees: 0.0}
Text{words: "🔔", size: 80.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}
Restore
reads input
-->

Each tick the runtime compares the list with the one before. A sound
starts when it joins the list, plays on while the list keeps it with the
same tick, and stops when it leaves. So the state records when the bell
was struck, not an order to play. A second click replaces the tick, and the
ring starts over. `scene` reads the same tick to tilt the bell while it
rings, and `heard` is as pure as `step` and `scene`.
`canvas.animate` takes `sound:` too, a function of the count of ticks.

## Testing

A picture and a sound are values, so a test checks them with no screen.
`canvas.idle` is an `Input` with nothing held, and a test changes the parts
it needs. `picture.steps` flattens a picture into the steps that paint it,
which a list pattern can take apart. `sound.length` says how long a sound
lasts, and `sound.voices` lists the tones and noises that make it, each with
its start:

```nomi-run
import
    std::canvas.{self, Input}
    std::duration.Duration
    std::picture.{self, Picture, Step}
    std::pitch.Pitch
    std::sound
end

struct Ship
    x: Float
end

fn step(ship: Ship, input: Input) -> Ship
    if Set.contains?(input.keys, .ArrowRight) then {..ship, x: old + 4} else ship
end

fn scene(ship: Ship) -> Picture
    picture.text("🚀") |> picture.move(ship.x, 0)
end

test "the right arrow moves the ship, and the scene draws it there"
    moved = step(Ship{x: 0}, {..canvas.idle, keys: [.ArrowRight]})
    assert moved.x == 4
    assert step(moved, canvas.idle) == moved

    steps = picture.steps(scene(moved))
    assert [.Save, .Move{x: 4, y: 0}, Step.Text{words: "🚀", ..}, .Restore] = steps
end

test "a chime is two notes, one after the other"
    c = sound.tone(Pitch"C5", Duration"150ms")
    g = sound.tone(Pitch"G5", Duration"300ms")
    chime = sound.sequence([c, g])

    assert sound.length(chime) == Duration"450ms"
    assert [first, second] = sound.voices(chime)
    assert first.start == Duration"0s" and second.start == Duration"150ms"
end
```
<!-- expect
ok the right arrow moves the ship, and the scene draws it there
ok a chime is two notes, one after the other
test result: ok. 2 passed, 0 failed
-->

Two pictures are equal when they paint the same steps, and two sounds when
they last as long and make the same voices, so `==` compares them too. A
test never calls `show`, `run` or `play`, which need a screen. It calls the
functions a program hands them.

## Going further

- The reference pages for [`std::picture`](/reference/picture/),
  [`std::canvas`](/reference/canvas/) and [`std::sound`](/reference/sound/)
  list every shape, change, key and sound, and
  [`std::pitch`](/reference/pitch/) and [`std::angle`](/reference/angle/)
  cover notes and angles.
- [The finished game](/book/the-finished-game/) is a whole game built from
  these modules, with waves of enemies, a shop, sound and a tune, in files
  you can read and change.

[Background Work](/background-work/) is next. It keeps work running after
the call that started it.
