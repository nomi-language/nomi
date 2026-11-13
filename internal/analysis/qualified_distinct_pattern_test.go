package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

const qualifiedDistinctKinds = `pub type Items List<Int>

pub type Other List<Int>

pub type Kvs Map<String, Int>

pub type Path Vector<Int>

pub type Pt (Int, Int)

pub type Qt (Int, Int)
`

// A pattern names a distinct type through its module as it names it bare:
// the list, map, vector and constructor prefixes each resolve.
func TestQualifiedDistinctPrefix_Accepted(t *testing.T) {
	src := `import kinds
import kinds as k2

fn f(xs: kinds.Items, m: kinds.Kvs, p: kinds.Path, pt: kinds.Pt) -> Int
    a = case xs
        kinds.Items[x, y] -> x + y
        k2.Items[x, ..] -> x
        _ -> 0
    end
    b = case m
        kinds.Kvs{"a" => v} -> v
        _ -> 0
    end
    c = case p
        kinds.Path[x, .., z] -> x + z
        _ -> 0
    end
    d = case pt
        kinds.Pt((x, y)) -> x + y
    end
    a + b + c + d
end
`
	errs := checkTypedLiteralProject(t, src, map[string]string{"kinds": qualifiedDistinctKinds})
	var real []analysis.TypeError
	for _, e := range errs {
		// The test loader leaves the prelude's re-exports unresolved, at
		// synthesized lines; only errors in the source count.
		if !analysis.IsSynthesizedLine(e.Line) {
			real = append(real, e)
		}
	}
	if len(real) != 0 {
		t.Fatalf("the checker rejects module-qualified distinct patterns:\n%s", joinErrs(real))
	}
}

// A qualified prefix that names another distinct type is still an error.
func TestQualifiedDistinctPrefix_OtherTypeRejected(t *testing.T) {
	cases := []struct{ name, body, want string }{
		{"list", "case xs\n        kinds.Other[x, y] -> x + y\n        _ -> 0\n    end",
			"list pattern prefix kinds.Other does not match scrutinee type Items"},
		{"map", "case m\n        kinds.Items{\"a\" => v} -> v\n        _ -> 0\n    end",
			"map pattern prefix kinds.Items does not match scrutinee type Kvs"},
		{"constructor", "case pt\n        kinds.Qt((x, y)) -> x + y\n    end",
			"distinct type pattern kinds.Qt does not match type Pt"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := "import kinds\n\nfn f(xs: kinds.Items, m: kinds.Kvs, pt: kinds.Pt) -> Int\n    " + tc.body + "\nend\n"
			errs := checkTypedLiteralProject(t, src, map[string]string{"kinds": qualifiedDistinctKinds})
			expectTypedLiteralError(t, errs, tc.want)
		})
	}
}

func joinErrs(errs []analysis.TypeError) string {
	msgs := make([]string, len(errs))
	for i, e := range errs {
		msgs[i] = e.Error()
	}
	return strings.Join(msgs, "\n")
}
