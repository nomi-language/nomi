package irbuild

import (
	"strings"
	"testing"
)

// Field access on a value whose static type does not name the storage.
//
// The one case is an enum: the static type names several variants and only
// the run-time tag says which one is here, so the read is a tag switch. An
// interface value and a type parameter have no fields, which the checker
// enforces.

// TestFieldRead_TheCheckerWallsOffThreeBackstops is the witness for the
// unreachable guards in `fieldAccess`: `field access on a scalar`,
// `field access on a distinct type`, and the residue of `field access on an
// enum`. They are unreachable because the checker walls them off, not because
// the builder is careful. That is a claim about another package, so it is
// asserted here: if the front end admits one of these, this test fails and
// names the backstop that would fire.
//
// Constructed rather than found, because a corpus cannot contain a program that
// does not type-check.
func TestFieldRead_TheCheckerWallsOffThreeBackstops(t *testing.T) {
	cases := []struct {
		backstop string
		src      string
		want     string
	}{
		{"field access on a scalar",
			"fn read(n: Int) -> Int\n  n.x\nend\n",
			"Int has no field 'x'"},
		{"field access on a distinct type (over a scalar)",
			"type M Int end\n\nfn read(m: M) -> Int\n  m.n\nend\n",
			"'M' has no field 'n'"},
		{"field access on a distinct type (wrapping a struct)",
			"struct C\n  r: Float\nend\n\ntype W C end\n\nfn read(w: W) -> Float\n  w.r\nend\n",
			"'W' has no field 'r'"},
		{"field access on an enum (no variant supplies the name)",
			"enum E\n  V Int\nend\n\nfn read(e: E) -> Int\n  e.V\nend\n",
			"enum 'E' has no field 'V'"},
		{"field access on an interface value",
			"fn read(d: Display) -> String\n  d.name\nend\n",
			"interface 'Display' has no field 'name'"},
		{"field access on a bounded type parameter",
			"fn read<T>(x: T) -> String where T: Display\n  x.name\nend\n",
			"type parameter `T` has no field 'name'"},
	}
	for _, tc := range cases {
		t.Run(tc.backstop, func(t *testing.T) {
			_, err := AnalyzeSource("main", tc.src)
			if err == nil {
				t.Fatalf("the front end ADMITS this, so irbuild's %q backstop is live and untested", tc.backstop)
			}
			if !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("rejected for another reason, so the wall is not the one this pins: %v", err)
			}
		})
	}
}

// A field read off a value `!` unwraps or `?` passes through runs: the
// unwrapped value is lowered once and its field projected, as a call's result
// is.
func TestFieldRead_OffAnUnwrapOrATry(t *testing.T) {
	irRunSource(t, `import std::io

struct P
    x: Int
end

fn get(n: Int) -> Option<P>
    Some(P{x: n})
end

fn found(n: Int) -> Result<Int, String>
    Ok(n + 1)
end

fn twice(n: Int) -> Option<Int>
    Some((try get(n)).x * 2)
end

fn main()
    io.print(Int.to_string((must get(3)).x))
    io.print(Int.to_string(must twice(4)))
    io.print(Int.to_string(must found(1)))
end
`, "3\n8\n2\n")
}
