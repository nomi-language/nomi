package irbuild

import (
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// callDefaults follows fillParamDefaults: explicit values are already evaluated,
// then defaults see module functions and earlier parameters, never caller locals.
// Module value references remain outside this retained path.
func (bl *irScalarBuilder) callDefaults(sig *fnSig, args []ir.Temp) bool {
	return bl.callDefaultsThrough(sig, args, len(args))
}

// callDefaultsThrough is callDefaults over the first n parameters only: a
// partial application's open slot needs its own default and the defaults
// before it, whatever the slots after it hold.
func (bl *irScalarBuilder) callDefaultsThrough(sig *fnSig, args []ir.Temp, n int) bool {
	if len(sig.decl.Params) != len(args) || n > len(args) {
		return false
	}
	bound, kinds, parent, defaults := bl.bound, bl.boundK, bl.parent, bl.defaultScope
	scopes := bl.g.scopes
	bl.bound, bl.boundK = map[string]ir.Temp{}, map[string]kind{}
	bl.parent, bl.defaultScope = nil, true
	bl.g.scopes = []map[string]local{scopes[0], {}}
	defer func() {
		bl.bound, bl.boundK, bl.parent, bl.defaultScope = bound, kinds, parent, defaults
		bl.g.scopes = scopes
	}()
	if inst := sig.instance; inst != nil {
		// A generic callee's default is lowered at the instance's type
		// arguments: `f: (T) -> T = fn y -> y` takes its parameter type from T.
		bl.g.pushMonoSubst(inst.tpl, inst.args)
		defer bl.g.popMonoSubst()
	}
	for i, p := range sig.decl.Params[:n] {
		if args[i] == ir.NoTemp {
			if p.Default == nil {
				return false
			}
			var src ir.Temp
			var k kind
			var ok bool
			if o, iface := bl.g.ifaceParamDefault(p.Default); iface {
				// An interface function's default, in a frame binding its
				// type parameters; another file's has that file's names
				// (ifaceslotdefault.go).
				frame, bound := sig.ifaceFrame, len(sig.ifaceFrame) > 0 || !ifaceDefaultGeneric(o)
				switch {
				case !bound:
					return false
				case o.unit != bl.g.fileUnit:
					src, k, ok = bl.ifaceSlotDefault(o, p, sig.params, frame, args, i)
				default:
					src, k, ok = bl.ifaceDefaultHere(p, frame, sig.params[i])
				}
			} else {
				src, k, _, ok = bl.lowerWant(p.Default, sig.params[i])
			}
			// k is a lowered value's kind (lowerExact holds it to the value
			// domain) equal to a parameter's, which no untyped literal is.
			if !ok || k != sig.params[i] {
				return false
			}
			args[i] = src
		}
		if p.Destructure == nil && !ast.IsDiscardName(p.Name) {
			bl.bound[p.Name], bl.boundK[p.Name] = args[i], sig.params[i]
		}
		if p.Destructure != nil && slices.Contains(args[i+1:n], ir.NoTemp) && !bl.bindParamPattern(p.Destructure, args[i], sig.params[i]) {
			return false
		}
	}
	return true
}

// bindParamPattern binds the names destructuring parameter pattern pat
// introduces from its argument arg, as the callee's prologue binds them for
// its body, so a later parameter's default may read them
// (`fn area((w, h): (Int, Int), scale: Int = w)`). The pattern is
// irrefutable, so its mismatch edge is a NoMatch no value reaches.
func (bl *irScalarBuilder) bindParamPattern(pat ast.Node, arg ir.Temp, k kind) bool {
	if !irHeldValue(bl.f, arg, bl.sides) {
		c := ir.NewCopy(bl.g.irNodePos(pat), bl.f.NewTemp(), arg)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: k, copy: irCopyHold})
		arg = c.Dst()
	}
	pos := bl.g.irNodePos(pat)
	cont := bl.f.NewBlock(pos, "parameter destructured")
	nomatch := bl.f.NewBlock(pos, "pattern mismatch")
	nomatch.Append(ir.NewNoMatch(pos))
	nomatch.SetTerm(ir.NewJump(pos, cont.ID()))
	if !bl.patternValueTest(pat, arg, k, cont, nomatch) {
		bl.g.dc.atPattern(pat, "a destructuring parameter before a defaulted one, outside the retained case tests: "+k.nomi())
		return false
	}
	bl.b = cont
	return true
}
