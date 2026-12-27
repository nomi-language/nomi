package analysis

import (
	"fmt"
	"slices"

	"github.com/nomi-language/nomi/rt"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/parser"
)

// A function value and a lazy `Iter<T>` have no equality. A function's only
// identity is its closure, and an Iter is a function too: comparing two would
// either compare closures (so a value is unequal to an identical rebuild) or run
// both sources (so `==` could consume, and never answer on an infinite one).
// `==` and `!=` over such a value, or over a tuple, record, collection, prelude
// wrapper or struct that holds one, are rejected here, so the program never
// reaches a comparison the VM cannot answer (spec §5, "Functions and Iters
// cannot be compared").
//
// A declared type with an `impl Equatable` whose function has a body is
// exempt, type arguments and fields alike: its equality is whatever that
// body answers, and the impl's where bounds are all it asks of the type
// arguments. A type whose impl answers by its shape (ImplAsksParts: a
// derive, or std's List, Map, Set and Vector, whose `equal` is a `host
// fn`) is held through its type arguments, since that impl compares
// them; its fields are the derive's or the host's to answer for. A type
// with no impl is held through every part.
//
// A handle has no equality either: every std host type that is not a value
// (rt.StdHandleTypes), `Task<T>`, an actor's `Inbox`, a `Reader`, a
// `File`, a `Child` and a `Conn` among them. Each is a reference to
// something the runtime runs or holds outside the program, with no value to
// compare, and the runtime answers no equality for one. So `==` over one,
// or over a value holding one, is rejected as it is for a function.

// noEqualityError is the error at n, an `==` or `!=` whose operands have
// the types left and right, when either has a part with no equality, the
// left one's first. The two may differ where the comparison unifies them:
// a List meets an Iter, as it enters one, so `list == Iter.map(xs, f)`
// compares an Iter however its operands are ordered. Where each operand
// is a List or an Iter, the fix collects each Iter with `Iter.to_list`.
func (c *checker) noEqualityError(n *ast.Binary, left, right Type) (TypeError, bool) {
	msg := c.noEqualityMessage(left, n.Op)
	if msg == "" {
		msg = c.noEqualityMessage(right, n.Op)
	}
	if msg == "" {
		return TypeError{}, false
	}
	e := TypeError{Line: n.Line, Col: n.Col, Message: msg}
	if fix := collectIterOperandsFix(n, left, right); fix != nil {
		e = e.withFix(fix)
	}
	return e, true
}

// collectIterOperandsFix wraps each operand of n whose type is an Iter in
// `Iter.to_list(...)`, when that leaves two Lists to compare; nil
// otherwise.
func collectIterOperandsFix(n *ast.Binary, left, right Type) *parser.Fix {
	var edits []parser.Edit
	for _, o := range []struct {
		node ast.Node
		t    Type
	}{{n.Left, left}, {n.Right, right}} {
		switch t := resolveTypeVar(o.t).(type) {
		case *ListType:
			continue
		case *InterfaceType:
			sp, ok := spanOf(o.node)
			if !isStdIterType(t) || !ok {
				return nil
			}
			start := parser.Pos{Line: sp.StartLine, Col: sp.StartCol}
			end := parser.Pos{Line: sp.EndLine, Col: sp.EndCol}
			edits = append(edits,
				parser.Edit{Start: start, End: start, Text: "Iter.to_list("},
				parser.Edit{Start: end, End: end, Text: ")"})
		default:
			return nil
		}
	}
	if len(edits) == 0 {
		return nil
	}
	return &parser.Fix{Title: "Collect the Iter with `Iter.to_list`", Edits: edits}
}

// noEqualityMessage is the diagnostic for `op` over operand type t, or "" when
// every part of t has equality.
func (c *checker) noEqualityMessage(t Type, op string) string {
	part, ok := c.noEqualityPart(t, map[Type]bool{})
	if !ok {
		return ""
	}
	what := noEqualityWhat(part)
	fix := ""
	if isStdIterType(part) {
		fix = "; collect it into a list with `Iter.to_list` to compare its elements"
	}
	if part == resolveTypeVar(t) {
		return fmt.Sprintf("`%s` cannot compare `%s`: %s has no equality%s", op, t, what, fix)
	}
	return fmt.Sprintf("`%s` cannot compare `%s`: it holds `%s`, and %s has no equality%s", op, t, part, what, fix)
}

// ownEquality is what a declared type's own impl of Equatable, or of
// Hashable, answers by.
type ownEquality uint8

