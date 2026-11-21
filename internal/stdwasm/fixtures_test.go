package stdwasm

import (
	"bytes"
	"encoding/binary"
	"os"
	"path/filepath"
	"testing"
)

// The test modules are assembled here by hand, from the text in
// testdata/<name>.wat beside each, so the tests need no WebAssembly
// toolchain. TestFixturesAreTheirAssembly holds testdata/<name>.wasm to
// what this file assembles; NOMI_REGENERATE_EXPECTATIONS=1 writes them.

// The value types, as the binary format writes them.
const (
	tI32 = 0x7f
	tI64 = 0x7e
	tF32 = 0x7d
	tF64 = 0x7c
)

// The instructions the fixtures use, by their opcodes.
const (
	opUnreachable = 0x00
	opBlock       = 0x02
	opLoop        = 0x03
	opIf          = 0x04
	opEnd         = 0x0b
	opBr          = 0x0c
	opBrIf        = 0x0d
	opCall        = 0x10
	opLocalGet    = 0x20
	opLocalSet    = 0x21
	opLocalTee    = 0x22
	opGlobalGet   = 0x23
	opGlobalSet   = 0x24
	opI32Load     = 0x28
	opI32Load8U   = 0x2d
	opI32Store8   = 0x3a
	opMemoryGrow  = 0x40
	opI32Const    = 0x41
	opI64Const    = 0x42
	opF32Const    = 0x43
	opF64Const    = 0x44
	opI32Eq       = 0x46
	opI32LtU      = 0x49
	opI32GeU      = 0x4f
	opI32Add      = 0x6a
	opI32Sub      = 0x6b
	opI32Mul      = 0x6c
	opI32DivS     = 0x6d
	opI64Add      = 0x7c
	opI64Or       = 0x84
	opI64Shl      = 0x86
	opF32Mul      = 0x94
	opF32Div      = 0x95
	opF64Mul      = 0xa2
	opF64Div      = 0xa3
	opI64ExtendU  = 0xad
	blockEmpty    = 0x40
)

func uleb(n uint64) []byte {
	var out []byte
	for {
		b := byte(n & 0x7f)
		n >>= 7
		if n != 0 {
			out = append(out, b|0x80)
			continue
		}
		return append(out, b)
	}
}

func sleb(n int64) []byte {
	var out []byte
	for {
		b := byte(n & 0x7f)
		n >>= 7
		if (n == 0 && b&0x40 == 0) || (n == -1 && b&0x40 != 0) {
			return append(out, b)
		}
		out = append(out, b|0x80)
	}
}

func name(s string) []byte { return append(uleb(uint64(len(s))), s...) }

func vec(items ...[]byte) []byte {
	out := uleb(uint64(len(items)))
	for _, it := range items {
		out = append(out, it...)
	}
	return out
}

func cat(parts ...[]byte) []byte { return bytes.Join(parts, nil) }

func i32c(n int32) []byte { return append([]byte{opI32Const}, sleb(int64(n))...) }
func i64c(n int64) []byte { return append([]byte{opI64Const}, sleb(n)...) }
func f32c(bits uint32) []byte {
	return binary.LittleEndian.AppendUint32([]byte{opF32Const}, bits)
}
func f64c(bits uint64) []byte {
	return binary.LittleEndian.AppendUint64([]byte{opF64Const}, bits)
}
func get(i uint64) []byte { return append([]byte{opLocalGet}, uleb(i)...) }

// funcType is a type section entry.
func funcType(params, results []byte) []byte {
	return cat([]byte{0x60}, vec(each(params)...), vec(each(results)...))
}

func each(ts []byte) [][]byte {
	out := make([][]byte, len(ts))
	for i, t := range ts {
		out[i] = []byte{t}
	}
	return out
}

// fn is one defined function: its type's index, its locals by type, its
// code without the final end, and the name it is exported as, if any.
type fn struct {
	typ    uint64
	locals []byte
	code   []byte
	export string
}

