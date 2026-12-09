package vmhost_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A test body's pipe-valued binding that an assertion names, annotated with
// a type the pipe's value converts to (`List<Display>`, `Option<Display>`),
// binds the converted value, and a failing assertion over it shows each
// stage's value as the pipe computed it (testBinding, annotateLowered).
func TestTest_AnAnnotatedPipeBindingConvertsToItsAnnotation(t *testing.T) {
	const src = `test "a list of an interface"
    ds: List<Display> = [1, 2] |> Iter.map(fn n -> n + 1) |> Iter.to_list()
    assert [a, _] = ds
    assert "${a}" == "2"
end

test "an option of an interface"
    o: Option<Display> = [1, 2] |> List.first()
    assert Some(x) = o
    assert "${x}" == "1"
end

test "a failing pattern shows the stages"
    ds: List<Display> = [1, 2] |> Iter.map(fn n -> n + 1) |> Iter.to_list()
    assert [_, _, _] = ds
end
`
	const name = "pipe_test.nomi"
	p, err := vmhost.LoadSource(name, src)
	if err != nil {
		t.Fatalf("the front end rejects the tests: %v", err)
	}
	var buf bytes.Buffer
	rep := vmhost.NewTestReport(&buf)
	p.Test(&buf, rep, name, vmhost.TestOptions{}, func(n string) string { return vmhost.TestName(name, n) })
	rep.Summary()
	out := buf.String()
	for _, want := range []string{
		"ok pipe_test.nomi :: a list of an interface",
		"ok pipe_test.nomi :: an option of an interface",
		"    pipeline values:\n      [1, 2]\n        = [1, 2]\n      [1, 2] |> Iter.map(fn n -> n + 1)\n        = <iter>\n" +
			"      [1, 2] |> Iter.map(fn n -> n + 1) |> Iter.to_list()\n        = [2, 3]\n    actual: [2, 3]\n",
		"2 passed, 1 failed",
	} {
		if !strings.Contains(out, want) {
			t.Errorf("the report lacks %q:\n%s", want, out)
		}
	}
}
