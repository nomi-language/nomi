package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A validated type built through an enum that embeds it,
// `Amount.Percent(50)`, is checked as it is through its own name (spec §4
// *Embedded Types*, *Validated types*): a literal against the rule when
// the program is compiled, prefix or piped, and a computed value does not
// compile.

const validatedEmbeds = `type Percent Int
    when fn n -> n >= 0 and n <= 100
end

type UserId PositiveInt end

type Ordered (Int, Int)
    when fn p -> p.first <= p.second
end

type Short List<Int>
    when fn xs -> List.length(xs) < 3
end

enum Amount
    embeds Percent
    embeds UserId
    embeds Ordered
    embeds Short
    Flat(Int)
end

`

func TestValidatedEmbed_LiteralsThatKeepTheRuleRun(t *testing.T) {
	p, err := LoadSource("main", "import std::io\n\n"+validatedEmbeds+`fn main()
    io.inspect(Amount.Percent(50))
    io.inspect(50 |> Amount.Percent())
    io.inspect(Amount.UserId(5))
    p: PositiveInt = 4
    io.inspect(Amount.UserId(p))
    io.inspect(p |> Amount.UserId())
    io.inspect(Amount.Ordered((1, 2)))
    io.inspect(Amount.Short([1, 2]))
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := "Percent(50)\nPercent(50)\nUserId(5)\nUserId(4)\nUserId(4)\nOrdered(1, 2)\nShort([1, 2])\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
}

func TestValidatedEmbed_ALiteralThatBreaksTheRuleDoesNotCompile(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a literal", "    dbg Amount.Percent(150)\n", "150 is not a Percent: `fn n -> n >= 0 and n <= 100` is false"},
		{"a piped literal", "    150 |> Amount.Percent() |> dbg\n", "150 is not a Percent: `fn n -> n >= 0 and n <= 100` is false"},
		{"a literal of a type over a subtype", "    dbg Amount.UserId(0)\n",
			"0 is not a UserId: UserId wraps PositiveInt, which is a subtype of NonZeroInt, and NonZeroInt's rule `fn n -> n != 0` is false"},
		{"a tuple", "    dbg Amount.Ordered((2, 1))\n", "this Ordered literal breaks its rule: `fn p -> p.first <= p.second` is false"},
		{"a list", "    dbg Amount.Short([1, 2, 3])\n", "this Short literal breaks its rule: `fn xs -> List.length(xs) < 3` is false"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, validatedEmbeds+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != InvalidSubtypeCode {
				t.Errorf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}

func TestValidatedEmbed_AComputedValueDoesNotCompile(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"a computed Int", "    dbg Amount.Percent(n)\n",
			"Amount.Percent(...) takes a literal: Percent is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n >= 0 and n <= 100`"},
		{"a piped Int", "    n |> Amount.Percent() |> dbg\n",
			"Amount.Percent(...) takes a literal: Percent is a validated type, and an Int computed when the program runs may not satisfy its rule `fn n -> n >= 0 and n <= 100`"},
		{"a tuple with a computed element", "    dbg Amount.Ordered((1, n))\n",
			"Amount.Ordered(...) takes a literal: Ordered is a validated type, and a value computed when the program runs may not satisfy its rule `fn p -> p.first <= p.second`"},
		{"a computed element", "    dbg Amount.Ordered(1, n)\n",
			"Ordered is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not"},
		{"a computed list", "    xs = [n]\n    dbg Amount.Short(xs)\n",
			"Amount.Short(...) takes a literal: Short is a validated type, and a List<Int> computed when the program runs may not satisfy its rule `fn xs -> List.length(xs) < 3`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, validatedEmbeds+"fn main()\n    n = 150\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			if help := strings.Join(ds[0].Hints, "\n"); !strings.Contains(help, ".option_from(") {
				t.Errorf("help = %q, want it to name option_from", help)
			}
		})
	}
}

