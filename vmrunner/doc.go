// Package vmrunner is the runtime half of `nomi build`: a runner binary reads
// the linked IR image `nomi build` appended to its own executable, decodes it
// and runs `main` on the VM exactly as `nomi run` does. A built binary runs
// at `nomi run` speed: it skips the front end and the lowering at startup
// and runs the same VM over the same IR. It is not native code.
//
// It links the VM, rt, the stdlib host adapters and the IR decoder, and no
// front end: no parser, analyzer, IR builder or LSP. vmrunner's deps test
// pins that. A program that crosses into std/compiler's hosts is the one
// exception, and its runner links nomi/vmrunner/compiler, which brings the
// front end with it.
//
// A native executable is the runner's bytes, then the image (its code, then
// its embedded files' region; files.go), then a fixed 24-byte trailer: the
// image's offset and length as little-endian uint64s and the magic
// "NOMIEXE\x01". The runner reads the code and maps the region. The Rust
// engine reads the same trailer (rust/nomi-vm/src/attached.rs). A
// WebAssembly runner carries the image inside the module instead (wasm.go).
//
// A runner nothing was appended to (nomi-vm) runs a .nomic file `nomi build
// --no-vm` wrote, handed to it by path or framed on stdin (imagefile.go,
// bare.go).
//
// It is a public package because an embedder that runs compiled programs is a
// separate Go module, which can import only this module's public packages.
// The tour's drawing runner (cmd/nomi-draw) is one such host inside this
// module: it boots each program's image (Boot, an Instance's Main) on the
// page's canvas and the block's files (WithDisplay, WithFiles), and shows
// a failure as the tour's compiler shows one (FormatFailure).
//
// # Pruning
//
// The image holds only the functions the VM's own reachability walk
// (vm.PruneImage) reaches from `main`, the boot and each `export fn`. Since
// it is the VM's walk, a call it did not foresee fails naming the callee
// rather than running something else.
// TestIRImage_PrunedProgramsMatchTheCommittedRecords (internal/vm) runs
// every corpus and tour program pruned against its record.
//
// The image names each source file as `go build -trimpath` would
// (vmhost's imageName): a stdlib module as `std/<file>.nomi`, a project file
// by its path from the project root, and an embedded file's source the same
// way. It records the project root only for a program that reaches
// std/compiler.
//
// # Runner variants
//
// Every runner comes in two tiers, never a combination. The untagged one
// links every std module's Go side. The lean build (nomi-vm-nonet,
// nomi-vm-reactor-nonet) is built with every optional family's tag
// (stdlibadapters.LeanTags) and links none, so a new family joins the full
// tier and adds no runner. std/compiler's runner is the full one with the
// front end linked, and has no lean build. In the lean build
// nomi_nonet fails the network crossings with an error, so it links no
// net/http, crypto/tls, crypto/x509 or net, and nomi_nowasm fails std::wasm's,
// so it links no wazero. Leaving the packages out is the only way to drop
// them, since importing net/http keeps its client transport alive through
// DefaultTransport; the wasip1 reactor goes from 27.9 to 17.9 MB stripped.
// No wasip1 runner has WebAssembly modules, whatever its tags: with wazero
// the reactor would declare 16.9 MiB of initial memory, past its 16.4 MiB.
//
// `go generate ./internal/stdlibadapters` writes the split by family
// (internal/hostgen/stdtable/familysplit.go, Families): adapters_gen.go holds
// every adapter that calls no family's package and the table of families
// with their crossings (stdlibadapters.Families), adapters_<key>_gen.go a
// family's adapters, built where it is, and adapters_no<key>_gen.go an
// error stub for each, built where it is not, so Bind names the same
// crossings in every build. `nomi build` appends to the lean runner when
// the pruned image reaches no family's crossing
// (vmhost.Program.UsesFamilies), and refuses a program that reaches a
// family no runner of its target has (runners.FamiliesOnTarget);
// runners.Variant.NoNetwork names, caches and finds the lean runner, and a
// prebuilt runner's -tags must match its name. A runner refuses an image
// that reaches a family it does not link before running anything
// (families.go).
//
// TestLeanVMImportsNoFamilyCode (cmd/nomi-vm) holds the packages out of the
// lean build on every target.
//
// # Image layout and embedded files
//
// An image is its code (ir.EncodeImage, ir.DecodeImage) followed by its
// files region: the contents of each file the code's ConstEmbeddeds name,
// once per SHA-256, back to back. The code's header gives its length
// (ir.ImageCodeLen) and the code ends with the region's table,
// ir.Image.Files (sum, size, offset). EncodeImage writes only the code, so
// the build cache (cmd/nomi's keptBuild) holds no file bytes. Whoever writes an output appends the
// region from disk (vmhost.WriteFilesRegion), streaming each file and
// refusing one whose size or sum changed. The paths come from the
// program's own lowering (Program.EmbeddedSources). A native executable's trailer, a .nomic's
// header and a js/wasm module's nomi.image section count the region in the
// image's length and are written head first (ImageFileHead,
// WasmImageSectionHead) so the region streams. A wasip1 module's image goes
// into its image area whole.
//
// files.go says how a runner reads the region in each place it can be.
// TestOpenImageAt_StartingReadsTheCodeAndAFileOnlyWhenRead counts the bytes
// read at start (25 KB for an image embedding 64 MiB) and checks that
// reading one small file reads none of a big one.
//
// # WebAssembly
//
// Nothing may follow a WebAssembly module's last section, so a wasm target
// carries the image inside the module (wasm.go). A wasip1 runner (nomi-vm
// or nomi-vm-reactor) holds it in a bss array of WasmImageAreaSize (4 MiB)
// that an added data segment fills (image_wasip1.go, EmbedWasmImage), so the
// module needs no file access and no symbols to be found, and a stripped
// release runner works. A js/wasm module carries it in a nomi.image custom
// section that nomi.js hands it as the nomiImage Uint8Array, and that it
// reads from its own file under nomi-node.mjs, the Node loader `nomi build`
// writes beside it with wasm_exec.js (image_js.go).
//
// # The wasip1 reactor
//
// `--target wasip1/wasm` of a program with an `export fn` appends it to
// cmd/nomi-vm-reactor: the VM linked -buildmode=c-shared as a WASI reactor
// exporting `_initialize` and the generic call ABI of vmrunner/reactor. A
// program without one stays a command module. The ABI is generic because Go
// fixes export names when the runner is compiled and one runner serves
// every program, so function names travel as data.
//
// Each `export fn` is recorded in the image with std/json's converters
// instantiated at its parameters' and result's types, so a call crosses as
// JSON text. A runner boots an image once, runs its `main`, then runs one
// exported function at a time on that booted program (Instance, exports.go).
// The same image records each of the program's own `host fn`s with the same
// converters the other way (ir.HostFn), so a host that is not Go answers it
// in JSON: WithHostCalls binds a host table whose functions encode the
// operands on the calling frame, hand them to a HostCaller (the reactor's
// nomi.host_call import), and decode its `{"ok": ...}` or fail the call
// with its `{"error": ...}` (hostcalls.go).
//
// `nomi build-vm --reactor` copies out nomi-vm-reactor with nothing embedded
// (image area length zero), so a host compiles it once, instantiates it per
// script and hands each instance one .nomic through nomi_load, or
// nomi_load_with, whose JSON options hold the script to a list of std
// names and a list of host function keys ("std" and "host",
// WithEffectsFrom) and bound its boot and calls ("timeout_ms",
// WithStop and the context Instance.Call takes); nomi_call_with bounds one
// call. The reactor's package doc lists the options. A reactor with an
// embedded program refuses nomi_load of another. Releases ship the
// reactor in the wasip1 runners archive beside nomi-vm. It also writes nomi-wasi.js
// and nomi-wasi.d.ts (rust/nomi-compile/assets): a dependency-free ES module
// implementing the WASI preview1 imports the reactor needs (stdio, clocks,
// random, a blocking poll_oneoff sleep, no preopens, ENOSYS for any other
// import), offering loadRuntime, load and call, and run, in browsers and
// Node (TestBuildCommand_ReactorWritesTheWasiLoader drives it in Node).
// `nomi build --target wasip1/wasm` writes the same two files beside a
// reactor with an embedded program; there load() and run() with no
// argument call nomi_load with length 0, which boots the embedded program
// and returns its exports (a reactor with none refuses it).
//
// # Holding and bounding a program
//
// A host that loads programs it did not write holds each to a list of the
// effects it may have (WithEffects, effects.go), or
// to a list of std names and one of host function keys, each holding only
// its own kind of call (WithEffectsFrom, the reactor's options). The
// load runs the VM's reach walk (vm.ReachedEffects) over the decoded
// image from everything a host can run (hostRoots: main, the boot, each
// exported function and `host fn` with its converters) and refuses, before the boot, any
// effect a list that holds it does not allow. The rule that names an
// effect and the check against the list are internal/effects's, which vmhost calls for
// nomi.toml's lists and its own host list, and the refusal reads in
// vmhost's words, at the file and line the image records, since a runner
// has no source. What a runner cannot know it does not guess: an image
// records no Go import path, so a `host fn` of the program's is
// `host:<key>`. A `std::`
// name is checked against the std modules as nomi.toml's lists are, by
// effects.UnknownStdName over the list `go generate
// ./internal/stdlibadapters` writes into internal/effects, so the
// runner needs no front end to know them. Every std/compiler crossing
// counts as an effect named std::compiler, since the runner cannot read
// which of them are pure.
//
// A load or run is bounded by WithStop's context, and each later call or
// Main by its own (internal/vm's within.go, the mechanism a test case's
// time limit uses): a stop ends the activation and the tasks it started,
// and the program stays booted. The bound reads its deadline from the
// clock as the program runs, because a wasip1 module has one thread and Go
// never preempts it, so a timer cannot end a loop there.
//
// # Compiled programs
//
// `--no-vm` writes the image alone as a compiled program, <entry>.nomic:
// a header (the magic `NOMIC`, the program format version, flags, the
// version of the `nomi` that wrote it and the image's length, its integers
// little-endian, as imagefile.go lays out) and the image. It needs no Go
// toolchain. It records the exported functions, so a reactor can call
// them. A nomi-vm with nothing appended runs one by path or framed on
// stdin, and `nomi run` runs one in process.
//
// A field added to an IR node fails TestImage_EveryNodeFieldIsEncoded
// (internal/ir) until the encoder, decoder and ir.FormatVersion carry it.
// The bump makes every nomi-vm refuse old .nomic files by name.
//
// # Runners from a release
//
// A release `nomi` carries its own platform's nomi-vm and nomi-vm-nonet,
// gzipped, and `nomi build` for that platform unpacks the one it needs into
// its cache once. The release also ships each platform's two in a runners
// archive and std/compiler's in a compiler archive. `nomi build` uses a
// runner beside `nomi` only after checking it comes from the same commit
// and is the variant asked for, by its build tags. A runner `nomi` neither
// carries nor has beside it, another platform's or std/compiler's, is
// downloaded, checksum-verified and cached from the same release
// (internal/runners/prebuilt.go), so a release `nomi` never builds one. A
// wasm runner's commit is read from its data section (internal/gobuildinfo),
// since debug/buildinfo cannot read a WebAssembly module.
package vmrunner
