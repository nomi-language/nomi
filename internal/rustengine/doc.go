// Package rustengine runs a program on the Rust engine (rust/nomi-vm's
// nomi-engine), in the place of internal/vm, for `nomi run` and `nomi test`
// under NOMI_ENGINE=rust. `nomi build` appends a program to the engine's binary
// as it does to nomi-vm, and the engine finds it there
// (rust/nomi-vm/src/attached.rs).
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
package rustengine
