package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
)

// checkParsedWithStdlib checks src against the stdlib, failing the test if
// src does not parse, so a source the parser cut short never passes as
// checked.
func checkParsedWithStdlib(t *testing.T, src string) []analysis.TypeError {
	t.Helper()
	if _, perrs := parser.ParseWithRecovery(lexer.Lex(src)); len(perrs) > 0 {
		t.Fatalf("the source does not parse: %v\n%s", perrs, src)
	}
	_, errs := checkSourceWithStdlib(src)
	return errs
}

// A value's name may end in `?` when it holds a Bool or a function that
// returns Bool, wherever the name is declared, and is written with its `?`
// wherever it is used. A Bool value named without one is accepted too.
func TestPredicateName_BoolValuesMayHaveOne(t *testing.T) {
	for _, tc := range []struct{ name, src string }{
		{"binding", "fn hit?(x: Int, y: Int) -> Bool\n    near_x? = x > -50 and x < 50\n    near_y? = y > -30 and y < 30\n\n    near_x? and near_y?\nend\n"},
		{"annotated binding", "fn f?() -> Bool\n    ok?: Bool = True\n    ok?\nend\n"},
		{"without a question mark", "fn f?() -> Bool\n    done = True\n    done\nend\n"},
		{"tuple pattern", "fn f?() -> Bool\n    (a?, b) = (True, 1)\n    a? and b > 0\nend\n"},
		{"case pattern", "fn f?(m: Option<Bool>) -> Bool\n    case m\n        Some(s?) -> s?\n        None -> False\n    end\nend\n"},
		{"if pattern", "fn f?(m: Option<Bool>) -> Bool\n    if Some(q?) = m then q? else False\nend\n"},
		{"as name", "fn f?(b: Bool) -> Bool\n    case b\n        True as t? -> t?\n        False -> False\n    end\nend\n"},
		{"list element", "fn f?(xs: List<Bool>) -> Bool\n    case xs\n        [first?, ..] -> first?\n        [] -> False\n    end\nend\n"},
		{"parameter and named argument", "fn shout(text: String, loud?: Bool = False) -> String\n    if loud? then \"${text}!\" else text\nend\n\nfn f() -> String\n    shout(\"a\", loud?: True)\nend\n"},
		{"parameter pattern", "fn f?((a?, _n): (Bool, Int)) -> Bool\n    a?\nend\n"},
		{"lambda parameter", "fn f(xs: List<Bool>) -> Int\n    xs |> Iter.filter(fn on? -> on?) |> Iter.count()\nend\n"},
		{"struct field", "struct User\n    name: String\n    admin?: Bool\nend\n\nfn f?(admin?: Bool) -> Bool\n    a = User{name: \"a\", admin?:}\n    b = {..a, admin?: False}\n    User{admin?: was?, ..} = b\n    a.admin? and was? and Iter.any_match?([a, b], fn u -> u.admin?)\nend\n"},
		{"struct pattern pun", "struct User\n    admin?: Bool\nend\n\nfn f?(u: User) -> Bool\n    User{admin?:} = u\n    admin?\nend\n"},
		{"variant field", "enum Door\n    Gate {open?: Bool}\nend\n\nfn f?(d: Door) -> Bool\n    case d\n        .Gate{open?:} -> open?\n    end\nend\n"},
		{"anonymous struct field", "fn f?(box: {ok?: Bool}) -> Bool\n    a = {ok?: True, n: 1}\n    box.ok? and a.ok?\nend\n"},
		{"once", "once ready?: Bool = False\n\nfn f?() -> Bool\n    ready?\nend\n"},
		{"predicate function binding", "fn f?() -> Bool\n    even? = fn n: Int -> Int.remainder(n, 2) == 0\n    even?(4)\nend\n"},
		{"predicate function parameter", "fn keep(xs: List<Int>, pick?: (Int) -> Bool) -> List<Int>\n    if pick?(0) then xs else (xs |> Iter.filter(pick?) |> Iter.to_list())\nend\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			expectNoStdlibErrors(t, checkParsedWithStdlib(t, tc.src))
		})
	}
}

// A value's name with a `?` whose type is anything but Bool or a function
// that returns Bool is the error, which names what the name names and its
// type, with a fix that drops the `?`. Only Bool itself counts.
func TestPredicateName_ValueOfAnotherTypeHasNone(t *testing.T) {
	for _, tc := range []struct{ name, src, stray, what string }{
		{"Int binding", "fn f() -> Int\n    size? = 1\n    size?\nend\n", "size?", "a binding of type `Int`"},
		{"Int parameter", "fn f(size?: Int) -> Int\n    size?\nend\n", "size?", "a parameter of type `Int`"},
		{"String field", "struct P\n    name?: String\nend\n", "name?", "a field of type `String`"},
		{"Int variant field", "enum E\n    A {n?: Int}\nend\n", "n?", "a field of type `Int`"},
		{"Int once", "once count?: Int = 1\n", "count?", "a once binding of type `Int`"},
		{"Option<Bool> binding", "fn f() -> Option<Bool>\n    maybe?: Option<Bool> = Some(True)\n    maybe?\nend\n", "maybe?", "a binding of type `Option<Bool>`"},
		{"subtype of Bool binding", "subtype Yes Bool\n    when fn b -> b\nend\n\nfn f() -> Yes\n    yes?: Yes = True\n    yes?\nend\n", "yes?", "a binding of type `Yes`"},
		{"function returning Int", "fn f() -> Int\n    inc? = fn n: Int -> n + 1\n    inc?(1)\nend\n", "inc?", "a binding of type `(Int) -> Int`"},
		{"pattern name", "fn f() -> Int\n    (k?, _) = (1, 2)\n    k?\nend\n", "k?", "a binding of type `Int`"},
		{"list rest", "fn f?(xs: List<Bool>) -> Bool\n    case xs\n        [_, ..rest?] -> List.empty?(rest?)\n        [] -> False\n    end\nend\n", "rest?", "a binding of type `List<Bool>`"},
		{"lambda parameter", "fn f(xs: List<Int>) -> List<Int>\n    xs |> Iter.map(fn n? -> n? + 1) |> Iter.to_list()\nend\n", "n?", "a parameter of type `Int`"},
		{"type parameter field", "struct Box<T>\n    ok?: T\nend\n", "ok?", "a field of type `T`"},
		{"anonymous struct literal field", "fn f() -> Int\n    a = {ok?: 1, n: 2}\n    a.n\nend\n", "ok?", "an anon struct field of type `Int`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkParsedWithStdlib(t, tc.src)
			want := "a name ends in `?` only when it holds a Bool or a function that returns Bool, and `" + tc.stray + "` is " + tc.what
			var found *analysis.TypeError
			for i := range errs {
				if errs[i].Code == analysis.StrayQuestionMarkCode && errs[i].Message == want {
					found = &errs[i]
				}
			}
			if found == nil {
				t.Fatalf("no error %q; got %v", want, errs)
			}
			bare := strings.TrimSuffix(tc.stray, "?")
			if strings.Join(found.Args, ",") != tc.stray+","+bare {
				t.Errorf("args = %v, want [%s %s]", found.Args, tc.stray, bare)
			}
			if fix := found.Fix; fix == nil || !fix.Rename || len(fix.Edits) != 1 || fix.Edits[0].Text != bare {
				t.Errorf("fix = %+v, want one rename edit to %q", fix, bare)
			}
		})
	}
}
