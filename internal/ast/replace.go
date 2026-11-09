package ast

import "reflect"

// Replace swaps, everywhere under roots, each node that is a key of with
// for its value, in the field, slice element or interface that holds it. A
// slot whose static type cannot hold the replacement keeps the original.
// It walks by reflection and is meant for a rare rewrite (resolution
// turning a bare `todo` into the name it reads), not a hot path. Each node
// is descended once, so a shared subtree is rewritten once.
func Replace(roots []Node, with map[Node]Node) {
	if len(with) == 0 {
		return
	}
	r := &replacer{with: with, seen: map[uintptr]bool{}}
	for i := range roots {
		r.slot(reflect.ValueOf(roots).Index(i))
	}
}

type replacer struct {
	with map[Node]Node
	seen map[uintptr]bool
}

// slot visits v, a settable place or a value, replacing it when it holds a
// node to swap and descending into what it then holds.
func (r *replacer) slot(v reflect.Value) {
	switch v.Kind() {
	case reflect.Interface:
		if v.IsNil() {
			return
		}
		if n, ok := v.Elem().Interface().(Node); ok {
			if repl, swap := r.with[n]; swap && v.CanSet() && reflect.TypeOf(repl).AssignableTo(v.Type()) {
				v.Set(reflect.ValueOf(repl))
				return
			}
		}
		r.value(v.Elem())
	case reflect.Pointer:
		if v.IsNil() {
			return
		}
		if n, ok := v.Interface().(Node); ok {
			if repl, swap := r.with[n]; swap && v.CanSet() && reflect.TypeOf(repl).AssignableTo(v.Type()) {
				v.Set(reflect.ValueOf(repl))
				return
			}
		}
		r.value(v)
	default:
		r.value(v)
	}
}

// value descends into v's contents.
func (r *replacer) value(v reflect.Value) {
	switch v.Kind() {
	case reflect.Pointer:
		if v.IsNil() {
			return
		}
		p := v.Pointer()
		if r.seen[p] {
			return
		}
		r.seen[p] = true
		r.value(v.Elem())
	case reflect.Interface:
		r.slot(v)
	case reflect.Struct:
		t := v.Type()
		for i := range t.NumField() {
			if !t.Field(i).IsExported() || !mayHoldNode(t.Field(i).Type) {
				continue
			}
			r.slot(v.Field(i))
		}
	case reflect.Slice, reflect.Array:
		if !mayHoldNode(v.Type().Elem()) {
			return
		}
		for i := range v.Len() {
			r.slot(v.Index(i))
		}
	}
}

// mayHoldNode reports whether a value of type t can contain a node: the walk
// Children follows (valueStep) answers it, and a type it skips holds none.
func mayHoldNode(t reflect.Type) bool {
	return valueStep(t) != nil
}
