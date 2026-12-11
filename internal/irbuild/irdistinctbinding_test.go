package irbuild

import "testing"

func TestIRDistinctBinding_CompletePrograms(t *testing.T) {
	for _, tc := range []struct{ name, src, want string }{
		{"named unwrap and operand effects", `import std::io
type Id Int end
fn mark(n: Int) -> Id
    io.print("make")
    Id(n)
end
fn read(id: Id) -> Int
  Id(value) = id
  value + 1
end
fn main()
  Id(value) = mark(
    4
  )
  io.print(value)
  read(Id(8)) |> io.print()
end`, "make\n4\n9\n"},
		{"captured lambda and guard arm", `import std::io
type Label String end
fn main()
  label = Label("hello")
  read = fn early: Bool ->
    if early then
      Label(text) = label
      return text
    end

    Label(text) = label
    text + "!"
  end
  read(True) |> io.print()
  read(False) |> io.print()
end`, "hello\nmust hello\n"},
	} {
		t.Run(tc.name, func(t *testing.T) { verifyLambdaProgram(t, tc.src, tc.want) })
	}
}