// The embedded spelling made a function, named as a value or called with
// an open `&N`, does not compile: it would build the type from any value.
// A variant with no rule stays a function and runs.
func TestValidatedEmbed_TheCallFormIsNoFunction(t *testing.T) {
	const percent = "`Amount.Percent` builds a Percent, a validated type, and has no constructor function: its call form `Amount.Percent(...)` takes only a literal"
	for _, tc := range []struct{ name, body, want string }{
		{"named as a value", "    Iter.map([150], Amount.Percent) |> Iter.to_list() |> dbg\n", percent},
		{"a partial capture", "    f: (Int) -> Amount = &Amount.Percent(&1)\n    dbg f(150)\n", percent},
		{"a type over a subtype", "    ps: List<PositiveInt> = [1]\n    Iter.map(ps, Amount.UserId) |> Iter.to_list() |> dbg\n",
			"`Amount.UserId` builds a UserId, a validated type, and has no constructor function: its call form `Amount.UserId(...)` takes only a literal"},
		{"a tuple's elements", "    f: (Int, Int) -> Amount = &Amount.Ordered(&1, &2)\n    dbg f(2, 1)\n",
			"`Amount.Ordered` builds an Ordered, a validated type, and has no constructor function: its call form `Amount.Ordered(...)` takes only a literal"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, validatedEmbeds+"fn main()\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			if help := strings.Join(ds[0].Hints, "\n"); !strings.Contains(help, ".option_from`") {
				t.Errorf("help = %q, want it to name option_from", help)
			}
		})
	}

	p, err := LoadSource("main", "import std::io\n\n"+validatedEmbeds+`fn main()
    io.inspect(Iter.map([1, 2], Amount.Flat) |> Iter.to_list())
    io.inspect(Iter.map([50, 150], &Percent.option_from(&1)) |> Iter.to_list())
end
`)
	if err != nil {
		t.Fatalf("the front end accepts this, and it does not load: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if want := "[Flat(1), Flat(2)]\n[Some(Percent(50)), None]\n"; out.String() != want {
		t.Errorf("output = %q, want %q", out.String(), want)
	}
}

// A validated struct built through an enum that embeds it is checked as it
// is through its own name: a literal against the rule when the program is
// compiled, in each spelling, and a computed field or record does not
// compile.
func TestValidatedEmbed_AStructIsCheckedThroughItsEnum(t *testing.T) {
	const decls = `struct Span
    low:  Int
    high: Int
    when fn s -> s.low <= s.high
end

enum Held
    embeds Span
    Plain(Int)
end

fn show(h: Held) -> String
    case h
        .Span{low:, high:} -> "${low}..${high}"
        .Plain(n)          -> "${n}"
    end
end

`
	p, err := LoadSource("main", decls+`fn main()
    dbg show(Held.Span{low: 1, high: 2})
    dbg show(Held.Span({low: 3, high: 4}))
    h: Held = .Span{low: 5, high: 6}
    dbg show(h)
    s = Span{low: 7, high: 8}
    dbg show(s)
end
`)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 20: show(Held.Span{low: 1, high: 2}) = "1..2"`,
		`dbg line 21: show(Held.Span({low: 3, high: 4})) = "3..4"`,
		`dbg line 23: show(h) = "5..6"`,
		`dbg line 25: show(s) = "7..8"`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	const broken = "this Span literal breaks its rule: `fn s -> s.low <= s.high` is false"
	const field = "Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"
	const record = "Held.Span(...) takes a literal: Span is a validated struct, and a record computed when the program runs may not satisfy its rule"
	for _, tc := range []struct{ name, body, want, code string }{
		{"a literal that breaks the rule", "    dbg show(Held.Span{low: 9, high: 1})\n", broken, InvalidSubtypeCode},
		{"a call form's literal that breaks the rule", "    dbg show(Held.Span({low: 9, high: 1}))\n", broken, InvalidSubtypeCode},
		{"a dot-leading literal that breaks the rule", "    h: Held = .Span{low: 9, high: 1}\n    dbg show(h)\n", broken, InvalidSubtypeCode},
		{"a computed field", "    dbg show(Held.Span{low: n, high: 1})\n", field, ""},
		{"a computed record", "    r = {low: n, high: 1}\n    dbg show(Held.Span(r))\n", record, ""},
		{"a piped record", "    r = {low: n, high: 1}\n    dbg show(r |> Held.Span())\n", record, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+"fn main()\n    n = 9\n    dbg n\n"+tc.body+"end\n")
			if len(ds) != 1 || ds[0].Message != tc.want || ds[0].Code != tc.code {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
		})
	}
}
