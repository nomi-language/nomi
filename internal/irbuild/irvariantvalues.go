package irbuild

import (
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irSlotlessPayload is a payload of Unit or of a zero-sized marker
// (`Ping(Unit)`, `Marked(Mark)`, `Tagged{m: Mark}`): it is stored nowhere
// (assignSlots) and read back from its type alone (irSlotlessValue). It is
// the one rule for which payloads have no slot, so the layout, the
// retention walk below and every read agree. Any other payload has a slot,
// a field-less struct or a tuple of Units included: the VM builds that value
// as it builds any record.
func irSlotlessPayload(k kind) bool {
	return k == kindUnit || k.tag == tagNamed && irRetainedMarker(k.def)
}

// irRetainedEnumKind reports whether the VM carries values of enum d.
func irRetainedEnumKind(d *typeDef) bool {
	if d == nil {
		return false
	}
	return d.retainedEnum.answer("irRetainedEnumKind", d, func() bool { return irRetainedEnumKindIn(d, nil) })
}

// irRetainedEnumKindIn is irRetainedEnumKind inside a walk already deciding
// the types on outer (irNominalCoinductive).
func irRetainedEnumKindIn(d *typeDef, outer []*typeDef) bool {
	if d == nil || !d.isEnum || !d.lowerable || d.rtOpaque || len(d.variants) == 0 {
		return false
	}
	for _, v := range d.variants {
		switch v.kind {
		case "bare":
			if len(v.payloads) != 0 {
				return false
			}
		case "struct":
			// Struct-shaped variants carry scalar-leaf fields and retained
			// structs. A user struct or enum that reaches this enum back sits
			// in a boxed slot and is decided co-inductively
			// (irNominalCoinductive), so its check never re-enters this one.
			for _, p := range v.payloads {
				if irSelfPayload(d, p.k) || irSlotlessPayload(p.k) {
					// `Let{value: Expr, body: Expr}`: the enum itself, held
					// by reference; the layout does not recurse.
					continue
				}
				if on, ok := irHandleOnWalk(p.k, append(outer, d)); on {
					// `Get {reply: Channel<Request>}` inside Request.
					if !ok {
						return false
					}
					continue
				}
				if p.slot >= 0 && p.slot < len(d.slots) && irCyclicNominal(p.k, d.slots[p.slot].boxed, outer) {
					if !irNominalCoinductive(p.k, append(outer, d)) {
						return false
					}
					continue
				}
				if d.preludeOf == nil && irCyclicDistinct(p.k, append(outer, d)) {
					if !irDistinctCoinductive(p.k, append(outer, d)) {
						return false
					}
					continue
				}
				if reaches, ok := irReachingPayload(d, p.k, outer); reaches {
					if !ok {
						return false
					}
					continue
				}
				if p.slot < 0 || p.slot >= len(d.slots) || d.slots[p.slot].boxed {
					return false
				}
				// A user enum in an unboxed slot (`op: Op`): the slot is
				// unboxed only when the payload cannot reach this enum
				// back, so its own check never re-enters this one.
				userEnum := p.k.tag == tagNamed && p.k.def != nil && p.k.def.isEnum && p.k.def.preludeOf == nil && irRetainedEnumKind(p.k.def)
				if !(irRetainedLeafKind(p.k) || irHandleFieldKind(p.k) || irStructPayload(p.k) || userEnum ||
					(d.preludeOf == nil && irPreludeVariantField(d, p.k, outer)) || (d.preludeOf == nil && irSeqPayload(d, p.k, outer)) ||
					(d.preludeOf == nil && irNominalListPayload(p.k, append(outer, d))) ||
					(d.preludeOf == nil && irAcyclicValuePayload(p.k, append(outer, d)))) {
					return false
				}
			}
		case "embedded":
			if d.preludeOf != nil || !irRetainedEmbedIn(d, &v, outer) {
				return false
			}
		case "positional":
			if len(v.payloads) != 1 {
				return false
			}
			// The slot first: a payload that reaches this enum back sits in
			// a boxed slot. A user struct or enum there is decided
			// co-inductively (irNominalCoinductive), and the other boxed
			// payload admitted is a tuple naming the enum itself
			// (irSelfTuplePayload), which compares kinds without re-entering.
			// The VM holds records by reference, so a boxed slot's value is
			// built and read as any other's.
			payload := v.payloads[0].k
			if irSelfPayload(d, payload) || irSlotlessPayload(payload) {
				continue
			}
			if on, ok := irHandleOnWalk(payload, append(outer, d)); on {
				// `Ask Channel<Msg>` inside Msg.
				if !ok {
					return false
				}
				continue
			}
			if slot := v.payloads[0].slot; d.preludeOf == nil && slot >= 0 && slot < len(d.slots) && irCyclicNominal(payload, d.slots[slot].boxed, outer) {
				if !irNominalCoinductive(payload, append(outer, d)) {
					return false
				}
				continue
			}
			if d.preludeOf == nil && irCyclicDistinct(payload, append(outer, d)) {
				// `Neg(Boxed)` for `type Boxed Expr`.
				if !irDistinctCoinductive(payload, append(outer, d)) {
					return false
				}
				continue
			}
			if reaches, ok := irReachingPayload(d, payload, outer); reaches {
				if !ok {
					return false
				}
				continue
			}
			if slot := v.payloads[0].slot; slot < 0 || slot >= len(d.slots) || (d.slots[slot].boxed && !irSelfTuplePayload(d, payload)) {
				return false
			}
			// A user enum in an unboxed slot (`Wrapped Wrapper<Int>`), as a
			// struct-shaped variant's field admits one.
			userEnum := d.preludeOf == nil && payload.tag == tagNamed && payload.def != nil && payload.def.isEnum && payload.def.preludeOf == nil && irRetainedEnumKind(payload.def)
			if d.preludeOf == nil && irSeqPayload(d, payload, outer) {
				continue
			}
			if d.preludeOf == nil && irNominalListPayload(payload, append(outer, d)) {
				continue
			}
			if d.preludeOf == nil && irAcyclicValuePayload(payload, append(outer, d)) {
				continue
			}
			if !userEnum && !irRetainedLeafKind(payload) && !isDecimalKind(payload) && !irHandleFieldKind(payload) &&
				!irRetainedVectorKind(payload) && !irRetainedSetKind(payload) &&
				!(d.preludeOf != nil && irRetainedPreludePayload(payload)) && !irSelfContainerPayload(d, payload) && !irSelfTuplePayload(d, payload) && !irEnumContainerPayload(d, payload) && !(d.preludeOf == nil && (irLeafTupleKind(payload) || irStructPayload(payload) || irFlatPayload(payload))) {
				return false
			}
		default:
			return false
		}
	}
	return true
}

// irReachingPayload decides a user enum's payload that reaches a type the
// walk is deciding, d among them: `Node(Set<Tree>)`, `Node(Option<Tree<T>>)`,
// `Node {kids: List<Tree<T>>}`, `O(Even<T>)` inside Even's own payload. Such
// a payload is decided with the walk's stack, co-inductively, as a struct
// field that reaches its struct is (irRecursiveFieldKind), and never through
// a stack-less predicate, which would restart the walk at d and never end.
// reaches is false for a payload that reaches nothing on the walk, or holds a
// channel or task handle (left to the channel field rule), and the caller
// decides it as before.
func irReachingPayload(d *typeDef, k kind, outer []*typeDef) (reaches, ok bool) {
	walk := append(outer[:len(outer):len(outer)], d)
	if d.preludeOf != nil || irHoldsConcHandle(k, 0) || !irKindReaches(k, walk) {
		return false, false
	}
	return true, irSelfTuplePayload(d, k) || irSelfContainerPayload(d, k) || irSeqPayload(d, k, outer) ||
		irNominalListPayload(k, walk) || irPreludeVariantField(d, k, outer) || irRecursiveFieldKind(k, walk)
}

// irSeqPayload admits a lowered sequence as a user enum's payload
// (`Lazy Iter<Int>`, `Kids Iter<Tree>`), held as its closure. An element that
// is a user struct or enum is decided co-inductively with d on the walk, so an
// enum whose payload iterates over itself does not recurse; any other element
// must name no declared type at any depth, so irRetainedValueKind cannot
// re-enter d.
func irSeqPayload(d *typeDef, k kind, outer []*typeDef) bool {
	if k.tag != tagSeq || k.comp == nil || len(k.comp.parts) != 1 {
		return false
	}
	e := k.comp.parts[0]
	if e == kindUnit {
		return true
	}
	if e.tag == tagNamed && e.def != nil && e.def.preludeOf == nil && !e.def.isDistinct &&
		e.def.genStructOf == nil && e.def.genericOf == nil {
		return irNominalCoinductive(e, append(outer, d))
	}
	var declared func(k kind) bool
	declared = func(k kind) bool {
		if k.def != nil {
			return true
		}
		if k.comp != nil {
			for _, p := range k.comp.parts {
				if declared(p) {
					return true
				}
			}
		}
		return false
	}
	return !declared(e) && irRetainedValueKind(e)
}

// irPreludeVariantField is a user enum's struct-shaped variant field that is an
// Option or Result (`List {filter: Option<Status>}`) over scalar leaves, lists,
// Unit and user enums without embedded variants: the field a struct admits
// (irUserStructFieldKind). A user enum payload is decided co-inductively with
// d on the walk, so `Node {next: Option<Tree>}` inside Tree does not recurse.
func irPreludeVariantField(d *typeDef, k kind, outer []*typeDef) bool {
	if k.tag != tagNamed || k.def == nil || k.def.preludeOf == nil || !k.def.isEnum || !k.def.lowerable || len(k.def.variants) == 0 {
		return false
	}
	walk := append(append([]*typeDef(nil), outer...), d)
	for _, v := range k.def.variants {
		for _, p := range v.payloads {
			switch {
			case irRetainedLeafKind(p.k), irRetainedListKind(p.k), p.k == kindUnit:
			case p.k.tag == tagNamed && p.k.def != nil && p.k.def.isEnum && p.k.def.preludeOf == nil && !irEnumEmbeds(p.k.def):
				if !irNominalCoinductive(p.k, walk) {
					return false
				}
			default:
				return false
			}
		}
	}
	return true
}

// irCyclicNominal reports whether a payload or field of kind k is a user
// struct or enum reached back through a cycle: it sits in a boxed slot,
// which is how the layout breaks a recursive type, or it names a
// type the walk is already deciding. The VM holds every record by
// reference, so the recursion is in the values and not in the layout.
func irCyclicNominal(k kind, boxed bool, outer []*typeDef) bool {
	if k.tag != tagNamed || k.def == nil || k.def.preludeOf != nil || k.def.isDistinct ||
		k.def.genStructOf != nil {
		return false
	}
	if boxed {
		return true
	}
	for _, o := range outer {
		if o == k.def {
			return true
		}
	}
	return false
}

// irCyclicDistinct is an enum payload that is a distinct reaching a type the
// walk is deciding (`Neg(Boxed)` for `type Boxed Expr` inside Expr), which
// irDistinctCoinductive decides with the walk's stack.
func irCyclicDistinct(k kind, deciding []*typeDef) bool {
	return irDeclaredDistinct(k) && irKindReaches(k, deciding)
}

// irNominalCoinductive decides a user struct or enum co-inductively: one the
// walk is already deciding (on outer) is assumed retained, so `enum Loop {
// Go Cell }` beside `struct Cell { next: Loop }` is decided once, each type
// assuming the other.
func irNominalCoinductive(k kind, outer []*typeDef) bool {
	for _, o := range outer {
		if o == k.def {
			return true
		}
	}
	if k.def.isEnum {
		return irRetainedEnumKindIn(k.def, outer)
	}
	return irRetainedStructKindIn(k.def, outer)
}

// irSelfPayload is a user enum's payload that is the enum itself
// (`Link Chain`, `Let{value: Expr}`). The VM holds every variant value by
// reference, so the recursion is in the values and not in the layout.
func irSelfPayload(d *typeDef, k kind) bool {
	return d.preludeOf == nil && k.tag == tagNamed && k.def == d
}

// irSelfContainerPayload admits an enum's `List<Self>` or
// `Map<String, Self>` payload: std/json's `Arr` and `Obj`, and a user enum
// written the same way. The rt type holds the list or map in its own slot,
// and the VM holds a list and map of variant values, so the recursion is in
// the values and not in the layout.
func irSelfContainerPayload(d *typeDef, k kind) bool {
	if d.preludeOf != nil || k.comp == nil {
		return false
	}
	self := named(d)
	switch k.tag {
	case tagList:
		return len(k.comp.parts) == 1 && k.comp.parts[0] == self
	case tagMap:
		return len(k.comp.parts) == 2 && k.comp.parts[0] == kindString && k.comp.parts[1] == self
	}
	return false
}

// irSelfTuplePayload admits a user enum's tuple payload whose parts are
// scalar leaves or the enum itself: a tree's `Node (Tree, Int, Tree)`. The
// variant's reference slot holds the tuple and the tuple holds variant
// values, so, as for irSelfContainerPayload, the recursion is in the values
// and not in the layout.
func irSelfTuplePayload(d *typeDef, k kind) bool {
	if d.preludeOf != nil || k.tag != tagTuple || k.comp == nil || len(k.comp.parts) < 2 {
		return false
	}
	self, selfSeen := named(d), false
	for _, p := range k.comp.parts {
		switch {
		case p == self:
			selfSeen = true
		case irScalarLeafKind(p) && p.def == nil:
		default:
			return false
		}
	}
	return selfSeen
}

// irFlatPayload admits a user enum's positional payload whose own shape
// cannot reach the enum back: a distinct over a tuple, map or list of scalar
// leaves (`Coord Pair`, `Counts Kvs`), a prelude instance over scalar leaves
// (`Inner Option<Int>`), a function over scalar leaves (`Computation (Int) ->
// Int`) and a local interface's existential (`Render Renderable`). Each is
// held in the variant's reference slot.
func irFlatPayload(k kind) bool {
	leaves := func(parts []kind) bool {
		for _, p := range parts {
			if !irScalarLeafKind(p) || p.def != nil {
				return false
			}
		}
		return true
	}
	switch {
	case irHeldKind(k):
		return true
	case k.tag == tagFunc && k.comp != nil:
		return leaves(k.comp.parts)
	case k.tag == tagNamed && k.def != nil && k.def.preludeOf != nil:
		return leaves(k.def.preludeArgs) && irRetainedEnumKind(k.def)
	case k.tag == tagNamed && k.def != nil && irCompositeDistinct(k.def):
		in := k.def.inner
		return in.comp != nil && in.tag != tagFunc && leaves(in.comp.parts)
	}
	return false
}

// irAcyclicValuePayload admits a user enum's payload of any value the VM
// carries (`Has Option<Option<Int>>`, `Has (Shape, String)`, `Has
// Option<Result<Int, String>>`) that reaches no type the walk is deciding.
// The VM holds the payload in the variant's slot as it holds any operand,
// and a payload that reaches the enum back is left to the self and
// co-inductive arms, so deciding this one cannot re-enter the walk.
//
// A channel or task handle the payload holds, at any depth (`Both
// (Channel<Int>, Int)`), must pass the channel field rule
// (irHandleFieldKind): irKindReaches does not look through a handle's
// element, so `Ask {reply: Channel<Request>}` inside Request would recurse,
// and the rule refuses a handle whose element leads back.
func irAcyclicValuePayload(k kind, deciding []*typeDef) bool {
	return irHeldHandlesEnd(k, 0) && !irKindReaches(k, deciding) && irCallableValueKind(k)
}

// irHeldHandlesEnd reports whether every channel or task handle k is, or
// holds in a component or a type argument, passes irHandleFieldKind, the
// walk irHoldsConcHandle makes.
func irHeldHandlesEnd(k kind, depth int) bool {
	if depth > 16 {
		return false
	}
	if _, _, isChannel := channelElem(k); isChannel {
		return irHandleFieldKind(k)
	}
	if _, isTask := taskElem(k); isTask {
		return irHandleFieldKind(k)
	}
	parts := kindParts(k)
	if k.def != nil && k.def.genericOf != nil {
		parts = k.def.genericArgs
	}
	for _, p := range parts {
		if !irHeldHandlesEnd(p, depth+1) {
			return false
		}
	}
	return true
}

// irHoldsConcHandle reports whether k is, or holds in a component or a type
// argument, a channel or task handle. depth bounds the walk, which only
// descends through structural parts and type arguments.
func irHoldsConcHandle(k kind, depth int) bool {
	if depth > 16 {
		return true
	}
	if _, _, isChannel := channelElem(k); isChannel {
		return true
	}
	if _, isTask := taskElem(k); isTask {
		return true
	}
	parts := kindParts(k)
	if k.def != nil && k.def.genericOf != nil {
		parts = k.def.genericArgs
	}
	for _, p := range parts {
		if irHoldsConcHandle(p, depth+1) {
			return true
		}
	}
	return false
}

// irStructPayload is a retained struct carried positionally by a user enum
// (`Wrap Circle`). A retained struct's fields exclude enums, so no layout
// recursion follows.
func irStructPayload(k kind) bool {
	return k.tag == tagNamed && k.def != nil && irRetainedStructKind(k.def)
}

// irEnumContainerPayload admits a user enum's List or Map payload over scalar
// leaves (`Arr List<Int>`, `Obj Map<String, Int>`). The value sits in the
// variant's own slot, as a leaf does, and the container holds no nominal
// value, so no layout recursion follows.
func irEnumContainerPayload(d *typeDef, k kind) bool {
	if d.preludeOf != nil || k.comp == nil {
		return false
	}
	for _, p := range k.comp.parts {
		if !irScalarLeafKind(p) || p.def != nil {
			return false
		}
	}
	switch k.tag {
	case tagList:
		return irRetainedListKind(k)
	case tagMap:
		return irRetainedMapKind(k)
	}
	return false
}

// irNominalListPayload admits a user enum's List payload of any element a
// struct field of the same type admits (irComposedFieldKind), user structs and
// enums among them (`Poly List<Point>`). A declared element is decided
// co-inductively with the walk, so an element that holds the enum back does
// not recurse. The VM holds the list in the variant's slot.
func irNominalListPayload(k kind, deciding []*typeDef) bool {
	return k.tag == tagList && irComposedFieldKind(k, deciding)
}

// irRetainedEmbed admits an `embeds` variant of a retained struct, or of a
// distinct over a value, in its slot, or of a zero-sized marker, which has
// no slot.
func irRetainedEmbed(d *typeDef, v *variantDef) bool {
	return irRetainedEmbedIn(d, v, nil)
}

// irRetainedEmbedIn is irRetainedEmbed inside a walk already deciding the
// types on outer. The embedded type is decided with d on the walk, so a
// struct whose fields reach d back (`struct Circle { inner: Option<Shape> }`,
// `kids: List<Shape>`, or the same through `type Wrapped Circle`) is decided
// once, each type assuming the other, as a positional payload's is
// (irNominalCoinductive). The slot may be boxed: the layout boxes it to
// break that cycle, and the VM holds the embedded record by reference
// either way.
func irRetainedEmbedIn(d *typeDef, v *variantDef, outer []*typeDef) bool {
	if v.embeds == nil || len(v.payloads) != 1 || v.payloads[0].k != named(v.embeds) {
		return false
	}
	slot := v.payloads[0].slot
	if irRetainedMarker(v.embeds) {
		return slot < 0
	}
	// A struct or a distinct over a value: the VM's enum value is the
	// embedded value itself, a distinct boxed as its own record.
	if slot < 0 || slot >= len(d.slots) {
		return false
	}
	walk := append(outer[:len(outer):len(outer)], d)
	if v.embeds.isDistinct {
		return !v.embeds.rtOpaque && irDistinctCoinductive(named(v.embeds), walk)
	}
	return !v.embeds.isEnum && irNominalCoinductive(named(v.embeds), walk)
}

// embedWiden widens a value of an embedded type into its `embeds` variant:
// the tag and the value in its slot, or the tag alone for a marker. The widened literal is mobile and a marker's source is not
// an operand of it, so a source with effects (`Wrapped(load())`) is forced
// into a temporary first.
func (bl *irScalarBuilder) embedWiden(at ast.Node, src ir.Temp, d *typeDef, v *variantDef) (ir.Temp, kind, bool) {
	if !bl.effectFree(src) {
		c := ir.NewCopy(bl.g.irNodePos(at), bl.f.NewTemp(), src)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: named(v.embeds), copy: irCopyForce})
		src = c.Dst()
	}
	payload := src
	if v.payloads[0].slot < 0 {
		payload = ir.NoTemp
	}
	make := ir.NewMakeVariantEmbed(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(d), v.nomi,
		bl.g.irTypeSym(v.embeds), payload)
	bl.b.Append(make)
	k := named(d)
	bl.side(make.Dst(), irScalarSide{k: k, pureMake: true})
	return make.Dst(), k, true
}

