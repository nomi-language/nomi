package vmhost_test

import "testing"

// A named call of a generic owner function of a std module lowered with the
// program (std/wasm's `Import.plain<S>`) that leaves out a defaulted
// parameter before one it names fills the slot from the accessor std/wasm
// builds for the call's instance, as the same call written positionally
// does. The default was lowered in the caller's file, where the checker's
// records of its nodes are not, and the builder stopped with "a function
// value with no reference record".
func TestNamedStdDefault_AGapBeforeANamedArgumentOfAGenericOwnerFunction(t *testing.T) {
	got := runSourceOutput(t, `import std::io
import std::wasm.{Import}

fn main() -> Unit
    i: Import = Import.plain(module: "env", name: "x", run: fn _, _ -> Ok([]), results: [.I64])
    io.print(i.params)
    io.print(i.results)
    io.print(i.stopping == None)
end
`)
	const want = "[]\n[I64]\nTrue\n"
	if got != want {
		t.Fatalf("output %q, want %q", got, want)
	}
}
