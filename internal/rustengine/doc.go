// Package rustengine runs a program on the Rust engine (rust/nomi-vm's
// nomi-engine), in the place of internal/vm, for `nomi run`, `nomi test` and
// `nomi dap` under NOMI_ENGINE=rust. `nomi build` appends a program to the engine's binary
// as it does to nomi-vm, and the engine finds it there
// (rust/nomi-vm/src/attached.rs). A program that uses std::compiler is appended
// to the nomi-engine-compiler beside it, which has the compiler
// ([Engine.WithCompiler]).
//
// The compiler writes a program's image (vmhost.Program.EngineImage) to a
// file, and the engine runs it with this process's standard streams,
// environment and working directory. Its exit status is the command's. For a
// program the engine takes this process's place where the system can do that,
// so that Ctrl-C, which a terminal sends to every process of a command, is one
// signal to the program and not two. Tests run in a child process, and a
// temporary directory holds an image for each file
// (vmhost.Program.TestImage), or what the report says of one that did not load,
// and a manifest that says what the images do not (Image). internal/vm's TestIRImage_Export writes a record's manifest with
// the same parts, and the engine reads both with one reader
// (rust/nomi-vm/src/manifest.rs).
//
// # Debugging
//
// [Engine.Debug] starts `nomi-engine debug` on an image in a child process and
// answers a [Debugging]. The program has the child's three standard streams.
// Requests and events go over two pipes, the engine's descriptors 3 and 4, one
// JSON object a line (rust/nomi-vm's crate documentation, "The debugger's
// protocol"). [Debugging.Ask] may be called from any goroutine, and one
// goroutine takes the events in order ([Debugging.Next]). `wrote` says how many
// bytes the program has written to which stream, so its output keeps its place
// among the stops. Killing the process ends the program. A process gets
// descriptors beside its standard streams on Unix systems only, and Debug is
// refused elsewhere. internal/dap is the caller.
package rustengine