// effectFree reports whether the current block defines t without effects: a
// constant, a local read, a forced copy or a pure construction.
func (bl *irScalarBuilder) effectFree(t ir.Temp) bool {
	// A parameter of the function being built arrives as a value: the
	// adapter closure irfuncwiden.go builds widens its parameters into an
	// `embeds` enum directly.
	for _, p := range bl.f.Params() {
		if p.Temp == t {
			return true
		}
	}
	instrs := bl.b.Instrs()
	for i := len(instrs) - 1; i >= 0; i-- {
		def, ok := instrs[i].(interface{ Dst() ir.Temp })
		if !ok || def.Dst() != t {
			continue
		}
		switch n := instrs[i].(type) {
		case *ir.Const, *ir.Bind:
			return true
		case *ir.Ref:
			return n.Kind() == ir.RefLocal
		case *ir.Copy:
			return int(t) < len(bl.sides) && bl.sides[t].copy == irCopyForce
		case *ir.Make:
			return int(t) < len(bl.sides) && bl.sides[t].pureMake
		}
		return false
	}
	return false
}

// Prelude wrappers can carry one represented user enum. Its own payloads are
// scalar leaves, so this does not recursively admit nominal layouts.
func irRetainedPreludePayload(k kind) bool {
	if k == kindUnit || irRetainedRangeKind(k) || irByteValueKind(k) || isDecimalKind(k) || irHostHandleKind(k) || irConcHandleKind(k) || irContextKind(k) || irSupervisorKind(k) || irStreamKind(k) || irDynamicKind(k) || irTypeWitnessKind(k) || irRetainedLeafKind(k) || irRetainedListKind(k) || irRetainedVectorKind(k) || irLeafTupleKind(k) {
		return true
	}
	if irRetainedTupleKind(k) {
		// A tuple of retained values (`List.next_item`'s `(T, List<T>)`).
		return true
	}
	if k.tag == tagNamed && irCompositeDistinct(k.def) {
		// A distinct over a tuple, a list, a map or a function
		// (`Option<Pair>` for `type Pair (Int, String)`), held as its record.
		return true
	}
	if irRetainedSeqKind(k) {
		// A lowered sequence (`Some(xs |> Iter.map(f))`), held as its closure.
		return true
	}
	if irListTransportKind(k) {
		// A list of represented elements (`List<Option<Int>>`); Debug and
		// equality over the payload keep their own checks.
		return true
	}
	if elem, vector := vectorElem(k); vector && irCallOperandKind(elem) ||
		k.tag == tagList && k.comp != nil && len(k.comp.parts) == 1 && irCallOperandKind(k.comp.parts[0]) {
		// A List or Vector of any value the callable domain holds
		// (`Option<Vector<Int>>`, what `Vector.get` answers over a
		// grid; `Ok([f, g])`), as irRetainedValueKind admits one: the VM's
		// containers hold values of every kind.
		return true
	}
	if k.tag == tagMap && irRetainedMapKind(k) {
		// A map (`Result<Map<String, Int>, E>`), held as the map value.
		return true
	}
	if irRetainedSetKind(k) || irRetainedRecordKind(k) {
		// A set (`Option<Set<Int>>`) or an anonymous record
		// (`Option<{x: Int}>`), held as its record.
		return true
	}
	if k.tag == tagNamed && k.def != nil && !k.def.isEnum && irRetainedStructKind(k.def) {
		return true
	}
	if irDynamicContainerKind(k) {
		return true
	}
	if irHeldKind(k) {
		// A local interface's existential (`Fragment<Display>`): the VM
		// holds the concrete value in the variant's reference slot.
		return true
	}
	if k.tag == tagFunc && irCallableValueKind(k) {
		// A function value (`List.first(fns)`'s `Option<(Int) -> Int>`), held
		// in the variant's reference slot.
		return true
	}
	if k.tag == tagNamed && k.def != nil && k.def.preludeOf != nil && irRetainedEnumKind(k.def) {
		// One prelude wrapper inside another (`Some(Ok(99))`,
		// `Some(Outcome.Completed(5))`), to any depth: a prelude instance's
		// payload types are its arguments, a finite tree, so the check
		// terminates.
		for _, v := range k.def.variants {
			for _, p := range v.payloads {
				failure := p.k.tag == tagNamed && p.k.def != nil && p.k.def == namedPayloadDefs()[outcomeFailure]
				if p.k != kindUnit && !failure && !irRetainedPreludePayload(p.k) {
					return false
				}
			}
		}
		return true
	}
	return k.tag == tagNamed && k.def != nil && k.def.preludeOf == nil && irRetainedEnumKind(k.def)
}

