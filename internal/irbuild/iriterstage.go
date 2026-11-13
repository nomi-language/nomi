package irbuild

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// THE REST OF std/iter's ADAPTERS AND MATERIALIZERS, each one ir.Iter the VM
// drives through rt's Seq function of the same name: `drop`, `take_while`,
// `drop_while`, `cycle`, `each`, `to_set`, `to_vector`, `to_map`, `flat_map`, `flatten`,
// `chunks`, `windows` and `chunk_by`, and the constructors `iterate` and `repeat`.
// rt's functions state std's bodies (seqsrc.go, seqterm.go).
//
// `take_while`, `drop_while`, `each` and `flat_map` take a callback lowered
// under the signalling form (`break` / `continue` in the lambda or the named
// function) and append their signalling operation; a signalling callback
// passed to any other operation here declines.

// iterAppend appends one Iter node of result kind k.
func (bl *irScalarBuilder) iterAppend(at ast.Node, op ir.IterOp, over ir.IterDomain, k kind, operands ...ir.Temp) ir.Temp {
	n := ir.NewIter(bl.g.irNodePos(at), bl.f.NewTemp(), op, over, operands...)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: k})
	return n.Dst()
}

// iterAppendSignalling is iterAppend for a stage over a sequence whose
// callback may signal: the signalling form when it does.
func (bl *irScalarBuilder) iterAppendSignalling(at ast.Node, op ir.IterOp, signalling bool, k kind, operands ...ir.Temp) ir.Temp {
	if !signalling {
		return bl.iterAppend(at, op, ir.IterOverSeq, k, operands...)
	}
	n := ir.NewIterSignalling(bl.g.irNodePos(at), bl.f.NewTemp(), op, ir.IterOverSeq, operands...)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: k})
	return n.Dst()
}

// iterPlainCallback reports whether the callback operand is a function of
// one parameter of kind param, lowered without a control signal.
func (bl *irScalarBuilder) iterPlainCallback(args irQualArgs, i int, param kind) (kind, bool) {
	fk := args.kinds[i]
	if fk.tag != tagFunc || len(funcParams(fk)) != 1 || funcParams(fk)[0] != param {
		return kindInvalid, false
	}
	if bl.iterSignalling(args, i) {
		return kindInvalid, false
	}
	return funcResult(fk), true
}

// iterSignalling reports whether callback operand i was lowered under the
// adapter's signalling form (`break` / `continue` in the lambda).
func (bl *irScalarBuilder) iterSignalling(args irQualArgs, i int) bool {
	// Through the Copy irQualLowerArgs holds a final operand in inside an
	// assertion subject, to the lambda itself.
	plan := bl.callablePlan(args.temps[i])
	return (plan != nil && plan.ctl != irCtlNone) || bl.namedCtl(args.temps[i]) != irCtlNone
}

// namedCtl is the signalling form of the iter-sensitive named function temp
// holds a reference to, through the same plain aliases callablePlan follows,
// or irCtlNone.
func (bl *irScalarBuilder) namedCtl(temp ir.Temp) irCtlForm {
	for {
		switch n := bl.f.Def(temp).(type) {
		case *ir.Bind:
			temp = n.Src()
		case *ir.Copy:
			if int(n.Dst()) >= len(bl.sides) || bl.sides[n.Dst()].copy == irCopyNone {
				return irCtlNone
			}
			temp = n.Src()
		case *ir.Ref:
			if int(n.Dst()) >= len(bl.sides) {
				return irCtlNone
			}
			return bl.sides[n.Dst()].ctl
		default:
			return irCtlNone
		}
	}
}

// iterSignalledCallback is iterPlainCallback for take_while, drop_while, each
// and flat_map, whose callbacks may signal: rt's SeqTakeWhileCtl,
// SeqDropWhileCtl, SeqEachCtl and SeqFlatMapCtl drive them.
func (bl *irScalarBuilder) iterSignalledCallback(args irQualArgs, i int, param kind) (kind, bool, bool) {
	fk := args.kinds[i]
	if fk.tag != tagFunc || len(funcParams(fk)) != 1 || funcParams(fk)[0] != param {
		return kindInvalid, false, false
	}
	return funcResult(fk), bl.iterSignalling(args, i), true
}

