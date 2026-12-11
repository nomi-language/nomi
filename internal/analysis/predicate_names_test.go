package analysis

import (
	"fmt"
	"sort"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/parser"
)

// predicateErrors are the errors of errs with code, as "line:col name ->
// want: message".
func predicateErrors(errs []TypeError, code string) []string {
	var out []string
	for _, e := range errs {
		if e.Code == code {
			out = append(out, fmt.Sprintf("%d:%d %s -> %s: %s", e.Line, e.Col, e.Args[0], e.Args[1], e.Message))
		}
	}
	return out
}

// The error at a function that returns Bool named without a `?` names the
// name it should have, and its fix renames the declaration.
func TestPredicateName_MissingQuestionMark(t *testing.T) {
	src := "fn small(n: Int) -> Bool\n  n < 3\nend\n"
	_, errs := checkSource(src)
	var found *TypeError
	for i := range errs {
		if errs[i].Code == MissingQuestionMarkCode {
			found = &errs[i]
		}
	}
	if found == nil {
		t.Fatalf("the checker admits `fn small(n: Int) -> Bool`; got %v", errs)
	}
	if want := "a function that returns Bool is named with a `?`: `small` is `small?`"; found.Message != want {
		t.Errorf("message = %q, want %q", found.Message, want)
	}
	if found.Line != 1 || found.Col != 4 || strings.Join(found.Args, ",") != "small,small?" {
		t.Errorf("at %d:%d with args %v, want 1:4 with [small small?]", found.Line, found.Col, found.Args)
	}
	fix := found.Fix
	if fix == nil || !fix.Rename || len(fix.Edits) != 1 {
		t.Fatalf("fix = %+v, want one rename edit", fix)
	}
	e := fix.Edits[0]
	if fix.Title != "Rename to `small?`" || e.Text != "small?" || e.Start.Line != 1 || e.Start.Col != 4 || e.End.Line != 1 || e.End.Col != 9 {
		t.Errorf("fix %q replaces %d:%d-%d:%d with %q, want \"Rename to `small?`\" replacing 1:4-1:9 with \"small?\"",
			fix.Title, e.Start.Line, e.Start.Col, e.End.Line, e.End.Col, e.Text)
	}
}

// The error at a name with a `?` that is not a function returning Bool says
// what the name names, and its fix drops the `?`.
func TestPredicateName_StrayQuestionMark(t *testing.T) {
	src := "fn size?(n: Int) -> Int\n  n\nend\n"
	_, errs := checkSource(src)
	var found *TypeError
	for i := range errs {
		if errs[i].Code == StrayQuestionMarkCode {
			found = &errs[i]
		}
	}
	if found == nil {
		t.Fatalf("the checker admits `fn size?(n: Int) -> Int`; got %v", errs)
	}
	if want := "only a function that returns Bool is named with a `?`, and `size?` is a function that returns `Int`"; found.Message != want {
		t.Errorf("message = %q, want %q", found.Message, want)
	}
	if strings.Join(found.Args, ",") != "size?,size" || len(found.Hints) != 1 || found.Hints[0] != "name it `size`" {
		t.Errorf("args %v hints %v, want [size? size] and the hint \"name it `size`\"", found.Args, found.Hints)
	}
	fix := found.Fix
	if fix == nil || !fix.Rename || len(fix.Edits) != 1 || fix.Edits[0].Text != "size" || fix.Edits[0].End.Col != 9 {
		t.Fatalf("fix = %+v, want one rename edit to `size` over 1:4-1:9", fix)
	}
}

