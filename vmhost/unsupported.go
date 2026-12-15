package vmhost

import (
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/frontend"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/vm"
)

// Unsupported reports, as front-end diagnostics, every body the program
// reaches that the compiler accepted and cannot lower for the VM: exactly
// what `nomi run` would stop with and `nomi test` would report BLOCKED,
// found without running anything. The roots are `main` and its boot, every
// exported function with the boot, and every test case with its group's
// boot. Each diagnostic sits at the expression the lowering
// stopped at, or at the declaration when the body was refused as a whole,
// and is worded for the program's author: it names the construct, never the
// compiler's internal reason. Nil when everything the program reaches runs.
func (p *Program) Unsupported() error {
	var m *vm.Machine
	if p.entry != nil {
		m = p.machine(nilWriter{})
	}
	var found []string
	seen := map[string]bool{}
	reached := map[string]vm.Unretained{}
	add := func(name string) {
		if !seen[name] {
			seen[name] = true
			found = append(found, name)
		}
	}
	reach := func(roots []*ir.Func, boots []*ir.Symbol) {
		for _, u := range m.Unretained(roots, boots) {
			// A host function the run binds from its host tables, which a
			// check does not have, is not a lowering's to report.
			if u.Kind == vm.NotRetained || u.Kind == vm.OnceNotRetained {
				name := blockerName(u)
				if _, known := reached[name]; !known {
					reached[name] = u
				}
				add(name)
			}
		}
	}
	if p.HasMain() {
		if mainFn := p.entryFunc("main"); mainFn == nil || m == nil {
			add("main")
		} else {
			var boots []*ir.Symbol
			if boot := p.entry.Boot(); boot != nil {
				boots = append(boots, boot)
			}
			reach(vm.MainRoots(p.entry, mainFn), boots)
		}
	}
	for _, e := range p.res.Exports {
		if e.Func == nil || m == nil {
			add(e.Name)
			continue
		}
		var boots []*ir.Symbol
		if boot := p.entry.Boot(); boot != nil {
			boots = append(boots, boot)
		}
		reach([]*ir.Func{e.Func}, boots)
	}
	if p.prog.HasTests {
		plan, _ := frontend.SelectTests(p.prog.Entry().Nodes, TestOptions{})
		retained := map[string]ir.TestCase{}
		if p.entry != nil {
			for _, c := range p.entry.Tests() {
				retained[c.Name()] = c
			}
		}
		for _, tc := range plan {
			c, ok := retained[tc.FullName()]
			if !ok || m == nil {
				add("test body: " + tc.FullName())
				continue
			}
			var boots []*ir.Symbol
			if b := c.Group().Boot; b != nil {
				boots = append(boots, b, c.Group().Startup)
			}
			reach([]*ir.Func{c.Fn()}, boots)
		}
	}
	if len(found) == 0 {
		return nil
	}
	return p.declineDiagnosticsVia(found, reached)
}

// declineDiagnostics are the diagnostics for the declarations names, which
// the lowering declined, in source order.
func (p *Program) declineDiagnostics(names []string) frontend.Diagnostics {
	return p.declineDiagnosticsVia(names, nil)
}

// declineDiagnosticsVia is declineDiagnostics with, for each name, what the
// reach walk found for it: the functions from a root that reach it
// (vm.Unretained.Chain) and the impl block a function is declared in
// (vm.Unretained.Impl).
func (p *Program) declineDiagnosticsVia(names []string, reached map[string]vm.Unretained) frontend.Diagnostics {
	var ds frontend.Diagnostics
	type site struct {
		path      string
		line, col int
		message   string
	}
	seen := map[site]bool{}
	for _, name := range names {
		d := p.unsupportedDiagnostic(name, reached[name])
		// Two blockers that lead to one std body (stdBlocker) are one
		// diagnostic.
		if k := (site{d.Path, d.Line, d.Col, d.Message}); !seen[k] {
			seen[k] = true
			ds = append(ds, d)
		}
	}
	sort.SliceStable(ds, func(i, j int) bool {
		if ds[i].Path != ds[j].Path {
			return ds[i].Path < ds[j].Path
		}
		if ds[i].Line != ds[j].Line {
			return ds[i].Line < ds[j].Line
		}
		return ds[i].Col < ds[j].Col
	})
	return ds
}

