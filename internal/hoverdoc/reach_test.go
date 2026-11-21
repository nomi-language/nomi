package hoverdoc

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/analyzedlowering"
)

// A line that fills, found by a walk from what a program's roots do not
// reach, is shown only where no line of a walk that reaches the code is:
// a file two programs hold reads as the one that reaches it says.
func TestAppendReach_AFillingLineYieldsToAReachingOne(t *testing.T) {
	inFile := func(string) bool { return true }
	at := analysis.Pos{Line: 3, Col: 5}
	fill := analyzedlowering.Reached{Path: "rules.nomi", Line: 3, Col: 5, EndLine: 3, EndCol: 9, Text: "Has effects: `std::fs`.", Fills: true}
	reach := analyzedlowering.Reached{Path: "rules.nomi", Line: 3, Col: 5, EndLine: 3, EndCol: 9,
		Text: "Has effects: `std::fs`, which `nomi.toml` allows in `[effects.deps]`."}
	uses := analyzedlowering.Reached{Path: "rules.nomi", Line: 3, Col: 5, EndLine: 3, EndCol: 9, Text: "Uses `App.limit`.", Uses: true}
	for _, tc := range []struct {
		name    string
		reached []analyzedlowering.Reached
		want    string
	}{
		{"a filling line alone", []analyzedlowering.Reached{fill}, "\n\n" + fill.Text},
		{"a filling line before a reaching one", []analyzedlowering.Reached{fill, reach}, "\n\n" + reach.Text},
		{"a reaching line before a filling one", []analyzedlowering.Reached{reach, fill}, "\n\n" + reach.Text},
		{"a filling line beside an app fields line", []analyzedlowering.Reached{fill, uses}, "\n\n" + fill.Text + "\n\n" + uses.Text},
	} {
		if got := AppendReach("", tc.reached, inFile, at, at); got != tc.want {
			t.Errorf("%s: the hover ends with %q; want %q", tc.name, got, tc.want)
		}
	}
}
