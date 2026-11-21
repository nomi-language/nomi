// Package stdwasm is std/wasm/host: WebAssembly modules compiled and run
// by wazero (github.com/tetratelabs/wazero, pure Go). std/wasm is Nomi,
// lowered with each program, over it; internal/hostgen/stdtable's
// alsoImplements names this package as std/wasm/host's.
//
// # Modules
//
// Compile checks and compiles a module's bytes, once a process for the
// same bytes (by their SHA-256), each in a wazero runtime of its own. The
// runtime's compilation cache is the module's own directory under the
// artifact cache, artifacts/wasm/<sha256>/ (cache.go), so a later process
// reads the machine code back instead of compiling again, and the
// artifact cache's one pruning rule keeps it: using a module touches its
// directory, and a process prunes the directories nothing has used for
// two weeks once a day. With no artifact cache (NOMI_ARTIFACT_CACHE=off,
// or a target with no file system) a module compiles in each process. On
// amd64 and arm64 wazero compiles to machine code; elsewhere, wasip1 and
// js/wasm included, it interprets, 20 to 50 times slower.
//
// # Instances
//
// Instantiate makes an anonymous instance of a module in the module's
// runtime. Its function imports are served by one host module per import
// module name, instantiated once a module, whose functions find the
// instance whose call reached them in the call's context and call the Nomi
// function that instance was given for the import (serve). Nothing else is
// given to a module: no WASI, and no import of a memory, a table or a
// global. Each import's declared types are checked against the module's at
// instantiation.
//
// An instance's memory is allocated through
// experimental.WithMemoryAllocator, which grows it to the instance's limit
// and refuses past it, so `memory.grow` answers -1 inside the module. A
// module whose initial memory is over the limit makes wazero's slice of the
// refused allocation panic before the instance is registered; instantiate
// recovers that panic as memory_limit.
//
// One operation runs on an instance at a time (instance.mu), a call
// holding the lock for its length, so a task waits while another task's
// call runs, and an import must not call the instance it serves. A call
// that traps leaves the instance dead and closed; an import whose Nomi
// function fails with a Nomi trap stops the wasm, and once the instance is
// dead the call goes on unwinding with the same panic, so the trap is the
// trap of the call that reached the import. A trap is classified by
// wazero's runtime error text (wazeroTraps), which
// TestCall_TrapsLeaveTheInstanceDead provokes for each kind; any other is
// `other` with the text. A call that refused growth and then trapped is
// memory_limit. An instance looks each export up in wazero once (each
// lookup makes a call engine) and keeps it (instance.exports).
//
// Nothing interrupts a call: the module runs until it returns or traps, as
// a Go call does (the Unbounded rows). A call is one call into the host,
// so while its task is stopping (cancelled, past its deadline, or its
// context ended by a test case's limit) an import's Nomi function runs to
// its end on rt.Unstoppable's frame, as a deferred call runs, and the task
// stops at its next safe point once the call returns. An import may declare
// the values it answers while its task is stopping (instance.stopping);
// serve answers them without running Nomi code, so a module that polls an
// import to learn whether to stop, as SQLite's progress handler does, ends
// its call early and stays usable.
//
// # The boundary
//
// A value crosses as two Int64s, its kind (0 i32, 1 i64, 2 f32, 3 f64) and
// its bits, an i32 sign-extended and a float as its IEEE pattern. A NaN
// keeps its bits here; std/wasm reads every NaN as Float.nan(), so the bits
// of a NaN an architecture makes never reach a program. A failure crosses
// as a list of strings, its kind first ("Failures" in wasm.go), which
// std/wasm reads into its Error.
//
// Run is `wasm.run` and RunOn `Instance.run`, by one convention
// (instance.convention): `alloc(size) -> ptr`, the input written there,
// the named function called with (ptr, len), and the (ptr << 32 | len) it
// returns read back. Run does it in a fresh instance with no imports and
// the default limit, dropped after; RunOn in a live instance, so a request
// and its answer cross in one call.
//
// The modules the tests run are assembled by fixtures_test.go from the
// text in testdata/<name>.wat, with no WebAssembly toolchain.
package stdwasm
