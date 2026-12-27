package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// keyNeedsHashableDecls declares K, whose Equatable is written and which
// has no Hashable; L, whose Hashable is derived; Pair<P>, a generic K; W
// and D, which hold a K with no Equatable and with a derived one; Both,
// which writes both impls; Derived, which derives both; and OnlyHash, which
// writes its Hashable alone. It ends inside `fn main`, with one value of
// each.
const keyNeedsHashableDecls = `struct K
    id: Int
    note: String
end

impl Equatable for K
    fn equal?(a: K, b: K) -> Bool
        a.id == b.id
    end
end

struct L
    id: Int
end

impl Equatable for L
    fn equal?(a: L, b: L) -> Bool
        a.id == b.id
    end
end

derive Hashable for L

struct Pair<P>
    id: Int
    extra: P
end

impl Equatable for Pair<P>
    fn equal?(a: Pair<P>, b: Pair<P>) -> Bool
        a.id == b.id
    end
end

struct W
    k: K
end

struct D
    k: K
end

derive Equatable for D

struct Both
    k: K
end

impl Equatable for Both
    fn equal?(a: Both, b: Both) -> Bool
        a.k == b.k
    end
end

impl Hashable for Both
    fn hash(b: Both) -> Int
        b.k.id
    end
end

struct Derived
    id: Int
end

derive Equatable for Derived
derive Hashable for Derived

struct OnlyHash
    id: Int
end

impl Hashable for OnlyHash
    fn hash(o: OnlyHash) -> Int
        o.id
    end
end

interface Named
    fn name(x: self) -> String
end

impl Named for K
    fn name(x: K) -> String
        x.note
    end
end

type Ks Set<K> end

fn single<T>(x: T) -> Set<T>
    Set[x]
end

fn key<T>(a: T) -> Int where T: Hashable
    Hashable.hash(a)
end

fn held(h: Hashable) -> Int
    Hashable.hash(h)
end

fn main()
    k = K{id: 1, note: "a"}
    l = L{id: 1}
    both = Both{k:}
    derived = Derived{id: 1}
    only = OnlyHash{id: 1}
    named: Named = k
    _ = (k, l, both, derived, only, named)
`

// A type whose Equatable is written and whose Hashable is not is no Map key
// and no Set element (spec §5 *Hashing and keys*), at any depth, wherever a
// collection is built.
func TestKeyNeedsHashable_IsRejectedWhereTheCollectionIsBuilt(t *testing.T) {
	const (
		none     = "its own `Equatable` and no `Hashable`, so equal "
		derived  = "its own `Equatable` and only a derived `Hashable`, so equal "
		keys     = "keys could not be found by hash"
		elements = "elements could not be found by hash"
		writeK   = "write `impl Hashable for K` whose `hash` reads only what `equal?` compares"
	)
	key := func(shown string) string { return "`" + shown + "` cannot be a Map key: " }
	element := func(shown string) string { return "`" + shown + "` cannot be a Set element: " }
	for _, tc := range []struct{ expr, want, help string }{
		{"{k => 1}", key("K") + "it has " + none + keys, writeK},
		{"Set[k]", element("K") + "it has " + none + elements, writeK},
		{"single(k)", element("K") + "it has " + none + elements, writeK},
		{"Set.insert(Set[], k)", element("K") + "it has " + none + elements, writeK},
		{"Map.put({}, k, 1)", key("K") + "it has " + none + keys, writeK},
		{"Ks[k]", element("K") + "it has " + none + elements, writeK},
		{"Iter.to_set([k])", element("K") + "it has " + none + elements, writeK},
		{"[k] |> Iter.to_set()", element("K") + "it has " + none + elements, writeK},
		{"Iter.to_map([(k, 1)])", key("K") + "it has " + none + keys, writeK},
		{"Iter.group_by([1], fn _ -> k)", key("K") + "it has " + none + keys, writeK},
		{"Set[(k, 1)]", element("(K, Int)") + "it holds `K`, which has " + none + elements, writeK},
		{"Set[Some(k)]", element("Option<K>") + "it holds `K`, which has " + none + elements, writeK},
		{"Set[[k]]", element("List<K>") + "it holds `K`, which has " + none + elements, writeK},
		{"Set[W{k:}]", element("W") + "it holds `K`, which has " + none + elements, writeK},
		{"Set[D{k:}]", element("D") + "it holds `K`, which has " + none + elements, writeK},
		{"Set[l]", element("L") + "it has " + derived + elements,
			"write `impl Hashable for L` whose `hash` reads only what `equal?` compares, in place of the derive"},
		{"Set[Pair{id: 1, extra: 2}]", element("Pair<Int>") + "it has " + none + elements,
			"write `impl Hashable for Pair<P>` whose `hash` reads only what `equal?` compares"},
	} {
		t.Run(tc.expr, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(keyNeedsHashableDecls + "    _ = " + tc.expr + "\nend\n")
			if len(errs) != 1 {
				t.Fatalf("got %d errors, want one: %v", len(errs), errs)
			}
			e := errs[0]
			if e.Message != tc.want || e.Code != analysis.KeyNeedsHashableCode || !slices.Equal(e.Hints, []string{tc.help}) {
				t.Errorf("got %q (%s), help %q\nwant %q (%s), help %q", e.Message, e.Code, e.Hints, tc.want, analysis.KeyNeedsHashableCode, tc.help)
			}
		})
	}
}

