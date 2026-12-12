package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// Subtypes (spec §4 *Subtypes*): what the checker accepts
// and what it rejects, with its messages.

const subtypeDecls = `subtype NonNegative Float
    when fn x -> x >= 0.0
end
subtype Positive NonNegative
    when fn x -> x > 0.0
end
subtype Port Int
    when fn port -> port >= 1 and port <= 65535
end
subtype Even Int
    when fn n -> Int.remainder(n, 2) == 0
end
subtype Odd Int
    when fn n -> Int.remainder(n, 2) == 1
end

fn name?(s: String) -> Bool
    String.length(s) > 1
end

subtype Name String
    when name?
end

struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end
subtype Weights Map<String, Float>
    when fn m -> Map.size(m) > 0
end

fn half(x: Float) -> Float
    x / 2.0
end

fn serve(port: Port) -> Int
    port
end

`

// checkSubtypes checks subtypeDecls and body as checkSourceWithStdlib
// does, with what the front end writes for a file's declarations: the
// subtypes' `option_from` among them.
func checkSubtypes(t *testing.T, body string) []analysis.TypeError {
	t.Helper()
	src := withStdlibTestImports(subtypeDecls + body)
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes, _ = analysis.LowerDerives(nodes)
	nodes = analysis.SynthesizeUniversalDebug(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	all := append([]analysis.TypeError(nil), fa.TypeErrors...)
	all = append(all, analysis.BuildTypes(fa, nodes)...)
	all = append(all, analysis.CheckTypes(fa, nodes)...)
	return withoutUnusedBindingErrors(all)
}

func TestSubtype_Accepted(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"a literal where the subtype is expected", "fn main()\n    p: Port = 8080\n    _ = p\nend\n"},
		{"the call form on a literal", "fn main()\n    _ = Port(8080)\nend\n"},
		{"a plain type in a body", "fn main()\n    type Local Int end\n    _ = Local(1)\nend\n"},
		{"a type over a list of a subtype in a body", "fn main()\n    type Locals List<Port> end\n    _ = Locals([80])\nend\n"},
		{"a negated literal", "fn main()\n    n: NonNegative = -0.0\n    _ = n\nend\n"},
		{"a literal argument", "fn main()\n    _ = serve(80)\nend\n"},
		{"a literal field of a list", "fn main()\n    xs: List<Port> = [80, 443]\n    _ = xs\nend\n"},
		{"a literal inside a generic call", "fn main()\n    m: Option<Port> = Some(22)\n    _ = m\nend\n"},
		{"a literal return", "fn default_port() -> Port\n    443\nend\n"},
		{"a named rule", "fn main()\n    n: Name = \"ada\"\n    _ = n\nend\n"},
		{"up a chain to its base", "fn f(p: Positive) -> Float\n    half(p)\nend\n"},
		{"up a chain to an ancestor", "fn f(p: Positive) -> NonNegative\n    p\nend\n"},
		{"inside a container", "fn f(ps: List<Positive>) -> List<Float>\n    ps\nend\n"},
		{"into an interface as the base", "fn f(p: Port) -> String\n    d: Display = p\n    \"${d}\"\nend\n"},
		{"arithmetic is the base's", "fn f(p: Positive) -> Float\n    p + 1.0\nend\n"},
		{"a comparison with a literal", "fn f?(p: Port) -> Bool\n    p == 80 or p < 1024\nend\n"},
		{"a literal pattern", "fn f(p: Port) -> String\n    case p\n        80 -> \"http\"\n        _ -> \"other\"\n    end\nend\n"},
		{"option_from", "fn f(n: Int) -> Option<Port>\n    Port.option_from(n)\nend\n"},
		{"option_from up a chain", "fn f(x: Float) -> Option<Positive>\n    Positive.option_from(x)\nend\n"},
		{"must option_from", "fn f(n: Int) -> Port\n    must Port.option_from(n)\nend\n"},
		{"its pattern binds the subtype", "fn f(p: Positive) -> Positive\n    Positive(x) = p\n    x\nend\n"},
		{"a function in its body", "subtype Low Int\n    when fn n -> n < 1024\n\n    fn privileged?(port: Low) -> Bool\n        port < 100\n    end\nend\n"},
		{"a struct literal of literals", "fn main()\n    _ = Span{low: 1, high: 2}\nend\n"},
		{"a struct option_from", "fn f(a: Int, b: Int) -> Option<Span>\n    Span.option_from({low: a, high: b})\nend\n"},
		{"a join at the written type", "fn f(c: Bool, p: Port) -> Int\n    if c then p else 5\nend\n"},
		{"a subtype as a type argument", "fn f(xs: Set<Port>) -> Int\n    Set.size(xs)\nend\n"},
		{"a list literal of literals", "fn main()\n    p: Pair = [1, 2]\n    _ = p\nend\n"},
		{"a map literal of literals", "fn main()\n    w: Weights = {\"a\" => 1.0}\n    _ = w\nend\n"},
		{"collection subtype literals in a list", "fn main()\n    ps: List<Pair> = [[1, 2], [3, 4]]\n    _ = ps\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if errs := checkSubtypes(t, tc.body); len(errs) != 0 {
				var msgs []string
				for _, e := range errs {
					msgs = append(msgs, diagText(e))
				}
				t.Fatalf("the checker rejects this: %q", msgs)
			}
		})
	}
}

