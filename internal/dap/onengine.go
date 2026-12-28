package dap

import (
	"errors"
	"fmt"
	"io"
	"os"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/rustengine"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/vmhost"
)

// onEngine is a program that the Rust engine runs, and its debugger. The two
// name threads, frames, targets and stops alike, so it carries what the
// engine says over to the VM's types, and decides here what a breakpoint asks.
type onEngine struct {
	sess   *session
	e      *rustengine.Debugging
	stops  chan vm.Stop
	killed sync.Once

	mu sync.Mutex
	// hits decide the breakpoints that ask, by the number the engine asks
	// with.
	hits map[int]func(arrival) vm.Hit
	asks int
}

// runOnEngine starts the engine on the session's program, which runs once the
// client's configuration is done.
func (sess *session) runOnEngine(engine *rustengine.Engine) error {
	if format, _ := vmhost.ParseTestFormat(sess.args.Format); sess.test && format == vmhost.TestFormatJSON {
		return rustengine.Unsupported(`a test launch with "format": "json"`)
	}
	image, err := sess.image()
	if err != nil {
		return err
	}
	if sess.test {
		if restore, err := vmhost.DefaultTestEnv(); err == nil {
			defer restore()
		}
	}
	e, err := engine.Debug(image, sess.args.Args)
	if err != nil {
		return err
	}
	on := &onEngine{sess: sess, e: e, stops: make(chan vm.Stop), hits: map[int]func(arrival) vm.Hit{}}
	sess.prog = on
	if sess.args.NoDebug {
		on.SetExceptionFilters(vm.ExceptionFilters{})
		return nil
	}
	_ = e.Ask("skip", map[string]any{"library": sess.justMyCode()}, nil)
	sess.d = on
	return nil
}

// image is the program for the engine to run, or why it does not run whole.
func (sess *session) image() ([]byte, error) {
	image, cases, err := []byte(nil), 1, error(nil)
	if sess.test {
		image, cases, err = sess.p.TestImage()
	} else {
		image, err = sess.p.EngineImage()
	}
	if err != nil {
		var b strings.Builder
		if blocked, ok := vmhost.IsBlocked(err); ok {
			blocked.Write(&b, vmhost.DisplayPath(sess.path))
		} else {
			vmhost.WriteFailure(&b, err)
		}
		return nil, errors.New(b.String())
	}
	if cases == 0 {
		return nil, fmt.Errorf("%s has no tests", vmhost.DisplayPath(sess.path))
	}
	return image, nil
}

// started is what the engine is to start: main, or the tests the launch
// selects.
func (on *onEngine) started() map[string]any {
	sess := on.sess
	if !sess.test {
		return nil
	}
	tests := map[string]any{"label": vmhost.DisplayPath(sess.path)}
	if opts := sess.selected(); opts.LineSet {
		only := []string{}
		if src, err := os.ReadFile(sess.path); err == nil {
			if nodes, err := parser.Parse(lexer.Lex(string(src))); err == nil {
				for _, test := range frontend.SelectTests(nodes, opts) {
					only = append(only, test.FullName())
				}
			}
		}
		tests["only"] = only
	}
	return map[string]any{"tests": tests}
}

func (on *onEngine) Run() (int, bool) {
	defer on.e.Close()
	stderr := on.sess.io.stderr()
	if err := on.e.Ask("start", on.started(), nil); err != nil {
		return on.broke()
	}
	for {
		ev, ok := on.e.Next()
		if !ok {
			return on.broke()
		}
		switch ev.Kind {
		case "stopped":
			stop := vm.Stop{Reason: vm.StopReason(ev.Reason), Thread: ev.Thread, Pos: posOf(ev.Pos),
				Text: ev.Text, Functions: ev.Functions, NotLines: !ev.AtLine}
			select {
			case on.stops <- stop:
			case <-on.sess.s.quit:
			}
		case "arrived":
			on.arrived(ev)
		case "wrote":
			from, to := on.e.Stdout, on.sess.io.stdout()
			if ev.To == "stderr" {
				from, to = on.e.Stderr, stderr
			}
			octets := make([]byte, ev.Bytes)
			if _, err := io.ReadFull(from, octets); err == nil {
				_, _ = to.Write(octets)
			}
		case "reads":
			// The read may last, and the program may stop meanwhile.
			go on.give()
		case "ended":
			if ev.Error != nil {
				fmt.Fprintf(stderr, "nomi-engine: %s\n", *ev.Error)
			}
			return ev.Status, true
		}
	}
}

