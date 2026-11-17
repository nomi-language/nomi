package irbuild

import "github.com/nomi-language/nomi/internal/ast"

func (bl *irScalarBuilder) listCallPlan(t *ast.Call, args irQualArgs, method string) *irQualPlan {
	if method == "contains" {
		return bl.seqContainsPlan(t, args, "List")
	}
	fn, known := listFuncs[method]
	if !known || !args.ok || len(args.kinds) != fn.args {
		return nil
	}
	lk := kindInvalid
	// kindInvalid: sentinel — recordedTypeArg's nothing-recorded answer; the operands' kinds are read instead.
	if elem := bl.g.recordedTypeArg(t, method, "T"); elem != kindInvalid {
		// The list the checker solved T at, which a later operand may
		// have widened past an earlier one's (`List.concat(circles,
		// shapes)` is a List<Shape>).
		lk = bl.g.listKind(elem)
	}
	for _, k := range args.kinds {
		// kindInvalid: sentinel — no typed list representation found yet, not an operand's kind.
		if lk == kindInvalid && k.tag == tagList {
			lk = k
		}
	}
	// The list operands: the index of remove_at is not one.
	lists := args.kinds
	if method == "remove_at" {
		lists = lists[:1]
	}
	// first, tail, concat and remove_at are cell operations that never read an
	// element, so a list of retained structs or enums crosses as a scalar
	// list does.
	// kindInvalid: sentinel — no argument supplied a typed list representation.
	if lk == kindInvalid && irAllEmptyLists(lists) {
		// `List.first([])`: nothing constrains the element, so no value of it
		// is built or observed. The list crosses as one of Int, the type
		// the checker closes such an element as
		// (internal/analysis/closed_vars.go); a piped operand has no argument
		// node here to read it from.
		lk = bl.g.listKind(kindInt)
	}
	// A list of any other element with a stored type crosses too: none of
	// them reads an element.
	// kindInvalid: sentinel — still no typed list representation.
	if lk == kindInvalid || !(irRetainedListKind(lk) || irListTransportKind(lk) || bl.g.irValType(lk) != nil) {
		bl.g.dc.note("a List function without a retained typed list operand")
		return nil
	}
	for i, k := range args.kinds {
		if method == "remove_at" && i == 1 {
			if k != kindInt {
				panic("irbuild: listCallPlan: List.remove_at declares its index Int, so the checker rejects any other argument")
			}
			continue
		}
		v, got, ok := bl.coerceEmpty(t.Args[i], args.temps[i], k, lk)
		if !ok {
			return nil
		}
		args.temps[i], args.kinds[i] = v, got
	}
	if method != "concat" {
		if _, anchored := bl.g.preludeNamed("Maybe"); !anchored {
			return nil
		}
	}
	result, ok := bl.g.listResultKind(fn.result, lk.comp.parts[0], lk, t)
	if !ok || !(irRetainedValueKind(result) || bl.g.irValType(result) != nil) {
		bl.g.dc.note("a List function result outside the retained domain: " + result.nomi())
		return nil
	}
	name := "List." + method
	return &irQualPlan{token: name, name: name, result: result, host: true}
}

// irAllEmptyLists reports whether every operand is an empty list literal.
func irAllEmptyLists(kinds []kind) bool {
	for _, k := range kinds {
		if k != kindEmptyList {
			return false
		}
	}
	return len(kinds) > 0
}
