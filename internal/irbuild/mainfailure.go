package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/std"
)

// A `fn main` declared to return `Result<T, E>` fails when it returns
// `Err(e)`: the run prints e and exits 1. An entry boot, which always returns
// `Result<App, E>`, fails the same way, and its renderer is the `boot
// failure` function irDeclareBoot records with ir.Module.DeclareBoot. The text is e's Display rendering
// when E implements Display (a String prints as itself), and its Debug
// rendering otherwise.
//
// Which rendering applies is a fact about E, which only the builder knows, so
// the entry gen builds one function, `main failure`, taking an E and
// answering that String, and records it on the module
// (ir.Module.SetMainFailure). The VM calls it with the payload of the `Err`
// main returned. A main whose result is not a Result gets none, and neither
// does an E this builder cannot render; the VM then prints the payload's
// structural text.

// irMainFailureKey is the identity of the entry's `main failure` function.
type irMainFailureKey struct{ main *ast.FuncDef }

// irMainFailureName is the function's display name. The space keeps it from
// colliding with any Nomi name.
const irMainFailureName = "main failure"

// irBuildMainFailure builds and records the entry's `main failure` function
// when the entry's `fn main` returns a Result.
func (g *gen) irBuildMainFailure() {
	if g.stdModule != "" || g.irMod == nil {
		return
	}
	if g.reg != nil && len(g.reg.gens) > 0 && g.reg.gens[0] != g {
		return
	}
	if g.reg != nil && g.reg.perFile != nil && !g.reg.perFile.isEntry {
		return
	}
	var main *ast.FuncDef
	for _, n := range g.nodes {
		if fd, isFunc := n.(*ast.FuncDef); isFunc && fd.Name == "main" && len(fd.Params) == 0 {
			main = fd
			break
		}
	}
	if main == nil || main.ReturnTypeExpr == nil || main.Body == nil {
		return
	}
	result := g.typeOf(main.ReturnTypeExpr)
	anchor, _ := preludeSpecAnchor(preludeSpecNamed("Result"))
	if anchor == nil || result.tag != tagNamed || result.def == nil || result.def.preludeOf == nil ||
		result.def.preludeOf.spec != anchor.spec || len(result.def.preludeArgs) != 2 {
		return
	}
	errK := result.def.preludeArgs[1]
	if isStdExitKind(errK) {
		g.irMod.SetMainExit()
	}
	if sym := g.irBuildFailureRender(main, irMainFailureKey{main: main}, irMainFailureName, errK); sym != nil {
		g.irMod.SetMainFailure(sym)
	}
}

// stdExitDecl is std/process's `Exit` declaration in the process's one
// stdlib analysis, which every program's lowering of std/process reads
// (programStdModuleNodes), so a kind names it exactly when its def's
// declaration is this node.
var stdExitDecl = perStd(func() *ast.StructDef {
	for _, n := range std.Shared().Nodes["process"] {
		if sd, isStruct := n.(*ast.StructDef); isStruct && sd.Name == "Exit" {
			return sd
		}
	}
	return nil
})

// isStdExitKind reports whether k is std/process's Exit, which a main or a
// boot answers in its `Err` to choose the exit status. Identity is the
// declaration: a program's own `Exit` is another type.
func isStdExitKind(k kind) bool {
	if k.tag != tagNamed || k.def == nil {
		return false
	}
	decl, isStruct := k.def.decl.(*ast.StructDef)
	return isStruct && decl != nil && decl == stdExitDecl()
}

// irBootFailureKey is the identity of an entry boot's `boot failure`
// function.
type irBootFailureKey struct{ boot *ast.FuncDef }

// irBootFailureName is the `boot failure` function's display name.
const irBootFailureName = "boot failure"

// irDeclareBoot records entry boot fd on this unit's module once fd itself is
// retained (ir.Module.DeclareBoot): the parameters it declares, as the
// checker read them (analysis.EntryBootParams), and its `boot failure`
// function, built here, through which the VM renders the payload of an `Err`
// the boot returns, of kind errK, as it renders main's.
func (g *gen) irDeclareBoot(fd *ast.FuncDef, errK kind) {
	if g.irMod == nil {
		return
	}
	boot := g.irCalleeSym(fd, fd.Name)
	if g.irMod.FuncFor(boot) == nil {
		return
	}
	params, _, ok := analysis.EntryBootParams(g.fa, fd)
	if !ok {
		panic("irbuild: irDeclareBoot: the checker refuses a boot of any other parameters")
	}
	g.irMod.DeclareBoot(ir.BootDecl{
		Boot:    boot,
		Startup: params.Startup >= 0,
		Scope:   params.Scope >= 0,
		Render:  g.irBuildFailureRender(fd, irBootFailureKey{boot: fd}, irBootFailureName, errK),
		Exit:    isStdExitKind(errK),
	})
}