// nilWriter discards a machine's output; Unsupported runs nothing.
type nilWriter struct{}

func (nilWriter) Write(b []byte) (int, error) { return len(b), nil }

// blockerName is the attempt name of an unretained declaration: a `once`
// cell's attempt is "once <name>", as the lowering names it.
func blockerName(u vm.Unretained) string {
	if u.Kind == vm.OnceNotRetained && !strings.HasPrefix(u.Name, "once ") {
		return "once " + u.Name
	}
	return u.Name
}

// unsupportedDiagnostic is one blocker, located and worded for the author.
//
// A body that declined only because it reads a `once` whose initializer did
// not lower (irbuild.Decline.Once) is reported at the `once`: at the
// expression its initializer stopped at, or at its declaration, and named as
// the construct, so the author looks where the gap is. One that declined at a
// call to a function whose signature the lowering refused
// (irbuild.Decline.Signature) is reported at that signature
// (signatureDiagnostic). u is what the reach walk found for name: how the
// program reaches it (vm.Unretained.Chain), named in a hint when it passes
// through more than the root, and the impl block a function is declared in,
// which finds its decline and its declaration.
func (p *Program) unsupportedDiagnostic(name string, u vm.Unretained) frontend.Diagnostic {
	what := blockerSubject(name)
	d := p.declineOf(name, u.Impl)
	debugReason := "[" + name + "] " + p.decline(name, u.Impl)
	once := ""
	if d != nil && d.Once != "" {
		once = d.Once
		// The `once`'s own attempt, when the builder made one: a `once`
		// with no type the builder can represent is never attempted, and
		// the read's reason says why.
		od := p.declineOf(once, ir.ImplFunc{})
		if od != nil {
			debugReason += "; [" + once + "] " + od.Reason
		} else {
			od = &irbuild.Decline{Fn: once, Reason: d.Reason}
		}
		d = od
	}
	if inner, fn := p.stdBlocker(d); inner != nil {
		// A stdlib module's case stopped at a call to a std function that
		// did not lower: the construct is that function's own.
		d, what = inner, "`fn "+fn+"`"
		debugReason += "; [" + inner.Fn + "] " + inner.Reason
	}
	if d != nil && d.Signature != nil && d.Signature.Line > 0 {
		return p.signatureDiagnostic(what, d.Signature, u.Chain, debugReason)
	}
	path, line, col := "", 0, 0
	// derived is a body Nomi wrote for a `derive` or the universal Debug,
	// placed at the declaration that asked for it rather than at a node.
	derived := false
	if d != nil && d.Line > 0 {
		path, line, col = d.Path, d.Line, d.Col
		if path == "" {
			// An in-memory program's analysis has no file path: the
			// decline is in whichever of its files has a node there.
			path = p.moduleWithNodeAt(line, col)
		}
	}
	if line == 0 || analysis.IsSynthesizedLine(line) {
		if once != "" {
			path, line, col = p.declarationOf(once, ir.ImplFunc{})
		} else {
			if d != nil {
				path = d.Path
			}
			path, line, col, derived = p.declarationIn(name, u, path)
		}
	}
	if analysis.IsSynthesizedLine(line) {
		// A synthesized body none of whose declarations is source.
		line, col = 0, 0
	}
	construct := "its body"
	if line > 0 && d != nil && d.Pattern && d.Line == line && d.Col == col {
		// A pattern the lowering could not test: the node found at its
		// position may be the statement that holds it, or a literal inside.
		construct = "this pattern"
	} else if line > 0 && !derived {
		mod := p.modulePath(path)
		if mod == nil {
			// A decline in a stdlib file: a program-std module's body, or
			// one a stdlib module's case led to (stdBlocker).
			mod = stdModuleAt(path)
		}
		if n := nodeAt(mod, line, col); n != nil {
			construct = describeConstruct(n)
			if fd, ok := n.(*ast.FuncDef); ok && !nestedFunc(mod, fd) {
				// A declaration the decline was placed at as a whole.
				construct = "the body of `fn " + fd.Name + "`"
			}
			if call, ok := n.(*ast.Call); ok {
				// A call's own position is its parenthesis; the author reads
				// the call at its callee.
				if l, c := leftmost(call.Func); l > 0 {
					line, col = l, c
				}
			}
		}
	}
	if once != "" {
		construct = "this " + blockerSubject(once)
	}
	diag := frontend.NewDiagnostic(path, p.sources[path], line, col,
		fmt.Sprintf("%s is not supported yet, so %s cannot run", construct, what))
	if d != nil {
		if hint := unsupportedHint(d.Reason); hint != "" {
			diag.Hints = append(diag.Hints, hint)
		}
	}
	if hint := reachedHint(u.Chain, name); hint != "" {
		diag.Hints = append(diag.Hints, hint)
	}
	diag.Hints = append(diag.Hints, gapHint)
	if DebugLowering() {
		diag.Hints = append(diag.Hints, "the lowering's reason: "+debugReason)
	}
	return diag
}

