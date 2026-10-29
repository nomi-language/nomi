package irbuild

import "testing"

// Std types reached only through a whole-module import's qualifier, in a file
// that declares its own `Task`, `Channel`, `Supervisor` and `Error`:
// `tasks.Task.spawn` and `tasks.Task<Int>`, `channels.Channel.buffered<T>`,
// `supervisors.Supervisor.new` with named and defaulted arguments in boot, an
// app field of type `supervisors.Supervisor`, `random.Error.OsEntropy{...}`
// built and matched, and `json.Json.Int(3)` and `json.Json.Null`. The
// intrinsic arms recognise std's type by the declaration the owner resolves
// to (stdIntrinsicOwner), so the local types keep their own calls.
func TestStdModuleQualified_TypesResolveByDeclaration(t *testing.T) {
	if testing.Short() {
		t.Skip("integration; -short")
	}
	const want = "" +
		"task mine\n" +
		"3\n" +
		"local\n" +
		"my error\n" +
		"42\n" +
		"Some(hi)\n" +
		"supervised\n" +
		"entropy: x\n" +
		"weight: 0.5\n" +
		"other\n" +
		"OS entropy unavailable: a\n" +
		"[3,null]\n"
	got := vmReference(fixture("std_module_qualified.nomi"))
	if got.stdout != want || got.exit != 0 || got.stderr != "" {
		t.Fatalf("std types named through their module's qualifier:\nwant stdout=%q\ngot  %s", want, got)
	}
}

// A literal whose prefix names a std type through its module builds as the
// same literal under the bare name does: a struct literal of a dotted
// struct (`#json.Json.ShapeError{...}`), and a map or list literal attached
// to an enum's variant (`%json.Json.Obj{...}`, `json.Json.Arr[...]`).
func TestStdModuleQualified_LiteralPrefixes(t *testing.T) {
	verifyLambdaProgram(t, `import {
  std/io
  std/json
}
fn main() {
  e = #json.Json.ShapeError{path: ["a"], expected: "Int", got: "missing"}
  io.print(e.expected)
  j = %json.Json.Obj{"n" => json.Json.Int(1), "l" => json.Json.Arr[json.Json.Null]}
  io.print(json.Json.encode(j))
}`, "Int\n{\"n\":1,\"l\":[null]}\n")
}

// A std interface named through its module is the interface the bare name
// is: a call dispatches on the operand, a bounded generic's call on its
// instance, an existential's on the value it holds, and the function as a
// value is instantiated at the type its position expects.
func TestStdModuleQualified_InterfaceCalls(t *testing.T) {
	verifyLambdaProgram(t, `import {
  std/display
  std/io
}
struct Point {
  x: Int
}
impl Display for Point {
  fn to_string(p: Point) -> String {
    "P${p.x}"
  }
}
fn show<T>(x: T) -> String where T: Display {
  display.Display.to_string(x)
}
fn main() {
  io.print(display.Display.to_string(3))
  io.print(display.Display.to_string(#Point{x: 4}))
  d: Display = #Point{x: 5}
  io.print(display.Display.to_string(d))
  io.print(show(6))
  [1, 2] |> Iter.map(display.Display.to_string) |> String.join(",") |> io.print()
}`, "3\nP4\nP5\n6\n1,2\n")
}
