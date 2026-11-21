package stdwasm

import (
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"math"
	"strconv"
	"sync"

	"github.com/nomi-language/nomi/rt"
	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"
	"github.com/tetratelabs/wazero/experimental"
)

// The kinds a value crosses with, beside its bits: std/wasm's ValueType,
// in declaration order.
const (
	kindI32 int64 = iota
	kindI64
	kindF32
	kindF64
)

// kindOf is t's kind, or false for a type std/wasm has no value for
// (v128, funcref, externref).
func kindOf(t api.ValueType) (int64, bool) {
	switch t {
	case api.ValueTypeI32:
		return kindI32, true
	case api.ValueTypeI64:
		return kindI64, true
	case api.ValueTypeF32:
		return kindF32, true
	case api.ValueTypeF64:
		return kindF64, true
	}
	return 0, false
}

// kindNames is each kind as std/wasm's ValueType writes it.
var kindNames = [...]string{"I32", "I64", "F32", "F64"}

// toStack is a value's bits as the wasm stack holds them: an i32 or an f32
// in the low 32 bits.
func toStack(kind, bits int64) uint64 {
	if kind == kindI32 || kind == kindF32 {
		return uint64(uint32(bits))
	}
	return uint64(bits)
}

// fromStack is the bits of a value of kind the wasm stack holds: an i32
// sign-extended, an f32 as its 32-bit pattern. A NaN keeps its bits here;
// std/wasm reads every NaN as Float.nan().
func fromStack(kind int64, raw uint64) int64 {
	switch kind {
	case kindI32:
		return int64(int32(uint32(raw)))
	case kindF32:
		return int64(uint32(raw))
	}
	return int64(raw)
}

// pageSize is a wasm page: memory grows and is limited in whole pages.
const pageSize = 65536

// --- Failures ------------------------------------------------------------

// A failure crosses as a list of strings, its kind first, which std/wasm
// reads into its Error: `trapped` or `dead` and the trap's own list,
// `dropped`, `expired`, `no_export` and the name, `missing_import`, the
// module and the name, `mismatch` and a message, and `out_of_range` and
// the memory's size. A trap's list is `unreachable`, `out_of_bounds`,
// `memory_limit`, `import_failed`, the import and its message, or
// `other` and wazero's message.

// trap is how a call into an instance failed while it ran.
type trap struct{ kind, name, message string }

func (t trap) fields() []string {
	switch t.kind {
	case "import_failed":
		return []string{t.kind, t.name, t.message}
	case "other":
		return []string{t.kind, t.message}
	}
	return []string{t.kind}
}

func failure(fields ...string) *rt.List[string] {
	return rt.ListFromGo(fields, func(s string) string { return s })
}

func trapped(t trap) *rt.List[string] { return failure(append([]string{"trapped"}, t.fields()...)...) }

func mismatch(format string, args ...any) *rt.List[string] {
	return failure("mismatch", fmt.Sprintf(format, args...))
}

// wazeroTraps is the trap each of wazero's runtime errors is, by its text:
// what a call that trapped answers. Any other is `other` with its text.
var wazeroTraps = map[string]string{
	"unreachable":                 "unreachable",
	"out of bounds memory access": "out_of_bounds",
	"invalid table access":        "out_of_bounds",
}

// trapOf is the trap err, from a call into wazero, is.
func trapOf(err error) trap {
	inner := err
	for {
		next := errors.Unwrap(inner)
		if next == nil {
			break
		}
		inner = next
	}
	if kind, ok := wazeroTraps[inner.Error()]; ok {
		return trap{kind: kind}
	}
	return trap{kind: "other", message: inner.Error()}
}

// --- Modules -------------------------------------------------------------

// module is a compiled module: a wazero runtime of its own, whose
// compilation cache is the module's directory under the artifact cache
// (cache.go), the module compiled in it, and its function imports, in
// order, served by one host module per import module name, which
// dispatches each call to the Nomi function of the instance whose call
// reached it (instanceKey).
type module struct {
	runtime  wazero.Runtime
	compiled wazero.CompiledModule
	imports  []api.FunctionDefinition
	// link is the host modules' instantiation, once: nil, or why the
	// module's imports cannot be served.
	link     sync.Once
	linkFail *rt.List[string]
}

