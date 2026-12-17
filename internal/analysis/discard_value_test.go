package analysis_test

import (
	"strings"
	"testing"
)

const discardValueMsg = "`_` is a discard name, not a value"

const discardDecls = `struct Point
    x: Int
    y: Int
end

enum E
    A
    B
end

fn add(a: Int, b: Int) -> Int
    a + b
end

fn connect(host: String, port: Int = 80) -> String
    "${host}:${port}"
end

`

// `_` is a discard name: read as a value anywhere it is an error.
func TestDiscard_ReadAsAValueIsRejected(t *testing.T) {
	for name, body := range map[string]string{
		"case arm body":         "fn f(e: E) -> Int\n    case e\n        .A -> _\n        .B -> 1\n    end\nend\n",
		"function body":         "fn f() -> Int\n    _\nend\n",
		"binding value":         "fn f() -> Int\n    x = _\n    x\nend\n",
		"list element":          "fn f() -> List<Int>\n    [1, _]\nend\n",
		"lambda body":           "fn f() -> (Int) -> Int\n    fn _n: Int -> _\nend\n",
		"if branch":             "fn f(b: Bool) -> Int\n    if b then _ else 2\nend\n",
		"parenthesized operand": "fn f() -> (Int) -> Int\n    (_) + 1\nend\n",
		"string interpolation":  "fn f() -> (Int) -> String\n    \"${_}\"\nend\n",
		"set element":           "fn f() -> (Int) -> Set<Int>\n    Set[_]\nend\n",
		"vector element":        "fn f() -> (Int) -> Vector<Int>\n    Vector[_]\nend\n",
		"map value":             "fn f() -> (Int) -> Map<String, Int>\n    {\"k\" => _}\nend\n",
		"struct spread":         "fn f(p: Point) -> Point\n    {.._, x: 1}\nend\n",
		"pipe operand":          "fn f() -> (Int) -> Int\n    _ |> add(1)\nend\n",
		"operator operand":      "fn f() -> (Int) -> Bool\n    _ > 2\nend\n",
		"struct field":          "fn f() -> (Int) -> Point\n    Point{x: _, y: 0}\nend\n",
	} {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(discardDecls + body)
			var msgs []string
			for _, e := range errs {
				msgs = append(msgs, diagText(e))
				// A typed hole's help may follow (holes.go).
				if strings.HasPrefix(diagText(e), discardValueMsg) {
					return
				}
			}
			t.Fatalf("errors = %q, want one to be %q", msgs, discardValueMsg)
		})
	}
}

// A `_` written as a call's argument, as another language's partial
// application writes it, is the error once per call, and its help writes
// the call as a lambda of its `_`s; a pipe stage's is a `then` stage, whose
// lambda takes the piped value at each `_`.
func TestDiscard_AnArgumentsHelpWritesALambda(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a partial application", "fn f() -> (Int) -> Int\n    add(1, _)\nend\n",
			"`_` is a discard name, not a value\nhelp: for a function of the missing arguments, write a lambda: `fn x -> add(1, x)`"},
		{"two arguments", "fn f() -> (String, Int) -> String\n    connect(_, port: _)\nend\n",
			"`_` is a discard name, not a value\nhelp: for a function of the missing arguments, write a lambda: `fn a, b -> connect(a, port: b)`"},
		{"a variant constructor", "fn f() -> (Int) -> Option<Int>\n    Some(_)\nend\n",
			"`_` is a discard name, not a value\nhelp: for a function of the missing arguments, write a lambda: `fn x -> Some(x)`"},
		{"a pipe stage", "fn f() -> Int\n    10 |> add(100, _)\nend\n",
			"`_` is a discard name, not a value\nhelp: a pipe fills the first argument; write `|> then fn x -> add(100, x)`"},
		{"a pipe stage with two", "fn f() -> Int\n    10 |> add(_, _)\nend\n",
			"`_` is a discard name, not a value\nhelp: a pipe fills the first argument; write `|> then fn x -> add(x, x)`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(discardDecls + tc.body)
			var msgs []string
			hits := 0
			for _, e := range errs {
				msgs = append(msgs, diagText(e))
				// A typed hole's help may follow (holes.go).
				if diagText(e) == tc.want || strings.HasPrefix(diagText(e), tc.want+"\nhelp: as a hole") {
					hits++
				}
			}
			if hits != 1 {
				t.Fatalf("errors = %q, want exactly one %q", msgs, tc.want)
			}
		})
	}
}

// Every legal `_`: a discard in each pattern and parameter position, beside
// lambdas that take the place of a call's missing arguments.
func TestDiscard_LegalPositionsAreAccepted(t *testing.T) {
	for name, body := range map[string]string{
		"a missing argument":       "fn f() -> Int\n    inc = fn x: Int -> add(1, x)\n    inc(2)\nend\n",
		"a missing named argument": "fn f() -> Int\n    inc = fn x: Int -> add(a: 1, b: x)\n    inc(2)\nend\n",
		"a variant constructor":    "fn f() -> Option<Int>\n    wrap: (Int) -> Option<Int> = Some\n    wrap(1)\nend\n",
		"a then stage":             "fn f() -> Int\n    10 |> then fn x -> add(100, x)\nend\n",
		"a then stage, twice":      "fn f() -> Int\n    10 |> then fn x -> add(x, x)\nend\n",
		"discard binding":          "fn f() -> Int\n    _ = add(1, 2)\n    3\nend\n",
		"discard parameter":        "fn f(_: Int) -> Int\n    1\nend\n",
		"named discard parameter":  "fn f(_n: Int) -> Int\n    1\nend\n",
		"lambda discard param":     "fn f() -> Int\n    g = fn _: Int -> 3\n    g(0)\nend\n",
		"lambda tuple param":       "fn f() -> List<Int>\n    [(1, 2)] |> Iter.map(fn (_, v) -> v) |> Iter.to_list()\nend\n",
		"tuple pattern":            "fn f() -> Int\n    (a, _) = (1, 2)\n    a\nend\n",
		"struct pattern":           "fn f(p: Point) -> Int\n    Point{x:, y: _} = p\n    x\nend\n",
		"list pattern":             "fn f(xs: List<Int>) -> Int\n    case xs\n        [_, b, ..] -> b\n        _ -> 0\n    end\nend\n",
		"case wildcard":            "fn f(e: E) -> Int\n    case e\n        .A -> 1\n        _ -> 2\n    end\nend\n",
		"variant pattern":          "fn f(m: Option<Int>) -> Int\n    case m\n        Some(_) -> 1\n        None -> 0\n    end\nend\n",
		"binding else":             "fn f(m: Option<Int>) -> Int\n    Some(_) = m else\n        return 0\n    end\n    1\nend\n",
		"subject-less catch-all":   "fn f(n: Int) -> Int\n    case\n        n > 3 -> 1\n        _ -> 2\n    end\nend\n",
		"numeric separator":        "fn f() -> Int\n    1_000\nend\n",
	} {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(discardDecls + body)
			for _, e := range errs {
				t.Errorf("unexpected error %q", diagText(e))
			}
		})
	}
}
