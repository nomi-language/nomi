package vmhost

import (
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A literal of a type with a rule whose type arguments name a type
// parameter of the declaration it is written in has no instance to be
// checked at: it is one diagnostic at the literal, never an internal error.
// The forms that say when the rule is checked run.
func TestSubtype_ALiteralAtATypeParameterIsADiagnostic(t *testing.T) {
	const decls = `type Short<T> List<T>
    when fn xs -> List.length(xs) < 3
end

subtype Few<T> List<T>
    when fn xs -> List.length(xs) < 3
end

`
	const main = `fn main()
    dbg 1
end
`
	for _, tc := range []struct{ name, src, ty string }{
		{"a generic function's result", "fn empty<T>() -> Short<T>\n    Short[]\nend\n\n", "Short<T>"},
		{"a generic function's result, a subtype", "fn empty<T>() -> Few<T>\n    []\nend\n\n", "Few<T>"},
		{"a generic type's rule", "type Wee<T> Short<T>\n    when fn s -> s != Short[]\nend\n\n", "Short<T>"},
		{"a generic subtype's rule", "subtype Wee<T> Few<T>\n    when fn s -> s != Few[]\nend\n\n", "Few<T>"},
		{"the default of a generic struct's field", "struct Box<T>\n    items: Short<T> = Short[]\n    n:     Int\nend\n\n", "Short<T>"},
		{"nested in a variant", "fn one<T>() -> Option<Short<T>>\n    Some(Short[])\nend\n\n", "Short<T>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			ds := literalDiagnostics(t, decls+tc.src+main)
			want := "this " + tc.ty + " literal cannot be checked when the program is compiled: `T` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments"
			if len(ds) != 1 || ds[0].Message != want || ds[0].Code != analysis.OpenLiteralCode {
				t.Fatalf("diagnostics = %v, want the one %q with code %q", ds, want, analysis.OpenLiteralCode)
			}
		})
	}

	const src = decls + `type Wee<T> Short<T>
    when fn Short(xs) -> not Iter.empty?(xs)
end

subtype Some1<T> Few<T>
    when fn s -> s != []
end

fn empty<T>() -> Option<Short<T>>
    Short.option_from([])
end

fn fixed<T>(_x: T) -> Short<Int>
    Short[1]
end

fn main()
    w: Wee<Int> = Wee([1])
    dbg w
    s: Some1<String> = ["a"]
    dbg s
    e: Option<Short<String>> = empty()
    dbg e
    dbg fixed("x")
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 27: w = Wee(Short([1]))`,
		`dbg line 29: s = ["a"]`,
		`dbg line 31: e = Some(Short([]))`,
		`dbg line 32: fixed("x") = Short([1])`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}
	// A literal that breaks the rule the generic type's own rule states is
	// still refused at its arguments.
	ds := literalDiagnostics(t, strings.Replace(src, `Wee([1])`, `Wee([])`, 1))
	const broken = "this Wee<Int> literal breaks its rule: `fn Short(xs) -> not Iter.empty?(xs)` is false"
	if len(ds) != 1 || ds[0].Message != broken {
		t.Errorf("diagnostics = %v, want one reading %q", ds, broken)
	}
}