// Every form of function declaration is held to the rule both ways.
func TestPredicateName_EveryFunctionForm(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"file-level", "fn ok(n: Int) -> Bool\n  n > 0\nend\n", "1:4 ok -> ok?"},
		{"nested", "fn outer?() -> Bool\n  fn inner(n: Int) -> Bool\n    n > 0\n  end\n  inner(1)\nend\n", "2:6 inner -> inner?"},
		{"host", "host fn ready() -> Bool\n", "1:9 ready -> ready?"},
		{"export", "export fn ready() -> Bool\n  True\nend\n", "1:11 ready -> ready?"},
		{"interface", "interface Check\n  fn valid(c: self) -> Bool\nend\n", "2:6 valid -> valid?"},
		{"type body", "struct P\n  x: Int\n\n  fn positive(p: P) -> Bool\n    p.x > 0\n  end\nend\n", "4:6 positive -> positive?"},
		{"generic", "fn same<T>(a: T, b: T) -> Bool where T: Equatable\n  a == b\nend\n", "1:4 same -> same?"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSource(tc.src)
			got := strings.Join(predicateErrors(errs, MissingQuestionMarkCode), "\n")
			if !strings.HasPrefix(got, tc.want+":") {
				t.Fatalf("got %q, want an error starting %q; all errors: %v", got, tc.want, errs)
			}
		})
	}
	for _, tc := range []struct{ name, src, want string }{
		{"file-level", "fn count?(n: Int) -> Int\n  n\nend\n", "1:4 count? -> count"},
		{"nested", "fn outer() -> Int\n  fn inner?() -> Int\n    1\n  end\n  inner?()\nend\n", "2:6 inner? -> inner"},
		{"interface", "interface Sized\n  fn size?(c: self) -> Int\nend\n", "2:6 size? -> size"},
		{"unit", "fn log?(n: Int)\n  _ = n\nend\n", "1:4 log? -> log"},
	} {
		t.Run("stray "+tc.name, func(t *testing.T) {
			_, errs := checkSource(tc.src)
			got := strings.Join(predicateErrors(errs, StrayQuestionMarkCode), "\n")
			if !strings.HasPrefix(got, tc.want+":") {
				t.Fatalf("got %q, want an error starting %q; all errors: %v", got, tc.want, errs)
			}
		})
	}
}

// A `?` is written wherever a function is named: its call, a qualified name,
// the function passed by name and a capture's callee. An impl's function has
// its interface's name and is checked there.
func TestPredicateName_WrittenWhereverTheFunctionIsNamed(t *testing.T) {
	src := `interface Check
  fn valid?(c: self) -> Bool
end

struct P
  x: Int

  fn small?(p: P) -> Bool
    p.x < 3
  end
end

impl Check for P
  fn valid?(p: P) -> Bool
    p.x > 0
  end
end

fn positive?(n: Int) -> Bool
  n > 0
end

fn apply?(f: (Int) -> Bool, n: Int) -> Bool
  f(n)
end

fn all?(p: P) -> Bool
  positive?(p.x) and Check.valid?(p) and P.small?(p) and apply?(positive?, 1) and apply?(&positive?(&1), 2)
end
`
	_, errs := checkSource(src)
	expectNoErrors(t, errs)
}

// An imported function keeps its `?`, and so does an alias of it; an alias
// of a name without one has none.
func TestPredicateName_ImportsAndAliases(t *testing.T) {
	other := map[string]string{"other": "pub fn ready?() -> Bool\n  True\nend\n\npub fn count() -> Int\n  1\nend\n"}
	for _, tc := range []struct{ name, src, code, want string }{
		{"imported", "import other.{ready?}\n\nfn go?() -> Bool\n  ready?()\nend\n", "", ""},
		{"alias", "import other.{ready? as set?}\n\nfn go?() -> Bool\n  set?()\nend\n", "", ""},
		{"qualified", "import other\n\nfn go?() -> Bool\n  other.ready?()\nend\n", "", ""},
		{"alias without", "import other.{ready? as set}\n\nfn go?() -> Bool\n  set()\nend\n", MissingQuestionMarkCode, "1:25 set -> set?"},
		{"alias with stray", "import other.{count as many?}\n\nfn go() -> Int\n  many?()\nend\n", StrayQuestionMarkCode,
			"1:24 many? -> many: a name ends in `?` only when it holds a Bool or a function that returns Bool, and `many?` is an import alias"},
		{"module alias", "import other as o?\n\nfn go() -> Int\n  o?.count()\nend\n", StrayQuestionMarkCode, "1:17 o? -> o"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithModules(t, tc.src, other)
			if tc.code == "" {
				expectNoErrors(t, errs)
				return
			}
			got := strings.Join(predicateErrors(errs, tc.code), "\n")
			if !strings.HasPrefix(got, tc.want) {
				t.Fatalf("got %q, want an error starting %q; all errors: %v", got, tc.want, errs)
			}
		})
	}
}

