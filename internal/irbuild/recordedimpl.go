package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// An impl function the checker recorded (an operator's
// analysis.OperatorUse.Impl.Method; a call's analysis.Callee.Decl) is
// reached from the declaration the record names: a program's `fn` through
// the gens' implItemsByDecl, a std function through its identity
// (analysis.StdFunc) among the std index's functions of its owner. Neither
// lookup asks which impl a receiver's kind or an owner's name selects.

// recordedImplItem is the item of the impl function decl at receiver kind
// recv, and the gen that registered it: this gen's own, then, inside a std
// instance, the program's gens it is lowered for, then the other gens of
// the program. A generic receiver's block is registered once per instance,
// so recv picks among decl's items the one registered at it; another gen's
// item is its own mirror of the receiver's declaration (sameOperReceiver).
// Nil when no gen registered decl at recv.
func (g *gen) recordedImplItem(decl ast.Node, block *ast.ImplBlock, recv kind) (*gen, *implItem) {
	if isNilNode(decl) {
		return nil, nil
	}
	named := recv.tag == tagNamed && recv.def != nil && recv.def.decl != nil
	in := func(og *gen) *implItem {
		if og == nil {
			return nil
		}
		for _, it := range og.implItemsByDecl[decl] {
			if it.impl == nil || block != nil && (it.impl.decl == nil || !sameImplBlock(it.impl.decl, block)) {
				continue
			}
			if it.impl.recv == recv || og != g && sameOperReceiver(it.impl.recv, recv, named) {
				return it
			}
		}
		return nil
	}
	for _, og := range g.recordGens() {
		if it := in(og); it != nil {
			return og, it
		}
	}
	return nil, nil
}

// recordGens is the gens a recorded function's item is looked for in, in
// order: this gen, then, inside a std instance, the program's gens it is
// lowered for, then the program's other gens.
func (g *gen) recordGens() []*gen {
	out := []*gen{g}
	var others []*gen
	if g.stdModule != "" && g.stdInsts != nil {
		others = append(others, g.stdInsts.program...)
	}
	if g.reg != nil {
		others = append(others, g.reg.gens...)
	}
	for _, og := range others {
		if og != nil && og != g {
			out = append(out, og)
		}
	}
	return out
}

// recordedOwnerItem is the item of decl, of block when it is not nil, when
// the call t passes no operand of its receiver: an owner function (a
// block's function that takes no receiver, held once in its owner's def),
// a function of a block on a non-generic type, or, for a block on a
// generic type this gen declares, the instance the checker instantiated
// the call at (templateCallInstance). Nil when no gen registered decl, or
// another gen holds it at a generic receiver's instances.
func (g *gen) recordedOwnerItem(t *ast.Call, decl ast.Node, block *ast.ImplBlock) (*gen, *implItem) {
	for _, og := range g.recordGens() {
		var filed []*implItem
		for _, it := range og.implItemsByDecl[decl] {
			if it.impl != nil && (block == nil || it.impl.decl != nil && sameImplBlock(it.impl.decl, block)) {
				filed = append(filed, it)
			}
		}
		if len(filed) == 0 {
			continue
		}
		it := filed[0]
		if def := it.impl.recv.def; it.impl.owner == "" && def != nil && def.genericOf != nil {
			if og != g {
				return nil, nil
			}
			k, ok := g.templateCallInstance(t, def.genericOf, it.name)
			if !ok {
				return nil, nil
			}
			return g.recordedImplItem(decl, block, k)
		}
		if len(filed) != 1 {
			return nil, nil
		}
		return og, it
	}
	return nil, nil
}

