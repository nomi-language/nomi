package analysis_test

import (
	"testing"
)

const pipeNamedHoleDecls = `fn tag(a: Int, w: String) -> String {
  "${a}:${w}"
}

fn spaced(a: Int = 1, b: Int = 2, w: String) -> String {
  "${a}/${b}/${w}"
}

fn copies<T>(n: Int, item: T) -> List<T> {
  if n > 1 { [item, item] } else { [item] }
}

fn halve(by: Int, n: Int) -> Result<Int, String> {
  if n % by == 0 { Ok(n / by) } else { Err("odd") }
}

`

// A pipe fills a named `&1` with the piped value, as it fills a positional
// one, and the stage's type is its callee's result. The annotations hold
// each stage to that type.
func TestPipeNamedHole_FillsTheNamedArgument(t *testing.T) {
	src := pipeNamedHoleDecls + `fn run() -> Result<Int, String> {
  n = 8 |> try halve(by: 2, n: &1)
  Ok(n)
}

fn main() {
  a: String = "x" |> tag(1, w: &1)
  b: String = "y" |> tag(w: &1, a: 2)
  c: String = "z" |> spaced(w: &1)
  d: String = "q" |> spaced(5, w: &1)
  e: String = "3" |> String.pad_start(width: 6, s: &1)
  f: List<String> = "s" |> copies(n: 2, item: &1)
  g: String = 7 |> Display.to_string(value: &1)
  h: Int = 8 |> halve(by: 2, n: &1) |> Result.with_default(0)
  _ = #(a, b, c, d, e, f, g, h, run())
}
`
	_, errs := checkSourceWithStdlib(src)
	for _, e := range errs {
		t.Errorf("%d:%d %s", e.Line, e.Col, diagText(e))
	}
}

// A stage may name more than one slot with `&1`, positional or named, and
// the piped value fills each. Every slot is checked against the piped
// value, so a slot that does not take it is the error at its `&1`, naming
// it. Each case is still rejected.
func TestPipeNamedHole_EveryHoleTakesThePipedValue(t *testing.T) {
	ok := pipeNamedHoleDecls + `fn add(a: Int, b: Int) -> Int {
  a + b
}

fn main() {
  a: Int = 1 |> add(&1, b: &1)
  b: Int = 1 |> add(a: &1, b: &1)
  _ = #(a, b)
}
`
	_, errs := checkSourceWithStdlib(ok)
	for _, e := range errs {
		t.Errorf("%d:%d %s", e.Line, e.Col, diagText(e))
	}
	for _, tc := range []struct{ name, stage, want string }{
		{"positional then named", `tag(&1, w: &1)`,
			"`tag` takes a String as `w`, but the pipe passes an Int\n" +
				"help: Int implements Display; add `|> Display.to_string()` before this stage"},
		{"two named", `tag(a: &1, w: &1)`,
			"`tag` takes a String as `w`, but the pipe passes an Int\n" +
				"help: Int implements Display; add `|> Display.to_string()` before this stage"},
		{"two positional", `tag(&1, &1)`,
			"`tag` takes a String as its second argument, but the pipe passes an Int\n" +
				"help: Int implements Display; add `|> Display.to_string()` before this stage"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := pipeNamedHoleDecls + "fn main() {\n  _ = 1 |> " + tc.stage + "\n}\n"
			_, errs := checkSourceWithStdlib(src)
			if len(errs) == 0 {
				t.Fatalf("the front end accepts an Int piped into a String slot")
			}
			expectDiagAt(t, src, errs, tc.want, "&1")
		})
	}
}

// A named `&1` in a call that is not a pipe stage is still a partial
// application.
func TestPipeNamedHole_OutsideAPipeIsAPartial(t *testing.T) {
	src := pipeNamedHoleDecls + `fn main() {
  p: (String) -> String = tag(1, w: &1)
  _ = p("ok")
}
`
	_, errs := checkSourceWithStdlib(src)
	for _, e := range errs {
		t.Errorf("%d:%d %s", e.Line, e.Col, diagText(e))
	}
}
