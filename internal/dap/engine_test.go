package dap

import (
	"os"
	"os/exec"
	"regexp"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/rustengine"
)

// unevaluated is why a conversation with an expression that is not a name or a
// path of fields differs on the Rust engine.
const unevaluated = "the Rust engine cannot evaluate anything else yet"

// onlyOnTheVM are the tests of this package that the Rust engine does not
// pass, each with a text of its failure that says why.
var onlyOnTheVM = map[string]string{
	"TestSession_EvaluatesInTheStoppedFrame":                   unevaluated,
	"TestSession_EvaluatesTypesFromFilesTheFrameDoesNotImport": unevaluated,
	"TestSession_AnUnboundedExpressionIsRefusedAsUnbounded":    unevaluated,
	"TestSession_AnExpressionReadsTheAppFieldsInForce":         unevaluated,
	"TestSession_ConditionsHitCountsAndLogpoints":              unevaluated,
	"TestFunctionBreakpoints_StopAtAFunctionsFirstStatement":   unevaluated,
	"TestTravel_ReverseContinueToAConditionalBreakpoint":       unevaluated,
	// Only `pair.0`, which the VM refuses in other words.
	"TestSession_TupleItemsByOrdinal":                unevaluated,
	"TestSession_ATestRunReportsJSONRecords":         `the Rust engine does not support a test launch with \"format\": \"json\"`,
	"TestTravel_ARecordingMismatchIsAnInternalError": "only the VM's recording can be changed from here",
}

// This package's tests on the Rust engine that NOMI_ENGINE_BIN names: each
// holds the engine to the transcript it holds the VM to, but for the tests of
// onlyOnTheVM, which must fail and say what is listed. Each runs in a process
// of its own.
func TestTheRustEngineHoldsTheSameConversations(t *testing.T) {
	if os.Getenv(rustengine.BinaryEnv) == "" {
		t.Skipf("%s names no engine", rustengine.BinaryEnv)
	}
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	listed, err := exec.Command(self, "-test.list", ".").Output()
	if err != nil {
		t.Fatal(err)
	}
	unseen := map[string]bool{}
	for name := range onlyOnTheVM {
		unseen[name] = true
	}
	ran := 0
	for _, name := range strings.Fields(string(listed)) {
		if name == t.Name() || !strings.HasPrefix(name, "Test") {
			continue
		}
		ran++
		delete(unseen, name)
		t.Run(name, func(t *testing.T) {
			t.Parallel()
			cmd := exec.Command(self, "-test.run", "^"+regexp.QuoteMeta(name)+"$", "-test.v", "-test.timeout", "2m")
			cmd.Env = append(os.Environ(), rustengine.ChosenEnv+"=rust")
			out, err := cmd.CombinedOutput()
			why, differs := onlyOnTheVM[name]
			switch {
			case differs && err == nil:
				t.Fatalf("it passes on the Rust engine: take it off onlyOnTheVM")
			case differs && !strings.Contains(string(out), why):
				t.Fatalf("it fails on the Rust engine without saying %q:\n%s", why, out)
			case !differs && err != nil:
				t.Fatalf("%v:\n%s", err, out)
			case !differs && !strings.Contains(string(out), "--- PASS: "+name):
				t.Fatalf("it did not run:\n%s", out)
			}
		})
	}
	for name := range unseen {
		t.Errorf("onlyOnTheVM lists %s, which is no test", name)
	}
	t.Logf("%d tests, %d of them only on the VM", ran, len(onlyOnTheVM))
}
