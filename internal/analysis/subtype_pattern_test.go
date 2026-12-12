package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// A subtype is a pattern that tests its rule (spec §4 *Subtype patterns*).
// `S(p)` matches p against the same value as an S with what its type
// already said. Over a value of S's base, or of another subtype of that
// base, it matches a value that satisfies S's rules; over a value that is
// an S already it always matches. Each body is subtypePatternSource's.

const subtypePatternDecls = `fn even?(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

subtype Even Int
    when even?
end

subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

subtype Digit Int
    when fn n -> n >= 0 and n <= 9
end

subtype Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

subtype Lower String
    when fn s -> String.lowercase(s) == s
end

type Email String
    when fn s -> String.contains?(s, "@")
end

enum Shape
    Circle Float
    Dot
end

subtype Round Shape
    when fn s -> s is .Circle(_)
end

fn half(n: Even) -> Int
    n / 2
end

fn open(port: Even and Port) -> Int
    port
end

fn port(p: Port) -> Int
    p
end

fn digit(d: Digit) -> Int
    d
end

fn first(xs: NonEmptyList<Int>) -> Int
    NonEmptyList.first(xs)
end

fn short(xs: Short<Int>) -> Int
    List.length(xs)
end

fn lower(s: Lower) -> Int
    String.length(s)
end

fn round(r: Round) -> Int
    _ = r
    1
end

fn pos(n: PositiveInt) -> Int
    n
end

fn nz(n: NonZeroInt) -> Int
    n
end

fn nn(n: NonNegativeInt) -> Int
    n
end

`

// subtypePatternSource is subtypePatternDecls and one function body over
// the parameters n: Int, even: Even, p: PositiveInt, xs: List<Int>, t:
// String, m: Option<Int> and shape: Shape, returning an Int.
func subtypePatternSource(body string) string {
	return subtypePatternDecls + "fn f(n: Int, even: Even, p: PositiveInt, xs: List<Int>, t: String, m: Option<Int>, shape: Shape) -> Int\n" + body + "\nend\n"
}

// expectChecks requires src to parse and to check with no error: the
// checking helpers recover from a syntax error, which would let a body
// that does not parse pass.
func expectChecks(t *testing.T, src string) {
	t.Helper()
	if _, err := parser.Parse(lexer.Lex(src)); err != nil {
		t.Fatalf("the source does not parse: %v\n%s", err, src)
	}
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// `assert Pattern = value` tests the rule too, and narrows what follows.
func TestSubtypePattern_AnAssertTestsItsRule(t *testing.T) {
	expectChecks(t, "import std::assertions.AssertionFailure\n\n"+subtypePatternDecls+
		"fn g(n: Int, k: Int) -> Result<Int, AssertionFailure>\n    assert Even(e) = n\n    assert Even(_) = k\n    Ok(half(e) + half(k))\nend\n")
}

// The pattern is accepted wherever a pattern can fail, and the name it
// binds is the subtype.
func TestSubtypePattern_TestsItsRuleWhereverAPatternCanFail(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a case arm", "    case n\n        Even(e) -> half(e)\n        _       -> 0\n    end"},
		{"a pattern if", "    if Even(e) = n then half(e) else 0"},
		{"a binding with else", "    Even(e) = n else return 0\n    half(e)"},
		{"an is test", "    if n is Even(_) then 1 else 0"},
		{"nested in a variant", "    case m\n        Some(Even(e)) -> half(e)\n        _             -> 0\n    end"},
		{"nested in a tuple", "    case (n, t)\n        (Even(e), _) -> half(e)\n        _            -> 0\n    end"},
		{"with as", "    case m\n        Some(Even(_) as e) -> half(e)\n        _                  -> 0\n    end"},
		{"with or", "    case n\n        Even(_) or 7 -> 1\n        _            -> 0\n    end"},
		{"with a guard", "    case n\n        Even(e) when e > 10 -> half(e)\n        _                   -> 0\n    end"},
		{"a sub-pattern over the subtype", "    case n\n        Even(0) -> 0\n        Even(e) -> half(e)\n        _       -> 1\n    end"},
		{"a generic subtype of std", "    case xs\n        NonEmptyList(ys) -> first(ys)\n        _                -> 0\n    end"},
		{"a generic subtype", "    case xs\n        Short(ys) -> short(ys)\n        _         -> 0\n    end"},
		{"a subtype of String", "    if Lower(s) = t then lower(s) else 0"},
		{"a subtype of an enum", "    case shape\n        Round(r) -> round(r)\n        _        -> 0\n    end"},
		{"over another subtype of the base", "    case even\n        Port(_) as both -> open(both)\n        _               -> 0\n    end"},
		{"a name over another subtype is both", "    if Port(both) = even then open(both) else 0"},
		{"two tests nested", "    case n\n        Even(Port(_) as both) -> open(both)\n        _                     -> 0\n    end"},
		{"a std numeric subtype", "    if PositiveInt(k) = n then pos(k) else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypePatternSource(tc.body))
		})
	}
}