// mod is a module to assemble.
type mod struct {
	types   [][]byte
	imports [][]byte // each module, name and type index
	memory  []byte   // the memory section's one entry, or nil
	globals [][]byte
	funcs   []fn
}

func section(id byte, body []byte) []byte {
	return cat([]byte{id}, uleb(uint64(len(body))), body)
}

func (m mod) assemble() []byte {
	out := []byte("\x00asm\x01\x00\x00\x00")
	out = append(out, section(1, vec(m.types...))...)
	if len(m.imports) > 0 {
		out = append(out, section(2, vec(m.imports...))...)
	}
	var idx [][]byte
	var exports [][]byte
	var bodies [][]byte
	for i, f := range m.funcs {
		idx = append(idx, uleb(f.typ))
		if f.export != "" {
			exports = append(exports, cat(name(f.export), []byte{0x00}, uleb(uint64(len(m.imports)+i))))
		}
		var locals [][]byte
		for _, t := range f.locals {
			locals = append(locals, []byte{1, t})
		}
		body := cat(vec(locals...), f.code, []byte{opEnd})
		bodies = append(bodies, cat(uleb(uint64(len(body))), body))
	}
	out = append(out, section(3, vec(idx...))...)
	if m.memory != nil {
		out = append(out, section(5, vec(m.memory))...)
		exports = append(exports, cat(name("memory"), []byte{0x02, 0x00}))
	}
	if len(m.globals) > 0 {
		out = append(out, section(6, vec(m.globals...))...)
	}
	out = append(out, section(7, vec(exports...))...)
	return append(out, section(10, vec(bodies...))...)
}

func importFunc(module, field string, typ uint64) []byte {
	return cat(name(module), name(field), []byte{0x00}, uleb(typ))
}

// mutableI32 is a mutable i32 global starting at n.
func mutableI32(n int32) []byte { return cat([]byte{tI32, 0x01}, i32c(n), []byte{opEnd}) }