const (
	// noOwnEquality: the type has no impl; `==` compares every type
	// argument and field.
	noOwnEquality ownEquality = iota
	// equalityByShape: a derive that writes no function, or an impl no
	// single block answers for, which compares the type arguments.
	equalityByShape
	// equalityByHost: an impl whose functions are all `host fn`s, std's
	// own, which compares the type arguments.
	equalityByHost
	// equalityByBody: an impl whose function has a body, which decides
	// whatever the type's parts hold.
	equalityByBody
	// equalityWithoutHash: an Equatable that is equalityByBody beside no
	// hand-written Hashable (ownHashing). No hash of the type agrees with
	// what its `equal?` compares, so a key of it cannot be found by hash.
	equalityWithoutHash
)

// ownEqualityOf is what an impl answers by: b is the type's impl block,
// nil where none answers alone, and has whether the type has an impl.
func ownEqualityOf(has bool, b *ast.ImplBlock) ownEquality {
	switch {
	case !has:
		return noOwnEquality
	case !ImplAsksParts(b):
		return equalityByBody
	case b == nil || derivesByShape(b):
		return equalityByShape
	}
	return equalityByHost
}

// ownHashing is what a key of t hashes by, where own says what t's own
// impl of an interface answers by: t's Hashable, unless t compares by the
// body of its Equatable and has no Hashable, or a derived one. Then nothing
// says which keys that body calls equal hash alike (equalityWithoutHash).
func ownHashing(t Type, own func(t Type, iface string) ownEquality) ownEquality {
	hash := own(t, "Hashable")
	if (hash == noOwnEquality || hash == equalityByShape) && own(t, "Equatable") == equalityByBody {
		return equalityWithoutHash
	}
	return hash
}

// unhashedPart answers the first part of t that is equalityWithoutHash,
// which keeps t from being Hashable and so from being a Map key or a Set
// element. A bound of Hashable (structuralEqualityConformance) and the
// check of a key (rejectKeyWithoutEquality) both ask it, after
// noEqualityPartWith over Equatable has found no part without equality.
func unhashedPart(t Type, own func(t Type, iface string) ownEquality) (Type, bool) {
	hashing := func(t Type) ownEquality { return ownHashing(t, own) }
	part, ok := noEqualityPartWith(t, hashing, map[Type]bool{})
	return part, ok && hashing(part) == equalityWithoutHash
}

// ownEquality is what t's own impl of iface, Equatable or Hashable,
// answers by. The prelude reserves both names, so no program declares a
// second interface of either name and the name is the interface.
func (c *checker) ownEquality(t Type, iface string) ownEquality {
	if !c.hasOwnImpl(t, OriginUnresolved, iface) {
		return noOwnEquality
	}
	return ownEqualityOf(true, c.fa.implBlockFor(t, iface, OriginUnresolved, nil))
}

// writesEquality reports whether the program writes an Equatable for t's
// declaration whose function has a body (equalityByBody). It is asked of
// the declaration, for a derive of t: t's arguments may be the derive's own
// type parameters, which select no one block (implBlockFor), and any block
// for the type counts, an `impl Equatable for Pair<Int>` included.
func (c *checker) writesEquality(t Type) bool {
	return slices.ContainsFunc(c.fa.implBlocksOf(t, "Equatable", OriginUnresolved), func(info *ImplTypeArgs) bool {
		return ownEqualityOf(true, info.Block) == equalityByBody
	})
}

// noEqualityPart answers the first part of t with no equality.
func (c *checker) noEqualityPart(t Type, seen map[Type]bool) (Type, bool) {
	return noEqualityPartWith(t, c.ownEquatable, seen)
}

// ownEquatable is what t's own impl of Equatable answers by.
func (c *checker) ownEquatable(t Type) ownEquality {
	return c.ownEquality(t, "Equatable")
}

