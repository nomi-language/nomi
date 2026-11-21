// Package modfetch puts the modules a Nomi project needs into the Go module
// cache, through the module proxy protocol and the checksum database, with
// golang.org/x/mod and without the go command (docs/tooling.md, *Modules
// and dependencies*). A pure-Nomi dependency therefore needs no Go
// toolchain. internal/modcache decides which modules a project needs and
// reads them; this package downloads, verifies and extracts the ones the
// cache lacks (fetch.go), writes nomi.lock, and edits nomi.toml's
// [dependencies] for `nomi add`, `nomi remove` and `nomi update` (edit.go).
// `nomi new` and `nomi init` write the first nomi.toml
// (cmd/nomi/init_cmd.go).
//
// # Verifying and locking
//
// Every module zip, downloaded or already in the cache, is checked against
// the h1: hash nomi.lock holds for its version, and a different hash is a
// SECURITY ERROR that installs nothing. A zip nomi.lock does not hold is
// checked against the checksum database (GOSUMDB, unless GONOSUMDB,
// GOPRIVATE or GOSUMDB=off exempts it) when the fetch may update the lock
// (Options.Update: `nomi fetch`, `add`, `remove` and `update`, and
// GOFLAGS=-mod=mod), and kept for it; otherwise it is an error that says to
// run `nomi fetch`, as the go command's -mod=readonly default refuses a
// missing go.sum line. A downloaded go.mod is checked against the checksum
// database when the fetch may update; nomi.lock holds no go.mod hash.
//
// A plain fetch walks with the lock (modcache.Walk), so a run reads the
// locked versions. An updating one selects versions from the requirements
// alone (modcache.Resolve) and writes nomi.lock as that build list: each
// module from the proxy at its selected version with its verified hash,
// marked `direct` when the project names it. A file with the same text is
// not written again.
//
// A module GOPROXY sends `direct` (GOPRIVATE, GONOPROXY, or a proxy that
// does not have it) is downloaded by the go command, which reads version
// control; its hash is then checked against nomi.lock as any download's.
//
// # Editing [dependencies]
//
// Add, AddLocal, Remove and Update change the project's entries and write
// the table back through analysis.WriteDependencies, which keeps the
// file's comments, blank lines and other tables, keeps an entry's comment
// when the entry changes, and puts a new entry at the end of the table.
// Each then fetches with Update, so nomi.lock follows. Add names a module
// that holds a nomi.toml, under the name given, else the name an entry
// already gives its path, else the module's own [module].name; AddLocal
// writes a dir entry. Remove answers the modules nomi.lock held that the
// build no longer needs. Update moves entries with a version and no dir to
// their latest release and answers each change of the build list from the
// lock it read.
//
// A release `nomi` keeps the first-party lib/ modules at the version its
// prebuilt lib runners were cut at (Options.LibVersion; internal/ffirun
// package doc, "Prebuilt lib runners"), and every edit keeps the lib/
// entries on one version (alignLib).
//
// # Tests
//
// Under `go test` a download refuses unless GOMODCACHE is set, so no test
// writes the real module cache. Tests serve modules from a file:// GOPROXY
// and a test checksum database (fetch_test.go) or GOSUMDB=off, never the
// network.
package modfetch