// fixtures is every test module, by its file name without the extension.
var fixtures = map[string]mod{
	// values.wat: a function of each value type, the traps, memory
	// growth, and an `_initialize` that sets the global `ready` reads.
	"values": {
		types: [][]byte{
			funcType([]byte{tI32, tI32}, []byte{tI32}), // 0
			funcType([]byte{tI64, tI64}, []byte{tI64}), // 1
			funcType([]byte{tF32, tF32}, []byte{tF32}), // 2
			funcType([]byte{tF64, tF64}, []byte{tF64}), // 3
			funcType(nil, []byte{tF64}),                // 4
			funcType(nil, []byte{tF32}),                // 5
			funcType(nil, nil),                         // 6
			funcType(nil, []byte{tI32}),                // 7
			funcType([]byte{tI32}, []byte{tI32}),       // 8
			funcType([]byte{tI32}, nil),                // 9
			funcType(nil, []byte{tI32, tI64}),          // 10
		},
		memory:  []byte{0x00, 0x01}, // at least 1 page, no maximum
		globals: [][]byte{mutableI32(0)},
		funcs: []fn{
			{typ: 0, code: cat(get(0), get(1), []byte{opI32Add}), export: "add_i32"},
			{typ: 1, code: cat(get(0), get(1), []byte{opI64Add}), export: "add_i64"},
			{typ: 2, code: cat(get(0), get(1), []byte{opF32Mul}), export: "mul_f32"},
			{typ: 3, code: cat(get(0), get(1), []byte{opF64Mul}), export: "mul_f64"},
			{typ: 4, code: f64c(0x7ff4_0000_0000_0001), export: "nan_payload_f64"},
			{typ: 4, code: f64c(0xfff8_0000_0000_0000), export: "negative_nan_f64"},
			{typ: 5, code: f32c(0xffc0_0001), export: "negative_nan_f32"},
			{typ: 6, code: []byte{opUnreachable}, export: "unreachable"},
			{typ: 7, code: cat(i32c(-1), []byte{opI32Load, 0x02, 0x00}), export: "out_of_bounds"},
			{typ: 0, code: cat(get(0), get(1), []byte{opI32DivS}), export: "divide"},
			{typ: 8, code: cat(get(0), []byte{opMemoryGrow, 0x00}), export: "grow"},
			{typ: 9, code: cat(get(0), []byte{opMemoryGrow, 0x00}, i32c(-1), []byte{opI32Eq, opIf, blockEmpty, opUnreachable, opEnd}), export: "grow_or_trap"},
			{typ: 10, code: cat(i32c(1), i64c(2)), export: "pair"},
			{typ: 6, code: cat(i32c(42), []byte{opGlobalSet, 0x00}), export: "_initialize"},
			{typ: 7, code: []byte{opGlobalGet, 0x00}, export: "ready"},
		},
	},
	// imports.wat: two functions that call the imports they are named
	// for, one over memory and one over a value.
	"imports": {
		types: [][]byte{
			funcType([]byte{tI32, tI32}, nil),    // 0
			funcType([]byte{tI64}, []byte{tI64}), // 1
		},
		imports: [][]byte{importFunc("env", "shout", 0), importFunc("env", "twice", 1)},
		memory:  []byte{0x00, 0x01},
		funcs: []fn{
			{typ: 0, code: cat(get(0), get(1), []byte{opCall, 0x00}), export: "shout"},
			{typ: 1, code: cat(get(0), []byte{opCall, 0x01}), export: "twice"},
		},
	},
	// upper.wat: `wasm.run`'s calling convention, a bump allocator and a
	// function that uppercases ASCII letters in place.
	"upper": {
		types: [][]byte{
			funcType([]byte{tI32}, []byte{tI32}),       // 0: alloc
			funcType([]byte{tI32, tI32}, []byte{tI64}), // 1: upper
		},
		memory:  []byte{0x00, 0x01},
		globals: [][]byte{mutableI32(1024)},
		funcs: []fn{
			{typ: 0, locals: []byte{tI32}, export: "alloc", code: cat(
				[]byte{opGlobalGet, 0x00, opLocalSet, 0x01},
				[]byte{opGlobalGet, 0x00}, get(0), []byte{opI32Add, opGlobalSet, 0x00},
				get(1),
			)},
			{typ: 1, locals: []byte{tI32, tI32}, export: "upper", code: cat(
				[]byte{opBlock, blockEmpty, opLoop, blockEmpty},
				get(2), get(1), []byte{opI32GeU, opBrIf, 0x01},
				// the address, then the byte there less 32 when it is a-z
				get(0), get(2), []byte{opI32Add},
				get(0), get(2), []byte{opI32Add, opI32Load8U, 0x00, 0x00, opLocalTee, 0x03},
				get(3), i32c(97), []byte{opI32Sub}, i32c(26), []byte{opI32LtU}, i32c(32), []byte{opI32Mul, opI32Sub},
				[]byte{opI32Store8, 0x00, 0x00},
				get(2), i32c(1), []byte{opI32Add, opLocalSet, 0x02},
				[]byte{opBr, 0x00, opEnd, opEnd},
				get(0), []byte{opI64ExtendU}, i64c(32), []byte{opI64Shl},
				get(1), []byte{opI64ExtendU, opI64Or},
			)},
		},
	},
}

// fixture is the committed module name.
func fixture(t testing.TB, name string) []byte {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("testdata", name+".wasm"))
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestFixturesAreTheirAssembly(t *testing.T) {
	for n, m := range fixtures {
		want := m.assemble()
		path := filepath.Join("testdata", n+".wasm")
		if os.Getenv("NOMI_REGENERATE_EXPECTATIONS") == "1" {
			if err := os.WriteFile(path, want, 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		got, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if !bytes.Equal(got, want) {
			t.Errorf("%s is not what fixtures_test.go assembles; rerun with NOMI_REGENERATE_EXPECTATIONS=1", path)
		}
		if _, err := os.Stat(filepath.Join("testdata", n+".wat")); err != nil {
			t.Errorf("%s has no .wat source beside it: %v", path, err)
		}
	}
}
