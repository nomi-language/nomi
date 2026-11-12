package irbuild

import (
	"reflect"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// TestStdHostTypesRenderByName holds rt's host-type name table
// (rt/hostnames.go) to stdHostSpecs: a value of every std `host type` whose
// Go type is rt's renders under Debug without an error, at the top and
// nested in a List, so no std host value can stop `Debug.inspect`. One with
// no Debug of its own (not a prim with its own rendering, not an rt.Opaque
// with its spec placeholder, not Dynamic, whose Debug is std's dispatched
// impl) renders as its bare type name (spec §12 *Display and Debug*).
func TestStdHostTypesRenderByName(t *testing.T) {
	for _, spec := range stdHostSpecs {
		if spec.goType == nil || spec.goType == reflect.TypeFor[rt.Dynamic]() {
			continue
		}
		v := reflect.Zero(spec.goType).Interface()
		got, err := rt.DebugText(v, nil)
		if err != nil {
			t.Errorf("%s: Debug refuses a value of it: %v", spec.nomi, err)
			continue
		}
		if nested, err := rt.DebugText(rt.ListFromGo([]any{v}, func(x any) any { return x }), nil); err != nil || nested != "["+got+"]" {
			t.Errorf("%s: Debug of [v] = %q, %v; want %q", spec.nomi, nested, err, "["+got+"]")
		}
		if _, opaque := v.(rt.Opaque); opaque || spec.prim != nil {
			continue
		}
		if got != spec.nomi {
			t.Errorf("%s: Debug = %q, want the bare type name %q", spec.nomi, got, spec.nomi)
		}
	}
}
