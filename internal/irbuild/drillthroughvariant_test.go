package irbuild

import "testing"

// TestDrillThroughStructVariant_Runs pins a std enum's struct-shaped variant
// imported by name (`import std::http.Redirects.Follow`) and built
// bare (`Follow{}`), declared defaults filled as the qualified spelling
// fills them. The builder declined the bare head, since no type is named
// `Follow`.
func TestDrillThroughStructVariant_Runs(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const want = "Follow{max: 10}\n" +
		"Follow{max: 3}\n" +
		"Follow{max: 3}\n" +
		"10 3\n"
	got := vmReference(fixture("drillthrough_struct_variant.nomi"))
	if got.stdout != want || got.exit != 0 || got.stderr != "" {
		t.Fatalf("want stdout=%q\ngot  %s", want, got)
	}
}