// modules is every module this process compiled, by the SHA-256 of its
// bytes, so the same bytes compile once.
var modules sync.Map

// compiling is one compile of some bytes, which callers that ask for them
// together wait on.
type compiling struct {
	once sync.Once
	m    *module
	err  string
}

// Compile is `wasm.compile`: the module in data, compiled, or why it is not
// one. The same bytes compile once a process, and a module compiled before
// in another process is read from the artifact cache.
func Compile(data rt.Bytes) rt.Result[rt.WasmModule, string] {
	sum := sha256.Sum256([]byte(data))
	v, _ := modules.LoadOrStore(sum, &compiling{})
	c := v.(*compiling)
	c.once.Do(func() { c.m, c.err = compile([]byte(data), sum) })
	if c.m == nil {
		return rt.Err[rt.WasmModule](c.err)
	}
	return rt.Ok[rt.WasmModule, string](rt.NewWasmModule(c.m))
}

func compile(data []byte, sum [sha256.Size]byte) (*module, string) {
	ctx := context.Background()
	config := wazero.NewRuntimeConfig().WithCoreFeatures(api.CoreFeaturesV2)
	if cache := compilationCache(sum); cache != nil {
		config = config.WithCompilationCache(cache)
	}
	r := wazero.NewRuntimeWithConfig(ctx, config)
	compiled, err := r.CompileModule(ctx, data)
	if err != nil {
		_ = r.Close(ctx)
		return nil, err.Error()
	}
	return &module{runtime: r, compiled: compiled, imports: compiled.ImportedFunctions()}, ""
}

func moduleOf(h rt.WasmModule) *module {
	m, ok := h.Module().(*module)
	if !ok {
		rt.Trap("wasm: the value is not a compiled module")
	}
	return m
}

// linkImports instantiates, once, the host modules that serve m's
// function imports, and answers why m's imports cannot be served, or nil.
func (m *module) linkImports() *rt.List[string] {
	m.link.Do(func() {
		if mems := m.compiled.ImportedMemories(); len(mems) > 0 {
			mod, name, _ := mems[0].Import()
			m.linkFail = failure("missing_import", mod, name)
			return
		}
		byModule := map[string]wazero.HostModuleBuilder{}
		var order []string
		seen := map[string]api.FunctionDefinition{}
		for i, def := range m.imports {
			mod, name, _ := def.Import()
			key := mod + "\x00" + name
			if prev, ok := seen[key]; ok {
				if !sameSignature(prev, def) {
					m.linkFail = mismatch("the module imports %s.%s twice, with two signatures", mod, name)
					return
				}
				continue
			}
			seen[key] = def
			for _, t := range append(def.ParamTypes(), def.ResultTypes()...) {
				if _, ok := kindOf(t); !ok {
					m.linkFail = mismatch("the import %s.%s has a %s, which std::wasm has no value for", mod, name, api.ValueTypeName(t))
					return
				}
			}
			b, ok := byModule[mod]
			if !ok {
				b = m.runtime.NewHostModuleBuilder(mod)
				byModule[mod] = b
				order = append(order, mod)
			}
			b.NewFunctionBuilder().
				WithGoModuleFunction(serve(i, def), def.ParamTypes(), def.ResultTypes()).
				Export(name)
		}
		for _, mod := range order {
			if _, err := byModule[mod].Instantiate(context.Background()); err != nil {
				m.linkFail = mismatch("the imports of %s cannot be served: %v", mod, err)
				return
			}
		}
	})
	return m.linkFail
}

func sameSignature(a, b api.FunctionDefinition) bool {
	return fmt.Sprint(a.ParamTypes(), a.ResultTypes()) == fmt.Sprint(b.ParamTypes(), b.ResultTypes())
}

// --- Instances -----------------------------------------------------------

// Import is the Nomi function that answers one import: the calling
// instance's memory and the arguments, two Int64s each (kind, bits), and
// the results the same way, or a message the call traps with.
type Import = func(fr *rt.Frame, mem rt.WasmMemory, args *rt.List[int64]) rt.Result[*rt.List[int64], string]

