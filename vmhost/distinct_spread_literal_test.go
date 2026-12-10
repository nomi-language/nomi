package vmhost

import (
	"context"
	"strings"
	"testing"
)

// An unnamed literal with spreads builds the `type` over a list, vector,
// set or map its position expects (spec §4 *Distinct Types Over Tuples and
// Maps*, §3 *Spreads*), wherever the spreads stand: one first, one last,
// several, and elements between them. A `type` over a std non-empty list
// takes one with an element beside its spread.
func TestDistinctLiteral_AnUnnamedLiteralWithSpreadsRuns(t *testing.T) {
	const head = `import std::io

type Ids List<Int> end

type Path Vector<Int> end

type Tags Set<String> end

type Kvs Map<String, Int> end

type Full NonEmptyList<Int> end

fn ids(xs: List<Int>) -> Ids
    [..xs, 7]
end

fn main()
    xs = [1, 2]
    ys = [3]
    v = Vector[1, 2]
    s = Set["a"]
    m = {"a" => 1}
    _all = (xs, ys, v, s, m)
    io.inspect(ids(xs))
`
	rows := []struct{ form, want string }{
		{"Ids = [9, ..xs]", `Ids([9, 1, 2])`},
		{"Ids = [..xs, 9]", `Ids([1, 2, 9])`},
		{"Ids = [..xs, ..ys]", `Ids([1, 2, 3])`},
		{"Ids = [0, ..xs, 5, ..ys, 9]", `Ids([0, 1, 2, 5, 3, 9])`},
		{"Ids = [..xs]", `Ids([1, 2])`},
		{"Path = [..v, 9]", `Path(Vector[1, 2, 9])`},
		{"Path = [9, ..v]", `Path(Vector[9, 1, 2])`},
		{"Path = [0, ..v, 9]", `Path(Vector[0, 1, 2, 9])`},
		{"Path = [..v, ..xs]", `Path(Vector[1, 2, 1, 2])`},
		{`Tags = [..s, "b"]`, `Tags(Set["a", "b"])`},
		{`Tags = ["b", ..s]`, `Tags(Set["b", "a"])`},
		{"Tags = [..s, ..s]", `Tags(Set["a"])`},
		{`Kvs = {..m, "b" => 2}`, `Kvs({"a" => 1, "b" => 2})`},
		{`Kvs = {"b" => 2, ..m}`, `Kvs({"b" => 2, "a" => 1})`},
		{"Kvs = {..m, ..m}", `Kvs({"a" => 1})`},
		{"Full = [..xs, 9]", `Full([1, 2, 9])`},
		{"Full = [0, ..xs, 9]", `Full([0, 1, 2, 9])`},
	}
	for _, r := range rows {
		t.Run(r.form, func(t *testing.T) {
			p, err := LoadSource("main", head+"    r: "+r.form+"\n    io.inspect(r)\nend\n")
			if err != nil {
				t.Fatalf("the front end accepts this, and it does not load: %v", err)
			}
			var out strings.Builder
			if err := p.Run(context.Background(), &out, nil, false); err != nil {
				t.Fatal(err)
			}
			if want := "Ids([1, 2, 7])\n" + r.want + "\n"; out.String() != want {
				t.Errorf("output = %q, want %q", out.String(), want)
			}
		})
	}
}
