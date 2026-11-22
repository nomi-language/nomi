package irbuild

import (
	"sync"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// Abstract bodies: what a generic function does whatever its type
// arguments are, for the effect walk alone.
//
// A generic function runs only as the instances programs make of it
// (irMonoTemplate), so what it does at a type no call gives it is in no
// lowered body. A bounded generic function with one type parameter (dict.go's
// seam) has a signature that holds the type parameter as an existential over
// its bound, the kind an interface-typed parameter has, so the declaration's
// own body lowers as a function of interface values: a call through the
// bound with one receiver (`Describe.describe(x)`, `T.describe(x)`) is a
// dispatch on the bound's interface, one with none (`T.from_sql(v)`) a call
// through the bound (ir.NewBoundCall, boundcall.go), and a rendering of a
// `T` value is the erased one. That is its abstract body. The effect walk reads a dispatch as the union of the
// implementations the program retains (vm.EffectWalk.ActCalls,
// ActCall.Some), so the abstract body's answer is an upper bound of every
// instance's, whatever types its callers give it.
//
// Nothing runs an abstract body. funcDecl queues it (abstractQueue) and
// Result.Abstract lowers the queue on first use, after the lowering is
// otherwise done, with every gen's module set aside: what an abstract body
// builds, the body itself, the instances and std instances it asks for and
// the helpers they make, goes into modules of its own, marked abstract
// (ir.Module.SetAbstract: each module a gen opens while the census's
// abstract is set), which Result.Abstract answers and which neither
// Result.IR nor Result.IRModules holds. So no image, object, std bundle or
// machine that runs a program holds one, the encoder and the linker refuse
// one, and a program that loads and runs never lowers one. A body that declines there
// records no decline a program's census, hooks or refusals see.
//
// Result.Abstract also answers each generic function whose effects for every
// type are not known (an AbstractDecline), which the effect check reports
// when a list holds the function (vmhost's effects_report.go):
//
//   - one whose abstract body declined, or reached an instance that
//     declined;
//   - a bounded one the seam does not claim (two or more type parameters, a
//     bound that declares no function, a type parameter inside a
//     parameter's type), which has no abstract body;
//   - a bound-free one with no body the walk reads: its erased body
//     (generic.go) declined and no call instantiates it. A bound-free type
//     parameter has no operation of its own, so any one of its bodies
//     answers for every type.
//
// Generic impl functions and the functions of generic impl blocks are not
// answered here: their instances are walked as any function's are.

// abstractBody is one generic function the lowering answers on first use
// (lowerAbstractBodies): sig is its seam signature, whose abstract body is
// lowered, or nil with why saying why it has none.
type abstractBody struct {
	fd  *ast.FuncDef
	sig *fnSig
	why string
	// boundFree reports a declaration whose type parameters have no bound,
	// written or inferred, which an instance answers for.
	boundFree bool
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

// queueAbstract queues fd for lowerAbstractBodies: its abstract body under
// sig, a seam signature, or with sig nil, none, for why.
func (g *gen) queueAbstract(fd *ast.FuncDef, sig *fnSig, why string) {
	for _, a := range g.abstractQueue {
		if a.fd == fd {
			return
		}
	}
	free := !typeParamsNeedDictionary(fd)
	if free && g.fa != nil {
		for _, names := range g.fa.InferredTypeParamBounds[fd] {
			free = free && len(names) == 0
		}
	}
	g.abstractQueue = append(g.abstractQueue, abstractBody{fd: fd, sig: sig, why: why, boundFree: free})
}

// lowerAbstractBodies lowers each queued abstract body of gens, with every
// gen's module set aside, and answers the modules they built and each queued
// declaration whose effects for every type are not known. The census is
// suspended throughout, so no hook, watch or refusal sees what declines
// here.
func lowerAbstractBodies(gens []*gen, dc *declineCensus, insts *stdInstances) ([]*ir.Module, []AbstractDecline) {
	// A bound-free declaration a call instantiated is answered by that
	// instance, as the program's own lowering made it.
	instantiated := map[*ast.FuncDef]bool{}
	for _, g := range gens {
		for _, inst := range g.monoInsts {
			if inst.sig != nil {
				instantiated[inst.tpl.decl] = true
			}
		}
	}
	committed := len(insts.modules())
	real := make([]*ir.Module, len(gens))
	for i, g := range gens {
		real[i], g.irMod = g.irMod, nil
	}
	resume := dc.suspend()
	unmute := irMuteObservers()
	dc.abstract = true
	defer func() {
		dc.abstract = false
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
			why, ok := a.why, false
			switch {
			case a.sig != nil:
				before := dc.declined
				why, ok = g.abstractDecl(a.fd, a.sig)
				// The instances the body asked for, of this file and the
				// others: one that declines leaves the body's answer short.
				irFlushLateInstances(gens)
				if ok && dc.declined > before {
					why, ok = dc.lastDeclined, false
				}
				if !ok {
					why = "its body, with `" + a.sig.dict.params[0].nomi + "` held as its bound's interface, does not lower: " + why
				}
			case a.boundFree:
				if ok = instantiated[a.fd]; !ok {
					why += ", and nothing here calls it"
				}
			}
			if !ok {
				declines = append(declines, AbstractDecline{Fn: a.fd.Name, At: g.irNodePos(a.fd), Reason: why})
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

// abstractDecl lowers fd's abstract body under sig, its seam signature, as
// funcDecl lowers any function's body, and answers the builder's reason
// when it declines.
func (g *gen) abstractDecl(fd *ast.FuncDef, sig *fnSig) (string, bool) {
	prevDict, prevResult := g.dict, g.result
	g.dict, g.result = sig.dict, sig.result
	defer func() { g.dict, g.result = prevDict, prevResult }()
	fsig := irFuncSigOf(fd, sig)
	shell := g.irFuncShellWithCallee(fd, fsig, sig.params, g.irFunctionCallee(sig))
	if shell == nil {
		return "its result has no representation: " + sig.result.nomi(), false
	}
	before := g.dc.declined
	if _, retained := g.irScalarLower(fd, fsig, shell, sig.result); !retained || g.dc.declined > before {
		return g.dc.lastDeclined, false
	}
	return "", true
}
