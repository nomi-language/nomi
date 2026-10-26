# Affine Cipher

Subject: Encoding & Ciphers

Encode and decode text with the affine cipher, which maps letter number `i` to `(a * i + b) mod 26`.

Adapted from Exercism problem-specifications (MIT), exercises/affine-cipher.

## Choices

- The key is a `pub struct Key { a, b }`, and the one error, an `a` that shares a factor with 26, is `Error.NotCoprime`.
- The modular inverse is found by search, `Iter.find` over `0..26` for the `x` with `a * x mod 26 == 1`. The search fails exactly when `a` is not coprime with 26, so one function both checks the key and gives the inverse; the extended Euclidean algorithm is not worth it for 26 candidates.
- `encode` checks the key with `_ = try inverse(key.a)` before it starts, since it does not need the inverse.
- `translate` takes the step as a function, `fn i -> key.a * i + key.b` or `fn y -> a_inverse * (y - key.b)`, so encoding and decoding share it. `Int.modulo` brings a negative result back into `0..26`, where `%` would leave it negative.
- Letters go to numbers through a map, `Iter.zip(alphabet, 0..letter_count) |> Iter.to_map()`, and back with `Vector.at`, which cannot miss because the index is reduced mod 26.
- The tables are annotated `List<#(String, String, Key, String)>` so that their `#{a: 5, b: 7}` keys are `Key`s; see Friction.

## Friction

- [bug] `nomi fmt` lays out a `once` whose value is a pipe that breaks across lines with the stages at column 0, and pulls a subject written on its own line back up onto the `once` line. This input:

  ```text
  once stacked =
      [1, 2, 3]
      |> Iter.map(fn n -> n * 2)
      |> Iter.to_list()
  ```

  comes out as:

  ```text
  once stacked = [1, 2, 3]
  |> Iter.map(fn n -> n * 2)
  |> Iter.to_list()
  ```

  A local binding keeps the stacked form, indented under the name. `letter_numbers` here is a one-line `Iter.zip` that fits within 100 columns, which keeps clear of it.
- [feature] In a list with no annotation, a qualified enum variant in an earlier element gives its enum to the bare variants after it, but a named struct literal does not do the same for `#{...}`. `[#Key{a: 1}, #{a: 2}]` is rejected:

  ```
  error: list element type mismatch: expected Key, got #{a: Int}
  ```

  so a table of keys needs the annotation, or `#Key{...}` in every row.
- [feature] A function with a defaulted parameter cannot be passed where a function of fewer parameters is expected, so joining each group of five is `Iter.map(&String.join(&1))` rather than `Iter.map(String.join)`.
