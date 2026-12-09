package analysis_test

import (
	"slices"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/parser"
)

// A struct pattern names every field of the struct or variant it matches,
// or ends in `..` (spec §10 *Struct Destructuring*). These tests hold the
// rule in each pattern position, for named, variant and anonymous patterns,
// and hold the diagnostic's code, arguments, message and fix.

const partialPatternDecls = `struct User
    name: String
    age: Int
    email: String
end

enum Pay
    Paid {total: Int, at: Int}
    Owed {amount: Int}
    Free
end

struct Wide
    a: Int
    b: Int
    c: Int
    d: Int
    e: Int
    f: Int
    g: Int
end

`

// Every form the rule admits, in every position a pattern stands.
func TestPartialStructPattern_EveryFieldNamedOrARestIsAccepted(t *testing.T) {
	src := partialPatternDecls + `fn age_of(User{age:, ..}: User) -> Int
    age
end

fn main()
    user = User{name: "a", age: 3, email: "e"}
    User{name:, age:, email:} = user
    User{name: n2, ..} = user
    User{name: n3, age: _, email: _} = user
    {email: e2, ..} = user
    pay = Pay.Paid{total: 3, at: 4}
    t = case pay
        .Paid{total:, ..} -> total
        .Owed{amount:}    -> amount
        .Free             -> 0
    end
    bare = case pay
        .Paid{..} -> 1
        Pay.Owed{..} -> 2
        .Free -> 3
    end
    is_paid = pay is .Paid{at: 4, ..}
    if .Paid{total: t2, ..} = pay then
        _ = t2
    end
    nested = case Some(user)
        Some(User{age: 3, ..}) -> 1
        _                      -> 0
    end
    any = case user
        User{..} -> 1
    end
    f = fn (User{name: n4, ..}) -> n4
    {name: n5, age: _, email: _, ..} = user
    _ = (name, age, email, n2, n3, e2, t, bare, is_paid, nested, any, f(user), age_of(user), n5)
end
`
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// Each position reports a pattern that leaves out a field, with the code,
// the fields left out as its arguments, and the message.
func TestPartialStructPattern_AnOmittedFieldIsRejectedInEveryPosition(t *testing.T) {
	for _, tc := range []struct{ name, fns, body, want string }{
		{"a binding", "", "    User{name:} = user\n    _ = name",
			"this User pattern leaves out the fields 'age' and 'email'"},
		{"an anonymous binding", "", "    {name:, age:} = user\n    _ = (name, age)",
			"this struct pattern leaves out the field 'email'"},
		{"a case arm", "", "    _ = case user\n        User{age:} -> age\n    end",
			"this User pattern leaves out the fields 'name' and 'email'"},
		{"a variant arm", "", "    _ = case pay\n        .Paid{total:} -> total\n        _             -> 0\n    end",
			"this .Paid pattern leaves out the field 'at'"},
		{"a qualified variant arm", "", "    _ = case pay\n        Pay.Paid{at:} -> at\n        _             -> 0\n    end",
			"this Pay.Paid pattern leaves out the field 'total'"},
		{"an is test", "", "    _ = pay is .Paid{at: 4}",
			"this .Paid pattern leaves out the field 'total'"},
		{"a pattern if", "", "    if .Paid{total:} = pay then\n        _ = total\n    end",
			"this .Paid pattern leaves out the field 'at'"},
		{"a nested pattern", "", "    _ = case Some(user)\n        Some(User{age: 3}) -> 1\n        _                  -> 0\n    end",
			"this User pattern leaves out the fields 'name' and 'email'"},
		{"a function parameter", "fn age_of(User{age:}: User) -> Int\n    age\nend\n\n", "    _ = age_of(user)",
			"this User pattern leaves out the fields 'name' and 'email'"},
		{"a lambda parameter", "", "    f = fn (User{name:}) -> name\n    _ = f(user)",
			"this User pattern leaves out the fields 'age' and 'email'"},
		{"empty braces over a struct", "", "    _ = case user\n        User{} -> 1\n    end",
			"this User pattern leaves out the fields 'name', 'age' and 'email'"},
		{"past five fields", "", "    Wide{a:} = Wide{a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7}\n    _ = a",
			"this Wide pattern leaves out the fields 'b', 'c', 'd', 'e', 'f' and 1 more"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := partialPatternDecls + tc.fns + "fn main()\n    user = User{name: \"a\", age: 3, email: \"e\"}\n" +
				"    pay = Pay.Paid{total: 3, at: 4}\n    _ = (user, pay)\n" + tc.body + "\nend\n"
			_, errs := checkSourceWithStdlib(src)
			got := partialPatternErrors(errs)
			if len(got) == 0 {
				t.Fatalf("the checker admits a pattern that leaves out a field; errors: %v", errs)
			}
			if len(got) != 1 || got[0].Message != tc.want {
				t.Fatalf("want the one error %q, got %v", tc.want, got)
			}
		})
	}
}

