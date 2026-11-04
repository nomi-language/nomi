package analysis_test

import "testing"

// A pipe's head is checked against the stage's first parameter, as the
// direct call's first argument is, so `x |> f(a)` accepts what `f(x, a)`
// accepts (spec §8 *Pipes*).
func TestPipeHead_IsCheckedAsTheStagesFirstArgument(t *testing.T) {
	const decls = `fn number(i: Int) -> Int {
    i
}

fn word(i: Int) -> String {
    "w${i}"
}

fn show(fs: List<(Int) -> Display>) -> String {
    fs |> Iter.map(fn f -> Display.to_string(f(1))) |> String.join(",")
}

fn show_with(fs: List<(Int) -> Display>, sep: String) -> String {
    fs |> Iter.map(fn f -> Display.to_string(f(1))) |> String.join(sep)
}

fn apply(f: (Int) -> Int, x: Int) -> Int {
    f(x)
}

fn total(xs: List<Int>) -> Int {
    Iter.reduce(xs, 0, fn a, b -> a + b)
}

fn low(b: Byte) -> Int {
    Byte.to_int(b)
}

`
	for name, body := range map[string]string{
		"direct":                       `fn f() -> String { show([number, word]) }`,
		"pipe":                         `fn f() -> String { [number, word] |> show() }`,
		"pipe with more arguments":     `fn f() -> String { [number, word] |> show_with(";") }`,
		"pipe with a named argument":   `fn f() -> String { [number, word] |> show_with(sep: ";") }`,
		"then capture":                 `fn f() -> String { [number, word] |> then &show(&1) }`,
		"then capture at a later slot": `fn f() -> String { ";" |> then &show_with([number, word], &1) }`,
		"lambda head":                  `fn f() -> Int { (fn x -> x + 1) |> apply(2) }`,
		"capture head":                 `fn f() -> Int { &(&1 * 3) |> apply(2) }`,
		"empty list head":              `fn f() -> Int { [] |> total() }`,
		"byte literal head":            `fn f() -> Int { 7 |> low() }`,
	} {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + body + "\n")
			expectNoErrorsT(t, errs)
		})
	}
}

// A bound value converts at a pipe's head as it does at the call's first
// argument (spec §5 *Type argument conversion*): a `List<(Int) -> Int>` is a
// `List<(Int) -> Display>`, since each function already returns a Display.
func TestPipeHead_ABoundValueConvertsAsTheArgumentDoes(t *testing.T) {
	const decls = `fn number(i: Int) -> Int {
    i
}

fn show(fs: List<(Int) -> Display>) -> String {
    fs |> Iter.map(fn f -> Display.to_string(f(1))) |> String.join(",")
}

`
	for name, body := range map[string]string{
		"direct": `fn f() -> String {
    ints = [number]
    show(ints)
}
`,
		"pipe": `fn f() -> String {
    ints = [number]
    ints |> show()
}
`,
	} {
		t.Run(name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(decls + body)
			expectNoErrorsT(t, errs)
		})
	}
}

// A partial capture of an interface's function whose result names the
// interface's type parameter is a function of its open slot: where a
// `(Gets<String>) -> String` is expected, T is String, not that function.
func TestPartialCapture_OfAnInterfaceFunctionMeetsTheExpectedFunction(t *testing.T) {
	const src = `interface Gets<T> {
    fn got(value: self) -> T
}

struct Box {
    s: String
}

impl Gets<String> for Box {
    fn got(b: Box) -> String {
        b.s
    }
}

impl Gets<Int> for Box {
    fn got(b: Box) -> Int {
        String.length(b.s)
    }
}

fn f(texts: List<Gets<String>>) -> String {
    String.join(Iter.map(texts, &Gets.got(&1)), ",")
}
`
	_, errs := checkSourceWithStdlib(src)
	expectNoErrorsT(t, errs)
}
