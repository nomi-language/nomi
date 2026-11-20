package irbuild

import (
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// An interface named through a WHOLE-FILE import's qualifier
// (`store.Store`, `impl other.Shape for Sq`), and the keys the impls of an
// interface are filed under.
//
// A type named through a qualifier needs nothing here: an annotation that
// spells `lib.Plain` has the type the checker recorded for it, which typeOf
// projects to the def the bare imported `Plain` reaches. An interface is not
// a type mirror: `foreignOwner`'s rule is that a type lookup never comes back
// holding an interface, since a type mirror's layout and tags mean nothing
// for one. It resolves instead, by the interface the checker recorded, to the
// interface mirror the bare imported name reaches (foreignIface), so
// `db: sql.Conn` and `db: Conn` are one existential.

// qualifiedModuleIface is qualifiedStdIface for a program module's
// interface an impl header names through its qualifier (`impl other.Shape
// for Sq`): this gen's def of the interface the checker recorded for the
// header (solvedIface), so a file's own interface of the same name does not
// shadow it. It answers for a program's own modules and for the std modules
// lowered with the program (programStdModules), which the registry holds.
// A generic header (`impl other.Scale<Int> for Sq`) is the interface
// template's to instantiate.
func (g *gen) qualifiedModuleIface(te ast.TypeExpr) (*ifaceDef, bool) {
	qt, isQualified := te.(*ast.QualifiedType)
	if !isQualified || ast.IsPublic(qt.Module) {
		return nil, false
	}
	if _, simple := qt.Member.(*ast.SimpleType); !simple {
		return nil, false
	}
	rec, _ := g.recordedTypeExpr(te)
	it, isIface := analysis.ResolveClosed(rec).(*analysis.InterfaceType)
	if !isIface {
		return nil, false
	}
	return g.solvedIface(it.Origin, it.Name)
}

// moduleQualifiedIfaceOwner reports whether n, the owner of a reference
// `<qualifier>.<Name>.member`, names an interface a program module exports,
// through a qualifier this body does not bind as a value: by the
// declaration the checker resolved `Name` to.
func (bl *irScalarBuilder) moduleQualifiedIfaceOwner(n ast.Node) bool {
	fa, isFA := n.(*ast.FieldAccess)
	if !isFA || fa.Field == nil {
		return false
	}
	q, isIdent := ast.QualifierIdent(fa.Object)
	if !isIdent || bl.namesLocal(q) {
		return false
	}
	o := bl.g.ownerOfSymbol(bl.g.checkedRef(fa.Field.Line, fa.Field.Col))
	return o != nil && o.isIface
}

// ifaceKey is the key the impls of the interface the file whose analyzer
// origin is origin declares as name are filed under in implsByIface and
// instImpls, and the one every lookup of them reads: the interface's
// identity, (declaring file, name). It is the same in every gen, so two
// interfaces of one name (two files' `Show`, a file's own `ToJson` and
// std's) are two keys, and a gen reads another gen's impls under the key
// that gen files them under. Every key comes from here: implsKey for a def
// this gen holds, stdIfaceImplKey for a std interface the builder names,
// implIfaceKey for an impl block's header.
func ifaceKey(origin, name string) string {
	return origin + "." + name
}

// implsKey is ifaceKey for d, this gen's def of an interface: a local
// declaration, a sibling file's mirror, a std module's interface or an
// instance of any of them, which shares its template's key.
func (g *gen) implsKey(d *ifaceDef) string {
	if d == nil {
		return ""
	}
	return ifaceKey(g.ifaceOrigin(d), d.nomi)
}

// ifaceOrigin is the analyzer origin of the file that declares d.
func (g *gen) ifaceOrigin(d *ifaceDef) string {
	switch {
	case d.universal:
		return structIfaceModule
	case d.foreign != "":
		return d.foreign
	}
	if std := g.stdIfaceType(d); !std.IsZero() {
		return std.Module
	}
	if g.fa == nil {
		return analysis.OriginUnresolved
	}
	return g.fa.Origin
}

// stdIfaceImplKey is ifaceKey for std interface iface.
func stdIfaceImplKey(iface analysis.StdType) string {
	return ifaceKey(iface.Module, iface.Name)
}

// implIfaceKey is the key impl block d, whose header is te and names name,
// is filed under (ifaceKey): its interface's def's, or, for an interface
// the builder holds no def of (std's generic `Iter` in a std module), the
// one the checker binds the header to. A derived Debug in a std module
// that imports no `Debug` is std's by construction, as resolveImplDef says.
func (g *gen) implIfaceKey(d *implDef, te ast.TypeExpr, name string) string {
	for _, def := range []*ifaceDef{d.iface, d.stdIface} {
		if def != nil {
			return g.implsKey(def)
		}
	}
	if it := g.headerIface(te); it != nil {
		return ifaceKey(it.Origin, it.Name)
	}
	if d.synth && name == "Debug" {
		return g.implsKey(g.stdDebugDef())
	}
	return ifaceKey(analysis.OriginUnresolved, name)
}

// headerIface is the interface te, an impl header or a call's owner, names
// in this file, or nil: the declaration the checker resolved it to, or for
// one the front end or the builder wrote (a `derive`'s header), whose
// position holds no reference to an interface, the declaration its name
// has in this file's scope, through its qualifier's when it has one.
func (g *gen) headerIface(te ast.TypeExpr) *analysis.InterfaceType {
	if g.fa == nil || te == nil {
		return nil
	}
	scope := g.fa.ModuleScope
	if q, qualified := te.(*ast.QualifiedType); qualified {
		scope = scopeOfRef(g.fa, refAt(g.fa, &ast.Ident{Line: q.ModuleLine, Col: q.ModuleCol}), q.Module)
		te = q.Member
	}
	var name string
	var line, col int
	switch h := te.(type) {
	case *ast.SimpleType:
		name, line, col = h.Name, h.Line, h.Col
	case *ast.GenericType:
		name, line, col = h.Name, h.Line, h.Col
	default:
		return nil
	}
	sym := resolveSymbol(g.fa.References[analysis.Pos{Line: line, Col: col}])
	if sym == nil || sym.Kind != analysis.SymbolInterface {
		sym = resolvedScopeSymbol(scope, name)
	}
	if sym == nil {
		return nil
	}
	it, _ := sym.Type.(*analysis.InterfaceType)
	return it
}

// moduleQualifiedIfaceNamed is this gen's def of the interface a program
// module (or a std module lowered with the program) exports as
// `<qualifier>.<Name>`, reached from the two segments of a call's owner
// (`storage.Store`, of `storage.Store.exists(s, "x")`). The def is registered in g.ifaces under the dotted spelling, so the
// type-qualified route (ifaceNamed) reaches the one mirror the bare imported
// name reaches, defaults and all.
func (g *gen) moduleQualifiedIfaceNamed(qualifier, name string) (*ifaceDef, bool) {
	if g.reg == nil || g.fa == nil || g.fileUnit < 0 {
		return nil, false
	}
	scope := g.moduleScope(qualifier)
	if scope == nil {
		return nil, false
	}
	o := g.ownerOfSymbol(resolvedScopeSymbol(scope, name))
	if o == nil || !o.isIface {
		return nil, false
	}
	d := g.mirrorIface(o)
	if _, taken := g.ifaces[qualifier+"."+name]; !taken && g.visibleBlockModule(qualifier) == nil {
		g.ifaces[qualifier+"."+name] = d
	}
	return d, true
}

// qualifiedTypeParts splits an *ast.QualifiedType into a qualifier and a plain
// member name, declining anything else.
//
// One place, because typeOf and typeRefusal must agree about which spellings
// are resolvable at all — the property
// TestSigReason_NamesAReasonForExactlyWhatTypeOfRefuses pins.
func qualifiedTypeParts(t *ast.QualifiedType) (qualifier, name string, ok bool) {
	if t == nil || t.Member == nil {
		return "", "", false
	}
	st, simple := t.Member.(*ast.SimpleType)
	if !simple {
		return "", "", false
	}
	if mod, rest, dotted := strings.Cut(t.Module, "."); dotted && !ast.IsPublic(mod) {
		// A literal's prefix splits at its last segment
		// (`json.Json.ShapeError{...}` has the qualifier `json.Json`):
		// the module is the first, and the rest is the dotted name its
		// scope binds (`Json.ShapeError`).
		return mod, rest + "." + st.Name, true
	}
	return t.Module, st.Name, true
}
