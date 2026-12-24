package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
	"github.com/nomi-language/nomi/internal/parser"
)

// A bare `..` (*ast.CurrentValue) is the spread of an update literal with no
// head: `{.., city: "NYC"}`, `{.., "k" => v}`, `[.., x]`, `[t, ..]`. It
// stands for the value already at the field or key the literal is written
// at, so
//
//	{..user, address: {.., city: "NYC"}}
//
// changes `address.city` and keeps the rest of `address`. A nested literal
// without `..` is a whole new value of the field's type. The name `old`
// anywhere in a field's value, a lambda's body included, is the value
// itself: `visits: old + 1`, `street: rename(old)`. The parser reads `old`
// as any other name; the checker resolves each `old` read in the value of a
// field or key of an update to that value, a SymbolCurrentValue it records
// at the `old` (setCurrentValue). Each `..` and `old` belongs to the innermost
// field or key whose value holds it (currentReads, over
// ast.InspectPosition), and its type is that position's.
//
// A current value exists only at a field or key of a literal that is
// itself an update: one with a named `..base`, one with a bare `..` of its
// own, or the literal patch of a `Struct.update` call. The update that owns
// the position records what each of its `..`s and `old`s stands for
// (atUpdatePosition) before it checks the value, and checking one reads
// that record; an update nested in the value records its own positions
// later, so the innermost wins. Before checking anything, an update also
// records each of them as standing for a value of unknown type
// (atUpdateSyntax), so it keeps its update when the update cannot be
// checked: a base of an unknown type, or a field the type lacks. Such a
// value has no type and reports nothing, since the error that stopped the
// update is reported already. Anywhere else the record is missing: a bare
// `..` is an error, and `old` is an ordinary name, undefined unless a
// binding gives it a value (a patch held in a binding is no update). At a
// map key the base may lack, `old` is the empty collection when the value
// is one, and an error otherwise: there is no value to read and a missing
// key never traps.
//
// A name `old` in scope where an update's field value says `old` is an
// error (OldBindingCode): the resolver records the binding at the `old`,
// and checkOld reports it. `..old` as a spread there is `..` written
// another way, an error whose fix writes `..` (reportOldSpread).

// currentAt is what one bare `..` or `old` stands for.
type currentAt struct {
	// ty is the type of the value at the position, nil when the update
	// could not be checked.
	ty Type
	// missing is set when the position may hold no value: a map key the
	// base may lack, or any position under one. The update then builds the
	// value from nothing: an empty collection, or a struct from the fields
	// written and the struct's field defaults.
	missing bool
	// at is the value of the field or key the `..` or `old` belongs to.
	at ast.Node
}

// currentReads returns what belongs to the field or key of an update whose
// value is value (ast.InspectPosition) and reads the value already there:
// each bare `..`, and each name `old` read. A field's name after a `.`
// reads nothing.
func currentReads(value ast.Node) []ast.Node {
	var out []ast.Node
	fields := map[*ast.Ident]bool{}
	ast.InspectPosition(value, func(n ast.Node) bool {
		switch v := n.(type) {
		case *ast.CurrentValue:
			out = append(out, v)
		case *ast.FieldAccess:
			fields[v.Field] = true
		case *ast.Ident:
			if v.Name == "old" && !fields[v] {
				out = append(out, v)
			}
		}
		return true
	})
	return out
}

// atUpdatePosition records that value is written at a field or key of an
// update, where the old value has type ty (missing when it may be absent).
// A bare-`..` literal there gets its current value, and so does each `old`
// read there; a plain brace literal there is a whole new value, remembered
// so its errors can suggest `..`.
func (c *checker) atUpdatePosition(value ast.Node, ty Type, missing bool) {
	reads := currentReads(value)
	for _, r := range reads {
		c.setCurrentValue(r, currentAt{ty: ty, missing: missing, at: value})
	}
	if id, ok := value.(*ast.Ident); ok && len(reads) == 1 && reads[0] == ast.Node(id) {
		c.report(errAt(id, "a field or key whose value is `old` keeps the value it holds; leave it out"))
		return
	}
	if ast.UpdateHole(value) != nil {
		return
	}
	if lit, ok := value.(*ast.StructLit); ok && lit.TypeName == nil && lit.Spread == nil && len(lit.Fields) > 0 {
		if c.wholeAtUpdate == nil {
			c.wholeAtUpdate = map[*ast.StructLit]bool{}
		}
		c.wholeAtUpdate[lit] = true
	}
}

