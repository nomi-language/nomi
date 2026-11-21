// Package ffirun builds and runs the Go FFI wrapper: the cached Go program
// that `nomi run`, `nomi check`, `nomi test` and `nomi build` use for a
// program with Go bindings. It is internal to the nomi CLI and not part of
// the public embedding API.
//
// The wrapper imports the bound Go packages and holds a host adapter per
// bound declaration. `run` and `test` run the program on the VM inside the
// wrapper; `check` stops after load and analysis; `nomi build` has the
// wrapper lower the image it appends to a runner built for the project
// (ProjectRunner). A pure-Nomi program runs in process with no wrapper.
// The wrapper reports as the `nomi` that starts it does, from the
// environment: NOMI_DIAGNOSTICS and NOMI_ALL_CALLS. Under `nomi check
// --format json` its check writes `nomi check`'s records on its stdout
// (vmhost.ReportCheck), which Check hands to the caller to pass through, and
// a wrapper whose Go does not compile is GoBuildReport's, which the records
// give the code GoBuildFailedCode.
//
// The path has three stages:
//
//  1. Discovery (discovery.go): walk up to the controlling go.mod, then
//     scan Nomi source for top-level `gopkg "import/path" as alias`
//     handles and `go alias.Symbol` type and function bindings, and
//     validate each binding against the Go package (validate.go).
//  2. Codegen (codegen.go): emit a single-file main package holding a VM
//     host table of adapters generated for each discovered binding, which
//     dispatches to vmhost's Check, Load and Run, Test, or an image build
//     on the entry path passed through the private --nomi-wrapper-mode
//     flag.
//  3. Cache (cache.go): keep the generated wrapper and its binary under
//     os.UserCacheDir()/nomi/builds/<hash>/ with a hash record, and
//     regenerate when go.mod, go.sum, the discovered set, the wrapper
//     template, the `nomi` that writes it (its build ID,
//     artifactcache.CompilerID, since its generator decides the adapters'
//     shape) or the compiler it links (identity.go) changes. The compiler
//     is in the key because the cached binary statically links the front
//     end, the IR builder and the VM, not just the generated main.go. A
//     directory whose project is gone, or that nothing has used for
//     artifactcache.Unused, is removed, and the count is bounded
//     (evict.go).
//
// Prepare runs the three stages and returns a Result the CLI acts on.
// CommandVM is the command that runs the cached wrapper binary.
//
// # Go standard library packages
//
// A bound Go standard library package is read from the source of the
// toolchain `go env GOROOT` names, with its build constraints for this
// platform (gostd.go), so `strings.ToUpper` is validated and adapted like a
// project package. It needs no go.mod: a project with none gets a wrapper
// that is its own module. The toolchain's version joins the cache key
// whenever a binding names a standard library package.
//
// # Maps
//
// A Go map crosses to Nomi in ascending key order, since a Nomi Map keeps
// insertion order and Go iterates randomly. A string, integer or float key
// (or a named type over one) sorts by cmp.Compare, NaN first; a bool key
// false first; a struct key by its exported fields in declaration order by
// the same rules; a time.Time key or field by Time.Compare (internal/hostgen,
// emit.go). Any other key type (pointer, interface, channel, array) is
// refused at generation, since its only order would differ between runs. A
// Nomi Map passed to Go needs no order.
//
// # Streams
//
// A Go io.Reader or io.ReadCloser result becomes a Reader handle over the Go
// value, and an io.Writer or io.WriteCloser result a Writer that hands it
// each write as made, leaving buffering to Go; either closes the Go value
// through its Close if it has one. A Reader or Writer passed to such a
// parameter reaches Go as an io.ReadCloser or io.WriteCloser calling the
// handle's own operations (hostadapt/streams.go), so Go reads the handle's
// buffer and writes in order with the program, under the handle's lock, on
// the frame of the binding's call (later, if Go keeps the stream). The
// match is by declared Go type, so a function returning a concrete type
// (`*gzip.Reader`) needs a one-line project Go function returning the
// interface.
//
// # Unexported fields
//
// The generator reads exported fields only. An unexported field's type is
// an unread placeholder (fieldType in gotypes.go, and gotypesimport.go for a
// type-checked package), since no value crosses through it. So a bound
// handle's internals may name types the reader cannot read, such as
// pgxpool's `*puddle.Pool[*connResource]`.
//
// # Ints
//
// A Nomi Int is exact at any size, so an Int position a Go fixed-width
// integer receives declares a type whose range fits it (spec §19 *How Nomi
// types project to Go*). The two stages split the work. Validation
// (projectionCheck.subtypeBase, validate.go) matches a subtype of a scalar,
// or an intersection of subtypes, against the Go type its base projects to,
// resolving a name the binding's file does not declare as the generator
// does: in the files beside it and the ones it imports, then std as this
// binary embeds it (SetStdSource, which package std calls; the compiler's
// source where nothing did), read only when a binding names such a type
// (validationModules). So
// `Int64`, `NonNegativeInt and Int64` and a project's `Pixels` fill an
// int64 slot. The generator then holds the range to the Go integer
// (hostgen's fits), and generateAdapters reports a hostgen.IntRangeError as
// an error at the binding, failing the build as a mismatch does, where
// other refusals become an adapter that answers the refusal when the
// program reaches it.
//
// # Context
//
// A leading context.Context parameter is left out of the match
// (withoutTaskContext, validate.go) and of the adapter's arity, and the
// adapter passes fr.Context() (internal/hostgen's isGoContext, beside the
// *rt.Frame parameter std's hosts take): the ambient deadline
// rt.EnterDeadline derived at the last `with App.context` rebind, ending
// when the task is cancelled. A context.Context anywhere else is refused, by
// validation and by the generator. tests/18-ffi-and-dynamic/context_ffi_app
// holds a Go call to the deadline.
//
// # The wrapper's module and its cache
//
// .nomi edits need no rebuild of the wrapper; Go changes change the key. The
// cache is safe to delete. Under `go test` the real one is refused, so tests
// set NOMI_FFIRUN_CACHE_ROOT.
//
// The wrapper's go.mod names the compiler module one of two ways
// (compilersource.go):
//
//   - A versioned `nomi` (main module version a tag, or a pseudo-version
//     from `go install ...@version`, no +dirty) requires
//     github.com/nomi-language/nomi at that version, and Go fetches it. The
//     cache key uses the version instead of hashing a tree.
//   - Any other build, including a checkout at an untagged commit, replaces
//     the module with the tree it was built from.
//
// NOMI_COMPILER_SOURCE=<checkout> forces the replace with that checkout.
//
// A project's go.mod holds only its own module and dependencies. The
// wrapper and the FFI runner `nomi build` makes add the compiler's require
// and replace, overriding any the project wrote, and merge the compiler's
// go.sum into theirs (gomod.go, stageGoSum;
// TestFFI_AProjectOutsideTheRepositoryRuns). A versioned `nomi` fetches the
// compiler at its version through GOPROXY, so every release tag must be
// pushed. TestReleaseArchive_RunsAGoBindingFromAFetchedModule (cmd/nomi)
// builds `nomi` as scripts/release.sh does and runs a Go binding with no
// checkout and no `go` on PATH. A bound package of a required module is
// read from the Go module cache. One that needs cgo is an error at its
// `gopkg`, since wrappers build with CGO_ENABLED=0.
//
// The `go` every build runs is internal/gotoolchain's: NOMI_GO, else the one
// on PATH, else the managed toolchain.
//
// # Prebuilt runners
//
// `nomi build` of a pure-Nomi program finds its runner without building one
// when it can: beside `nomi`, in a source checkout, in the download cache,
// or from the release (Runner; prebuilt.go's opening comment gives the
// order and the same-commit check).
//
// # Programs of a dependency's tool
//
// A dependency's tool (`nomi tool sqlkit generate`) runs in a wrapper built
// in the project's Go module, cached apart from the project's own
// (prepareModule), and reads the project's module graph through
// NOMI_MAIN_MODULE (internal/modcache package doc, "The main module").
package ffirun