// broke is the end of an engine that did not say how the program ended.
func (on *onEngine) broke() (int, bool) {
	on.sess.mu.Lock()
	killed := on.sess.killed
	on.sess.mu.Unlock()
	if killed {
		return 0, false
	}
	fmt.Fprintf(on.sess.io.stderr(), "%sthe Rust engine ended before the program did\n", on.e.Left())
	return 1, true
}

// give hands the program what one read of its input answers.
func (on *onEngine) give() {
	chunk := make([]byte, 4096)
	n, err := on.sess.io.stdin().Read(chunk)
	if n > 0 {
		_, _ = on.e.Stdin.Write(chunk[:n])
	}
	if err != nil {
		_ = on.e.Stdin.Close()
	}
}

func (on *onEngine) Kill() { on.killed.Do(on.e.Kill) }

// --- the debugger -----------------------------------------------------------

// ask is a request whose failure means only that the program has ended, which
// the session hears of by itself.
func (on *onEngine) ask(do string, with map[string]any, answer any) { _ = on.e.Ask(do, with, answer) }

func (on *onEngine) Events() <-chan vm.Stop { return on.stops }

func (on *onEngine) SetExceptionFilters(f vm.ExceptionFilters) {
	on.ask("exceptions", map[string]any{"faults": f.Traps, "assertions": f.Assertions,
		"main_errors": f.MainErrors, "task_failures": f.TaskFailures}, nil)
}

// asked are breakpoints as a request lists them. One that decides is numbered.
func (on *onEngine) asked(at []breakpointSpec) []map[string]any {
	on.mu.Lock()
	defer on.mu.Unlock()
	out := []map[string]any{}
	for _, b := range at {
		asked := map[string]any{"line": b.Line, "name": b.Name}
		if b.Hit != nil {
			on.asks++
			on.hits[on.asks] = b.Hit
			asked["asks"] = on.asks
		}
		out = append(out, asked)
	}
	return out
}

func (on *onEngine) SetBreakpoints(file string, at []breakpointSpec) []vm.Breakpoint {
	var answer struct{ Lines []*int }
	on.ask("breakpoints", map[string]any{"file": file, "at": on.asked(at)}, &answer)
	out := make([]vm.Breakpoint, len(at))
	for i, b := range at {
		out[i].Line = b.Line
		if i < len(answer.Lines) && answer.Lines[i] != nil {
			out[i].Verified, out[i].Resolved = true, *answer.Lines[i]
		}
	}
	return out
}

func (on *onEngine) SetFunctionBreakpoints(at []breakpointSpec) []vm.FunctionBreakpoint {
	var answer struct {
		Functions []struct {
			Functions, Similar []string
			Pos                *rustengine.Pos
		}
	}
	on.ask("functions", map[string]any{"at": on.asked(at)}, &answer)
	out := make([]vm.FunctionBreakpoint, len(at))
	for i, b := range at {
		out[i].Name = b.Name
		if i < len(answer.Functions) {
			f := answer.Functions[i]
			out[i] = vm.FunctionBreakpoint{Name: b.Name, Verified: len(f.Functions) > 0,
				Pos: posOf(f.Pos), Functions: f.Functions, Similar: f.Similar}
		}
	}
	return out
}

func (on *onEngine) LineNames(string, int) (names, bool) { return engineScope{}, true }
func (on *onEngine) FunctionNames(string) (names, bool)  { return engineScope{}, true }

