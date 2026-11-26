package analysis

import (
	"sort"

	"github.com/nomi-language/nomi/internal/ast"
)

// A call of a subtype's rule (spec §4 *Narrowing*). When a subtype's rule
// is a function's name, `subtype Email String when is_email`, a call of
// that function on a binding, `is_email(s)`, is the check `Email.try_from`
// makes of S's own rule, so where it is true the binding is every subtype
// of its base whose rule is that function and whose parents its type
// already gives it (ruleCallFacts). The function is the one the call's
// callee names by its declaration (calleeDeclSymbol), whatever the call
// spells it as, and a subtype's rule is the function its `when` names in
// the file that declares it (ruleFunction). Nothing reads a rule's body: a
// lambda rule written out again, and a function that calls the rule, prove
// nothing.

// ruleCallFacts is what `f(arg)`, with f the callee funcNode, proves where
// it is true: that the binding arg reads is each subtype f is the rule of
// (subtypesRuledBy), at its base's type arguments, when the binding's type
// is each of that subtype's parents already. Nil for a callee that is no
// declared function, an argument that is no binding, and a function that
// is no subtype's rule.
func (c *checker) ruleCallFacts(funcNode, arg ast.Node) []subtypeFact {
	sym := c.narrowableBinding(arg)
	if sym == nil || c.fa == nil {
		return nil
	}
	fn := c.fa.calleeDeclSymbol(funcNode)
	if fn == nil || fn.Kind != SymbolFunction || fn.Node == nil {
		return nil
	}
	t := resolveTypeVar(c.bindingType(sym))
	if t == nil {
		return nil
	}
	var facts []subtypeFact
	for _, st := range c.subtypesRuledBy(fn) {
		inst := c.subtypeAt(st, SubtypeBase(t))
		if inst == nil {
			continue
		}
		proven := true
		for _, p := range SubtypeParents(inst) {
			if subtypeOf(p) != nil && !TypesIdentical(t, p) && !subtypeWidensTo(t, p) {
				proven = false
				break
			}
		}
		if proven {
			facts = mergeSubtypeFacts(facts, []subtypeFact{{sym: sym, is: inst}})
		}
	}
	return facts
}

// subtypesRuledBy is the subtypes whose rule is the function fn, among
// those the file being checked can name without a module (its own and the
// ones it imports) and those the file that declares fn declares, in the
// order of their names.
func (c *checker) subtypesRuledBy(fn *Symbol) []*DistinctType {
	var out []*DistinctType
	scan := func(fa *FileAnalysis) {
		if fa == nil || fa.ModuleScope == nil {
			return
		}
		for _, s := range fa.ModuleScope.Symbols {
			dt := subtypeOf(resolveRef(s).Type)
			if dt == nil || dt.Intersection || dt.Rule == "" {
				continue
			}
			known := false
			for _, o := range out {
				known = known || sameNominalIdentity(o.Origin, o.Name, dt.Origin, dt.Name)
			}
			if rule := c.ruleFunction(dt); !known && rule != nil && rule.Node == fn.Node {
				out = append(out, dt)
			}
		}
	}
	scan(c.fa)
	if home := c.fa.declaringFileOf(fn.Node); home != c.fa {
		scan(home)
	}
	sort.SliceStable(out, func(i, j int) bool {
		if out[i].Name != out[j].Name {
			return out[i].Name < out[j].Name
		}
		return out[i].Origin < out[j].Origin
	})
	return out
}

// ruleFunction is the function the subtype dt's rule names, `is_email` or
// `mail.is_email`, resolved in the scope of the file that declares dt, or
// nil for a rule that is a lambda or names no declared function.
func (c *checker) ruleFunction(dt *DistinctType) *Symbol {
	home := c.fa.fileOfOrigin(dt.Origin)
	if home == nil || home.ModuleScope == nil {
		return nil
	}
	decl := home.ModuleScope.LookupLocal(dt.Name)
	if decl == nil {
		return nil
	}
	td, ok := decl.Node.(*ast.TypeDef)
	if !ok || !td.Subtype {
		return nil
	}
	scope := home.ModuleScope
	var name string
	switch r := td.Rule.(type) {
	case *ast.Ident:
		name = r.Name
	case *ast.FieldAccess:
		obj, ok := r.Object.(*ast.Ident)
		if !ok || r.Field == nil {
			return nil
		}
		mod := scope.Lookup(obj.Name)
		if mod == nil || mod.Kind != SymbolModule || mod.ModuleScope == nil {
			return nil
		}
		scope, name = mod.ModuleScope, r.Field.Name
	default:
		return nil
	}
	sym := scope.Lookup(name)
	if sym == nil {
		return nil
	}
	if sym = resolveRef(sym); sym.Kind != SymbolFunction {
		return nil
	}
	return sym
}
