# Eliud's Eggs

Subject: Numbers & Math

Count the 1 bits in the binary form of a number, without a built-in bit count.

Adapted from Exercism problem-specifications (MIT), exercises/eliuds-eggs.

## Choices

- The number is shifted right one bit at a time with `Iter.iterate(number, fn n -> n >>> 1)`, cut at zero, and each step's low bit, `fn n -> n &&& 1`, is summed.
- The exercise forbids a built-in bit count, so the solution does not call `Int.bit_count(number)`, which returns the same.
- A negative number counts as 0 eggs, since the chain stops before its first step. The exercise only has non-negative inputs.
- The four cases are one `subtests` table.

## Friction

None.
