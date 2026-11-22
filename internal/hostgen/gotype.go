package hostgen

import (
	"reflect"
	"strconv"
	"strings"
)

// typeIdentity is t spelled with the import path of every named type in it:
// `[]github.com/nomi-language/nomi/rt.Int`. String spells a named type by
// its package's name, so two packages of one name read alike, and a
// conversion memoized under String would serve one package's type to the
// other's. It also keys the registered host types (Handles) and the rt types
// std's host types are held as (rtHeld).
func typeIdentity(t reflect.Type) string {
	if t == nil {
		return "<nil>"
	}
	if t.Name() != "" {
		if t.PkgPath() == "" {
			return t.Name()
		}
		return t.PkgPath() + "." + t.Name()
	}
	switch t.Kind() {
	case reflect.Pointer:
		return "*" + typeIdentity(t.Elem())
	case reflect.Slice:
		return "[]" + typeIdentity(t.Elem())
	case reflect.Array:
		length, _, _ := strings.Cut(strings.TrimPrefix(t.String(), "["), "]")
		return "[" + length + "]" + typeIdentity(t.Elem())
	case reflect.Map:
		return "map[" + typeIdentity(t.Key()) + "]" + typeIdentity(t.Elem())
	case reflect.Chan:
		return "chan " + typeIdentity(t.Elem())
	case reflect.Func:
		var b strings.Builder
		b.WriteString("func(")
		for i := range t.NumIn() {
			if i > 0 {
				b.WriteString(", ")
			}
			b.WriteString(typeIdentity(t.In(i)))
		}
		b.WriteString(")")
		if t.IsVariadic() {
			b.WriteString("...")
		}
		for i := range t.NumOut() {
			b.WriteString(" " + typeIdentity(t.Out(i)))
		}
		return b.String()
	case reflect.Struct:
		var b strings.Builder
		b.WriteString("struct{")
		for i := range t.NumField() {
			f := t.Field(i)
			b.WriteString(f.Name + " " + typeIdentity(f.Type) + " " + strconv.Quote(string(f.Tag)) + ";")
		}
		b.WriteString("}")
		return b.String()
	}
	return t.String()
}

// isNamed reports whether t is the named type pkg.name.
func isNamed(t reflect.Type, pkg, name string) bool {
	return t != nil && t.PkgPath() == pkg && t.Name() == name
}

// isPredeclared reports whether t is the predeclared type name (`byte` is
// `uint8`).
func isPredeclared(t reflect.Type, name string) bool {
	if t == nil || t.PkgPath() != "" {
		return false
	}
	if name == "byte" {
		name = "uint8"
	}
	got := t.Name()
	if got == "byte" {
		got = "uint8"
	}
	return got == name
}

// isErrorType reports whether t is the predeclared `error`.
func isErrorType(t reflect.Type) bool {
	return t != nil && t.Kind() == reflect.Interface && t.PkgPath() == "" && t.Name() == "error"
}

// isEmptyInterface reports whether t is an interface with no methods: `any`,
// `interface{}`, or a named type over one.
func isEmptyInterface(t reflect.Type) bool {
	return t != nil && t.Kind() == reflect.Interface && t.NumMethod() == 0 && !isErrorType(t)
}

// isFrame reports whether t is *rt.Frame.
func isFrame(t reflect.Type) bool {
	return t != nil && t.Kind() == reflect.Pointer && isNamed(t.Elem(), rtPkg, "Frame")
}

// isRtBytes reports whether t is rt.Bytes.
func isRtBytes(t reflect.Type) bool { return isNamed(t, rtPkg, "Bytes") }

// isTimeDuration and isTimeTime are the two named types from another package
// the marshaller projects.
func isTimeDuration(t reflect.Type) bool { return isNamed(t, "time", "Duration") }
func isTimeTime(t reflect.Type) bool     { return isNamed(t, "time", "Time") }
