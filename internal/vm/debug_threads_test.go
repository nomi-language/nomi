package vm_test

import (
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/std"
)

const taskTrapSrc = `import std::io
import std::tasks.Task

fn work(n: Int) -> Int
  r = 10 <<< (Int.abs(n) + 100_000_000_000)
  r
end

fn main()
  v = concurrent scope
    t = Task.spawn(scope, fn -> work(0))
    Task.await(t)
  end
  io.print("${v}")
end
`

func TestDebug_ATaskFailureStopsInTheTaskAndAgainWhereItIsAwaited(t *testing.T) {
	s := debugProgram(t, taskTrapSrc)
	s.d.SetExceptionFilters(vm.ExceptionFilters{Traps: true, TaskFailures: true})
	s.run()
	st := s.stop()
	s.at(st, vm.StopTrap, "work:5 <lambda>:11", "n: Int = 0")
	// The main thread shows where it is. The task runs alongside it, so
	// when the task traps main is either still returning from Task.spawn or
	// already blocked in Task.await; both are the truth, and which one a
	// run sees is the scheduler's.
	var main vm.Thread
	for _, th := range s.d.Threads() {
		if th.ID != st.Thread {
			main = th
		}
	}
	switch _, stack := s.stack(main.ID); stack {
	case "Task.await:12 <concurrent>:12 concurrent:10 main:10",
		"Task.spawn:11 <concurrent>:11 concurrent:10 main:10":
	default:
		t.Fatalf("the spawning thread's stack: %s", stack)
	}
	s.d.Continue()
	st = s.stop()
	s.at(st, vm.StopTaskFailure, "<concurrent>:12 concurrent:10 main:10", "scope: TaskScope = TaskScope, t: Task<Int> = <task>")
	if !strings.Contains(st.Text, "is too large") {
		t.Fatalf("the failure's text: %q", st.Text)
	}
	s.d.Continue()
	if err := s.finish(); err == nil {
		t.Fatal("the program did not fail")
	}
}

func TestDebug_AnAwaitedTaskFailureIsNotATrapStop(t *testing.T) {
	s := debugProgram(t, taskTrapSrc)
	s.d.SetExceptionFilters(vm.ExceptionFilters{TaskFailures: true})
	s.run()
	st := s.stop()
	if st.Reason != vm.StopTaskFailure {
		t.Fatalf("stopped for %q at %s", st.Reason, st.Pos)
	}
	s.d.Continue()
	if err := s.finish(); err == nil {
		t.Fatal("the program did not fail")
	}
	s = debugProgram(t, taskTrapSrc)
	s.d.SetExceptionFilters(vm.ExceptionFilters{Traps: true})
	s.run()
	st = s.stop()
	s.at(st, vm.StopTrap, "work:5 <lambda>:11", "n: Int = 0")
	s.d.Continue()
	if err := s.finish(); err == nil {
		t.Fatal("the program did not fail")
	}
}

const twoTasksSrc = `import std::io
import std::tasks.Task

fn work(n: Int) -> Int
  r = n * 2
  r
end

fn main()
  v = concurrent scope
    a = Task.spawn(scope, fn -> work(1))
    b = Task.spawn(scope, fn -> work(2))
    Task.await(a) + Task.await(b)
  end
  io.print("${v}")
end
`

// Two tasks reach the same breakpoint. Each is reported, one at a time: one
// that arrives while the other is stopped parks with its stop, and the next
// resume reports it.
func TestDebug_TwoThreadsAtABreakpointAreBothReported(t *testing.T) {
	s := debugProgram(t, twoTasksSrc)
	s.breakAt(5)
	s.run()
	first := s.stop()
	if first.Reason != vm.StopBreakpoint {
		t.Fatalf("stopped for %q", first.Reason)
	}
	s.d.Continue()
	second := s.stop()
	if second.Reason != vm.StopBreakpoint || second.Thread == first.Thread {
		t.Fatalf("the second stop: %+v after %+v", second, first)
	}
	if _, stack := s.stack(second.Thread); !strings.HasPrefix(stack, "work:5 <lambda>:1") {
		t.Fatalf("the second thread's stack: %s", stack)
	}
	s.d.Continue()
	if err := s.finish(); err != nil {
		t.Fatal(err)
	}
	if s.out.String() != "6\n" {
		t.Fatalf("output %q", s.out.String())
	}
}

