package irbuild

import (
	"slices"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// Abstract bodies: what a generic function does whatever its type
// arguments are, for the effect walk alone.
//
// A generic function runs only as the instances programs make of it
// (irMonoTemplate), so what it does at a type no call gives it is in no
// lowered body. Its abstract body is one more instance of its template: the
// instance at its own type parameters (abstractInstance). The frame binds
// each type parameter to the checker's type parameter itself, and to a kind
// that holds it as its bounds' interface: an existential over its one bound,
// the conjunction of several, marker interfaces among them, or for a type
// parameter with no bound, an existential over Debug, which every type
// implements (abstractHeldKind). So a value of the type parameter is
// lowered as a value of that interface is, whatever the signature does with
// it (`x: T`, `decode: (Row) -> Result<T, sql.Error>`, `Maybe<T>`), and a
// function with several type parameters holds each.
//
// A type parameter the frames bind to a checker type parameter is open
// (openParam): every other frame binds a concrete type, so in an abstract
// lowering the type parameters left open are exactly the abstract bodies'.
// A per-instance record over an open type parameter reads as the checker
// answers it at the type parameter's bounds (abstractRecordType), so a call
// with one receiver is a dispatch on it and a rendering the erased one, and
// a call the checker answers nothing for there is a call through the bound
// (boundcall.go). An instance an abstract body asks for keeps the open type
// parameters in its checker types (checkerTypeArg): a call to another
// generic function at `T`, at `Maybe<T>`, or an impl the record resolves at
// `Maybe<T>`, builds that callee's body with `T` still open, where its own
// calls through the bound are calls through the bound too. Such an instance
// is interned apart from the program's instances (openInstKey), so a
// recursive or mutually recursive call between abstract bodies re-finds the
// pending instance, and no instance a program runs is one of them.
//
// The effect walk reads a dispatch and a call through the bound as the
// union of the implementations the program retains (vm.EffectWalk.ActCalls,
// ActCall.Some), so the abstract body's answer is an upper bound of every
// instance's, whatever types its callers give it.
//
// Nothing runs an abstract body. funcDecl queues each generic function a
// program lowers no body for (abstractQueue): a monomorphization template, a
// bounded function dict.go's seam claims, and a bound-free one whose erased
// body (generic.go) declined. Result.Abstract lowers the queue on first use,
// after the lowering is otherwise done, with every gen's module set aside:
// what an abstract body builds, the body itself, the instances and std
// instances it asks for and the helpers they make, goes into modules of its
// own, marked abstract (ir.Module.SetAbstract: each module a gen opens while
// the census's abstract is set), which Result.Abstract answers and which
// neither Result.IR nor Result.IRModules holds. So no image, object, std
// bundle or machine that runs a program holds one, the encoder and the
// linker refuse one, and a program that loads and runs never lowers one. A
// body that declines there records no decline a program's census, hooks or
// refusals see.
//
// Result.Abstract also answers each queued generic function whose effects
// for every type are not known (an AbstractDecline), which the effect check
// reports when a list holds the function (vmhost's effects_report.go): one
// whose abstract body declined, or reached an instance that declined, and
// one that has no template to instantiate (monoTemplateFor declines it).
//
// Generic impl functions and the functions of generic impl blocks are not
// answered here: their instances are walked as any function's are.

// abstractBody is one generic function the lowering answers on first use
// (lowerAbstractBodies): sig is its declared signature, whose template
// (irMonoTemplate) the abstract body instantiates.
type abstractBody struct {
	fd  *ast.FuncDef
	sig *fnSig
}

// AbstractDecline is a generic function whose effects for every type it may
// be called at are not known: its abstract body did not lower, reached an
// instance that did not, or it has none.
type AbstractDecline struct {
	// Fn is the function's name, and At its declaration's position, where
	// its IR would be.
	Fn string
	At ir.Pos
	// Reason is why, for a hint.
	Reason string
}

// abstractLowering is the lowering's abstract bodies, made once.
type abstractLowering struct {
	once     sync.Once
	build    func() ([]*ir.Module, []AbstractDecline)
	mods     []*ir.Module
	declines []AbstractDecline
}

// Abstract is each generic function's abstract body, lowered on first use
// into modules no program links, and each generic function whose effects for
// every type are not known. Only the effect walk reads them. Nil for a
// lowering of one file (LowerFile) and a lowering relinked through objects,
// which build none.
func (r *Result) Abstract() ([]*ir.Module, []AbstractDecline) {
	if r == nil || r.abstract == nil {
		return nil, nil
	}
	a := r.abstract
	a.once.Do(func() { a.mods, a.declines = a.build() })
	return a.mods, a.declines
}

// newAbstractLowering is the abstract lowering of gens' queued
// declarations, or nil when no gen queued one.
func newAbstractLowering(gens []*gen, dc *declineCensus, insts *stdInstances) *abstractLowering {
	for _, g := range gens {
		if len(g.abstractQueue) > 0 {
			return &abstractLowering{build: func() ([]*ir.Module, []AbstractDecline) {
				return lowerAbstractBodies(gens, dc, insts)
			}}
		}
	}
	return nil
}

// queueAbstract queues fd, declared with sig, for lowerAbstractBodies.
func (g *gen) queueAbstract(fd *ast.FuncDef, sig *fnSig) {
	for _, a := range g.abstractQueue {
		if a.fd == fd {
			return
		}
	}
	g.abstractQueue = append(g.abstractQueue, abstractBody{fd: fd, sig: sig})
}

// lowerAbstractBodies lowers each queued abstract body of gens, with every
// gen's module set aside, and answers the modules they built and each queued
// declaration whose effects for every type are not known. The census is
// suspended throughout, so no hook, watch or refusal sees what declines
// here.
func lowerAbstractBodies(gens []*gen, dc *declineCensus, insts *stdInstances) ([]*ir.Module, []AbstractDecline) {
	committed := len(insts.modules())
	real := make([]*ir.Module, len(gens))
	for i, g := range gens {
		real[i], g.irMod = g.irMod, nil
	}
	resume := dc.suspend()
	unmute := irMuteObservers()
	dc.abstract, dc.open = true, map[*analysis.TypeParam_]bool{}
	defer func() {
		dc.abstract, dc.open = false, nil
		unmute()
		resume()
		for i, g := range gens {
			g.irMod = real[i]
		}
	}()
	var declines []AbstractDecline
	for _, g := range gens {
		errs, masked := len(g.errs), len(g.masked)
		for _, a := range g.abstractQueue {
			before := dc.declined
			why, ok := g.abstractInstance(a.fd, a.sig)
			if ok {
				// The body and the instances it asked for, of this file and
				// the others: one that declines leaves the body's answer
				// short.
				irFlushLateInstances(gens)
				if dc.declined > before {
					why, ok = dc.lastDeclined, false
				}
			}
			if !ok {
				declines = append(declines, AbstractDecline{Fn: a.fd.Name, At: g.irNodePos(a.fd),
					Reason: "its body, with its type parameters held as their bounds, does not lower: " + why})
			}
		}
		// A refusal is for a program's own lowering, which is done.
		g.errs, g.masked = g.errs[:errs], g.masked[:masked]
	}
	mods := insts.modules()[committed:]
	for _, g := range gens {
		if g.irMod != nil {
			irLintFinished(g.irMod)
			mods = append(mods, g.irMod)
		}
	}
	return mods, declines
}

// abstractInstance queues fd's abstract body: the instance of its template
// at its own type parameters, each held as its bounds (abstractHeldKind),
// and answers the builder's reason when there is none.
func (g *gen) abstractInstance(fd *ast.FuncDef, sig *fnSig) (string, bool) {
	tpl := g.irMonoTemplate(sig)
	if tpl == nil {
		return "the compiler has no template to build it from", false
	}
	params := g.declTypeParams(fd)
	args := make([]kind, len(tpl.params))
	types := make([]analysis.Type, len(tpl.params))
	for i, name := range tpl.params {
		p := params[name]
		if p == nil {
			return "the checker recorded no type for `" + name + "`", false
		}
		// kindInvalid: reports — the reason names the type parameter.
		if args[i] = g.abstractHeldKind(p); args[i] == kindInvalid {
			return "`" + name + "` has no kind held as its bounds", false
		}
		types[i] = p
		g.dc.open[p] = true
	}
	if _, why, detail := g.resolveMonoInstance(tpl, args, types, fd.Name); why != "" {
		return why + ": " + detail, false
	}
	return "", true
}

// declTypeParams is, for each of fd's own type parameters by name, the
// type parameter its abstract body leaves open: the checker's type
// parameter as its type for fd (the FuncType its definition holds) names
// it, carrying the bounds that type's `where` clauses resolved for it
// (FuncType.WhereBounds). The checker keeps a function's bounds beside its
// type parameters rather than on them, and a record read at a type holding
// an open type parameter (`Maybe<T>` meeting `impl FromSql for Maybe<T>
// where T: FromSql`) is answered by the bounds the type parameter carries.
// Each is a type parameter of its own, which no record names, so an open
// one is told by its identity (declineCensus.open) and never by a name
// another frame binds.
func (g *gen) declTypeParams(fd *ast.FuncDef) map[string]*analysis.TypeParam_ {
	fa := g.srcFA()
	if fa == nil {
		return nil
	}
	sym := fa.Definitions[analysis.Pos{Line: fd.Line, Col: fd.Col}]
	if sym == nil || sym.Node != fd {
		return nil
	}
	ft, _ := sym.Type.(*analysis.FuncType)
	if ft == nil {
		return nil
	}
	own := make(map[string]bool, len(fd.TypeParams))
	for _, tp := range fd.TypeParams {
		own[tp.Name] = true
	}
	out := map[string]*analysis.TypeParam_{}
	for _, t := range append(slices.Clip(ft.Params), ft.Return) {
		analysis.ReplaceTypeParams(t, func(p *analysis.TypeParam_) (analysis.Type, bool) {
			if own[p.Name_] && out[p.Name_] == nil {
				bounded := *p
				for _, wb := range ft.WhereBounds {
					if wb.Param == p {
						bounded.Bounds = append(slices.Clip(bounded.Bounds), wb.Bounds...)
					}
				}
				out[p.Name_] = &bounded
			}
			return nil, false
		})
	}
	return out
}

// abstractBoundType is the checker's type of the interface an open type
// parameter p is held as: its one bound, or the conjunction of its bounds.
// False for a type parameter with no bound.
func abstractBoundType(p *analysis.TypeParam_) (analysis.Type, bool) {
	switch len(p.Bounds) {
	case 0:
		return nil, false
	case 1:
		return p.Bounds[0], true
	}
	return analysis.NewConjunction(p.Bounds), true
}

// abstractHeldKind is the kind values of p, an abstract body's type
// parameter, are lowered at: its bounds' interface (abstractBoundType), or
// with no bound, an existential over Debug, the one interface every type
// implements.
func (g *gen) abstractHeldKind(p *analysis.TypeParam_) kind {
	if t, ok := abstractBoundType(p); ok {
		return g.project(t)
	}
	for i := range stdIfaceSpecs {
		if stdIfaceSpecs[i].nomi == "Debug" {
			return stdIfaceKind(i)
		}
	}
	return kindInvalid
}

// openType answers t when it is a type parameter an abstract body leaves
// open (abstractInstance).
func (dc *declineCensus) openType(t analysis.Type) (*analysis.TypeParam_, bool) {
	p, ok := analysis.ResolveTypeVar(t).(*analysis.TypeParam_)
	if !ok || dc == nil || !dc.open[p] {
		return nil, false
	}
	return p, true
}

// openParam reports whether ty, the type a per-instance record is for, is a
// type parameter left open (openType), or one the frames bind to one: a
// type parameter of an abstract body, or of an instance it asked for at
// its type parameters. It answers the open one.
func (g *gen) openParam(ty analysis.Type) (*analysis.TypeParam_, bool) {
	if open, isOpen := g.dc.openType(ty); isOpen {
		return open, true
	}
	p, ok := analysis.ResolveTypeVar(ty).(*analysis.TypeParam_)
	if !ok || g.dc == nil || !g.dc.abstract {
		return nil, false
	}
	t, bound := g.genericSubstType(p.Name_)
	if !bound {
		return nil, false
	}
	return g.dc.openType(t)
}

// abstractRecordType is the checker's type p, a type parameter a
// per-instance record names, stands for in an abstract lowering: the
// instance's type argument (genericSubstType), or for an open type
// parameter (openParam), the interface it is held as (abstractBoundType). A
// record over a type that holds an open parameter (`Maybe<T>`) reads at
// that type, so the impl it resolves keeps `T` open.
func (g *gen) abstractRecordType(p *analysis.TypeParam_) (analysis.Type, bool) {
	if open, isOpen := g.openParam(p); isOpen {
		return abstractBoundType(open)
	}
	return g.genericSubstType(p.Name_)
}

// openInstKey is key, an instance's intern key, apart from every instance a
// program runs when types, its checker types, hold an open type parameter
// (openType): an abstract body's instance is interned with its own kind.
func openInstKey(dc *declineCensus, key string, types []analysis.Type) string {
	if dc == nil || len(dc.open) == 0 {
		return key
	}
	for _, t := range types {
		if t == nil {
			continue
		}
		open := false
		analysis.ReplaceTypeParams(t, func(p *analysis.TypeParam_) (analysis.Type, bool) {
			open = open || dc.open[p]
			return nil, false
		})
		if open {
			return key + "\x00open"
		}
	}
	return key
}