// atUpdateSyntax records that value is written at a field or key of an
// update, before the update's types are known: each `..` and `old`
// belonging to the position stands for a value of unknown type until
// atUpdatePosition gives it the position's type. A record already there is
// kept.
func (c *checker) atUpdateSyntax(value ast.Node) {
	for _, r := range currentReads(value) {
		if _, ok := c.currentValues[r]; !ok {
			c.setCurrentValue(r, currentAt{at: value})
		}
	}
}

// setCurrentValue records what read, a bare `..` or an `old`, stands for.
// An `old` refers to a SymbolCurrentValue from here on, so its type is known
// where a call places it as an argument (PlaceArgs); one that a binding in
// scope also names keeps that reference, which checkOld reports.
func (c *checker) setCurrentValue(read ast.Node, at currentAt) {
	if c.currentValues == nil {
		c.currentValues = map[ast.Node]currentAt{}
	}
	c.currentValues[read] = at
	if n, ok := read.(*ast.Ident); ok && !c.oldNamesBinding(n) {
		pos := Pos{Line: n.Line, Col: n.Col}
		c.fa.References[pos] = &Symbol{Name: n.Name, Kind: SymbolCurrentValue, Pos: pos, Node: at.at, Type: at.ty}
	}
}

// checkCurrentValue types a bare `..`: the type of the value at its
// position, or an error when the position has none.
func (c *checker) checkCurrentValue(n *ast.CurrentValue) Type {
	at, ok := c.currentValues[n]
	if !ok {
		c.report(errAt(n, "a bare `..` has no value to update here").
			WithHint("a bare `..` stands for the value already at a field or key of an update, as in `{..user, address: {.., city: \"NYC\"}}`; anywhere else, name the base: `{..base, field: value}`"))
		return nil
	}
	return at.ty
}

// checkOld types n, a name `old` read in the value of a field or key of an
// update, which at says: the value already there. A binding `old` the resolver found in scope is the
// error OldBindingCode instead.
func (c *checker) checkOld(n *ast.Ident, at currentAt) Type {
	if c.oldNamesBinding(n) {
		c.report(oldBindingError(n))
		return nil
	}
	if at.ty == nil {
		// The update could not be checked, and said why.
		return nil
	}
	if at.missing && !emptyCollectionType(at.ty) {
		c.report(errAt(n, c.typef("a missing key leaves `old` no %s to read", at.ty)).
			WithHint("the map may lack the key, and only a collection has a value to start from there, the empty one; to give a missing key a value, use `Map.update(m, key, default, f)`"))
	}
	return at.ty
}

// oldNamesBinding reports whether the resolver found a name `old` in scope
// at n, an `old` read in an update's field or key value: a binding,
// parameter or function, which the word would read as well as the value
// the field holds.
func (c *checker) oldNamesBinding(n *ast.Ident) bool {
	sym, named := c.fa.References[Pos{Line: n.Line, Col: n.Col}]
	return named && sym.Kind != SymbolCurrentValue
}

// OldBindingCode tags the error for an `old` in the value of a field or
// key of an update where a name `old` is in scope: the word would read the
// value the field holds and the name both. Renaming the binding settles it.
const OldBindingCode = "old-binding"

// oldBindingError is the error for n, an `old` that a name `old` in scope
// would also read.
func oldBindingError(n ast.Node) TypeError {
	return errAt(n, "`old` here could be the binding `old` or the value this field holds; rename the binding").
		coded(OldBindingCode).
		WithHint("in the value of a field or key of an update, `old` is the value already there, so a binding named `old` cannot be read there")
}

// oldOutsideUpdateHint is the help for an `old` that names nothing.
const oldOutsideUpdateHint = "`old` is the value a field already holds only in that field's new value inside an update, as in `{..user, visits: old + 1}`"