// `S(k)` binds k as the value's type met with S, whatever the value: S
// over its base, the value's own type over a value that is an S already or
// a subtype below S, and both over another subtype of the base. Each body
// passes k where a String is expected, and the error names k's type.
func TestSubtypePattern_BindsTheValueAsTheSubtype(t *testing.T) {
	for _, tc := range []struct{ name, body, binds string }{
		{"over the base", "    if Even(k) = n then text(k) else 0", "Even"},
		{"over the subtype itself", "    Even(k) = even\n    text(k)", "Even"},
		{"over a subtype below it", "    NonZeroInt(k) = p\n    text(k)", "PositiveInt"},
		{"over a subtype below another ancestor", "    NonNegativeInt(k) = p\n    text(k)", "PositiveInt"},
		{"over another subtype of the base", "    if Port(k) = even then text(k) else 0", "Even and Port"},
		{"a test under one that always matches", "    if Even(Port(k)) = even then text(k) else 0", "Even and Port"},
		{"nested in itself", "    Even(Even(k)) = even\n    text(k)", "Even"},
		{"with as", "    Even(_) as k = even\n    text(k)", "Even"},
		{"a std collection subtype over its base", "    if NonEmptyList(k) = xs then text(k) else 0", "NonEmptyList<Int>"},
		{"a std collection subtype over itself", "    NonEmptyList(ys) = xs else return 0\n    NonEmptyList(k) = ys\n    text(k)", "NonEmptyList<Int>"},
		{"a generic subtype over its base", "    if Short(k) = xs then text(k) else 0", "Short<Int>"},
		{"a generic subtype over itself", "    Short(ys) = xs else return 0\n    Short(k) = ys\n    text(k)", "Short<Int>"},
		{"a std numeric subtype over its base", "    if PositiveInt(k) = n then text(k) else 0", "PositiveInt"},
		{"a std numeric subtype over itself", "    PositiveInt(k) = p\n    text(k)", "PositiveInt"},
		{"a subtype of an enum over itself", "    Round(r) = shape else return 0\n    Round(k) = r\n    text(k)", "Round"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypePatternSource(tc.body) + "\nfn text(s: String) -> Int\n    String.length(s)\nend\n")
			expectOnlyError(t, errs, "expected String, got "+tc.binds)
		})
	}
}

