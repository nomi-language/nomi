# Nth Prime

Subject: Numbers & Math
Run: manual

Find the nth prime number.

Adapted from Exercism problem-specifications (MIT), exercises/nth-prime.

## Choices

- `prime` returns `Maybe<Int>`: there is no zeroth prime, and `None` says so without an error type for the one way to fail.
- The primes are a lazy pipe, `Iter.from(2) |> Iter.filter(is_prime) |> Iter.get(n - 1)`, rather than a sieve: the sieve needs a limit chosen in advance, and the 10,001st prime takes well under a second by trial division.
- `is_prime` tries divisors up to the square root with `Iter.take_while` and `Iter.all_match`, which stops at the first divisor. The candidates count up from 2 with `Iter.iterate<PositiveInt>`, so each is a `PositiveInt`, which `%` takes as a divisor.
- The five canonical cases are one `subtests` table.

## Friction

None.
