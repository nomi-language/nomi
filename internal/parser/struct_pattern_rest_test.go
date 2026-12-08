package parser

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/lexer"
)

// A struct pattern may end in a bare `..`, its Rest, which leaves the
// fields it does not name unmatched (spec §10 *Struct Destructuring*). It
// is read in a case arm, a named pattern, a variant's, an anonymous one and
// one with no field before it.
func TestStructPatternRest_ATrailingDotsIsTheRest(t *testing.T) {
	for arm, fields := range map[string]int{
		"User{name:, ..}":           1,
		"User{name: n, age: _, ..}": 2,
		".Paid{total:, ..}":         1,
		"Pay.Paid{total: 3, ..}":    1,
		"{name:, ..}":               1,
		"User{..}":                  0,
		".Owed{..}":                 0,
		"User{\n        name:,\n        ..,\n    }": 1,
	} {
		sp, ok := caseArmPattern(t, arm).(*ast.StructPattern)
		if !ok || !sp.Rest || len(sp.Fields) != fields || sp.RestLine == 0 || sp.RestCol == 0 {
			t.Errorf("%s: want a struct pattern of %d fields and a rest, got %#v", arm, fields, sp)
		}
	}
	if sp, ok := caseArmPattern(t, "User{name:}").(*ast.StructPattern); !ok || sp.Rest {
		t.Errorf("User{name:}: want no rest, got %#v", sp)
	}
}

// In a binding the pattern is read with its rest, named or anonymous, where
// a struct literal's `..` would be its spread.
func TestStructPatternRest_ABindingTakesIt(t *testing.T) {
	for _, stmt := range []string{"User{name:, ..} = u", "{name:, ..} = u", "{name: n, ..} = u"} {
		nodes := parse(t, "fn f(u: User) -> String\n    "+stmt+"\n    name\nend\n")
		fn := nodes[0].(*ast.FuncDef)
		pb, ok := fn.Body.Stmts[0].(*ast.PatternBinding)
		if !ok {
			t.Fatalf("%s: want a pattern binding, got %T", stmt, fn.Body.Stmts[0])
		}
		if sp, ok := pb.Pattern.(*ast.StructPattern); !ok || !sp.Rest {
			t.Fatalf("%s: want a struct pattern with a rest, got %#v", stmt, pb.Pattern)
		}
	}
}

// The rest binds nothing, comes last and is written once; each is an error
// in a case arm and in a binding. A struct literal's `..` keeps its own
// error.
func TestStructPatternRest_ItBindsNothingAndGoesLastOnce(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"a named rest in an arm", "case u\n    User{name:, ..rest} -> 0\nend",
			"the `..` of a struct pattern binds nothing; write `..` alone"},
		{"a named rest in a binding", "User{name:, ..rest} = u",
			"the `..` of a struct pattern binds nothing; write `..` alone"},
		{"a discarded rest", "case u\n    {name:, .._} -> 0\nend",
			"the `..` of a struct pattern binds nothing; write `..` alone"},
		{"a rest before a field", "case u\n    User{.., name:} -> 0\nend",
			"`..` goes last in a struct pattern"},
		{"a rest before a field in a binding", "User{.., name:} = u",
			"`..` goes last in a struct pattern"},
		{"two rests", "case u\n    User{name:, .., ..} -> 0\nend",
			"a struct pattern takes one `..`"},
		{"a literal's named spread", "x = User{..u}",
			"struct spread `..` has no named form"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := "fn f(u: User) -> Int\n    " + strings.ReplaceAll(tc.src, "\n", "\n    ") + "\n    0\nend\n"
			if got := parseError(t, src).Error(); !strings.Contains(got, tc.want) {
				t.Fatalf("got %q, want %q", got, tc.want)
			}
		})
	}
}

// A named rest's error carries the fix that drops the name.
func TestStructPatternRest_ANamedRestIsFixedByDroppingTheName(t *testing.T) {
	src := "fn f(u: User) -> Int\n    case u\n        User{name:, ..rest} -> 0\n    end\nend\n"
	_, errs := ParseWithRecovery(lexer.Lex(src))
	for _, e := range errs {
		if strings.Contains(e.Message, "binds nothing") {
			if e.Fix == nil {
				t.Fatal("the error carries no fix")
			}
			if got := ApplyEdits(src, e.Fix.Edits); !strings.Contains(got, "User{name:, ..} -> 0") {
				t.Fatalf("fixed source:\n%s", got)
			}
			return
		}
	}
	t.Fatalf("no error for a named rest: %v", errs)
}