// signatureDiagnostic is the diagnostic for what, a body that declined at a
// call to a function whose signature the lowering refused (sd): at the
// parameter or result type it refused, since the call says only which
// call it was, with hints naming the call and the type the refusal
// cascades from.
func (p *Program) signatureDiagnostic(what string, sd *irbuild.SignatureDecline, chain []string, debugReason string) frontend.Diagnostic {
	path := sd.Path
	if path == "" {
		path = p.moduleWithNodeAt(sd.Line, sd.Col)
	}
	construct := "the signature of `fn " + sd.Fn + "`"
	calls := what + " calls `fn " + sd.Fn + "`"
	switch {
	case sd.Type != "" && sd.Param != "":
		construct = "the type `" + sd.Type + "`"
		calls += ", whose parameter `" + sd.Param + "` has this type"
	case sd.Type != "":
		construct = "the type `" + sd.Type + "`"
		calls += ", which returns this type"
	}
	diag := frontend.NewDiagnostic(path, p.sources[path], sd.Line, sd.Col,
		fmt.Sprintf("%s is not supported yet, so %s cannot run", construct, what))
	diag.Hints = append(diag.Hints, calls)
	if sd.Root != "" {
		at := sd.RootPath
		if sd.RootLine > 0 {
			at += ":" + strconv.Itoa(sd.RootLine) + ":" + strconv.Itoa(sd.RootCol)
		}
		diag.Hints = append(diag.Hints, "`"+sd.Type+"` is not supported because of the type `"+sd.Root+"` it holds, declared at "+at)
	}
	if hint := reachedHint(chain, ""); hint != "" {
		diag.Hints = append(diag.Hints, hint)
	}
	diag.Hints = append(diag.Hints, gapHint)
	if DebugLowering() {
		diag.Hints = append(diag.Hints, "the lowering's reason: "+debugReason+"; ["+sd.Fn+"] "+sd.Reason)
	}
	return diag
}

// reachedHint names how the program reaches a blocked declaration, name,
// through chain (vm.Unretained.Chain): `main` → `run_prompt` → `run` →
// `evaluate`. Empty when a root reaches it directly, since the message names
// the root's own call then, or when nothing records how it is reached.
func reachedHint(chain []string, name string) string {
	if len(chain) < 2 {
		return ""
	}
	steps := make([]string, 0, len(chain)+1)
	for _, fn := range chain {
		steps = append(steps, chainStep(fn))
	}
	if name != "" {
		steps = append(steps, chainStep(name))
	}
	return "the program reaches it through " + strings.Join(steps, " → ")
}

