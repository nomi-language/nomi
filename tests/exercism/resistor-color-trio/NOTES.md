# Resistor Color Trio

Subject: Encoding & Ciphers

Read a resistor's first three color bands as a resistance, written in the largest metric unit that keeps the value whole.

Adapted from Exercism problem-specifications (MIT), exercises/resistor-color-trio.

## Choices

- The answer is a `Resistance` struct of a value and a `Magnitude` enum (`Ohms`, `Kiloohms`, `Megaohms`, `Gigaohms`), matching the canonical `{value, unit}`, rather than the label text. The enum is not called `Unit`, which names Nomi's empty value (see Friction).
- `label` takes a `List<Color>` and answers `Maybe<Resistance>`, `None` for fewer than three bands, for the reason resistor-color-duo gives. The binding `else` keeps the success path unindented.
- `in_largest_unit` folds over the larger units with `Iter.reduce`, dividing by 1000 while the value stays whole and is not zero. It needs no arm for running out of units, which a recursive walk down a list of units would.
- The ten canonical cases are one `subtests` table whose rows hold the expected value and unit as two columns, rebuilt into a `Resistance` in the assertion.

## Friction

- [stdlib] There is no integer power, so `power_of_ten` is `Iter.reduce(1..=exponent, fn n = 1, _ -> n * 10)`. Rust has `i64::pow`, Elixir `Integer.pow/2`, Gleam `int.power` (over floats); Go has only `math.Pow` over floats.
- [bug] Declaring an enum named `Unit` reports a second error, an orphan `Debug` impl for `Unit`, at a nonsense line number, and its first error's advice suggests a distinct type, which does not fit an enum. Reproducer, as a whole file:

  ```nomi
  pub enum Unit {
      Ohms
  }
  ```

  `nomi check` prints ``type name 'Unit' is reserved by the language and cannot be redeclared as a enum; use a distinct type (`type MyUnit Unit`) for a domain-specific variant`` at 1:10, then ``orphan impl: `Debug` (declared in module "std") for `Unit` (declared in module "std") cannot be implemented in module "..."`` at `main.nomi:1073872896:1`. Renaming the enum is the fix.