// irEnumEmbeds reports whether an enum has an `embeds` variant.
func irEnumEmbeds(d *typeDef) bool {
	for _, v := range d.variants {
		if v.kind == "embedded" {
			return true
		}
	}
	return false
}

func (bl *irScalarBuilder) retainedVariant(field *ast.FieldAccess) (*typeDef, *variantDef, bool) {
	if field.Field == nil {
		return nil, nil, false
	}
	if d := bl.g.dotEnumDef(bl.g.dotOwners[field], field.Field.Name); d != nil {
		// A `.Variant` shorthand, whose enum the checked type names. See
		// dotEnumDef.
		if !irRetainedEnumKind(d) {
			return nil, nil, false
		}
		v := d.variant(field.Field.Name)
		return d, v, v != nil
	}
	nd := bl.g.variantOwnerDef(field.Object)
	if nd == nil || !irRetainedEnumKind(nd) {
		return nil, nil, false
	}
	v := nd.variant(field.Field.Name)
	return nd, v, v != nil
}

// variantOwnerDef is this gen's def of the type the owner of a written
// `Owner.Variant` names, by the declaration the checker resolved the
// owner's last name to: `Shape` in `Shape.Circle`, `shapes.Shape.Circle`
// and `json.Json.Int`, `Reading` in the namespaced `Probe.Reading.Spike`.
// Nil when that name is no type's.
func (g *gen) variantOwnerDef(owner ast.Node) *typeDef {
	switch o := owner.(type) {
	case *ast.TypeIdent:
		return g.typeDeclDef(g.checkedRef(o.Line, o.Col))
	case *ast.FieldAccess:
		if o.Field != nil {
			return g.typeDeclDef(g.checkedRef(o.Field.Line, o.Field.Col))
		}
	}
	return nil
}

