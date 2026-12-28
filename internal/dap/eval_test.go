package dap

import (
	"encoding/json"
	"strings"
	"testing"
	"time"
)

// setBreakpoints with each breakpoint's own fields (condition, hitCondition,
// logMessage).
func (h *harness) breakWith(file string, bps ...map[string]any) {
	h.t.Helper()
	h.request("setBreakpoints", map[string]any{"source": map[string]any{"path": testdata(file)}, "breakpoints": bps})
}

func (h *harness) eval(frame int, context, expr string) map[string]any {
	h.t.Helper()
	return h.request("evaluate", map[string]any{"expression": expr, "frameId": frame, "context": context})
}

// Watches and hovers of locals and fields, console expressions with a
// structured result, an expression refused for its effect and then run with
// the override, one that loops forever, and one that does not compile.
func TestSession_EvaluatesInTheStoppedFrame(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("eval.nomi"))
	h.breakAt("eval.nomi", 33)
	h.configure()
	thread := h.stopped()
	frames := h.stack(thread)
	top := frames[0]
	body := h.eval(top, "watch", "p")
	h.children(body)
	h.eval(top, "hover", "p.x")
	h.eval(top, "hover", "label")
	h.eval(top, "watch", "norm(p) + Iter.count(xs)")
	body = h.eval(top, "repl", "Point{x: p.y, y: p.x}")
	h.children(body)
	h.eval(top, "repl", "xs |> Iter.map(fn x -> x * label.length) |> Iter.to_list()")
	h.eval(top, "repl", "xs |> Iter.map(fn x -> x * 10) |> Iter.to_list()")
	h.eval(top, "repl", `io.print("from the console")`)
	h.eval(top, "repl", `io.print("from the console") // allow effects`)
	h.eval(top, "hover", `io.print("from a hover") // allow effects`)
	h.eval(top, "repl", "spin(0)")
	h.eval(top, "repl", "nosuch + 1")
	h.eval(top, "clipboard", "xs")
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	h.check("eval")
}

// An expression that calls a function whose cost grows with its argument
// is refused before it runs, as unbounded and not as an effect, and the
// override runs it.
func TestSession_AnUnboundedExpressionIsRefusedAsUnbounded(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("eval.nomi"))
	h.breakAt("eval.nomi", 33)
	h.configure()
	thread := h.stopped()
	top := h.stack(thread)[0]
	if body := h.eval(top, "watch", "String.repeat(label, 3)"); body["result"] != nil {
		t.Errorf("the watch ran: %v", body)
	}
	refused := h.log.String()
	ran := h.eval(top, "watch", "String.repeat(label, 3) // allow effects")
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	want := "not run, because the expression calls strings.String.repeat, whose cost grows with its argument, so it may not finish."
	if !strings.Contains(refused, want) || strings.Contains(refused, "which is an effect") {
		t.Errorf("the refusal does not read %q:\n%s", want, refused)
	}
	if ran["result"] != `"ptptpt"` {
		t.Errorf("with the override, the watch = %v, want \"ptptpt\"", ran)
	}
}

// An expression reads the app fields in force in the frame, with no
// `// allow effects`, since reading one is no effect: boot's value before
// the `with`, the replacement after it, read directly and through a
// function of the program.
func TestSession_AnExpressionReadsTheAppFieldsInForce(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("app_eval.nomi"))
	h.breakWith("app_eval.nomi", map[string]any{"line": 18}, map[string]any{"line": 20})
	h.configure()
	var got []any
	for range 2 {
		thread := h.stopped()
		top := h.stack(thread)[0]
		got = append(got, h.eval(top, "watch", "App.limit + n")["result"], h.eval(top, "hover", "over?(n)")["result"])
		h.do("continue", thread)
	}
	h.wait("terminated")
	h.disconnect()
	want := []any{"8", "True", "15", "False"}
	for i := range want {
		if i >= len(got) || got[i] != want[i] {
			t.Fatalf("results = %v, want %v; transcript:\n%s", got, want, h.log.String())
		}
	}
}

