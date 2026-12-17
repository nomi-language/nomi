package analysis_test

import (
	"slices"
	"testing"
)

// A struct literal whose head names a type that is not a struct is an error
// at the head. Each of these used to pass the checker with no diagnostic,
// and a host type's `Dynamic{}` was then reported as not supported yet when
// it ran.
func TestNonStructLiteral_IsRejected(t *testing.T) {
	cases := []struct{ name, src, want, hint string }{
		{"host type", "import std::dynamic.Dynamic\n\nfn main()\n    c = Dynamic{}\n    _ = c\nend\n",
			"`Dynamic` is a host type, not a struct, so a struct literal cannot build it",
			"`Dynamic` has no fields to fill in; its values come from its own functions or literals"},
		{"enum", "enum Shape\n    Dot\nend\n\nfn main()\n    s = Shape{}\n    _ = s\nend\n",
			"`Shape` is an enum, not a struct, so a struct literal cannot build it",
			"build one of its variants, as `Shape.Variant{...}` or `Shape.Variant(...)`"},
		{"distinct type", "type Meters Int end\n\nfn main()\n    m = Meters{}\n    _ = m\nend\n",
			"`Meters` is a distinct type, not a struct, so a struct literal cannot build it",
			"build one with `Meters(...)`"},
		{"subtype of a type that is no struct", "subtype Port Int\n    when fn p -> p >= 1\nend\n\nfn main()\n    _a = Port{n: 1}\nend\n",
			"`Port` is a subtype of Int, not a struct, so a struct literal cannot build it",
			"its literal is an Int's: write `Port(...)` on one, or check a value with `Port.option_from(...)`"},
		{"interface", "interface I\n    fn f(x: self) -> Int\nend\n\nfn main()\n    _a = I{v: 1}\nend\n",
			"`I` is an interface, not a struct, so a struct literal cannot build it", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(tc.src)
			var got []string
			for _, e := range errs {
				got = append(got, e.Message)
				if e.Message == tc.want {
					if tc.hint != "" && !slices.Contains(e.Hints, tc.hint) {
						t.Errorf("hints %q; want %q", e.Hints, tc.hint)
					}
					return
				}
			}
			t.Errorf("the checker admits this source or reports something else; want %q, got %v\n%s",
				tc.want, got, tc.src)
		})
	}
}