// stdQualifiedOwnerDef is the std type a `mod.Type` qualifier names through a
// whole-module import (`random.Error`, the owner of
// `random.Error.OsEntropy`), by the declaration the checker resolved `Type`
// to (typeDeclDef), or nil.
func (bl *irScalarBuilder) stdQualifiedOwnerDef(n ast.Node) *typeDef {
	q, isFA := n.(*ast.FieldAccess)
	if !isFA || q.Field == nil {
		return nil
	}
	mod, isIdent := ast.QualifierIdent(q.Object)
	if !isIdent || bl.namesLocal(mod) {
		return nil
	}
	sym := bl.g.checkedRef(q.Field.Line, q.Field.Col)
	if sym == nil || !strings.HasPrefix(originOfType(sym.Type), "std/") {
		return nil
	}
	return bl.g.typeDeclDef(sym)
}

func (bl *irScalarBuilder) variantValue(at ast.Node, d *typeDef, v *variantDef, args []ir.Temp, pure bool) (ir.Temp, kind, bool, bool) {
	make := ir.NewMakeVariant(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(d), v.nomi, args)
	if v.kind == "struct" {
		var names []string
		for _, p := range v.payloads {
			names = append(names, p.nomi)
		}
		make = ir.NewMakeVariantFields(bl.g.irNodePos(at), make.Dst(), bl.g.irTypeSym(d), v.nomi, names, args)
	}
	bl.b.Append(make)
	k := named(d)
	bl.side(make.Dst(), irScalarSide{k: k, pureMake: pure})
	return make.Dst(), k, pure, true
}

