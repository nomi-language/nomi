# Nucleotide Count

Subject: Strings & Text

Count how often each of the four nucleotides occurs in a DNA strand, rejecting any other letter.

Adapted from Exercism problem-specifications (MIT), exercises/nucleotide-count.

## Choices

- The nucleotides are an enum, `Nucleotide`, with `derive Variants` so the zero counts come from `Nucleotide.variants()` rather than a hand-written four-entry map.
- The result is `Result<Map<Nucleotide, Int>, String>`; the error is the canonical message as a `String`, since there is only one way to fail.
- Parsing and counting are separate steps: `Iter.map(Nucleotide.parse)` then `Result.collect()` with `try`, then `Iter.frequencies`, merged over the zero map with `+`.
- `fmt` turned `|> Result.collect() |> try` into `|> try Result.collect()`; both read fine.
- The five cases are one `subtests` table named by the description column, since each checks `counts(strand) == expected`; the error case is a row whose expected value is an `Err`.
- The test file imports the variants with an owner selector (`nucleotide_count.Nucleotide.{A, C, G, T}`), so the expected maps read `%{A => 0, C => 0, G => 1, T => 0}`. Inside the table nothing gives the map an expected type, so `.C` would not resolve (see Friction).
- The zero map pairs each nucleotide with 0 through `Iter.map(&#(&1, 0))`: a capture of the tuple literal is the function that builds it, which says the pairing without naming the nucleotide in a lambda.

## Friction

- [feature] A map literal's first key does not set the enum for the keys after it. In a `subtests` table, where nothing outside the literal gives it a type, `%{Nucleotide.A => 0, .C => 0}` is rejected: `.C cannot be resolved here: nothing at this position determines its enum`. The same literal on the right of `assert counts(s) == ...` works, because the left operand gives it a type. Swift accepts `[Color.red, .green]`. The workaround is to qualify every key or import the variants bare.
- [error-message] Selecting the variants inside a selector list, `import nucleotide_count.{self, Nucleotide.{A, C, G, T}}`, fails with `expected import name after '.'`, underlined under `nucleotide_count`, the part that is correct. The error does not say that a selector list cannot hold another one, or that an import block with `nucleotide_count` and `nucleotide_count.Nucleotide.{A, C, G, T}` on separate lines does it.
