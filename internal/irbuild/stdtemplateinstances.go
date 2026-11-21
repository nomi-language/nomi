package irbuild

import (
	"slices"
	"sort"

	"github.com/nomi-language/nomi/internal/ir"
)

// StdTemplateInstances is each generic function the shared std module
// `module` declares (`iter`, `fs/host`) lowered once, with every type
// parameter, its own and its impl block's, at Infallible: the instance a
// program's call would build (stdInstances), at the type that has no
// values. Each instance is in its own ir.Module, as a program's std
// instances are, and the instances its bodies reach are too. Nothing runs
// one, and no program links them.
//
// The instance stands for what the body does whatever its type arguments
// are. A call through a type parameter's interface function reaches
// Infallible's impl, which does nothing, and a call of a function the body
// was given calls a value, so what such calls do belongs to whoever chose
// the type or made the value. What the instance's code reaches otherwise is
// what every instance reaches. The effects walk reads it so: the stdlib
// reference marks a generic function no lowering of its module's tests
// instantiates (vmhost.Program.StdEffects).
//
// A function whose instance declines at Infallible is left out: one whose
// body needs an impl Infallible has none of (`T.from_json`, `T.compare`),
// one whose calls the builder lowers to something other than its body
// (`Set.insert`, `Iter.map`). A module in programStdModules is lowered
// with each program rather than shared, its generic functions are
// instantiated by that program's gens, and this answers none.
func StdTemplateInstances(module string) []*ir.Module {
	ensureStdModule(module)
	if isProgramStd(module) {
		return nil
	}
	lib := stdlibLowering()
	v := lib.views[module]
	if v == nil {
		return nil
	}
	var templates []*stdFunc
	for _, f := range lib.byID {
		if f.module == module && stdGenericTemplateUsable(f) {
			templates = append(templates, f)
		}
	}
	sort.Slice(templates, func(i, j int) bool { return templates[i].key < templates[j].key })
	// One table, so two templates that reach one instance share it. Each
	// template's closure commits whole or not at all, and its declines reach
	// no census (attemptClosure). The module's own gen asks for every
	// instance, as a program's gen asks for those its calls need, so the
	// instance gens intern their structural kinds in one set of tables.
	insts := newStdInstances(lib, newDeclineCensus(DeclineHooks{}))
	caller := newStdGen(v.module, v.path, v.pkg, v.nodes, v.fa, v.cands, v.settled, v.onces, lib)
	caller.stdInsts, caller.dc = insts, insts.dc
	for _, f := range templates {
		tps, _ := insts.stdTemplateParams(f)
		_, _ = insts.instantiate(f, tps, slices.Repeat([]kind{kindNever}, len(tps)), caller)
	}
	return insts.modules()
}
