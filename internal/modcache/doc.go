// Package modcache answers which modules a Nomi project needs, at which
// versions, under which names, and where each one is: a local directory a
// [dependencies] entry names with `dir`, or its extracted copy in the Go
// module cache (GOMODCACHE). It reads only the disk and never downloads, so
// the language server, the checker and the FFI wrapper can use it.
// internal/modfetch puts missing modules in the cache; a process that may
// download (the `nomi` CLI, cmd/nomi/modules_cmd.go) installs it with
// SetFetcher, and Load calls it before reading, so `run`, `test`, `check`
// and `build` download a module before the front end reads the cache. The
// language server installs none and never downloads.
//
// # The manifest and the lock
//
// A module's nomi.toml is the one file it states its dependencies in
// (manifest.go). ParseModuleFile reads its [module] name and path and its
// [dependencies] table, whose entries (DependencyEntry, the type analysis's
// manifest declares the table with) hold `module` and `version`, `dir`, or
// all three. The key of an entry is the name the module's own files import
// the dependency by. ManifestProblem places an error in the table at its
// key, so analysis can report it at its line.
//
// nomi.lock beside the project's nomi.toml (lock.go) locks the build list:
// one line per module from the proxy, its path, its selected version, the
// h1: hash of its zip and `direct` for a module the project names, sorted
// by path. A local module has no line. modfetch writes it and checks every
// download against it.
//
// # The walk
//
// Walk reads the main module's nomi.toml, then each reached module's own
// nomi.toml from its directory, and follows the [dependencies] of each. A
// version is selected for each module path reached: the highest any
// reached module asks for, and, in Walk, at least the version nomi.lock
// locks. Only selected versions' requirements are read, and the walk
// repeats until no reached module asks for a higher one, so with the lock
// current it reads the lock's build list and no version the lock lacks.
// Resolve is the same walk without the lock: the versions the requirements
// alone select, which `nomi fetch`, `add`, `remove` and `update` lock.
// Missing lists the selected versions the cache lacks.
//
// # Names
//
// Name resolution is per module. Graph.Names is each name the project's
// files import a dependency by, and each Dep's Names is the same for that
// dependency's own files, from its own [dependencies] and its own
// [module].name (NamesAt answers either by directory). A consumer's keys
// never reach a dependency's files. Each module also has one name in the
// program (Dep.Name), the first segment of its files' keys and the key of
// its entry under [effects.deps.modules]: the project's key for a module
// the project names, else the key of the first module that reaches it,
// with `~2`, `~3` added when that name is taken by another module or by a
// file or directory at the project's root (rootNames). A tool of a
// dependency runs under the project's key for it, and reads its table in
// the project's nomi.toml by that key (cmd/nomi's `nomi tool`,
// vmhost.ToolModuleEnv); a dependency's own [module].name (Dep.Self) is
// only what an effects list that writes it is told to write instead.
//
// # The main module
//
// As Go reads a replace only in the main module, a `dir` applies only in
// the module being built. There a dir entry is the module's directory, and
// one with a module path also stands for that path wherever another module
// requires it. In a dependency's nomi.toml, dir entries are not read: an
// entry with `module` and `version` is taken from the proxy, and one with
// only a dir is skipped, since it names a directory of the dependency's own
// checkout (sqlkit's `../migrate`) that its module cache copy lacks.
//
// A dependency's tool (`nomi tool sqlkit generate`) is a program rooted in
// the dependency's directory, so `nomi tool` sets NOMI_MAIN_MODULE
// (MainModuleEnv) to the project root, and while it is set a graph rooted
// at a module the project needs is the project's (MainModule, asked by
// Walk, Resolve, Load's fetch and ffirun.Prepare). The tool then reads
// sibling modules at the project's versions and through its dir entries,
// which `nomi add` and `nomi update` keep on one commit for lib/ modules. It
// is an environment variable so the FFI wrapper the tool runs in reads the
// same graph. TestLibRelease_ToolOfAModuleFromTheCache (cmd/nomi) runs
// sqlkit's generator from the module cache on the prebuilt lib wrapper and
// in one built with Go.
//
// # Errors name a nomi command
//
// A Nomi user edits nomi.toml through `nomi` and never runs `go` for a Nomi
// dependency, so an error or hint about a missing dependency names the
// `nomi` command that fixes it: ImportProblem for an import whose first
// name no file and no [dependencies] entry gives (`nomi add`, with the
// directory when one nearby holds a module of that name), or a dependency
// that is not a Nomi module; MissingHint for a needed module the cache
// lacks (`nomi fetch`). For a `gopkg` no go.mod provides, the checker and a
// run's FFI validation give the same answer (ffirun.GoImportProblemFix).
package modcache