// reportOldSpread reports head, the head of a spread, when it is an `old`
// read in an update's field or key value: there `..old` is the value the
// field holds, which `..` writes. A binding `old` in scope is the error
// checkOld reports instead.
func (c *checker) reportOldSpread(head ast.Node) {
	id, ok := head.(*ast.Ident)
	if !ok {
		return
	}
	if _, isOld := c.currentValues[id]; !isOld || c.oldNamesBinding(id) {
		return
	}
	c.report(errAt(id, "`..old` is the value this field holds: write `..`").
		withFix(&parser.Fix{Title: "Write `..`", Edits: []parser.Edit{{
			Start: parser.Pos{Line: id.Line, Col: id.Col},
			End:   parser.Pos{Line: id.Line, Col: id.Col + len("old")},
		}}}))
}

// emptyCollectionType reports whether ty is a list, set, map or vector:
// a type whose empty value a `..` at a missing key stands for.
func emptyCollectionType(ty Type) bool {
	if isListType(ty) || isMapType(ty) {
		return true
	}
	if _, ok := setElemType(ty); ok {
		return true
	}
	_, ok := vectorElemType(ty)
	return ok
}

// updateMissing reports whether lit is a bare-`..` update whose position may
// hold no value, so the positions inside it may hold none either.
func (c *checker) updateMissing(lit *ast.StructLit) bool {
	cv, ok := lit.Spread.(*ast.CurrentValue)
	return ok && c.currentValues[cv].missing
}

// holesAllowed reports whether the fields of the patch lit are update
// positions: lit is an update literal, or the literal patch of a
// `Struct.update` call. A patch passed as a value to another function's
// `Partial<T>` parameter has no old value at hand.
func (c *checker) holesAllowed(lit *ast.StructLit) bool {
	return lit.Spread != nil || c.structUpdatePatches[lit]
}

// emptyUpdateMessage is the error for an update literal whose bare `..` is
// followed by nothing: it changes nothing.
const emptyUpdateMessage = "an update with nothing after `..` changes nothing; leave this field or key out"

// checkUpdateBuildable reports the fields a bare-`..` struct update at a
// position that may hold no value cannot build: the fields it does not
// write that have no default. head is the struct's type.
func (c *checker) checkUpdateBuildable(n *ast.StructLit, head Type) {
	written := make(map[string]bool, len(n.Fields))
	for _, f := range n.Fields {
		written[f.Name] = true
	}
	var name string
	var missing []string
	switch h := head.(type) {
	case *StructType:
		canon := canonicalStructForFieldAccess(c, h)
		if canon == nil {
			return
		}
		name = canon.Name
		for _, f := range canon.Fields {
			if !written[f.Name] && !f.HasDefault {
				missing = append(missing, f.Name)
			}
		}
	case *AnonStructType:
		name = h.String()
		for _, f := range h.Fields {
			if !written[f.Name] {
				missing = append(missing, f.Name)
			}
		}
	default:
		return
	}
	if len(missing) == 0 {
		return
	}
	quoted := make([]string, len(missing))
	for i, m := range missing {
		quoted[i] = "'" + m + "'"
	}
	what := "field " + quoted[0] + " has no default"
	if len(quoted) > 1 {
		what = "fields " + strings.Join(quoted[:len(quoted)-1], ", ") + " and " + quoted[len(quoted)-1] + " have no default"
	}
	c.report(TypeError{Line: n.SpreadLine, Col: n.SpreadCol, Message: fmt.Sprintf(
		"a missing key leaves `..` no %s to update, and %s", name, what)}.
		WithHint("when the key is missing the update builds a whole value from the fields written and the field defaults; write the other fields, or give them defaults"))
}

// wholeValueHint is the help for a plain brace literal at an update position
// that does not fit the field: written with `..`, it would change only the
// fields it names.
func (c *checker) wholeValueHint(lit *ast.StructLit, ty Type) string {
	if !c.wholeAtUpdate[lit] {
		return ""
	}
	cp := *lit
	// The `..` stands where the literal opens, so the literal keeps the
	// layout it was written in.
	cp.Spread = &ast.CurrentValue{Line: lit.Line, Col: lit.Col + 1}
	cp.SpreadLine, cp.SpreadCol = lit.Line, lit.Col+1
	suggestion := format.RenderNode(&cp)
	if strings.Contains(suggestion, "\n") || len(suggestion) > 60 {
		names := make([]string, len(lit.Fields))
		for i, f := range lit.Fields {
			names[i] = f.Name + ": …"
		}
		suggestion = "{.., " + strings.Join(names, ", ") + "}"
	}
	return fmt.Sprintf("a brace without `..` is a whole new %s; to change only the fields written, write `%s`", formatTypeForError(ty), suggestion)
}

