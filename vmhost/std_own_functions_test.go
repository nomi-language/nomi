package vmhost

import (
	"strings"
	"testing"
)

// TestSharedStdModuleTestsReachTheirOwnFunctions runs tests appended to
// std/hex, a module lowered once for the process, as `nomi test
// std/hex.nomi` runs an edited module: each calls one of the module's own
// functions bare, in an assertion subject, with named arguments and an
// omitted default, through a partial, as a function value and as an
// iteration callback (an iter-sensitive one too, and an Iter.loop step),
// and reads the module's own `once` of type Unit. Each must lower and pass,
// and a wrong assertion must fail.
func TestSharedStdModuleTestsReachTheirOwnFunctions(t *testing.T) {
	t.Setenv("NOMI_DEBUG_LOWERING", "1")
	const add3 = "fn add3(a: Int, b: Int, c: Int = 100) -> Int {\n    a + b + c\n}\n\n"
	cases := []struct{ name, src string }{
		{"bare call in an assertion", "test \"matrix\" {\n    assert encode(String.to_bytes(\"f\")) == \"66\"\n}\n"},
		{"named arguments and a default", add3 + "test \"matrix\" {\n    assert add3(1, b: 2) == 103\n}\n"},
		{"named partial", add3 + "test \"matrix\" {\n    g = &add3(1, b: &1)\n    assert g(2) == 103\n}\n"},
		{"function value", "fn twice(n: Int) -> Int {\n    n * 2\n}\n\ntest \"matrix\" {\n    f = twice\n    assert f(2) == 4\n}\n"},
		{"qualified function value", "fn twice(n: Int) -> Int {\n    n * 2\n}\n\ntest \"matrix\" {\n    f = hex.twice\n    assert f(2) == 4\n}\n"},
		{"callback", "test \"matrix\" {\n    got = [String.to_bytes(\"f\")] |> Iter.map(encode) |> Iter.to_list()\n    assert got == [\"66\"]\n}\n"},
		{"iter-sensitive callback", "fn skip_two(n: Int) -> Int {\n    if n == 2 { continue }\n    n * 10\n}\n\n" +
			"test \"matrix\" {\n    assert [1, 2, 3] |> Iter.map(skip_two) |> Iter.to_list() == [10, 30]\n}\n"},
		{"Iter.loop step", "fn count_up(n: Int) -> Int {\n    if n == 1 { return 3 }\n    if n > 4 { break n * 10 }\n    n + 1\n}\n\n" +
			"test \"matrix\" {\n    assert Iter.loop(0, count_up) == 50\n}\n"},
		{"function value in a body", "fn twice(n: Int) -> Int {\n    n * 2\n}\n\nfn apply(n: Int) -> Int {\n    f = twice\n    f(n)\n}\n\n" +
			"test \"matrix\" {\n    assert apply(2) == 4\n}\n"},
		{"Unit once", "once once1: Unit = Unit\n\ntest \"matrix\" {\n    assert Debug.inspect(once1) == \"Unit\"\n}\n"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			src, from := stdEdited("hex", c.src)
			lo, k := checkStdLowers("hex", src, from)
			if !lo.accepted {
				t.Fatalf("the front end rejects it: %s", lo.rejection)
			}
			if lo.internal != "" || len(lo.declines) > 0 {
				t.Fatalf("it does not lower: %s\n%v", lo.internal, lo.reasons)
			}
			if k.Err != nil {
				t.Fatalf("the test fails: %v\n%s", k.Err, k.Output)
			}
			at := strings.LastIndex(c.src, " == ")
			wrong := c.src[:at] + " != " + c.src[at+len(" == "):]
			src, from = stdEdited("hex", wrong)
			if _, k := checkStdLowers("hex", src, from); k.Err == nil {
				t.Fatalf("the test passes with its assertion negated:\n%s", wrong)
			}
		})
	}
}
