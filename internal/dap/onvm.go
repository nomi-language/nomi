package dap

import (
	"context"
	"strings"
	"sync"
	"time"

	"github.com/nomi-language/nomi/internal/vm"
	"github.com/nomi-language/nomi/rt"
	"github.com/nomi-language/nomi/std"
	"github.com/nomi-language/nomi/vmhost"
)

// onVM is a program that runs in this process.
type onVM struct {
	sess *session
	p    *vmhost.Program
	// d is nil for a launch without debugging (noDebug).
	d *vm.Debugger
	// cache holds the expressions compiled for evaluation.
	cache compileCache
}

// vmDebugger is the debugger of a program that runs in this process.
type vmDebugger struct {
	*vm.Debugger
	on *onVM
}

// runOnVM prepares the session's program to run in this process.
func (sess *session) runOnVM() {
	on := &onVM{sess: sess, p: sess.p}
	sess.prog = on
	if sess.args.NoDebug {
		return
	}
	on.d = vm.NewDebugger()
	if sess.justMyCode() {
		on.d.SetSkipFiles(std.IsSourcePath)
	}
	sess.p.SetDebugger(on.d)
	sess.d = vmDebugger{on.d, on}
}

func (on *onVM) Run() (int, bool) {
	for {
		var pass *vm.Pass
		if on.d != nil {
			pass = on.d.StartPass()
		}
		code := on.run(pass)
		if pass == nil || !pass.Abandoned() {
			return code, true
		}
		// A step back or reverse continue abandoned this run of the
		// program and planned the replay that runs next.
		if !on.d.Planned() {
			return 0, false
		}
	}
}

func (on *onVM) Kill() {
	if on.d != nil {
		on.d.Kill()
	}
}

// run runs the program as `nomi run` or `nomi test` would, and answers its
// exit status. On a debug machine it is one pass over the program
// (vm.Pass): what a replay of recorded history writes is dropped.
func (on *onVM) run(pass *vm.Pass) int {
	sess := on.sess
	out, errOut := sess.io.stdout(), sess.io.stderr()
	if pass != nil {
		out, errOut = pass.Gate(out), pass.Gate(errOut)
	}
	// The program's own stderr (`io.eprint`) is gated as its stdout is.
	on.p.SetErrorOutput(errOut)
	if !sess.test {
		err := on.p.Run(context.Background(), out, sess.args.Args, false)
		if err == nil {
			return 0
		}
		if blocked, ok := vmhost.IsBlocked(err); ok {
			blocked.Write(errOut, vmhost.DisplayPath(sess.path))
			return 1
		}
		vmhost.WriteFailure(errOut, err)
		return vmhost.ExitCode(err)
	}
	if restore, err := vmhost.DefaultTestEnv(); err == nil {
		defer restore()
	}
	format := vmhost.TestFormatText
	if sess.args.Format != "" {
		format, _ = vmhost.ParseTestFormat(sess.args.Format)
	}
	rep := vmhost.NewTestReportFormat(out, format)
	// A case's own output is in its record; in json mode the output stream
	// carries only records, so output from outside every case goes to the
	// error stream, as `nomi test --format json` sends it.
	caseOut := out
	if format == vmhost.TestFormatJSON {
		caseOut = errOut
	}
	// Each case's output reaches the console as the case writes it, so a
	// stopped case shows what it has printed so far, and the text report
	// does not print it again under the case's line. It goes to the
	// program's output in json mode too, where a test runner finds the
	// records among other lines; the records still carry it.
	on.p.StreamTestOutput(out)
	label := func(name string) string { return vmhost.TestName(sess.path, name) }
	on.p.Test(caseOut, rep, sess.path, sess.selected(), label)
	if rep.Summary() {
		return 1
	}
	return 0
}

// --- the debugger -----------------------------------------------------------

func hitOf(hit func(arrival) vm.Hit, on *onVM) func(*vm.Scope) vm.Hit {
	if hit == nil {
		return nil
	}
	return func(s *vm.Scope) vm.Hit {
		return hit(arrival{scope: vmScope{s, on}, Pos: s.Pos, Pass: s.Pass, Replaying: s.Replaying})
	}
}

func (d vmDebugger) SetBreakpoints(file string, at []breakpointSpec) []vm.Breakpoint {
	var specs []vm.BreakpointSpec
	for _, b := range at {
		specs = append(specs, vm.BreakpointSpec{Line: b.Line, Hit: hitOf(b.Hit, d.on)})
	}
	return d.SetBreakpointSpecs(file, specs)
}

func (d vmDebugger) SetFunctionBreakpoints(at []breakpointSpec) []vm.FunctionBreakpoint {
	var specs []vm.FunctionBreakpointSpec
	for _, b := range at {
		specs = append(specs, vm.FunctionBreakpointSpec{Name: b.Name, Hit: hitOf(b.Hit, d.on)})
	}
	return d.Debugger.SetFunctionBreakpoints(specs)
}