func TestSubtype_Rejected(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a computed base value", "fn f(n: Int) -> Port\n    n\nend\n",
			"return type mismatch: expected Port, got Int\nhelp: Port is a subtype of Int; check the value with `Port.option_from(...)`"},
		{"a computed argument", "fn f(n: Int) -> Int\n    serve(n)\nend\n",
			"argument 1: expected Port, got Int\nhelp: Port is a subtype of Int; check the value with `Port.option_from(...)`"},
		{"the call form on a computed value", "fn f(n: Int) -> Port\n    Port(n)\nend\n",
			"Port(...) takes a literal: Port is a subtype, and an Int computed when the program runs may not satisfy its rule\nhelp: check the value with `Port.option_from(...)`"},
		{"down a chain", "fn f(n: NonNegative) -> Positive\n    n\nend\n",
			"return type mismatch: expected Positive, got NonNegative\nhelp: Positive is a subtype of NonNegative; check the value with `Positive.option_from(...)`"},
		{"across siblings", "fn f(e: Even) -> Odd\n    e\nend\n",
			"return type mismatch: expected Odd, got Even"},
		{"a literal of another type", "fn main()\n    p: Port = \"80\"\n    _ = p\nend\n",
			"type mismatch: expected Port, got String"},
		{"the constructor as a function", "fn main()\n    _ = Iter.map([1], Port)\nend\n",
			"`Port` is a subtype and has no constructor function"},
		{"an opaque subtype", "pub opaque subtype Secret Int\n    when fn n -> n > 0\nend\n",
			"a subtype cannot be opaque"},
		{"a generic validated struct", "struct Many<T>\n    xs: List<T>\n    when fn _ -> True\nend\n",
			"a validated struct takes no type parameters"},
		{"a rule that is no predicate", "subtype Wrong Int\n    when fn n -> n + 1\nend\n",
			"type mismatch: expected (Int) -> Bool, got (Int) -> Int"},
		{"an interface impl", "impl Display for Port\n    fn to_string(_p: Port) -> String\n        \"port\"\n    end\nend\n",
			"a subtype implements no interface of its own: `Port` is an Int at run time and has Int's impls"},
		{"a subtype in an impl header", "struct Box\n    n: Int\nend\n\nimpl Add<Port, Box> for Box\n    fn add(b: Box, _rhs: Port) -> Box\n        b\n    end\nend\n",
			"an impl's interface cannot take the subtype `Port` as an argument"},
		{"a generated name taken", "subtype Taken Int\n    when fn n -> n > 0\n\n    fn option_from(n: Int) -> Option<Taken>\n        None\n    end\nend\n",
			"`Taken.option_from` is generated for `Taken`; name this function otherwise"},
		{"an enum embedding one", "enum Endpoint\n    embeds Port\n    Local\nend\n",
			"an enum cannot embed the subtype `Port`"},
		{"a struct literal with a computed field", "fn f(n: Int) -> Span\n    Span{low: n, high: 4}\nend\n",
			"Span is a validated struct: a literal of it is checked when the program is compiled, so each field is a literal, and `low` is not"},
		{"a struct patch", "fn f(s: Span) -> Span\n    {..s, low: 0}\nend\n",
			"a patch of the validated struct Span could break its rule `fn span -> span.low <= span.high`"},
		{"the struct call form on a record value", "fn f(r: {low: Int, high: Int}) -> Span\n    Span(r)\nend\n",
			"Span(...) takes a literal: Span is a validated struct, and a record computed when the program runs may not satisfy its rule"},
		{"a subtype in a body", "fn main()\n    subtype Local Int\n        when fn n -> n > 0\n    end\n    _ = 1\nend\n",
			"a subtype is declared at the top of a file: move `Local` out of the body"},
		{"a type over a subtype in a body", "fn main()\n    type Local Port end\n    _ = Local(80)\nend\n",
			"a type over a subtype is declared at the top of a file: move `Local` out of the body, so that it has `Local.option_from`"},
		{"a type over a prelude subtype in a body", "fn main()\n    type Local NonNegativeInt end\n    _ = Local(1)\nend\n",
			"a type over a subtype is declared at the top of a file: move `Local` out of the body, so that it has `Local.option_from`"},
		{"a list literal with a computed element", "fn f(n: Int) -> Pair\n    [1, n]\nend\n",
			"Pair is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `n` is not\nhelp: build a Pair from values known only when the program runs with `Pair.option_from(...)`"},
		{"a map literal with a computed value", "fn f(x: Float) -> Weights\n    {\"a\" => x}\nend\n",
			"Weights is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `x` is not"},
		{"a list literal with a spread", "fn f(xs: List<Int>) -> Pair\n    [..xs, 1]\nend\n",
			"Pair is a subtype: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `xs` is not"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkSubtypes(t, tc.src)
			for _, e := range errs {
				if strings.HasPrefix(diagText(e), tc.want) {
					return
				}
			}
			var msgs []string
			for _, e := range errs {
				msgs = append(msgs, diagText(e))
			}
			if len(errs) == 0 {
				t.Fatalf("the checker accepts this; want %q", tc.want)
			}
			t.Fatalf("errors = %q, want one reading %q", msgs, tc.want)
		})
	}
}

