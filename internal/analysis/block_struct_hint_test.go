package analysis

import (
	"strings"
	"testing"
)

// A block holding one name where a struct is expected is the mistake of
// writing a pun without its colon: the help writes `{name:}`. On one line,
// `{a}`, the parser reports it first (spec §3 *Braces*), so the help is for
// a block over several lines.
func TestBlockStructHint_WritesThePun(t *testing.T) {
	const want = "`{a}` is a block whose value is `a`; the struct with the field `a` is `{a:}`"
	for name, src := range map[string]string{
		"an argument": "fn f(p: {a: Int}) -> Int {\n  p.a\n}\n\nfn main() {\n  a = 1\n  _ = f({\n    a\n  })\n}\n",
		"a binding":   "struct P {\n  a: Int\n}\n\nfn main() {\n  a = 1\n  _q: P = {\n    a\n  }\n}\n",
	} {
		_, errs := checkSource(src)
		found := false
		for _, e := range errs {
			for _, h := range e.Hints {
				if strings.Contains(h, want) {
					found = true
				}
			}
		}
		if !found {
			t.Errorf("%s: errors %+v; want one with the help %q", name, errs, want)
		}
	}
	// A block whose value is the struct needs no help.
	_, errs := checkSource("fn f(p: {a: Int}) -> Int {\n  p.a\n}\n\nfn main() {\n  a = 1\n  _ = f({a:})\n}\n")
	if len(errs) != 0 {
		t.Fatalf("`{a:}`: %+v, want no error", errs)
	}
}