// boolVariant lowers `Bool.True` and `Bool.False`, however the owner is
// written (`bool.Bool.True` through the module), by the variant the
// checker resolved the field to. Bool's representation forces the case:
// the machine's Bool is kindBool, with no enum def for retainedVariant to
// find, so its variant is a Bool constant rather than a variantValue.
// ok is false, with nothing lowered, for any other field.
func (bl *irScalarBuilder) boolVariant(field *ast.FieldAccess) (ir.Temp, kind, bool, bool) {
	if field.Field == nil {
		return ir.NoTemp, kindInvalid, false, false
	}
	sym := bl.g.checkedRef(field.Field.Line, field.Field.Col)
	if sym == nil || sym.Kind != analysis.SymbolEnumVariant || bl.g.project(sym.Type) != kindBool {
		return ir.NoTemp, kindInvalid, false, false
	}
	line, col := nodePos(field)
	return bl.boolConst(line, col, sym.Name == "True")
}

// boolConst is the Bool constant v at line and col.
func (bl *irScalarBuilder) boolConst(line, col int, v bool) (ir.Temp, kind, bool, bool) {
	c := ir.NewBool(bl.g.irPos(line, col), bl.f.NewTemp(), v)
	bl.b.Append(c)
	// Mobile, as every constant is: a constant reads no temporary and runs
	// nothing.
	return c.Dst(), kindBool, true, true
}