// arrived decides a breakpoint that asks.
func (on *onEngine) arrived(ev rustengine.Event) {
	on.mu.Lock()
	decide := on.hits[ev.Breakpoint]
	on.mu.Unlock()
	hit := vm.Hit{}
	if decide != nil {
		hit = decide(arrival{scope: engineScope{on, 0}, Pos: posOf(ev.Pos), Pass: ev.Run, Replaying: ev.Replays})
	}
	on.e.Tell("decide", map[string]any{"stops": hit.Stop, "text": hit.Text})
}

func (on *onEngine) Pause()    { on.ask("pause", nil, nil) }
func (on *onEngine) Continue() { on.ask("resume", map[string]any{"how": "continue"}, nil) }

func (on *onEngine) StepIn(thread int)   { on.step("in", thread) }
func (on *onEngine) StepOver(thread int) { on.step("over", thread) }
func (on *onEngine) StepOut(thread int)  { on.step("out", thread) }

func (on *onEngine) step(how string, thread int) {
	on.ask("resume", map[string]any{"how": how, "thread": thread}, nil)
}

func (on *onEngine) StepInto(_, target int) error {
	return on.e.Ask("resume", map[string]any{"how": "into", "target": target}, nil)
}

func (on *onEngine) RestartFrame(frame int) (string, error) {
	var answer struct{ Name string }
	err := on.e.Ask("restart", map[string]any{"frame": frame}, &answer)
	return answer.Name, err
}

func (on *onEngine) StepBack(thread int) error        { return on.back("back", thread) }
func (on *onEngine) ReverseContinue(thread int) error { return on.back("reverse", thread) }

// back goes back, or answers the VM's own error for the same reason: the two
// engines word them alike (rust/nomi-vm/tests/debugging.rs holds them to it).
func (on *onEngine) back(do string, thread int) error {
	err := on.e.Ask(do, map[string]any{"thread": thread}, nil)
	if err == nil {
		return nil
	}
	if err.Error() == vm.ErrNoHistory.Error() {
		return vm.ErrNoHistory
	}
	if why, off := strings.CutPrefix(err.Error(), vm.ErrStepBackOff.Error()); off {
		return fmt.Errorf("%w%s", vm.ErrStepBackOff, why)
	}
	return err
}

func (on *onEngine) Threads() []vm.Thread {
	var answer struct{ Threads []vm.Thread }
	on.ask("threads", nil, &answer)
	return answer.Threads
}

func (on *onEngine) Stack(thread int) ([]vm.StackFrame, error) {
	var answer struct {
		Frames []struct {
			ID               int
			Name             string
			Pos              *rustengine.Pos
			Replaced, Native bool
		}
	}
	err := on.e.Ask("stack", map[string]any{"thread": thread}, &answer)
	var out []vm.StackFrame
	for _, f := range answer.Frames {
		out = append(out, vm.StackFrame{ID: f.ID, Name: f.Name, Pos: posOf(f.Pos), Tail: f.Replaced, Via: f.Native})
	}
	return out, err
}

func (on *onEngine) StepInTargets(frame int) ([]vm.StepTarget, error) {
	var answer struct {
		Targets []struct {
			ID    int
			Label string
			Pos   *rustengine.Pos
		}
	}
	err := on.e.Ask("targets", map[string]any{"frame": frame}, &answer)
	var out []vm.StepTarget
	for _, t := range answer.Targets {
		out = append(out, vm.StepTarget{ID: t.ID, Label: t.Label, Pos: posOf(t.Pos)})
	}
	return out, err
}

func (on *onEngine) Locals(frame int) ([]local, error)   { return on.variables("variables", frame) }
func (on *onEngine) Pipeline(frame int) ([]local, error) { return on.variables("pipeline", frame) }

