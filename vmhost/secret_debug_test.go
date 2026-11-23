package vmhost_test

import (
	"bytes"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/vmhost"
)

// A failed assertion's `values:` rows render a std type through the type's
// written Debug, at any depth, as they render a program's own type: a
// signatures PrivateKey reads its kind, not its key's bytes, and a Duration
// reads `5s`. These modules are lowered once for the process and linked
// into the program, so the rows depend on the shared modules recording
// their written Debug bodies.
func TestSecretDebug_AFailedAssertionsRowsUseStdsWrittenDebug(t *testing.T) {
	t.Setenv("NOMI_COLOR", "never")
	const name = "secret_test.nomi"
	p, err := vmhost.LoadSource(name, `import
    std::duration.Duration
    std::signatures.PrivateKey
end

test "std's written Debug"
    private = PrivateKey.from_ed25519_seed(String.to_bytes("0123456789abcdef0123456789abcdef"))!
    span = Duration.seconds(5)
    assert [private] == [] or span == Duration.seconds(6)
end
`)
	if err != nil {
		t.Fatalf("the front end rejects the tests: %v", err)
	}
	var buf bytes.Buffer
	rep := vmhost.NewTestReport(&buf)
	p.Test(&buf, rep, name, vmhost.TestOptions{}, func(n string) string { return vmhost.TestName(name, n) })
	rep.Summary()
	want := `FAIL secret_test.nomi :: std's written Debug
  line 9: assertion failed
    assert [private] == [] or span == Duration.seconds(6)
    values:
      [private]
        = [PrivateKey(Ed25519)]
      [private] == []
        = False
      span
        = 5s
      Duration.seconds(6)
        = 6s
      span == Duration.seconds(6)
        = False
test result: FAILED. 0 passed, 1 failed
`
	got := buf.String()
	if got != want {
		t.Fatalf("got:\n%s\nwant:\n%s", got, want)
	}
	if strings.Contains(got, "<<") {
		t.Fatalf("a key's bytes reach the report:\n%s", got)
	}
}
