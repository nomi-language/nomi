// Package harvest writes out the programs that Go tests run or check, so that
// the Rust compiler and engine can hold what they do once Go is gone.
//
// A test binary that calls Start writes each program its tests give the front
// end into the directory that NOMI_HARVEST names, and does nothing without
// it. Every program goes through one function, observe. frontend.Observe calls
// it: every program a test loads, builds or runs is prepared there, whichever
// helper the test goes through. The tests of internal/analysis and
// internal/parser give a text to the parser themselves, so their helpers lex it
// with a function of their own (lex, lexWith, lexAt), which calls Source or File.
// Only the program is written. What it prints is not, and neither is what the
// test asserts: rust/nomi-cli/tests/expect gives each one to the Go command and
// records that (the harness guide, "The harvest").
//
// # Layout
//
//	<dir>/<package>/<Go test file>/<test>@<hash>/   its files
//	<dir>/<package>/<Go test file>/<test>@<hash>.run
//
// The .run file holds the path of its entry, and is written last. It is a
// .check file when the package's tests run none of their programs (Start), and
// `nomi check` answers for those. The standard input a test gives (Input) is the
// file .stdin beside it. The hash is of all of that, so a program has the same
// name in every run, whatever else ran, and two runs into one directory add up.
// In each file the program's own directory is written `<dir>`. No test sets a
// variable that changes what a program prints, or gives one arguments, so
// neither is written.
//
// # What is left out
//
// skipped.txt has a line for each program that is not written, with the
// reason: it is in the repository in another population's place (tests, docs,
// the tour, std), a generator made it, it is an expression or the statements of
// a body with no file around them, or it needs something only the test holds (a
// host table, a server, a file outside the program). What a test asks of Go's
// own data is no program, so nothing of it reaches this package, and neither do
// the texts of most tests that edit an open document
// (analysis.DocumentManager).
package harvest
