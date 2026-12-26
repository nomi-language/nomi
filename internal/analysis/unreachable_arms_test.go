package analysis_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// An arm, or an alternative of an `or` pattern, that matches only values the
// patterns before it match is an error at its pattern, and nothing else is.

const deadArmDecls = `
enum Shape
  Circle Float
  Rect {w: Float, h: Float}
  Empty
end

struct Point
  x: Int
  y: Int
end

type Meters Int end

subtype Even Int
  when Int.remainder(self, 2) == 0
end

subtype Small Int
  when self < 10
end
`

// deadArms checks body, whose dead patterns are each marked with a `^` in
// front, and requires an UnreachableArmCode error at each mark and no other
// error. It answers the errors.
func deadArms(t *testing.T, body string) []analysis.TypeError {
	t.Helper()
	marked := deadArmDecls + body
	var want []string
	var src strings.Builder
	for i, line := range strings.Split(marked, "\n") {
		for {
			at := strings.Index(line, "^")
			if at < 0 {
				break
			}
			want = append(want, fmt.Sprintf("%d:%d", i+1, at+1))
			line = line[:at] + line[at+1:]
		}
		src.WriteString(line + "\n")
	}
	_, errs := checkSourceWithStdlib(src.String())
	var got []string
	for _, e := range errs {
		if e.Code != analysis.UnreachableArmCode {
			t.Errorf("another error: %d:%d %s", e.Line, e.Col, e.Message)
			continue
		}
		got = append(got, fmt.Sprintf("%d:%d", e.Line, e.Col))
	}
	slices.Sort(got)
	slices.Sort(want)
	if !slices.Equal(got, want) {
		t.Errorf("dead patterns at %v, want %v, in:\n%s", got, want, src.String())
	}
	return errs
}

func TestUnreachableArm_Refused(t *testing.T) {
	for name, body := range map[string]string{
		"a literal after _":            "fn f(n: Int) -> Int\n  case n\n    _ -> 0\n    ^1 -> 1\n  end\nend",
		"a literal payload after _":    "fn f(o: Option<Int>) -> Int\n  case o\n    Some(_) -> 0\n    ^Some(1) -> 1\n    None -> 2\n  end\nend",
		"a literal twice":              "fn f(n: Int) -> Int\n  case n\n    1 -> 0\n    ^1 -> 1\n    _ -> 2\n  end\nend",
		"_ after both Bools":           "fn f(b: Bool) -> Int\n  case b\n    True -> 0\n    False -> 1\n    ^_ -> 2\n  end\nend",
		"_ after every variant":        "fn f(s: Shape) -> Int\n  case s\n    .Circle(_) -> 0\n    .Rect{..} -> 1\n    .Empty -> 2\n    ^_ -> 3\n  end\nend",
		"a variant's fields":           "fn f(s: Shape) -> Int\n  case s\n    .Rect{w: 1.0, ..} -> 0\n    ^.Rect{w: 1.0, h: 2.0} -> 1\n    _ -> 3\n  end\nend",
		"a guarded arm":                "fn f(n: Int) -> Int\n  case n\n    1 -> 0\n    ^1 when n > 0 -> 1\n    _ -> 2\n  end\nend",
		"a tuple of subjects":          "fn f(a: Int, b: Option<Int>) -> Int\n  case (a, b)\n    (_, Some(_)) -> 0\n    (1, None) -> 1\n    ^(1, _) -> 2\n    (_, None) -> 3\n  end\nend",
		"a nested tuple":               "fn f(o: Option<(Int, Int)>) -> Int\n  case o\n    Some((_, _)) -> 0\n    ^Some((1, _)) -> 1\n    None -> 2\n  end\nend",
		"a struct":                     "fn f(p: Point) -> Int\n  case p\n    {x: 1, y:} -> y\n    ^{x: 1, y: 2} -> 0\n    {x:, y: _} -> x\n  end\nend",
		"a distinct type":              "fn f(m: Meters) -> Int\n  case m\n    Meters(n) -> n\n    ^Meters(0) -> 1\n  end\nend",
		"a string twice":               "fn f(s: String) -> Int\n  case s\n    \"a\" -> 0\n    ^\"a\" -> 1\n    _ -> 2\n  end\nend",
		"a string after its prefix":    "fn f(s: String) -> Int\n  case s\n    \"/u/\" + _x -> 0\n    ^\"/u/me\" -> 1\n    ^\"/u/a/\" + _x -> 2\n    _ -> 3\n  end\nend",
		"a codepoint twice":            "fn f(c: Codepoint) -> Int\n  case c\n    'a' -> 0\n    ^'a' -> 1\n    _ -> 2\n  end\nend",
		"a Float by value":             "fn f(x: Float) -> Int\n  case x\n    1 -> 0\n    ^1.0 -> 1\n    0.0 -> 2\n    ^-0.0 -> 3\n    _ -> 4\n  end\nend",
		"a Decimal by value":           "fn f(x: Decimal) -> Int\n  case x\n    1.5 -> 0\n    ^1.50d -> 1\n    _ -> 2\n  end\nend",
		"a Byte":                       "fn f(x: Byte) -> Int\n  case x\n    0x0A -> 0\n    ^10 -> 1\n    _ -> 2\n  end\nend",
		"a list by length":             "fn f(xs: List<Int>) -> Int\n  case xs\n    [] -> 0\n    [_, ..] -> 1\n    ^[1, 2] -> 2\n  end\nend",
		"a list the arms cover at one": "fn f(xs: List<Bool>) -> Int\n  case xs\n    [True, ..] -> 0\n    [False, ..] -> 1\n    ^[_, _] -> 2\n    [] -> 3\n  end\nend",
		"Unit":                         "fn f(r: Result<Unit, Int>) -> Int\n  case r\n    Ok(Unit) -> 0\n    ^Ok(_) -> 1\n    Err(e) -> e\n  end\nend",
		"under a subtype's rule":       "fn f(n: Int) -> Int\n  case n\n    4 -> 0\n    ^Even(4) -> 1\n    _ -> 2\n  end\nend",
		"a piped case":                 "fn f(n: Int) -> Int\n  n\n  |> case\n    _ -> 0\n    ^1 -> 1\n  end\nend",
		"the binding's own pattern":    "fn f(o: Option<Int>) -> Int\n  Some(n) = o else\n    ^Some(0) -> 1\n    None -> 2\n  end\n  n\nend",
		"an else arm":                  "fn f(o: Option<Int>) -> Int\n  Some(n) = o else\n    None -> 2\n    ^_ -> 3\n  end\n  n\nend",
	} {
		t.Run(name, func(t *testing.T) {
			for _, e := range deadArms(t, body) {
				if want := "this arm never runs: the patterns above already match every value it matches"; e.Message != want {
					t.Errorf("message %q, want %q", e.Message, want)
				}
			}
		})
	}
}

