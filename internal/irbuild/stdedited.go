package irbuild

// A STDLIB MODULE TESTED FROM EDITED SOURCE.
//
// `nomi test <std>/<module>.nomi` tests the file as it is on disk. When that
// differs from the module embedded in the binary, the cached lowering's bodies
// for the module are the embedded ones, so a case must not call them: an
// edited body has to be what the module's own cases run. GenerateEditedStdlibTestIR
// lowers the module a second time, from the edited nodes, against the same
// resolution scope buildStdlibIndex gave it (the modules lowered before it),
// and builds the cases against that lowering.
//
// Only this module is re-lowered. Every other stdlib module stays the cached,
// embedded lowering, and a call one of its cached bodies makes into this one
// still reaches the embedded body: its graph names the cached symbol. A
// generic function of another module is instantiated for the cases, from the
// index the cases are lowered against (editedStdIndex), which holds this
// module's edited view, so its call reaches the edited body
// (`Iter.filter_map` calls an edited `Option.to_list`). Cases that import a
// listed module are lowered inside a program that reads the same index
// (Program.std), so there the instances, and the listed modules' own bodies,
// reach the edited body too. The re-lowered module is linked after the
// cached ones (stdlibIndex.relowered), so an interface dispatch on one of
// this module's types (`Display.to_string(time)`) selects the edited impl.
//
// A listed module checked from edited source is lowered with its program
// instead (generateProgramStdTestIR), since its types are the program's. A
// shared module's types and interfaces are the process's (stdtypes.go) and
// the other shared modules link to its symbols, so it is lowered again
// here, in the scope the shared lowering gave it. Both read the records
// that name the shared copy's declarations the same way: the edited
// module's twins (implFuncTwins, stdModuleView.twins), through ownDecl, in
// every gen built from the module's view, the cases' and the instances'
// among them. The edited module's dispatch symbols are the ones the shared
// objects dispatch on (linkImport), as a program's are.

import (
	"fmt"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// GenerateEditedStdlibTestIR is GenerateStdlibTestIR for a stdlib module whose
// source differs from the embedded one: nodes and fa are the edited source,
// checked, and the module's own bodies are lowered from them rather than taken
// from the cached lowering. hooks observe the declines of the module's
// bodies and of its cases.
func GenerateEditedStdlibTestIR(module string, nodes []ast.Node, fa *analysis.FileAnalysis, hooks DeclineHooks) (*Program, *Result, error) {
	ensureStdModule(module)
	if isProgramStd(module) {
		return generateProgramStdTestIR(module, nodes, fa, hooks)
	}
	if stdlibLowering().views[module] == nil {
		return nil, nil, fmt.Errorf("irbuild: std/%s is not a lowered stdlib module", module)
	}
	dc := newDeclineCensus(hooks)
	index := func() *stdlibIndex { return editedStdIndex(module, nodes, fa, dc) }
	return generateStdlibTestIR(index, module, nodes, nodes, fa, false, dc)
}

// editedStdIndex is the stdlib's index with module, a shared one, lowered
// again from nodes, its edited source, as fa checked it: every other
// module's cached entries, and this module's re-lowered ones. dc notes the
// declines of the module's bodies.
func editedStdIndex(module string, nodes []ast.Node, fa *analysis.FileAnalysis, dc *declineCensus) *stdlibIndex {
	std := stdlibLowering()
	v := std.views[module]
	earlierMods := std.earlierMods[module]
	earlier := std.filtered(func(m string) bool { return earlierMods[m] })
	nv := stdModuleContext(module, v.path, v.pkg, nodes, fa, earlier)
	nv.twins = implFuncTwins(v.nodes, nodes)
	funcs, onces, irMod := lowerStdlibModuleIn(nv, earlier, dc)
	if irMod != nil {
		irLintFinished(irMod)
	}

	edited := std.filtered(func(m string) bool { return m != module })
	for _, f := range funcs {
		edited.add(f)
	}
	for _, o := range onces {
		edited.addOnce(o)
	}
	edited.views[module] = nv
	if len(nv.unlowered) > 0 {
		edited.unlowered[v.pkg] = nv.unlowered
	}
	if irMod != nil && (len(irMod.Funcs()) > 0 || len(irMod.Cells()) > 0) {
		edited.relowered = irMod
	}
	return edited
}

// filtered is a copy of the index holding only the entries of the modules keep
// accepts. The copy's maps of entries are its own, so adding to it leaves x
// unchanged; the entries themselves are shared. It holds the IR of every
// module x does, since a cached body it keeps may call any of them.
func (x *stdlibIndex) filtered(keep func(module string) bool) *stdlibIndex {
	out := &stdlibIndex{
		byID:        map[analysis.StdFunc]*stdFunc{},
		byType:      map[string][]*stdFunc{},
		byIface:     map[analysis.StdFunc]map[kind][]*stdFunc{},
		unlowered:   map[string]map[string]string{},
		irModules:   x.irModules,
		modulePkg:   map[string]string{},
		byKey:       map[string]*stdFunc{},
		byOnce:      map[string]*stdOnce{},
		views:       map[string]*stdModuleView{},
		earlierMods: x.earlierMods,
		// What chooses the modules a program of the copy links
		// (linkedShared).
		lib: x.lib, objects: x.objects, objectsGen: x.objectsGen,
	}
	keepFuncs := func(fs []*stdFunc) []*stdFunc {
		var kept []*stdFunc
		for _, f := range fs {
			if keep(f.module) {
				kept = append(kept, f)
			}
		}
		return kept
	}
	for id, f := range x.byID {
		if keep(f.module) {
			out.byID[id] = f
		}
	}
	for key, fs := range x.byType {
		if kept := keepFuncs(fs); len(kept) > 0 {
			out.byType[key] = kept
		}
	}
	for key, byRecv := range x.byIface {
		for recv, fs := range byRecv {
			if kept := keepFuncs(fs); len(kept) > 0 {
				if out.byIface[key] == nil {
					out.byIface[key] = map[kind][]*stdFunc{}
				}
				out.byIface[key][recv] = kept
			}
		}
	}
	for key, f := range x.byKey {
		if keep(f.module) {
			out.byKey[key] = f
		}
	}
	for key, o := range x.byOnce {
		if keep(o.module) {
			out.byOnce[key] = o
		}
	}
	for module, pkg := range x.modulePkg {
		// Every module keeps its package name: a name is not an entry, and
		// the edited module's re-lowering reuses its own.
		out.modulePkg[module] = pkg
		if !keep(module) {
			continue
		}
		if u := x.unlowered[pkg]; u != nil {
			out.unlowered[pkg] = u
		}
		if v := x.views[module]; v != nil {
			out.views[module] = v
		}
	}
	return out
}