func (d vmDebugger) LineNames(file string, line int) (names, bool) {
	s, landed := d.LineScope(file, line)
	return vmScope{&s, d.on}, landed
}

func (d vmDebugger) FunctionNames(function string) (names, bool) {
	s, found := d.FunctionScope(function)
	return vmScope{&s, d.on}, found
}

func (d vmDebugger) Locals(frame int) ([]local, error) {
	vars, err := d.Debugger.Locals(frame)
	return locals(vars), err
}

func (d vmDebugger) Pipeline(frame int) ([]local, error) {
	stages, err := d.Debugger.Pipeline(frame)
	return locals(stages), err
}

func locals(vars []vm.Variable) []local {
	var out []local
	for _, v := range vars {
		out = append(out, local{v.Name, v.Type, inspected{v.Value}, v.Text, v.Decl})
	}
	return out
}

func (d vmDebugger) Scope(frame int) (scope, error) {
	s, err := d.Debugger.Scope(frame)
	return vmScope{s, d.on}, err
}

// --- expressions ------------------------------------------------------------

// evalSteps and evalTime bound one evaluation.
const (
	evalSteps = 1_000_000
	evalTime  = 2 * time.Second
)

func evalLimits() vmhost.EvalLimits {
	return vmhost.EvalLimits{Steps: evalSteps, Deadline: time.Now().Add(evalTime)}
}

// vmScope is a frame of this process's VM, or a place in the source, whose
// variables have no values.
type vmScope struct {
	*vm.Scope
	on *onVM
}

func (s vmScope) check(expr string) (string, error) {
	e, err := s.on.compile(s.Pos.File(), s.Vars, expr)
	if err != nil {
		return "", err
	}
	return e.Type, nil
}

func (s vmScope) eval(expr string, as form, allowEffects bool) (result, error) {
	v, typ, err := s.evalIn(expr, allowEffects)
	if err != nil {
		return result{}, err
	}
	out := result{Value: inspected{rt.Inspect(v)}, Type: typ}
	text, isString := v.(string)
	switch {
	case as == asRow:
		out.Text = rt.RowText(v)
	case as == asCharacters && isString:
		out.Text = text
	default:
		out.Text = out.Value.Text()
	}
	return out, nil
}

// evalIn evaluates expr, answering its value and type.
func (s vmScope) evalIn(expr string, allowEffects bool) (any, string, error) {
	if v, typ, ok := readPath(s.Scope, expr); ok {
		return v, typ, nil
	}
	e, err := s.on.compile(s.Pos.File(), s.Vars, expr)
	if err != nil {
		return nil, "", err
	}
	v, err := e.Run(s.Scope, evalLimits(), allowEffects)
	if err != nil {
		return nil, "", err
	}
	return v, e.Type, nil
}

// compileCache holds compiled expressions by file, scope and text, so a
// condition evaluated at every pass of a loop compiles once.
type compileCache struct {
	mu    sync.Mutex
	exprs map[string]*compiled
}

type compiled struct {
	once sync.Once
	expr *vmhost.DebugExpr
	err  error
}

// compile is expr compiled for a frame of file whose variables are vars.
func (on *onVM) compile(file string, vars []vm.ScopeVar, expr string) (*vmhost.DebugExpr, error) {
	params := make([]vmhost.DebugParam, len(vars))
	var key strings.Builder
	key.WriteString(file + "\x00" + expr)
	for i, v := range vars {
		params[i] = vmhost.DebugParam{Name: v.Name, Type: v.Type}
		key.WriteString("\x00" + v.Name + ":" + v.Type)
	}
	c := &on.cache
	c.mu.Lock()
	if c.exprs == nil {
		c.exprs = map[string]*compiled{}
	}
	entry, ok := c.exprs[key.String()]
	if !ok {
		entry = &compiled{}
		c.exprs[key.String()] = entry
	}
	c.mu.Unlock()
	entry.once.Do(func() { entry.expr, entry.err = on.p.CompileExpr(file, params, expr) })
	return entry.expr, entry.err
}

// readPath reads a variable, or a path of field and tuple ordinal names on
// one, from scope. It follows the variable tree's children by name
// (rt.Inspect), which names a struct's fields and a tuple's items as the
// program reads them.
func readPath(scope *vm.Scope, expr string) (any, string, bool) {
	parts, isPath := pathOf(expr)
	if !isPath {
		return nil, "", false
	}
	v, ok := scope.Var(parts[0])
	if !ok {
		return nil, "", false
	}
	if len(parts) == 1 {
		return v.Value, v.Type, true
	}
	node := rt.Inspect(v.Value)
	for _, p := range parts[1:] {
		if node.Type() == "Map" {
			// A Map's children are its entries, named by key (`true`
			// for a Bool key), which no field read reaches.
			return nil, "", false
		}
		found := false
		for _, c := range node.Children(0, node.NumChildren()) {
			if c.Name == p {
				node, found = c.Value, true
				break
			}
		}
		if !found {
			return nil, "", false
		}
	}
	// A field's type is not recorded: the caller names it by its value.
	return node.Value(), "", true
}
