package stdwasm

import (
	"context"
	"crypto/sha256"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/artifactcache"
	"github.com/nomi-language/nomi/rt"
)

func list[T any](xs ...T) *rt.List[T] { return rt.ListFromGo(xs, func(x T) T { return x }) }

func slice[T any](xs *rt.List[T]) []T {
	var out []T
	for c := xs; c != nil; c = c.Tail {
		out = append(out, c.Head)
	}
	return out
}

func mustCompile(t *testing.T, name string) rt.WasmModule {
	t.Helper()
	res := Compile(rt.Bytes(fixture(t, name)))
	if res.Tag != rt.TagOk {
		t.Fatalf("%s does not compile: %s", name, res.Err)
	}
	return res.Ok
}

func newInstance(t *testing.T, m rt.WasmModule, limit int64, imports map[string]Import) rt.WasmInstance {
	t.Helper()
	inst, fail := instantiateWith(m, limit, imports)
	if fail != nil {
		t.Fatalf("instantiate: %v", slice(fail))
	}
	t.Cleanup(func() { Drop(inst) })
	return inst
}

// instantiateWith instantiates m with imports, each `module.name` declared
// with the module's own types.
func instantiateWith(m rt.WasmModule, limit int64, imports map[string]Import) (rt.WasmInstance, *rt.List[string]) {
	var mods, names []string
	var params, results []*rt.List[int64]
	var fns []Import
	for _, def := range moduleOf(m).imports {
		mod, name, _ := def.Import()
		fn, ok := imports[mod+"."+name]
		if !ok {
			continue
		}
		mods, names, fns = append(mods, mod), append(names, name), append(fns, fn)
		params = append(params, list(kindsOf(def.ParamTypes())...))
		results = append(results, list(kindsOf(def.ResultTypes())...))
	}
	fr := rt.NewFrame(context.Background())
	res := Instantiate(fr, m, list(mods...), list(names...), list(params...), list(results...), list(fns...), rt.SmallInt(limit))
	if res.Tag != rt.TagOk {
		return rt.WasmInstance{}, res.Err
	}
	return res.Ok, nil
}

func call(inst rt.WasmInstance, export string, args ...int64) ([]int64, []string) {
	res := Call(rt.NewFrame(context.Background()), inst, export, list(args...))
	if res.Tag != rt.TagOk {
		return nil, slice(res.Err)
	}
	return slice(res.Ok), nil
}

// A value of each type crosses in and out: an integer as its signed value,
// a float as its bits, and a result of several values in order.
func TestCall_EachValueType(t *testing.T) {
	inst := newInstance(t, mustCompile(t, "values"), DefaultLimit, nil)
	for _, tc := range []struct {
		export string
		args   []int64
		want   []int64
	}{
		{"add_i32", []int64{kindI32, 2, kindI32, 3}, []int64{kindI32, 5}},
		{"add_i32", []int64{kindI32, math.MaxUint32, kindI32, 2}, []int64{kindI32, 1}},
		{"add_i32", []int64{kindI32, math.MaxInt32, kindI32, 1}, []int64{kindI32, math.MinInt32}},
		{"add_i64", []int64{kindI64, math.MaxInt64, kindI64, 1}, []int64{kindI64, math.MinInt64}},
		{"mul_f32", []int64{kindF32, int64(math.Float32bits(1.5)), kindF32, int64(math.Float32bits(2))}, []int64{kindF32, int64(math.Float32bits(3))}},
		{"mul_f64", []int64{kindF64, int64(math.Float64bits(1.5)), kindF64, int64(math.Float64bits(-2))}, []int64{kindF64, int64(math.Float64bits(-3))}},
		{"pair", nil, []int64{kindI32, 1, kindI64, 2}},
		{"ready", nil, []int64{kindI32, 42}},
	} {
		got, fail := call(inst, tc.export, tc.args...)
		if fail != nil || !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s(%v) = %v, %v; want %v", tc.export, tc.args, got, fail, tc.want)
		}
	}
}

