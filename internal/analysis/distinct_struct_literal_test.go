package analysis_test

import (
	"strings"
	"testing"
)

// A `type` over a struct is written with the struct's braces: with `type
// Admin User`, `Admin{name: "Ada"}` is `Admin(User{name: "Ada"})`, the
// pattern `Admin{name:, ..}` is `Admin(User{name:, ..})`, and `{..admin,
// name: "x"}` is an Admin. Field access stays the struct's alone.

const distinctStructDecls = `struct User
    name: String
    age: Int = 30
end

struct Settings
    theme: String = "dark"
end

struct Box<T>
    v: T
end

type Admin User end

type Prefs Settings end

type Wrap<T> Box<T> end

type Grown User
    when fn u -> u.age > 0
end

type Super Admin end

`

func TestDistinctStructLiteral_IsAccepted(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"every field", `a: Admin = Admin{name: "Ada", age: 36}`},
		{"a punned field", `name = "Ada"
    a: Admin = Admin{name:}`},
		{"a field left to its default", `a: Admin = Admin{name: "Ada"}`},
		{"empty braces when every field has a default", `a: Prefs = Prefs{}`},
		{"a generic type over a generic struct", `a: Wrap<Int> = Wrap{v: 1}`},
		{"a validated type, every field a literal", `a: Grown = Grown{name: "Ada", age: 3}`},
		{"the call form still", `a: Admin = Admin(User{name: "Ada"})`},
		{"a pattern naming every field", `Admin{name:, age:} = Admin{name: "Ada"}
    a: String = name
    b: Int = age`},
		{"a pattern ending in ..", `Admin{name:, ..} = Admin{name: "Ada"}
    a: String = name`},
		{"a case over the patterns", `a = case Admin{name: "Ada"}
        Admin{name: "Ada", ..} -> 1
        Admin{age:, ..} -> age
    end`},
		{"an update", `a: Admin = {..Admin{name: "Ada"}, name: "Bea"}`},
		{"a nested update", `p: Prefs = Prefs{}
    a: Prefs = {..p, theme: "light"}`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := distinctStructDecls + "fn main()\n    " + tc.body + "\n    _ = a\nend\n"
			_, errs := checkSourceWithStdlib(src)
			if errs = withoutUnusedBindingErrors(errs); len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v\n%s", errs, src)
			}
		})
	}
}

func TestDistinctStructLiteral_IsRejected(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"the literal is no User", `_a: User = Admin{name: "Ada"}`, "type mismatch: expected User, got Admin"},
		{"an unknown field", `_a = Admin{nme: "Ada"}`, "Admin has no field 'nme'"},
		{"a missing field", `_a = Admin{age: 3}`, "missing field 'name' of Admin"},
		{"empty braces with a field that has no default", `_a = Admin{}`, "missing field 'name' of Admin"},
		{"a repeated field", `_a = Admin{name: "a", name: "b"}`, "field 'name' is given twice in this Admin literal"},
		{"a field of another type", `_a = Admin{name: 3}`, "field 'name' of Admin: expected String, got Int"},
		{"a validated type with a computed field", `_a = Grown{name: n}`,
			"Grown is a validated type: a literal of it is checked when the program is compiled, so each of its fields is a literal, and `name` is not"},
		{"a type over a type over a struct", `_a = Super{name: "Ada"}`, "`Super` is a distinct type, not a struct, so a struct literal cannot build it"},
		{"a pattern that leaves out a field", `Admin{name:} = a
    _ = name`, "this Admin pattern leaves out the field 'age'"},
		{"a case whose pattern tests a field", `_a = case a
        Admin{name: "Ada", ..} -> 1
    end`, "non-exhaustive case: add a `_` arm"},
		{"field access", `_a = a.name`, "'Admin' has no field 'name'"},
		{"an update of a validated type", `_a = {..g, name: "x"}`, "an update cannot build a Grown, which is built only through a check of its rule"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := distinctStructDecls + "fn f(a: Admin, g: Grown, n: String)\n    " + tc.body + "\nend\n"
			_, errs := checkSourceWithStdlib(src)
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q\n%s", tc.want, src)
			}
			if errs[0].Message != tc.want {
				t.Fatalf("errors %v, want first %q", errs, tc.want)
			}
		})
	}
}

// Outside an opaque type's file its braces build nothing, take nothing
// apart and update nothing, as its call form does not.
func TestDistinctStructLiteral_OpaqueOutsideItsFile(t *testing.T) {
	const lib = `pub struct User
    name: String
end

pub opaque type Admin User end

pub fn admin() -> Admin
    Admin{name: "Ada"}
end
`
	for _, tc := range []struct{ name, body, want string }{
		{"the literal", `_a = lib.Admin{name: "Ada"}`, "constructor of opaque type 'Admin' is private to `lib.nomi` — use an exported constructor function"},
		{"the pattern", `lib.Admin{name:} = lib.admin()
    _ = name`, "cannot destructure opaque type 'Admin' outside `lib.nomi`"},
		{"the update", `_a = {..lib.admin(), name: "x"}`, "cannot update field 'name' of opaque type 'Admin' outside `lib.nomi` — use an exported constructor function"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			main := "import lib\n\nfn main()\n    " + tc.body + "\nend\n"
			_, errs := opaqueProject(t, map[string]string{"lib.nomi": lib, "main.nomi": main})
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			var got []string
			for _, e := range errs {
				got = append(got, e.Message)
			}
			if !strings.Contains(strings.Join(got, "\n"), tc.want) {
				t.Fatalf("errors %q, want %q", got, tc.want)
			}
		})
	}
}
