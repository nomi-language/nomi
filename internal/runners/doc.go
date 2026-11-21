// Package runners finds, checks, downloads, builds and caches the runners
// `nomi build` appends a program's IR image to: cmd/nomi-vm, the wasip1
// reactor cmd/nomi-vm-reactor, and the lean variant of each (Variant).
// `nomi build`, `nomi build-vm`, `nomi build --web` and `nomi run --web`
// call it. Running, checking and testing a program use none of it.
//
// A runner is built from the compiler's own module and shared by every
// program: one per compiler identity, target and variant (with or without
// std/compiler's hosts). A wasip1 program with an `export fn` is appended
// to the reactor instead, the same VM linked with -buildmode=c-shared as a
// WASI reactor. The cache key holds the compiler identity
// (CompilerIdentity), because a runner is a binary linking the compiler's
// VM and rt: a warm cache must not serve one built from a different tree.
//
// # Finding a runner
//
// Runner answers a runner for a target and variant without building one
// when it can: beside `nomi`, then built from a source checkout, then in the
// download cache, then from the release this `nomi` was cut as, which
// ReleaseVersion names (scripts/release.sh stamps it). prebuilt.go's
// opening comment gives the order and the check that a prebuilt runner comes
// from the same commit as `nomi`.
//
// # The compiler's source
//
// A runner built from source needs the compiler module
// (ResolveCompilerSource, compilersource.go): the checkout this `nomi` was
// built from; for a versioned `nomi` (main module version a tag, or a
// pseudo-version from `go install ...@version`, no +dirty) that version,
// which Go fetches; or the checkout NOMI_COMPILER_SOURCE names. The Go FFI
// wrapper (internal/ffirun) links the compiler module from the same source.
//
// # The cache
//
// Every cache directory, a runner's and a Go FFI wrapper's alike, is made
// through CacheDirForKey under os.UserCacheDir()/nomi/builds/<hash>/, or
// under NOMI_FFIRUN_CACHE_ROOT, which a test must set. A runner's vm.json
// (Record) says which compiler, target and variant built it, and a runner
// is reused only when every field matches (Cached). Each directory records
// the root it belongs to; one whose root is gone, or that nothing has used
// for artifactcache.Unused, is removed, and the count is bounded by
// NOMI_FFIRUN_CACHE_MAX_ENTRIES (evict.go).
//
// The `go` every build runs is internal/gotoolchain's: NOMI_GO, else the one
// on PATH, else the managed toolchain.
package runners