// A NaN a call returns crosses with the bits the module made it with;
// std/wasm, which builds the Value, reads each as Float.nan().
func TestCall_NaNKeepsItsBits(t *testing.T) {
	inst := newInstance(t, mustCompile(t, "values"), DefaultLimit, nil)
	for export, want := range map[string][]int64{
		"nan_payload_f64":  {kindF64, 0x7FF4_0000_0000_0001},
		"negative_nan_f64": {kindF64, -0x8_0000_0000_0000},
		"negative_nan_f32": {kindF32, 0xFFC0_0001},
	} {
		if got, fail := call(inst, export); fail != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("%s() = %#x, %v; want %#x", export, got, fail, want)
		}
	}
}

// Arguments that are not the export's parameters, and an export that does
// not exist, fail without running anything and leave the instance usable.
func TestCall_ArgumentsAreChecked(t *testing.T) {
	inst := newInstance(t, mustCompile(t, "values"), DefaultLimit, nil)
	for _, tc := range []struct {
		export string
		args   []int64
		want   []string
	}{
		{"add_i32", []int64{kindI32, 1}, []string{"mismatch", "add_i32 takes [I32, I32], and the call passes [I32]"}},
		{"add_i32", []int64{kindI32, 1, kindF64, 2}, []string{"mismatch", "add_i32 takes [I32, I32], and the call passes [I32, F64]"}},
		{"sub", nil, []string{"no_export", "sub"}},
	} {
		if _, fail := call(inst, tc.export, tc.args...); !reflect.DeepEqual(fail, tc.want) {
			t.Errorf("%s(%v) fails %q, want %q", tc.export, tc.args, fail, tc.want)
		}
	}
	if got, fail := call(inst, "add_i32", kindI32, 1, kindI32, 1); fail != nil || got[1] != 2 {
		t.Errorf("after the refusals, add_i32(1, 1) = %v, %v", got, fail)
	}
}

// Each trap is the kind it names, and leaves the instance dead: the next
// call, read or size answers the trap it died of.
func TestCall_TrapsLeaveTheInstanceDead(t *testing.T) {
	m := mustCompile(t, "values")
	for _, tc := range []struct {
		export string
		args   []int64
		want   []string
	}{
		{"unreachable", nil, []string{"unreachable"}},
		{"out_of_bounds", nil, []string{"out_of_bounds"}},
		{"divide", []int64{kindI32, 1, kindI32, 0}, []string{"other", "integer divide by zero"}},
		{"grow_or_trap", []int64{kindI32, 2}, []string{"memory_limit"}},
	} {
		t.Run(tc.export, func(t *testing.T) {
			inst := newInstance(t, m, 2*pageSize, nil)
			if _, fail := call(inst, tc.export, tc.args...); !reflect.DeepEqual(fail, append([]string{"trapped"}, tc.want...)) {
				t.Fatalf("%s fails %q, want trapped %q", tc.export, fail, tc.want)
			}
			dead := append([]string{"dead"}, tc.want...)
			if _, fail := call(inst, "ready"); !reflect.DeepEqual(fail, dead) {
				t.Errorf("a call after the trap fails %q, want %q", fail, dead)
			}
			if res := Size(inst); res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), dead) {
				t.Errorf("size after the trap = %+v, want %q", res, dead)
			}
			if res := Read(inst, rt.SmallInt(0), rt.SmallInt(1)); res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), dead) {
				t.Errorf("read after the trap = %+v, want %q", res, dead)
			}
		})
	}
}

// Memory grows to the limit in whole pages and no further: past it,
// memory.grow answers -1 inside the module. A module whose initial memory
// is over the limit is not instantiated.
func TestMemoryLimit(t *testing.T) {
	m := mustCompile(t, "values")
	inst := newInstance(t, m, 3*pageSize+100, nil)
	for _, tc := range []struct{ pages, want int64 }{{1, 1}, {1, 2}, {1, -1}, {0, 3}} {
		if got, fail := call(inst, "grow", kindI32, tc.pages); fail != nil || got[1] != tc.want {
			t.Errorf("grow(%d) = %v, %v; want %d", tc.pages, got, fail, tc.want)
		}
	}
	if res := Size(inst); res.Ok != 3*pageSize {
		t.Errorf("size = %+v, want 3 pages", res)
	}
	if _, fail := instantiateWith(m, pageSize-1, nil); !reflect.DeepEqual(slice(fail), []string{"trapped", "memory_limit"}) {
		t.Errorf("an instance whose one page is over its limit fails %q, want trapped memory_limit", slice(fail))
	}
}

