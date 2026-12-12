package irbuild

// A wrapping distinct is a value the retained grammar admits, in both
// directions: built with `ir.Make` and read with `ir.Proj`'s `ProjInner`.
//
// No new instruction class is needed. `ProjInner` is how a
// destructuring parameter's names are read, and `internal/vm`'s `projValue`
// answers `ProjInner` off a distinct's record; `ir.Make` builds one.
//
// # One level
//
// Destructuring reads one level: for `type A Int` and `type B A`, `B(a) = b`
// binds an `A` and not an Int.
//
// A MARKER IS NOT A CONSTRUCTION. `type Expired` has no inner at all —
// `d.inner` is `kindInvalid`, which `irRetainedMarker` reads as "no storage", so it
// is an `ir.Const` (`markerValue`, `ir.NewMarker`).
//
// # What the node carries, and the name it carries it under
//
// `ir.Make.Typ()` is a `*ir.Symbol` interned on the `*typeDef` POINTER, which
// is this package's identity for one declared type and is module-distinct by
// construction. The NAME on that symbol is display-only by `ir.Type`'s and
// `ir.Symbol`'s own rule — but a VM that builds a distinct has to put SOMETHING
// in its type name, and impl dispatch keys on it. A bare name is a silent
// wrong answer rather than a cosmetic one: every impl lookup misses. See
// irdistinct_identity_test.go.

