package analysis_test

import (
	"strings"
	"testing"
)

// A function's defaults apply to a call by name, and to the function named as
// a value where a function type with fewer parameters is expected: the value
// is then the shorter function, whose call fills the rest. Anywhere else the
// value has every parameter, and a call through it passes every argument.

const funcValueDefaultsDecls = `
fn parse(s: String, strict: Bool = False) -> Option<Int>
  if strict then None else String.to_int(s)
end

fn apply(f: (String) -> Option<Int>, s: String) -> Option<Int>
  f(s)
end

fn two(a: String, b: Int) -> Int
  String.length(a) + b
end

fn three(a: String, b: Int, strict: Bool = False) -> Int
  if strict then 0 else String.length(a) + b
end

fn seed(n: Int = 1) -> Int
  n
end
`

func TestFuncValueDefaults_FillWhereFewerParametersAreExpected(t *testing.T) {
	for _, stmt := range []string{
		`_ = Option.map(Some("1"), parse)`,
		`_ = Iter.map(["1"], parse)`,
		`_ = ["1"] |> Iter.map(parse)`,
		`f: (String) -> Option<Int> = parse` + "\n  _ = f(\"1\")",
		`_ = apply(parse, "1")`,
		`_ = apply(f: parse, s: "1")`,
		`_ = parse |> apply("1")`,
		`f: (String, Int) -> Int = three` + "\n  _ = f(\"a\", 1)",
		`f: () -> Int = seed` + "\n  _ = f()",
		`_ = [["a"], ["b", "c"]] |> Iter.map(String.join)`,
		`_ = Result.map(Ok(["a"]), String.join)`,
	} {
		t.Run(stmt, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + "\nfn main()\n  " + stmt + "\nend\n")
			expectNoStdlibErrors(t, errs)
		})
	}
}

// The parameters a shorter type leaves out must all have defaults, and only
// the function's name fills them, not a local copy of it: both are
// mismatches, at an argument and at a pipe's head alike. The hint names the
// capture to write.
func TestFuncValueDefaults_RejectedWhereADefaultCannotFill(t *testing.T) {
	const copied = "g = parse\n  _ = g |> apply(\"1\")"
	for _, tc := range []struct{ stmt, want string }{
		{`_ = Iter.map(["1"], two)`, "argument 2: expected (String) -> U, got (String, Int) -> Int"},
		{"g = parse\n  _ = apply(g, \"1\")", "argument 1: expected (String) -> Option<Int>, got (String, Bool) -> Option<Int>"},
		{copied, "`apply` takes (String) -> Option<Int> as its first argument, but the pipe passes (String, Bool) -> Option<Int>"},
		{"_ = two |> apply(\"1\")", "`apply` takes (String) -> Option<Int> as its first argument, but the pipe passes (String, Int) -> Int"},
	} {
		t.Run(tc.stmt, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + "\nfn main()\n  " + tc.stmt + "\nend\n")
			expectStdlibError(t, errs, tc.want)
		})
	}
	_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + "\nfn main()\n  " + copied + "\nend\n")
	found := false
	for _, e := range errs {
		if strings.Contains(diagText(e), "help: a function value takes its defaults only where its shorter type is expected, so pass a capture that calls it: &g(&1)") {
			found = true
		}
	}
	if !found {
		t.Errorf("the pipe head's mismatch does not suggest the capture")
	}
}

// Where a function of no parameters is expected, the capture the help writes
// has no `&N`, and that capture is accepted.
func TestFuncValueDefaults_TheHintWritesACaptureOfNoParameters(t *testing.T) {
	const run = "\nfn run(f: () -> Int) -> Int\n  f()\nend\n"
	_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + run + "\nfn main()\n  g = seed\n  _ = run(g)\nend\n")
	const want = "help: a function value takes its defaults only where its shorter type is expected, so pass a capture that calls it: &g()"
	var msgs []string
	found := false
	for _, e := range errs {
		msgs = append(msgs, diagText(e))
		found = found || strings.Contains(diagText(e), want)
	}
	if !found {
		t.Fatalf("errors = %q, want one with %q", msgs, want)
	}
	_, errs = checkSourceWithStdlib(funcValueDefaultsDecls + run + "\nfn main()\n  g = seed\n  _ = run(&g())\nend\n")
	expectNoStdlibErrors(t, errs)
}