// recordedCallPlan is the plan of the qualified call t from the function
// its record names (analysis.Callee.Decl), found by that declaration
// rather than by a spelling. A program's function, or a std module's
// lowered with this gen, is the item a gen registered for the declaration
// it lowers (recordedImplItem): its `fn`, a Go-bound `host fn`'s shell, or
// for a default the record's block (Callee.Impl) inherits, the interface's
// function; at the receiver an operand of the call is, else, with no
// operand of its receiver, the owner function or the instance the checker
// instantiated the call at (recordedOwnerItem). A std function is the one
// of its identity (stdFuncByID). key names the call (`Owner.method`). Nil
// for a call the record leaves to dispatch where it runs
// (CalleeInterface), one with no record, and one whose function no gen
// registered where the call reaches it; the routes by name plan those.
func (bl *irScalarBuilder) recordedCallPlan(t *ast.Call, args irQualArgs, key string) *irQualPlan {
	if !args.ok {
		return nil
	}
	c := bl.g.calleeOf(t)
	switch c.Kind {
	case analysis.CalleeFunction, analysis.CalleeHost, analysis.CalleeImpl:
	default:
		return nil
	}
	decl := c.Decl
	var block *ast.ImplBlock
	switch d := decl.(type) {
	case *ast.ExternFunc:
		// A Go-bound `host fn` is lowered as its shell.
		if fd, ok := hostShellIfAny(d); ok {
			decl = fd
		}
	case *ast.InterfaceMethod:
		// A default the block inherits: that block's item.
		b, ok := c.Impl.(*ast.ImplBlock)
		if !ok {
			return nil
		}
		block = b
	}
	if !isNilNode(decl) {
		for _, k := range args.kinds {
			if og, it := bl.g.recordedImplItem(decl, block, k); it != nil {
				if p := bl.recordedItemPlan(t, args, og, it, key); p != nil {
					return p
				}
			}
		}
		if og, it := bl.g.recordedOwnerItem(t, decl, block); it != nil {
			if p := bl.recordedItemPlan(t, args, og, it, key); p != nil {
				return p
			}
		}
		if fd, ok := decl.(*ast.FuncDef); ok {
			if p := bl.recordedWithheldPlan(t, args, fd, key); p != nil {
				return p
			}
		}
	}
	if f := bl.g.stdFuncByID(c.Std); f != nil && block == nil {
		if bl.g.stdModule != "" && f.pkg == bl.g.pkg && bl.g.leavesDefaults(t, len(f.params)) {
			// A std module's call of its own function omitting a default.
			return bl.stdSiblingShortPlan(t, args, f)
		}
		if p := bl.stdFuncPlan(t, args, f); p != nil {
			return p
		}
		return bl.shadowedIfacePlan(t, args, f)
	}
	return nil
}

// recordedWithheldPlan is the call t of fd, a function its block withheld
// for each call to instantiate (implDef.withheldMember: one with type
// parameters of its own, or an expansive one): the instance this gen's
// block builds for the call (genericMethodItem), the block found as the
// one that declares fd, at the receiver an operand is or among the owner
// functions; or the instance another file's block builds, the block found
// in that file's index by fd (siblingSitePlan).
func (bl *irScalarBuilder) recordedWithheldPlan(t *ast.Call, args irQualArgs, fd *ast.FuncDef, key string) *irQualPlan {
	g := bl.g
	instance := func(d *implDef) *irQualPlan {
		if !d.lowerable || !blockWrites(d.decl, fd) {
			return nil
		}
		if _, withheld := d.withheldMember(fd.Name); !withheld {
			return nil
		}
		if it := bl.genericMethodItem(t, d, fd.Name); it != nil {
			return bl.implItemPlan(t, args, it, key)
		}
		return nil
	}
	for _, k := range args.kinds {
		for _, d := range g.implsOf(k) {
			if d.recv != k {
				continue
			}
			if p := instance(d); p != nil {
				return p
			}
		}
		if k.tag != tagNamed || k.def == nil || k.def.decl == nil || k.def.genericOf != nil || k.def.instOrigin != nil ||
			g.files == nil || g.fileUnit < 0 || g.reg == nil {
			continue
		}
		sites := g.files.implMembers[implMemberKey{recv: k.def.decl, method: fd.Name}]
		for i := range sites {
			if sites[i].withheld != nil && sites[i].unit != g.fileUnit && blockWrites(sites[i].block, fd) {
				return bl.siblingSitePlan(t, args, &sites[i], k.def.nomi, fd.Name)
			}
		}
	}
	for _, defs := range g.ownerImpls {
		for _, d := range defs {
			if p := instance(d); p != nil {
				return p
			}
		}
	}
	return nil
}