// Over a value that is the subtype already, or a subtype below it, the
// pattern always matches, and what it binds is used as the subtype.
func TestSubtypePattern_OverItsOwnValuesAlwaysMatches(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"the subtype itself", "    Even(k) = even\n    half(k)"},
		{"an ancestor of the value's subtype", "    NonZeroInt(k) = p\n    pos(k)"},
		{"another ancestor", "    NonNegativeInt(k) = p\n    pos(k)"},
		{"in a case with no other arm", "    case p\n        NonZeroInt(k) -> pos(k)\n    end"},
		{"nested in itself, in a case with no other arm", "    case even\n        Even(Even(k)) -> half(k)\n    end"},
		{"it still converts to the base", "    Even(k) = even\n    k + 1"},
		{"a std numeric subtype's operation keeps its range", "    PositiveInt(k) = p\n    pos(k + 1)"},
		{"a literal under it, with another arm", "    case even\n        Even(0) -> 0\n        Even(k) -> half(k)\n    end"},
		{"a collection pattern under it", "    NonEmptyList(ys) = xs else return 0\n    if NonEmptyList([y, ..]) = ys then y else 0"},
		{"a variant pattern under it", "    Round(r) = shape else return 0\n    case r\n        Round(.Circle(_)) -> 1\n        _                 -> 0\n    end"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypePatternSource(tc.body))
		})
	}
	for _, tc := range []struct{ name, body, want string }{
		{"it binds the subtype, which is no other", "    Even(k) = even\n    port(k)", "expected Port, got Even"},
		{"an is test of it", "    if even is Even(_) then 1 else 0", "`Even(_)` matches every value of type Even, so this test is always True"},
		{"an else on it", "    Even(k) = even else return 0\n    k", "this pattern always matches; remove the else"},
		{"a literal under it can fail", "    Even(0) = even\n    0", "this pattern can fail to match a value of type Even"},
		{"a literal nested twice can fail", "    Even(Even(0)) = even\n    0", "this pattern can fail to match a value of type Even"},
		{"a case of literals under it", "    case even\n        Even(0) -> 0\n    end", "non-exhaustive case: add a `_` arm"},
		{"a test under it covers only what passes", "    case even\n        Even(Port(k)) -> port(k)\n    end", "non-exhaustive case: add a `_` arm"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypePatternSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A parameter's pattern over a value that is the subtype already binds the
// subtype, and a literal under it can fail there as anywhere.
func TestSubtypePattern_AParameterOverItsOwnValue(t *testing.T) {
	expectChecks(t, subtypePatternDecls+"fn g(Even(e): Even) -> Int\n    half(e)\nend\n")
	_, errs := checkSourceWithStdlib(subtypePatternDecls + "fn g(Even(0): Even) -> Int\n    0\nend\n")
	expectOnlyError(t, errs, "refutable pattern in parameter")
}

// A subtype of a tuple is taken apart as its tuple: by a tuple pattern under
// its name, `Asc((lo, hi))`, and by the flat form `Asc(lo, hi)`, whose parts
// cover what they cover in a tuple.
func TestSubtypePattern_AFlatPayloadTakesTheBasesTupleApart(t *testing.T) {
	const decl = "subtype Asc (Int, Int)\n    when fn p -> p.first <= p.second\nend\n\n"
	for _, tc := range []struct{ name, src string }{
		{"a binding", "fn f(a: Asc) -> Int\n    Asc(lo, hi) = a\n    hi - lo\nend\n"},
		{"a parameter", "fn f(Asc(lo, hi): Asc) -> Int\n    hi - lo\nend\n"},
		{"a case with a literal part and another arm", "fn f(a: Asc) -> Int\n    case a\n        Asc(0, hi) -> hi\n        Asc(lo, _) -> lo\n    end\nend\n"},
		{"over the base, where it tests", "fn f(t: (Int, Int)) -> Int\n    if Asc(lo, hi) = t then hi - lo else 0\nend\n"},
		{"a tuple pattern under the name", "fn f(a: Asc) -> Int\n    Asc((lo, hi)) = a\n    hi - lo\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, decl+tc.src)
		})
	}
	for _, tc := range []struct{ name, src, want string }{
		{"a literal part can fail", "fn f(a: Asc) -> Int\n    Asc(0, hi) = a\n    hi\nend\n", "this pattern can fail to match a value of type Asc"},
		{"a case of literal parts", "fn f(a: Asc) -> Int\n    case a\n        Asc(0, hi) -> hi\n    end\nend\n", "non-exhaustive case"},
		{"a literal part in a parameter", "fn f(Asc(0, hi): Asc) -> Int\n    hi\nend\n", "refutable pattern in parameter"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decl + tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// A pattern that tests covers only the values that pass, so it needs
// another arm or an `else`, and stands in no position that must match.
func TestSubtypePattern_CoversOnlyWhatItMatches(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a case over the base", subtypePatternSource("    case n\n        Even(e) -> half(e)\n    end"), "non-exhaustive case: add a `_` arm"},
		{"a case over a collection", subtypePatternSource("    case xs\n        NonEmptyList(ys) -> first(ys)\n    end"), "non-exhaustive case: add a `_` arm"},
		{"a case over another subtype", subtypePatternSource("    case p\n        Even(e) -> half(e)\n    end"), "non-exhaustive case: add a `_` arm"},
		{"a case over an enum", subtypePatternSource("    case shape\n        Round(r) -> round(r)\n    end"), "non-exhaustive case on Shape: missing Circle, Dot"},
		{"nested in a variant", subtypePatternSource("    case m\n        Some(Even(e)) -> half(e)\n        None          -> 0\n    end"), "non-exhaustive case on Option: missing Some"},
		{"a binding with no else", subtypePatternSource("    Even(e) = n\n    half(e)"), "this pattern can fail to match a value of type Int"},
		{"a fallback", subtypePatternSource("    Even(e) = n else 0\n    half(e)"), "this pattern has no single payload a fallback could stand in for"},
		{"a parameter", subtypePatternDecls + "fn g(Even(e): Int) -> Int\n    half(e)\nend\n", "refutable pattern in parameter"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(tc.src)
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// The head names a subtype of the value's base: a subtype of another type,
// and a validated type, which is a new type, name nothing the value can
// be.
func TestSubtypePattern_NamesASubtypeOfTheValuesBase(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a subtype of another base", "    case t\n        Even(_) -> 1\n        _       -> 0\n    end", "pattern names Even, but the value is a String"},
		{"a generic subtype of another base", "    case t\n        Short(_) -> 1\n        _        -> 0\n    end", "pattern names Short, but the value is a String"},
		{"a subtype of another collection", "    case t\n        NonEmptyList(_) -> 1\n        _               -> 0\n    end", "pattern names NonEmptyList, but the value is a String"},
		{"a validated type", "    case t\n        Email(_) -> 1\n        _        -> 0\n    end", "pattern names Email, but the value is a String"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypePatternSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// Where the pattern matched, a subject that is a parameter or local
// binding is the subtype, with what its type already said; two tests of
// one binding meet.
func TestSubtypePattern_NarrowsItsSubjectWhereItMatched(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a case arm", "    case n\n        Even(_) -> half(n)\n        _       -> 0\n    end"},
		{"a pattern if", "    if Even(_) = n then half(n) else 0"},
		{"past a binding with else", "    Even(_) = n else return 0\n    half(n)"},
		{"a guard", "    case n\n        Even(_) when half(n) > 2 -> half(n)\n        _                        -> 0\n    end"},
		{"over another subtype", "    case even\n        Port(_) -> open(even)\n        _       -> 0\n    end"},
		{"it keeps what its type said", "    case p\n        Even(_) -> half(p) + pos(p)\n        _       -> 0\n    end"},
		{"two arms nested", "    case n\n        Even(_) -> if Port(_) = n then open(n) else 0\n        _       -> 0\n    end"},
		{"a range the subtype states", "    case n\n        Port(_) -> pos(n)\n        _       -> 0\n    end"},
		{"a range check after it", "    case n\n        Even(_) -> if n >= 1 and n <= 65535 then open(n) else 0\n        _       -> 0\n    end"},
		{"a collection", "    case xs\n        NonEmptyList(_) -> first(xs)\n        _               -> 0\n    end"},
		{"a string", "    if Lower(_) = t then lower(t) else 0"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypePatternSource(tc.body))
		})
	}
}

// Where the pattern did not match it proves something only when the
// subtype's rules are a range whose other values are one range.
func TestSubtypePattern_AFailedTestProvesWhatARangeCan(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"no NonZeroInt is zero", "    case n\n        NonZeroInt(_) -> 0\n        _             -> nn(n)\n    end"},
		{"no NonNegativeInt is below zero", "    case n\n        NonNegativeInt(_) -> 0\n        _                 -> nz(n)\n    end"},
		{"no PositiveInt is at most zero", "    if PositiveInt(_) = n then return 0\n    nn(0 - n)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectChecks(t, subtypePatternSource(tc.body))
		})
	}
	for _, tc := range []struct{ name, body, want string }{
		{"a rule that is no range", "    case n\n        Even(_) -> 0\n        _       -> half(n)\n    end", "expected Even, got Int"},
		{"a range with values on both sides", "    case n\n        Port(_) -> 0\n        _       -> nz(n)\n    end", "expected NonZeroInt, got Int"},
		{"a later arm after a guarded one", "    case n\n        NonZeroInt(_) when n > 5 -> 0\n        _                        -> nn(n)\n    end", "expected NonNegativeInt, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(subtypePatternSource(tc.body))
			expectOnlyError(t, errs, tc.want)
		})
	}
}

// The checker records, for a pattern whose head names a subtype, the
// subtype at the value's type arguments and whether the pattern tests it,
// which the IR builder reads.
func TestSubtypePattern_RecordsTheSubtypeAndWhetherItTests(t *testing.T) {
	fa, errs := checkSourceWithStdlib(subtypePatternSource(
		"    k = case xs\n        NonEmptyList(ys) -> first(ys)\n        _                -> 0\n    end\n    Even(e) = even\n    k + e"))
	expectNoStdlibErrors(t, errs)
	got := map[string]analysis.SubtypePattern{}
	for p, sp := range fa.SubtypePatterns {
		if ep, named := p.(*ast.EnumPattern); named && !analysis.IsSynthesizedLine(ep.Line) {
			got[ep.Variant.TypeString()] = sp
		}
	}
	if sp := got["NonEmptyList"]; sp.Subtype == nil || sp.Subtype.String() != "NonEmptyList<Int>" || !sp.Tests {
		t.Errorf("NonEmptyList(ys) over a List<Int> = %+v; want NonEmptyList<Int>, tested", sp)
	}
	if sp := got["Even"]; sp.Subtype == nil || sp.Subtype.String() != "Even" || sp.Tests {
		t.Errorf("Even(e) over an Even = %+v; want Even, not tested", sp)
	}
}

// The call form over a value nothing proves keeps its error, and its help
// names the pattern beside `option_from`.
func TestSubtypePattern_TheCallFormsHelpNamesThePattern(t *testing.T) {
	_, errs := checkSourceWithStdlib(subtypePatternSource("    half(Even(n))"))
	expectOnlyErrorWithHelp(t, errs, "Even(...) takes a literal: Even is a subtype, and an Int computed when the program runs may not satisfy its rule",
		"or test it with the pattern `Even(name)`: in a `case` arm, as `if Even(name) = value`, or as `value is Even(_)`")
}