func TestUnreachableArm_AnAlternativeIsRefused(t *testing.T) {
	for name, body := range map[string]string{
		"after an arm":                    "fn f(n: Int) -> Int\n  case n\n    1 -> 0\n    ^1 or 2 -> 1\n    _ -> 2\n  end\nend",
		"after an alternative":            "fn f(n: Int) -> Int\n  case n\n    1 or 2 or ^1 -> 1\n    _ -> 2\n  end\nend",
		"nested, after an arm":            "fn f(o: Option<Int>) -> Int\n  case o\n    Some(1) -> 0\n    Some(2 or ^1) -> 1\n    _ -> 2\n  end\nend",
		"one column, whichever the other": "fn f(a: Bool, n: Int) -> Int\n  case (a, n)\n    (True, 1) -> 0\n    (False, 1) -> 1\n    (_, ^1 or 2) -> 2\n    _ -> 3\n  end\nend",
		"in an arm with a guard":          "fn f(n: Int) -> Int\n  case n\n    1 or ^1 when n > 0 -> 1\n    _ -> 2\n  end\nend",
		"in a pattern if":                 "fn f(o: Option<Int>) -> Int\n  if Some(1 or ^1) = o then 1 else 2\nend",
		"in a map pattern's value":        "fn f(m: Map<String, Int>) -> Int\n  case m\n    {\"k\" => 1 or ^1} -> 1\n    _ -> 2\n  end\nend",
		"in a parameter":                  "fn f((_, _) or ^(1, _): (Int, Int)) -> Int\n  1\nend",
	} {
		t.Run(name, func(t *testing.T) {
			for _, e := range deadArms(t, body) {
				if want := "this alternative never matches: the patterns before it already match every value it matches"; e.Message != want {
					t.Errorf("message %q, want %q", e.Message, want)
				}
			}
		})
	}
}