// noEqualityPartWith answers the first part of t with no equality, where
// own says what a declared type's own `impl Equatable` answers by. It is
// the one definition of what `==` accepts, which the checker's operators
// and the free conformance checks of bounds share (structural_bounds.go).
// Over ownHashing it is the one definition of what hashes too: a type own
// answers equalityWithoutHash for is such a part itself (unhashedPart).
func noEqualityPartWith(t Type, own func(Type) ownEquality, seen map[Type]bool) (Type, bool) {
	t = resolveTypeVar(t)
	if t == nil || seen[t] {
		return nil, false
	}
	seen[t] = true
	if isStdHandleType(t) {
		return t, true
	}
	among := func(ts []Type) (Type, bool) {
		for _, t := range ts {
			if part, ok := noEqualityPartWith(t, own, seen); ok {
				return part, true
			}
		}
		return nil, false
	}
	amongFields := func(fs []FieldDef) (Type, bool) {
		for _, f := range fs {
			if part, ok := noEqualityPartWith(f.Type, own, seen); ok {
				return part, true
			}
		}
		return nil, false
	}
	// declared answers for a declared type: nothing past an impl with a
	// body, the type arguments past one that answers by shape.
	declared := func(t Type, args []Type) (part Type, none, decided bool) {
		switch own(t) {
		case equalityWithoutHash:
			return t, true, true
		case equalityByBody:
			return nil, false, true
		case equalityByShape, equalityByHost:
			part, none = among(args)
			return part, none, true
		}
		part, none = among(args)
		return part, none, none
	}
	switch ty := t.(type) {
	case *FuncType:
		return ty, true
	case *InterfaceType:
		if isStdIterType(ty) {
			return ty, true
		}
		return nil, false
	case *ConjunctionType:
		for _, m := range ty.Members {
			if isStdIterType(m) {
				return ty, true
			}
		}
		return nil, false
	case *TupleType:
		return among(ty.Elems)
	case *ListType:
		return noEqualityPartWith(ty.Elem, own, seen)
	case *MapType:
		return among([]Type{ty.Key, ty.Val})
	case *AnonStructType:
		return amongFields(ty.Fields)
	case *StructType:
		// A type argument first: a generic type's equality by shape,
		// std's `Option<T>` and `Set<T>` among them, compares its
		// elements.
		if part, none, decided := declared(ty, ty.TypeArgs); decided {
			return part, none
		}
		return amongFields(ty.Fields)
	case *EnumType:
		if part, none, decided := declared(ty, ty.TypeArgs); decided {
			return part, none
		}
		for _, v := range ty.Variants {
			if part, ok := noEqualityPartWith(v.DataType, own, seen); ok {
				return part, true
			}
			if part, ok := amongFields(v.Fields); ok {
				return part, true
			}
		}
	case *DistinctType:
		// As for a struct: std's `Vector<T>` compares its elements.
		if part, none, decided := declared(ty, ty.TypeArgs); decided {
			return part, none
		}
		return noEqualityPartWith(ty.Inner, own, seen)
	}
	return nil, false
}

// hasEquatableImpl reports whether a declared type carries its own
// `impl Equatable`, written or derived.
func (c *checker) hasEquatableImpl(t Type) bool {
	if c == nil || c.fa == nil || concreteTypeName(t) == "" {
		return false
	}
	return c.hasOwnImpl(t, OriginUnresolved, "Equatable")
}

// holdsNoEqualityOutsideDeclaredTypes reports whether t is or holds a
// function, an Iter or a handle in a part other than a declared type's
// field: a type argument, an element, a tuple's or a record's part. A
// declared type whose impl has a body answers for its type arguments too
// (noEqualityPartWith).
func (c *checker) holdsNoEqualityOutsideDeclaredTypes(t Type) bool {
	_, none := noEqualityPartWith(t, func(t Type) ownEquality {
		if own := c.ownEquatable(t); own != noOwnEquality {
			return own
		}
		// A declared type with no impl is reported by name, with its
		// own help.
		return equalityByShape
	}, map[Type]bool{})
	return none
}

// meetsByNoImpl reports whether no impl the program has makes t implement
// ifaceName, Equatable or Hashable, which the impl tables alone would not
// say: t holds a value with no equality where no declared type answers for
// it (holdsNoEqualityOutsideDeclaredTypes), or, for Hashable, is or holds a
// type with its own Equatable and no Hashable (unhashedPart). It is false
// for any other interface.
func (c *checker) meetsByNoImpl(t Type, ifaceName string) bool {
	if ifaceName != "Equatable" && ifaceName != "Hashable" {
		return false
	}
	if c.holdsNoEqualityOutsideDeclaredTypes(t) {
		return true
	}
	if ifaceName != "Hashable" {
		return false
	}
	_, unhashed := unhashedPart(t, c.ownEquality)
	return unhashed
}

// noEqualityWhat names the kind of value part is, for a diagnostic.
func noEqualityWhat(part Type) string {
	switch {
	case isStdIterType(part):
		return "an Iter"
	case isStdHandleType(part):
		return "a handle to running state"
	}
	return "a function value"
}

