package vm

import (
	"fmt"
	"os"
	"strings"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// Boot starts the program: it runs the boot one of this machine's modules
// records and answers a view of the machine whose calls run in the app boot
// published. A program without a boot answers the machine unchanged.
//
// Boot runs on a boot frame with the startup snapshot; its result's fields
// are published on the frame every later call inherits, so an app-field read
// resolves through the same scoped lineage a replacement enters and leaves.
// args are the program arguments `Startup.args` holds.
//
// A recorded boot this program did not retain is refused rather than skipped:
// an entry started without its app would skip boot's effects and read fields
// nothing published.
func (m *Machine) Boot(args ...string) (*Machine, error) {
	if m.boot == nil {
		return m, nil
	}
	root := rt.NewFrame(m.background())
	if m.dbg != nil {
		m.dbg.adopt(root)
	}
	return m.bootWith(m.boot, startupValue(args, m.hostEnv), root)
}

// BootTest starts, on a fresh frame, the app a `group`'s `boot` line
// builds, and answers the view whose calls run in it. group.Boot must be a
// boot one of this program's modules records with ir.Module.AddTestBoot. Each
// call runs the startup function and the boot again and publishes a fresh
// app, because each case gets its own.
func (m *Machine) BootTest(group ir.TestGroup) (*Machine, error) {
	return m.bootTestOn(group, rt.NewFrame(m.background()))
}

// bootTestOn starts the boot a `group`'s `boot` line calls on root, the
// frame rt's test runner hands a case, so the app is published where that
// case's body runs and rt's per-case cleanup sees what boot registered. The
// group's startup function runs first, on the same boot frame, and its value
// is the Startup the boot receives. A group whose boot takes no Startup has
// no startup function.
func (m *Machine) bootTestOn(group ir.TestGroup, root *rt.Frame) (*Machine, error) {
	if m.dbg != nil {
		m.dbg.adopt(root)
	}
	if !m.testBoots[group.Boot] {
		return nil, fmt.Errorf("vm: %s is not a test-group boot this program records", group.Boot.Name())
	}
	if group.Startup == nil {
		return m.bootWith(group.Boot, nil, root)
	}
	f, err := m.resolveFunc(group.Startup, "boot startup")
	if err != nil {
		return nil, err
	}
	startup, err := m.callWithFrame(f, nil, rt.EnterBoot(root))
	if err != nil {
		return nil, err
	}
	return m.bootWith(group.Boot, startup, root)
}

// addBoots records the entry boot mod declares and the boots its test groups
// start.
func (m *Machine) addBoots(mod *ir.Module) {
	if d := mod.BootDeclared(); d.Boot != nil {
		if m.bootDecls == nil {
			m.bootDecls = map[*ir.Symbol]ir.BootDecl{}
		}
		m.bootDecls[d.Boot] = d
	}
	for _, sym := range mod.TestBoots() {
		if m.testBoots == nil {
			m.testBoots = map[*ir.Symbol]bool{}
		}
		m.testBoots[sym] = true
	}
}

// bootWith runs boot sym on root and publishes the app its `Ok` holds. It
// passes the parameters the boot declares (ir.BootDecl): startup, which must
// then be non-nil, and the program's scope (rt.TaskScopeOfProgram), which a
// `group`'s `boot` line never writes. A boot that returns `Err`
// publishes nothing and answers a *BootError; the cleanup it registered
// with `defer` is already rt's boot cleanup, which the caller runs.
func (m *Machine) bootWith(sym *ir.Symbol, startup any, root *rt.Frame) (*Machine, error) {
	f, err := m.resolveFunc(sym, "boot")
	if err != nil {
		return nil, err
	}
	decl := m.bootDecls[sym]
	var args []any
	if decl.Startup {
		if startup == nil {
			return nil, fmt.Errorf("vm: %s takes a Startup and none was given", sym.Name())
		}
		args = append(args, startup)
	}
	if decl.Scope {
		args = append(args, rt.TaskScopeOfProgram())
	}
	if len(args) != len(f.Params()) {
		return nil, fmt.Errorf("vm: %s takes %d parameters and its module records %d", sym.Name(), len(f.Params()), len(args))
	}
	app, err := m.callWithFrame(f, args, rt.EnterBoot(root))
	if err != nil {
		return nil, err
	}
	result, isRec := enumRecord(app)
	if !isRec || !isEnum(result, "results.Result") {
		return nil, fmt.Errorf("vm: boot answered %T, not a Result", app)
	}
	payload, has := payloadOf(result)
	if !has {
		return nil, fmt.Errorf("vm: boot answered %s with no payload", variantName(result))
	}
	if variantName(result) == "Err" {
		text, err := m.failureText(decl.Render, payload)
		if err != nil {
			return nil, err
		}
		failed := &BootError{Text: text, result: result}
		if decl.Exit {
			exit := exitOf(payload)
			if _, isFault := exit.(*Fault); isFault {
				return nil, exit
			}
			failed.exit = exit.(*Exit)
		}
		return nil, failed
	}
	app = payload
	s, isStruct := app.(*rt.Record)
	if !isStruct || s == nil || (s.Desc.Kind != rt.KindStruct && s.Desc.Kind != rt.KindAnon) {
		return nil, fmt.Errorf("vm: boot answered %T, not an application struct", app)
	}
	fields := make(map[string]any, s.NumFields())
	for i := range s.Desc.Fields {
		fields[s.Desc.Fields[i].Name] = s.Field(i)
	}
	rt.PublishScoped(root, fields)
	booted := *m
	booted.hostFrame = root
	return &booted, nil
}

// isBootFunc reports whether f is a boot this program records, the program's
// or a `group`'s. Only called for an activation leaving with deferred
// calls pending, so the resolution is not on any hot path.
func (m *Machine) isBootFunc(f *ir.Func) bool {
	if f == nil {
		return false
	}
	is := func(sym *ir.Symbol) bool {
		b, err := m.resolveFunc(sym, "boot")
		return err == nil && b == f
	}
	if m.boot != nil && is(m.boot) {
		return true
	}
	for sym := range m.testBoots {
		if is(sym) {
			return true
		}
	}
	return false
}

// closeBlocks ends the `concurrent` blocks a boot returns out of: it runs
// the deferred calls registered since the outermost of them opened, as any
// other function's exit does. What was registered before is the app's
// cleanup, and stays.
func (m *Machine) closeBlocks(fr *frame) error {
	for i, d := range fr.deferred {
		if d.block() == nil {
			continue
		}
		app := fr.deferred[:i:i]
		fr.deferred = fr.deferred[i:]
		defer func() { fr.deferred = app }()
		_, err := m.unwindDefers(fr, nil, nil, nil)
		return err
	}
	return nil
}

// deferToBootCleanup hands a boot's pending deferred calls to rt's boot
// cleanup instead of running them as boot answers: a `defer` in boot is the
// app's cleanup and runs when the app ends (the program exits, or a test case
// finishes), most recent first. Each runs on a
// fresh activation under the runtime frame it was registered in, since boot's
// own activation is gone by then.
func (m *Machine) deferToBootCleanup(fr *frame) {
	pending := fr.deferred
	fr.deferred = nil
	for _, d := range pending {
		d := d
		detached := &frame{fn: fr.fn, runtime: d.runtime, depth: m.depth}
		rt.DeferBootAt(d.runtime, d.call.Pos().Line(), func() {
			if _, err := m.invokeDeferred(detached, d); err != nil {
				panic(err)
			}
		})
	}
}

// BootError is a boot that returned `Err`, which Boot and BootTest answer.
// Text is the payload's text, rendered as main's is (failureText), and
// result the `Err` itself, which a test case reports as it reports a `try`
// that ended it early. Main, Call and Start answer it as a *MainError.
type BootError struct {
	Text   string
	result *rt.Record
	// exit is the Exit the payload asks for, when the boot's error type is
	// std/process's Exit; a run exits with it as it does main's.
	exit *Exit
}

func (b *BootError) Error() string { return "error: " + b.Text }

// appField reads one published application field through the activation's
// scoped lineage.
func appField(fr *frame, n *ir.Ref) error {
	name := strings.TrimPrefix(n.Sym().Name(), "$")
	v, ok := rt.LookupScopedField(fr.runtime, name)
	if !ok {
		return fmt.Errorf("vm: %s: %s is not published; the program's boot has not run",
			fr.fn.Name(), n.Sym().Name())
	}
	fr.write(n.Dst(), v)
	return nil
}

// storeAppField enters one replacement for the rest of the activation. The
// producer retains a write only in a named function's own straight body, so
// the activation's end is its scope's end.
func storeAppField(fr *frame, n *ir.Store) error {
	if n.Kind() != ir.StoreAppField {
		return fmt.Errorf("vm: %s: this machine runs no %s", fr.fn.Name(), n)
	}
	v, err := fr.read(n.Src())
	if err != nil {
		return err
	}
	fr.runtime = rt.EnterScopedField(fr.runtime, strings.TrimPrefix(n.Sym().Name(), "$"), v)
	return nil
}

// scopeValue is the running scope a RefScope read: the activation's runtime
// frame, whose lineage holds the app fields in force. It is also what a
// `concurrent` block's opening answers: the frame the block's body runs on
// (openBlockHost).
type scopeValue struct {
	runtime *rt.Frame
	// failed says a failure or a cancellation is leaving the block, which
	// its end (closeBlockHost) then only cancels.
	failed bool
}

// OpaqueText makes the handle an rt.Opaque; no Nomi value holds one.
func (*scopeValue) OpaqueText() string { return "<scope>" }

// storeScope restores a scope RefScope read, ending the extent of the app
// field writes made since, as leaving a block does.
func storeScope(fr *frame, n *ir.Store) error {
	v, err := fr.read(n.Src())
	if err != nil {
		return err
	}
	s, ok := v.(*scopeValue)
	if !ok {
		return fmt.Errorf("vm: %s: %s restores %T, not a scope", fr.fn.Name(), n, v)
	}
	fr.runtime = s.runtime
	return nil
}

// startupValue is the `Startup` boot receives: the process environment with
// the host's overrides appended, and args, snapshotted through rt.NewStartup.
func startupValue(args []string, hostEnv map[string]string) *rt.Record {
	environ := os.Environ()
	for key, val := range hostEnv {
		environ = append(environ, key+"="+val)
	}
	snapshot := rt.NewStartup(environ, args)
	pairs := make([]rt.MapEntry[any, any], 0)
	for _, item := range rt.MapEntries(snapshot.Env) {
		pairs = append(pairs, rt.MapEntry[any, any]{Key: item.Key, Val: item.Val})
	}
	argv := make([]any, len(args))
	for i, arg := range args {
		argv[i] = arg
	}
	return startupDesc.Make(mapOf(nil, pairs), listOf(argv))
}
