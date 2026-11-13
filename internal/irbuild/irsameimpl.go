package irbuild

import "github.com/nomi-language/nomi/internal/ast"

// sameImplPlan follows native bare-call resolution only after file functions
// have had their opportunity. Ambiguous interface requirements keep the native
// diagnostic instead of being silently selected by retention.
// sameImplName reports whether a bare call to name may resolve to the
// enclosing impl block's own item: nothing at module scope binds the name, or
// what binds it is the block's interface's own default (`shout(value)` in
// `Formatted`'s `banner`, which the analyzer scopes as Formatted's).
func (bl *irScalarBuilder) sameImplName(id *ast.Ident) bool {
	name := id.Name
	sym := resolvedBareSymbolAt(bl.g.srcFA(), id)
	if sym == nil {
		return true
	}
	d := bl.g.implBlock
	return d != nil && d.iface != nil && d.iface.decl != nil && sym.OwningInterface != "" &&
		sym.OwningInterface == d.iface.decl.Name && d.iface.methods[name] != nil
}

func (bl *irScalarBuilder) sameImplPlan(t *ast.Call, name string) *irQualPlan {
	d := bl.g.implBlock
	if d == nil || !d.lowerable {
		return nil
	}
	if d.iface != nil && d.iface.methods[name] != nil && bl.g.rivalRequirementOwner(d, name) != "" {
		return nil
	}
	it := bl.sameImplItem(t, d, name)
	if it == nil {
		// A bare call from a function built for one instance of a generic
		// owner to an owner function of the same block (ownerimpl.go).
		if od := bl.g.ownerImplOf(d.decl); od != nil && od != d {
			d, it = od, bl.sameImplItem(t, od, name)
		}
	}
	if it == nil || !it.lowerable || irImplSource(it) == nil {
		return nil
	}
	return &irQualPlan{token: it, name: d.ownerName() + "." + name, result: it.result}
}

// sameImplItem is block d's function name for the bare call t: its item, or
// a member d withheld because it has type parameters of its own,
// instantiated at the ones the checker gave t (genericMethodItem), as the
// type-qualified call `Owner.name(...)` reaches it. A function that
// redeclares the block's parameter (`fn has<K>` in `impl Tree<K>`) is such
// a member of the owner def.
func (bl *irScalarBuilder) sameImplItem(t *ast.Call, d *implDef, name string) *implItem {
	if it := d.items[name]; it != nil {
		return it
	}
	return bl.genericMethodItem(t, d, name)
}
