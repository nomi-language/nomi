package irbuild

import (
	"slices"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// A function value whose signature is wider than the function type its
// position expects: `fn cnt<T>(xs: Iter<T>) -> Int` passed where a
// `(List<Int>) -> Int` is expected, `Iter.count` given to
// `Map.map_values` over list values, `fn show(x: Display) -> String` given to
// `Iter.map` over Ints. The checker accepts these because each expected
// parameter enters the function's own parameter as an argument of a direct
// call does (a List is viewed as an `Iter`, a concrete value erases into its
// interface), and each result enters the expected result the same way.
//
// A call through the value cannot do that entry itself: it holds only the
// expected type. So the value is wrapped in an adapter closure of the
// expected type that converts each argument (convertTo, the conversion a
// direct call's argument goes through), calls the function, and converts its
// result.

// funcWiden answers fn, a function value of kind have, as a function value
// of kind want, through an adapter closure. It answers false, and names no
// decline (the caller does, or keeps fn), when the arities differ, when an
// argument or the result does not convert, or when fn is an iter-sensitive
// callback whose break or continue the adapter would hide.
func (bl *irScalarBuilder) funcWiden(at ast.Node, fn ir.Temp, have, want kind) (ir.Temp, bool) {
	if have.tag != tagFunc || want.tag != tagFunc || have.comp == nil || want.comp == nil {
		return ir.NoTemp, false
	}
	hp, wp := funcParams(have), funcParams(want)
	if len(hp) != len(wp) || !irCallableValueKind(want) {
		return ir.NoTemp, false
	}
	if int(fn) < len(bl.sides) && bl.sides[fn].ctl != irCtlNone {
		return ir.NoTemp, false
	}
	if slices.Equal(hp, wp) && bl.erasesUnboxed(funcResult(want), funcResult(have), nil) {
		// Only the result widens, into an existential that holds the
		// value itself (`Response` where std::http's `ToResponse` is
		// expected): every call through the function already answers
		// the wider value, so the function is that value, with no
		// adapter to call on each request.
		return fn, true
	}
	pos := bl.g.irNodePos(at)
	f := ir.NewFunc(pos, "widen")
	sh := &irFuncShell{fn: f, params: map[string]ir.Temp{}}
	sh.entry = f.NewBlock(pos, "entry")
	child := &irScalarBuilder{g: bl.g, sh: sh, f: f, b: sh.entry, parent: bl, unwritten: true}
	in := make([]ir.Temp, len(wp))
	for i, k := range wp {
		in[i] = bl.g.irAddParam(f, ir.NewSymbol("_"), k)
	}
	inner := bl.g.irAddParam(f, ir.NewSymbol("_"), have)
	args := make([]ir.Temp, len(wp))
	for i := range wp {
		v, k, ok := child.convertTo(at, in[i], wp[i], hp[i])
		if !ok || k != hp[i] {
			return ir.NoTemp, false
		}
		args[i] = v
	}
	call := ir.NewIndirectCall(pos, f.NewTemp(), ir.OrdinaryCall, inner, args...)
	child.b.Append(call)
	child.side(call.Dst(), irScalarSide{k: funcResult(have), deferrable: true})
	var result ir.Temp
	if funcResult(want) == kindUnit && bl.resultDropped(at, have) {
		// The call nobody reads is the dropped statement (irdiscard.go),
		// and the adapter answers Unit.
		u := ir.NewUnit(pos, f.NewTemp())
		child.b.Append(u)
		result = u.Dst()
	} else {
		var rk kind
		var ok bool
		result, rk, ok = child.convertTo(at, call.Dst(), funcResult(have), funcResult(want))
		if !ok || rk != funcResult(want) {
			return ir.NoTemp, false
		}
	}
	child.b.SetTerm(ir.NewReturn(pos, result))
	bl.g.irRequireLint(f, "a function value widening adapter")
	n := ir.NewFuncValue(pos, bl.f.NewTemp(), f, fn)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: want})
	return n.Dst(), true
}

// resultDropped reports whether the function value at, of kind have, is
// called where its result is dropped: have answers another kind than
// Unit, and the checker recorded that at's position wants a function
// answering Unit (analysis.Conversion.DropsResult). funcWiden wraps such a
// function in an adapter that answers Unit, and Iter.each, which drops
// every result, takes as it is one whose `break` the adapter would hide.
func (bl *irScalarBuilder) resultDropped(at ast.Node, have kind) bool {
	if have.tag != tagFunc || funcResult(have) == kindUnit {
		return false
	}
	rec := bl.conversionAt(at)
	return rec != nil && rec.DropsResult()
}
