package irbuild

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
)

// Grouped test cases — a `group`'s `boot` line, setup, a case's pattern
// and `clock` — retained and run by the VM's runner, compared against the
// golden record of `nomi test`. Each fixture is one file that is its own entry:
// it declares `fn main` and the `pub fn boot` its groups' `boot` lines call.

// irTestGroupRun is one grouped file run on the VM beside its golden record.
type irTestGroupRun struct {
	vm, interp observation
	cases      int
	module     *ir.Module
	// all is every module the program retained: the test file's and its
	// siblings'.
	all    []*ir.Module
	vmTime time.Duration
}

// irTestGroupVM lowers src as `<name>_test.nomi`, requires wantCases
// retained cases in its module, and runs it in the VM; the output must equal
// the golden output in irbuild.expect (goldenReference), which `interp` holds.
func irTestGroupVM(t *testing.T, src string, wantCases int) irTestGroupRun {
	t.Helper()
	return irTestGroupVMFiles(t, src, nil, wantCases)
}

// irTestGroupVMFiles is irTestGroupVM with sibling files written beside the
// test file, by name: the entry file whose boot a group's `boot` line calls.
func irTestGroupVMFiles(t *testing.T, src string, siblings map[string]string, wantCases int) irTestGroupRun {
	t.Helper()
	dir := t.TempDir()
	path := filepath.Join(dir, "group_test.nomi")
	if err := os.WriteFile(path, []byte(src), 0600); err != nil {
		t.Fatal(err)
	}
	for name, body := range siblings {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(body), 0600); err != nil {
			t.Fatal(err)
		}
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatalf("the front end rejects the fixture, so nothing below is tested: %v", err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	var run irTestGroupRun
	run.all = res.IR
	for _, m := range res.IR {
		if m.Name() == path {
			run.module = m
		}
	}
	if run.module == nil {
		t.Fatal("the fixture retained nothing")
	}
	run.cases = len(run.module.Tests())
	if run.cases != wantCases {
		var names []string
		for _, c := range run.module.Tests() {
			names = append(names, c.Name())
		}
		t.Fatalf("retained %d case(s) %q; want %d", run.cases, names, wantCases)
	}
	var out bytes.Buffer
	m := vm.NewProgram(run.module, res.IRModules(), &out)
	start := time.Now()
	exit, reason := m.RunTests(path)
	run.vmTime = time.Since(start)
	if reason != "" {
		t.Fatalf("the VM could not run the cases: %s", reason)
	}
	run.vm = observation{stdout: out.String(), exit: exit}
	t.Logf("VM (exit %d, %v):\n%s", exit, run.vmTime, run.vm.stdout)
	run.interp = goldenReference(t, path)
	if run.vm.stdout != run.interp.stdout || run.vm.exit != run.interp.exit {
		t.Errorf("VM and golden output differ:\nVM (exit %d):\n%s\ngolden (exit %d):\n%s",
			run.vm.exit, run.vm.stdout, run.interp.exit, run.interp.stdout)
	}
	return run
}

const irTestGroupBootSetupSource = `import std::io

pub struct App
  context: Context
  label: String
end

pub fn boot(startup: Startup) -> Result<App, String>
  io.print("boot ${startup.args}")
  Ok(App{context: Context.root(), label: "booted"})
end

fn main() end

fn show(suffix: String) -> String
  App.label + suffix
end

group "group"
  boot boot(Startup{args: ["group"]})
  setup {n: 1, word: "one"}

  test "reads the app and the setup value", {n:, word:}
    io.print(show("!"))
    assert App.label == "booted"
    assert n == 1
    assert word == "one"
  end

  test "binds the value with a name", value
    assert value.n == 1
  end

  test "binds the value with a nested pattern", {n: count, word:}
    assert count == 1
    assert word == "one"
  end
end
`

// Each case boots its own app (the boot prints once per case, above the whole
// report) with the Startup its group's `boot` line built, runs the setup and
// binds its value.
func TestIRTestGroup_BootSetupAndContextAgree(t *testing.T) {
	run := irTestGroupVM(t, irTestGroupBootSetupSource, 3)
	if got := strings.Count(run.vm.stdout, "boot [group]\n"); got != 3 {
		t.Errorf("the VM ran the group boot %d time(s); want once per case (3):\n%s", got, run.vm.stdout)
	}
	if run.vm.exit != 0 || !strings.Contains(run.vm.stdout, "3 passed, 0 failed") {
		t.Errorf("want all three cases passing:\n%s", run.vm.stdout)
	}
	for _, c := range run.module.Tests() {
		if c.Group().Boot == nil {
			t.Errorf("%s records no group boot", c.Name())
		}
		if c.Group().VirtualClock {
			t.Errorf("%s records a virtual clock it does not declare", c.Name())
		}
	}
}

const irTestGroupFailingSource = `pub struct App
  context: Context
  label: String
end

pub fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), label: "booted"})
end

fn main() end

group "group"
  boot boot()
  setup {word: "one"}

  test "a failing qualified call shows its rows", {word:}
    assert String.length(word) == 5
  end

  test "a failing app read", {word:}
    assert App.label == word
  end
end
`

// A failing assertion's report, including the rows a qualified call inside the
// subject contributes, is the expected text.
func TestIRTestGroup_FailureReportsAgree(t *testing.T) {
	run := irTestGroupVM(t, irTestGroupFailingSource, 2)
	if run.vm.exit == 0 || !strings.Contains(run.vm.stdout, "word") {
		t.Errorf("want two failing cases whose report names the context binding:\n%s", run.vm.stdout)
	}
}

const irTestGroupVirtualSource = `import
  std::duration.Duration
  std::io
  std::supervisors.Supervisor
  std::tasks.Owner
  std::testing.Clock
  std::timer
end

pub struct App
  context: Context
  work: Supervisor
end

pub fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), work: Supervisor.new(max_running: 2)})
end

fn main() end

fn slow() -> Unit
  timer.sleep(Duration.minutes(10))
  io.print("slow work done")
end

group "virtual"
  clock Clock.Virtual

  boot boot()

  test "an hour passes at once"
    timer.sleep(Duration.minutes(60))
    assert 1 == 1
  end

  test "a group's work is flushed in virtual time"
    _ = Owner.spawn(App.work, fn -> slow())
    _ = Supervisor.flush(App.work)
    assert 2 == 2
  end
end
`

// `clock Clock.Virtual` runs each case, its boot and its drain in the bubble a
// compiled table names: an hour of sleeping and ten minutes of supervised work
// finish at once.
func TestIRTestGroup_VirtualClockRunsInTheBubble(t *testing.T) {
	run := irTestGroupVM(t, irTestGroupVirtualSource, 2)
	for _, c := range run.module.Tests() {
		if !c.Group().VirtualClock {
			t.Errorf("%s does not record its group's virtual clock", c.Name())
		}
	}
	if !strings.Contains(run.vm.stdout, "slow work done") || run.vm.exit != 0 {
		t.Errorf("want the supervised work to finish and both cases to pass:\n%s", run.vm.stdout)
	}
	// Outside a bubble the first case alone sleeps an hour; vclock's watchdog
	// would end it at 30 seconds with a failure instead.
	if run.vmTime > 20*time.Second {
		t.Errorf("the VM took %v, so it did not run the cases in virtual time", run.vmTime)
	}
}

const irTestGroupBootFaultSource = `pub struct App
  context: Context
  n: Int
end

fn zero() -> Int
  0
end

pub fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), n: 10 / must NonZeroInt.option_from(zero())})
end

fn main() end

group "group"
  boot boot()

  test "never reaches its body"
    assert App.n == 10
  end
end
`

// A fault in a group boot fails the case with the fault's text.
func TestIRTestGroup_ABootFaultFailsTheCase(t *testing.T) {
	run := irTestGroupVM(t, irTestGroupBootFaultSource, 1)
	if run.vm.exit == 0 || !strings.Contains(run.vm.stdout, "FAIL") {
		t.Errorf("want the case to fail on the boot's fault:\n%s", run.vm.stdout)
	}
}

// A `with` in a setup holds through each case's body: the setup runs in the
// case's activation and its block extends through the test. A case's own
// `with` holds to the end of its body.
func TestIRTestGroup_ASetupWithReachesTheBody(t *testing.T) {
	const src = `pub struct App
  context: Context
  label: String
end

pub fn boot() -> Result<App, String>
  Ok(App{context: Context.root(), label: "booted"})
end

fn main() end

fn label() -> String
  App.label
end

group "group"
  boot boot()

  test "plain"
    assert App.label == "booted"
  end
end

group "overridden"
  boot boot()
  setup begin
    with App.label = "set up"
  end

  test "reads the setup's override"
    assert App.label == "set up"
    assert label() == "set up"
  end

  test "reads its own override"
    with App.label = "own"
    assert label() == "own"
  end
end
`
	run := irTestGroupVM(t, src, 3)
	if run.vm.exit != 0 {
		t.Errorf("want every case to pass:\n%s", run.vm.stdout)
	}
}

// The runner refuses a case whose group boot no linked module records, rather
// than running its body with no app.
func TestIRTestGroup_TheRunnerRefusesAnUnrecordedBoot(t *testing.T) {
	path := filepath.Join(t.TempDir(), "group_test.nomi")
	if err := os.WriteFile(path, []byte(irTestGroupBootSetupSource), 0600); err != nil {
		t.Fatal(err)
	}
	p, err := Analyze(path)
	if err != nil {
		t.Fatal(err)
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		t.Fatal(err)
	}
	var entry *ir.Module
	for _, m := range res.IR {
		if m.Name() == path {
			entry = m
		}
	}
	if entry == nil || len(entry.Tests()) == 0 {
		t.Fatal("no case retained, so this checks nothing")
	}
	// A module carrying the cases but not the boot record.
	bare := ir.NewModule(path)
	for _, c := range entry.Tests() {
		bare.DeclareTestIn(c.Name(), c.Fn(), c.Group())
	}
	for _, f := range entry.Funcs() {
		bare.AddFunc(f)
	}
	var out bytes.Buffer
	_, reason := vm.NewProgram(bare, nil, &out).RunTests(path)
	if !strings.Contains(reason, "is not one this program records") {
		t.Fatalf("the runner answered reason %q with output:\n%s", reason, out.String())
	}
}

// A `return value` in a setup ends the setup with that value, as a function's
// does, not the case: the case's pattern binds it and the body runs. An early
// return skips the rest of the setup; a return inside a block runs the block's
// deferred calls on the way out.
func TestIRTestGroup_ASetupReturnIsItsValue(t *testing.T) {
	const src = `import std::io

fn main() end

group "plain return"
  setup begin
    x = 1
    return x + 1
  end

  test "binds the returned value", v
    assert v == 2
  end
end

group "early return"
  setup begin
    flag = True
    if flag then
      io.print("early")
      return "early"
    end
    io.print("late")
    "late"
  end

  test "binds the early value", v
    io.print("body sees ${v}")
    assert v == "early"
  end
end

group "falls past an early return"
  setup begin
    flag = False
    if flag then
      return (1, "one")
    end
    (2, "two")
  end

  test "binds the tail value", (n, s)
    assert n == 2
    assert s == "two"
  end
end

group "return in a case arm"
  setup begin
    case Some(3)
      Some(n) -> return n * 10
      None -> Unit
    end
    0
  end

  test "binds the arm's value", v
    assert v == 30
  end
end

group "return from a block"
  setup begin
    begin
      defer io.print("block closed")
      io.print("in block")
      return 7
    end
  end

  test "runs the block's defer first", v
    io.print("body")
    assert v == 7
  end
end

group "bare return in a Unit setup"
  setup begin
    io.print("before")
    if True then
      return
    end
    io.print("never")
  end

  test "runs the body"
    io.print("body after a bare return")
    assert True
  end
end
`
	run := irTestGroupVM(t, src, 6)
	if run.vm.exit != 0 || !strings.Contains(run.vm.stdout, "6 passed, 0 failed") {
		t.Errorf("want all six cases passing:\n%s", run.vm.stdout)
	}
	for _, want := range []string{
		"  early\n  body sees early\n",
		"  in block\n  block closed\n  body\n",
		"  before\n  body after a bare return\n",
	} {
		if !strings.Contains(run.vm.stdout, want) {
			t.Errorf("want %q in the output:\n%s", want, run.vm.stdout)
		}
	}
	for _, never := range []string{"late", "never"} {
		if strings.Contains(run.vm.stdout, never+"\n") {
			t.Errorf("the setup ran past its return and printed %q:\n%s", never, run.vm.stdout)
		}
	}
}

// A setup whose final value is `Err(AssertionFailure)` fails each test of its
// group with that failure's report, as a test body's final value does (spec
// §17, *A final `Err(AssertionFailure)` fails the test*): an expression
// setup, a block setup's tail and a `return`. An `Ok` is the setup's value,
// which the test binds.
func TestIRTestGroup_ASetupsFailedCheckFailsTheTest(t *testing.T) {
	const src = `import std::testing

fn main() end

group "expression"
  setup testing.check(1 == 2)

  test "fails", _r
    assert True
  end
end

group "block tail"
  setup begin
    n = 3
    testing.check(n == 4)
  end

  test "fails too", _r
    assert True
  end
end

group "return"
  setup begin
    return testing.check(5 == 6)
  end

  test "fails as well", _r
    assert True
  end
end

group "ok"
  setup testing.check(5 > 1)

  test "binds the Ok", r
    assert r == Ok(True)
  end
end
`
	run := irTestGroupVM(t, src, 4)
	if run.vm.exit == 0 || !strings.Contains(run.vm.stdout, "1 passed, 3 failed") {
		t.Fatalf("want the three failed setups to fail their tests and the Ok one to pass:\n%s", run.vm.stdout)
	}
	for _, want := range []string{"check 1 == 2", "check n == 4", "check 5 == 6"} {
		if !strings.Contains(run.vm.stdout, want) {
			t.Errorf("want the setup's failure %q in the report:\n%s", want, run.vm.stdout)
		}
	}
}
