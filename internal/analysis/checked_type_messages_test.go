package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// The messages a type with a rule draws where the program asks for
// something its call form does not give: a derived FromJson, and a
// function of the call form.

// checkDerives checks src as the front end does: its derives lowered, whose
// errors are the file's when there are any (frontend's lowerDerives), then
// built and checked.
func checkDerives(t *testing.T, src string) []analysis.TypeError {
	t.Helper()
	nodes, _ := parser.ParseWithRecovery(lexer.Lex(src))
	nodes, lowerErrs := analysis.LowerDerives(nodes)
	if len(lowerErrs) > 0 {
		return lowerErrs
	}
	nodes = analysis.SynthesizeUniversalDebug(nodes)
	lib := loadStd()
	fa, _, _ := analysis.BuildProjectWithCache(nodes, lib.Primitives, lib.Modules, lib.Files, t.TempDir(), nil)
	all := append([]analysis.TypeError(nil), fa.TypeErrors...)
	all = append(all, analysis.CheckTypes(fa, nodes)...)
	return withoutUnusedBindingErrors(all)
}

// `derive FromJson` for a `type` with a rule is refused at the derive, in
// terms of what the program wrote: the derived `from_json` would wrap the
// value read without checking it. The error names the impl to write.
func TestDeriveFromJson_ATypeWithARuleIsRefusedAtTheDerive(t *testing.T) {
	for _, tc := range []struct{ name, decl, rule string }{
		{"Percent", "type Percent Int\n    when fn n -> n >= 0 and n <= 100\nend", "fn n -> n >= 0 and n <= 100"},
		{"Few", "type Few List<Int>\n    when fn xs -> List.length(xs) < 3\nend", "fn xs -> List.length(xs) < 3"},
		{"Loud", "type Loud<T> List<T>\n    when fn xs -> not Iter.empty?(xs)\nend", "fn xs -> not Iter.empty?(xs)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "import std::json.{FromJson}\n\n" + tc.decl + "\n\nderive FromJson for " + tc.name + "\n"
			errs := checkDerives(t, src)
			if len(errs) == 0 {
				t.Fatal("the derive is admitted, and its `from_json` would build the type unchecked")
			}
			want := "`derive FromJson for " + tc.name + "`: `" + tc.name + "` is a validated type, and a value read from JSON may not satisfy its rule `" +
				tc.rule + "`; write `impl FromJson for " + tc.name + "` by hand, and build the value with `" + tc.name + ".option_from(...)`"
			if len(errs) != 1 || errs[0].Message != want || errs[0].Line != 7 || errs[0].Col != len("derive ")+1 {
				t.Fatalf("errors = %v, want the one at 7:%d reading %q", errs, len("derive ")+1, want)
			}
			if strings.Contains(diagText(errs[0]), "inner") {
				t.Errorf("the error names the derived body's own `inner`: %s", diagText(errs[0]))
			}
		})
	}
}

// What the refusal leaves: the type's other derives, the derive for a
// `type` over a subtype with no rule of its own, whose value std's readers
// check, and the impl the error asks for.
func TestDeriveFromJson_WhatATypeWithARuleStillTakes(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"ToJson", "import std::json.{ToJson}\n\ntype Percent Int\n    when fn n -> n <= 100\nend\n\nderive ToJson for Percent\n"},
		{"a type over a subtype", "import std::json.{FromJson}\n\ntype UserId PositiveInt end\n\nderive FromJson for UserId\n"},
		{"a written impl", `import
    std::json as js
    std::json.{FromJson, Json}
end

type Percent Int
    when fn n -> n <= 100
end

impl FromJson for Percent
    fn from_json(json: Json) -> Result<Percent, Json.ShapeError>
        n = try FromJson.from_json<Int>(json)
        case Percent.option_from(n)
            Some(p) -> Ok(p)
            None    -> Err(js.shape_error_root("Percent", json))
        end
    end
end
`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if errs := checkDerives(t, tc.src); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
		})
	}
}

const strayCtorDecls = `subtype Port Int
    when fn n -> n >= 1 and n <= 65535
end

type UserId PositiveInt end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

`

// An `&N` outside a capture, in the call form of a type with a rule, has a
// help that writes a function that compiles: the type's `option_from`, since
// the call form itself takes no computed value. The call draws no second
// error about the `&N`.
func TestStrayPlaceholder_ACheckedCallFormsHelpNamesOptionFrom(t *testing.T) {
	for _, tc := range []struct{ name, body, help string }{
		{"a subtype", "    _a = Iter.map([80, 443], Port(&1)) |> Iter.to_list()\n",
			"`Port(...)` builds no Port from a value the program computes; for a function that checks each value, write `&Port.option_from(&1)`, which answers an `Option<Port>`"},
		{"a type over a subtype", "    _a = Iter.map([80, 443], UserId(&1)) |> Iter.to_list()\n",
			"`UserId(...)` builds no UserId from a value the program computes; for a function that checks each value, write `&UserId.option_from(&1)`, which answers an `Option<UserId>`"},
		{"a tuple's elements", "    _a: (Int, Int) -> Option<Asc> = Asc(&1, &2)\n",
			"`Asc(...)` builds no Asc from a value the program computes; for a function that checks each value, write `&Asc.option_from((&1, &2))`, which answers an `Option<Asc>`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(strayCtorDecls + "fn main()\n" + tc.body + "end\n")
			if len(errs) == 0 {
				t.Fatal("the checker admits an `&N` outside a capture")
			}
			const want = "`&1` is a capture's parameter: write the function as `&(...)` or `&f(...)`"
			if errs[0].Message != want || strings.Join(errs[0].Hints, "\n") != tc.help {
				t.Errorf("first error = %q, help %q; want %q, help %q", errs[0].Message, errs[0].Hints, want, tc.help)
			}
			for _, e := range errs {
				if strings.Contains(e.Message, "<unknown>") || e.Line <= 0 {
					t.Errorf("a follow-on error about the untyped `&N`: %d:%d %s", e.Line, e.Col, e.Message)
				}
			}
		})
	}
}

// What each help writes is a function the checker accepts.
func TestStrayPlaceholder_WhatTheHelpWritesCompiles(t *testing.T) {
	_, errs := checkSubtypeLits(strayCtorDecls + `fn main()
    _a = Iter.map([80, 443], &Port.option_from(&1)) |> Iter.to_list()
    _b = Iter.map([80, 443], &UserId.option_from(&1)) |> Iter.to_list()
    _c: (Int, Int) -> Option<Asc> = &Asc.option_from((&1, &2))
end
`)
	if len(errs) != 0 {
		t.Fatalf("the checker rejects what the help writes: %v", errs)
	}
}
