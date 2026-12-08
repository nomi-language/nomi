# Leap

Subject: Dates & Time

Decide whether a year is a leap year in the Gregorian calendar.

Adapted from Exercism problem-specifications (MIT), exercises/leap.

## Choices

- The answer is std/calendar's `Date.leap_year?`, which holds the rule
  (`Int.remainder(year, 4) == 0 and (Int.remainder(year, 100) != 0 or Int.remainder(year, 400) == 0)`), so the
  solution does not write it again. Python's solution can call
  `calendar.isleap` the same way.
- The function is `leap_year?`: a predicate of a state is the bare
  word and its `?` (style §4), and std's own is named the same.
- The cases are one `subtests` table. Each row's first column is the
  canonical description, which names the row (`subtests cases, (description,
  year, expected), description`), so a failed row's report
  shows which case it was.

## Friction

None.
