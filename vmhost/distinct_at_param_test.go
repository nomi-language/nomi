package vmhost

import (
	"context"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A generic type's named literal written where an instance at the enclosing
// declaration's type parameter is expected builds that instance, and runs at
// each instance of the declaration: a typed binding, a result, a field, an
// argument, in an impl and in a lambda, for a list, a vector, a set and a
// map, empty or not.
func TestDistinctExpectedArgs_ANamedLiteralAtAnEnclosingParameterRuns(t *testing.T) {
	const src = `type Ids<T> List<Option<T>> end

type Vs<T> Vector<Option<T>> end

type Ss<T> Set<Option<T>> end

type Kvs<T> Map<String, Option<T>> end

struct Box<T>
    items: Ids<T>

    fn empty() -> Box<T>
        ids: Ids<T> = Ids[None, None]
        Box{items: ids}
    end
end

fn result<T>(_x: T) -> Ids<T>
    Ids[None, None]
end

fn bound<T>(_x: T) -> Ids<T>
    s: Ids<T> = Ids[None]
    s
end

fn vec<T>(_x: T) -> Vs<T>
    v: Vs<T> = Vs[None]
    v
end

fn set<T>(_x: T) -> Ss<T>
    v: Ss<T> = Ss[None]
    v
end

fn kvs<T>(_x: T) -> Kvs<T>
    v: Kvs<T> = Kvs{"a" => None}
    v
end

fn empty_kvs<T>(_x: T) -> Kvs<T>
    v: Kvs<T> = Kvs{}
    v
end

fn field<T>(_x: T) -> Box<T>
    Box{items: Ids[None]}
end

fn take<T>(_x: T, ids: Ids<T>) -> Int
    Ids(xs) = ids
    List.length(xs)
end

fn arg<T>(x: T) -> Int
    take(x, Ids[None, None, None])
end

fn lambda<T>(x: T) -> Int
    f = fn ->
        s: Ids<T> = Ids[None]
        s
    end
    take(x, f())
end

fn main()
    dbg result("a")
    dbg result(1.5)
    dbg bound("a")
    dbg vec("a")
    dbg set(2)
    dbg kvs("a")
    dbg empty_kvs("a")
    dbg field("a")
    dbg arg("a")
    dbg lambda("a")
    b: Box<String> = Box.empty()
    dbg b
end
`
	p, err := LoadSource("main", src)
	if err != nil {
		t.Fatalf("the front end rejects this, or the builder declines it: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 69: result("a") = Ids([None, None])`,
		`dbg line 70: result(1.5) = Ids([None, None])`,
		`dbg line 71: bound("a") = Ids([None])`,
		`dbg line 72: vec("a") = Vs(Vector[None])`,
		`dbg line 73: set(2) = Ss(Set[None])`,
		`dbg line 74: kvs("a") = Kvs({"a" => None})`,
		`dbg line 75: empty_kvs("a") = Kvs({})`,
		`dbg line 76: field("a") = Box{items: Ids([None])}`,
		`dbg line 77: arg("a") = 3`,
		`dbg line 78: lambda("a") = 1`,
		`dbg line 80: b = Box{items: Ids([None, None])}`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	// The same literal of a type with a rule has no type arguments to be
	// checked at, and is the one diagnostic for that.
	const ruled = `type Short<T> List<Option<T>>
    when fn xs -> List.length(xs) < 4
end

fn pair<T>(_x: T) -> Short<T>
    s: Short<T> = Short[None, None, None]
    s
end

fn main()
    dbg pair("a")
end
`
	ds := literalDiagnostics(t, ruled)
	const refused = "this Short<T> literal cannot be checked when the program is compiled: `T` is a type parameter, which stands for another type at each use, and a rule is checked at the literal's type arguments"
	if len(ds) != 1 || ds[0].Message != refused || ds[0].Code != analysis.OpenLiteralCode {
		t.Errorf("diagnostics = %v, want the one %q with code %q", ds, refused, analysis.OpenLiteralCode)
	}
}