func (bl *irScalarBuilder) variantBare(field *ast.FieldAccess) (ir.Temp, kind, bool, bool) {
	d, v, ok := bl.retainedVariant(field)
	if !ok {
		return bl.genericVariantBare(field)
	}
	if v.kind == "embedded" && irRetainedMarker(v.embeds) {
		// `State.Expired` — an embedded marker named by its variant is the
		// marker widened into the enum, which has no storage to read.
		return bl.embedMarker(field, d, v)
	}
	if v.kind != "bare" {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.variantValue(field, d, v, nil, true)
}

// genericVariantBare builds a payload-free variant of a user generic enum
// where no expected type names the instance (`[Tree.Leaf, Tree.Node(2)]`), at
// the instance the checker solved for this site.
func (bl *irScalarBuilder) genericVariantBare(field *ast.FieldAccess) (ir.Temp, kind, bool, bool) {
	d, v, ok := bl.genericVariant(field, nil, kindInvalid)
	if ok && v.kind == "embedded" && irRetainedMarker(v.embeds) {
		return bl.embedMarker(field, d, v)
	}
	if !ok || v.kind != "bare" {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.variantValue(field, d, v, nil, true)
}

// genericDotBare builds `.Leaf` of a user generic enum at the instance the
// checker typed the dot at (`t: Tree<Int> = .Leaf`). field is the qualified
// spelling the dot abbreviates (qualifiedDot), a node the checker never saw,
// so genericVariantBare's reference lookup finds the template's variant
// there and no instance; the dot's own type names it. ok is false, with
// nothing lowered, for any other dot.
func (bl *irScalarBuilder) genericDotBare(t *ast.DotVariant, field *ast.FieldAccess) (ir.Temp, kind, bool, bool) {
	want := bl.g.checkedKind(t)
	if want.tag != tagNamed || want.def == nil || want.def.genericOf == nil {
		return ir.NoTemp, kindInvalid, false, false
	}
	d, v, ok := bl.genericVariant(field, nil, want)
	if ok && v.kind == "embedded" && irRetainedMarker(v.embeds) {
		return bl.embedMarker(field, d, v)
	}
	if !ok || v.kind != "bare" {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.variantValue(field, d, v, nil, true)
}

// embedMarker widens an embedded marker into its variant: the tag alone, as
// variantValue drops a zero-sized payload's slot. The VM answers the marker
// value itself, as it does for any widened embedded value.
func (bl *irScalarBuilder) embedMarker(at ast.Node, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	make := ir.NewMakeVariantEmbed(bl.g.irNodePos(at), bl.f.NewTemp(), bl.g.irTypeSym(d), v.nomi,
		bl.g.irTypeSym(v.embeds), ir.NoTemp)
	bl.b.Append(make)
	k := named(d)
	bl.side(make.Dst(), irScalarSide{k: k, pureMake: true})
	return make.Dst(), k, true, true
}

// genericVariant resolves `Wrapper.Wrapped` of a user generic enum to the
// instance the checker solved at `at`: the result of the constructor call, or
// the expected kind a payload-free variant is built at. The template is the
// one the enum of the variant names (variantEnumType, genericTemplateOf).
func (bl *irScalarBuilder) genericVariant(field *ast.FieldAccess, call *ast.Call, want kind) (*typeDef, *variantDef, bool) {
	if field.Field == nil {
		panic("irbuild: genericVariant: the parser always sets a FieldAccess's Field")
	}
	tpl, instantiate, isTemplate := bl.g.genericTemplateOf(bl.variantEnumType(field))
	if !isTemplate || tpl.enumDecl() == nil {
		return nil, nil, false
	}
	k := want
	if call != nil {
		if ft := bl.g.checkedCallSignature(call); ft != nil {
			k = bl.g.templateInstanceOf(instantiate, ft.Return)
		} else if ty := bl.g.builtType(bl.checkedCallNode(call)); ty != nil {
			// A struct-shaped or embedded variant's construction
			// (`Shape.UserId(3)`, `Shape.Circle({r: 1})`) is checked as
			// the embedded type's own construction and records no
			// signature; its type is the instance.
			k = bl.g.templateInstanceOf(instantiate, ty)
		} else {
			return nil, nil, false
		}
		// kindInvalid: sentinel — the caller had no expected type to pass, not an operand's kind.
	} else if k == kindInvalid {
		// No expected type: the instance the checker solved for this
		// payload-free variant. A type argument nothing constrained
		// (`(Box.Empty, 1)`) projects to no kind and declines.
		if bl.g.fa == nil {
			panic("irbuild: genericVariant: fa is nil only outside a checked file")
		}
		sym := bl.g.srcFA().References[analysis.Pos{Line: field.Field.Line, Col: field.Field.Col}]
		if sym == nil || sym.VariantType == nil {
			return nil, nil, false
		}
		k = bl.g.templateInstanceOf(instantiate, sym.VariantType)
	}
	if k.tag != tagNamed || k.def == nil || k.def.genericOf != tpl || !irRetainedEnumKind(k.def) {
		return nil, nil, false
	}
	v := k.def.variant(field.Field.Name)
	return k.def, v, v != nil
}

// variantEnumType is the enum whose variant field names: for the
// `Enum.Variant` the builder writes for a `.Variant` shorthand or a
// literal-attach form, the one the checker typed the written node at
// (dotOwners); for a written one, the enum of the variant the checker
// resolved field's name to, whose type is the enum's own or, for a
// variant with a payload, its constructor's. Nil when the name is no
// variant's.
func (bl *irScalarBuilder) variantEnumType(field *ast.FieldAccess) analysis.Type {
	if et := bl.g.dotOwners[field]; et != nil {
		return et
	}
	sym := bl.g.checkedRef(field.Field.Line, field.Field.Col)
	if sym == nil || sym.Kind != analysis.SymbolEnumVariant {
		return nil
	}
	if ft, isFunc := irResolvedType(sym.Type).(*analysis.FuncType); isFunc {
		return ft.Return
	}
	return sym.Type
}

// checkedCallNode is the node the checker typed for call: the pipe a
// spliced stage came from, the literal a literal-attach form's call was
// made from, or the call itself.
func (bl *irScalarBuilder) checkedCallNode(call *ast.Call) ast.Node {
	if call == bl.pipedCall && bl.pipedFrom != nil {
		return bl.pipedFrom
	}
	if call == bl.attachedCall && bl.attachedFrom != nil {
		return bl.attachedFrom
	}
	return call
}

func (bl *irScalarBuilder) variantCall(call *ast.Call, field *ast.FieldAccess) (ir.Temp, kind, bool, bool) {
	d, v, ok := bl.retainedVariant(field)
	if !ok {
		d, v, ok = bl.genericVariant(field, call, kindInvalid)
	}
	if !ok {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.variantCallOf(call, d, v)
}

// genericVariantCallWant builds `Box.Full(c)` at want, an instance of the
// user generic enum the call names other than the one the checker solved
// for it: an equality operand lowered at the other operand's type
// (embedsWidenedOperand), where `Box.Full(circle) == Box.Full(Shape.Dot)`
// builds the left at Box<Shape>. Each payload is lowered at want's payload
// type, so an embedded value widens where it sits. ok is false, with nothing
// lowered, when the call is not such a variant or the checker's instance is
// want already.
func (bl *irScalarBuilder) genericVariantCallWant(call *ast.Call, want kind) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	field, isField := call.Func.(*ast.FieldAccess)
	if !isField || hasPlaceholder(call.Args) || want.tag != tagNamed || want.def == nil || want.def.genericOf == nil {
		return no()
	}
	d, v, ok := bl.genericVariant(field, nil, want)
	if !ok || v.kind == "bare" {
		return no()
	}
	if checked, _, ok := bl.genericVariant(field, call, kindInvalid); ok && checked == d {
		return no()
	}
	return bl.variantCallOf(call, d, v)
}

// genericLitWant is genericVariantCallWant for a brace literal: a user
// generic struct's (`Holder{value: circle}`) or a struct-shaped variant's
// (`Box.Named{value: circle}`), built at want, an instance of its template
// other than the one the checker solved.
func (bl *irScalarBuilder) genericLitWant(t *ast.StructLit, want kind) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if t.Spread != nil || want.tag != tagNamed || want.def == nil || want.def.genericOf == nil {
		return no()
	}
	switch tn := t.TypeName.(type) {
	case *ast.SimpleType:
		tpl, instantiate, isTemplate := bl.g.genericTemplateOf(bl.g.builtType(t))
		if !isTemplate || tpl.structDecl() == nil || want.def.genericOf != tpl {
			return no()
		}
		if args, types, ok := bl.g.literalTypeArgs(t, len(tpl.params)); ok {
			if k, ok := instantiate(args, types); ok && k == want {
				return no()
			}
		}
		return bl.structMakeOf(t, want.def)
	case *ast.QualifiedType:
		if tn.Member == nil {
			return no()
		}
		tpl, instantiate, isTemplate := bl.g.genericTemplateOf(bl.g.builtType(t))
		if !isTemplate || tpl.enumDecl() == nil || want.def.genericOf != tpl {
			return no()
		}
		variant := tn.Member.TypeString()
		if args, types, ok := bl.g.literalTypeArgs(t, len(tpl.params)); ok {
			if k, ok := instantiate(args, types); ok && k == want {
				return no()
			}
		}
		return bl.variantStructLitOf(t, want.def, want.def.variant(variant))
	}
	return no()
}

// variantCallOf builds call, a construction of d's variant v.
func (bl *irScalarBuilder) variantCallOf(call *ast.Call, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	if irStructShapedVariant(v) {
		return bl.variantCallForm(call, d, v)
	}
	if irEmbedsValueDistinct(v) && namedArgNode(call.Args) == nil {
		// `Identifier.UserId("bob")`, `Shape.Wrapped(Circle{r: 1})`,
		// `Shape.Pair(1, 2)`: the embedded distinct built from its inner
		// value, or from the elements of the tuple it wraps, as its own
		// call form builds it (compositeDistinctMake), and widened into
		// its variant.
		made, _, _, ok := bl.compositeDistinctMake(call, call.Args, v.embeds)
		if !ok {
			return ir.NoTemp, kindInvalid, false, false
		}
		dst, wk, wok := bl.embedWiden(call, made, d, v)
		return dst, wk, true, wok
	}
	if v.kind != "positional" || len(call.Args) == 0 {
		return ir.NoTemp, kindInvalid, false, false
	}
	argNode := call.Args[0]
	if len(call.Args) > 1 {
		// `JV.Pos(10, 20)` over a tuple payload: the arguments are the
		// tuple's components.
		if pk := v.payloads[0].k; pk.tag != tagTuple || pk.comp == nil || len(pk.comp.parts) != len(call.Args) {
			return ir.NoTemp, kindInvalid, false, false
		}
		argNode = &ast.TupleLit{Items: call.Args, Line: call.Line, Col: call.Col}
	}
	arg, k, pure, ok := bl.lowerTypedOperand(argNode, v.payloads[0].k)
	if ok && k != v.payloads[0].k {
		// An empty literal or a concrete implementer takes the payload's
		// declared type (`Token.Render(Person{...})`).
		arg, k, ok = bl.convertTo(argNode, arg, k, v.payloads[0].k)
	}
	if !ok || k != v.payloads[0].k {
		return ir.NoTemp, kindInvalid, false, false
	}
	return bl.variantValue(call, d, v, []ir.Temp{arg}, pure)
}

// irStructShapedVariant reports whether a variant is constructed as a struct
// is: an inline struct-shaped variant, or an `embeds` of a struct.
func irStructShapedVariant(v *variantDef) bool {
	return v.kind == "struct" || (v.kind == "embedded" && v.embeds != nil && !v.embeds.isDistinct && !v.embeds.isEnum)
}

// variantCallForm builds the record call form `Shape.Rect({...})` or
// `Shape.Circle({...})`, piped or not: a literal argument is the brace form's
// fields, positioned at the call. A record value is declined.
func (bl *irScalarBuilder) variantCallForm(call *ast.Call, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	if len(call.Args) != 1 {
		return ir.NoTemp, kindInvalid, false, false
	}
	lit, isLit := anonArgAsLiteral(call.Args[0])
	if !isLit {
		return bl.variantFromRecord(call, d, v)
	}
	return bl.variantFromLit(call, lit, d, v)
}

// variantFromLit builds a struct-shaped variant at `at` from the fields of
// lit. An embedded struct is built as a struct literal and widened; an inline
// variant's fields are its payloads.
func (bl *irScalarBuilder) variantFromLit(at ast.Node, lit *ast.StructLit, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	if v.kind == "embedded" {
		inner, k, _, ok := bl.structMakeOf(lit, v.embeds)
		if !ok || k != named(v.embeds) {
			return ir.NoTemp, kindInvalid, false, false
		}
		dst, k, ok := bl.embedWiden(at, inner, d, v)
		return dst, k, true, ok
	}
	return bl.variantFields(at, lit, d, v)
}

// variantStructLit builds a struct-shaped variant from a brace literal:
// written fields in source order, each forced when impure, then omitted fields' declared defaults in declaration order.
func (bl *irScalarBuilder) variantStructLit(t *ast.StructLit, variant string) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	var d *typeDef
	if tpl, instantiate, isTemplate := bl.g.genericTemplateOf(bl.g.builtType(t)); isTemplate && tpl.enumDecl() != nil {
		// A generic enum's struct variant: the instance its field values
		// solve (`shapes.Holder.Of{value: 5}` is a `Holder<Int>`).
		args, types, ok := bl.g.literalTypeArgs(t, len(tpl.params))
		if !ok {
			return no()
		}
		k, ok := instantiate(args, types)
		if !ok || k.tag != tagNamed || k.def == nil {
			return no()
		}
		d = k.def
	} else {
		// The enum the checker typed the literal as, however it is
		// spelled: `Shape.Ring{...}`, `shapes.Shape.Ring{...}`,
		// `random.Error.OsEntropy{...}`, `.Ring{...}`.
		d = bl.g.nominalDef(bl.g.builtType(t))
	}
	if d == nil {
		return no()
	}
	return bl.variantStructLitOf(t, d, d.variant(variant))
}

// variantStructLitOf builds the brace literal t of d's variant v.
func (bl *irScalarBuilder) variantStructLitOf(t *ast.StructLit, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	// The enum the checker typed the literal as, which projects into the
	// domain as every checked type does, and an enum there is retained.
	if !irRetainedEnumKind(d) {
		panic("irbuild: a variant literal of the enum " + d.nomi + ", which is not retained")
	}
	// The checker refuses a brace literal of a variant that is not
	// struct-shaped (notStructShapedLitError), so the variant is one.
	if v == nil || !irStructShapedVariant(v) {
		panic("irbuild: a brace literal of a variant of " + d.nomi + " that is not struct-shaped, which the checker refuses")
	}
	return bl.variantFromLit(t, t, d, v)
}

// variantFields builds an inline struct-shaped variant at `at` from the
// fields of t.
func (bl *irScalarBuilder) variantFields(at ast.Node, t *ast.StructLit, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	vals := make(map[string]ir.Temp, len(v.payloads))
	for _, f := range t.Fields {
		var target *payload
		for i := range v.payloads {
			if v.payloads[i].nomi == f.Name {
				target = &v.payloads[i]
				break
			}
		}
		if target == nil {
			return no()
		}
		if _, dup := vals[f.Name]; dup {
			return no()
		}
		// Typed by the payload, so a bare `None` or `Ok(v)` takes its kind,
		// as a struct literal's field does.
		src, k, mobile, ok := bl.lowerTypedOperand(f.Value, target.k)
		if !ok {
			return no()
		}
		if !mobile {
			cp := ir.NewCopy(bl.g.irNodePos(f.Value), bl.f.NewTemp(), src)
			bl.b.Append(cp)
			bl.side(cp.Dst(), irScalarSide{k: k, copy: irCopyForce})
			src = cp.Dst()
		}
		src, k, ok = bl.convertTo(f.Value, src, k, target.k)
		if !ok {
			return no()
		}
		vals[f.Name] = src
	}
	return bl.variantFinish(at, t, d, v, vals)
}

// variantFromRecord builds a struct-shaped variant from a record VALUE
// (`Shape.Rectangle(tall())`, `Shape.Circle(round())`), as structFromRecord
// builds a struct: the record is evaluated once and bound to a name no
// program can spell, and the variant is built from a literal reading its
// fields, so omitted payloads take their defaults exactly as the brace form
// fills them.
func (bl *irScalarBuilder) variantFromRecord(call *ast.Call, d *typeDef, v *variantDef) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	if len(call.Args) != 1 || namedArgNode(call.Args) != nil {
		return no()
	}
	src, k, _, ok := bl.lower(call.Args[0])
	if !ok || !irRetainedRecordKind(k) {
		return no()
	}
	line, col := nodePos(call.Args[0])
	name := "%record" + strconv.Itoa(line) + "." + strconv.Itoa(col)
	key := bl.patternBinding(call.Args[0], name, src, k)
	lit := &ast.StructLit{Line: call.Line, Col: call.Col}
	for _, f := range k.comp.names {
		lit.Fields = append(lit.Fields, ast.StructFieldVal{Name: f, Line: line, Col: col,
			Value: &ast.FieldAccess{Object: bl.g.madeRead(name, key, line, col),
				Field: &ast.Ident{Name: f, Line: line, Col: col}, Line: line, Col: col}})
	}
	return bl.variantFromLit(call, lit, d, v)
}

