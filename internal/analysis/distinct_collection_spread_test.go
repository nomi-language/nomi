package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A named literal of a `type` over a collection takes spreads, as
// `Vector[...]` does: `Ids[..xs, 3]` is `[..xs, 3]` where an Ids is
// expected. Inside a literal that builds such a type, a spread may be a
// value of that type, which contributes the collection it wraps:
// `Ids[..ids, 3]`, and `more: Ids = [..ids, 3]`.

const distinctSpreadDecls = `type Ids List<Int> end

type Other List<Int> end

type Path Vector<Int> end

type Tags Set<String> end

type Scores Map<String, Int> end

type Bag<T> List<T> end

type Checked List<Int>
    when fn xs -> List.length(xs) < 5
end

type Top Ids end

enum Shape
    Items(List<Int>)
    Dot
end

`

const distinctSpreadParams = "xs: List<Int>, ids: Ids, v: Vector<Int>, p: Path, s: Set<String>, t: Tags, m: Map<String, Int>, sc: Scores, b: Bag<Int>"

func TestDistinctCollectionSpread_IsAccepted(t *testing.T) {
	for _, tc := range []struct {
		name, body string
		// own is the spread heads the checker records as values of the
		// literal's own type, by name.
		own []string
	}{
		{"a list type named, spreading a list", `a: Ids = Ids[..xs, 3]`, nil},
		{"a list type named, spreads among elements", `a: Ids = Ids[0, ..xs, 1, ..xs]`, nil},
		{"a list type named, the result's type inferred", `a = Ids[..xs, 3]
    _b: Ids = a`, nil},
		{"a list type named, spreading its own type", `a: Ids = Ids[..ids, 3]`, []string{"ids"}},
		{"a list type named, two spreads of its own type", `a: Ids = Ids[..ids, ..ids]`, []string{"ids", "ids"}},
		{"a list type expected, spreading its own type", `a: Ids = [..ids, 3]`, []string{"ids"}},
		{"a vector type named, spreading a vector", `a: Path = Path[..v, 3]`, nil},
		{"a vector type named, spreading its own type", `a: Path = Path[0, ..p]`, []string{"p"}},
		{"a vector type expected, spreading its own type", `a: Path = [..p, 3]`, []string{"p"}},
		{"a set type named, spreading a set", `a: Tags = Tags[..s, "b"]`, nil},
		{"a set type named, spreading its own type", `a: Tags = Tags["c", ..t]`, []string{"t"}},
		{"a set type expected, spreading its own type", `a: Tags = [..t, "d"]`, []string{"t"}},
		{"a map type named, spreading a map", `a: Scores = Scores{..m, "c" => 3}`, nil},
		{"a map type named, spreading its own type", `a: Scores = Scores{"z" => 0, ..sc}`, []string{"sc"}},
		{"a map type expected, spreading its own type", `a: Scores = {..sc, "d" => 4}`, []string{"sc"}},
		{"a generic type named, its argument solved", `a: Bag<Int> = Bag[..xs, 3]`, nil},
		{"a generic type named, spreading its own type", `a: Bag<Int> = Bag[..b, 3]`, []string{"b"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := distinctSpreadDecls + "fn f(" + distinctSpreadParams + ")\n    " + tc.body + "\n    _ = a\nend\n"
			fa, nodes, errs := checkSourceNodesWithStdlib(src)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v\n%s", errs, src)
			}
			var own []string
			for _, top := range nodes {
				ast.Inspect(top, func(n ast.Node) bool {
					var spreads []ast.Spread
					switch lit := n.(type) {
					case *ast.ListLit:
						spreads = lit.Spreads
					case *ast.MapLit:
						spreads = lit.Spreads
					}
					for _, sp := range spreads {
						if fa.OwnTypeSpread(sp.Head) {
							own = append(own, sp.Head.(*ast.Ident).Name)
						}
					}
					return true
				})
			}
			if strings.Join(own, " ") != strings.Join(tc.own, " ") {
				t.Errorf("spreads recorded as the literal's own type %q, want %q", own, tc.own)
			}
			for _, v := range analysis.VerifyElaboration(fa, nodes) {
				if v.Category == analysis.ElabOwnTypeSpreadUnrecorded {
					t.Errorf("the elaboration gate finds %s", v.Text)
				}
			}
		})
	}
}