// The arguments are every field left out, in declaration order, past the
// five the message names.
func TestPartialStructPattern_ArgsAreEveryFieldLeftOut(t *testing.T) {
	src := partialPatternDecls + "fn main()\n    Wide{c:} = Wide{a: 1, b: 2, c: 3, d: 4, e: 5, f: 6, g: 7}\n    _ = c\nend\n"
	_, errs := checkSourceWithStdlib(src)
	got := partialPatternErrors(errs)
	if len(got) != 1 {
		t.Fatalf("want one %s error, got %v", analysis.PartialStructPatternCode, errs)
	}
	if want := []string{"a", "b", "d", "e", "f", "g"}; !slices.Equal(got[0].Args, want) {
		t.Fatalf("args %q, want %q", got[0].Args, want)
	}
	if len(got[0].Hints) != 1 || !strings.Contains(got[0].Hints[0], "`a: _`") || !strings.Contains(got[0].Hints[0], "`..`") {
		t.Fatalf("the help names both ways out: %q", got[0].Hints)
	}
}

// The fix ends the pattern with `..`, inside the braces of a pattern that
// names no field. Each fixed program checks, and a variant's help names
// `{..}` first.
func TestPartialStructPattern_TheFixYieldsAProgramThatChecks(t *testing.T) {
	for _, tc := range []struct{ name, body, fixed, firstHint string }{
		{"a field then the rest", "    User{name:} = user\n    _ = name",
			"    User{name:, ..} = user\n    _ = name", ""},
		{"a renamed field", "    User{name: who} = user\n    _ = who",
			"    User{name: who, ..} = user\n    _ = who", ""},
		{"a nested pattern last", "    _ = user is User{age: 3}",
			"    _ = user is User{age: 3, ..}", ""},
		{"empty braces over a struct", "    _ = case user\n        User{} -> 1\n    end",
			"    _ = case user\n        User{..} -> 1\n    end", ""},
		{"empty braces over a variant", "    _ = pay is .Owed{}",
			"    _ = pay is .Owed{..}", "write `.Owed{..}` to match the variant whatever its fields hold"},
		{"empty braces over a qualified variant", "    _ = pay is Pay.Paid{}",
			"    _ = pay is Pay.Paid{..}", "write `Pay.Paid{..}` to match the variant whatever its fields hold"},
		{"a multi-line pattern", "    User{\n        name:,\n        age:,\n    } = user\n    _ = (name, age)",
			"    User{\n        name:,\n        age:, ..,\n    } = user\n    _ = (name, age)", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			head := partialPatternDecls + "fn main()\n    user = User{name: \"a\", age: 3, email: \"e\"}\n" +
				"    pay = Pay.Paid{total: 3, at: 4}\n    _ = (user, pay)\n"
			src := head + tc.body + "\nend\n"
			_, _, errs := checkSourceAsWrittenWithStdlib(src)
			got := partialPatternErrors(errs)
			if len(got) != 1 || got[0].Fix == nil {
				t.Fatalf("want one %s error with a fix, got %v", analysis.PartialStructPatternCode, errs)
			}
			if tc.firstHint != "" && (len(got[0].Hints) == 0 || got[0].Hints[0] != tc.firstHint) {
				t.Fatalf("first help %q, want %q", got[0].Hints, tc.firstHint)
			}
			fixed := parser.ApplyEdits(src, got[0].Fix.Edits)
			if want := head + tc.fixed + "\nend\n"; fixed != want {
				t.Fatalf("fixed source:\n%s\nwant:\n%s", fixed, want)
			}
			_, _, errs = checkSourceAsWrittenWithStdlib(fixed)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the fixed program does not check: %v\n%s", errs, fixed)
			}
		})
	}
}

// A misspelled field is reported alone, not also as a pattern that leaves
// out the field it meant.
func TestPartialStructPattern_AnUnknownFieldIsTheOneError(t *testing.T) {
	src := partialPatternDecls + "fn main()\n    User{nmae:, age:, email:} = User{name: \"a\", age: 3, email: \"e\"}\n    _ = (nmae, age, email)\nend\n"
	_, errs := checkSourceWithStdlib(src)
	expectStdlibError(t, errs, "field nmae not found in type User")
	if got := partialPatternErrors(errs); len(got) != 0 {
		t.Fatalf("an unknown field also reported the fields left out: %v", got)
	}
}

// Outside an opaque struct's file a variant that embeds it shows no field,
// and a pattern of it names none and needs no `..`.
func TestPartialStructPattern_AnOpaqueEmbeddedVariantNeedsNoRest(t *testing.T) {
	main := strings.Replace(opaquePatternHead, "{self, ", "{", 1) + `fn kind(l: Len) -> String
    case l
        .Box{}   -> "box"
        _        -> "other"
    end
end

fn boxed?(l: Len) -> Bool
    l is .Box{..}
end
`
	_, errs := opaqueProject(t, map[string]string{"lib.nomi": opaquePatternLib, "main.nomi": main})
	if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
		t.Fatalf("the checker rejects a field-less pattern of an opaque embedded variant: %v", errs)
	}
}

func partialPatternErrors(errs []analysis.TypeError) []analysis.TypeError {
	var out []analysis.TypeError
	for _, e := range errs {
		if e.Code == analysis.PartialStructPatternCode {
			out = append(out, e)
		}
	}
	return out
}