// A subtype has no function that builds a value without checking its
// rule, in its declaring file or another: `Meters.unchecked` is a function
// the type does not have, the ordinary error at each.
func TestSubtype_HasNoUnchecked(t *testing.T) {
	_, errs := opaqueProject(t, map[string]string{
		"units.nomi": `pub subtype Meters Float
    when fn m -> m >= 0.0
end

pub fn zero() -> Meters
  Meters.unchecked(0.0)
end
`,
		"main.nomi": `import units.{Meters, zero}

fn main()
  ok = Meters.option_from(2.0)
  m: Meters = 3.0
  bad = Meters.unchecked(-1.0)
  _ = (ok, m, bad, zero())
end
`,
	})
	want := "type 'Meters' has no member 'unchecked'"
	found := 0
	for _, e := range errs {
		if e.Message == want {
			found++
		}
	}
	if found != 2 || len(errs) != 2 {
		t.Errorf("errors = %v, want %q in each file and nothing else", errs, want)
	}
}

// A subtype whose chain reaches no base, through a parent that names no
// type or a declaration cycle, is reported where it is declared, and a
// literal where it is expected is checked as itself rather than against
// the chain's end, which is the subtype again. Checking it against the
// end recursed until the stack ran out.
func TestSubtype_ALiteralOfAChainWithNoBase(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"an unknown parent", "subtype Meters Missing\n    when fn m -> m < 1.0e7\nend\nsubtype Height Meters\n    when fn h -> h < 9000.0\nend\n\nfn main()\n    h: Height = 250.0\n    _ = Height(3.0)\n    _ = h\nend\n",
			`unknown type "Missing"`},
		{"a cycle", "subtype Ring Loop\n    when fn a -> True\nend\nsubtype Loop Ring\n    when fn b -> True\nend\n\nfn main()\n    r: Ring = 3\n    _ = r\nend\n",
			"is defined in terms of itself"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkSubtypes(t, tc.body)
			var msgs []string
			for _, e := range errs {
				if strings.Contains(diagText(e), tc.want) {
					return
				}
				msgs = append(msgs, diagText(e))
			}
			t.Fatalf("errors = %q, want one containing %q", msgs, tc.want)
		})
	}
}