// StdStructUpdate is std/structs' `Struct.update`, a `host fn` declared
// inside `interface Struct`, which takes a patch.
var StdStructUpdate = StdFunc{Module: "std/structs", Owner: "Struct", Name: "update"}

// markStructUpdatePatch records the literal patch of a `Struct.update` call,
// whose fields are update positions (holesAllowed). The callee is std's
// `Struct.update` by the declaration it names (stdFuncNamed): `Rec.update`
// under `import std::structs.{Struct as Rec}` is one, and a program's own
// type imported as `Struct` is not.
func (c *checker) markStructUpdatePatch(call *ast.Call) {
	if c.fa.stdFuncNamed(call.Func) != StdStructUpdate {
		return
	}
	var patch *ast.StructLit
	var original ast.Node
	for _, arg := range call.Args {
		if na, ok := arg.(*ast.NamedArg); ok {
			arg = na.Value
		}
		if lit, ok := arg.(*ast.StructLit); ok && lit.TypeName == nil && lit.Spread == nil {
			if c.structUpdatePatches == nil {
				c.structUpdatePatches = map[*ast.StructLit]bool{}
			}
			c.structUpdatePatches[lit] = true
			for _, f := range lit.Fields {
				c.atUpdateSyntax(f.Value)
			}
			patch = lit
		} else {
			original = arg
		}
	}
	// The patch updates the original, so a nested spread naming the
	// original's field is redundant there as in `{..original, ...}`.
	if patch != nil && original != nil && len(call.Args) == 2 {
		c.recordUpdatePath(patch, original)
	}
}

// checkPatchLit checks the brace literal lit passed for a `Partial<target>`
// parameter as a patch of target's fields: the field names and values by the
// struct literal validator, a field it leaves out is not missing, and a
// bare-`..` literal at a field updates that field (in a `Struct.update`
// call). ok is false when target is not a struct with fields, and the caller
// checks the literal as a plain value. The type is the patch's own, its
// fields at the types of their values, or nil when the check reported an
// error.
func (c *checker) checkPatchLit(lit *ast.StructLit, target Type) (Type, bool) {
	st := c.patchTargetStruct(target)
	if st == nil || len(lit.Fields) == 0 {
		return nil, false
	}
	if rt, ok := resolveTypeVar(target).(*StructType); ok && rt.Rule != "" {
		c.checkStructSubtypeLit(lit, rt, true)
		return nil, true
	}
	errs := len(c.errors)
	c.checkStructLitAgainstStruct(lit, st, st.Name, true, nil)
	if len(c.errors) > errs {
		return nil, true
	}
	fields := make([]FieldDef, len(lit.Fields))
	for i, f := range lit.Fields {
		ty := c.fa.ExprTypes[f.Value]
		if ty == nil {
			return nil, true
		}
		fields[i] = FieldDef{Name: f.Name, Type: ty}
	}
	return &AnonStructType{Fields: fields}, true
}

// argCheckOrder is the order a generic call's arguments are checked in: as
// written, except that a positional lambda written before a named argument
// is checked after the named arguments, so `Iter.reduce(xs, 0, fn acc, x -> acc + x)` has
// solved the accumulator's type from `from` before the lambda's parameters
// are typed; and a `Struct.update` literal patch comes last, so the
// original, even when named after it, has solved `self` and the patch's
// fields are checked against it. Arguments are still evaluated as written.
func (c *checker) argCheckOrder(args []ast.Node) []int {
	order := make([]int, 0, len(args))
	var literals, patches []int
	lastNamed := -1
	for i, arg := range args {
		if _, ok := arg.(*ast.NamedArg); ok {
			lastNamed = i
		}
	}
	for i, arg := range args {
		if na, ok := arg.(*ast.NamedArg); ok {
			arg = na.Value
		} else if i < lastNamed && isLambdaArg(arg) {
			literals = append(literals, i)
			continue
		}
		if lit, ok := arg.(*ast.StructLit); ok && c.structUpdatePatches[lit] {
			patches = append(patches, i)
			continue
		}
		order = append(order, i)
	}
	order = append(order, literals...)
	return append(order, patches...)
}
