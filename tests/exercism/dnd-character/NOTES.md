# D&D Character

Subject: Games & Simulation

Roll a Dungeons & Dragons character: six abilities, each the best three of four dice, and hitpoints from the constitution's modifier.

Adapted from Exercism problem-specifications (MIT), exercises/dnd-character.

## Choices

- Randomness is `std/random`'s: `ability` and `character` answer a `Generator`, a recipe that `Generator.step` runs against a `Seed`. Nothing here reads entropy, so the tests draw from fixed seeds and every run checks the same 200 characters.
- An ability is `Generator.int(1, 6)` drawn four times with `Generator.list`, then sorted, the lowest dropped with `Iter.drop(1)`, and the rest summed.
- A character is six abilities drawn with `Generator.list(6)` and taken apart with one list pattern, in the order the struct declares them. The other arm is `unreachable`, since `Generator.list(6)` always draws six.
- `Character` is a struct, so an ability is a field read and is calculated once by construction. The two canonical "each ability is only calculated once" cases (strength alone, and every ability) are one test: the same seed draws an equal character twice.
- The canonical modifier cases are one `subtests` table; the property cases ("within range", "is valid") check every draw from seeds 1 to 200.

## Friction

- [stdlib] There is no floored division. The modifier is half the distance from 10 rounded down, and `/` truncates toward zero (`-7 / 2` is `-3`, the modifier of 3 is `-4`), so `modifier` subtracts `Int.modulo(offset, 2)` before dividing. Python has `//`, Elixir `Integer.floor_div/2`, Gleam `int.floor_divide` and Rust `div_euclid`.
- [compiler] A struct literal without its name does not take its type from the function's result through a pipe stage. `fn f() -> Maybe<P> { Some(1) |> Maybe.map(fn x -> #{x}) }` is "return type mismatch: expected Maybe<P>, got Maybe<#{x: Int}>", while `Maybe.map(Some(1), fn x -> #{x})` checks. `character` writes `#Character{...}`.
