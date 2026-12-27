package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A type with a hand-written Equatable may not derive Hashable (spec §12
// *Derive*), whatever kind of type it is, and the one error is at the
// interface's name in the derive.
func TestDeriveHashable_BesideAWrittenEquatableIsAnError(t *testing.T) {
	equal := func(recv string) string {
		return "\nimpl Equatable for " + recv + "\n    fn equal?(_: " + recv + ", _: " + recv + ") -> Bool\n        True\n    end\nend\n"
	}
	const pair = "struct K<P>\n    id: Int\n    extra: P\nend\n"
	for _, tc := range []struct{ name, src, derive, recv string }{
		{"struct", "struct K\n    id: Int\nend\n" + equal("K"), "derive Hashable for K", "K"},
		{"enum", "enum K\n    A(Int)\n    B\nend\n" + equal("K"), "derive Hashable for K", "K"},
		{"distinct type", "type K Int end\n" + equal("K"), "derive Hashable for K", "K"},
		{"generic", pair + equal("K<P>"), "derive Hashable for K", "K<P>"},
		{"generic, bounded", pair + equal("K<P>"), "derive Hashable for K<P> where P: Hashable", "K<P>"},
		{"generic, equality at one argument", pair + equal("K<Int>"), "derive Hashable for K", "K<P>"},
		{"a part with no equality", "struct K\n    f: (Int) -> Int\nend\n" + equal("K"), "derive Hashable for K", "K"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(tc.src + "\n" + tc.derive + "\n")
			if len(errs) != 1 {
				t.Fatalf("got %d errors, want one: %v", len(errs), errs)
			}
			e := errs[0]
			if want := "`K` has its own `Equatable`, so it cannot derive `Hashable`"; e.Message != want {
				t.Errorf("got  %q\nwant %q", e.Message, want)
			}
			if help := "write `impl Hashable for " + tc.recv + "` whose `hash` reads only what `equal?` compares, in place of the derive"; !slices.Equal(e.Hints, []string{help}) {
				t.Errorf("got  help %q\nwant %q", e.Hints, help)
			}
			if e.Code != analysis.DeriveHashableCode || !slices.Equal(e.Args, []string{"K"}) {
				t.Errorf("got code %q, args %q", e.Code, e.Args)
			}
			if line := strings.Count(tc.src, "\n") + 2; e.Line != line || e.Col != len("derive ")+1 {
				t.Errorf("the error is at %d:%d, want %d:%d", e.Line, e.Col, line, len("derive ")+1)
			}
		})
	}
}

// The Equatable may stand in another file than the type and its derive.
func TestDeriveHashable_TheEquatableIsInAnotherFile(t *testing.T) {
	siblings := map[string]string{
		"shape": "pub struct K\n    id: Int\nend\n\nderive Hashable for K\n",
		"eq":    "import shape.K\n\nimpl Equatable for K\n    fn equal?(a: K, b: K) -> Bool\n        a.id == b.id\n    end\nend\n\npub fn make() -> K\n    K{id: 1}\nend\n",
	}
	errs := deriveCheck(t, "import eq\n\nfn main()\n    dbg eq.make()\nend\n", siblings)
	want := []string{
		"shape.nomi:5:8: `K` has its own `Equatable`, so it cannot derive `Hashable`",
		"shape.nomi:5:8: help: write `impl Hashable for K` whose `hash` reads only what `equal?` compares, in place of the derive",
	}
	if !slices.Equal(errs, want) {
		t.Fatalf("got  %q\nwant %q", errs, want)
	}
}

// A derived Hashable goes with a derived Equatable and with none, and a
// written Hashable with either Equatable.
func TestDeriveHashable_TheOtherPairsAreAccepted(t *testing.T) {
	const (
		equal = "\nimpl Equatable for K\n    fn equal?(a: K, b: K) -> Bool\n        a.id == b.id\n    end\nend\n"
		hash  = "\nimpl Hashable for K\n    fn hash(k: K) -> Int\n        k.id\n    end\nend\n"
	)
	for name, impls := range map[string]string{
		"both derived":                       "\nderive Equatable for K\nderive Hashable for K\n",
		"a derived Hashable alone":           "\nderive Hashable for K\n",
		"a derived Equatable, written hash":  "\nderive Equatable for K\n" + hash,
		"a written Equatable, written hash":  equal + hash,
		"a written Equatable and no derives": equal,
	} {
		t.Run(name, func(t *testing.T) {
			if got := equalityBoundErrors("struct K\n    id: Int\nend\n" + impls); len(got) != 0 {
				t.Errorf("rejected: %q", got)
			}
		})
	}
	const both = "struct K\n    id: Int\nend\n\nderive Equatable for K\n" + hash + "\nfn main()\n    dbg Set[K{id: 1}]\nend\n"
	if got := equalityBoundErrors(both); len(got) != 0 {
		t.Errorf("a key of a derived Equatable and a written Hashable is rejected: %q", got)
	}
}
