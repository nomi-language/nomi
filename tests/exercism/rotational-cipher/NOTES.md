# Rotational Cipher

Subject: Encoding & Ciphers

Shift every Latin letter of a text a number of places along the alphabet, keeping its case and everything else.

Adapted from Exercism problem-specifications (MIT), exercises/rotational-cipher.

## Choices

- The cipher is a `Map<Codepoint, Codepoint>` built once per call from the ranges `'a'..='z'` and `'A'..='Z'`: each range zipped with itself cycled and dropped by the key. A character that is not a key, such as a space or a digit, maps to itself through `Maybe.with_default`.
- The map avoids codepoint arithmetic, which would pick `'a'` or `'A'` by the letter's case, take its offset modulo 26 and turn the sum back with `Int.to_codepoint(...)!`. The map needs none of that, and a character outside both alphabets needs no test of its own.
- `Int.modulo(key, 26)` keeps the key in one turn of the alphabet, so a negative key would rotate backwards. The canonical keys are all from 0 to 26.
- The text is read with `String.to_codepoints`, since the alphabet ranges are codepoints, and written back with `String.from_codepoints`. That takes a `List`, as `to_codepoints` gives one, so the lazy map ends in `Iter.to_list()`.

## Friction

- [verbose] `Int.modulo(key, 26)` is never negative, but it is an Int, so it goes through `Int.max(..., 0)` to be `Iter.drop`'s count.