// variantFinish builds the variant from the written payloads in vals,
// filling each omitted one from its declared default in declaration order.
func (bl *irScalarBuilder) variantFinish(at ast.Node, t *ast.StructLit, d *typeDef, v *variantDef, vals map[string]ir.Temp) (ir.Temp, kind, bool, bool) {
	no := func() (ir.Temp, kind, bool, bool) { return ir.NoTemp, kindInvalid, false, false }
	args := make([]ir.Temp, len(v.payloads))
	for i := range v.payloads {
		p := &v.payloads[i]
		if val, given := vals[p.nomi]; given {
			args[i] = val
			continue
		}
		if p.stdDeflt != nil {
			args[i] = bl.stdDefault(t, p.k, *p.stdDeflt)
			if args[i] == ir.NoTemp {
				return no()
			}
			continue
		}
		if p.deflt != nil && bl.defaultElsewhere(d) {
			val, ok := bl.foreignFieldDefault(t, d, v.nomi, p.nomi, p.k)
			if !ok {
				return no()
			}
			args[i] = val
			continue
		}
		if p.deflt == nil || d.foreign != "" {
			return no()
		}
		val, ok := bl.declDefault(d, p.deflt, p.k)
		if !ok {
			return no()
		}
		args[i] = val
	}
	return bl.variantValue(at, d, v, args, true)
}