// iterStage lowers the operations above over an already-viewed source src of
// element kind elem. handled is false for every other method.
func (bl *irScalarBuilder) iterStage(t *ast.Call, args irQualArgs, method string, src ir.Temp, elem kind) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, true }
	seq := seqKindIn(bl.g, elem)
	switch method {
	case "drop":
		if args.kinds[1] != kindInt {
			return no()
		}
		return bl.iterAppend(t, ir.IterDrop, ir.IterOverSeq, seq, src, args.temps[1]), seq, true, true
	case "take_while":
		r, signalling, ok := bl.iterSignalledCallback(args, 1, elem)
		if !ok || r != kindBool {
			return no()
		}
		return bl.iterAppendSignalling(t, ir.IterTakeWhile, signalling, seq, src, args.temps[1]), seq, true, true
	case "drop_while":
		r, signalling, ok := bl.iterSignalledCallback(args, 1, elem)
		if !ok || r != kindBool {
			return no()
		}
		return bl.iterAppendSignalling(t, ir.IterDropWhile, signalling, seq, src, args.temps[1]), seq, true, true
	case "cycle":
		return bl.iterAppend(t, ir.IterCycle, ir.IterOverSeq, seq, src), seq, true, true
	case "each":
		_, signalling, ok := bl.iterSignalledCallback(args, 1, elem)
		if !ok {
			return no()
		}
		return bl.iterAppendSignalling(t, ir.IterEach, signalling, kindUnit, src, args.temps[1]), kindUnit, true, true
	case "to_set":
		k := bl.g.setKindOf(elem)
		if !irRetainedSetKind(k) {
			return no()
		}
		return bl.iterAppend(t, ir.IterToSet, ir.IterOverSeq, k, src), k, true, true
	case "to_vector":
		// elem is a lowered value's, in the domain, which a Vector holds
		// whatever it is (irRetainedValueKind's Vector arm).
		k := bl.g.vectorKindOf(elem)
		return bl.iterAppend(t, ir.IterToVector, ir.IterOverSeq, k, src), k, true, true
	case "to_map":
		if elem.tag != tagTuple || elem.comp == nil || len(elem.comp.parts) != 2 {
			return no()
		}
		k := bl.g.mapKind(elem.comp.parts[0], elem.comp.parts[1])
		if !irRetainedMapKind(k) {
			return no()
		}
		return bl.iterAppend(t, ir.IterToMap, ir.IterOverSeq, k, src), k, true, true
	case "flat_map":
		r, signalling, ok := bl.iterSignalledCallback(args, 1, elem)
		if !ok {
			return no()
		}
		if inner, viewed := bl.innerSourceElem(r); viewed {
			// `fn s -> s` answering a String, a Range, a Set or a Vector: each
			// result is mapped, then viewed as the Iter it is.
			view, ok := bl.sourceViewFunc(t, r, inner)
			if !ok {
				return no()
			}
			k := seqKindIn(bl.g, inner)
			mapped := bl.iterAppendSignalling(t, ir.IterMap, signalling, seqKindIn(bl.g, r), src, args.temps[1])
			return bl.iterAppend(t, ir.IterFlatMap, ir.IterOverSeq, k, mapped, view), k, true, true
		}
		if r.comp == nil || len(r.comp.parts) != 1 {
			return no()
		}
		inner := r.comp.parts[0]
		k := seqKindIn(bl.g, inner)
		switch {
		case irHeldListKind(r):
			return bl.iterAppendSignalling(t, ir.IterFlatMapList, signalling, k, src, args.temps[1]), k, true, true
		case irRetainedSeqKind(r):
			return bl.iterAppendSignalling(t, ir.IterFlatMap, signalling, k, src, args.temps[1]), k, true, true
		}
		return no()
	case "flatten":
		if inner, viewed := bl.innerSourceElem(elem); viewed {
			// A source of Strings, Ranges, Sets or Vectors: each element
			// viewed as the Iter it is, then materialized.
			view, ok := bl.sourceViewFunc(t, elem, inner)
			if !ok {
				return no()
			}
			k := listKindIn(bl.g, inner)
			irMustHold(irHeldListKind(k), "flatten", k)
			flat := bl.iterAppend(t, ir.IterFlatMap, ir.IterOverSeq, seqKindIn(bl.g, inner), src, view)
			return bl.iterAppend(t, ir.IterToList, ir.IterOverSeq, k, flat), k, true, true
		}
		if elem.comp == nil || len(elem.comp.parts) != 1 {
			return no()
		}
		inner := elem.comp.parts[0]
		k := listKindIn(bl.g, inner)
		irMustHold(irHeldListKind(k), "flatten", k)
		switch {
		case elem.tag == tagList:
			return bl.iterAppend(t, ir.IterFlattenList, ir.IterOverSeq, k, src), k, true, true
		case elem.tag == tagSeq:
			return bl.iterAppend(t, ir.IterFlatten, ir.IterOverSeq, k, src), k, true, true
		}
		return no()
	case "chunks", "windows", "chunk_by":
		chunk := listKindIn(bl.g, elem)
		irMustHold(irHeldListKind(chunk), method, chunk)
		k := seqKindIn(bl.g, chunk)
		if method != "chunk_by" {
			if args.kinds[1] != kindInt {
				return no()
			}
			op := ir.IterChunks
			if method == "windows" {
				op = ir.IterWindows
			}
			return bl.iterAppend(t, op, ir.IterOverSeq, k, src, args.temps[1]), k, true, true
		}
		// The machine compares keys as `==` does, so an interface-valued key
		// compares by its run-time type.
		if _, ok := bl.iterPlainCallback(args, 1, elem); !ok {
			return no()
		}
		return bl.iterAppend(t, ir.IterChunkBy, ir.IterOverSeq, k, src, args.temps[1]), k, true, true
	}
	return ir.NoTemp, kindInvalid, false, false
}

