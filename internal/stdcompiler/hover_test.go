package stdcompiler_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/stdcompiler"
)

// TestHoverContentTypesTheFunctionsWrittenForASubtype: `compiler.hover`
// checks the source's declarations completed as a checked tree's are
// (PrepareNodes), so a call of a subtype's `option_from` in the declaring
// file resolves and hover shows the function's signature.
func TestHoverContentTypesTheFunctionsWrittenForASubtype(t *testing.T) {
	for _, tc := range []struct{ call, want string }{
		{"Positive.ˇoption_from(1)", "fn option_from(value: Int) -> Option<Positive>"},
	} {
		source := "subtype Positive Int\n    when fn n -> n > 0\nend\n\nfn main()\n    _ = " + tc.call + "\nend\n"
		h, err := stdcompiler.HoverContent(source, "", nil)
		if err != nil {
			t.Errorf("%s: %v", tc.call, err)
			continue
		}
		if h.Signature != tc.want {
			t.Errorf("%s: signature %q, want %q", tc.call, h.Signature, tc.want)
		}
	}
}