// instance is one instance of a module. mu serializes the operations on it,
// a call holding it for the call's length, so an import must not call its
// own instance. A trap leaves it dead, and drop dropped; either closes the
// wazero module.
type instance struct {
	mu      sync.Mutex
	module  *module
	mod     api.Module // nil once dead or dropped
	dead    *trap
	dropped bool
	// imports answers the module's function imports, index for index.
	imports []Import
	// limit is the instance's memory limit in bytes, and refused is set
	// when the module asked to grow past it.
	limit   uint64
	refused bool
	// fr is the frame of the call running, which its imports run on, and
	// unwind a Nomi failure an import's function unwound with, which the
	// call goes on unwinding once wazero has stopped. failed is an import's
	// Err, the trap the call answers.
	fr     *rt.Frame
	unwind any
	failed *trap
	ctx    context.Context
}

// instanceKey carries, in a call's context, the instance whose call it is.
type instanceKey struct{}

// errAbort stops the wasm a failed import was called from.
var errAbort = errors.New("std::wasm: an import failed")

// serve is the host function for import i, def: it calls the Nomi function
// the calling instance gave for it.
func serve(i int, def api.FunctionDefinition) api.GoModuleFunc {
	params, results := def.ParamTypes(), def.ResultTypes()
	mod, name, _ := def.Import()
	full := mod + "." + name
	return func(ctx context.Context, caller api.Module, stack []uint64) {
		inst := ctx.Value(instanceKey{}).(*instance)
		args := make([]int64, 0, 2*len(params))
		for j, t := range params {
			k, _ := kindOf(t)
			args = append(args, k, fromStack(k, stack[j]))
		}
		view := &memory{mem: caller.Memory()}
		var res rt.Result[*rt.List[int64], string]
		func() {
			defer func() {
				view.mem = nil
				if r := recover(); r != nil {
					inst.unwind = r
				}
			}()
			res = inst.imports[i](inst.fr, rt.NewWasmMemory(view), rt.ListFromGo(args, func(v int64) int64 { return v }))
		}()
		if inst.unwind != nil {
			// The trap a later operation reports the instance died of.
			inst.failed = &trap{kind: "import_failed", name: full, message: "its function trapped"}
			panic(errAbort)
		}
		if res.Tag != rt.TagOk {
			inst.failed = &trap{kind: "import_failed", name: full, message: res.Err}
			panic(errAbort)
		}
		var got []int64
		for c := res.Ok; c != nil; c = c.Tail {
			got = append(got, c.Head)
		}
		if len(got) != 2*len(results) {
			inst.failed = &trap{kind: "import_failed", name: full, message: fmt.Sprintf("it returned %d values, and the module takes %d", len(got)/2, len(results))}
			panic(errAbort)
		}
		for j, t := range results {
			k, _ := kindOf(t)
			if got[2*j] != k {
				inst.failed = &trap{kind: "import_failed", name: full, message: fmt.Sprintf("result %d is a %s, and the module takes a %s", j+1, kindNames[got[2*j]&3], kindNames[k])}
				panic(errAbort)
			}
			stack[j] = toStack(k, got[2*j+1])
		}
	}
}

// limitedMemory is an instance's linear memory, which grows to its limit
// and no further: past it, `memory.grow` answers -1 inside the module.
type limitedMemory struct {
	inst *instance
	buf  []byte
	max  uint64
}

func (l *limitedMemory) Reallocate(size uint64) []byte {
	if size > l.max {
		l.inst.refused = true
		return nil
	}
	if size <= uint64(cap(l.buf)) {
		l.buf = l.buf[:size]
		return l.buf
	}
	grown := make([]byte, size, min(max(size, 2*uint64(cap(l.buf))), l.max))
	copy(grown, l.buf)
	l.buf = grown
	return l.buf
}

func (l *limitedMemory) Free() { l.buf = nil }