// recordedItemPlan is the call t of it, a function og registered: this
// gen's own item (implItemPlan), else the site another file's index holds
// for it, an impl's function (siblingSitePlan) or an owner function
// (siblingOwnerPlanFor). Another gen's item of a generic receiver's
// instance declines: recordedImplItem matches that gen's instances by the
// receiver's declaration alone, and the routes over the declaring gen's
// instances answer it.
func (bl *irScalarBuilder) recordedItemPlan(t *ast.Call, args irQualArgs, og *gen, it *implItem, key string) *irQualPlan {
	g := bl.g
	if og == g {
		return bl.implItemPlan(t, args, it, key)
	}
	if g.files == nil || g.fileUnit < 0 || g.reg == nil || it.impl == nil {
		return nil
	}
	if it.impl.owner != "" {
		for k, sites := range g.files.ownerMembers {
			if k.method != it.name {
				continue
			}
			for _, s := range sites {
				if s.item == it && s.unit != g.fileUnit {
					return bl.siblingOwnerPlanFor(t, args, k.recv, it.impl.owner, it.name)
				}
			}
		}
		return nil
	}
	def := it.impl.recv.def
	if def == nil || def.decl == nil {
		// An impl another file writes for a receiver no file declares
		// (`impl Multiply<Shares, Decimal> for Decimal`), whose kind is
		// one process-wide: called by the symbol that file interned.
		return bl.stdRecvItemPlan(t, args, og, it.impl, key, it.name)
	}
	if def.genericOf != nil || def.instOrigin != nil {
		return nil
	}
	sites := g.files.implMembers[implMemberKey{recv: def.decl, method: it.name}]
	for i := range sites {
		if sites[i].item == it && sites[i].unit != g.fileUnit {
			return bl.siblingSitePlan(t, args, &sites[i], def.nomi, it.name)
		}
	}
	return nil
}

// itemKinds are it's parameter and result kinds as this gen names them:
// it's own for an item og is this gen, else each imported (importKind).
// ok is false when one has no kind here.
func (g *gen) itemKinds(og *gen, it *implItem) (params []kind, result kind, ok bool) {
	if og == g {
		return it.params, it.result, true
	}
	params = make([]kind, len(it.params))
	for i, p := range it.params {
		ip, ok := g.importKind(p)
		if !ok {
			return nil, kindInvalid, false
		}
		params[i] = ip
	}
	result, ok = g.importKind(it.result)
	if !ok {
		return nil, kindInvalid, false
	}
	return params, result, true
}

// recordedOperatorImpl is the function the checker recorded for the
// operator t (analysis.OperatorUse.Impl.Method), a binary operator or a
// prefix `~~~`, whose operand implementing it (the left one of two) is of
// kind lk: a program's impl item and its gen, or a std function. recorded
// is false when the record names no impl: an operator over a primitive
// the checker leaves unrecorded, one over a type parameter (resolved at
// each instance's kind) or over interface values, and one the builder
// wrote itself.
func (bl *irScalarBuilder) recordedOperatorImpl(t ast.Node, lk kind) (og *gen, it *implItem, f *stdFunc, recorded bool) {
	use := bl.g.operatorUse(t)
	if use == nil || use.Form != analysis.OperatorByImpl || use.Impl == nil || isNilNode(use.Impl.Method) {
		return nil, nil, nil, false
	}
	if fd, ok := use.Impl.Method.(*ast.FuncDef); ok {
		if og, it := bl.g.recordedImplItem(fd, nil, lk); it != nil {
			return og, it, nil, true
		}
	}
	return nil, nil, bl.g.stdFuncByID(bl.g.srcFA().StdFuncOf(use.Impl.Method)), true
}