// Nothing here is shown to be dead, so nothing is reported.
func TestUnreachableArm_Accepted(t *testing.T) {
	for name, body := range map[string]string{
		"after a guarded arm":               "fn f(n: Int) -> Int\n  case n\n    1 when n > 0 -> 0\n    1 -> 1\n    _ when n > 5 -> 2\n    2 -> 3\n    _ -> 4\n  end\nend",
		"_ after some variants":             "fn f(s: Shape) -> Int\n  case s\n    .Circle(_) -> 0\n    .Empty -> 2\n    _ -> 3\n  end\nend",
		"_ after literals":                  "fn f(s: String) -> Int\n  case s\n    \"a\" -> 0\n    \"b\" -> 1\n    \"a\" + _x -> 2\n    _ -> 3\n  end\nend",
		"a shorter prefix":                  "fn f(s: String) -> Int\n  case s\n    \"/a/b\" + _x -> 0\n    \"/a/\" + _x -> 1\n    _ -> 3\n  end\nend",
		"a subtype's rule twice":            "fn f(n: Int) -> Int\n  case n\n    Even(_) -> 0\n    Even(_) -> 1\n    Small(_) -> 2\n    4 -> 3\n    _ -> 4\n  end\nend",
		"a map pattern twice":               "fn f(m: Map<String, Int>) -> Int\n  case m\n    {\"k\" => v} -> v\n    {\"k\" => _} -> 1\n    _ -> 2\n  end\nend",
		"a set pattern twice":               "fn f(s: Set<Int>) -> Int\n  case s\n    [1, ..] -> 1\n    [1, ..] -> 2\n    _ -> 3\n  end\nend",
		"tuples that overlap":               "fn f(a: Option<Int>, b: Option<Int>) -> Int\n  case (a, b)\n    (Some(x), _) -> x\n    (_, Some(y)) -> y\n    (None, _) -> 0\n  end\nend",
		"alternatives that overlap":         "fn f((0, x) or (x, _): (Int, Int)) -> Int\n  x\nend",
		"a list the arms leave a length":    "fn f(xs: List<Int>) -> Int\n  case xs\n    [] -> 0\n    [_] -> 1\n    [_, _] -> 2\n    [_, ..] -> 3\n  end\nend",
		"conditions":                        "fn f(n: Int) -> Int\n  case\n    n > 1 -> 0\n    n > 1 -> 1\n    _ -> 2\n  end\nend",
		"a rest another pattern tests":      "fn f(xs: List<Int>) -> Int\n  case xs\n    [1, ..([] or [2, ..])] -> 0\n    [1, ..] -> 1\n    _ -> 2\n  end\nend",
		"an alternative an arm covers half": "fn f(a: Bool, n: Int) -> Int\n  case (a, n)\n    (True, 1) -> 0\n    (_, 1 or 2) -> 2\n    _ -> 3\n  end\nend",
	} {
		t.Run(name, func(t *testing.T) { deadArms(t, body) })
	}
}

// The error points at the pattern that matches the arm's every value when
// one does, and at none when several do it together.
func TestUnreachableArm_PointsAtThePatternThatCoversIt(t *testing.T) {
	one := deadArms(t, "fn f(n: Int) -> Int\n  case n\n    1 -> 0\n    2 -> 0\n    ^2 -> 1\n    _ -> 2\n  end\nend")
	if len(one) != 1 || len(one[0].Related) != 1 || one[0].Related[0].Line != one[0].Line-1 {
		t.Errorf("want the arm on the line above as the related location, got %+v", one)
	}
	several := deadArms(t, "fn f(b: Bool) -> Int\n  case b\n    True -> 0\n    False -> 1\n    ^_ -> 2\n  end\nend")
	if len(several) != 1 || len(several[0].Related) != 0 {
		t.Errorf("want no related location, got %+v", several)
	}
}

// A pattern with an error of its own is not held against the arms below it,
// and is not itself called dead.
func TestUnreachableArm_APatternInErrorCoversNothing(t *testing.T) {
	for name, tc := range map[string]struct{ body, want string }{
		"a type error":       {"fn f(n: Int) -> Int\n  case n\n    (_, _) -> 0\n    1 -> 1\n    _ -> 2\n  end\nend", "tuple"},
		"an unknown variant": {"fn f(o: Option<Int>) -> Int\n  case o\n    Some(_) -> 0\n    None -> 1\n    .Nope(_) -> 2\n  end\nend", "variant Nope not found"},
		"an else never run":  {"fn f(p: Point) -> Int\n  {x:, y: _} = p else\n    _ -> return 0\n  end\n  x\nend", "this pattern always matches"},
		"a once's name":      {"once limit: Int = 4\nfn f(n: Int) -> Int\n  case n\n    limit -> 0\n    _ -> 1\n  end\nend", "`limit` is a `once`"},
	} {
		t.Run(name, func(t *testing.T) {
			fa, errs := checkSourceWithStdlib(deadArmDecls + tc.body)
			errs = append(errs, fa.TypeErrors...)
			found := false
			for _, e := range errs {
				if e.Code == analysis.UnreachableArmCode {
					t.Errorf("also reported as dead: %d:%d %s", e.Line, e.Col, e.Message)
				}
				found = found || strings.Contains(e.Message, tc.want)
			}
			if !found {
				t.Fatalf("the front end admits this; want an error with %q, got %v", tc.want, errs)
			}
		})
	}
}
