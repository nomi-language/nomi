package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A pattern narrows the parameter or local binding it is matched against
// wherever it can fail, as a `case` arm's does (spec §4 *Narrowing*): the
// code reached only where it matched has what the match proves, and the
// code reached only where it did not has what that proves. Each body is
// narrowingSource's, so it checks only when the subject has the subtype
// there.

const (
	patternListErr   = "expected NonEmptyList<Int>, got List<Int>"
	patternStringErr = "expected NonEmptyString, got String"
)

// `if Pattern = value` narrows the value in its first branch where the
// pattern matched, and in its `else` and each `else if` after it where it
// did not.
func TestNarrowing_APatternIfNarrowsItsSubject(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a list that holds something", "    if [_, ..] = xs then ne_list(xs) else 0"},
		{"a list with names", "    if [first, ..rest] = xs then ne_list(xs) + first + Iter.count(rest) else 0"},
		{"under an as", "    if [first, ..] as all = xs then ne_list(xs) + ne_list(all) + first else 0"},
		{"a vector", "    if [first, .., last] = v then ne_vector(v) + first + last else 0"},
		{"a set", "    if [1, ..] = s then ne_set(s) else 0"},
		{"a map", `    if {"a" => k} = m then ne_map(m) + k else 0`},
		{"a string prefix", `    if "/u/" + id = t then ne_string(t) + String.length(id) else 0`},
		{"a string literal", `    if "abc" = t then ne_string(t) else 0`},
		{"a number literal", "    if 3 = n then pos(n) else 0"},
		{"the else of []", "    if [] = xs then 0 else ne_list(xs)"},
		{"the else of the empty string", `    if "" = t then 0 else ne_string(t)`},
		{"the else of 0", "    if 0 = n then 0 else nz(n)"},
		{"the else of an or", "    if 0 or 7 = n then 0 else nz(n)"},
		{"an else if", "    if [] = xs then 0 else if 0 = n then ne_list(xs) else ne_list(xs) + nz(n)"},
		{"an else if over a condition", "    if [] = xs then 0 else if n > 0 then ne_list(xs) + pos(n) else ne_list(xs)"},
		{"an else if after a condition", "    if n <= 0 then 0 else if [] = xs then pos(n) else ne_list(xs) + pos(n)"},
		{"a lambda in the branch", "    if [_, ..] = xs then [1] |> Iter.map(fn _ -> ne_list(xs)) |> Iter.sum() else 0"},
		{"a subject in parentheses", "    if [_, ..] = (xs) then ne_list(xs) else 0"},
		{"a fact the subject already has", "    if n < 0 then return 0\n    if 0 = n then 0 else pos(n)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// Past a pattern `if` whose first branch leaves, the pattern did not
// match; past one whose `else` leaves, it did; and past an `else if` chain
// with no final `else` whose branches all leave, no test passed.
func TestNarrowing_APatternIfThatLeavesNarrowsTheRestOfTheBlock(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"an early return", "    if [] = xs then return 0\n    ne_list(xs)"},
		{"an early return over lines", "    if 0 = n then\n        return 0\n    end\n    nz(n)"},
		{"a trap", "    if \"\" = t then unreachable \"empty\"\n    ne_string(t)"},
		{"an early return in an else", "    if [first, ..] = xs then\n        _ = first\n    else\n        return 0\n    end\n    ne_list(xs)"},
		{"a chain of early returns", "    if [] = xs then\n        return 0\n    else if 0 = n then\n        return 1\n    end\n    ne_list(xs) + nz(n)"},
		{"a chain of a condition and a pattern", "    if n < 0 then\n        return 0\n    else if 0 = n then\n        return 1\n    end\n    pos(n)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A pattern `if` proves what its pattern's check does and no more: nothing
// where a pattern that takes some values that hold something did not
// match, nothing past a branch that goes on, nothing of a name the pattern
// binds, and nothing of a value that is no binding.
func TestNarrowing_APatternIfProvesNoMoreThanItsCheck(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"the else of a list that holds something", "    if [_, ..] = xs then 0 else ne_list(xs)", patternListErr},
		{"the else of a list of two", "    if [_, _] = xs then 0 else ne_list(xs)", patternListErr},
		{"the else of a string prefix", `    if "a" + _rest = t then 0 else ne_string(t)`, patternStringErr},
		{"the else of a literal that is not zero", "    if 3 = n then 0 else pos(n)", "expected PositiveInt, got Int"},
		{"an or that matched", "    if [_] or [_, _] = xs then ne_list(xs) else 0", patternListErr},
		{"the rest a pattern binds", "    if [_, ..rest] = xs then ne_list(rest) else 0", patternListErr},
		{"a variant pattern", "    if Some(k) = Some(n) then nz(k) else 0", "expected NonZeroInt, got Int"},
		{"a value that is a call", "    if [_, ..] = Iter.to_list(xs) then ne_list(xs) else 0", patternListErr},
		{"a value that is a tuple", "    if ([_, ..], _) = (xs, n) then ne_list(xs) else 0", patternListErr},
		{"past a branch that goes on", "    if [] = xs then\n        dbg n\n    end\n    ne_list(xs)", patternListErr},
		{"past a list of two that leaves", "    if [_, _] = xs then return 0\n    ne_list(xs)", patternListErr},
		{"past a chain with a branch that goes on", "    if [] = xs then\n        return 0\n    else if 0 = n then\n        dbg n\n    end\n    ne_list(xs)", patternListErr},
		{"past the if", "    k = if [] = xs then 0 else ne_list(xs)\n    k + ne_list(xs)", patternListErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A subject read through a field is no binding, so a pattern `if` and a
// binding with `else` over it narrow nothing.
func TestNarrowing_APatternOverAFieldNarrowsNothing(t *testing.T) {
	const decls = narrowingDecls + "struct Box\n    items: List<Int>\nend\n\n"
	for _, tc := range []struct{ name, body string }{
		{"a pattern if", "    if [_, ..] = b.items then ne_list(b.items) else 0"},
		{"a binding with else", "    [_, ..] = b.items else return 0\n    ne_list(b.items)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + "fn f(b: Box) -> Int\n" + tc.body + "\nend\n")
			expectOnlyError(t, errs, patternListErr)
		})
	}
}

// `Pattern = value else ...` narrows the value for the rest of the block,
// where the pattern matched, and in its `else`, where it did not. An arm
// of the `else` is a `case` arm over the value that did not match: it has
// also what its own pattern proves, and what the arms before it prove by
// not having matched.
func TestNarrowing_ABindingWithElseNarrowsItsSubject(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"past a list that holds something", "    [first, ..] = xs else return 0\n    ne_list(xs) + first"},
		{"past a pattern under an as", "    [_, ..] as all = xs else return 0\n    ne_list(xs) + ne_list(all)"},
		{"past a map", "    {\"a\" => k} = m else return 0\n    ne_map(m) + k"},
		{"past a string prefix", "    \"/u/\" + id = t else return 0\n    ne_string(t) + String.length(id)"},
		{"past a number literal", "    3 = n else return 0\n    pos(n)"},
		{"past a trap", "    [_, ..] = v else unreachable \"empty\"\n    ne_vector(v)"},
		{"in a lambda past it", "    [_, ..] = xs else return 0\n    [1] |> Iter.map(fn _ -> ne_list(xs)) |> Iter.sum()"},
		{"in a nested block past it", "    [_, ..] = xs else return 0\n    k = begin\n        ne_list(xs)\n    end\n    k"},
		{"the else of []", "    [] = xs else return ne_list(xs)\n    0"},
		{"the else of 0", "    0 = n else return nz(n)\n    0"},
		{"the else of the empty string, as a body", "    \"\" = t else\n        return ne_string(t)\n    end\n\n    0"},
		{"the else of an or", "    0 or 7 = n else return nz(n)\n    0"},
		{"an arm of the else of []", "    [] = xs else\n        other -> return ne_list(xs) + Iter.count(other)\n    end\n\n    0"},
		{"an arm's own pattern", "    [_, _] = xs else\n        [_] -> return ne_list(xs)\n        _   -> return 0\n    end\n\n    1"},
		{"an arm after []", "    [_, _] = xs else\n        [] -> return 0\n        _  -> return ne_list(xs)\n    end\n\n    1"},
		{"an arm's guard", "    [_, _] = xs else\n        [_] when ne_list(xs) > 0 -> return 1\n        _                        -> return 0\n    end\n\n    1"},
		{"an arm's whole name after []", "    [_, _] = xs else\n        []                            -> return 0\n        ([_] or [_, _, _, ..]) as all -> return ne_list(all)\n    end\n\n    1"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A binding with `else` proves what its pattern's check does and no more:
// nothing in the `else` of a pattern that takes some values that hold
// something, nothing after an arm whose guard may have failed, nothing of
// a name the pattern binds, and nothing of a value that is no binding.
func TestNarrowing_ABindingWithElseProvesNoMoreThanItsCheck(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"the else of a list that holds something", "    [_, ..] = xs else return ne_list(xs)\n    0", patternListErr},
		{"the else of a list of two", "    [_, _] = xs else\n        return ne_list(xs)\n    end\n\n    0", patternListErr},
		{"the else of a literal that is not zero", "    3 = n else return pos(n)\n    0", "expected PositiveInt, got Int"},
		{"past an or", "    [_] or [_, _] = xs else return 0\n    ne_list(xs)", patternListErr},
		{"the rest a pattern binds", "    [_, ..rest] = xs else return 0\n    ne_list(rest)", patternListErr},
		{"past a variant pattern", "    Some(k) = Some(n) else return 0\n    nz(k)", "expected NonZeroInt, got Int"},
		{"a value that is a call", "    [_, ..] = Iter.to_list(xs) else return 0\n    ne_list(xs)", patternListErr},
		{"an arm after a guarded []", "    [_, _] = xs else\n        [] when n > 0 -> return 0\n        _             -> return ne_list(xs)\n    end\n\n    1", patternListErr},
		{"an arm after a list of one", "    [_, _] = xs else\n        [_] -> return 0\n        _   -> return ne_list(xs)\n    end\n\n    1", patternListErr},
		{"past the block the binding is in", "    k = begin\n        [_, ..] = xs else return 0\n        1\n    end\n    k + ne_list(xs)", patternListErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// Past `assert Pattern = value` the pattern matched, so the value has what
// that proves for the rest of the block.
func TestNarrowing_AnAssertedPatternNarrowsItsSubject(t *testing.T) {
	const head = "import std::assertions.AssertionFailure\n\n" + narrowingDecls +
		"fn f(n: Int, xs: List<Int>) -> Result<Int, AssertionFailure>\n"
	t.Run("past the assertion", func(t *testing.T) {
		_, errs := checkSourceWithStdlib(head + "    assert [first, ..] = xs\n    assert 3 = n\n    Ok(ne_list(xs) + first + pos(n))\nend\n")
		expectNoStdlibErrors(t, errs)
	})
	for _, tc := range []struct{ name, body, want string }{
		{"a list of two says nothing of its rest", "    assert [_, ..rest] = xs\n    Ok(ne_list(rest))", patternListErr},
		{"a value that is a tuple", "    assert ([_, ..], _) = (xs, n)\n    Ok(ne_list(xs))", patternListErr},
		{"a value that is a call", "    assert [_, ..] = Iter.to_list(xs)\n    Ok(ne_list(xs))", patternListErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(head + tc.body + "\nend\n")
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A read of the subject where a pattern narrowed it is recorded with the
// subtype, which hover shows and the IR builder reads, and a read where it
// did not with the binding's own type.
func TestNarrowing_APatternNarrowedReadHasTheSubtype(t *testing.T) {
	src := `fn f(xs: List<Int>, ys: List<Int>) -> List<Int>
    if [] = ys then
        return ys
    end
    [_, ..] = xs else
        return xs
    end

    if [_, _] = xs then
        xs
    else
        ys
    end
end
`
	fa, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
	got := map[int]string{}
	for node, ty := range fa.ExprTypes {
		if id, ok := node.(*ast.Ident); ok && ty != nil && (id.Name == "xs" || id.Name == "ys") {
			got[id.Line] = ty.String()
		}
	}
	want := map[int]string{3: "List<Int>", 6: "List<Int>", 9: "NonEmptyList<Int>", 10: "NonEmptyList<Int>", 12: "NonEmptyList<Int>"}
	for line, ty := range want {
		if got[line] != ty {
			t.Fatalf("read types by line = %v; want %v", got, want)
		}
	}
}