// A name takes the `?` written against it, so an unknown `value?` where
// `value` is in scope, and an unknown field `body?` where the field `body`
// is the type's, is a try written without its parentheses: the help and the
// fix write `try value` and `(resp.body)?`.
func TestPredicateName_UnknownNameSuggestsTheTryOperator(t *testing.T) {
	for _, tc := range []struct{ name, src, code, hint, fixed string }{
		{"a parameter",
			"fn f(value: Option<Int>) -> Option<Int>\n  Some(value? + 1)\nend\n",
			UndefinedVariableCode, "to pass up `value`'s failure, write `try value`",
			"fn f(value: Option<Int>) -> Option<Int>\n  Some(try value + 1)\nend\n"},
		{"a binding",
			"fn f(xs: List<Int>) -> Option<Int>\n  found = List.first(xs)\n  Some(found?)\nend\n",
			UndefinedVariableCode, "to pass up `found`'s failure, write `try found`",
			"fn f(xs: List<Int>) -> Option<Int>\n  found = List.first(xs)\n  Some(try found)\nend\n"},
		{"a field",
			"struct Resp\n  body: Option<String>\nend\n\nfn f(resp: Resp) -> Option<String>\n  Some(resp.body?)\nend\n",
			NoFieldCode, "to pass up `resp.body`'s failure, write `try resp.body`",
			"struct Resp\n  body: Option<String>\nend\n\nfn f(resp: Resp) -> Option<String>\n  Some(try resp.body)\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSource(tc.src)
			var found *TypeError
			for i := range errs {
				if errs[i].Code == tc.code {
					found = &errs[i]
				}
			}
			if found == nil {
				t.Fatalf("the checker admits the unknown name; got %v", errs)
			}
			if len(found.Hints) != 1 || found.Hints[0] != tc.hint {
				t.Errorf("hints = %q, want %q", found.Hints, tc.hint)
			}
			if found.Fix == nil {
				t.Fatalf("no fix")
			}
			if got := applyFixEdits(tc.src, found.Fix); got != tc.fixed {
				t.Errorf("the fix writes\n%s\nwant\n%s", got, tc.fixed)
			}
			// This checker has no std, so Option names nothing here; the
			// fixed source reads the name or the field it meant.
			_, errs = checkSource(applyFixEdits(tc.src, found.Fix))
			for _, e := range errs {
				if e.Code == UndefinedVariableCode || e.Code == NoFieldCode {
					t.Errorf("the fixed source still reads an unknown name: %v", e)
				}
			}
		})
	}
}

// An unknown `value?` with no `value` in scope gets no try help.
func TestPredicateName_UnknownNameWithoutItsBaseGetsNoTryHelp(t *testing.T) {
	_, errs := checkSource("fn f() -> Option<Int>\n  Some(value?)\nend\n")
	for _, e := range errs {
		if e.Code == UndefinedVariableCode {
			for _, h := range e.Hints {
				if strings.Contains(h, "failure") {
					t.Errorf("hint %q names a try on a name that is not in scope", h)
				}
			}
			return
		}
	}
	t.Fatalf("the checker admits an unknown `value?`; got %v", errs)
}

// applyFixEdits is src with fix's edits applied.
func applyFixEdits(src string, fix *parser.Fix) string {
	starts := []int{0}
	for i, c := range src {
		if c == '\n' {
			starts = append(starts, i+1)
		}
	}
	at := func(p parser.Pos) int { return starts[p.Line-1] + p.Col - 1 }
	edits := append([]parser.Edit(nil), fix.Edits...)
	sort.Slice(edits, func(i, j int) bool { return at(edits[i].Start) > at(edits[j].Start) })
	for _, e := range edits {
		src = src[:at(e.Start)] + e.Text + src[at(e.End):]
	}
	return src
}
