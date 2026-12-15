package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// `old` in a field's or key's new value in an update is the value already
// there (current_value.go). Each case marks with ‸ where its one diagnostic
// is reported and gives its whole text. A case fails when the source is
// admitted.
func TestCurrentValueOld_Diagnostics(t *testing.T) {
	const undefined = "undefined variable 'old'\n" +
		"help: `old` is the value a field already holds only in that field's new value inside an update, as in `{..user, visits: old + 1}`"
	const missingInt = "a missing key leaves `old` no Int to read\n" +
		"help: the map may lack the key, and only a collection has a value to start from there, the empty one; to give a missing key a value, use `Map.update(m, key, default, f)`"
	const keeps = "a field or key whose value is `old` keeps the value it holds; leave it out"
	const ambiguous = "`old` here could be the binding `old` or the value this field holds; rename the binding\n" +
		"help: in the value of a field or key of an update, `old` is the value already there, so a binding named `old` cannot be read there"
	const inPatch = "`old` is not the value a field holds in a `Struct.update` patch\n" +
		"help: write the update as a literal, `{..base, field: f(old)}`, where `old` is the value the field holds"
	cases := []struct{ name, body, want string }{
		{"a binding", "  _a = ‸old + 1", undefined},
		{"a call argument", "  _a = String.trim(‸old)", undefined},
		{"a binding after an update", "  _a = {..ada(), name: old + \"!\"}\n  _b = ‸old + 1", undefined},
		{"a named struct literal's field", `  _a = Address{street: ‸old, city: "x"}`, undefined},
		{"a plain struct literal's field", `  _a = {street: ‸old, city: "x"}`, undefined},
		{"a patch passed to another function's Partial<T>", `  _a = take({name: ‸old + "!"})`, undefined},
		{"a map entry before every spread", "  m = {\"a\" => 1}\n  _a = {\"b\" => ‸old, ..m}", undefined},
		{"an Int at a key the map may lack", "  m = {\"a\" => 1}\n  _a = {..m, \"a\" => ‸old + 1}", missingInt},
		{"an Int under a key the map may lack", "  m = {\"a\" => {\"b\" => 1}}\n  _a = {..m, \"a\" => {.., \"b\" => ‸old + 1}}", missingInt},
		{"a field whose value is `old`", `  _a = {..ada(), name: ‸old}`, keeps},
		{"a whole value at the field is the field's type", `  _a = {..ada(), address: {street: ‸old, city: "x"}}`,
			"field 'street' of Address: expected String, got Address"},
		{"the wrong type", `  _a = {..ada(), name: old ‸+ 1}`, "`+` needs two values of one type, and these are String and Int"},
		{"a binding named old", "  old = \"x\"\n  _a = {..ada(), name: ‸old + \"!\"}", ambiguous},
		{"the base named old", "  old = ada()\n  _a = {..old, name: ‸old + \"!\"}", ambiguous},
		{"a lambda's parameter named old", `  _a = {..ada(), name: Some("x") |> Option.map(fn old -> ‸old) |> Option.with_default("")}`, ambiguous},
		{"a spread of old in a nested update", `  _a = {..ada(), address: {..‸old, city: "x"}}`,
			"`..old` is the value this field holds: write `..`"},
		{"a spread of old where a binding is named old", "  old = ada().address\n  _a = {..ada(), address: {..‸old, city: \"x\"}}", ambiguous},
		{"a Struct.update patch", `  _a = Struct.update(ada(), {name: ‸old + "!"})`, inPatch},
		{"a Struct.update patch where a binding is named old", "  old = \"x\"\n  _a = Struct.update(ada(), {name: ‸old + \"!\"})", ambiguous},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := currentValueDecls + "fn main()\n" + tc.body + "\nend\n"
			line, col := markerPos(t, src)
			src = strings.Replace(src, "‸", "", 1)
			_, errs := checkSourceWithStdlib(src)
			if len(errs) == 0 {
				t.Fatalf("the front end admits this")
			}
			for _, e := range errs {
				if e.Line == line && e.Col == col && diagText(e) == tc.want {
					if len(errs) != 1 {
						t.Fatalf("want one diagnostic, got %d: %s", len(errs), allText(errs))
					}
					if tc.want == ambiguous && e.Code != analysis.OldBindingCode {
						t.Errorf("code = %q, want %q", e.Code, analysis.OldBindingCode)
					}
					return
				}
			}
			t.Fatalf("want at %d:%d\n  %s\ngot\n  %s", line, col, tc.want, allText(errs))
		})
	}
}