func (on *onEngine) variables(do string, frame int) ([]local, error) {
	var answer struct {
		Variables []struct {
			Name, Type string
			Value      engineData
			Text       string
			Bound      *rustengine.Pos
		}
	}
	err := on.e.Ask(do, map[string]any{"frame": frame}, &answer)
	var out []local
	for _, v := range answer.Variables {
		out = append(out, local{v.Name, v.Type, engineValue{on, v.Value}, v.Text, posOf(v.Bound)})
	}
	return out, err
}

func (on *onEngine) Captured(frame int) ([]vm.Captured, error) {
	var answer struct {
		Captured []struct {
			Label                      string
			Site                       *rustengine.Pos
			Output, Errors, Transcript string
			Replay                     *struct {
				Read, Unread []string
				Diverged     string
			}
		}
	}
	err := on.e.Ask("captured", map[string]any{"frame": frame}, &answer)
	var out []vm.Captured
	for _, c := range answer.Captured {
		view := rt.CaptureView{Output: c.Output, Errors: c.Errors, Transcript: c.Transcript}
		if r := c.Replay; r != nil {
			view.Replay, view.Read, view.Unread, view.Diverged = true, r.Read, r.Unread, r.Diverged
		}
		out = append(out, vm.Captured{Label: c.Label, Site: posOf(c.Site), CaptureView: view})
	}
	return out, err
}

func (on *onEngine) Scope(frame int) (scope, error) { return engineScope{on, frame}, nil }

func posOf(p *rustengine.Pos) ir.Pos {
	if p == nil || p.File == "" {
		return ir.Pos{}
	}
	return ir.Spanning(p.File, p.Line, p.Col, p.EndLine, p.EndCol)
}

// --- values -----------------------------------------------------------------

// engineData is a value as the engine describes it. Ref names it until the
// program goes on, when it has parts.
type engineData struct {
	Type, Text string
	Parts, Ref int
}

type engineValue struct {
	on   *onEngine
	data engineData
}

func (v engineValue) Type() string     { return v.data.Type }
func (v engineValue) Text() string     { return v.data.Text }
func (v engineValue) NumChildren() int { return v.data.Parts }

func (v engineValue) Children(start, count int) []child {
	if v.data.Ref == 0 {
		return nil
	}
	var answer struct {
		Children []struct {
			Name  string
			Value engineData
		}
	}
	v.on.ask("children", map[string]any{"ref": v.data.Ref, "from": start, "count": count}, &answer)
	var out []child
	for _, c := range answer.Children {
		out = append(out, child{c.Name, engineValue{v.on, c.Value}})
	}
	return out
}

// engineScope is a stopped frame, or with frame 0 the breakpoint the engine
// asks about. The engine reads names and fields. An expression of any other
// kind needs the compiler, whose code for it the engine cannot take yet.
type engineScope struct {
	on    *onEngine
	frame int
}

// beyondEngine is an expression the Rust engine cannot evaluate.
type beyondEngine struct{ expr string }

func (e *beyondEngine) Error() string {
	return fmt.Sprintf("`%s` is not a variable here or a field of one, and the Rust engine cannot evaluate "+
		"anything else yet; unset %s to debug on the VM", e.expr, rustengine.ChosenEnv)
}

func (engineScope) check(expr string) (string, error) {
	if _, isPath := pathOf(expr); !isPath {
		return "", &beyondEngine{expr}
	}
	return "", nil
}

func (s engineScope) eval(expr string, as form, _ bool) (result, error) {
	if _, err := s.check(expr); err != nil {
		return result{}, err
	}
	with := map[string]any{"path": strings.TrimSpace(expr)}
	if s.frame != 0 {
		with["frame"] = s.frame
	}
	switch as {
	case asRow:
		with["as"] = "row"
	case asCharacters:
		with["as"] = "characters"
	}
	var answer struct {
		Type  string
		Value *engineData
	}
	if err := s.on.e.Ask("read", with, &answer); err != nil {
		return result{}, err
	}
	if answer.Value == nil {
		return result{}, &beyondEngine{expr}
	}
	return result{Value: engineValue{s.on, *answer.Value}, Type: answer.Type, Text: answer.Value.Text}, nil
}