// Reads and writes stay inside memory; a range past it is refused with the
// memory's size, and the instance stays usable.
func TestMemory_ReadAndWriteBounds(t *testing.T) {
	inst := newInstance(t, mustCompile(t, "values"), DefaultLimit, nil)
	if w := Write(inst, rt.SmallInt(pageSize-2), "ab"); w.Tag != rt.TagOk {
		t.Fatalf("write at the end = %+v", w)
	}
	if r := Read(inst, rt.SmallInt(pageSize-2), rt.SmallInt(2)); r.Tag != rt.TagOk || r.Ok != "ab" {
		t.Errorf("read at the end = %+v", r)
	}
	if r := Read(inst, rt.SmallInt(0), rt.SmallInt(0)); r.Tag != rt.TagOk || r.Ok != "" {
		t.Errorf("an empty read = %+v", r)
	}
	outside := []string{"out_of_range", fmt.Sprint(pageSize)}
	for _, r := range []rt.Result[rt.Bytes, *rt.List[string]]{
		Read(inst, rt.SmallInt(pageSize-1), rt.SmallInt(2)),
		Read(inst, rt.SmallInt(-1), rt.SmallInt(1)),
		Read(inst, rt.SmallInt(0), rt.SmallInt(-1)),
		Read(inst, rt.UintInt(math.MaxUint64), rt.SmallInt(1)),
	} {
		if r.Tag == rt.TagOk || !reflect.DeepEqual(slice(r.Err), outside) {
			t.Errorf("a read outside memory = %+v, want %q", r, outside)
		}
	}
	if w := Write(inst, rt.SmallInt(pageSize-1), "ab"); w.Tag == rt.TagOk || !reflect.DeepEqual(slice(w.Err), outside) {
		t.Errorf("a write past the end = %+v, want %q", w, outside)
	}
	if got, fail := call(inst, "ready"); fail != nil || got[1] != 42 {
		t.Errorf("after the refusals, ready() = %v, %v", got, fail)
	}
}

// A dropped instance answers Dropped to every operation, and a second drop
// does nothing.
func TestDrop(t *testing.T) {
	inst := newInstance(t, mustCompile(t, "values"), DefaultLimit, nil)
	Drop(inst)
	Drop(inst)
	if _, fail := call(inst, "ready"); !reflect.DeepEqual(fail, []string{"dropped"}) {
		t.Errorf("a call after drop fails %q", fail)
	}
	if w := Write(inst, rt.SmallInt(0), "x"); w.Tag == rt.TagOk || !reflect.DeepEqual(slice(w.Err), []string{"dropped"}) {
		t.Errorf("a write after drop = %+v", w)
	}
}

// An import's function reads and writes the calling instance's memory
// through the Memory it is handed, which expires when it returns; its
// results go back into the module.
func TestImports_ReadAndWriteTheCallersMemory(t *testing.T) {
	var kept rt.WasmMemory
	inst := newInstance(t, mustCompile(t, "imports"), DefaultLimit, map[string]Import{
		"env.shout": func(fr *rt.Frame, mem rt.WasmMemory, args *rt.List[int64]) rt.Result[*rt.List[int64], string] {
			a := slice(args)
			got := MemoryRead(mem, rt.SmallInt(a[1]), rt.SmallInt(a[3]))
			if got.Tag != rt.TagOk {
				return rt.Err[*rt.List[int64]](fmt.Sprint(slice(got.Err)))
			}
			MemoryWrite(mem, rt.SmallInt(a[1]), rt.Bytes(strings.ToUpper(string(got.Ok))))
			kept = mem
			return rt.Ok[*rt.List[int64], string](nil)
		},
		"env.twice": func(fr *rt.Frame, mem rt.WasmMemory, args *rt.List[int64]) rt.Result[*rt.List[int64], string] {
			return rt.Ok[*rt.List[int64], string](list(kindI64, slice(args)[1]*2))
		},
	})
	Write(inst, rt.SmallInt(10), "quiet")
	if _, fail := call(inst, "shout", kindI32, 10, kindI32, 5); fail != nil {
		t.Fatalf("shout fails %q", fail)
	}
	if r := Read(inst, rt.SmallInt(10), rt.SmallInt(5)); r.Ok != "QUIET" {
		t.Errorf("after shout, memory holds %q", r.Ok)
	}
	if r := MemoryRead(kept, rt.SmallInt(0), rt.SmallInt(1)); r.Tag == rt.TagOk || !reflect.DeepEqual(slice(r.Err), []string{"expired"}) {
		t.Errorf("a Memory after its import returned reads %+v, want expired", r)
	}
	if got, fail := call(inst, "twice", kindI64, 21); fail != nil || got[1] != 42 {
		t.Errorf("twice(21) = %v, %v", got, fail)
	}
}