// Instantiate is `wasm.instantiate`: an instance of m whose function
// imports are answered by fns, each by the import that names its module
// and name and declares its params and results by kind, with memory
// limited to limit bytes, in whole pages. An import the module does not
// name is unused. The module's `_initialize`, if it exports one, runs
// first, on fr, as a reactor's toolchain expects; `_start` does not.
func Instantiate(fr *rt.Frame, h rt.WasmModule, modules, names *rt.List[string], params, results *rt.List[*rt.List[int64]], fns *rt.List[Import], limit rt.Int) rt.Result[rt.WasmInstance, *rt.List[string]] {
	m := moduleOf(h)
	type given struct {
		params, results []int64
		fn              Import
	}
	byName := map[string]given{}
	ns, ps, rs, fs := names, params, results, fns
	for c := modules; c != nil && ns != nil && ps != nil && rs != nil && fs != nil; c, ns, ps, rs, fs = c.Tail, ns.Tail, ps.Tail, rs.Tail, fs.Tail {
		byName[c.Head+"\x00"+ns.Head] = given{goInts(ps.Head), goInts(rs.Head), fs.Head}
	}
	inst := &instance{module: m, imports: make([]Import, len(m.imports))}
	for i, def := range m.imports {
		mod, name, _ := def.Import()
		g, ok := byName[mod+"\x00"+name]
		if !ok {
			return rt.Err[rt.WasmInstance](failure("missing_import", mod, name))
		}
		if want, got := kindsOf(def.ParamTypes()), g.params; !sameKinds(want, got) {
			return rt.Err[rt.WasmInstance](mismatch("the module's import %s.%s takes %s, and the Nomi function declares %s", mod, name, kindList(want), kindList(got)))
		}
		if want, got := kindsOf(def.ResultTypes()), g.results; !sameKinds(want, got) {
			return rt.Err[rt.WasmInstance](mismatch("the module's import %s.%s returns %s, and the Nomi function declares %s", mod, name, kindList(want), kindList(got)))
		}
		inst.imports[i] = g.fn
	}
	if fail := m.linkImports(); fail != nil {
		return rt.Err[rt.WasmInstance](fail)
	}
	bytes, ok := limit.Int64()
	if !ok || bytes < 0 {
		bytes = math.MaxInt64
	}
	inst.limit = uint64(min(bytes/pageSize, 65536)) * pageSize
	inst.ctx = context.WithValue(context.Background(), instanceKey{}, inst)
	if fail := inst.instantiate(fr); fail != nil {
		return rt.Err[rt.WasmInstance](fail)
	}
	return rt.Ok[rt.WasmInstance, *rt.List[string]](rt.NewWasmInstance(inst))
}

// instantiate makes the wazero module of inst and runs its `_initialize`.
func (inst *instance) instantiate(fr *rt.Frame) (fail *rt.List[string]) {
	ctx := experimental.WithMemoryAllocator(inst.ctx, experimental.MemoryAllocatorFunc(func(_, max uint64) experimental.LinearMemory {
		return &limitedMemory{inst: inst, max: min(max, inst.limit)}
	}))
	config := wazero.NewModuleConfig().WithName("").WithStartFunctions()
	mod, err := func() (mod api.Module, err error) {
		defer func() {
			if r := recover(); r != nil {
				// wazero slices the memory to its initial size, which
				// panics when the limit refused it.
				if !inst.refused {
					panic(r)
				}
				err = errInitialMemory
			}
		}()
		return inst.module.runtime.InstantiateModule(ctx, inst.module.compiled, config)
	}()
	if err != nil {
		if inst.refused {
			return trapped(trap{kind: "memory_limit"})
		}
		return mismatch("the module cannot be instantiated: %v", err)
	}
	inst.mod = mod
	if init := mod.ExportedFunction("_initialize"); init != nil {
		inst.mu.Lock()
		defer inst.mu.Unlock()
		if _, fail := inst.run(fr, init, nil); fail != nil {
			return fail
		}
	}
	return nil
}

var errInitialMemory = errors.New("the module's initial memory is over its limit")

func instanceOf(h rt.WasmInstance) *instance {
	inst, ok := h.Instance().(*instance)
	if !ok {
		rt.Trap("wasm: the value is not an instance")
	}
	return inst
}

// usable is why inst takes no operation, or nil. inst.mu is held.
func (inst *instance) usable() *rt.List[string] {
	switch {
	case inst.dropped:
		return failure("dropped")
	case inst.dead != nil:
		return failure(append([]string{"dead"}, inst.dead.fields()...)...)
	}
	return nil
}