// chainStep spells one function of a reaching chain: `run`, or a test as
// `test "name"`.
func chainStep(fn string) string {
	if test, ok := strings.CutPrefix(fn, "test body: "); ok {
		return "test " + strconv.Quote(test)
	}
	return "`" + fn + "`"
}

// gapHint closes every unsupported diagnostic, so a newcomer does not read
// the compiler's gap as a mistake in their own code.
const gapHint = "this is a gap in Nomi, not a mistake in your code; please report it at https://github.com/nomi-language/nomi/issues"

// DebugLowering reports whether NOMI_DEBUG_LOWERING is set to a non-empty
// value other than 0. Each diagnostic for a body the compiler cannot lower
// then carries the lowering's own reason, in the compiler's terms, as a hint:
// `nomi check`, `nomi run`, `nomi test` and the language server all show it.
func DebugLowering() bool {
	v := os.Getenv("NOMI_DEBUG_LOWERING")
	return v != "" && v != "0"
}

// blocked is the *Blocked for the declarations found that a machine cannot
// run. Each body the lowering declined is a diagnostic at its source, the
// one `nomi check` reports; a crossing into Go nothing binds and a dispatched
// call with no implementation keep their reason.
func (p *Program) blocked(found []vm.Unretained) *Blocked {
	b := &Blocked{Reasons: p.reasons(found), rest: []string{}}
	var names []string
	reached := map[string]vm.Unretained{}
	for _, u := range found {
		if u.Kind == vm.NotRetained || u.Kind == vm.OnceNotRetained {
			name := blockerName(u)
			if _, known := reached[name]; !known {
				reached[name] = u
			}
			names = append(names, name)
			continue
		}
		b.rest = append(b.rest, p.reasons([]vm.Unretained{u})...)
	}
	b.diags = p.declineDiagnosticsVia(names, reached)
	return b
}

// blockedName is the *Blocked for one declaration, name, that the lowering
// did not retain.
func (p *Program) blockedName(name string) *Blocked {
	return &Blocked{Reasons: []string{p.notRetained(name, ir.ImplFunc{})}, diags: p.declineDiagnostics([]string{name}), rest: []string{}}
}

// blockedMessages are b's blockers for a test report, one entry each: a
// diagnostic's short form (`path:line:col: message`, then a line per hint),
// or a reason that has no source position.
func blockedMessages(b *Blocked) []string {
	var out []string
	for _, d := range b.diags {
		out = append(out, d.String())
	}
	return append(out, b.others()...)
}

// unsupportedHint is advice for the declines whose cause the author can act
// on, keyed by the lowering's reason, which is never shown itself.
func unsupportedHint(reason string) string {
	if name, ok := strings.CutPrefix(reason, "an iter-sensitive function passed where its break or continue cannot be caught: "); ok {
		return "`" + name + "` uses break or continue; so far such a function runs as a callback only when the iteration function is named with its owner, as in `Iter.find(xs, " + name + ")`"
	}
	return ""
}

// blockerSubject names a blocker for the author: `fn name`, a test, or a
// `once` initializer.
func blockerSubject(name string) string {
	switch {
	case strings.HasPrefix(name, "test body: "):
		return "test " + strconv.Quote(strings.TrimPrefix(name, "test body: "))
	case strings.HasPrefix(name, "once "):
		return "`once " + strings.TrimPrefix(name, "once ") + "`"
	}
	return "`fn " + name + "`"
}

// declineOf is the decline the lowering recorded for name, a function of
// impl block impl when impl names one: by name, then by its attempt name
// (attemptName), preferring one in a file of this program over a stdlib
// file.
func (p *Program) declineOf(name string, impl ir.ImplFunc) *irbuild.Decline {
	keys := []string{name}
	if short := attemptName(name, impl); short != "" {
		keys = append(keys, short)
	}
	for _, key := range keys {
		var any *irbuild.Decline
		for _, d := range p.declineDetails {
			if d.Fn != key {
				continue
			}
			if p.modulePath(d.Path) != nil {
				return d
			}
			if any == nil {
				any = d
			}
		}
		if any != nil {
			return any
		}
	}
	return nil
}

