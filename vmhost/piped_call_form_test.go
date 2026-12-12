package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A literal piped into the call form of a subtype or of a type with a rule
// is the literal the call form takes (spec §8 *Pipes*): it is checked
// against the rule when the program is compiled and the program runs, by the
// type's own name and through an enum that embeds it.
func TestPipe_ALiteralPipedIntoACallFormIsCheckedAndRuns(t *testing.T) {
	const decls = `type Few List<Int>
    when fn xs -> List.length(xs) < 3
end

type Percent Int
    when fn n -> n <= 100
end

type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

type Tiny<T> Short<T>
    when fn Short(xs) -> List.length(xs) < 2
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

struct Point
    x: Int
    y: Int
end

subtype Right Point
    when fn p -> p.x >= 0
end

enum Held
    embeds Few
    embeds Percent
end

`
	const sound = `fn main()
    [1] |> Few() |> dbg
    [] |> Few() |> dbg
    Short["a"] |> Tiny() |> dbg
    ["b"] |> Tiny() |> dbg
    [1.5] |> Short<Float>() |> dbg
    (1, 2) |> Asc() |> dbg
    [1, 2] |> Pair() |> dbg
    {x: 1, y: 2} |> Right() |> dbg
    [2] |> Held.Few() |> dbg
    50 |> Held.Percent() |> dbg
    h: Held = [3] |> Held.Few()
    dbg h
    p: Option<Pair> = Some([4, 5] |> Pair())
    dbg p
end
`
	p, err := LoadSource("main", decls+sound)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 40: [1] |> Few() = Few([1])`,
		`dbg line 41: [] |> Few() = Few([])`,
		`dbg line 42: Short["a"] |> Tiny() = Tiny(Short(["a"]))`,
		`dbg line 43: ["b"] |> Tiny() = Tiny(Short(["b"]))`,
		`dbg line 44: [1.5] |> Short<Float>() = Short([1.5])`,
		`dbg line 45: (1, 2) |> Asc() = (1, 2)`,
		`dbg line 46: [1, 2] |> Pair() = [1, 2]`,
		`dbg line 47: {x: 1, y: 2} |> Right() = Point{x: 1, y: 2}`,
		`dbg line 48: [2] |> Held.Few() = Few([2])`,
		`dbg line 49: 50 |> Held.Percent() = Percent(50)`,
		`dbg line 51: h = Few([3])`,
		`dbg line 53: p = Some([4, 5])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, body, want string }{
		{"a list that breaks a validated type's rule", "[1, 2, 3] |> Few() |> dbg",
			"this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"through an enum that embeds the type", "[1, 2, 3] |> Held.Few() |> dbg",
			"this Few literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
		{"a number through an enum that embeds the type", "150 |> Held.Percent() |> dbg",
			"150 is not a Percent: `fn n -> n <= 100` is false"},
		{"a tuple that breaks a subtype's rule", "(2, 1) |> Asc() |> dbg",
			"this Asc literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a list that breaks a subtype's rule", "[1] |> Pair() |> dbg",
			"this Pair literal breaks its rule: `fn xs -> List.length(xs) == 2` is false"},
		{"the inner type's rule under a type over it", `["a", "b", "c", "d"] |> Tiny() |> dbg`,
			"this Tiny<String> literal breaks the rule of Short<String>: Tiny<String> wraps Short<String>, and its rule `fn xs -> List.length(xs) < 4` is false"},
		{"a computed list", "xs = [1]\n    xs |> Few() |> dbg",
			"Few(...) takes a literal: Few is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
		{"a computed tuple", "t = (1, 2)\n    t |> Asc() |> dbg",
			"Asc() takes a literal: Asc is a subtype, and a (Int, Int) computed when the program runs may not satisfy its rule"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    "+tc.body+"\nend\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

// A record piped into a validated struct's call form is the record the call
// form takes: a literal is checked against the rule when the program is
// compiled, by the struct's name and through an enum that embeds it, and a
// record computed when the program runs is refused, so no Span that breaks
// the rule is built.
func TestPipe_ARecordPipedIntoAValidatedStructIsChecked(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

enum Amount
    embeds Span
    Zero
end

`
	const sound = `fn main()
    {low: 1, high: 3} |> Span() |> dbg
    {low: 2, high: 2} |> Amount.Span() |> dbg
    a: Amount = {low: 1, high: 4} |> Span()
    dbg a
end
`
	p, err := LoadSource("main", decls+sound)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 13: {low: 1, high: 3} |> Span() = Span{low: 1, high: 3}`,
		`dbg line 14: {low: 2, high: 2} |> Amount.Span() = Span{low: 2, high: 2}`,
		`dbg line 16: a = Span{low: 1, high: 4}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	const breaks = "this Span literal breaks its rule: `fn span -> span.low <= span.high` is false"
	const computed = ": Span is a validated struct, and a record computed when the program runs may not satisfy its rule"
	for _, tc := range []struct{ name, prefix, piped, want string }{
		{"a literal that breaks the rule", "dbg Span({low: 3, high: 1})", "{low: 3, high: 1} |> Span() |> dbg", breaks},
		{"through an enum that embeds the struct", "dbg Amount.Span({low: 3, high: 1})", "{low: 3, high: 1} |> Amount.Span() |> dbg", breaks},
		{"a computed record", "r = {low: 3, high: 1}\n    dbg Span(r)", "r = {low: 3, high: 1}\n    r |> Span() |> dbg",
			"Span(...) takes a literal" + computed},
		{"a computed record through an enum", "r = {low: 3, high: 1}\n    dbg Amount.Span(r)", "r = {low: 3, high: 1}\n    r |> Amount.Span() |> dbg",
			"Amount.Span(...) takes a literal" + computed},
		{"a value that is no record", "dbg Span(5)", "5 |> Span() |> dbg", "Span expects an anonymous struct literal {...} matching its fields, got Int"},
		{"a value that is no record, through an enum", "dbg Amount.Span(5)", "5 |> Amount.Span() |> dbg", "Amount.Span expects an anonymous struct literal {...} matching its fields, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			for _, body := range []string{tc.prefix, tc.piped} {
				ds := literalDiagnostics(t, decls+"fn main()\n    "+body+"\nend\n")
				if len(ds) != 1 || ds[0].Message != tc.want {
					t.Errorf("`%s`: diagnostics = %v, want one reading %q", body, ds, tc.want)
				}
			}
		})
	}
}

// A record piped into the call form of a struct with no rule is the call
// form's argument, so it runs as the prefix call does: a field's default is
// filled, a field's lambda is typed from the struct, and a generic struct
// is built at the instance its position or its type arguments name.
func TestPipe_ARecordPipedIntoAStructRunsAsThePrefixCall(t *testing.T) {
	const src = `struct Point
    x: Int
    y: Int = 0
end

struct Handler
    run: (Int) -> Int
end

struct Box<T>
    v: T
end

fn main()
    {x: 1} |> Point() |> dbg
    r = {x: 3, y: 4}
    r |> Point() |> dbg
    h = {run: fn n -> n + 1} |> Handler()
    dbg h.run(1)
    b: Box<List<Int>> = {v: []} |> Box()
    dbg b
    {v: 1} |> Box<Int>() |> dbg
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end rejects this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 15: {x: 1} |> Point() = Point{x: 1, y: 0}`,
		`dbg line 17: r |> Point() = Point{x: 3, y: 4}`,
		`dbg line 19: h.run(1) = 2`,
		`dbg line 21: b = Box{v: []}`,
		`dbg line 22: {v: 1} |> Box<Int>() = Box{v: 1}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}