// run calls fn with stack, on fr, and answers the stack after, or the
// failure, leaving inst dead on a trap. An import's Nomi failure goes on
// unwinding once inst is dead. inst.mu is held.
func (inst *instance) run(fr *rt.Frame, fn api.Function, stack []uint64) ([]uint64, *rt.List[string]) {
	inst.fr, inst.unwind, inst.failed, inst.refused = fr, nil, nil, false
	defer func() { inst.fr = nil }()
	if n := max(len(fn.Definition().ParamTypes()), len(fn.Definition().ResultTypes())); len(stack) < n {
		stack = append(stack, make([]uint64, n-len(stack))...)
	}
	err := fn.CallWithStack(inst.ctx, stack)
	if err == nil {
		return stack, nil
	}
	t := trapOf(err)
	switch {
	case inst.failed != nil:
		t = *inst.failed
	case inst.refused:
		t = trap{kind: "memory_limit"}
	}
	inst.dead = &t
	_ = inst.mod.Close(inst.ctx)
	inst.mod = nil
	if r := inst.unwind; r != nil {
		inst.unwind = nil
		panic(r)
	}
	return nil, trapped(t)
}

// Call is `Instance.call`: the export of inst called with args, two Int64s
// each (kind, bits), answering its results the same way.
func Call(fr *rt.Frame, h rt.WasmInstance, export string, args *rt.List[int64]) rt.Result[*rt.List[int64], *rt.List[string]] {
	inst := instanceOf(h)
	inst.mu.Lock()
	defer inst.mu.Unlock()
	if fail := inst.usable(); fail != nil {
		return rt.Err[*rt.List[int64]](fail)
	}
	fn := inst.mod.ExportedFunction(export)
	if fn == nil {
		return rt.Err[*rt.List[int64]](failure("no_export", export))
	}
	def := fn.Definition()
	want, resultKinds := kindsOf(def.ParamTypes()), kindsOf(def.ResultTypes())
	if len(want) != len(def.ParamTypes()) || len(resultKinds) != len(def.ResultTypes()) {
		return rt.Err[*rt.List[int64]](mismatch("%s takes or returns a type std::wasm has no value for", export))
	}
	given := goInts(args)
	got := make([]int64, 0, len(given)/2)
	stack := make([]uint64, 0, len(want))
	for j := 0; j+1 < len(given); j += 2 {
		got = append(got, given[j])
		stack = append(stack, toStack(given[j], given[j+1]))
	}
	if !sameKinds(want, got) {
		return rt.Err[*rt.List[int64]](mismatch("%s takes %s, and the call passes %s", export, kindList(want), kindList(got)))
	}
	out, fail := inst.run(fr, fn, stack)
	if fail != nil {
		return rt.Err[*rt.List[int64]](fail)
	}
	results := make([]int64, 0, 2*len(resultKinds))
	for j, k := range resultKinds {
		results = append(results, k, fromStack(k, out[j]))
	}
	return rt.Ok[*rt.List[int64], *rt.List[string]](rt.ListFromGo(results, func(v int64) int64 { return v }))
}

// Drop is `Instance.drop`: inst's memory freed, and every later operation
// on it Err(Dropped). A second drop does nothing.
func Drop(h rt.WasmInstance) rt.Unit {
	inst := instanceOf(h)
	inst.mu.Lock()
	defer inst.mu.Unlock()
	if inst.mod != nil {
		_ = inst.mod.Close(inst.ctx)
		inst.mod = nil
	}
	inst.dropped = true
	return rt.Unit{}
}

// --- Memory --------------------------------------------------------------

// memory is the memory an import's function is handed: the calling
// instance's, until the import returns.
type memory struct{ mem api.Memory }

func memoryOf(h rt.WasmMemory) *memory {
	m, ok := h.Memory().(*memory)
	if !ok {
		rt.Trap("wasm: the value is not an instance's memory")
	}
	return m
}

