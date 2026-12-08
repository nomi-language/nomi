package analysis

import (
	"fmt"
	"strings"
	"testing"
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
		{"inherent impl", "struct P\n  x: Int\nend\n\nimpl P\n  fn positive(p: P) -> Bool\n    p.x > 0\n  end\nend\n", "6:6 positive -> positive?"},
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
end

impl Check for P
  fn valid?(p: P) -> Bool
    p.x > 0
  end
end

impl P
  fn small?(p: P) -> Bool
    p.x < 3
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
			"1:24 many? -> many: only a function that returns Bool is named with a `?`, and `many?` is an import alias"},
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

// Only a function's name may have a `?`: every other name with one is the
// error, which says what the name names.
func TestPredicateName_NoOtherNameHasOne(t *testing.T) {
	for _, tc := range []struct{ src, what string }{
		{"fn f() -> Int\n  done? = 1\n  done?\nend\n", "`done?` is a binding"},
		{"fn f(ok?: Int) -> Int\n  ok?\nend\n", "`ok?` is a parameter"},
		{"fn f(xs: List<Int>) -> (Int) -> Int\n  fn n? -> n? + 1\nend\n", "`n?` is a parameter"},
		{"fn f(x: (Int, Int)) -> Int\n  (a?, _) = x\n  a?\nend\n", "`a?` is a binding"},
		{"struct P\n  ok?: Int\nend\n", "`ok?` is a struct field"},
		{"enum E\n  A{ok?: Int}\nend\n", "`ok?` is an enum variant field"},
		{"fn f() -> Int\n  a = {ok?: 1, n: 2}\n  a.n\nend\n", "`ok?` is an anon struct field"},
		{"fn f(a: {ok?: Int}) -> Int\n  1\nend\n", "`ok?` is an anon struct field"},
		{"once ready?: Int = 1\n", "`ready?` is a once binding"},
		{"interface I\n  fn get?(c: self, ok?: Int) -> Bool\nend\n", "`ok?` is an interface function parameter"},
	} {
		_, errs := checkSource(tc.src)
		want := "only a function that returns Bool is named with a `?`, and " + tc.what
		found := false
		for _, e := range errs {
			found = found || (e.Code == StrayQuestionMarkCode && e.Message == want)
		}
		if !found {
			t.Errorf("%q: no error %q; got %v", tc.src, want, errs)
		}
	}
}

// An unknown name with a `?` is most often the try operator written as
// another language writes it, so its help says how Nomi writes it.
func TestPredicateName_UnknownNameSuggestsTheTryOperator(t *testing.T) {
	src := "fn f(value: Int) -> Int\n  value?\nend\n"
	_, errs := checkSource(src)
	for _, e := range errs {
		if !strings.Contains(e.Message, "value?") {
			continue
		}
		for _, h := range e.Hints {
			if h == "to propagate a failure, write `value??`" {
				if e.Fix == nil || len(e.Fix.Edits) != 1 || e.Fix.Edits[0].Text != "value??" {
					t.Fatalf("fix = %+v, want one edit writing `value??`", e.Fix)
				}
				return
			}
		}
		t.Fatalf("hints = %v, want the try operator's", e.Hints)
	}
	t.Fatalf("the checker admits an unknown `value?`; got %v", errs)
}
