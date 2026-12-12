package vmhost

import (
	"context"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// A generic struct's field default is lowered for each instance at that
// instance's type arguments, whatever the default is: an empty literal given
// to a generic call is the instance's collection, in the struct's own file
// and filled from another one, for a struct and for a struct-shaped variant.
func TestGenericFieldDefault_AGenericCallOnAnEmptyLiteralRunsAtEachInstance(t *testing.T) {
	const lib = `pub type Short<T> List<T>
    when fn xs -> List.length(xs) < 4
end

fn wrap<T>(xs: List<T>) -> Option<List<T>>
    Some(xs)
end

fn pair<A, B>(a: List<A>, b: List<B>) -> (List<A>, List<B>)
    (a, b)
end

pub struct Bag<T>
    items: Option<Short<T>> = Short.option_from([])
    plain: List<T> = []
    wrapped: Option<List<T>> = wrap([])
    both: (List<T>, List<Int>) = pair([], [1])
    table: Map<String, T> = {}
    n: Int = 0
end

pub struct Two<A, B>
    first: Option<List<A>> = wrap([])
    second: Option<Short<B>> = Short.option_from([])
    n: Int = 0
end

pub enum Shape<T>
    Rec{items: Option<List<T>> = wrap([]), n: Int = 0}
    Dot
end

pub fn local() -> Bag<Bool>
    Bag{n: 9}
end
`
	const main = `import lib.{Bag, Two, Shape, local}

fn make<T>(n: Int) -> Bag<T>
    Bag{n:}
end

fn main()
    a: Bag<String> = Bag{n: 1}
    dbg a
    b: Bag<Int> = Bag{n: 2}
    dbg b
    c: Two<Int, String> = Two{n: 3}
    dbg c
    d: Shape<Float> = Shape.Rec{n: 4}
    dbg d
    e: Bag<Float> = make(5)
    dbg e
    dbg local()
end
`
	dir := t.TempDir()
	for name, src := range map[string]string{"lib.nomi": lib, "main.nomi": main} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(src), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	p, err := Load(filepath.Join(dir, "main.nomi"))
	if err != nil {
		t.Fatalf("the front end rejects this, or the builder declines it: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	const bag = `Bag{items: Some(Short([])), plain: [], wrapped: Some([]), both: ([], [1]), table: {}, n: `
	want := strings.Join([]string{
		`dbg line 9: a = ` + bag + `1}`,
		`dbg line 11: b = ` + bag + `2}`,
		`dbg line 13: c = Two{first: Some([]), second: Some(Short([])), n: 3}`,
		`dbg line 15: d = Rec{items: Some([]), n: 4}`,
		`dbg line 17: e = ` + bag + `5}`,
		`dbg line 18: local() = ` + bag + `9}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	// The same defaults in one file, which the literal's own gen lowers.
	one := strings.ReplaceAll(lib, "pub ", "") + strings.Replace(main, "import lib.{Bag, Two, Shape, local}\n\n", "", 1)
	p, err = LoadSource("main", one)
	if err != nil {
		t.Fatalf("the front end rejects the one file, or the builder declines it: %v", err)
	}
	out.Reset()
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	if got := out.String(); strings.Count(got, bag) != 4 || !strings.Contains(got, "Two{first: Some([]), second: Some(Short([])), n: 3}") ||
		!strings.Contains(got, "Rec{items: Some([]), n: 4}") {
		t.Errorf("the one file prints\n%s", got)
	}
}