// The forms the rules admit.
func TestCurrentValueOld_Admitted(t *testing.T) {
	for name, body := range map[string]string{
		"arithmetic and a call":            `  _a = {..ada(), name: String.trim(old) + "!"}`,
		"nested updates":                   `  _a = {..ada(), address: {.., street: String.trim(old), city: old + "!"}}`,
		"a pipe":                           `  _a = {..ada(), tags: old |> Iter.filter(fn t -> t != "x") |> Iter.to_list()}`,
		"a lambda":                         `  _a = {..ada(), name: Some("x") |> Option.map(fn s -> s + old) |> Option.with_default("")}`,
		"a nested update in a patch":       `  _a = Struct.update(ada(), {address: {.., city: old + "!"}})`,
		"a list at a key the map may lack": "  m = {\"a\" => [1]}\n  _a = {..m, \"a\" => old + [2], \"b\" => [0, ..]}",
		"a map key's value":                "  m = {\"a\" => {\"b\" => 1}}\n  _a = {..m, \"a\" => Map.put(old, \"c\", 2), \"d\" => {.., \"e\" => 1}}",
		"a vector":                         `  _a = {..ada(), recent: Vector.push(old, 1)}`,
		"an if":                            `  _a = {..ada(), name: if old == "" then "?" else old}`,
		"a line end":                       "  _a = {\n    ..ada(),\n    name: String.trim(\n      old\n    ),\n  }",
		"old as a name outside updates":    "  old = ada()\n  _a = {..old, name: \"x\"}\n  _b = {street: old.name, city: \"x\"}\n  _c = old.name",
		"a parameter named old":            "  _a = Some(1) |> Option.map(fn old -> old + 1)",
	} {
		t.Run(name, func(t *testing.T) {
			src := currentValueDecls + "fn main()\n" + body + "\nend\n"
			if _, errs := checkSourceWithStdlib(src); len(errs) != 0 {
				t.Fatalf("the front end rejects this: %s", allText(errs))
			}
		})
	}
}

// Each `old` has the type of the field or key it belongs to: the innermost
// one whose value holds it.
func TestCurrentValueOld_Types(t *testing.T) {
	src := currentValueDecls + "fn main()\n" +
		"  _a = {..ada(), address: {.., street: String.trim(old)}, tags: old + [\"x\"], name: Some(\"x\") |> Option.map(fn s -> s + old) |> Option.with_default(\"\")}\n" +
		"end\n"
	fa, nodes, errs := checkSourceNodesWithStdlib(src)
	if len(errs) != 0 {
		t.Fatalf("the front end rejects this: %s", allText(errs))
	}
	var got []string
	for _, n := range nodes {
		ast.Inspect(n, func(n ast.Node) bool {
			if cv, ok := n.(*ast.CurrentValue); ok {
				ty := fa.ExprTypes[cv]
				if ty == nil {
					got = append(got, "nil")
				} else {
					got = append(got, analysis.ResolveTypeVar(ty).String())
				}
			}
			return true
		})
	}
	want := "String Address List<String> String"
	if strings.Join(got, " ") != want {
		t.Errorf("types = %q, want %q", strings.Join(got, " "), want)
	}
}

// An `old` in a field's or key's value belongs to its update whatever the
// types, so an update that cannot be checked reports only what stopped it,
// never that its `old` is outside an update. Each case gives the one error
// it reports.
func TestCurrentValueOld_InAnUpdateThatFails(t *testing.T) {
	cases := []struct{ name, head, body, want string }{
		{"a base of an unknown type", "",
			"fn helper(r: Missing) -> Person\n  {..r, name: Some(old) |> Option.with_default(\"\")}\nend\n",
			`unknown type "Missing"`},
		{"a base from a module that is not there", "import std::no_such_module\n\n",
			"fn helper(r: no_such_module.Req) -> Person\n  {..r, name: String.trim(old)}\nend\n",
			`unknown type "no_such_module.Req"`},
		{"an undefined base", "",
			"fn helper() -> Person\n  {..nobody, name: String.trim(old), address: {.., city: old + \"!\"}}\nend\n",
			"undefined variable 'nobody'"},
		{"a field the struct lacks", "",
			"fn helper() -> Person\n  {..ada(), title: String.trim(old)}\nend\n",
			"Person has no field 'title'"},
		{"a map base of an unknown type", "",
			"fn helper(m: Missing) -> Int\n  _a = {..m, \"a\" => old + 1}\n  1\nend\n",
			`unknown type "Missing"`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			src := tc.head + currentValueDecls + tc.body + "fn main()\n  _a = 1\nend\n"
			_, errs := checkSourceWithStdlib(src)
			if len(errs) == 0 {
				t.Fatalf("the front end admits this")
			}
			for _, e := range errs {
				if strings.Contains(e.Message, "`old`") {
					t.Fatalf("an `old` in a failed update is reported:\n%s", allText(errs))
				}
			}
			if len(errs) != 1 || !strings.Contains(errs[0].Message, tc.want) {
				t.Fatalf("want the one error %q, got\n%s", tc.want, allText(errs))
			}
		})
	}
}
