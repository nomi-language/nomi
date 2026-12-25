package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A test's full name is its group's, with the row's label under a group's
// `subtests` block, and then its own. A second test of one full name is an
// error at its name, and tests that share only part of it are not.
func TestDuplicateTestNames(t *testing.T) {
	rows := func(group, rows string) string {
		return fmt.Sprintf("group %q\n    subtests %s, row\n        test \"t\"\n            assert row == row\n        end\n    end\nend\n", group, rows)
	}
	group := func(name string) string {
		return fmt.Sprintf("group %q\n    test \"t\"\n        assert 1 == 1\n    end\nend\n", name)
	}
	single := "test \"t\"\n    assert 1 == 1\nend\n"
	for _, tc := range []struct{ name, src, want string }{
		{"two tests", single + single, `4:6 duplicate test name "t"; first declared at line 1`},
		{"three tests", single + single + single, `4:6 duplicate test name "t"; first declared at line 1` + "\n" +
			`7:6 duplicate test name "t"; first declared at line 1`},
		{"two groups of one name", group("g") + group("g"), `7:10 duplicate test name "g / t"; first declared at line 2`},
		{"two groups", group("g") + group("h") + single, ""},
		{"rows that differ", rows("g", `["a"]`) + rows("g", `["b"]`), ""},
		{"rows of one name", rows("g", `["a"]`) + rows("g", `["b", "a"]`), `10:14 duplicate test name "g [a] / t"; first declared at line 3`},
		{"one row twice", rows("g", `["a", "a"]`), `3:14 duplicate test name "g [a] / t"; first declared at line 3`},
		{"a row and a group", rows("g", `["a"]`) + group("g [a]"), `9:10 duplicate test name "g [a] / t"; first declared at line 3`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var got []string
			for _, e := range checkWithStdlib(tc.src) {
				got = append(got, fmt.Sprintf("%d:%d %s", e.Line, e.Col, e.Message))
				if e.Code != analysis.DuplicateTestNameCode {
					t.Errorf("code %q, want %q", e.Code, analysis.DuplicateTestNameCode)
				}
			}
			if strings.Join(got, "\n") != tc.want {
				t.Errorf("errors:\n%s\nwant:\n%s", strings.Join(got, "\n"), tc.want)
			}
		})
	}
}