// A tuple's children are named by the ordinals that read them, a named
// tuple's too, and an item past the twentieth by its index. A watch of an
// ordinal path is read from the frame with nothing compiled: its type is the
// value's runtime type (`Tuple`), where a compiled expression's is its
// static type (`(Int, String)`). `pair.0` is not Nomi, and the compiler
// says so.
func TestSession_TupleItemsByOrdinal(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("tuples.nomi"))
	h.breakAt("tuples.nomi", 10)
	h.configure()
	thread := h.stopped()
	top := h.stack(thread)[0]
	h.children(h.eval(top, "watch", "pair"))
	h.children(h.eval(top, "watch", "span"))
	h.children(h.eval(top, "watch", "wide"))
	h.children(h.eval(top, "watch", "nested.second"))
	h.eval(top, "watch", "nested.second.first")
	h.eval(top, "watch", "span.second")
	h.eval(top, "watch", "pair.0")
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	h.check("tuples")
}

// A condition true at one pass, a condition never true, a hit count, a
// logpoint, a condition that does not compile, one that is not a Bool, and
// one that traps when it runs.
func TestSession_ConditionsHitCountsAndLogpoints(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("eval.nomi"))
	h.breakWith("eval.nomi",
		map[string]any{"line": 29, "condition": "i == 3"},
		map[string]any{"line": 33, "condition": "p.x > 100"},
		map[string]any{"line": 23, "condition": "nosuch > 1"},
		map[string]any{"line": 24, "condition": "p.x + 1"},
		map[string]any{"line": 25, "hitCondition": "every other"},
	)
	h.configure()
	thread := h.stopped()
	frames := h.stack(thread)
	h.eval(frames[0], "watch", "i")
	h.breakWith("eval.nomi", map[string]any{"line": 29, "hitCondition": "% 2"})
	h.do("continue", thread)
	h.stopped()
	frames = h.stack(thread)
	h.eval(frames[0], "watch", "i")
	h.breakWith("eval.nomi",
		map[string]any{"line": 29, "logMessage": "{label} {{i}} is {i}, doubled {i * 2}, over zero {i / must NonZeroInt.option_from(i - i)}"},
		map[string]any{"line": 33, "hitCondition": ">= 1", "condition": "10 / must NonZeroInt.option_from(p.x - 3) > 0"},
	)
	h.do("continue", thread)
	h.stopped()
	frames = h.stack(thread)
	h.locals(frames[0])
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	h.check("conditions")
}

// What both engines answer: a condition that is a name or a field, with a hit
// count, a log message of names and fields, and the watches, hovers and copies
// of them.
func TestSession_NamesAndFieldsAtABreakpoint(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("reads.nomi"))
	h.breakWith("reads.nomi",
		map[string]any{"line": 12, "condition": "step.even", "logMessage": "{i}: {step.name} {{as}} {step}"},
		map[string]any{"line": 13, "condition": "even", "hitCondition": "== 2"},
	)
	h.configure()
	thread := h.stopped()
	top := h.stack(thread)[0]
	h.eval(top, "hover", "i")
	h.eval(top, "watch", "step.name")
	h.children(h.eval(top, "repl", "step"))
	h.eval(top, "clipboard", "step")
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	h.check("reads")
}

// children requests the variables of an evaluation's result, when it has
// any.
func (h *harness) children(body map[string]any) {
	h.t.Helper()
	if ref, ok := body["variablesReference"].(float64); ok && ref > 0 {
		h.variables(map[string]any{"variablesReference": int(ref)})
		return
	}
	h.note("no children")
}

// The pipeline scope: an eager pipeline stopped at its last stage, a lazy
// one before its forcing stage runs, and the lazy one after it, with what
// each lazy stage passed on.
func TestSession_ThePipelineScope(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("pipeline.nomi"))
	h.breakAt("pipeline.nomi", 17, 23, 25)
	h.configure()
	for range 3 {
		thread := h.stopped()
		frames := h.stack(thread)
		body := h.request("scopes", map[string]any{"frameId": frames[0]})
		for _, s := range body["scopes"].([]any) {
			s := s.(map[string]any)
			if s["name"] == "Pipeline" {
				refs := h.variables(map[string]any{"variablesReference": int(s["variablesReference"].(float64))})
				if ref := refs["|> Iter.filter(fn x -> x > 15)"]; ref > 0 {
					h.variables(map[string]any{"variablesReference": ref})
				}
			}
		}
		h.do("continue", thread)
	}
	h.wait("terminated")
	h.disconnect()
	h.check("pipeline")
}

