// Package rustengine runs a program on the Rust engine (rust/nomi-vm's
// nomi-engine), in the place of internal/vm, for `nomi run` and `nomi test`
// under NOMI_ENGINE=rust.
//
// The compiler writes a program's image (vmhost.Program.EngineImage) to a
// temporary directory and the engine runs it as a child process with this
// one's standard streams, environment and working directory. Its exit status
// is the command's. For tests the directory holds an image for each file
// (vmhost.Program.TestImage), or what the report says of one that did not load,
// and a manifest that says what the images do not (Image). internal/vm's TestIRImage_Export writes a record's manifest with
// the same parts, and the engine reads both with one reader
// (rust/nomi-vm/src/manifest.rs).
package rustengine