// modulePath is the program module whose file is path, or nil for a stdlib
// file or an unknown one.
func (p *Program) modulePath(path string) *irbuild.Module {
	if path == "" {
		return nil
	}
	for i := range p.prog.Modules {
		if p.prog.Modules[i].Path == path {
			return &p.prog.Modules[i]
		}
	}
	return nil
}

// declarationIn locates the declaration name blames, u as the reach walk
// found it: the declaration its linkage name names (u.Link), when that is
// source. Otherwise as declarationOf does, except that a function of impl
// block u.Impl (`Equatable.equal? for Rec`) is found in the impl block for
// its receiver, in the file prefer names first. derived reports a block Nomi
// synthesized: its function is placed at the `derive` declaration that asked
// for it, or at the type for the universal Debug, since its own lines are no
// source.
func (p *Program) declarationIn(name string, u vm.Unretained, prefer string) (path string, line, col int, derived bool) {
	if file, decl, ok := p.prog.DeclarationOf(u.Link); ok {
		if line, col := ast.Position(decl); line > 0 && !analysis.IsSynthesizedLine(line) {
			return file, line, col, false
		}
	}
	impl := u.Impl
	if impl.Func != "" {
		owner, method := impl.TypeName(), impl.Func
		mods := make([]*irbuild.Module, 0, len(p.prog.Modules))
		if m := p.modulePath(prefer); m != nil {
			mods = append(mods, m)
		}
		for i := range p.prog.Modules {
			if m := &p.prog.Modules[i]; m.Path != prefer {
				mods = append(mods, m)
			}
		}
		for _, m := range mods {
			if line, col, derived, found := implFunctionPos(m, owner, method); found {
				return m.Path, line, col, derived
			}
		}
	}
	path, line, col = p.declarationOf(name, impl)
	return path, line, col, false
}

// attemptName is the name the lowering's census gave its attempt at the
// declaration the IR names name (irbuild.Decline.Fn), where that is not
// name: a function of impl block impl by its own name, any other qualified
// name by its last segment. "" when there is no other.
func attemptName(name string, impl ir.ImplFunc) string {
	if impl.Func != "" {
		return impl.Func
	}
	if strings.HasPrefix(name, "test body: ") {
		return ""
	}
	if i := strings.LastIndex(name, "."); i >= 0 {
		return name[i+1:]
	}
	return ""
}

// implFunctionPos is where mod declares owner's impl function method: the
// function itself when it was written, and for a synthesized block the
// `derive` line that asked for it, or the type's declaration when nothing
// did (the universal Debug).
func implFunctionPos(mod *irbuild.Module, owner, method string) (line, col int, derived, found bool) {
	for _, n := range mod.Nodes {
		ib, ok := n.(*ast.ImplBlock)
		if !ok || analysis.TypeExprBaseName(ib.Receiver) != owner {
			continue
		}
		for _, item := range ib.Items {
			fd, ok := item.(*ast.FuncDef)
			if !ok || fd.Name != method {
				continue
			}
			if !analysis.IsSynthesizedLine(fd.Line) {
				return fd.Line, fd.Col, false, true
			}
			if l, c := deriveLineOf(mod, owner, analysis.TypeExprBaseName(ib.Interface)); l > 0 {
				return l, c, true, true
			}
			if ib.SynthOriginLine > 0 {
				return ib.SynthOriginLine, ib.SynthOriginCol, true, true
			}
		}
	}
	return 0, 0, false, false
}