// Pause while the only thread waits for input: the program stops at once,
// and the thread's stack starts at the read.
func TestSession_PauseWhileBlockedOnInput(t *testing.T) {
	h := newHarness(t)
	h.start(true, map[string]any{"mode": "run", "program": testdata("interactive.nomi")})
	h.configure()
	if h.termIn == nil {
		t.Fatalf("no terminal was opened; transcript:\n%s", h.log.String())
	}
	deadline := time.Now().Add(10 * time.Second)
	for !strings.Contains(h.termOut.String(), "type lines") && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	// The read starts right after the prompt is printed.
	time.Sleep(300 * time.Millisecond)
	h.request("pause", map[string]any{"threadId": 1})
	thread := h.stopped()
	h.request("threads", nil)
	h.stack(thread)
	h.do("continue", thread)
	h.termIn.Write([]byte("alpha\n"))
	h.termIn.Close()
	h.wait("terminated")
	h.disconnect()
	h.check("pause_blocked")
}

// Pause while main awaits a task and the task waits for input: both threads
// are in calls into Go, and each shows its stack from its call.
func TestSession_PauseWhileEveryThreadIsBlocked(t *testing.T) {
	h := newHarness(t)
	h.start(true, map[string]any{"mode": "run", "program": testdata("blocked_task.nomi")})
	h.configure()
	if h.termIn == nil {
		t.Fatalf("no terminal was opened; transcript:\n%s", h.log.String())
	}
	deadline := time.Now().Add(10 * time.Second)
	for !strings.Contains(h.termOut.String(), "waiting") && time.Now().Before(deadline) {
		time.Sleep(10 * time.Millisecond)
	}
	time.Sleep(300 * time.Millisecond)
	h.request("pause", map[string]any{"threadId": 1})
	thread := h.stopped()
	h.request("threads", nil)
	h.stack(1)
	h.stack(2)
	h.do("continue", thread)
	h.termIn.Write([]byte("alpha\n"))
	h.termIn.Close()
	h.wait("terminated")
	// The program's last line reaches the terminal stub after the session
	// ends; the stub ends once it has written everything.
	select {
	case <-h.termDone:
	case <-time.After(10 * time.Second):
		t.Fatal("the terminal stub did not end with the program")
	}
	h.disconnect()
	h.note("terminal: %q", h.termOut.String())
	h.check("pause_blocked_task")
}

// Restart the top frame; refuse main's frame below an Iter.map callback,
// and a frame a tail call replaced.
func TestSession_RestartFrame(t *testing.T) {
	h := newHarness(t)
	h.start(false, runConfig("restart.nomi"))
	h.breakAt("restart.nomi", 6)
	h.configure()
	thread := h.stopped()
	frames := h.stack(thread)
	h.request("restartFrame", map[string]any{"frameId": frames[0]})
	h.stopped()
	frames = h.stack(thread)
	h.locals(frames[0])
	h.do("continue", thread)
	h.stopped()
	h.do("continue", thread)
	h.stopped()
	frames = h.stack(thread)
	h.request("restartFrame", map[string]any{"frameId": frames[len(frames)-1]})
	h.request("restartFrame", map[string]any{"frameId": frames[0]})
	h.breakAt("restart.nomi")
	h.do("continue", thread)
	h.wait("terminated")
	h.disconnect()
	h.check("restart")
}

// A launch's line may be a string of digits, as Zed writes `$ZED_ROW` into a
// configuration.
func TestLaunchLineMayBeAString(t *testing.T) {
	for _, c := range []struct {
		json string
		line int
	}{{`{"line": 12}`, 12}, {`{"line": "12"}`, 12}, {`{}`, 0}} {
		var a launchArgs
		if err := json.Unmarshal([]byte(c.json), &a); err != nil || int(a.Line) != c.line {
			t.Errorf("%s: line %d, error %v; want %d", c.json, a.Line, err, c.line)
		}
	}
	var a launchArgs
	if err := json.Unmarshal([]byte(`{"line": "$ZED_ROW"}`), &a); err == nil {
		t.Errorf("an unsubstituted variable parsed as line %d", a.Line)
	}
}
