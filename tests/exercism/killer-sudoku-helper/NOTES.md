# Killer Sudoku Helper

Subject: Numbers & Math

List every way a killer sudoku cage can be filled: the sets of different digits 1 to 9, of the cage's size, that add up to its sum, leaving out digits already used.

Adapted from Exercism problem-specifications (MIT), exercises/killer-sudoku-helper.

## Choices

- `combinations(sum, size, exclude:)` takes the excluded digits as a parameter that defaults to `[]`, since most canonical cases exclude none. It filters them out of `1..=9` once, and `choose` does the rest.
- `choose` is one recursive `case` on the remaining digits and the digits still to pick: with none to pick the sum must be used up; with no digits left there is no combination; a digit larger than what is left of the sum ends the search, since the digits only grow; otherwise the answer is the combinations that take the first digit, then those that skip it. Taking before skipping from increasing digits yields each combination increasing and the list in lexicographic order, the order the canonical data writes, with no sort.
- The nine one-digit cages are one `subtests` table named by the digit, as the canonical data names them; the four other cases are plain tests.

## Friction

None.
