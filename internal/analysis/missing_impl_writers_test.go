package analysis

import "testing"

// The orphan rule (spec §12 *Foreign Types*) lets a package write `impl
// Iface for T` when it declares Iface or T. implWriters is the one answer
// every missing-impl help reads: whether the asking package may write the
// impl, and otherwise who can.
func TestImplWriters_TheOrphanRuleFromOnePackage(t *testing.T) {
	for _, tc := range []struct {
		name, typePkg, ifacePkg string
		here                    bool
		owner                   string
	}{
		{"its own type and interface", "", "", true, ""},
		{"its own type under std's interface", "", "std", true, ""},
		{"its own type under a dependency's interface", "", "fmtlib", true, ""},
		{"a std type under its own interface", "std", "", true, ""},
		{"a dependency's type under its own interface", "shapes", "", true, ""},
		{"a std type under std's interface", "std", "std", false, "std"},
		{"a dependency's type under std's interface", "shapes", "std", false, "package `shapes`"},
		{"a dependency's type under that dependency's interface", "shapes", "shapes", false, "package `shapes`"},
		{"a std type under a dependency's interface", "std", "fmtlib", false, "package `fmtlib`"},
		{"a dependency's type under a third package's interface", "shapes", "fmtlib", false, "package `shapes` or package `fmtlib`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			here, owner := implWriters(tc.typePkg, tc.ifacePkg)
			if here != tc.here || owner != tc.owner {
				t.Errorf("implWriters(%q, %q) = %v, %q; want %v, %q", tc.typePkg, tc.ifacePkg, here, owner, tc.here, tc.owner)
			}
		})
	}
}
