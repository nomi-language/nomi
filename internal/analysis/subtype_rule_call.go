package analysis

import (
	"sort"

	"github.com/nomi-language/nomi/internal/ast"
)

// A call of a subtype's rule (spec §4 *Narrowing*). When a subtype's rule
// is a function's name, `subtype Email String when email?`, a call of
// that function on a binding, `email?(s)`, is the check `Email.option_from`
// makes of S's own rule, so where it is true the binding is every subtype
// of its base whose rule is that function and whose parents its type
// already gives it (ruleCallFacts). The function is the one the call's
// callee names by its declaration (calleeDeclSymbol), whatever the call
// spells it as, and a subtype's rule is the function its `when` names in
// the file that declares it (ruleFunction). Nothing reads a rule's body: a
// lambda rule written out again, and a function that calls the rule, prove
// nothing.
//
// A subtype the file imports by name may be proved here and named nowhere
// else, and the import is then what lets the call prove it. So an import of
// a subtype whose rule is a function's name, when no text names it, is held
// (RuleImport) until the file is checked, and is used when a call proved
// the subtype through it (settleRuleImports).

// RuleImport is an import by name of a subtype whose rule is a function's
// name, which no text of the importing file uses.
type RuleImport struct {
	UnusedImport
	// Unused is whether the checker found that no call of the rule proved
	// the subtype through this import. Until the file is checked the import
	// counts as used.
	Unused bool
}

// settleRuleImports decides each of the file's RuleImports by the calls the
// checker read, and reports the unused ones.
func (c *checker) settleRuleImports() {
	for _, ri := range c.fa.RuleImports {
		ri.Unused = !c.ruleImportsUsed[ri.ruled]
		if ri.Unused {
			c.errors = append(c.errors, unusedImportError(ri.UnusedImport))
		}
	}
}

// ruledSubtype is a subtype a function is the rule of, and the imports by
// which the file being checked names it, none when the file that declares
// the function or the checked file itself declares it.
type ruledSubtype struct {
	st  *DistinctType
	via []*Symbol
}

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
	for _, ruled := range c.subtypesRuledBy(fn) {
		inst := c.subtypeAt(ruled.st, SubtypeBase(t))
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
			for _, via := range ruled.via {
				if c.ruleImportsUsed == nil {
					c.ruleImportsUsed = map[*Symbol]bool{}
				}
				c.ruleImportsUsed[via] = true
			}
		}
	}
	return facts
}

// subtypesRuledBy is the subtypes whose rule is the function fn, among
// those the file being checked can name without a module (its own and the
// ones it imports) and those the file that declares fn declares, in the
// order of their names. The second need no import, so they are read first.
func (c *checker) subtypesRuledBy(fn *Symbol) []ruledSubtype {
	var out []ruledSubtype
	scan := func(fa *FileAnalysis) {
		if fa == nil || fa.ModuleScope == nil {
			return
		}
		for _, s := range fa.ModuleScope.Symbols {
			dt := subtypeOf(resolveRef(s).Type)
			if dt == nil || dt.Intersection || dt.Rule == "" {
				continue
			}
			imported := fa == c.fa && s.Resolved != nil
			known := false
			for i, o := range out {
				if sameNominalIdentity(o.st.Origin, o.st.Name, dt.Origin, dt.Name) {
					known = true
					if imported && len(o.via) > 0 {
						// Imported under two names, it is proved through both.
						out[i].via = append(o.via, s)
					}
				}
			}
			if rule := c.ruleFunction(dt); !known && rule != nil && rule.Node == fn.Node {
				ruled := ruledSubtype{st: dt}
				if imported {
					ruled.via = []*Symbol{s}
				}
				out = append(out, ruled)
			}
		}
	}
	if home := c.fa.declaringFileOf(fn.Node); home != c.fa {
		scan(home)
	}
	scan(c.fa)
	sort.SliceStable(out, func(i, j int) bool {
		a, b := out[i].st, out[j].st
		if a.Name != b.Name {
			return a.Name < b.Name
		}
		return a.Origin < b.Origin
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
	module, name := ruleName(decl.Node)
	if name == "" {
		return nil
	}
	scope := home.ModuleScope
	if module != "" {
		mod := scope.Lookup(module)
		if mod == nil || mod.Kind != SymbolModule || mod.ModuleScope == nil {
			return nil
		}
		scope = mod.ModuleScope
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

// ruleName is the name the rule of the subtype decl declares is written as,
// with the module it is reached through (`mail.is_email`) or "", and "" for
// a rule that is no name and for a declaration of anything else.
func ruleName(decl ast.Node) (module, name string) {
	td, ok := decl.(*ast.TypeDef)
	if !ok || !td.Subtype {
		return "", ""
	}
	switch r := td.Rule.(type) {
	case *ast.Ident:
		return "", r.Name
	case *ast.FieldAccess:
		if obj, ok := r.Object.(*ast.Ident); ok && r.Field != nil {
			return obj.Name, r.Field.Name
		}
	}
	return "", ""
}
