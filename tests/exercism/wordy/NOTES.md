# Wordy

Subject: Parsing & Validation

Parse and evaluate simple arithmetic word problems, left to right.

Adapted from Exercism problem-specifications (MIT), exercises/wordy.

## Choices

- The evaluator walks the word list with list patterns, including two-word operators (`["multiplied", "by", ..rest]`), instead of tokenizing first.
- Operators are a private `Operation` enum applied by `apply`, rather than lambdas passed around.
- Errors are an `Error` enum. A number where an operator belongs is a syntax error and any other word is an unknown operation, which is the distinction the canonical cases draw.
- Division by zero is `Error.DivisionByZero`, through `Int.to_non_zero` and `Int.divide`, instead of the trap `/` raises. The canonical data has no such case; the test file adds one, marked as not canonical.
- Division is its own `divide` function, so each arm of `apply` stays on one line. Written inside the `.DividedBy` arm, its guard made `nomi fmt` break all four arms onto two lines each.
- Guards use binding `else` (`[first, ..rest] = String.words(problem) else { ... }`) so the success path stays unindented. The style guide uses a binding `else`, not `Maybe.to_result` with `try`, when the value is bound for the lines that follow, as every guard here is.
- The 27 canonical cases are one `subtests` table.
- The trailing `?` comes off through `Maybe.flat_map(&String.strip_suffix(&1, "?"))`: one call that uses its parameter once, so it is a capture rather than `fn rest -> ...` (style §31).

## Friction

- [verbose] `nomi fmt` puts a binding `else` on one line only within 50 columns, and sets the broken form apart with blank lines, so each guard here takes four lines:

  ```nomi
  Some(total) = String.to_int(first) else {
      return Err(.SyntaxError)
  }

  ```

  The three guards in `answer` take 16 lines with their blank lines. rustfmt has the same 50-column default for `let ... else`, but adds no blank lines around it.
- [bug] A capture of an operator's function, such as `&Int.add(7, &1)`, type-checks as the callback of `Maybe.map` or `Result.map`, and then cannot run:

  ```nomi
  fn main() {
      dbg Maybe.map(Some(2), &Int.add(7, &1))
  }
  ```

  `nomi run` stops with "this call to `Maybe.map` is not supported yet, so `fn main` cannot run". The same capture passed to `Iter.map` runs, and so do `fn n -> Int.add(7, n)`, `&(7 + &1)` and `&Int.max(7, &1)`. I met it writing `.DividedBy` as `Int.to_non_zero(b) |> Maybe.map(&Int.divide(a, &1))`; the solution uses a binding `else` instead.
