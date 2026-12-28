package dap

import (
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
)

// target is a session's program on the engine that runs it: this process's VM
// (onvm.go) or the Rust engine's process (onengine.go).
type target interface {
	// Run runs the program as `nomi run` or `nomi test` would, and answers its
	// exit status, or false when it was killed.
	Run() (int, bool)
	// Kill ends the program where it stands.
	Kill()
}

// debugger is what a session asks of the debugger over its program. The two
// implementations are vm.Debugger's own methods, with values and scopes that
// either engine can have, and the engine's protocol. A method's rules are at
// vm.Debugger's.
type debugger interface {
	Events() <-chan vm.Stop
	SetExceptionFilters(vm.ExceptionFilters)
	SetBreakpoints(file string, at []breakpointSpec) []vm.Breakpoint
	SetFunctionBreakpoints(at []breakpointSpec) []vm.FunctionBreakpoint
	// LineNames and FunctionNames are the names an expression can read at a
	// breakpoint, before the program comes to it. False when it lands
	// nowhere.
	LineNames(file string, line int) (names, bool)
	FunctionNames(function string) (names, bool)

	Pause()
	Continue()
	StepIn(thread int)
	StepOver(thread int)
	StepOut(thread int)
	StepInto(thread, target int) error
	RestartFrame(frame int) (string, error)
	StepBack(thread int) error
	ReverseContinue(thread int) error

	Threads() []vm.Thread
	Stack(thread int) ([]vm.StackFrame, error)
	StepInTargets(frame int) ([]vm.StepTarget, error)
	Locals(frame int) ([]local, error)
	Pipeline(frame int) ([]local, error)
	Captured(frame int) ([]vm.Captured, error)
	Scope(frame int) (scope, error)
}

// breakpointSpec is a breakpoint of a line, or of the function that Name
// names. Hit, when not nil, decides whether it stops the program.
type breakpointSpec struct {
	Line int
	Name string
	Hit  func(arrival) vm.Hit
}

// arrival is the program at a breakpoint that decides whether to stop.
type arrival struct {
	scope
	Pos ir.Pos
	// Pass names the run of the program: going back starts another.
	// Replaying says that this point was passed in a run before.
	Pass      uint64
	Replaying bool
}

// names are the variables of a place in the source.
type names interface {
	// check answers the type of expr, or "" when only its value tells, and why
	// it cannot be evaluated there.
	check(expr string) (string, error)
}

// scope is a stopped frame, or a breakpoint the program came to, as an
// expression sees it.
type scope interface {
	eval(expr string, as form, allowEffects bool) (result, error)
}

// form is what the text of a result is.
type form uint8

const (
	// asShown is the value's text in the variables tree, short for a large
	// value.
	asShown form = iota
	// asRow is the whole value on one line.
	asRow
	// asCharacters is what a String holds, and any other value as shown.
	asCharacters
)

// result is what an expression came to. Type is as the program writes it, or
// "" when only the value tells.
type result struct {
	Value value
	Type  string
	Text  string
}

// value is a value of the program as the variables tree shows it
// (rt.Inspected).
type value interface {
	Type() string
	Text() string
	NumChildren() int
	Children(start, count int) []child
}

type child struct {
	Name  string
	Value value
}

// local is a name of a frame, or a stage of its pipeline (vm.Variable).
type local struct {
	Name, Type string
	Value      value
	// Text, when set, is shown in place of the value's own.
	Text string
	Decl ir.Pos
}

// inspected is a value of this process's VM.
type inspected struct{ rt.Inspected }

func (v inspected) Children(start, count int) []child {
	var out []child
	for _, c := range v.Inspected.Children(start, count) {
		out = append(out, child{c.Name, inspected{c.Value}})
	}
	return out
}
