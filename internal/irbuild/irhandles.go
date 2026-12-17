package irbuild

// Task handles in retained values: which `Task<T>` the VM holds, and when
// one may sit in a field or a variant's payload. A handle never puts its
// element in the layout, but a field's admission check looks through it,
// so these rules bound that walk.

// irConcHandleKind is a task handle over a retained payload, `Task<T>`. A
// function value is a payload like any other (`Task<(Int) -> Int>`).
func irConcHandleKind(k kind) bool {
	elem, isTask := taskElem(k)
	return isTask && (elem == kindUnit || irCallableValueKind(elem))
}

// irHandleFieldKind is a task handle held in a struct field or a
// struct-shaped variant's field: `job: Task<List<Int>>`,
// `Get {pending: Task<Int>}`.
//
// A handle never puts its element in the layout, but the admission check
// looks through it: the element's own fields are checked in turn, and
// `enum Request { Get {pending: Task<Request>} }` would recurse forever. So
// the element must end (irHandleElemEnds): Unit, a leaf, a structural
// composite whose parts end, or a named declaration whose own handles end
// and none of which leads back (irReachesNominalHandle). The element's
// check then ends where those handles do. A handle whose element does lead
// back to a type the walk is deciding is decided before this rule, with
// the walk's stack (irHandleOnWalk).
func irHandleFieldKind(k kind) bool {
	elem, isTask := taskElem(k)
	return isTask && irHandleElemEnds(elem, nil) && irConcHandleKind(k)
}

// irHandleElemEnds reports whether a handle's element elem holds no handle
// that leads back to a declaration on path, the declarations whose walk is
// open (nil outside one): Unit, a leaf, a structural composite
// (`Map<String, Int>`, `List<List<Int>>`, `(Int, String)`) whose parts end,
// or a named declaration off the path whose own handles end. A function
// element ends when its parameters and result do. However deep the element
// nests, the walk ends: each named declaration it enters joins the path,
// and one already on it ends the walk there.
func irHandleElemEnds(elem kind, path typePath) bool {
	if elem == kindUnit || irRetainedLeafKind(elem) || irHeldKind(elem) {
		return true
	}
	if elem.tag == tagNamed && elem.def != nil {
		return !path.on(elem.def) && !irReachesNominalHandle(elem.def, path)
	}
	if elem.comp == nil {
		return false
	}
	for _, p := range elem.comp.parts {
		if !irHandleElemEnds(p, path) {
			return false
		}
	}
	return true
}

// irReachesNominalHandle reports whether d, through its unboxed fields,
// variant payloads, embedded types and a distinct's inner value, holds a
// task handle whose element does not end (irHandleElemEnds): a
// handle of d itself, or a chain of handles that comes back round to a
// declaration on path. A declaration reached through plain fields that is
// already on path is a recursive type (`P{q: List<Q>}`, `Q{p: List<P>}`),
// whose fields an outer frame of this walk is visiting already, so the walk
// stops there and that declaration answers nothing of its own. Only a
// handle whose element leads back to path declines.
func irReachesNominalHandle(d *typeDef, path typePath) bool {
	path = append(path, d)
	reaches := func(e *typeDef) bool {
		return !path.on(e) && irReachesNominalHandle(e, path)
	}
	var visit func(k kind) bool
	visit = func(k kind) bool {
		if elem, isHandle := taskElem(k); isHandle {
			// A handle of a declaration is admitted when that
			// declaration's own handles end, as its check will ask in
			// turn: `done: Task<Result<Int, String>>` inside the element
			// of `job: Task<Request>`. One that leads back to d is a
			// cycle the check would follow forever.
			return !irHandleElemEnds(elem, path)
		}
		if k.tag == tagNamed && k.def != nil {
			return reaches(k.def)
		}
		// A structural composite's parts: `Both (Task<E>, Int)`.
		for _, p := range kindParts(k) {
			if visit(p) {
				return true
			}
		}
		return false
	}
	if d.isDistinct && visit(d.inner) {
		// `type Job Task<Request>`: the handle it wraps.
		return true
	}
	for i := range d.fields {
		if visit(d.fields[i].k) {
			return true
		}
	}
	for i := range d.variants {
		for _, p := range d.variants[i].payloads {
			if visit(p.k) {
				return true
			}
		}
		if e := d.variants[i].embeds; e != nil && reaches(e) {
			return true
		}
	}
	return false
}
