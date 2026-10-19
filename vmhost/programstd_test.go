package vmhost

import (
	"strings"
	"testing"
)

// A reference editor of a std module lowered with its program runs in the
// module's scope, typed literal included, and with the module's own names
// imported in its context, as a module page's editors are.
func TestProgramStd_AReferenceEditorRuns(t *testing.T) {
	for _, c := range []struct{ name, context string }{
		{"in the module's scope", ""},
		{"with the module imported", "import std/uuid.{self, Uuid}"},
	} {
		t.Run(c.name, func(t *testing.T) {
			var out strings.Builder
			body := "id = Uuid`0190A0B2-7F3C-7C3E-8A1B-1F2E3D4C5B6A`\n" +
				"assert Uuid.parse(\"0190a0b2-7f3c-7c3e-8a1b-1f2e3d4c5b6a\") == Ok(id)\n" +
				"assert Uuid.version(id) == 7\n" +
				"io.print(Debug.inspect(id))\n"
			cases, err := StdlibReference("uuid", "import std/io\n"+body, c.context, &out)
			if err != nil {
				t.Fatal(err)
			}
			if len(cases) != 1 || cases[0].Err != nil || len(cases[0].Blocked) > 0 {
				t.Fatalf("cases %+v\n%s", cases, out.String())
			}
			if want := "Uuid`0190a0b2-7f3c-7c3e-8a1b-1f2e3d4c5b6a`\n"; cases[0].Output != want {
				t.Errorf("output %q, want %q", cases[0].Output, want)
			}
		})
	}
}
