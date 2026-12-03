# play

The library the book Learn Programming with Nomi uses (the book under
`/book/` at nomi-lang.org), for small animations and games. It is for
learning and small sketches.

Pictures are std::picture's values. `play.game` puts a new one on a stage
400 wide and 300 high every tick, through std::canvas's `run`. In a game,
the arrows and W, A, S and D hold the four directions, and each tick brings
a random number. To show one picture or an animation, a program needs no
package: `canvas.show` and `canvas.animate` do it.

```sh
nomi add github.com/nomi-language/nomi/lib/play
```

A release `nomi` adds it with that command; with a `nomi` built from source,
add it by its directory in a checkout of the repository:
`nomi add ../nomi/lib/play`.

```nomi
import
    std::picture.{self, Picture}
    play.{self, Input}
end

struct Ship
    x: Float
end

fn main()
    play.game(Ship{x: 0}, update, view)
end

fn update(ship: Ship, input: Input) -> Ship
    if input.right then {..ship, x: ship.x + 4} else ship
end

fn view(ship: Ship) -> Picture
    picture.text("🚀") |> picture.move(ship.x, -100)
end

test "holding the right arrow moves the ship right"
    assert update(Ship{x: 0}, {..play.idle, right: True}).x == 4
end
```

`update` and `view` are pure, so `nomi test` checks a game anywhere. Only a
browser has a screen to draw on, so `nomi run` serves a program that draws
on your machine and opens it in your browser, and `nomi build` builds one
only for `js/wasm` (`nomi build --web`).

To make a game on your own machine:

```console
$ nomi new ship
$ cd ship
$ nomi add github.com/nomi-language/nomi/lib/play
```

Put the game above in `main.nomi`, then:

```console
$ nomi run
this program draws, so it runs in your browser at http://localhost:8000/
```

The page reloads each time you save. Click the picture, then hold the
right arrow. Ctrl-C stops `nomi run`.