// An import that answers Err, or results of other types than the module
// takes, traps the call as import_failed, naming the import.
func TestImports_AFailureTrapsTheCall(t *testing.T) {
	m := mustCompile(t, "imports")
	for _, tc := range []struct {
		name string
		fn   Import
		want []string
	}{
		{"an Err", func(*rt.Frame, rt.WasmMemory, *rt.List[int64]) rt.Result[*rt.List[int64], string] {
			return rt.Err[*rt.List[int64]]("no twice today")
		}, []string{"trapped", "import_failed", "env.twice", "no twice today"}},
		{"a result of another type", func(*rt.Frame, rt.WasmMemory, *rt.List[int64]) rt.Result[*rt.List[int64], string] {
			return rt.Ok[*rt.List[int64], string](list(kindF64, 0))
		}, []string{"trapped", "import_failed", "env.twice", "result 1 is a F64, and the module takes a I64"}},
		{"too few results", func(*rt.Frame, rt.WasmMemory, *rt.List[int64]) rt.Result[*rt.List[int64], string] {
			return rt.Ok[*rt.List[int64], string](nil)
		}, []string{"trapped", "import_failed", "env.twice", "it returned 0 values, and the module takes 1"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			inst := newInstance(t, m, DefaultLimit, map[string]Import{"env.shout": tc.fn, "env.twice": tc.fn})
			if _, fail := call(inst, "twice", kindI64, 1); !reflect.DeepEqual(fail, tc.want) {
				t.Errorf("twice fails %q, want %q", fail, tc.want)
			}
		})
	}
}

// A panic in an import's function (a Nomi trap unwinding) leaves the
// instance dead and goes on unwinding through the call that reached it.
func TestImports_APanicUnwindsThroughTheCall(t *testing.T) {
	type nomiTrap struct{ msg string }
	panicking := func(*rt.Frame, rt.WasmMemory, *rt.List[int64]) rt.Result[*rt.List[int64], string] {
		panic(nomiTrap{"boom"})
	}
	inst := newInstance(t, mustCompile(t, "imports"), DefaultLimit, map[string]Import{"env.shout": panicking, "env.twice": panicking})
	func() {
		defer func() {
			if r := recover(); r != (nomiTrap{"boom"}) {
				t.Errorf("the call unwound with %v, want the import's panic", r)
			}
		}()
		call(inst, "twice", kindI64, 1)
		t.Error("the call returned")
	}()
	want := []string{"dead", "import_failed", "env.twice", "its function trapped"}
	if _, fail := call(inst, "twice", kindI64, 1); !reflect.DeepEqual(fail, want) {
		t.Errorf("a call after the unwind fails %q, want %q", fail, want)
	}
}

// instantiate checks each import the module names against the Nomi
// function given for it, by name and by type, and refuses a module whose
// imports it cannot serve.
func TestInstantiate_ChecksTheImports(t *testing.T) {
	m := mustCompile(t, "imports")
	noop := func(*rt.Frame, rt.WasmMemory, *rt.List[int64]) rt.Result[*rt.List[int64], string] {
		return rt.Ok[*rt.List[int64], string](nil)
	}
	if _, fail := instantiateWith(m, DefaultLimit, map[string]Import{"env.shout": noop}); !reflect.DeepEqual(slice(fail), []string{"missing_import", "env", "twice"}) {
		t.Errorf("without env.twice: %q", slice(fail))
	}
	fr := rt.NewFrame(context.Background())
	res := Instantiate(fr, m, list("env", "env"), list("shout", "twice"),
		list(list(kindI32, kindI32), list(kindI32)), list(list[int64](), list(kindI64)),
		list[Import](noop, noop), rt.SmallInt(DefaultLimit))
	want := []string{"mismatch", "the module's import env.twice takes [I64], and the Nomi function declares [I32]"}
	if res.Tag == rt.TagOk || !reflect.DeepEqual(slice(res.Err), want) {
		t.Errorf("env.twice declared over an I32: %+v, want %q", res, want)
	}
}