const severalParentsDecls = `subtype NonNeg Int
    when fn n -> n >= 0
end
subtype NonZ Int
    when fn n -> n != 0
end
subtype Pos NonNeg and NonZ
    when fn n -> n > 0
end

fn nonneg(n: NonNeg) -> Int
    n
end

fn nonz(n: NonZ) -> Int
    n
end

`

// A subtype of several parents converts up to each of them and to its
// base, at the top and inside containers, and to nothing across or down.
func TestSubtype_SeveralParentsConvertUpToEach(t *testing.T) {
	errs := checkSubtypes(t, severalParentsDecls+`fn main()
    p: Pos = 4
    _ = nonneg(p)
    _ = nonz(p)
    n: Int = p
    xs: List<Pos> = [1, 2]
    ys: List<NonZ> = xs
    zs: List<Int> = xs
    _ = Pos.option_from(n)
    _ = ys
    _ = zs
end
`)
	if len(errs) != 0 {
		t.Fatalf("errors = %v, want none", errs)
	}
	for _, tc := range []struct{ body, want string }{
		{"fn main()\n    p: Pos = 4\n    e: Even = p\n    _ = e\nend\n", "type mismatch: expected Even, got Pos"},
		{"fn main()\n    n: NonNeg = 4\n    p: Pos = n\n    _ = p\nend\n", "Pos is a subtype of NonNeg and NonZ; check the value with `Pos.option_from(...)`"},
		{"fn main()\n    n: NonZ = 4\n    p: NonNeg = n\n    _ = p\nend\n", "type mismatch: expected NonNeg, got NonZ"},
	} {
		errs := checkSubtypes(t, severalParentsDecls+tc.body)
		opaqueExpectErrorContains(t, errs, tc.want)
	}
}

// Every parent reaches one base; a parent named twice, and a cycle through
// the parents, are errors at the declaration, and nothing else is reported.
func TestSubtype_SeveralParentsRejections(t *testing.T) {
	for _, tc := range []struct{ decl, want string }{
		{"subtype Tagged NonNeg and Name\n    when fn n -> n > 0\nend\n", "the parents of Tagged narrow different types: NonNeg is an Int and Name is a String"},
		{"subtype Twice NonNeg and NonNeg\n    when fn n -> n > 0\nend\n", "`Twice` names the parent NonNeg twice"},
		{"subtype CycA NonNeg and CycB\n    when fn n -> n > 0\nend\nsubtype CycB CycA\n    when fn n -> n > 0\nend\n", "type 'CycB' is defined in terms of itself (CycB → CycA → CycB)"},
	} {
		errs := checkSubtypes(t, severalParentsDecls+tc.decl+"\nfn main()\nend\n")
		opaqueExpectErrorContains(t, errs, tc.want)
		if len(errs) != 1 {
			t.Errorf("%q: errors = %v, want only %q", tc.decl, errs, tc.want)
		}
	}
}