// importedVariantCall builds a std enum's positional variant named bare, as a
// selective or aliased import binds it (`import std::json.Json.{String as
// JStr}` then `JStr("Ada")`), the call form of the bare arm lowerNode takes
// for a payload-free one.
func (bl *irScalarBuilder) importedVariantCall(call *ast.Call, ti *ast.TypeIdent) (ir.Temp, kind, bool, bool) {
	d, v, ok := bl.g.importedVariantAt(bl.checkedCallNode(call), ti.Name, ti.Line, ti.Col)
	if !ok || !irRetainedEnumKind(d) || v.kind != "positional" || hasNamedArg(call.Args) {
		return ir.NoTemp, kindInvalid, false, false
	}
	// One argument, or a tuple payload's elements written flat (`Both(1,
	// 2)`), as the qualified spelling builds them.
	return bl.variantCallOf(call, d, v)
}

// irDynamicContainerKind is `List<Dynamic>` or `Map<String, Dynamic>`, the
// payloads `Dynamic.as_list` and `Dynamic.as_dict` answer in a Result.
func irDynamicContainerKind(k kind) bool {
	if k.comp == nil {
		return false
	}
	switch {
	case k.tag == tagList && len(k.comp.parts) == 1:
		return irDynamicKind(k.comp.parts[0])
	case k.tag == tagMap && len(k.comp.parts) == 2:
		return k.comp.parts[0] == kindString && irDynamicKind(k.comp.parts[1])
	}
	return false
}