func TestFuncValueDefaults_AcceptedThroughALambdaOrAPartial(t *testing.T) {
	_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + `
fn main()
  a: Option<Option<Int>> = Option.map(Some("1"), fn s -> parse(s))
  b: List<Option<Int>> = Iter.map(["1"], &parse(&1)) |> Iter.to_list()
  c: List<Option<Int>> = Iter.map(["1"], &parse(&1, strict: True)) |> Iter.to_list()
  f: (String) -> Option<Int> = fn s -> parse(s)
  g: (String, Bool) -> Option<Int> = parse
  _ = (a, b, c, f("1"), g("1", True), apply(&parse(&1), "2"), parse("3"))
end
`)
	expectNoStdlibErrors(t, errs)
}

// A function's defaults belong to its name and the local names that copy it,
// as a lambda's belong to the name it is bound to. A value reached any other
// way is called with every argument: through an annotated binding,
// parentheses, a parameter, a field, a list element, a `once` or a generic
// function.
func TestFuncValueDefaults_ACallThroughTheValuePassesEveryArgument(t *testing.T) {
	for _, tc := range []struct{ body, want string }{
		{"g: (String, Bool) -> Option<Int> = parse\n  _ = g(\"1\")", "expected 2 arguments, got 1"},
		{"fs = [parse]\n  _ = Iter.map(fs, fn f -> f(\"1\")) |> Iter.to_list()", "expected 2 arguments, got 1"},
		{"_ = held(\"1\")", "expected 2 arguments, got 1"},
		{"_ = (parse)(\"1\")", "expected 2 arguments, got 1"},
		{"_ = \"1\" |> (parse)()", "expected 2 arguments, got 1 (counting the piped value)"},
		{"_ = pass(parse)(\"1\")", "expected 2 arguments, got 1"},
		{"b = Holder{f: parse}\n  _ = b.f(\"1\")", "expected 2 arguments, got 1"},
		{"_ = through(parse)", "expected 2 arguments, got 1 (counting the piped value)"},
		// A function value's parameters have no names.
		{"g = parse\n  _ = g(s: \"1\", strict: True)", "no parameter named 's'"},
	} {
		t.Run(tc.body, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + `
fn pass<T>(x: T) -> T
  x
end

struct Holder
  f: (String, Bool) -> Option<Int>
end

once held = parse

fn through(f: (String, Bool) -> Option<Int>) -> Option<Int>
  "1" |> f()
end

fn main()
  ` + tc.body + `
end
`)
			expectStdlibError(t, errs, tc.want)
		})
	}
}

// A direct call fills the defaults, and so does a call through a local name
// that copies a function, a lambda or a partial application: `g = parse` and
// `h = fn x = 1 -> x` both name a function, and their copies keep its
// defaults, owner functions and nested functions included.
func TestFuncValueDefaults_ADirectCallALambdaAndAPartialKeepTheirDefaults(t *testing.T) {
	_, errs := checkSourceWithStdlib(funcValueDefaultsDecls + `
fn main()
  a = parse("1")
  b = "1" |> parse()
  h = fn x = 1 -> x
  k = &parse(&1)
  g = parse
  g2 = g
  p = Parsing.parse
  fn local(n: Int, m: Int = 5) -> Int
    n * m
  end
  l = local
  c = fn s: String -> g(s)
  _ = (a, b, h(), h(2), k("1"), k(s: "1"), g("1", True), "1" |> g(True), g("1"), "1" |> g(), g2("1"), p("1"), l(3), c("1"))
end

struct Parsing
  n: Int

  fn parse(s: String, strict: Bool = False) -> Option<Int>
    if strict then None else String.to_int(s)
  end
end
`)
	expectNoStdlibErrors(t, errs)
}