// deriveLineOf is the position of mod's `derive iface for owner`, read from
// the `derive` decorator the derive lowering leaves on owner's declaration
// at that line, or 0 when there is none.
func deriveLineOf(mod *irbuild.Module, owner, iface string) (int, int) {
	for _, n := range mod.Nodes {
		var name string
		var decorators []ast.Decorator
		switch d := n.(type) {
		case *ast.StructDef:
			name, decorators = d.Name, d.Decorators
		case *ast.EnumDef:
			name, decorators = d.Name, d.Decorators
		case *ast.TypeDef:
			name, decorators = d.Name, d.Decorators
		case *ast.ExternType:
			name, decorators = d.Name, d.Decorators
		}
		if name != owner {
			continue
		}
		for _, dec := range decorators {
			if dec.Name != "derive" || len(dec.Args) == 0 || dec.Line <= 0 || analysis.IsSynthesizedLine(dec.Line) {
				continue
			}
			if te, ok := dec.Args[0].(ast.TypeExpr); ok && analysis.TypeExprBaseName(te) == iface {
				return dec.Line, dec.Col
			}
		}
	}
	return 0, 0
}

// declarationOf locates the declaration name blames: a test case, a `once`
// binding, or a function (one of impl block impl, or of a qualified name,
// by its attempt name), searched in the entry first. It answers the entry's
// path at line 0 when none matches.
func (p *Program) declarationOf(name string, impl ir.ImplFunc) (string, int, int) {
	entry := p.prog.Entry()
	if test, ok := strings.CutPrefix(name, "test body: "); ok {
		plan, _ := frontend.SelectTests(entry.Nodes, TestOptions{})
		for _, tc := range plan {
			if tc.FullName() == test {
				return entry.Path, tc.Line, 0
			}
		}
		return entry.Path, 0, 0
	}
	once, isOnce := strings.CutPrefix(name, "once ")
	short := attemptName(name, impl)
	if short == "" {
		short = name
	}
	for i := range p.prog.Modules {
		mod := &p.prog.Modules[i]
		var line, col int
		for _, top := range mod.Nodes {
			analysis.WalkNodes(top, func(n ast.Node) {
				if line != 0 {
					return
				}
				switch d := n.(type) {
				case *ast.FuncDef:
					if !isOnce && (d.Name == name || d.Name == short) {
						line, col = d.Line, d.Col
					}
				case *ast.OnceBinding:
					if isOnce && d.Name == once {
						line, col = d.Line, d.Col
					}
				}
			})
			if line != 0 {
				return mod.Path, line, col
			}
		}
	}
	return entry.Path, 0, 0
}

// moduleWithNodeAt is the path of the program's first file, entry first, with
// a node that starts at line and col; "" when none has one.
func (p *Program) moduleWithNodeAt(line, col int) string {
	entry := p.prog.Entry()
	if nodeAt(entry, line, col) != nil {
		return entry.Path
	}
	for i := range p.prog.Modules {
		if nodeAt(&p.prog.Modules[i], line, col) != nil {
			return p.prog.Modules[i].Path
		}
	}
	return ""
}

// nodeAt is the outermost node of mod that starts at line and col, or nil.
func nodeAt(mod *irbuild.Module, line, col int) ast.Node {
	if mod == nil {
		return nil
	}
	return nodeAtIn(mod.Nodes, line, col)
}

