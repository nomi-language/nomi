package irbuild

import (
	"strings"
	"testing"
)

// Calls into another file's function with defaulted parameters run
// (testdata/sibling_defaults): each omitted parameter is filled by the
// declaring file's accessor, so a default may name that file's private
// function and a type the caller never imported, and the written arguments
// are evaluated, in Nomi's order, before any default.
func TestSiblingDefaults_CallsAcrossFilesFillDefaults(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "" +
		// lib.add, every argument written, a default used, named.
		"3\n" +
		"2\n" +
		"6\n" +
		"8\n" +
		// The bare spelling after `import lib.{add}`.
		"3\n" +
		"5\n" +
		"10\n" +
		// A default naming an earlier parameter.
		"9\n" +
		"4\n" +
		// A default calling the declaring file's private `base`, which
		// prints; a named argument skipping it still evaluates it.
		"base\n" +
		"101\n" +
		"3\n" +
		"base\n" +
		"1\n" +
		// A default naming an earlier parameter, a named argument skipping a
		// default, and the written arguments evaluated positionals-first
		// before the default fills.
		"abc:3!\n" +
		"abc:3?\n" +
		"arg .\n" +
		"arg xy\n" +
		"xy:2.\n" +
		"arg q\n" +
		"q:1!\n" +
		// A generic function's defaults, qualified and bare.
		"[1]\n" +
		"[\"a\", \"b\"]\n" +
		"[1, 1, 2]\n" +
		"[True]\n" +
		// A same-file generic with a default.
		"1\n" +
		"y\n" +
		"y\n"
	got := vmReference(fixture("sibling_defaults/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}

// Calls to another file's owner functions run
// (testdata/sibling_impl_defaults): a default naming the declaring file's
// private function and a type the caller never imported is filled by that
// file's accessor, whether the call leaves out every slot or a named argument
// skips one, after the written arguments; and a generic owner function
// instantiates at Unit.
func TestSiblingDefaults_OwnerFunctionsFillForeignDefaults(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "" +
		"default mode\n" +
		"Named(\"x\") 3\n" +
		"arg 1\n" +
		"default mode\n" +
		"Named(\"x\") 4\n" +
		"Ok(Unit)\n" +
		"Ok(2)\n"
	got := vmReference(fixture("sibling_impl_defaults/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}

// Literals that omit a defaulted field of a type another file declares run
// (testdata/sibling_field_defaults): each omitted field is filled by the
// declaring file's accessor, so a default may be a constructor (`None`,
// `Some(Item.Key)`, `[]`), a variant, a call to that file's private function,
// or that file's private once, and reads that file's names rather than the
// constructing file's. Covers a generic struct's instances and a record
// variant, bare and inferred.
func TestSiblingDefaults_LiteralsFillForeignFieldDefaults(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "" +
		"base\n" +
		`Loot{name: "a", drops: None, held: Some(Key), tags: [], item: Coin, hello: "lib", weight: 42, rare: False}` + "\n" +
		`Loot{name: "b", drops: Some(3), held: Some(Key), tags: [], item: Coin, hello: "lib", weight: 7, rare: False}` + "\n" +
		`Loot{name: "c", drops: None, held: Some(Key), tags: [], item: Coin, hello: "lib", weight: 42, rare: False}` + "\n" +
		"Box{value: 1, extra: [], label: None}\n" +
		`Box{value: "s", extra: [], label: Some("x")}` + "\n" +
		"Box{value: Local{x: 1}, extra: [], label: None}\n" +
		`Tagged{name: "t", tags: [], at: None}` + "\n" +
		`Tagged{name: "inferred", tags: [], at: None}` + "\n" +
		"main\n"
	path := fixture("sibling_field_defaults/main.nomi")
	got := vmReference(path)
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
	golden := goldenReference(t, path)
	if golden.stdout != got.stdout || golden.exit != got.exit {
		t.Errorf("golden record differs from the VM (exit %d):\n%s", golden.exit, golden.stdout)
	}
}

// The same calls inside an assertion subject: the passing case runs, and the
// failing report lists the written arguments and the call's value.
func TestSiblingDefaults_AssertionSubjectRecordsWrittenArguments(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	got := vmReference(fixture("sibling_defaults/calls_test.nomi"))
	rows := "    values:\n" +
		"      x\n" +
		"        = 2\n" +
		"      x\n" +
		"        = 2\n" +
		"      lib.add(x, b: x)\n" +
		"        = 4\n"
	if got.exit != 1 || strings.Contains(got.stdout+got.stderr, "BLOCKED") ||
		!strings.Contains(got.stdout, rows) || !strings.Contains(got.stdout, "1 passed, 1 failed") {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want rows ---\n%s",
			got.exit, got.stdout, got.stderr, rows)
	}
}

// A call that leaves out a defaulted parameter before its trailing callback
// runs (testdata/sibling_callback_defaults): the callback goes to the last
// slot, as the checker routes it, and the skipped slot takes its default.
// For another file's generic member the default calls that file's private
// `pause`, not the caller's function of the same name, through an accessor
// the declaring file builds for the instance; for a member of another file's
// generic type the defaults are a literal and an expression over an earlier
// parameter; and a same-file member fills its own. The written arguments
// run before any default.
func TestSiblingDefaults_ADefaultBeforeATrailingCallbackFills(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "" +
		"caller pause\n" +
		// Box.apply(arg(3), f): arg first, then boxes.nomi's pause.
		"arg 3\n" +
		"default pause\n" +
		"wait 5s\n" +
		"4\n" +
		// Box.grow(arg(4), f): by = 1, step = by * 10.
		"arg 4\n" +
		"15\n" +
		// Box.grow(b, 2, f): step = 20.
		"26\n" +
		// Counter.bump(c, f): by = 2.
		"30\n"
	got := vmReference(fixture("sibling_callback_defaults/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}

// A generic member of a type that is not generic, called from another file
// that leaves out its default (testdata/sibling_generic_member_default):
// each instance's accessor is built once, when the call asks for it, and
// the default calls the declaring file's private `pause`.
func TestSiblingDefaults_AGenericMemberOfAPlainTypeFillsItsDefault(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "default pause\na 1 5\ndefault pause\nb x 5\n"
	got := vmReference(fixture("sibling_generic_member_default/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}

// A sibling file's impl function whose middle default calls that file's
// private `say`, called leaving the default out by a named later argument
// (testdata/sibling_qualified_owner_default): the owner written after
// `import lib.{Box}` and the owner written through its module, `lib.Box`,
// name one declaration, so each call fills the default from the declaring
// file's accessor, once, after the written arguments. Piped and in a
// partial too.
func TestSiblingDefaults_AModuleQualifiedOwnerFillsAMiddleDefault(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	want := "" +
		// Box.eff(Box{v: 100}, arg(1), c: arg(2))
		"arg 1\narg 2\ndefault 30\n133\n" +
		// lib.Box.eff(lib.Box{v: 200}, arg(3), c: arg(4))
		"arg 3\narg 4\ndefault 30\n237\n" +
		// lib.Box.eff(lib.Box{v: 300}, a: arg(5), c: arg(6))
		"arg 5\narg 6\ndefault 30\n341\n" +
		// lib.Box{v: 400} |> lib.Box.eff(arg(7), c: arg(8))
		"arg 7\narg 8\ndefault 30\n445\n" +
		// fn x -> lib.Box.eff(x, arg(9), c: 10) called once
		"arg 9\ndefault 30\n549\n"
	got := vmReference(fixture("sibling_qualified_owner_default/main.nomi"))
	if got.stdout != want || got.stderr != "" || got.exit != 0 {
		t.Fatalf("VM run (exit %d):\n--- stdout ---\n%s--- stderr ---\n%s--- want ---\n%s",
			got.exit, got.stdout, got.stderr, want)
	}
}