import (
	"path/filepath"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irWrappingDistinct reports whether d is a distinct type WRAPPING one of the
// four scalars: `type Meters Int`, `pub opaque type Duration Int`.
//
// A MARKER IS EXCLUDED and so is a distinct over anything else — see the file
// header on both. `lowerable` is asked because an unlowerable declaration has
// no representation on either side; `foreign` is not asked, because a
// mirror's `*typeDef` is a different pointer for the same Nomi type and
// therefore a different `ir.Symbol`, which is the identity question
// irdistinct_identity_test.go asks rather than this predicate.
func irWrappingDistinct(d *typeDef) bool {
	return d != nil && d.isDistinct && d.lowerable && irScalarLeafKind(d.inner)
}

// irCompositeDistinct reports whether d is a distinct over a tuple, a list
// or map of retained values, a function, or a declared type the VM carries:
// `type Coord (Int, Int)`, `type Headers Map<String, String>`, `type
// Callback (String) -> String`, `type Wrapped Option<Int>`. The VM holds one
// as a distinct record over its inner value, which `ir.Make`'s MakeDistinct
// builds and `ProjInner` reads, as for a scalar inner in a boxed position.
func irCompositeDistinct(d *typeDef) bool {
	return irCompositeDistinctIn(d, nil)
}

// irCompositeDistinctIn is irCompositeDistinct inside a walk that is already
// deciding the types on outer, as irRetainedStructKindIn is for a struct.
func irCompositeDistinctIn(d *typeDef, outer []*typeDef) bool {
	if d == nil || !d.isDistinct || !d.lowerable || d.rtOpaque {
		return false
	}
	in := d.inner
	if in == kindUnit {
		// `type Done Unit`: the record holds the one Unit value, as a
		// struct field of type Unit does.
		return true
	}
	if in.tag != tagTuple && in.tag != tagMap && in.tag != tagList && in.tag != tagFunc && in.tag != tagNamed {
		return false
	}
	if deciding := append(outer[:len(outer):len(outer)], d); irKindReaches(in, deciding) {
		// `type Link Node` where Node holds an `Option<Link>`: the inner is
		// decided with the walk's stack, co-inductively, as a struct field
		// that reaches its struct back is (irRecursiveFieldKind). The
		// stack-less predicates below would re-enter this one without end.
		return irRecursiveFieldKind(in, deciding)
	}
	return irRetainedTupleKind(in) || (in.tag == tagMap && irRetainedMapKind(in)) ||
		(in.tag == tagList && irRetainedValueKind(in)) ||
		(in.tag == tagFunc && irCallableValueKind(in)) || irNominalInner(in)
}

// irDeclaredDistinct is a `type Name Inner` declaration: a distinct
// irDistinctCoinductive decides. A std host instance (`Vector<Tree>`) carries
// the distinct flag too, for its rt-declared record, but it has no inner
// kind; a walk decides it by its element, as it decides a List.
func irDeclaredDistinct(k kind) bool {
	return k.tag == tagNamed && k.def != nil && k.def.isDistinct && k.def.genHostOf == nil
}

// irDistinctCoinductive decides a distinct reached inside a walk: one the
// walk is already deciding (on outer) is assumed retained, as
// irNominalCoinductive assumes a struct or enum.
func irDistinctCoinductive(k kind, outer []*typeDef) bool {
	for _, o := range outer {
		if o == k.def {
			return true
		}
	}
	return irWrappingDistinct(k.def) || irCompositeDistinctIn(k.def, outer)
}

// irEmbedsValueDistinct reports whether v is an `embeds` of a distinct over
// a value, scalar (`type UserId Int`) or composite (`type Wrapped Circle`):
// the variant is built from the inner value and its pattern binds it.
func irEmbedsValueDistinct(v *variantDef) bool {
	return v != nil && v.kind == "embedded" && v.embeds != nil && !v.embeds.rtOpaque && irDistinctOverValue(v.embeds)
}

// irNominalInner reports whether a distinct's inner is itself a declared
// type the VM carries: a struct, an enum (`type Wrapped Option<Int>`), or
// another distinct (`type Twice Meters`), a std Set or Vector (`type Ids
// Set<Int>`), an rt leaf (`Decimal`, `Byte`, `Bytes`, a host handle such
// as `Regex`), or a task or channel handle (`type Inbox Sender<Request>`).
// The distinct record holds that value as it holds a tuple.
func irNominalInner(in kind) bool {
	if in.tag != tagNamed || in.def == nil {
		return false
	}
	if isDecimalKind(in) || irByteValueKind(in) || irHostHandleKind(in) {
		// An rt leaf the VM holds as one value: `type Money Decimal`, `type
		// Payload Bytes`, `type Pattern Regex`.
		return true
	}
	_, _, isChannel := channelElem(in)
	if _, isTask := taskElem(in); isChannel || isTask {
		// A task or channel handle: `type Inbox Sender<Request>`.
		return irConcHandleKind(in)
	}
	if _, isSet := setElem(in); isSet {
		return irRetainedSetKind(in)
	}
	if _, isVector := vectorElem(in); isVector {
		return irRetainedValueKind(in)
	}
	n := in.def
	return irRetainedStructKind(n) || irRetainedEnumKind(n) || irWrappingDistinct(n) || irCompositeDistinct(n)
}

// irCallableDistinct is a distinct over a function type, `type Callback
// (String) -> String`, whose values are called like the function.
func irCallableDistinct(k kind) bool {
	return k.tag == tagNamed && irCompositeDistinct(k.def) && k.def.inner.tag == tagFunc
}

// irDistinctOverValue is a distinct whose inner value the builder reads and
// writes: a scalar-wrapping one or a composite one.
func irDistinctOverValue(d *typeDef) bool {
	return irWrappingDistinct(d) || irCompositeDistinct(d)
}

// irDistinctOverKind reports whether k is a composite distinct whose inner
// is a map or a list (inner), which a map or list pattern matches through the
// distinct (`Kvs{"a" => v}`, `Stack[a, ..]`, or the bare `[a, ..]`).
func irDistinctOverKind(k kind, inner tag) bool {
	return k.tag == tagNamed && irCompositeDistinct(k.def) && k.def.inner.tag == inner
}

// irDistinctOverStruct reports whether k is a composite distinct whose inner
// is a retained struct, which a struct pattern matches and an update
// updates through the distinct (`Admin{name:, ..}`, `{..admin, name: "x"}`).
func irDistinctOverStruct(k kind) bool {
	return irDistinctOverKind(k, tagNamed) && k.def.inner.def != nil && irRetainedStructKind(k.def.inner.def)
}

// irRetainedLeafKind is the value domain the retained shape admits: the four
// scalars, Infallible, scalar-wrapping distincts and zero-sized distinct
// markers.
//
// SEPARATE FROM `irScalarLeafKind` RATHER THAN A WIDENING OF IT, because the
// two answer different questions and some callers want the narrow one.
// `irArithKind` is defined over the arithmetic DOMAINS and `rt` has a shape
// per operator per domain, so `binary` and `unary` still ask the scalar
// predicate, and `bl.call`'s result asks it.
func irRetainedLeafKind(k kind) bool {
	if irScalarLeafKind(k) || k == kindNever {
		return true
	}
	return k.tag == tagNamed && (irWrappingDistinct(k.def) || irRetainedMarker(k.def))
}

// distinctMake lowers `Meters(5)` — a wrapping distinct's one constructor —
// as an `ir.Make`.
//
// IT RESOLVES THE NAME AND REPORTS NOTHING. The front end checks the call's
// arity and its argument's type, so every check here is a decline and none is
// a reject.
//
// THE TUPLE-FLAT ARM IS NOT REPRODUCED. `Coord(3, 4)` writes a tuple inner
// flat, which is the other legal arity; a tuple inner is not a scalar so
// `irWrappingDistinct` has already declined the declaration.
func (bl *irScalarBuilder) distinctMake(t *ast.Call, ti *ast.TypeIdent) (ir.Temp, kind, bool, bool) {
	d := bl.g.typeDeclDef(bl.g.checkedRef(ti.Line, ti.Col))
	if d == nil {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.distinctMakeAt(t, d)
}

// distinctMakeAt is distinctMake for d, the declaration the callee names.
func (bl *irScalarBuilder) distinctMakeAt(t *ast.Call, d *typeDef) (ir.Temp, kind, bool, bool) {
	var at ast.Node = t
	if bl.pipedFrom != nil && bl.g.checkedExprType(t) == nil {
		// `5 |> Wrap()`: the call is pipe.go's splice, which the checker
		// never saw; the pipe's own type is the construction's.
		at = bl.pipedFrom
	}
	if d = bl.g.distinctInstanceAt(d, at); d == nil {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.distinctMakeOf(t, t.Args, d)
}

// distinctInstanceAt is the distinct a construction at n builds: d itself,
// or for the declaration of a generic distinct (`Tagged`, this file's or a
// mirror of another's), the instance the checker solved for n
// (`Tagged<Int>`, generictype.go and foreigngeneric.go).
func (g *gen) distinctInstanceAt(d *typeDef, n ast.Node) *typeDef {
	if d.genericOf != nil {
		return d
	}
	if dt, ok := analysis.ResolveClosed(g.checkedExprType(n)).(*analysis.DistinctType); !ok || len(dt.TypeArgs) == 0 {
		return d
	}
	k := g.checkedKind(n)
	if k.tag != tagNamed || k.def == nil || k.def.genericOf == nil || !k.def.isDistinct {
		return nil
	}
	return k.def
}

// selfDistinct is the distinct type an interface default is being lowered
// for (gen.defaultSelf), which `self(x)` builds and `self(p)` takes apart, or
// nil outside one.
func (g *gen) selfDistinct() *typeDef {
	ds := g.defaultSelf
	if ds == nil || ds.recv.tag != tagNamed || ds.recv.def == nil || !ds.recv.def.isDistinct {
		return nil
	}
	return ds.recv.def
}

// distinctMakeOf is distinctMake at `at` over args for the declaration d:
// `self(x)` in a default names it through the implementor rather than a
// type name, and the value a subtype's `option_from` builds by the type the
// checker gave it (uncheckedSubtype).
func (bl *irScalarBuilder) distinctMakeOf(at ast.Node, args []ast.Node, d *typeDef) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	found := d != nil
	if found && irCompositeDistinct(d) && namedArgNode(args) == nil {
		return bl.compositeDistinctMake(at, args, d)
	}
	if !found || !irWrappingDistinct(d) || len(args) != 1 {
		return no()
	}
	src, k, pure, ok := bl.lower(args[0])
	if !ok || k != d.inner {
		// The declared inner is what the constructor takes. A mismatch
		// declines.
		return no()
	}
	m := ir.NewMakeDistinct(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(d), src)
	bl.b.Append(m)
	out := named(d)
	bl.side(m.Dst(), irScalarSide{k: out, pureMake: pure})
	return m.Dst(), out, pure, true
}

// compositeDistinctMake lowers `Coord((3, 4))` and `Coord(3, 4)` over a
// tuple inner, and `Headers({...})` over a map inner: the inner value,
// built at the declared inner type, wrapped by MakeDistinct. The named
// literals `Headers{...}` and `Path[...]` reach it through attachedVariant
// as the call of the constructor on the anonymous literal, and an enum
// that embeds a distinct builds it here in each form, a scalar's
// `Session.UserId("alice")` included (variantCallOf). The value is marked
// a pure construction when its inner value has no effect, so widening it
// into a variant forces no copy (effectFree).
func (bl *irScalarBuilder) compositeDistinctMake(at ast.Node, args []ast.Node, d *typeDef) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	var inner ast.Node
	switch {
	case len(args) == 1:
		inner = args[0]
	case len(args) >= 2 && d.inner.tag == tagTuple:
		// `Pair(1, "x")`: the elements of the tuple the distinct wraps.
		inner = tupleOfArgs(at, args)
	default:
		return no()
	}
	src, _, pure, ok := bl.lowerWant(inner, d.inner)
	if !ok {
		return no()
	}
	return bl.distinctWrap(at, src, pure, d)
}

// distinctWrap wraps src, a value of d's inner kind, as a d: the
// MakeDistinct of compositeDistinctMake, and of `Admin{name: "Ada"}`, the
// struct literal the checker typed as the `type` over the struct it builds
// (structMake). pure says src has no effect.
func (bl *irScalarBuilder) distinctWrap(at ast.Node, src ir.Temp, pure bool, d *typeDef) (ir.Temp, kind, bool, bool) {
	m := ir.NewMakeDistinct(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(d), src)
	bl.b.Append(m)
	out := named(d)
	bl.side(m.Dst(), irScalarSide{k: out, pureMake: pure})
	return m.Dst(), out, false, true
}

// tupleOfArgs is the tuple a call at `at` builds from args, its elements:
// `Pair(1, "x")` over `type Pair (Int, String)`, and `Asc(1, 2)` over a
// subtype of a tuple. The checker typed the arguments and no tuple, so the
// tuple is lowered at the kind its position wants (tupleMakeWant).
func tupleOfArgs(at ast.Node, args []ast.Node) *ast.TupleLit {
	line, col := nodePos(at)
	return &ast.TupleLit{Items: args, Line: line, Col: col}
}

// distinctProjection reads the value a wrapping distinct holds, as an
// `ir.Proj` of kind `ProjInner`: a destructuring pattern's or parameter's
// inner binding, and a structural comparison's operands. One level: for
// `type A Int` and `type B A`, `B(a) = b` binds an `A`.
func (bl *irScalarBuilder) distinctProjection(at ast.Node, src ir.Temp, k kind, parenType bool, site string) ir.Temp {
	want := k.def.inner
	p := ir.NewProjInner(bl.g.irNodePos(at), bl.f.NewTemp(), src,
		bl.g.irTypeSym(k.def), irParamShape(want))
	bl.b.Append(p)
	if irProjKindObserved != nil {
		irProjKindObserved(site, p, want)
	}
	bl.side(p.Dst(), irScalarSide{k: want})
	return p.Dst()
}

// irTypeSym interns a declared type as an `ir.Symbol`.
//
// ONE SITE FOR EVERY `*typeDef` SYMBOL IN THIS PACKAGE, and that is a
// requirement rather than tidiness. `ir.Table.Symbol` interns on the token,
// so the FIRST call for a declaration decides the name every later caller
// sees: two sites passing two spellings would make the name depend on which
// node the lowering built first (for `duration.Duration.as_hours`,
// a distinct's pattern interns before its literal does).
//
// CALLED FROM THE BUILDER TOO, which is the one thing `irScalarBuilder` does
// to the gen that is not read-only. Interning is idempotent, so a DISCARDED
// build leaves at most one interned symbol for the type, a table entry
// nothing reads, and `Table.Symbols()` is not a pinned number. Minting into
// the FUNCTION's namespace instead, the way a local's symbol is minted, would
// make two functions' `Duration` two identities.
func (g *gen) irTypeSym(d *typeDef) *ir.Symbol {
	return g.irTypes().Symbol(d, g.irTypeSymName(d))
}

// Shared stdlib enum identities come from their declaring file, so a value
// constructed by one stdlib implementation matches in another file.
// irTypeSymName is the name a declared type's `ir.Symbol` carries: the
// MODULE-QUALIFIED Nomi spelling, which is the one runtime values key on.
//
// A SYMBOL'S IDENTITY IS ITS TOKEN AND ITS NAME IS FOR READING — `ir.Type`
// and `ir.Symbol` both say so — and that stays true. But the VM has to WRITE
// that name into a value: a record carries its type name, impl dispatch,
// `Hash` and `Equal` key on it, and a std distinct is stamped
// `duration.Duration` rather than `Duration`. So the name is also the
// identity as far as runtime values are concerned, and a bare one is a silent
// wrong answer: a value without it misses every impl and `==` falls back to
// structural comparison, with no error. irdistinct_identity_test.go holds
// every identity qualified.
//
// THE QUALIFIER IS THE DECLARING MODULE'S AND NOT THIS GEN'S. A MIRROR — a
// `*typeDef` this gen synthesized for another file's declaration, `foreign`
// non-empty — would otherwise be stamped with the module doing the importing,
// which is two names for one Nomi type and is the shape `mintTypeIDs` skips a
// mirror to avoid. `hasTID` answers from the OWNER's table for the same reason.
//
// NOT `qualifiedNomiName` UNCHANGED, because that function reads `g.nomiPath`
// and has no mirror arm; its own callers only ever ask about a type this gen
// declares (`mintTypeIDs` filters `foreign` out first). Sharing the base-name
// rule and adding the arm is what keeps a TypeID's spelling and a Symbol's
// spelling the same string for the same type.
func (g *gen) irTypeSymName(d *typeDef) string {
	if name, ok := stdSpecTypeName(d); ok {
		return name
	}
	if d.foreign != "" {
		if mod := irModuleQualifier(d.foreign); mod != "" {
			return mod + "." + d.nomi
		}
		return d.nomi
	}
	// A def its declaring file built, named from a gen that is not that
	// file's: a std instance's gen holds its caller's kinds (stdinst.go), so
	// fs's Entry reaches std/results' instance of `Result.map` as fs's own
	// def, and is still `fs.Entry`.
	if dn, ok := g.declNameOf(d.decl); ok && dn.file != "" {
		if mod := irModuleQualifier(dn.file); mod != "" {
			return mod + "." + d.nomi
		}
	}
	return g.qualifiedNomiName(d.nomi)
}

// stdSpecTypeName is the module-qualified spelling of a std type with one
// process-wide def and no declaration a gen owns (stdSpecOf), and false
// for any other def.
func stdSpecTypeName(d *typeDef) (string, bool) {
	origin, nomi, ok := stdSpecOf(d)
	if !ok {
		return "", false
	}
	return irModuleQualifier(origin) + "." + nomi, true
}

// stdSpecOf is the declaring module and name of a std type with one
// process-wide def and no declaration a gen owns (a row of stdEnumSpecs,
// stdStructSpecs, opaqueSpecs or stdHostSpecs, a prelude anchor, a std
// generic struct instance), and false for any other def.
func stdSpecOf(d *typeDef) (origin, nomi string, ok bool) {
	if d.stdOrigin != "" {
		// A type std declares in Nomi with no spec row, whose one def
		// stdtypes.go built: named by its declaration's identity.
		return d.stdOrigin, d.nomi, true
	}
	if i, ok := stdEnumDef(d); ok {
		spec := stdEnumSpecs[i]
		return spec.origin, spec.nomi, true
	}
	if i, ok := stdStructIndex(d); ok {
		spec := stdStructSpecs[i]
		return spec.origin, spec.nomi, true
	}
	if d.preludeOf != nil {
		spec := d.preludeOf.spec
		return spec.origin, spec.nomi, true
	}
	if spec, ok := namedPayloadSpecOf(d); ok {
		// `std/tasks.Failure`: one process-wide typeDef, as a stdEnumSpecs
		// row is, named by its declaring module.
		return spec.origin, spec.nomi, true
	}
	if spec := d.genStructOf; spec != nil {
		// A std generic struct instance (`Generator<Int>`) is its
		// declaration: it renders as `Generator{...}`, and d.nomi
		// spells the arguments only to key the instance.
		return spec.origin, spec.nomi, true
	}
	// A std opaque or distinct with an rt Go type (`Codepoint`, `Duration`)
	// is one process-wide typeDef that every gen shares and none declares,
	// so the gen's own qualifier would name it after whichever module uses
	// it: `main.Codepoint`. Its declaring module is the spec's.
	for i, od := range opaqueDefs() {
		if od == d {
			spec := opaqueSpecs[i]
			return spec.origin, spec.nomi, true
		}
	}
	// An origin-identified std `host type` (`Regex`, `Context`) is likewise
	// one process-wide typeDef, named by its declaring module: a host handle's
	// TypeName (`regex.Regex`) is what the VM dispatches its Debug impl on.
	for i, hd := range stdHostDefs() {
		if hd == d && stdHostSpecs[i].origin != "" {
			spec := stdHostSpecs[i]
			return spec.origin, spec.nomi, true
		}
	}
	return "", "", false
}

// irModuleQualifier is the module name a Nomi file key qualifies with.
func irModuleQualifier(key string) string {
	return strings.TrimSuffix(filepath.Base(key), ".nomi")
}
