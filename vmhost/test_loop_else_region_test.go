package vmhost_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// In a test body, a binding's `else` inside an Iter.loop callback whose
// tail is an `if` leaving on every arm lowers as the loop's arms, as it
// does in a function: the arms break or step the loop, and are not test
// statements (patternBindingStmt).
func TestTest_ALoopBindingElseRegionLeavesTheIteration(t *testing.T) {
	const src = `fn pick(n: Int) -> List<Int>
    if n < 3 then [n] else []
end

test "a loop binding else whose region leaves on every arm"
    total =
        Iter.loop(0, fn n ->
            [m] = pick(n) else
                if n > 5 then
                    break n
                else
                    return n + 1
                end
            end
            m + n + 1
        end)
    assert total == 6
end

test "the same loop checked against a wrong total"
    total =
        Iter.loop(0, fn n ->
            [m] = pick(n) else
                if n > 5 then
                    break n
                else
                    return n + 1
                end
            end
            m + n + 1
        end)
    assert total == 7
end
`
	const name = "loop_test.nomi"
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
		"ok loop_test.nomi :: a loop binding else whose region leaves on every arm",
		"1 passed, 1 failed",
	} {
		if !strings.Contains(out, want) {
			t.Errorf("the report lacks %q:\n%s", want, out)
		}
	}
}