// span is at and length as a range of mem, or the failure.
func span(mem api.Memory, at, length rt.Int) (uint32, uint32, *rt.List[string]) {
	size := uint64(0)
	if mem != nil {
		size = uint64(mem.Size())
	}
	a, okA := at.Int64()
	n, okN := length.Int64()
	if !okA || !okN || a < 0 || n < 0 || uint64(a)+uint64(n) > size {
		return 0, 0, failure("out_of_range", strconv.FormatUint(size, 10))
	}
	return uint32(a), uint32(n), nil
}

func read(mem api.Memory, at, length rt.Int) rt.Result[rt.Bytes, *rt.List[string]] {
	a, n, fail := span(mem, at, length)
	if fail != nil {
		return rt.Err[rt.Bytes](fail)
	}
	if n == 0 {
		return rt.Ok[rt.Bytes, *rt.List[string]]("")
	}
	view, _ := mem.Read(a, n)
	return rt.Ok[rt.Bytes, *rt.List[string]](rt.Bytes(view))
}

func write(mem api.Memory, at rt.Int, data rt.Bytes) rt.Result[rt.Unit, *rt.List[string]] {
	a, _, fail := span(mem, at, rt.SmallInt(int64(len(data))))
	if fail != nil {
		return rt.Err[rt.Unit](fail)
	}
	mem.Write(a, []byte(data))
	return rt.Ok[rt.Unit, *rt.List[string]](rt.Unit{})
}

func size(mem api.Memory) int64 {
	if mem == nil {
		return 0
	}
	return int64(mem.Size())
}

// withMemory runs f over inst's memory with inst.mu held, or answers why
// inst takes no operation.
func withMemory[T any](h rt.WasmInstance, f func(api.Memory) rt.Result[T, *rt.List[string]]) rt.Result[T, *rt.List[string]] {
	inst := instanceOf(h)
	inst.mu.Lock()
	defer inst.mu.Unlock()
	if fail := inst.usable(); fail != nil {
		return rt.Err[T](fail)
	}
	return f(inst.mod.Memory())
}

// Read is `Instance.read`: length bytes of inst's memory from at.
func Read(h rt.WasmInstance, at, length rt.Int) rt.Result[rt.Bytes, *rt.List[string]] {
	return withMemory(h, func(mem api.Memory) rt.Result[rt.Bytes, *rt.List[string]] { return read(mem, at, length) })
}

// Write is `Instance.write`: data into inst's memory from at.
func Write(h rt.WasmInstance, at rt.Int, data rt.Bytes) rt.Result[rt.Unit, *rt.List[string]] {
	return withMemory(h, func(mem api.Memory) rt.Result[rt.Unit, *rt.List[string]] { return write(mem, at, data) })
}

// Size is `Instance.size`: the size of inst's memory in bytes.
func Size(h rt.WasmInstance) rt.Result[int64, *rt.List[string]] {
	return withMemory(h, func(mem api.Memory) rt.Result[int64, *rt.List[string]] {
		return rt.Ok[int64, *rt.List[string]](size(mem))
	})
}

// MemoryRead is `Memory.read`, as Read is for an instance. After the
// import it was handed to returns, it is Err(Expired).
func MemoryRead(h rt.WasmMemory, at, length rt.Int) rt.Result[rt.Bytes, *rt.List[string]] {
	m := memoryOf(h)
	if m.mem == nil {
		return rt.Err[rt.Bytes](failure("expired"))
	}
	return read(m.mem, at, length)
}

// MemoryWrite is `Memory.write`, as Write is for an instance.
func MemoryWrite(h rt.WasmMemory, at rt.Int, data rt.Bytes) rt.Result[rt.Unit, *rt.List[string]] {
	m := memoryOf(h)
	if m.mem == nil {
		return rt.Err[rt.Unit](failure("expired"))
	}
	return write(m.mem, at, data)
}

// MemorySize is `Memory.size`, as Size is for an instance.
func MemorySize(h rt.WasmMemory) rt.Result[int64, *rt.List[string]] {
	m := memoryOf(h)
	if m.mem == nil {
		return rt.Err[int64](failure("expired"))
	}
	return rt.Ok[int64, *rt.List[string]](size(m.mem))
}

// --- run ------------------------------------------------------------------

