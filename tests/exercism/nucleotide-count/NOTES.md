# Nucleotide Count

Subject: Strings & Text

Count how often each of the four nucleotides occurs in a DNA strand, rejecting any other letter.

Adapted from Exercism problem-specifications (MIT), exercises/nucleotide-count.

## Choices

- The nucleotides are an enum, `Nucleotide`, with `derive Variants` so the zero counts come from `Nucleotide.variants()` rather than a hand-written four-entry map.
- The result is `Result<Map<Nucleotide, Int>, String>`; the error is the canonical message as a `String`, since there is only one way to fail.
- Parsing and counting are separate steps: `Iter.map(Nucleotide.parse)` then `Result.collect()?`, then `Iter.frequencies`, spread over the zero map: `%{..none, ..Iter.frequencies(nucleotides)}`.
- The five cases are one `subtests` table named by the description column, since each checks `counts(strand) == expected`; the error case is a row whose expected value is an `Err`.
- The expected maps qualify their first key and leave the rest bare, `%{Nucleotide.A => 0, .C => 0, .G => 1, .T => 0}`: nothing outside the `subtests` table gives a map its type, and the first key sets the enum for the keys after it. Every row's map qualifies its first key, since a later row's bare `.A` is rejected (see Friction).
- The zero map pairs each nucleotide with 0 through `Iter.map(&#(&1, 0))`: a capture of the tuple literal is the function that builds it, which says the pairing without naming the nucleotide in a lambda.

## Friction

- [verbose] A table row's `Ok` payload does not give its type to the rows after it: in `[Ok([Nucleotide.A]), Ok([.C])]` the `.C` is "cannot be resolved here", though `[Some([Nucleotide.A]), Some([.C])]` resolves it. So every row qualifies its map's first key, where style §8 names it only in the first row. Rust and Go have no bare variants; Elixir's atoms need no type.