// stdHandleTypes are std's handles, by declaring module: every std host
// type that is not a value (rt.StdHandleTypes), a task, an actor's inbox, a
// stream, a file, a process, a connection and the like.
var stdHandleTypes = func() map[[2]string]bool {
	m := map[[2]string]bool{}
	for _, t := range rt.StdHandleTypes() {
		m[[2]string{t.Origin, t.Name}] = true
	}
	return m
}()

// isStdHandleType reports whether t is one of stdHandleTypes.
func isStdHandleType(t Type) bool {
	switch ty := t.(type) {
	case *PrimitiveType:
		return stdHandleTypes[[2]string{ty.Origin, ty.Name_}]
	case *DistinctType:
		return stdHandleTypes[[2]string{ty.Origin, ty.Name}]
	}
	return false
}

// isStdIterType reports whether t is std's `Iter<T>` interface.
func isStdIterType(t Type) bool {
	return isStdType(t, stdIterType)
}

// A Set element and a Map key are found by equality and hashing, so a value
// with no equality cannot be one, nor can one whose type writes an Equatable
// and no Hashable (unhashedPart; spec §5 *Hashing and keys*).
// rejectKeyWithoutEquality reports the first Set or Map a literal, call or
// pipe builds whose element or key is or holds such a value. Other nodes
// only pass it along, so reporting at the node that built it, once per
// collection type per body, is enough.
// Where every key can be one, the node demands Equatable and Hashable at
// each as `==` demands Equatable at its operand (RecordingKindEqualityOperator),
// which asks no impl of a key's type and the where bounds of a written impl
// the machine compares or hashes it through.

// keyWithoutEqualityReport identifies one reported collection type in one
// body.
type keyWithoutEqualityReport struct {
	body *ast.FuncDef
	coll string
}

// KeyNeedsHashableCode tags the error for a Set or Map whose element or key
// is or holds a value of a type with a hand-written Equatable and no
// hand-written Hashable. Its arguments are the element's or key's type and
// the type that needs the Hashable.
const KeyNeedsHashableCode = "key-needs-hashable"

// rejectKeyWithoutEquality reports ty, the type node answers, when node
// builds a Set or Map whose element or key has no equality or no hash that
// agrees with it, and answers ty.
func (c *checker) rejectKeyWithoutEquality(node ast.Node, ty Type) Type {
	switch n := node.(type) {
	case *ast.MapLit, *ast.Call:
	case *ast.ListLit:
		if n.Kind != ast.SeqSet {
			return ty
		}
	case *ast.Binary:
		if n.Op != "|>" {
			return ty
		}
	default:
		return ty
	}
	coll, key, part, ok := c.keyWithoutEquality(ty)
	if !ok {
		line, col := nodeLineCol(node)
		for _, k := range keysIn(ty) {
			for _, iface := range [...]string{"Equatable", "Hashable"} {
				c.recordConformanceRecording(k, iface, Recording{Pos: c.recPos(line, col), Kind: RecordingKindEqualityOperator, Op: "=="})
			}
		}
		return ty
	}
	report := keyWithoutEqualityReport{body: c.currentFnDecl, coll: coll.String()}
	if i, seen := c.keyWithoutEqualityReported[report]; seen && i < len(c.errors) && c.errors[i].Message == c.keyWithoutEqualityMessage(coll, key, part) {
		// Reported, and still among the errors: a speculative check that
		// reported it and then dropped its errors reports it again.
		return ty
	}
	if c.keyWithoutEqualityReported == nil {
		c.keyWithoutEqualityReported = map[keyWithoutEqualityReport]int{}
	}
	c.keyWithoutEqualityReported[report] = len(c.errors)
	line, col := nodeLineCol(node)
	e := TypeError{Line: line, Col: col, Message: c.keyWithoutEqualityMessage(coll, key, part)}
	if c.withoutHash(part) {
		e = e.WithHint(c.writeHashableHelp(part)).coded(KeyNeedsHashableCode, key.String(), part.String())
	}
	c.report(e)
	return ty
}

