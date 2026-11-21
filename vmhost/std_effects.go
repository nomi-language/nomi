package vmhost

import (
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/compilerhosts"
	"github.com/nomi-language/nomi/internal/effects"
	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/internal/irbuild"
	"github.com/nomi-language/nomi/internal/vm"
)

// DeclAt is a declaration's position in its file: the line and column of
// its name, as the checker records it.
type DeclAt struct{ Line, Col int }

// StdEffects is, for a std module LoadEmbeddedStdlib loaded, the name a
// call to each function the module declares is an effect call by, as
// EffectCalls names a program's call to it and an effects list holds it
// (`std::fs`), keyed by the function's position; a function a call to
// which is no effect call is not in names. answered is each function the
// walk answers for, with an effect or none.
//
// A `host fn` is answered by its crossing: it is an effect call when the
// crossing is one (internal/stdlibbindings, "Effects and World"), an
// impl's function among them. A function written in Nomi is answered when
// the walk has a body of it, and is an effect call when the effect check's
// walk, started from that body, reaches an effect crossing without leaving
// std (vm.StdEffectCrossings), so it over-approximates as the check does.
// A generic function is walked from each instance the module's lowering
// holds, which are those its own tests and examples use, and from its
// instance at Infallible (irbuild.StdTemplateInstances), which reaches
// what its body does whatever its type arguments are: an effect reached
// only through a type parameter's interface function, or through a
// function the call passes, is the caller's, as a higher-order function's
// is. A generic function with neither is not answered: one whose instance
// at Infallible declines (its body needs an impl Infallible has none of,
// or the builder lowers its calls to something other than its body, as
// Set.insert and Iter.map), and one of a module lowered with each program
// (programStdModules) that its tests do not instantiate.
func (p *Program) StdEffects() (names map[DeclAt]string, answered map[DeclAt]bool) {
	out := map[DeclAt]string{}
	answered = map[DeclAt]bool{}
	file := p.prog.Entry().Path
	// A module with no tests lowers nothing of its own, and its functions
	// are the shared lowering's module of its file.
	entry := p.entry
	var roots []*ir.Func
	mods := append(slices.Clip(p.res.IRModules()), irbuild.StdTemplateInstances(p.stdModule)...)
	for _, m := range mods {
		if entry == nil && m.Name() == file {
			entry = m
		}
		for _, f := range m.Funcs() {
			if f.Pos().File() == file {
				roots = append(roots, f)
				answered[DeclAt{f.Pos().Line(), f.Pos().Col()}] = true
			}
		}
	}
	for f, o := range vm.StdEffectCrossings(entry, mods, roots, compilerCrossing) {
		out[DeclAt{f.Pos().Line(), f.Pos().Col()}] = effects.Name(o.Std, "", o.Crossing)
	}
	std := strings.ReplaceAll(p.stdModule, "/", "::")
	fa := p.prog.Entry().FA
	for _, node := range p.prog.Entry().Nodes {
		ast.Inspect(node, func(n ast.Node) bool {
			ef, ok := n.(*ast.ExternFunc)
			if !ok || fa == nil {
				return true
			}
			id := fa.StdFuncOf(ef)
			if id.IsZero() {
				return false
			}
			answered[DeclAt{ef.Line, ef.Col}] = true
			qualified := id.Name
			if id.Owner != "" {
				qualified = id.Owner + "." + id.Name
			}
			if key := vm.EffectHostOf(std, qualified, compilerCrossing); key != "" {
				out[DeclAt{ef.Line, ef.Col}] = effects.Name(std, "", key)
			}
			return false
		})
	}
	return out, answered
}

// compilerCrossing answers whether a crossing neither an intrinsic nor a
// std row answers is one an effects list names (vm.ReachedEffects'
// other): std/compiler's hosts answer for themselves, and any other key is
// a project's or an embedder's, which a list names and no std module
// declares.
func compilerCrossing(key string) (listed bool, std string) {
	if listed, known := compilerhosts.Effect(key); known {
		return listed, "compiler"
	}
	return true, ""
}
