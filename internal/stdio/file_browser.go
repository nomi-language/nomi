//go:build js && wasm

package stdio

import "github.com/nomi-language/nomi/rt"

// This file replaces file.go in a js/wasm build: the browser build the
// language tour runs visitors' programs on, and `nomi build --target
// js/wasm` and `--web`. There Go's os calls go to wasm_exec.js's `fs` shim,
// which answers ENOSYS, so the build answers `Unsupported` itself: the
// target has no `files` capability (stdlibbindings' classes), which `nomi
// build` refuses at the call sites unless `--allow-unsupported files` is
// given.

// Target is the target name an Unsupported error in this build gives.
const Target = "js/wasm"

// ReadFile answers Unsupported: a js/wasm module has no file system.
func ReadFile(string) rt.Result[string, rt.IOError] {
	return rt.Err[string](unsupported("io.read_file"))
}

// WriteFile answers Unsupported: a js/wasm module has no file system.
func WriteFile(string, string) rt.Result[rt.Unit, rt.IOError] {
	return rt.Err[rt.Unit](unsupported("io.write_file"))
}

func unsupported(op string) rt.IOError {
	return rt.IOError{Tag: rt.TagIOUnsupported, Operation: op, Target: Target}
}
