// Package rustengine runs a program on the Rust engine (rust/nomi-vm's
// nomi-engine), in the place of internal/vm, for `nomi run` and `nomi test`
// under NOMI_ENGINE=rust.
//
// The compiler writes a program's image (vmhost.Program.EngineImage) to a
// temporary directory and the engine runs it as a child process with this
// one's standard streams, environment and working directory. Its exit status
// is the command's.
package rustengine