// irBuildFailureRender builds the function name, keyed by key, that renders
// an error of kind errK for decl's failure (Display, else Debug), adds it to
// this unit's module and answers its symbol, or nil when errK has no
// rendering this builder can lower.
func (g *gen) irBuildFailureRender(decl *ast.FuncDef, key any, name string, errK kind) *ir.Symbol {
	g.irDeclineOpen(name)
	// The error type decl declares, projected.
	irHeldOperand(errK, "a failure's error type")
	sym := g.irCalleeSym(key, name)
	at := ast.Node(decl.ReturnTypeExpr)
	// The error's checker type: the second type argument of the Result
	// decl declares.
	resultType, _ := g.recordedTypeExpr(decl.ReturnTypeExpr)
	errType := partCheckerType(resultType, g.typeOf(decl.ReturnTypeExpr), 1)
	fn, ok := g.irErrorRenderFunc(decl, name, sym, errK, errType, nil, at, false)
	if !ok {
		fn, ok = g.irErrorRenderFunc(decl, name, sym, errK, errType, nil, at, true)
	}
	if !ok {
		g.dc.note("an error type with no rendering: " + errK.nomi())
		return nil
	}
	g.irModule().AddFunc(fn)
	if err := g.irLintAdded(); err != nil {
		panic("irbuild: " + name + ": " + err.Error())
	}
	return sym
}

// irErrorRenderFunc builds the function name, sym, over one parameter of
// kind errK, rendering it through Display, or through Debug when debug is
// set: `main failure`, a typed literal's failure (irliteralcell.go) and a
// failed `must`'s (unwrap.go). errType is the error's checker type, nil where
// the caller has none. shown is the checker's record of how the
// error renders by Display (analysis.TypedLiteral.Failure,
// analysis.FileAnalysis.UnwrapFailures), nil for main's error, which no
// record describes and which renders as the checker renders errType
// (displayOf). ok is
// false when that rendering does not lower: no Display impl for errK, or a
// kind this builder cannot render.
func (g *gen) irErrorRenderFunc(node ast.Node, name string, sym *ir.Symbol, errK kind, errType analysis.Type, shown *analysis.DisplayRender, at ast.Node, debug bool) (*ir.Func, bool) {
	line, col := nodePos(node)
	param := ast.Param{Name: "error", Line: line, Col: col}
	sh := g.irFuncShellAt(node, []ast.Param{param}, irFuncSig{result: kindString, name: name, origin: irFromModule},
		[]kind{errK}, sym)
	if sh == nil {
		return nil, false
	}
	bl := &irScalarBuilder{g: g, sh: sh, f: sh.fn, b: sh.entry, returnKind: kindString}
	src := sh.paramTemps[0]
	pos := g.irNodePos(at)
	var text ir.Temp
	switch {
	case debug && irScalarLeafKind(errK):
		r := ir.NewRenderDebug(pos, bl.f.NewTemp(), src)
		bl.b.Append(r)
		bl.side(r.Dst(), irScalarSide{k: kindString})
		text = r.Dst()
	case debug:
		var rendered bool
		if text, rendered = bl.debugOver(at, src, errK, errType); !rendered {
			return nil, false
		}
	case errK == kindString:
		// Display is the identity on a String.
		text = src
	case irScalarLeafKind(errK) || isDecimalKind(errK):
		r := ir.NewRenderDisplay(pos, bl.f.NewTemp(), src)
		bl.b.Append(r)
		bl.side(r.Dst(), irScalarSide{k: kindString})
		text = r.Dst()
	default:
		rec := g.displayOf(errType, errK)
		if shown != nil {
			rec = g.displayAt(shown, errK)
		}
		var rendered bool
		if text, rendered = bl.renderDisplay(at, src, errK, rec, nil); !rendered {
			return nil, false
		}
	}
	cp := ir.NewCopy(pos, sh.result, text)
	bl.b.Append(cp)
	bl.side(sh.result, irScalarSide{k: kindString})
	bl.b.SetTerm(ir.NewReturn(pos, sh.result))
	g.irRequireLint(sh.fn, "an error renderer")
	return sh.fn, true
}