// The same type does not meet Hashable: at a bound, at an interface
// position, in a call of its function and in a derive.
func TestKeyNeedsHashable_TheTypeIsNotHashable(t *testing.T) {
	const help = "`K` has its own `Equatable` and no `Hashable`; write `impl Hashable for K` whose `hash` reads only what `equal?` compares"
	const holds = "holds `K`, which has its own `Equatable` and no `Hashable`; write `impl Hashable for K` whose `hash` reads only what `equal?` compares"
	const derived = "`L` has its own `Equatable` and only a derived `Hashable`; write `impl Hashable for L` whose `hash` reads only what `equal?` compares, in place of the derive"
	for expr, want := range map[string]string{
		"Hashable.hash(k)":      "K does not implement Hashable (required by `Hashable.hash`) | " + help,
		"Hashable.hash((k, 1))": "(K, Int) does not implement Hashable (required by `Hashable.hash`) | `(K, Int)` " + holds,
		"Hashable.hash(W{k:})":  "W does not implement Hashable (required by `Hashable.hash`) | `W` " + holds,
		"L.hash(l)":             "L does not implement Hashable (required by `L.hash`) | " + derived,
		"key(k)":                "K does not implement Hashable (required by `where T: Hashable`) | " + help,
		"key([k])":              "List<K> does not implement Hashable (required by `where T: Hashable`) | `List<K>` " + holds,
		"key(l)":                "L does not implement Hashable (required by `where T: Hashable`) | " + derived,
		"held(k)":               "argument 1: expected Hashable, got K | " + help,
		"held(l)":               "no impl of `Hashable` for `L` (required by parameter `h` of `held`) | " + derived,
	} {
		t.Run(expr, func(t *testing.T) {
			got := equalityBoundErrors(keyNeedsHashableDecls + "    _ = " + expr + "\nend\n")
			if !slices.Equal(got, []string{want}) {
				t.Errorf("got %q\nwant [%q]", got, want)
			}
		})
	}
	got := equalityBoundErrors(keyNeedsHashableDecls + "end\n\nderive Hashable for W\n")
	if len(got) != 1 || !strings.HasPrefix(got[0], "no impl of `Hashable` for `K` (required via `derive Hashable for W`, field `k`) | "+help) {
		t.Errorf("derive Hashable for W: got %q, want one error at field k with the help %q", got, help)
	}
}

// Every other type with equality is a key as before, and a type that is no
// key is still compared, a Map's value and a List's element. A value held
// as an interface is one by the value it holds.
func TestKeyNeedsHashable_AdmitsTheRest(t *testing.T) {
	for _, expr := range []string{
		"Set[both]",
		"{Some(both) => 1}",
		"Set[derived]",
		"Set[only]",
		"key(both) + key(derived) + key(only)",
		"{1 => k}",
		"[k]",
		"k == k",
		"[W{k:}] == [W{k:}]",
		"k in [k]",
		"Set[named]",
	} {
		t.Run(expr, func(t *testing.T) {
			if got := equalityBoundErrors(keyNeedsHashableDecls + "    _ = " + expr + "\nend\n"); len(got) != 0 {
				t.Errorf("rejected: %q", got)
			}
		})
	}
}