// nodeStart is a node's own line and column, for the kinds a lowering stops
// at; 0 for any other.
func nodeStart(n ast.Node) (int, int) {
	switch t := n.(type) {
	case *ast.Call:
		return t.Line, t.Col
	case *ast.Ident:
		return t.Line, t.Col
	case *ast.TypeIdent:
		return t.Line, t.Col
	case *ast.FieldAccess:
		return t.Line, t.Col
	case *ast.Lambda:
		return t.Line, t.Col
	case *ast.StringInterp:
		return t.Line, t.Col
	case *ast.Binary:
		return t.Line, t.Col
	case *ast.Unary:
		return t.Line, t.Col
	case *ast.Is:
		return t.Line, t.Col
	case *ast.If:
		return t.Line, t.Col
	case *ast.Case:
		return t.Line, t.Col
	case *ast.StructLit:
		return t.Line, t.Col
	case *ast.ListLit:
		return t.Line, t.Col
	case *ast.MapLit:
		return t.Line, t.Col
	case *ast.TupleLit:
		return t.Line, t.Col
	case *ast.Break:
		return t.Line, t.Col
	case *ast.Continue:
		return t.Line, t.Col
	case *ast.Return:
		return t.Line, t.Col
	case *ast.TryOp:
		return t.Line, t.Col
	case *ast.Unwrap:
		return t.Line, t.Col
	case *ast.Dbg:
		return t.Line, t.Col
	case *ast.Block:
		return t.Line, t.Col
	case *ast.FuncDef:
		return t.Line, t.Col
	}
	return 0, 0
}

// nestedFunc reports whether fd is declared inside a body rather than at the
// top of mod or in one of its impl blocks.
func nestedFunc(mod *irbuild.Module, fd *ast.FuncDef) bool {
	if mod == nil {
		return true
	}
	for _, top := range mod.Nodes {
		if top == fd {
			return false
		}
		if ib, ok := top.(*ast.ImplBlock); ok {
			for _, item := range ib.Items {
				if item == fd {
					return false
				}
			}
		}
	}
	return true
}

// describeConstruct names the construct n is in the author's words. A
// FuncDef is a nested `fn`; the caller names a top-level one.
func describeConstruct(n ast.Node) string {
	switch t := n.(type) {
	case *ast.Call:
		if callee := calleeText(t.Func); callee != "" {
			return "this call to `" + callee + "`"
		}
		return "this call"
	case *ast.Ident:
		return "using `" + t.Name + "` here"
	case *ast.TypeIdent:
		return "using `" + t.Name + "` here"
	case *ast.FieldAccess:
		if text := calleeText(t); text != "" {
			return "`" + text + "` here"
		}
		return "this field access"
	case *ast.Lambda:
		return "this function literal"
	case *ast.StringInterp:
		return "this string interpolation"
	case *ast.Binary:
		return "the `" + t.Op + "` operator here"
	case *ast.Unary:
		return "the `" + t.Op + "` operator here"
	case *ast.Is:
		return "this `is` test"
	case *ast.If:
		return "this `if`"
	case *ast.Case:
		return "this `case`"
	case *ast.StructLit:
		return "this struct literal"
	case *ast.ListLit:
		return "this list literal"
	case *ast.MapLit:
		return "this map literal"
	case *ast.TupleLit:
		return "this tuple"
	case *ast.Break:
		return "`break` here"
	case *ast.Continue:
		return "`continue` here"
	case *ast.Return:
		return "`return` here"
	case *ast.TryOp:
		return "this `try`"
	case *ast.Unwrap:
		return "this `must`"
	case *ast.Block:
		return "this block"
	case *ast.FuncDef:
		return "the nested `fn " + t.Name + "`"
	}
	return "this expression"
}

// calleeText spells a callee as written: `f`, `Type.f`, `mod.Type.f`.
func calleeText(n ast.Node) string {
	switch t := n.(type) {
	case *ast.Ident:
		return t.Name
	case *ast.TypeIdent:
		return t.Name
	case *ast.FieldAccess:
		if t.Field == nil {
			return ""
		}
		if obj := calleeText(t.Object); obj != "" {
			return obj + "." + t.Field.Name
		}
		if te, ok := t.Object.(ast.TypeExpr); ok {
			return te.TypeString() + "." + t.Field.Name
		}
	}
	return ""
}

// leftmost is the position where the callee expression n starts.
func leftmost(n ast.Node) (int, int) {
	if fa, ok := n.(*ast.FieldAccess); ok {
		if l, c := leftmost(fa.Object); l > 0 {
			return l, c
		}
	}
	return nodeStart(n)
}
