package irbuild

import (
	"fmt"
	"maps"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// AN INTERFACE FUNCTION WITH TYPE PARAMETERS OF ITS OWN, DISPATCHED.
//
// `fn within<T>(runner: self, body: (Runner) -> Result<T, String>) ->
// Result<T, String>` has no one body per implementor: each block withholds
// its function and a call instantiates it at the call's type arguments
// (methodinst.go). A call on a value whose type is known reaches that
// instance directly. A call on an interface value (`Runner.within(r, f)`
// for an `r: Runner`) knows the type arguments, which the checker records
// at the call (calleeTypeArgs), and not the implementor, which only the
// run knows. So it dispatches on the receiver through a dispatch symbol of
// the function at those type arguments, and every implementor records its
// instance at them under that symbol, as each records its function under
// the function's own symbol.
//
// The call resolves the interface function again with its own type
// parameters bound to the call's arguments (dispatchedMethodAt,
// resolveIfaceMethod), which gives the dispatch its parameter and result
// kinds, and names the symbol interned beside the function's in the
// function's home (ifaceMethodHome) by the arguments' portable spelling
// (irDispatchInstToken). It asks the program for the implementors'
// instances at those arguments (dispatchInstRequest), which every file's
// blocks of the interface build: irFlushLateInstances serves each request
// to each block that withholds the function (serveDispatchInsts), and
// builds the instances' bodies, whose own dispatched calls ask again, until
// nothing new is asked. irRecordImpls then records each block's instance
// under each request's symbol (irRecordDispatchInsts), or no
// implementation where the block has none, which blocks the program before
// it runs (vm.NoImplementation).
//
// A block's function may name and order its type parameters as it likes
// (`fn within<U>` for `fn within<T>`). The checker records which of its own
// stands for each of the interface function's (analysis.FileBodies.
// ImplFuncTypeParams), and the block's instance takes each argument by that
// record. An inherited default is written with the interface's own names.
//
// A function whose instance dispatches again at a larger argument
// (`within<T>` calling `within<List<T>>` on an interface value) would ask
// without end. The checker rejects that recursion (polymorphic recursion,
// analysis's instantiation_cycle.go), and a request whose arguments nest
// more than dispatchInstNesting deep declines at the call, naming the
// function, as a guard for a cycle the checker does not see.
//
// In an abstract body (abstract.go) the call is a call through the bound
// (boundPlan), on the function's own symbol: nothing runs it, and the
// effect walk answers it by every implementation of the function's name.
//
// A listed std module's bodies are lowered once for the process, in the
// kept lowering of the listed modules (programstdlink.go), and a program
// links them without lowering them again, so their asks are made where
// the program's implementors are not. The kept lowering serves them to
// std's own blocks and keeps them (keptDispatchAsk), with the interface
// and the arguments as the checker's types, which the std bundle carries
// by their spelling. A program that links a module asks its asks again in
// the module's gen (seedKeptDispatchAsks) before the instances are
// flushed, so the program's blocks, and a package's, serve them as any
// other ask, and a block of a linked std module keeps what the kept
// lowering served it (servedByKept). The asks a program's bodies make are
// served to std's blocks in the program, as other instances a linked
// module lacks are.

// dispatchInstNesting is how deep the type arguments of a dispatched
// call of an interface function with type parameters of its own may nest.
// A call past it declines: its function asks for its own instances at ever
// larger arguments (polymorphic recursion), which no number of instances
// answers. The checker rejects such a program, so the bound is a guard
// for a cycle it does not see.
const dispatchInstNesting = 16

// irDispatchInstToken identifies the dispatch symbol of interface function
// method (its token in its home, ifaceMethodHome) at its own type
// arguments, spelled args (writeInstArgs).
type irDispatchInstToken struct {
	method any
	args   string
}

// dispatchInstRequest is one dispatched call's ask of the program: every
// implementor of the interface function home and token name
// (ifaceMethodHome), named name there, at the function's own type
// arguments args, held as the checker's types (checked), in the interface
// function's order, which each implementing gen projects in its own kinds.
// items is each block's instance, nil for a block that has none.
//
// iface and method are the interface, as the checker's type of its
// declaration (ifaceDeclType), and the function's place among
// the interface's functions in declaration order (ifaceDef.order), -1 when
// it has none; askers are the gens whose bodies asked. A kept lowering of the listed
// std modules carries its asks to each program by them (keptDispatchAsk).
// kept marks an ask a program took from that lowering, whose own blocks
// that lowering served (servedByKept).
type dispatchInstRequest struct {
	home    *gen
	token   any
	name    string
	args    string
	names   []string
	checked []analysis.Type
	items   map[*implDef]*implItem
	iface   *analysis.InterfaceType
	method  int
	askers  []*gen
	kept    bool
}

// dispatchInstKey is a request's identity in the registry.
type dispatchInstKey struct {
	home  *gen
	token any
	args  string
}

// dispatchedMethodAt is the interface function m of d, which has type
// parameters of its own, at the type arguments the checker instantiated
// call t at (dispatchInstAt), or nil, with the reason noted where one is
// known, where the call cannot dispatch.
func (bl *irScalarBuilder) dispatchedMethodAt(t *ast.Call, d *ifaceDef, m *ifaceMethod) *ifaceMethod {
	mi, why := bl.g.dispatchInstAt(t, d, m)
	if why != "" {
		bl.g.dc.note(why)
		return nil
	}
	return mi
}

// dispatchInstAt is dispatchedMethodAt's answer: m resolved again with its
// own type parameters bound to t's type arguments, its dispatch symbol at
// them, and the program asked for each implementor's instance at them; or
// nil, with what stops the call or "" when the call's operands decline it.
// A std interface lowered once for the process declares no function with
// type parameters of its own.
func (g *gen) dispatchInstAt(t *ast.Call, d *ifaceDef, m *ifaceMethod) (*ifaceMethod, string) {
	if d.stdOrigin != "" {
		return nil, ""
	}
	if g.leavesDefaults(t, len(m.params)) {
		return nil, "a dispatched call of an interface function with type parameters of its own that leaves a defaulted parameter out: " +
			d.nomi + "." + m.name
	}
	own, types, ok := g.calleeTypeArgs(t.Func, ownTypeParamNames(m))
	if !ok {
		return nil, ""
	}
	return g.dispatchInstOf(d, m, own, types, false)
}

// ownTypeParamNames is interface function m's own type parameters' names,
// in order.
func ownTypeParamNames(m *ifaceMethod) []string {
	names := make([]string, len(m.decl.TypeParams))
	for i, tp := range m.decl.TypeParams {
		names[i] = tp.Name
	}
	return names
}

// dispatchInstOf is m resolved again with its own type parameters bound to
// own, the checker's types, its dispatch symbol at them, and the program
// asked for each implementor's instance at them (kept for an ask of the
// listed std modules' kept lowering); or nil with what stops a dispatch.
func (g *gen) dispatchInstOf(d *ifaceDef, m *ifaceMethod, own []kind, types []analysis.Type, kept bool) (*ifaceMethod, string) {
	names := ownTypeParamNames(m)
	if kindNesting(own) > dispatchInstNesting || !kindsHoldAtMost(own, typeInstSizeCap) {
		return nil, fmt.Sprintf("a dispatched call of %s.%s at type arguments nested more than %d deep: the function asks for its own instances at ever larger type arguments",
			d.nomi, m.name, dispatchInstNesting)
	}
	var reads []string
	for i, tt := range types {
		if tt != nil && analysis.HoldsSubtype(tt) {
			if reads == nil {
				reads = make([]string, len(types))
			}
			reads[i] = analysis.SubtypeShape(tt)
		}
	}
	var b strings.Builder
	writeInstArgs(&b, own, reads)
	args := b.String()
	mi := m.insts[args]
	if mi == nil {
		frame, frameTypes := map[string]kind{}, map[string]analysis.Type{}
		if d.instOf != nil {
			// A generic interface's instance (`Gets<Int>`): its own
			// arguments are in scope where the function is written.
			inst := g.ifaceInsts[ifaceInstKey{tpl: d.instOf, args: portableArgsKey(d.instArgs)}]
			if inst == nil || inst.def != d {
				return nil, ""
			}
			maps.Copy(frame, inst.subst)
			maps.Copy(frameTypes, inst.types)
		}
		for i, n := range names {
			frame[n] = own[i]
			delete(frameTypes, n)
			if types[i] != nil {
				frameTypes[n] = types[i]
			}
		}
		exit := g.enterIfaceDecl(d)
		g.pushIfaceSubst(substMethod, d, frame, frameTypes)
		mi = g.resolveIfaceMethod(d, m.decl)
		g.popIfaceSubst()
		exit()
		mi.instOf, mi.instArgs = m, args
		if m.insts == nil {
			m.insts = map[string]*ifaceMethod{}
		}
		m.insts[args] = mi
	}
	if !mi.dispatchable() {
		return nil, mi.why
	}
	g.requestDispatchInst(d, mi, names, types, kept)
	return mi, ""
}

// requestDispatchInst asks the program for every implementor's instance of
// mi, interface function d's at its own type arguments, once, and notes g
// among the gens that asked.
func (g *gen) requestDispatchInst(d *ifaceDef, mi *ifaceMethod, names []string, types []analysis.Type, kept bool) {
	home, token, name := g.ifaceMethodHome(d, mi.instOf)
	if home == nil || g.reg == nil {
		return
	}
	key := dispatchInstKey{home: home, token: token, args: mi.instArgs}
	if g.reg.dispatchInsts == nil {
		g.reg.dispatchInsts = map[dispatchInstKey]*dispatchInstRequest{}
	}
	r := g.reg.dispatchInsts[key]
	if r == nil {
		r = &dispatchInstRequest{home: home, token: token, name: name, args: mi.instArgs,
			names: names, checked: types, items: map[*implDef]*implItem{},
			iface: g.ifaceDeclType(home, d), method: slices.Index(d.order, mi.instOf), kept: kept}
		g.reg.dispatchInsts[key] = r
		g.reg.dispatchInstOrder = append(g.reg.dispatchInstOrder, r)
	}
	// An ask a program's own body makes too is its own: every block
	// serves it.
	r.kept = r.kept && kept
	if !slices.Contains(r.askers, g) {
		r.askers = append(r.askers, g)
	}
}

// ifaceDeclType is interface d, declared in home's file, as the checker's
// type of its declaration: the identity a type's spelling writes
// (analysis.AppendTypeSpelling), and what a gen projects back to its def
// of d. An instance of a generic interface has none here, since the
// builder holds its arguments only by the template's parameter names, so
// a kept lowering whose module asks through one fails (keptDispatchAsks)
// and each program lowers the listed modules itself.
func (g *gen) ifaceDeclType(home *gen, d *ifaceDef) *analysis.InterfaceType {
	if home == nil || home.fa == nil || d.instOf != nil {
		return nil
	}
	return &analysis.InterfaceType{Origin: home.fa.Origin, Name: d.decl.Name}
}

// servedByKept reports whether the listed std modules' kept lowering
// served r to g's blocks: r is that lowering's ask, and g the gen of a
// module the program links from it.
func (r *dispatchInstRequest) servedByKept(g *gen) bool {
	return r.kept && g.linked && g.programStd != ""
}

// dispatchInstsOf is each request for function m of iface, in the order
// they were asked.
func (g *gen) dispatchInstsOf(iface *ifaceDef, m *ifaceMethod) []*dispatchInstRequest {
	if g.reg == nil || len(g.reg.dispatchInstOrder) == 0 || iface.stdOrigin != "" || m.why != gapGenericIfaceFunc {
		return nil
	}
	home, token, _ := g.ifaceMethodHome(iface, m)
	if home == nil {
		return nil
	}
	var out []*dispatchInstRequest
	for _, r := range g.reg.dispatchInstOrder {
		if r.home == home && r.token == token {
			out = append(out, r)
		}
	}
	return out
}

// serveDispatchInsts builds, in every lowered file, each block's instance
// of each requested interface function it does not have yet, and reports
// whether it built any.
func serveDispatchInsts(gens []*gen) bool {
	if len(gens) == 0 || gens[0].reg == nil || len(gens[0].reg.dispatchInstOrder) == 0 ||
		gens[0].dc != nil && gens[0].dc.abstract {
		return false
	}
	built := false
	for _, og := range gens {
		if og == nil || og.fromObjects {
			continue
		}
		for _, d := range append(og.implOrder, og.irInstanceImpls()...) {
			iface := implIface(d)
			if iface == nil {
				continue
			}
			for _, m := range iface.order {
				for _, r := range og.dispatchInstsOf(iface, m) {
					if _, served := r.items[d]; served || r.servedByKept(og) {
						continue
					}
					r.items[d] = og.dispatchInstItem(d, m, r)
					built = true
				}
			}
		}
	}
	return built
}

// dispatchInstItem is block d's instance of interface function m at
// request r's type arguments, or nil when d has no function to instantiate.
// Each of the function's own type parameters takes the argument of the
// interface function's parameter it stands for (implFuncTypeParams).
func (g *gen) dispatchInstItem(d *implDef, m *ifaceMethod, r *dispatchInstRequest) *implItem {
	w, ok := d.withheldMember(m.name)
	if !ok {
		return nil
	}
	stands := map[string]string{}
	if w.decl != nil {
		rec, ok := g.implFuncTypeParams(w.decl)
		if !ok {
			return nil
		}
		for iname, own := range rec {
			stands[own] = iname
		}
	} else {
		for _, n := range r.names {
			stands[n] = n
		}
	}
	own := make([]kind, len(w.tps))
	checked := make([]analysis.Type, len(w.tps))
	for i, tp := range w.tps {
		at := slices.Index(r.names, stands[tp.Name])
		if at < 0 || r.checked[at] == nil {
			return nil
		}
		checked[i] = r.checked[at]
		// kindInvalid: lookup — an argument this gen cannot name gives the block no instance, which the dispatch records as no implementation.
		if own[i] = g.project(checked[i]); own[i] == kindInvalid {
			return nil
		}
	}
	return g.methodInstance(d, m.name, w, own, checked)
}

// implFuncTypeParams is the checker's record of which of impl function
// fd's own type parameters stands for each of the interface function's
// (analysis.FileBodies.ImplFuncTypeParams), read in the file whose check
// wrote fd.
func (g *gen) implFuncTypeParams(fd *ast.FuncDef) (map[string]string, bool) {
	g.needBodies()
	if rec, ok := g.srcFA().ImplFuncTypeParams[fd]; ok {
		return rec, true
	}
	rec, ok := g.fa.ImplFuncTypeParams[fd]
	return rec, ok
}

// irRecordDispatchInsts records, for block d of iface, typ its dispatch
// type, its instance of interface function m under each request's
// dispatch symbol, or no implementation where it has none. An instance
// whose body declined is recorded all the same: the walk that holds a
// program to what it can run reaches it through the dispatch and reports
// the decline in its body, which no other call reaches (a function that
// asks for itself at ever larger type arguments declines only in an
// instance a dispatch reaches).
func (g *gen) irRecordDispatchInsts(d *implDef, iface *ifaceDef, m *ifaceMethod, typ *ir.Symbol) {
	for _, r := range g.dispatchInstsOf(iface, m) {
		if r.servedByKept(g) {
			// The kept lowering records it (programstdlink.go).
			continue
		}
		method := r.home.irCalleeSym(irDispatchInstToken{method: r.token, args: r.args}, r.name)
		it := r.items[d]
		if it == nil || !it.lowerable || typ == nil {
			g.irMod.ImplementUnretained(method)
			continue
		}
		fn := g.irImplSym(it)
		if g.linked && g.irMod.FuncFor(fn) == nil {
			continue
		}
		g.irMod.Implement(method, typ, fn)
	}
}

// kindNesting is how deep ks nest: 1 for kinds made of no others, and one
// more than the deepest of its parts for any other (kindArgs).
func kindNesting(ks []kind) int {
	deepest := 0
	for _, k := range ks {
		deepest = max(deepest, 1+kindNesting(kindArgs(k)))
	}
	return deepest
}

// keptDispatchAsk is an ask a listed std module's body made in the kept
// lowering of the listed modules (programstdlink.go): the module, the
// interface as the checker's type of its declaration, the function's place
// among the interface's functions in declaration order, and its own type
// arguments as the checker's types. A program that links the module does
// not lower its bodies, so it takes the module's asks from the kept
// lowering (seedKeptDispatchAsks) and serves them to its own blocks as it
// serves its own asks. The std bundle carries them with the lowering
// (stdbundlelisted.go).
type keptDispatchAsk struct {
	module string
	iface  *analysis.InterfaceType
	method int
	args   []analysis.Type
}

// keptDispatchAsks is the asks of the kept lowering p of the listed
// modules, gens its modules' gens, by the module that asked, in the order
// they were asked. An ask a module made whose interface or arguments have
// no checker type (an instance of a generic interface, ifaceDeclType) is
// an error: no program could be served it, so the kept lowering fails and
// each program lowers the listed modules itself.
func keptDispatchAsks(p *Program, gens []*gen, reg *typeRegistry) ([]keptDispatchAsk, error) {
	module := map[*gen]string{}
	for i, g := range gens {
		module[g], _ = strings.CutPrefix(p.Modules[i].Name, "std/")
	}
	var out []keptDispatchAsk
	for _, r := range reg.dispatchInstOrder {
		for _, g := range r.askers {
			name, ok := module[g]
			if !ok {
				continue
			}
			if r.iface == nil || r.method < 0 || slices.Contains(r.checked, nil) {
				return nil, fmt.Errorf("std/%s asks for %s<%s> at a type with no checker type", name, r.name, r.args)
			}
			out = append(out, keptDispatchAsk{module: name, iface: r.iface, method: r.method, args: r.checked})
		}
	}
	return out, nil
}

// seedKeptDispatchAsks asks, in each linked module's gen, what the kept
// lowering's asks of that module ask: the program's blocks serve them as
// they serve the program's own (serveDispatchInsts), and the blocks the
// kept lowering served are left as it served them (servedByKept).
func seedKeptDispatchAsks(p *Program, gens []*gen, asks []keptDispatchAsk) {
	byModule := map[string]*gen{}
	for i, g := range gens {
		if name, inStd := strings.CutPrefix(p.Modules[i].Name, "std/"); inStd && g.linked {
			byModule[name] = g
		}
	}
	for _, a := range asks {
		g := byModule[a.module]
		if g == nil {
			continue
		}
		d := g.project(a.iface).iface
		if d == nil {
			panic("irbuild: a kept ask names an interface the program does not declare: " + a.iface.String())
		}
		if a.method >= len(d.order) {
			panic(fmt.Sprintf("irbuild: a kept ask names function %d of %s, which declares %d", a.method, a.iface, len(d.order)))
		}
		m := d.order[a.method]
		own := make([]kind, len(a.args))
		for i, t := range a.args {
			own[i] = g.project(t)
		}
		if _, why := g.dispatchInstOf(d, m, own, a.args, true); why != "" {
			panic("irbuild: a kept ask does not dispatch in the program: " + why)
		}
	}
}
