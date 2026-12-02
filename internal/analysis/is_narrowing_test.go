package analysis_test

import "testing"

// `x is P` narrows the binding `x` as the pattern P does (spec §4
// *Narrowing*): where it is true `x` has what P proves where it matched,
// where it is false what P proves where it did not, and the test composes
// with `not`, `and` and `or` as any condition does. Each body is
// narrowingSource's or subtypePatternSource's.

// An `is` test of a literal or collection pattern narrows to a std subtype
// in each region a condition narrows.
func TestNarrowing_AnIsTestNarrowsAsItsPatternDoes(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a list that holds something", "    if xs is [_, ..] then ne_list(xs) else 0"},
		{"the else of []", "    if xs is [] then 0 else ne_list(xs)"},
		{"not", "    if not xs is [] then ne_list(xs) else 0"},
		{"an early return", "    if xs is [] then return 0\n    ne_list(xs)"},
		{"a number literal", "    if n is 3 then pos(n) else 0"},
		{"the else of 0", "    if n is 0 then 0 else nz(n)"},
		{"the else of an or", "    if n is (0 or 7) then 0 else nz(n)"},
		{"a string with text", `    if t is "abc" then ne_string(t) else 0`},
		{"the else of the empty string", `    if t is "" then 0 else ne_string(t)`},
		{"a string prefix", `    if t is "/u/" + _id then ne_string(t) else 0`},
		{"a map with a key", `    if m is {"a" => _} then ne_map(m) else 0`},
		{"the right operand of and", "    if n is 3 and pos(n) > 0 then 1 else 0"},
		{"the right operand of or", "    if n is 0 or nz(n) > 1 then 1 else 0"},
		{"and with a comparison", "    if not xs is [] and n > 0 then ne_list(xs) + pos(n) else 0"},
		{"an or that is false", "    if xs is [] or n is 0 then 0 else ne_list(xs) + nz(n)"},
		{"a case without a subject", "    case\n        xs is [] -> 0\n        _        -> ne_list(xs)\n    end"},
		{"a guard", "    case n\n        _ when xs is [_, ..] -> ne_list(xs)\n        _                    -> 0\n    end"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, narrowingSource(tc.body))
		})
	}
}

// An `is` test of a subtype's pattern narrows to the subtype where it is
// true, and two tests of one binding joined by `and` make it both.
func TestNarrowing_AnIsTestOfASubtypeNarrowsToIt(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"an if", "    if n is Even(_) then half(n) else 0"},
		{"the right operand of and", "    if n is Even(_) and half(n) > 2 then 1 else 0"},
		{"two tests joined by and", "    if n is Even(_) and n is Port(_) then open(n) else 0"},
		{"a test and a range", "    if n is Even(_) and n >= 1 and n <= 65535 then open(n) else 0"},
		{"over another subtype", "    if even is Port(_) then open(even) else 0"},
		{"an early return", "    if not n is Even(_) then return 0\n    half(n)"},
		{"an early return of an or", "    if not n is Even(_) or not n is Port(_) then return 0\n    open(n)"},
		{"a generic subtype", "    if xs is NonEmptyList(_) then first(xs) else 0"},
		{"the else of a range's subtype", "    if n is NonNegativeInt(_) then 0 else nz(n)"},
		{"a case without a subject", "    case\n        n is Even(_) -> half(n)\n        _            -> 0\n    end"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypePatternSource(tc.body))
		})
	}
}

// An `is` test proves no more than its pattern does: nothing where a
// pattern that takes some values did not match, nothing of a value that is
// no binding, nothing through a variant pattern, and nothing where the
// test is only one way an `or` is true.
func TestNarrowing_AnIsTestProvesNoMoreThanItsPattern(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"the else of a list that holds something", narrowingSource("    if xs is [_, ..] then 0 else ne_list(xs)"), patternListErr},
		{"a value that is a call", narrowingSource("    if Iter.to_list(xs) is [_, ..] then ne_list(xs) else 0"), patternListErr},
		{"an or that is true", narrowingSource("    if xs is [_, ..] or n > 0 then ne_list(xs) else 0"), patternListErr},
		{"an and that is false", narrowingSource("    if xs is [] and n > 0 then 0 else ne_list(xs)"), patternListErr},
		{"past the if", narrowingSource("    k = if xs is [] then 0 else ne_list(xs)\n    k + ne_list(xs)"), patternListErr},
		{"the else of a subtype that is no range", subtypePatternSource("    if n is Even(_) then 0 else half(n)"), "expected Even, got Int"},
		{"a subtype nested in a variant", subtypePatternSource("    if m is Some(Even(_)) then half(n) else 0"), "expected Even, got Int"},
		{"one test where two are needed", subtypePatternSource("    if n is Even(_) then open(n) else 0"), "expected Even and Port, got Even"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}
