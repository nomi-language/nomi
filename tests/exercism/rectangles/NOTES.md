# Rectangles

Subject: Grids & Matrices

Count the rectangles in an ASCII diagram: `+` corners joined by `-` sides along the rows and `|` sides down the columns, where a `+` may also stand in a side.

Adapted from Exercism problem-specifications (MIT), exercises/rectangles.

## Choices

- The diagram is a `Vector` of rows, each a `Vector` of one-grapheme strings, and `symbol_at` reads a cell as a `Maybe`, so a line shorter than the others, as in "two rectangles without shared parts", reads as no symbol rather than a trap.
- `count` lists every `+` once, pairs every corner with every other, and counts the pairs that are the top left and bottom right of a rectangle. `rectangle?` asks that the second is below and right of the first, that the other two corners are `+`, and that the two rows and two columns between them are whole sides, each an `Iter.all?` over the corners or the sides.
- `across?` and `down?` walk one side and accept `-` or `+` along a row and `|` or `+` down a column, one `case` arm joined by `or` (`Some("-" or "+")`). A `+` in the middle of a side is where another line crosses it, which "rectangles must have four sides" and the large input rely on.
- The 14 canonical cases are one `subtests` table named by the description column, each diagram written one line per row so it reads as the picture.

## Friction

- [verbose] A chain of `and`s too long for one line has no good layout. A line may not start with `and` ("`and` cannot start a line"), and with each `and` at the end of its line `nomi fmt` joins the chain back and breaks inside the last call's argument list instead: `sides? = across?(grid, top, left, right) and ... and down?(` then `grid,`, `left,` one per line. `rectangle?` binds each part to a name and answers their conjunction on one line. Rust, Kotlin and Elixir formatters break a long boolean chain before each operator.