// A literal of a subtype of several parents is checked against each
// parent's rules before its own, once each and in the order written, and
// each step knows the path from the literal's type to it.
func TestSubtype_SeveralParentsLiteralSteps(t *testing.T) {
	src := withStdlibTestImports(subtypeDecls + severalParentsDecls + "subtype Small Pos\n    when fn n -> n < 10\nend\n\nfn main()\n    s: Small = 3\n    _ = s\nend\n")
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes = ast.LowerTypeBodies(nodes)
	nodes = analysis.SynthesizeUniversalDebug(nodes)
	lib := loadStd()
	fa := analysis.BuildFileWithStdlib(nodes, lib.Primitives, lib.Modules, "", nil)
	analysis.AttachStdlibProjectImpls(fa, lib.Files)
	analysis.BuildTypes(fa, nodes)
	analysis.CheckTypes(fa, nodes)
	for _, rec := range fa.SubtypeLiterals {
		if rec.Type.String() != "Small" {
			continue
		}
		var got []string
		for _, st := range rec.Steps {
			via := ""
			for _, v := range st.Via {
				via += v.String() + "/"
			}
			got = append(got, via+st.Type.String())
		}
		if want := "Pos/NonNeg Pos/NonZ Pos Small"; strings.Join(got, " ") != want {
			t.Fatalf("steps = %q, want %q", strings.Join(got, " "), want)
		}
		return
	}
	t.Fatal("no literal was checked as a Small")
}

// RuleText quotes a rule on one line when it reads as one, and keeps the
// formatter's lines when joining them would not parse: std/json's
// JsonObject rule is a `case`, whose arms each start a line, and the stdlib
// reference renders its signature from this text.
func TestRuleText_KeepsLinesARuleNeeds(t *testing.T) {
	cases := []struct {
		name, src, want string
	}{
		{
			name: "one line",
			src:  "subtype Port Int\n    when fn port -> port >= 1 and port <= 65535\nend\n",
			want: "fn port -> port >= 1 and port <= 65535",
		},
		{
			name: "one expression on the line after the arrow",
			src:  "subtype Port Int\n    when fn port ->\n        port >= 1 and port <= 65535\n    end\nend\n",
			want: "fn port -> port >= 1 and port <= 65535",
		},
		{
			name: "a case",
			src:  "subtype Small Int\n    when fn n ->\n        case n\n            0 -> True\n            _ -> False\n        end\n    end\nend\n",
			want: "fn n ->\n    case n\n        0 -> True\n        _ -> False\n    end\nend",
		},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			nodes, err := parser.Parse(lexer.Lex(c.src))
			if err != nil {
				t.Fatalf("parse: %v", err)
			}
			td, ok := nodes[0].(*ast.TypeDef)
			if !ok || td.Rule == nil {
				t.Fatalf("no rule in %#v", nodes[0])
			}
			if got := analysis.RuleText(td.Rule); got != c.want {
				t.Fatalf("RuleText = %q, want %q", got, c.want)
			}
		})
	}
}

// A rule holding a syntax error, as a recovered tree gives it mid-edit,
// renders with a marker where the parser could not read: the type builder
// quotes every rule, and before the formatter emitted an ErrorNode this
// panicked the whole check.
func TestRuleText_ARuleWithASyntaxErrorRenders(t *testing.T) {
	src := "subtype Small Int\n    when fn n -> case n 0 -> True _ -> False end\nend\n"
	nodes, errs, _ := parser.ParseResilient(lexer.Lex(src))
	if len(errs) == 0 {
		t.Fatal("the parser accepts a case's arms on its header's line; the fixture needs a source it recovers from")
	}
	td, ok := nodes[0].(*ast.TypeDef)
	if !ok || td.Rule == nil {
		t.Fatalf("no recovered rule in %#v", nodes[0])
	}
	if got := analysis.RuleText(td.Rule); !strings.Contains(got, "<syntax error>") {
		t.Fatalf("RuleText = %q, want the syntax error's marker", got)
	}
}