// keyWithoutEqualityMessage is the diagnostic for a Set or Map coll whose
// element or key, key, holds part, a value with no equality or with no
// Hashable beside its own Equatable.
func (c *checker) keyWithoutEqualityMessage(coll, key, part Type) string {
	role, found := "a Map key", "keys"
	if isStdSetType(coll) {
		role, found = "a Set element", "elements"
	}
	if c.withoutHash(part) {
		why := "it has"
		if part != key {
			why = fmt.Sprintf("it holds `%s`, which has", part)
		}
		return fmt.Sprintf("`%s` cannot be %s: %s %s, so equal %s could not be found by hash", key, role, why, c.lacksHashable(part), found)
	}
	what := noEqualityWhat(part)
	fix := ""
	if isStdIterType(part) {
		fix = "; collect it into a list with `Iter.to_list` first"
	}
	msg := fmt.Sprintf("`%s` cannot be %s: %s has no equality or hashing%s", key, role, what, fix)
	if part != key {
		msg = fmt.Sprintf("`%s` cannot be %s: it holds `%s`, and %s has no equality or hashing%s", key, role, part, what, fix)
	}
	return msg
}

// withoutHash reports whether t, a part keyWithoutEquality answered, is one
// for its hashing (equalityWithoutHash) and not for its equality.
func (c *checker) withoutHash(t Type) bool {
	return ownHashing(t, c.ownEquality) == equalityWithoutHash
}

// lacksHashable says, after "has", what impls t has, a type that is
// withoutHash.
func (c *checker) lacksHashable(t Type) string {
	if c.ownEquality(t, "Hashable") == equalityByShape {
		return "its own `Equatable` and only a derived `Hashable`"
	}
	return "its own `Equatable` and no `Hashable`"
}

// writeHashableHelp is the help for t, a type that is withoutHash: the
// Hashable to write beside its Equatable, for the receiver that impl names
// (`Measure<P>`), or who can write it where this package cannot.
func (c *checker) writeHashableHelp(t Type) string {
	name := t.String()
	if b := c.fa.implBlockFor(t, "Equatable", OriginUnresolved, nil); b != nil {
		name = typeExprHoverString(b.Receiver)
	}
	origin, _ := nominalOrigin(t)
	_, pkg := c.fa.declaredElsewhere(origin)
	if !programDeclares(t) {
		pkg = "std"
	}
	if here, owner := implWriters(pkg, "std"); !here {
		return foreignTypeHelp(owner, "Hashable", name, origin, c.implementersOf("Hashable"))
	}
	help := fmt.Sprintf("write `impl Hashable for %s` whose `hash` reads only what `equal?` compares", name)
	if c.ownEquality(t, "Hashable") == equalityByShape {
		help += ", in place of the derive"
	}
	return help
}

// keyWithoutEquality answers the first Set or Map within t whose element or
// key has no equality, or no hash that agrees with it: the collection, its
// element or key, and the part of that which has none.
func (c *checker) keyWithoutEquality(t Type) (coll, key, part Type, ok bool) {
	eachKeyIn(t, func(p, k Type) bool {
		without, bad := c.noEqualityPart(k, map[Type]bool{})
		if !bad {
			without, bad = unhashedPart(k, c.ownEquality)
		}
		if bad {
			coll, key, part, ok = p, resolveTypeVar(k), without, true
		}
		return !ok
	})
	return coll, key, part, ok
}

// keysIn is the element of each Set and the key of each Map within t.
func keysIn(t Type) []Type {
	var keys []Type
	eachKeyIn(t, func(_, k Type) bool {
		keys = append(keys, k)
		return true
	})
	return keys
}

// eachKeyIn calls each with every Set or Map coll within t and its element
// or key k, until each answers false. A subtype or distinct type over a Set
// or Map (the NonEmptyMap `Map.put` answers) is the collection it wraps.
func eachKeyIn(t Type, each func(coll, k Type) bool) {
	more := true
	walkType(t, func(p Type) bool {
		if !more {
			return false
		}
		for i := 0; i < maxSubtypeChain; i++ {
			dt, ok := p.(*DistinctType)
			if !ok || dt.Inner == nil {
				break
			}
			p = resolveTypeVar(DistinctInner(dt))
		}
		var k Type
		switch ty := p.(type) {
		case *FuncType, *InterfaceType, *ConjunctionType:
			// A function and a value held as an interface have built no
			// collection their types name: the node that builds one is
			// where it is reported (rejectKeyWithoutEquality).
			return false
		case *MapType:
			k = ty.Key
		case *StructType:
			if isStdSetType(ty) && len(ty.TypeArgs) == 1 {
				k = ty.TypeArgs[0]
			}
		}
		if k != nil {
			more = each(p, k)
		}
		return more
	})
}

// isStdSetType reports whether t is std's `Set<T>`.
func isStdSetType(t Type) bool {
	return isStdType(t, stdSetType)
}