// run calls a fresh instance by its convention, and refuses a module that
// does not meet it.
func TestRun(t *testing.T) {
	upper := mustCompile(t, "upper")
	if got := Run(upper, "upper", "hello, wasm"); got.Tag != rt.TagOk || got.Ok != "HELLO, WASM" {
		t.Errorf("run upper = %+v", got)
	}
	if got := Run(upper, "upper", ""); got.Tag != rt.TagOk || got.Ok != "" {
		t.Errorf("run upper over nothing = %+v", got)
	}
	values := mustCompile(t, "values")
	for _, tc := range []struct {
		m      rt.WasmModule
		export string
		want   []string
	}{
		{upper, "lower", []string{"no_export", "lower"}},
		{values, "add_i32", []string{"no_export", "alloc"}},
		{mustCompile(t, "imports"), "shout", []string{"missing_import", "env", "shout"}},
	} {
		if got := Run(tc.m, tc.export, "x"); got.Tag == rt.TagOk || !reflect.DeepEqual(slice(got.Err), tc.want) {
			t.Errorf("run %s = %+v, want %q", tc.export, got, tc.want)
		}
	}
}

func TestCompile_RefusesWhatIsNotAModule(t *testing.T) {
	for _, data := range []string{"", "not wasm", string(fixture(t, "values")[:20])} {
		if res := Compile(rt.Bytes(data)); res.Tag == rt.TagOk || res.Err == "" {
			t.Errorf("compile(%q) = %+v, want an error", data, res)
		}
	}
}

// The same bytes compile once a process.
func TestCompile_SameBytesOnce(t *testing.T) {
	a, b := mustCompile(t, "values"), mustCompile(t, "values")
	if a.Module() != b.Module() {
		t.Error("compiling the same bytes twice made two modules")
	}
}

// A module compiled in one process is read back from the artifact cache in
// the next: its directory holds wazero's entry, a second compile leaves the
// entry as it was rather than writing it again, and with the cache off
// nothing is written.
func TestCompile_TheArtifactCacheKeepsTheCode(t *testing.T) {
	root := t.TempDir()
	t.Setenv(artifactcache.RootEnv, root)
	data := fixture(t, "upper")
	sum := sha256.Sum256(data)
	if _, fail := compile(data, sum); fail != "" {
		t.Fatal(fail)
	}
	moduleDir := func(sum [sha256.Size]byte) string { return filepath.Join(root, cacheDir, fmt.Sprintf("%x", sum)) }
	entries := func() map[string]int64 {
		out := map[string]int64{}
		_ = filepath.Walk(moduleDir(sum), func(path string, info os.FileInfo, err error) error {
			if err == nil && !info.IsDir() {
				out[path] = info.ModTime().UnixNano()
			}
			return nil
		})
		return out
	}
	first := entries()
	if len(first) != 1 {
		t.Fatalf("after one compile the module's directory holds %v, want one entry", first)
	}
	if _, fail := compile(data, sum); fail != "" {
		t.Fatal(fail)
	}
	if second := entries(); !reflect.DeepEqual(first, second) {
		t.Errorf("a second compile rewrote the cache: %v, then %v", first, second)
	}

	t.Setenv(artifactcache.RootEnv, "off")
	values := sha256.Sum256(fixture(t, "values"))
	if _, fail := compile(fixture(t, "values"), values); fail != "" {
		t.Fatal(fail)
	}
	if _, err := os.Stat(moduleDir(values)); !os.IsNotExist(err) {
		t.Errorf("with the cache off, compiling wrote %s (%v)", moduleDir(values), err)
	}
}