// innerSourceElem is the element a flat_map result or a flatten element of
// kind k pushes when k is a source the view reads rather than a List or an
// Iter: a String, Bytes, a Range, a Set, a Vector, a Maybe, a Map or a user
// source. Each such value is the machine's, with no expression the checker
// typed against an Iter, so its kind names its source (viewSourceOfKind).
func (bl *irScalarBuilder) innerSourceElem(k kind) (kind, bool) {
	vs, ok := bl.viewSourceOfKind(k)
	if !ok {
		return kindInvalid, false
	}
	switch vs.dom {
	case analysis.IterViewList, viewSeq:
		return kindInvalid, false
	case analysis.IterViewMap:
		if !irRetainedMapKind(k) {
			return kindInvalid, false
		}
	}
	return vs.elem, true
}

// sourceViewFunc is a function value from a value of kind sk to the Iter of
// elem it is (seqView's view, read from the kind), for flat_map and flatten
// to view each inner source with.
func (bl *irScalarBuilder) sourceViewFunc(at ast.Node, sk, elem kind) (ir.Temp, bool) {
	pos := bl.g.irNodePos(at)
	f := ir.NewFunc(pos, "view")
	sh := &irFuncShell{fn: f, syms: map[string]*ir.Symbol{}, params: map[string]ir.Temp{}, patternOK: true}
	sh.frame = newIRFuncFrame(f)
	sh.entry = f.NewBlock(pos, "entry")
	child := &irScalarBuilder{g: bl.g, sh: sh, f: f, b: sh.entry, parent: bl, bound: map[string]ir.Temp{}, boundK: map[string]kind{}, unwritten: true}
	param := bl.g.irAddParam(f, ir.NewSymbol("source"), sk)
	v, ok := child.seqView(at, param, sk, elem)
	if !ok {
		return ir.NoTemp, false
	}
	child.b.SetTerm(ir.NewReturn(pos, v))
	bl.g.irRequireLint(f, "a source view function")
	n := ir.NewFuncValue(pos, bl.f.NewTemp(), f)
	bl.b.Append(n)
	bl.side(n.Dst(), irScalarSide{k: funcKindIn(bl.g, []kind{sk}, seqKindIn(bl.g, elem))})
	return n.Dst(), true
}

// iterConstructor lowers `Iter.iterate(seed, step)` and `Iter.repeat(x)`:
// sources with no view.
func (bl *irScalarBuilder) iterConstructor(t *ast.Call, args irQualArgs, method string) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if method == "repeat" {
		if len(args.temps) != 1 || !irCallOperandKind(args.kinds[0]) {
			return no()
		}
		k := seqKindIn(bl.g, args.kinds[0])
		return bl.iterAppend(t, ir.IterRepeat, ir.IterOverNothing, k, args.temps[0]), k, false, true
	}
	if len(args.temps) != 2 || !irCallOperandKind(args.kinds[0]) {
		return no()
	}
	elem := args.kinds[0]
	if fk := args.kinds[1]; fk.tag == tagFunc && len(funcParams(fk)) == 1 && funcParams(fk)[0] != elem {
		// `Iter.iterate((7 as Display), fn x -> x)`: the seed enters the
		// step's parameter, an interface it implements, as an argument
		// enters a parameter.
		v, k, ok := bl.coerceEmpty(t.Args[0], args.temps[0], elem, funcParams(fk)[0])
		if !ok {
			return no()
		}
		args.temps[0], args.kinds[0], elem = v, k, k
	}
	r, signalling, ok := bl.iterSignalledCallback(args, 1, elem)
	if !ok || r != elem {
		return no()
	}
	k := seqKindIn(bl.g, elem)
	if signalling {
		// `break v` emits v and stops; a bare `break` stops (rt.IterateEachCtl).
		n := ir.NewIterSignalling(bl.g.irNodePos(t), bl.f.NewTemp(), ir.IterIterate, ir.IterOverNothing, args.temps[0], args.temps[1])
		bl.b.Append(n)
		bl.side(n.Dst(), irScalarSide{k: k})
		return n.Dst(), k, false, true
	}
	return bl.iterAppend(t, ir.IterIterate, ir.IterOverNothing, k, args.temps[0], args.temps[1]), k, false, true
}
