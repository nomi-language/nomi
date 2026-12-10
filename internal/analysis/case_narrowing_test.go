package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A `case` arm's pattern narrows the case's subject, a parameter or local
// binding, as the check it makes of it would (spec §4 *Narrowing*). Each
// body is narrowingSource's, so it checks only when the subject has the
// subtype in the arm.

// expectOnlyError requires errs to be one error, whose message holds want.
func expectOnlyError(t *testing.T, errs []analysis.TypeError, want string) {
	t.Helper()
	errs = withoutUnusedBindingErrors(errs)
	if len(errs) == 0 {
		t.Fatalf("the program checks; want the error %q", want)
	}
	if len(errs) != 1 || !strings.Contains(errs[0].Message, want) {
		t.Fatalf("want the one error %q, got %v", want, errs)
	}
}

// caseOf is a `case` over subject with arms, as a function body.
func caseOf(subject string, arms ...string) string {
	return "    case " + subject + "\n        " + strings.Join(arms, "\n        ") + "\n    end"
}

// A pattern only a value that holds something matches proves the subject
// is not empty where it matched, and a literal proves the subject equals
// it, in the arm's guard and body.
func TestNarrowing_ACasePatternNarrowsItsSubject(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a list of one", caseOf("xs", "[a] -> ne_list(xs) + a", "_ -> 0")},
		{"a list with a named rest", caseOf("xs", "[first, ..rest] -> ne_list(xs) + first + Iter.count(rest)", "_ -> 0")},
		{"a list with a bare rest", caseOf("xs", "[_, ..] -> ne_list(xs)", "_ -> 0")},
		{"a list named from its end", caseOf("xs", "[.., last] -> ne_list(xs) + last", "_ -> 0")},
		{"a list with literal elements", caseOf("xs", "[1, .., 9] -> ne_list(xs)", "_ -> 0")},
		{"a list pattern under an as", caseOf("xs", "[first, ..] as all -> ne_list(xs) + first + Iter.count(all)", "_ -> 0")},
		{"a vector", caseOf("v", "[first, .., last] -> ne_vector(v) + first + last", "_ -> 0")},
		{"a set", caseOf("s", "[1, ..] -> ne_set(s)", "_ -> 0")},
		{"a map", caseOf("m", `{"a" => k} -> ne_map(m) + k`, "_ -> 0")},
		{"a string literal", caseOf("t", `"abc" -> ne_string(t)`, "_ -> 0")},
		{"a string prefix", caseOf("t", `"/u/" + id -> ne_string(t) + String.length(id)`, "_ -> 0")},
		{"a positive literal", caseOf("n", "3 -> pos(n)", "_ -> 0")},
		{"a negative literal", caseOf("n", "-1 -> nz(n)", "_ -> 0")},
		{"a decimal literal", caseOf("d", "1.5d -> pos_decimal(d)", "_ -> 0")},
		{"a float literal", caseOf("x", "1.5 -> pos_float(x)", "_ -> 0")},
		{"in the arm's guard", caseOf("xs", "[_, ..] when ne_list(xs) > 0 -> 1", "_ -> 0")},
		{"in a lambda in the arm", caseOf("xs", "[_, ..] -> [1] |> Iter.map(fn _ -> ne_list(xs)) |> Iter.sum()", "_ -> 0")},
		{"a subject in parentheses", caseOf("(xs)", "[_, ..] -> ne_list(xs)", "_ -> 0")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// An arm is reached only where no earlier arm without a guard matched, so
// it has what each of those patterns proves where it did not match.
func TestNarrowing_ALaterArmKnowsEarlierArmsDidNotMatch(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a list after []", caseOf("xs", "[] -> 0", "_ -> ne_list(xs)")},
		{"a list pattern after []", caseOf("xs", "[] -> 0", "[_, ..] -> ne_list(xs)")},
		{"a name after []", caseOf("xs", "[] -> 0", "other -> ne_list(xs) + Iter.count(other)")},
		{"two arms after []", caseOf("xs", "[] -> 0", "[_] -> ne_list(xs)", "_ -> ne_list(xs)")},
		{"a vector after []", caseOf("v", "[] -> 0", "_ -> ne_vector(v)")},
		{"a set after []", caseOf("s", "[] -> 0", "_ -> ne_set(s)")},
		{"a string after the empty string", caseOf("t", `"" -> 0`, "_ -> ne_string(t)")},
		{"an Int after 0", caseOf("n", "0 -> 0", "_ -> nz(n)")},
		{"a Decimal after 0d", caseOf("d", "0d -> 0", "_ -> nz_decimal(d)")},
		{"after an or of literals", caseOf("n", "0 or 7 -> 0", "_ -> nz(n)")},
		{"after an or of collection patterns", caseOf("xs", "[] or [_] -> 0", "_ -> ne_list(xs)")},
		{"an earlier arm's fact meets a guard's", caseOf("n", "0 -> 0", "_ when n >= 0 -> pos(n)", "_ -> 0")},
		{"an earlier arm's fact meets a pattern's", caseOf("xs", "[] -> 0", "[1, ..] -> ne_list(xs)", "_ -> ne_list(xs)")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A pattern proves what its check does and no more: nothing where a
// pattern that takes some values that hold something did not match,
// nothing after an arm whose guard may have failed, nothing of a name the
// pattern binds or of a value inside the subject, and nothing of a subject
// that is no binding.
func TestNarrowing_ACasePatternProvesNoMoreThanItsCheck(t *testing.T) {
	const (
		listErr   = "expected NonEmptyList<Int>, got List<Int>"
		stringErr = "expected NonEmptyString, got String"
	)
	for _, tc := range []struct{ name, body, want string }{
		{"after a guarded []", caseOf("xs", "[] when n > 0 -> 0", "_ -> ne_list(xs)"), listErr},
		{"after a list of two", caseOf("xs", "[_, _] -> 0", "_ -> ne_list(xs)"), listErr},
		{"after a list that holds something", caseOf("xs", "[_, ..] -> 0", "_ -> ne_list(xs)"), listErr},
		{"a rest alone", caseOf("xs", "[..rest] -> ne_list(xs) + Iter.count(rest)"), listErr},
		{"the rest a pattern binds", caseOf("xs", "[_, ..rest] -> ne_list(rest)", "_ -> 0"), listErr},
		{"an or that matched", caseOf("xs", "[_] or [_, _] -> ne_list(xs)", "_ -> 0"), listErr},
		{"a map pattern with no key", caseOf("m", "{} -> ne_map(m)", "_ -> 0"), "expected NonEmptyMap<String, Int>, got Map<String, Int>"},
		{"after a map pattern with a key", caseOf("m", `{"a" => _} -> 0`, "_ -> ne_map(m)"), "expected NonEmptyMap<String, Int>, got Map<String, Int>"},
		{"after a string literal with text", caseOf("t", `"a" -> 0`, "_ -> ne_string(t)"), stringErr},
		{"after a string prefix", caseOf("t", `"a" + _rest -> 0`, "_ -> ne_string(t)"), stringErr},
		{"a string prefix with no text", caseOf("t", `"" + rest -> ne_string(t) + String.length(rest)`, "_ -> 0"), stringErr},
		{"after a literal that is not zero", caseOf("n", "3 -> 0", "_ -> pos(n)"), "expected PositiveInt, got Int"},
		{"a Float after 0.0 may be NaN", caseOf("x", "0.0 -> 0", "_ -> nz_float(x)"), "expected NonZeroFloat, got Float"},
		{"a name bound inside a variant", caseOf("Some(n)", "Some(0) -> 0", "Some(k) -> nz(k)", "None -> 0"), "expected NonZeroInt, got Int"},
		{"a subject that is a tuple", caseOf("(xs, n)", "([_, ..], _) -> ne_list(xs)", "_ -> 0"), listErr},
		{"a subject that is a call", caseOf("Iter.to_list(xs)", "[] -> 0", "[_, ..] -> ne_list(xs)"), listErr},
		{"a piped case", "    xs |> case\n        [] -> 0\n        [_, ..] -> ne_list(xs)\n    end", listErr},
		{"after the case", "    k = " + strings.TrimSpace(caseOf("xs", "[] -> 0", "_ -> ne_list(xs)")) + "\n    k + ne_list(xs)", listErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A subject read through a field is no binding, so its patterns narrow
// nothing.
func TestNarrowing_ACaseOverAFieldNarrowsNothing(t *testing.T) {
	src := narrowingDecls + "struct Box\n    items: List<Int>\nend\n\nfn f(b: Box) -> Int\n" +
		caseOf("b.items", "[] -> 0", "[_, ..] -> ne_list(b.items)") + "\nend\n"
	_, errs := checkSourceWithStdlib(src)
	expectOnlyError(t, errs, "expected NonEmptyList<Int>, got List<Int>")
}

// A pattern's fact meets what the subject already is: a std subtype
// narrows further, a value that already holds something stays as it is,
// and a user's subtype keeps its name while its range narrows.
func TestNarrowing_ACasePatternMeetsWhatTheSubjectIs(t *testing.T) {
	t.Run("a NonNegativeInt after 0 is positive", func(t *testing.T) {
		src := narrowingDecls + "fn f(n: NonNegativeInt) -> Int\n" + caseOf("n", "0 -> 0", "_ -> pos(n)") + "\nend\n"
		_, errs := checkSourceWithStdlib(src)
		expectNoStdlibErrors(t, errs)
	})
	t.Run("an Int checked first", func(t *testing.T) {
		body := "    if n < 0 then return 0\n" + caseOf("n", "0 -> 0", "_ -> pos(n)")
		_, errs := checkSourceWithStdlib(narrowingSource(body))
		expectNoStdlibErrors(t, errs)
	})
	t.Run("a NonEmptyList stays one", func(t *testing.T) {
		src := narrowingDecls + "fn f(xs: NonEmptyList<Int>) -> Int\n" + caseOf("xs", "[a] -> ne_list(xs) + a", "_ -> ne_list(xs)") + "\nend\n"
		_, errs := checkSourceWithStdlib(src)
		expectNoStdlibErrors(t, errs)
	})
	t.Run("a user's subtype keeps its name", func(t *testing.T) {
		src := "subtype Small NonNegativeInt\n" +
			"    when fn n -> n < 10\n" +
			"end\n" +
			"\n" +
			"fn pos(n: PositiveInt) -> Int\n" +
			"    n\n" +
			"end\n" +
			"\n" +
			"fn f(s: Small) -> Small\n" +
			"    case s\n" +
			"        0 -> s\n" +
			"        _ ->\n" +
			"            _ = pos(s)\n" +
			"            s\n" +
			"    end\n" +
			"end\n"
		fa, errs := checkSourceWithStdlib(src)
		expectNoStdlibErrors(t, errs)
		// The read `pos` takes converts where its range proves a
		// PositiveInt; the arms' values are the binding's own type.
		got := map[int]string{}
		for node, ty := range fa.ExprTypes {
			if id, ok := node.(*ast.Ident); ok && id.Name == "s" && ty != nil {
				got[id.Line] = ty.String()
			}
		}
		if got[11] != "Small" || got[14] != "Small" {
			t.Fatalf("read types by line = %v; want Small on lines 11 and 14", got)
		}
	})
}

// A read of the subject in a narrowed arm is recorded with the subtype,
// which hover shows and the IR builder reads, and a read outside it with
// the binding's own type.
func TestNarrowing_ACaseArmReadHasTheSubtype(t *testing.T) {
	src := "fn f(xs: List<Int>) -> List<Int>\n    case xs\n        [] ->\n            xs\n        [_, ..] ->\n            xs\n    end\nend\n"
	fa, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
	got := map[int]string{}
	for node, ty := range fa.ExprTypes {
		if id, ok := node.(*ast.Ident); ok && id.Name == "xs" && ty != nil {
			got[id.Line] = ty.String()
		}
	}
	if got[4] != "List<Int>" || got[6] != "NonEmptyList<Int>" {
		t.Fatalf("read types by line = %v; want List<Int> on line 4 and NonEmptyList<Int> on line 6", got)
	}
}

// A name `P as name` binds is a binding of the value P matched, so it has
// what P proves of that value as a check, at the top of an arm and inside
// another pattern, and wherever a pattern stands.
func TestNarrowing_AnAsNameHasWhatItsPatternProves(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a list", caseOf("xs", "[_, ..] as all -> ne_list(all) + ne_list(xs)", "_ -> 0")},
		{"a vector", caseOf("v", "[_, .., _] as all -> ne_vector(all)", "_ -> 0")},
		{"a set", caseOf("s", "[1, ..] as all -> ne_set(all)", "_ -> 0")},
		{"a map", caseOf("m", `{"a" => _} as all -> ne_map(all)`, "_ -> 0")},
		{"a string literal", caseOf("t", `"abc" as name -> ne_string(name)`, "_ -> 0")},
		{"a string prefix", caseOf("t", `"/u/" + _id as path -> ne_string(path)`, "_ -> 0")},
		{"a positive literal", caseOf("n", "3 as k -> pos(k)", "_ -> 0")},
		{"a negative literal", caseOf("n", "-1 as k -> nz(k)", "_ -> 0")},
		{"zero", caseOf("n", "0 as k -> nn(k)", "_ -> 0")},
		{"a decimal literal", caseOf("d", "1.5d as k -> pos_decimal(k)", "_ -> 0")},
		{"a float literal", caseOf("x", "1.5 as k -> pos_float(k)", "_ -> 0")},
		{"in the arm's guard", caseOf("xs", "[_, ..] as all when ne_list(all) > 0 -> 1", "_ -> 0")},
		{"the whole pattern's name after []", caseOf("xs", "[] -> 0", "([_] or [_, _, ..]) as all -> ne_list(all)")},
		{"the whole pattern's name after 0", caseOf("n", "0 -> 0", "(1 or -1) as k -> nz(k)", "_ -> 0")},
		{"an earlier arm's fact meets the pattern's", caseOf("n", "0 -> 0", "(1 or 2) as k when k > 0 -> pos(k)", "_ -> 0")},
		{"a list in a variant", caseOf("Some(xs)", "Some([_, ..] as all) -> ne_list(all)", "_ -> 0")},
		{"a map in a variant", caseOf("Some(m)", `Some({"a" => _} as all) -> ne_map(all)`, "_ -> 0")},
		{"a string in a variant", caseOf("Some(t)", `Some("abc" as name) -> ne_string(name)`, "_ -> 0")},
		{"a number in a variant", caseOf("Some(n)", "Some(3 as k) -> pos(k)", "Some(0 as k) -> nn(k)", "_ -> 0")},
		{"each part of a tuple", caseOf("(v, s)", "([_, ..] as a, [1, ..] as b) -> ne_vector(a) + ne_set(b)", "_ -> 0")},
		{"an element of a list", caseOf("[xs]", "[[_, ..] as first, ..] -> ne_list(first)", "_ -> 0")},
		{"a value of a map", caseOf(`{"k" => xs}`, `{"k" => [_, ..] as val} -> ne_list(val)`, "_ -> 0")},
		{"a binding with else", "    [_, ..] as all = xs else return 0\n    ne_list(all)"},
		{"a binding with else, in a variant", "    Some([_, ..] as all) = Some(xs) else return 0\n    ne_list(all)"},
		{"a pattern if", "    if [_, ..] as all = xs then ne_list(all) else 0"},
		{"a pattern if, in a variant", "    if Some(3 as k) = Some(n) then pos(k) else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectNoStdlibErrors(t, errs)
		})
	}
}

// An `assert` with a pattern binds its `as` name the same way.
func TestNarrowing_AnAsNameInAnAssertion(t *testing.T) {
	src := "import std::assertions.AssertionFailure\n\n" + narrowingDecls + `fn f(xs: List<Int>) -> Result<Int, AssertionFailure>
    assert [_, ..] as all = xs
    Ok(ne_list(all))
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// An `as` name has no more than its pattern proves: nothing from a pattern
// that proves nothing, nothing in an alternative of an `or`, where the
// name is the other alternatives' too, and nothing from earlier arms
// unless it names the whole value of a subject that is a binding.
func TestNarrowing_AnAsNameHasNoMoreThanItsPatternProves(t *testing.T) {
	const (
		listErr   = "expected NonEmptyList<Int>, got List<Int>"
		stringErr = "expected NonEmptyString, got String"
	)
	for _, tc := range []struct{ name, body, want string }{
		{"a name with no pattern", caseOf("Some(xs)", "Some(ys) -> ne_list(ys)", "None -> 0"), listErr},
		{"a rest alone", caseOf("Some(xs)", "Some([..] as all) -> ne_list(all)", "_ -> 0"), listErr},
		{"the empty list", caseOf("Some(xs)", "Some([] as none) -> ne_list(none)", "_ -> 0"), listErr},
		{"the empty string", caseOf("Some(t)", `Some("" as none) -> ne_string(none)`, "_ -> 0"), stringErr},
		{"a literal that is not positive", caseOf("Some(n)", "Some(0 as k) -> pos(k)", "_ -> 0"), "expected PositiveInt, got NonNegativeInt"},
		{"the name of a whole or", caseOf("xs", "([_] or [_, _]) as all -> ne_list(all)", "_ -> 0"), listErr},
		{"a name inside an alternative", caseOf("(xs, xs)", "([_, ..] as w, _) or (_, [_, ..] as w) -> ne_list(w)", "_ -> 0"), listErr},
		{"earlier arms, inside a variant", caseOf("Some(xs)", "Some([]) -> 0", "Some(([_] or [_, _, ..]) as w) -> ne_list(w)", "None -> 0"), listErr},
		{"an earlier arm with a guard", caseOf("xs", "[] when n > 0 -> 0", "([_] or [_, _, ..]) as all -> ne_list(all)", "_ -> 0"), listErr},
		{"earlier arms over a subject that is no binding", caseOf("Iter.to_list(xs)", "[] -> 0", "([_] or [_, _, ..]) as all -> ne_list(all)"), listErr},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(narrowingSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// An `as` name's type is the subtype its pattern proves, at its definition
// and at each read, and a name at a user's subtype keeps that subtype.
func TestNarrowing_AnAsNameIsTypedByItsPattern(t *testing.T) {
	src := "fn f(o: Option<List<Int>>) -> List<Int>\n    case o\n        Some([_, ..] as all) -> all\n        _ -> []\n    end\nend\n"
	fa, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
	sym := fa.Definitions[analysis.Pos{Line: 3, Col: 25}]
	if sym == nil || sym.Name != "all" || sym.Type == nil || sym.Type.String() != "NonEmptyList<Int>" {
		t.Fatalf("the name `all` is %v; want a NonEmptyList<Int>", sym)
	}
	read := ""
	for node, ty := range fa.ExprTypes {
		if id, ok := node.(*ast.Ident); ok && id.Name == "all" && ty != nil {
			read = ty.String()
		}
	}
	if read != "NonEmptyList<Int>" {
		t.Fatalf("the read of `all` is a %q; want a NonEmptyList<Int>", read)
	}

	small := "subtype Small NonNegativeInt\n" +
		"    when fn n -> n < 10\n" +
		"end\n" +
		"\n" +
		"fn pos(n: PositiveInt) -> Int\n" +
		"    n\n" +
		"end\n" +
		"\n" +
		"fn f(s: Small) -> Small\n" +
		"    case s\n" +
		"        3 as k ->\n" +
		"            _ = pos(k)\n" +
		"            k\n" +
		"        _ -> s\n" +
		"    end\n" +
		"end\n"
	fa, errs = checkSourceWithStdlib(small)
	expectNoStdlibErrors(t, errs)
	if sym := fa.Definitions[analysis.Pos{Line: 11, Col: 14}]; sym == nil || sym.Name != "k" || sym.Type == nil || sym.Type.String() != "Small" {
		t.Fatalf("the name `k` is %v; want a Small", sym)
	}
}