func TestDistinctCollectionSpread_IsRejected(t *testing.T) {
	for _, tc := range []struct{ name, body, want, help string }{
		{"its own type spread with no type expected", `_a = [..ids, 3]`,
			"list spread `..` requires an Iter of the list's elements, got Ids",
			"an Ids spreads only in a literal of Ids, `Ids[..ids, item]`; to spread its list here, take it out first: `Ids(list) = ids`"},
		{"a value of the type spread into a List", `_a: List<Int> = [..ids, 3]`,
			"list spread `..` requires an Iter of the list's elements, got Ids",
			"an Ids spreads only in a literal of Ids, `Ids[..ids, item]`; to spread its list here, take it out first: `Ids(list) = ids`"},
		{"a value of the type spread into another type", `_a = Other[..ids, 3]`,
			"list spread `..` requires an Iter of the list's elements, got Ids",
			"an Ids spreads only in a literal of Ids, `Ids[..ids, item]`; to spread its list here, take it out first: `Ids(list) = ids`"},
		{"a value of the type spread into a Vector", `_a = Vector[..ids, 3]`,
			"vector spread `..` requires an Iter of the vector's elements, got Ids",
			"an Ids spreads only in a literal of Ids, `Ids[..ids, item]`; to spread its list here, take it out first: `Ids(list) = ids`"},
		{"a map type's value spread into a Map", `_a = {..sc, "c" => 3}`,
			"map spread `..` requires a map, got Scores",
			"a Scores spreads only in a literal of Scores, `Scores{..sc, key => value}`; to spread its map here, take it out first: `Scores(map) = sc`"},
		{"a validated type named", `_a = Checked[..xs, 3]`,
			"Checked is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `xs` is not",
			"build a Checked from values known only when the program runs with `Checked.option_from(...)`, an `Option<Checked>`, which checks `fn xs -> List.length(xs) < 5`"},
		{"a validated type expected", `_a: Checked = [..xs, 3]`,
			"Checked is a validated type: a literal of it is checked when the program is compiled, so each of its elements is a literal, and `xs` is not",
			"build a Checked from values known only when the program runs with `Checked.option_from(...)`, an `Option<Checked>`, which checks `fn xs -> List.length(xs) < 5`"},
		{"a variant named", `_a = Shape.Items[..xs, 3]`,
			"`Shape.Items[...]` takes no spread `..`: a named literal takes one only for a type over a list, vector, set or map",
			"write the spread in the literal its call form takes: `Shape.Items([..base, item])`"},
		{"a type over a type over a list", `_a = Top[..xs]`,
			"Top wraps Ids, not a list; type-prefixed list literal requires `type Top List<T>`", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := distinctSpreadDecls + "fn f(" + distinctSpreadParams + ")\n    " + tc.body + "\nend\n"
			_, errs := checkSourceWithStdlib(src)
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q\n%s", tc.want, src)
			}
			e := errs[0]
			if e.Message != tc.want {
				t.Fatalf("errors %v, want first %q", errs, tc.want)
			}
			if got := strings.Join(e.Hints, "\n"); got != tc.help {
				t.Fatalf("help %q, want %q", got, tc.help)
			}
		})
	}
}

// Outside an opaque type's file a named literal with spreads builds
// nothing, as the one without does not.
func TestDistinctCollectionSpread_OpaqueOutsideItsFile(t *testing.T) {
	const lib = `pub opaque type Ids List<Int> end

pub fn ids() -> Ids
    Ids[1, 2]
end
`
	const want = "constructor of opaque type 'Ids' is private to `lib.nomi` — use an exported constructor function"
	for _, tc := range []struct{ name, body string }{
		{"without spreads", `_a = lib.Ids[1, 2]`},
		{"with a spread", `xs = [1]
    _a = lib.Ids[..xs, 2]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			main := "import lib\n\nfn main()\n    " + tc.body + "\nend\n"
			_, errs := opaqueProject(t, map[string]string{"lib.nomi": lib, "main.nomi": main})
			var got []string
			for _, e := range errs {
				got = append(got, e.Message)
			}
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", want)
			}
			if !strings.Contains(strings.Join(got, "\n"), want) {
				t.Fatalf("errors %q, want %q", got, want)
			}
		})
	}
}