// DefaultLimit is the memory limit of an instance whose program names
// none, and of `wasm.run`'s: 256 MiB.
const DefaultLimit = 256 << 20

// Run is `wasm.run`: export called once in a fresh instance of m with no
// imports and the default memory limit, by the calling convention
// std/wasm's `run` documents, answering the bytes it returns. The
// instance is dropped after.
func Run(h rt.WasmModule, export string, input rt.Bytes) rt.Result[rt.Bytes, *rt.List[string]] {
	m := moduleOf(h)
	if len(m.imports) > 0 {
		mod, name, _ := m.imports[0].Import()
		return rt.Err[rt.Bytes](failure("missing_import", mod, name))
	}
	inst := &instance{module: m, limit: DefaultLimit}
	inst.ctx = context.WithValue(context.Background(), instanceKey{}, inst)
	if fail := inst.instantiate(nil); fail != nil {
		return rt.Err[rt.Bytes](fail)
	}
	inst.mu.Lock()
	defer inst.mu.Unlock()
	defer func() {
		if inst.mod != nil {
			_ = inst.mod.Close(inst.ctx)
		}
	}()
	alloc, fn := inst.mod.ExportedFunction("alloc"), inst.mod.ExportedFunction(export)
	switch {
	case fn == nil:
		return rt.Err[rt.Bytes](failure("no_export", export))
	case alloc == nil:
		return rt.Err[rt.Bytes](failure("no_export", "alloc"))
	case !hasSignature(alloc, []int64{kindI32}, []int64{kindI32}):
		return rt.Err[rt.Bytes](mismatch("alloc must take an I32 and return an I32"))
	case !hasSignature(fn, []int64{kindI32, kindI32}, []int64{kindI64}):
		return rt.Err[rt.Bytes](mismatch("%s must take two I32s and return an I64", export))
	case uint64(len(input)) > math.MaxUint32:
		return rt.Err[rt.Bytes](mismatch("the input is %d bytes, past the 4 GiB a module addresses", len(input)))
	}
	out, fail := inst.run(nil, alloc, []uint64{uint64(len(input))})
	if fail != nil {
		return rt.Err[rt.Bytes](fail)
	}
	ptr := rt.SmallInt(int64(uint32(out[0])))
	if w := write(inst.mod.Memory(), ptr, input); w.Tag != rt.TagOk {
		return rt.Err[rt.Bytes](mismatch("alloc returned %d, and %d bytes from there are outside the module's memory", uint32(out[0]), len(input)))
	}
	if out, fail = inst.run(nil, fn, []uint64{out[0] & math.MaxUint32, uint64(len(input))}); fail != nil {
		return rt.Err[rt.Bytes](fail)
	}
	at, n := out[0]>>32, out[0]&math.MaxUint32
	got := read(inst.mod.Memory(), rt.SmallInt(int64(at)), rt.SmallInt(int64(n)))
	if got.Tag != rt.TagOk {
		return rt.Err[rt.Bytes](mismatch("%s returned %d bytes at %d, outside the module's memory", export, n, at))
	}
	return got
}

func hasSignature(fn api.Function, params, results []int64) bool {
	def := fn.Definition()
	return sameKinds(kindsOf(def.ParamTypes()), params) && sameKinds(kindsOf(def.ResultTypes()), results) &&
		len(def.ParamTypes()) == len(params) && len(def.ResultTypes()) == len(results)
}

// --- helpers --------------------------------------------------------------

func goInts(xs *rt.List[int64]) []int64 {
	var out []int64
	for c := xs; c != nil; c = c.Tail {
		out = append(out, c.Head)
	}
	return out
}

func kindsOf(ts []api.ValueType) []int64 {
	out := make([]int64, 0, len(ts))
	for _, t := range ts {
		if k, ok := kindOf(t); ok {
			out = append(out, k)
		}
	}
	return out
}

func sameKinds(a, b []int64) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

// kindList writes kinds as std/wasm's ValueType writes them, in brackets.
func kindList(kinds []int64) string {
	out := "["
	for i, k := range kinds {
		if i > 0 {
			out += ", "
		}
		out += kindNames[k&3]
	}
	return out + "]"
}