const stdStepSrc = `import std::io

fn main()
  m = Some(2)
  r = Option.map(m, fn v ->
    w = v * 3
    w
  end)
  io.print("${r}")
end
`

// optionMapLine is the line of `pub fn map` in std's option.nomi, read from the
// embedded source so an edit above it in std does not move these tests.
func optionMapLine(t *testing.T) int {
	t.Helper()
	src, ok := std.ReadFile("option")
	if !ok {
		t.Fatal("std has no option.nomi")
	}
	for i, line := range strings.Split(string(src), "\n") {
		if strings.HasPrefix(strings.TrimSpace(line), "pub fn map<") {
			return i + 1
		}
	}
	t.Fatal("option.nomi declares no `pub fn map`")
	return 0
}

func TestDebug_StepInPassesThroughSkippedFiles(t *testing.T) {
	// Option.map's body is a case whose Some arm calls f on the second line.
	call := "Option<Int>.map:" + strconv.Itoa(optionMapLine(t)+2)
	s := debugProgram(t, stdStepSrc)
	s.d.SetSkipFiles(std.IsSourcePath)
	s.breakAt(5)
	s.run()
	st := s.stop()
	s.at(st, vm.StopBreakpoint, "main:5", "m: Option<Int> = Some(2)")
	s.d.StepIn(st.Thread)
	st = s.stop()
	s.at(st, vm.StopStep, "<lambda>:6 "+call+" main:5", "v: Int = 2")
	s.d.StepOver(st.Thread)
	st = s.stop()
	s.at(st, vm.StopStep, "<lambda>:7 "+call+" main:5", "v: Int = 2, w: Int = 6")
	s.d.StepOver(st.Thread)
	st = s.stop()
	s.at(st, vm.StopStep, "main:9", "m: Option<Int> = Some(2), r: Option<Int> = Some(6)")
	s.d.Continue()
	if err := s.finish(); err != nil {
		t.Fatal(err)
	}
}

func TestDebug_StepInEntersTheStandardLibraryWhenNothingIsSkipped(t *testing.T) {
	first := "Option<Int>.map:" + strconv.Itoa(optionMapLine(t)+1)
	s := debugProgram(t, stdStepSrc)
	s.breakAt(5)
	s.run()
	st := s.stop()
	s.d.StepIn(st.Thread)
	st = s.stop()
	frames, stack := s.stack(st.Thread)
	if stack != first+" main:5" || !std.IsSourcePath(frames[0].Pos.File()) {
		t.Fatalf("step in from main: %s in %s", stack, frames[0].Pos.File())
	}
	s.d.Continue()
	if err := s.finish(); err != nil {
		t.Fatal(err)
	}
}

const oneLineSrc = `import std::io

fn count(n: Int, acc: Int) -> Int
  if n == 0 then acc else count(n - 1, acc + n)
end

fn main()
  io.print("${count(2, 0)}")
end
`

// A line breakpoint stops once each time an activation reaches the line, at
// its first statement, not again at a later statement on the same line.
func TestDebug_ALineBreakpointStopsOncePerPassOverTheLine(t *testing.T) {
	s := debugProgram(t, oneLineSrc)
	s.breakAt(4)
	s.run()
	var stacks []string
	for range 3 {
		st := s.stop()
		_, stack := s.stack(st.Thread)
		stacks = append(stacks, stack)
		s.d.Continue()
	}
	if err := s.finish(); err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(stacks, " | "); got != "count:4 main:8 | count:4(tail) main:8 | count:4(tail) main:8" {
		t.Fatalf("stops: %s", got)
	}
}

// Kill parks a stopped program for good: a resume runs nothing.
func TestDebug_KillEndsAStoppedProgram(t *testing.T) {
	s := debugProgram(t, oneLineSrc)
	s.breakAt(4)
	s.run()
	s.stop()
	s.d.Kill()
	s.d.Continue()
	select {
	case st := <-s.d.Events():
		t.Fatalf("a stop after kill: %+v", st)
	case err := <-s.done:
		t.Fatalf("the program ran on after kill: %v", err)
	case <-time.After(200 * time.Millisecond):
	}
	if s.out.String() != "" {
		t.Fatalf("output after kill: %q", s.out.String())
	}
}
