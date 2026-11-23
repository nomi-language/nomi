package vmhost_test

import (
	"strings"
	"testing"
)

// A Map key of a generic type with a written Hashable and Equatable hashes
// and compares through its own instance's bodies when another instance of
// the type has them too. They were recorded under the type's name alone,
// so one instance's keys ran the other's body: a struct's stopped with
// "inner: t4 holds String and received int64".
func TestGenericInstanceDispatch_MapKeysHashThroughTheirInstance(t *testing.T) {
	for _, c := range []struct{ name, decl, build, open string }{
		{"struct", "struct Wrap<T>\n    v: T\nend", "Wrap{v: %}", "n = w.v"},
	} {
		t.Run(c.name, func(t *testing.T) {
			build := func(v string) string { return strings.ReplaceAll(c.build, "%", v) }
			src := `import std::io

` + c.decl + `

interface Named
    fn name(value: self) -> String
end

fn inner<T>(w: Wrap<T>) -> T
    ` + c.open + `
    n
end

impl Named for Wrap<T> where T: Display
    fn name(w: Wrap<T>) -> String
        "wrap ${inner(w)}"
    end
end

impl Hashable for Wrap<T> where T: Hashable
    fn hash(w: Wrap<T>) -> Int
        Hashable.hash(inner(w))
    end
end

impl Equatable for Wrap<T> where T: Equatable
    fn equal(a: Wrap<T>, b: Wrap<T>) -> Bool
        Equatable.equal(inner(a), inner(b))
    end
end

fn main()
    io.print(Named.name(` + build(`"x"`) + `))
    ints = {` + build("1") + ` => "one", ` + build("2") + ` => "two"}
    io.inspect(Map.get(ints, ` + build("2") + `))
    strings = {` + build(`"a"`) + ` => 1}
    io.inspect(Map.get(strings, ` + build(`"a"`) + `))
end
`
			got := runSourceOutput(t, src)
			want := "wrap x\nSome(\"two\")\nSome(1)\n"
			if got != want {
				t.Fatalf("got:\n%s\nwant:\n%s", got, want)
			}
		})
	}
}
