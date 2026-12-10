package analysis

import (
	"errors"
	"fmt"
	"maps"
	"os"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/pkgcache"
)

// BuildProject is the project-wide build entry point. Given an entry
// file's parsed nodes, it discovers every reachable user-module file,
// runs three sweeps across all of them, and returns the entry file's
// FileAnalysis.
//
// The three sweeps:
//
//	Sweep A — register top-level symbols across every file
//	          (defineSymbolStub). After this, every symbol in the
//	          project is registered somewhere.
//
//	Sweep B — walk type annotations and function bodies across every
//	          file (defineSymbolAnnotations + buildModuleBodies).
//	          Because Sweep A finished, qualified-name lookups
//	          (e.g. iter.Iter<T> from another file) succeed
//	          regardless of file order.
//
//	Sweep C — BuildTypes for each file. The TypeRegistry consulted by
//	          ResolveTypeExpr is populated from each file's now-fully-
//	          populated ModuleScope.
//
// Cyclic imports between user files resolve naturally — by Sweep B
// every file's symbols are visible. A separate per-file
// BuildFileWithStdlib path is available for stdlib loading and for
// any callers that don't have a project context.
//
// CheckTypes is NOT run here — callers (DocumentManager.analyze,
// internal/frontend's Checker.Analyze) layer it on top.
func BuildProject(entryNodes []ast.Node, primitives *Scope, modules map[string]*Scope, stdlibFAs map[string]*FileAnalysis, projectRoot string, loader FileLoader) *FileAnalysis {
	entryFA, _, _ := buildProjectWithCache(entryNodes, primitives, modules, stdlibFAs, projectRoot, "", "", false, loader, nil, nil)
	return entryFA
}

// BuildProjectWithCache is BuildProject's variant that also returns the
// per-module FileAnalysis cache and the per-module post-derive node
// slices, both keyed by "/" -joined module path (e.g. "greeter",
// "config/prod").
//
// The cache is used by the LSP so that when the open document isn't the
// project entry — main.nomi imports greeter.nomi but greeter.nomi's
// imports never reach main.nomi — we can build the project from the
// actual entry (so the import graph walk reaches every sibling,
// including the open doc) and still hand the open doc's own
// FileAnalysis back to the editor.
//
// The sibling-nodes map exists so callers that layer CheckTypes on top
// (internal/frontend's Checker.Analyze, stdcompiler) can run it
// over every sibling FA + nodes pair, not just the entry. CheckTypes
// records conformance facts (StringInterp, generic-bound, impl, …)
// onto its FA's ImplManifest as a side effect; without per-sibling
// runs, recordings inside sibling function bodies (e.g. `${name}` in
// `pub fn greet(name) { "hi, ${name}" }`) never fire and the entry's
// ImplManifest stays incomplete. Callers that don't need the per-
// sibling recordings (the LSP's per-document path, test helpers that
// only inspect the entry) can ignore this map.
//
// The entry file's FA is NOT placed in the returned cache, and the
// entry's nodes are NOT placed in the returned nodes map; callers that
// want them use the first return value (entry FA) and the nodes they
// passed in.
func BuildProjectWithCache(entryNodes []ast.Node, primitives *Scope, modules map[string]*Scope, stdlibFAs map[string]*FileAnalysis, projectRoot string, loader FileLoader) (*FileAnalysis, map[string]*FileAnalysis, map[string][]ast.Node) {
	return buildProjectWithCache(entryNodes, primitives, modules, stdlibFAs, projectRoot, "", "", false, loader, nil, nil)
}

// BuildStdDeclarations builds the stdlib from its files' interfaces, which
// loader answers (std.Shared): entryNodes import every module, and the
// answer is each module's analysis and nodes by key, as BuildProjectWithCache
// answers them. Each module's bodies are stubs until CheckDeferredBodies
// walks and checks the bodies grafted into them.
func BuildStdDeclarations(entryNodes []ast.Node, loader FileLoader) (map[string]*FileAnalysis, map[string][]ast.Node) {
	_, cache, nodes := buildProjectWithCache(entryNodes, nil, nil, nil, "", "", "", false, loader, nil, &buildInputs{deferStdBodies: true})
	// An unannotated `once` takes its type from its value, which the
	// interface holds; a build from source infers it before its first
	// CheckTypes, which no stdlib body has run here.
	for _, fa := range cache {
		fa.Program().Onces.infer()
	}
	return cache, nodes
}

// BuildProjectFromEntry is BuildProjectWithCache plus the entry
// file's absolute path. The entry's path lets the analyzer set
// FileAnalysis.FilePath for the entry, which downstream checks
// (entry-file enforcement) consume to derive the
// entry's package-relative path. Callers that don't know the entry
// path (LSP per-document analysis, tests) keep using
// BuildProjectWithCache and accept the empty FilePath for the entry.
func BuildProjectFromEntry(entryAbsPath string, entryNodes []ast.Node, primitives *Scope, modules map[string]*Scope, stdlibFAs map[string]*FileAnalysis, projectRoot string, loader FileLoader) (*FileAnalysis, map[string]*FileAnalysis, map[string][]ast.Node) {
	return buildProjectWithCache(entryNodes, primitives, modules, stdlibFAs, projectRoot, entryAbsPath, "", false, loader, nil, nil)
}

// BuildProjectFromEntryWithManifest is BuildProjectFromEntry plus a
// pre-parsed Manifest and the entry's package-relative path. Used by
// callers staging a project in memory (tour playground, doctest
// harness, embedders) so the manifest-driven checks — entry_points
// placement, orphan-rule package identity — fire
// even when there's no nomi.toml on disk. `entryModRel` is the entry
// file's path *under the package root* without the `.nomi` extension
// (e.g. "main", "tools/seed"); pass "" when the caller doesn't know
// it. The key is the entry's identity in the import graph: a file
// that imports the entry back reaches the entry's own analysis, not
// a second copy of the file. placeEntry runs the entry-side
// CheckEntryPlacement under that key; a test file passes false,
// since it is not an entry point. When mfst is nil this behaves
// identically to BuildProjectFromEntry.
func BuildProjectFromEntryWithManifest(entryAbsPath string, entryNodes []ast.Node, primitives *Scope, modules map[string]*Scope, stdlibFAs map[string]*FileAnalysis, projectRoot string, loader FileLoader, mfst *Manifest, entryModRel string, placeEntry bool) (*FileAnalysis, map[string]*FileAnalysis, map[string][]ast.Node) {
	return buildProjectWithCache(entryNodes, primitives, modules, stdlibFAs, projectRoot, entryAbsPath, entryModRel, placeEntry, loader, mfst, nil)
}

// reusedFile is a project file whose analysis an earlier build of the
// program made and a new build takes as it is, with the nodes it was built
// from: the file and every file it imports are unchanged, so its
// declarations and its checked bodies hold. A build handed reused files
// (buildProjectWithCache) neither parses, declares, walks nor types them;
// it folds their declarations into the new program like any of its files'
// and hands them the new Program. The caller checks the other files and
// runs the program's reductions.
type reusedFile struct {
	fa    *FileAnalysis
	nodes []ast.Node
	// funcs are the functions nodes declare, nested ones included, as the
	// earlier build's Program.ScopedFunctionFiles has them.
	funcs []*ast.FuncDef
}

// buildInputs is what a build is handed beyond its entry and loader: the
// files it takes as they are (reusedFile), the files it reaches besides
// what the entry imports, and the program facts it is given rather than
// working out (a check of one file against interfaces, interface.go).
type buildInputs struct {
	reused map[string]reusedFile
	// roots are module keys of the project the build reaches as if the
	// entry imported each: a file checked against interfaces that the
	// entry of its build does not import, and the files declaring impls
	// it may see.
	roots []string
	// appTypes, when set, answers the program's application types from
	// the build's files by key, in place of the entry's boot: the program
	// fact a file checked against interfaces is given.
	appTypes func(files map[string]*FileAnalysis) []*StructType
	// programDiags, when set, answers the diagnostics the checks that read
	// every file's declarations (CheckEntryPlacement, CheckExportNames)
	// give the file with module key, which the build reports in place of
	// running those checks over its own files, not all the program's.
	programDiags func(key string) []TypeError
	// deferStdBodies builds the stdlib's files from their interfaces,
	// whose bodies are stubs (BuildStdDeclarations): each keeps its
	// declarations, as a project file does, so its bodies can be walked
	// and checked later (CheckDeferredBodies), and the unused checks,
	// which read bodies, wait for that walk.
	deferStdBodies bool
	// session builds a REPL session's file (SourceProgram.Session): an
	// inherent impl may extend a type another file declares, the entry's
	// own boot adds to appTypes' application types, and each of the
	// session's files is inside every other (FileDecls.Session).
	session bool
	// scopeNames are the entry's FileDecls.ScopeNames.
	scopeNames []string
}

// NomiVersionCode is the error of a build that reaches a package whose
// nomi.toml's [package].nomi names a later release than the running nomi
// (pkgcache.NomiVersionError). Its Args are the package as the message
// names it, the release it needs and the running release.
const NomiVersionCode = "nomi-version"

// ManifestCode is the error of a build whose packages cannot be read: the
// project's nomi.toml, the nomi.toml of a package it reaches
// (pkgcache.PackageManifestError), or the package graph they make, has a
// problem (discoverProjectStd). The message names the file, and its line
// when one writes the problem.
const ManifestCode = "manifest"

// manifestTypeError is the one error a build stopped by err, the problem
// discoverProjectStd found in the program's packages, answers on its entry.
// An error in a file (manifestErrorPlace), the project's nomi.toml, a
// package's or the workspace's, is at its line in that file
// (TypeError.File), over the line's text: a package that needs a later
// nomi at its [package] nomi line, and a problem in a reached package's
// nomi.toml with the entry that names the package as a related
// location. One no file places, a problem in the
// package graph, is at line and column 1 of the entry, which stand for no
// place in it. Every file the build stops shows the error
// (ErrorsInFile). A package its workspace does not list gets the fix that
// adds it to the workspace's members. A problem in a fetched package's
// nomi.toml gets no fix, since that file is not the reader's to edit.
func manifestTypeError(err error) TypeError {
	te := TypeError{Line: 1, Col: 1, Message: err.Error(), Code: ManifestCode}
	if path, line, message, related, ok := manifestErrorPlace(err); ok {
		te.File, te.Message, te.Related = path, message, related
		te.Line, te.Col, te.EndLine, te.EndCol = manifestLineSpan(path, line)
	}
	if tooOld := (*pkgcache.NomiVersionError)(nil); errors.As(err, &tooOld) {
		te.Code, te.Args = NomiVersionCode, []string{tooOld.Package, tooOld.Needs, tooOld.Running}
		return te
	}
	if reached := (*pkgcache.PackageManifestError)(nil); errors.As(err, &reached) && !reached.Fetched.ID.IsZero() {
		return te
	}
	if unlisted := (*pkgcache.UnlistedError)(nil); errors.As(err, &unlisted) {
		if data, rerr := os.ReadFile(unlisted.Decl); rerr == nil {
			te.Fix, _ = AddWorkspaceMember(unlisted.Decl, data, unlisted.Entry)
		}
	}
	return te
}

// buildStopped reports whether fa is the entry of a build its packages
// stopped (manifestTypeError): the build declared nothing of the file, so
// nothing in it is checked, since every error there would follow from
// that one.
func buildStopped(fa *FileAnalysis) bool { return stopsBuild(fa.TypeErrors) }

// stopsBuild reports whether errs, a file's errors, are the one error of a
// build its packages stopped (manifestTypeError).
func stopsBuild(errs []TypeError) bool {
	return len(errs) == 1 && (errs[0].Code == ManifestCode || errs[0].Code == NomiVersionCode)
}

func buildProjectWithCache(entryNodes []ast.Node, primitives *Scope, modules map[string]*Scope, stdlibFAs map[string]*FileAnalysis, projectRoot string, entryAbsPath string, entryModRel string, placeEntry bool, loader FileLoader, mfst *Manifest, in *buildInputs) (*FileAnalysis, map[string]*FileAnalysis, map[string][]ast.Node) {
	var analyzed func(key string) bool
	if len(stdlibFAs) > 0 {
		analyzed = func(key string) bool {
			return IsStdlibKey(key) && stdlibFAs[strings.TrimPrefix(key, "std/")] != nil
		}
	}
	var reused map[string]reusedFile
	var roots []string
	if in != nil {
		reused, roots = in.reused, in.roots
	}
	// A build against a stdlib built a module at a time has the modules it
	// reaches built before it builds anything (StdSource): each stdlib
	// module the walk reaches that stdlibFAs lacks, and each one a file
	// imports in a block, which the walk leaves to the stdlib's analysis.
	var stdBlock func(key string)
	if src := currentStdSource(); src != nil && len(stdlibFAs) > 0 && (in == nil || !in.deferStdBodies) {
		// The largest stdlib built so far, which holds the one the caller
		// was handed, so that the build's stdlib is the one whose base a
		// later build forms (StdSource.Base).
		grow := func(next map[string]*FileAnalysis) {
			if len(next) == len(stdlibFAs) {
				return
			}
			stdlibFAs = next
			if len(modules) > 0 {
				// The caller's module scopes are the stdlib's (lib.Modules),
				// which the Program names its stdlib by
				// (StdlibModuleScopes): the new modules' join them.
				grown := make(map[string]*Scope, len(stdlibFAs))
				for n, scope := range modules {
					grown[n] = scope
				}
				for n, fa := range stdlibFAs {
					if _, ok := grown[n]; !ok {
						grown[n] = fa.ModuleScope
					}
				}
				modules = grown
			}
		}
		grow(src.Extend(stdlibFAs, nil))
		extend := func(key string) bool {
			name, ok := strings.CutPrefix(key, "std/")
			if !ok {
				return false
			}
			if stdlibFAs[name] == nil {
				grow(src.Extend(stdlibFAs, []string{name}))
			}
			return stdlibFAs[name] != nil
		}
		analyzed = func(key string) bool {
			return IsStdlibKey(key) && extend(key)
		}
		stdBlock = func(key string) { extend(key) }
	}
	proj, discoverErr := discoverProjectStd(entryNodes, projectRoot, loader, mfst, analyzed, reused, roots, stdBlock)
	if entryAbsPath != "" {
		proj.EntryPath = entryAbsPath
		if proj.FilePaths == nil {
			proj.FilePaths = make(map[string]string)
		}
		proj.FilePaths[""] = entryAbsPath
	}
	if entryModRel != "" {
		delete(proj.Files, entryModRel)
		delete(proj.FilePaths, entryModRel)
	}

	cache := make(map[string]*FileAnalysis)
	loading := make(map[string]bool)

	type fileBuilder struct {
		key     string // module-path key (empty for entry file)
		nodes   []ast.Node
		fa      *FileAnalysis
		builder *builder
		// reused is set for a file the build was handed (reusedFile),
		// which has no builder: the sweeps that declare, walk and type a
		// file skip it.
		reused bool
	}
	all := make([]*fileBuilder, 0, len(proj.Files)+1)

	makeBuilder := func(nodes []ast.Node, key string) *fileBuilder {
		// Stdlib files don't get the prelude as a parent scope: they
		// import what they need explicitly, and a prelude-as-parent
		// would trip checkReservedTypeName when `enum Result {...}`
		// in std/results.nomi sees `Result` already-defined in prelude
		// (which re-exported it from this very file in a prior load).
		// Equivalent to what std.Load()'s loadModule() did pre-cutover
		// — it passed a bare bootstrap scope as the parent, not the
		// prelude scope.
		fileParent := primitives
		if IsStdlibKey(key) {
			fileParent = nil
		}
		moduleScope := NewScope(fileParent)
		moduleScope.ModuleDoc = moduleComment(nodes)
		// FilePath uses the same ResolveModulePath an import resolves the
		// file by. The file's symbols carry it as their SourceFile
		// (builder.define), so an opaque type's OwningSourceFile (copied
		// from sym.SourceFile during type build) compares cleanly against
		// c.fa.FilePath inside the type's owning module. Empty for an entry
		// whose caller gave no path, whose symbols then carry none either.
		filePath := proj.FilePaths[key]
		fa := &FileAnalysis{
			ModuleScope: moduleScope,
			FilePath:    filePath,
			Session:     in != nil && in.session && !IsStdlibKey(key),
			Origin:      originForKey(key),
			References:  make(map[Pos]*Symbol),
			Definitions: make(map[Pos]*Symbol),
		}
		if key == "" && in != nil {
			fa.ScopeNames = in.scopeNames
		}
		// Per-file modules map: every discovered project + stdlib file
		// goes in first (so its ModuleScope wins for cross-file
		// qualified-type lookups like `iter.Iter`), then any extra
		// scopes the caller passed in via `modules` fill remaining
		// slots. The `modules` arg from std.Load()
		// is redundant (stdlib lives in cache), but it's still accepted
		// for the legacy `BuildFileWithStdlib` single-file path —
		// preferring cache over `modules` makes the redundant arg
		// harmless rather than divergent.
		//
		// SNAPSHOT-AT-CONSTRUCTION TIMING: `localModules` reads `cache`
		// once at makeBuilder construction time. `cache` is mutated by
		// subsequent makeBuilder calls (each fileBuilder writes its own
		// fa into cache[key] at line 182 below, and each buildModule
		// pass writes the fully-built FA back), so:
		//   - A file built LATER that depends on a file built EARLIER
		//     in this same makeBuilder pass DOES see the earlier file
		//     in its localModules (the earlier file's makeBuilder call
		//     already wrote into cache before this call ran).
		//   - Two files built in the SAME makeBuilder pass DON'T see
		//     each other in localModules unless the build order places
		//     dependencies first.
		// The buildOrder loops in buildProjectWithCache (the stdlib-
		// first stdlibBuildOrder loop + the user-file loop that follows)
		// preserve this invariant: stdlib is processed first so cross-
		// file qualified-type lookups inside stdlib resolve, then user
		// files build in `proj.Files` map iteration order — which is
		// fine for the orphan rule / impl coherence (those run later
		// over filesByKey, post-sweep) but means a user-file
		// `alpha.nomi` doing `import beta.{X}` only sees `X` if beta
		// was already built. A future refactor reordering these loops
		// must preserve the dependency-first invariant or this snapshot
		// behavior silently breaks cross-user-file qualified lookups.
		localModules := make(map[string]*Scope, len(modules)+len(cache))
		moduleSyms := make(map[string]*Symbol, len(modules)+len(cache))
		for k, otherFA := range cache {
			seg := lastSegment(k)
			if seg == "" {
				continue
			}
			localModules[seg] = otherFA.ModuleScope
			moduleSyms[seg] = &Symbol{Name: seg, Kind: SymbolModule, Pos: Pos{Line: 1, Col: 1}}
		}
		for name, scope := range modules {
			if _, exists := localModules[name]; exists {
				continue
			}
			moduleSyms[name] = &Symbol{Name: name, Kind: SymbolModule, Pos: Pos{Line: 1, Col: 1}}
			localModules[name] = scope
		}
		currentPackageName := ""
		if proj != nil && proj.Manifest != nil {
			currentPackageName = proj.Manifest.Name
		}
		var packageIndex PackageIndex
		if proj != nil {
			packageIndex = proj.PackageIndex
		}
		// A dependency's file is built in its own package: at its root,
		// resolving its imports through its package's names.
		in, root := packageIndex.packageOfKey(key), projectRoot
		fa.Package = filePackage(fa.Origin, in)
		if in != "" && in != "std" {
			root = packageIndex.Roots[in]
		}
		b := &builder{
			file:               fa,
			modules:            localModules,
			moduleSyms:         moduleSyms,
			loader:             loader,
			projectRoot:        root,
			moduleAlias:        moduleAliasForFile(key, filePath),
			currentPackageName: currentPackageName,
			packageIndex:       packageIndex,
			inPackage:          in,
			cache:              cache,
			loading:            loading,
			stdlibFAs:          stdlibFAs,
		}
		if key != "" {
			cache[key] = fa
		}
		return &fileBuilder{key: key, nodes: nodes, fa: fa, builder: b}
	}

	// A program whose packages cannot be read stops the build before any
	// file is checked: an import by a package's name and every dependency
	// resolve through them, so each error a check gave past it would follow
	// from it. The entry answers that one error.
	if discoverErr != nil {
		fa := makeBuilder(nil, "").fa
		fa.TypeErrors = []TypeError{manifestTypeError(discoverErr)}
		return fa, map[string]*FileAnalysis{}, map[string][]ast.Node{}
	}

	// Auto-prepend the prelude import chain to every non-stdlib file.
	// The legacy std.Load()-driven path made prelude's ModuleScope the
	// parent scope of every user file, so bare lookups for Some/None/Equal/...
	// walked through prelude's Option/Ordering enums and found them as
	// Members. Stdlib flows through the regular
	// discovery pipeline so prelude is just another module, and the
	// right way to surface its re-exported names is the same `import`
	// statement a user would write by hand. Stdlib files opt out —
	// they import what they need explicitly (a prelude inject inside
	// std/strings.nomi would re-import String, which is declared there).
	//
	// preludeImports() parses prelude.nomi once and returns its
	// `pub import` chain as plain imports — mirroring
	// prelude.nomi's drill-through structure (e.g. `std/option.Option.{self,
	// None, Some}`) is what lets the variant names land in user scope
	// without tripping the "cannot import variant 'X' directly" check.
	preludeStmts, preludeErr := preludeImports(proj.PackageIndex.Roots["std"], loader)
	var preludePaths [][]string
	for _, stmt := range preludeStmts {
		preludePaths = append(preludePaths, importStmtPath(stmt))
	}
	if len(preludeStmts) > 0 {
		for key, nodes := range proj.Files {
			if IsStdlibKey(key) {
				continue
			}
			proj.Files[key] = prependPreludeImports(nodes, preludeStmts)
		}
		// Entry file is always non-stdlib (an entry under std/ would be
		// reached via discovery as a sibling key, not as the entry).
		entryNodes = prependPreludeImports(entryNodes, preludeStmts)
	}

	// Lower every file's derives before any sweep sees them. The impl
	// blocks lowering writes flow through Sweep A's defineSymbolStub like
	// any hand-written impl block, so the analyzer's Impls / DispatchNames
	// tables capture them automatically. Errors surface on each file's
	// FileAnalysis.TypeErrors below.
	//
	// IMPORTANT: lowering also happens in the front end
	// (internal/frontend's Checker.Prepare lowers once before analysis). This block is the analysis-only entrypoint — when callers go
	// straight to BuildProject (e.g. the LSP) we still want the same
	// synthesis behavior.
	deriveErrsByKey := make(map[string][]TypeError, len(proj.Files)+1)
	// loweredLen is each file's node count once lowered, before synthesis
	// appends to it (FileAnalysis.ownNodes).
	loweredLen := make(map[string]int, len(proj.Files))
	for key, nodes := range proj.Files {
		// Derive lowering FIRST: derive declarations become top-level impl
		// blocks, which the derive + universal-Debug passes
		// below (and Sweep A's
		// defineSymbolStub) then see exactly like hand-written impls.
		// Errors are internal parser-regression guards; surface them
		// alongside the derive errors.
		var imported func(string) ast.Node
		if in != nil && in.session {
			// A session's file may derive for a type another declares.
			imported = ImportedTypeDecl(nodes, func(k string) ([]ast.Node, bool) {
				other, ok := proj.Files[k]
				return other, ok
			})
		}
		lowered, lowerErrs := LowerDerivesWith(nodes, imported)
		loweredLen[key] = len(lowered)
		extended, errs := lowered, lowerErrs
		// Universal default Debug: after derive lowering, eagerly synthesize
		// an `impl Debug` block for every declared type lacking ANY explicit Debug.
		// Per-file (so the orphan rule attributes each auto-impl to its
		// receiver type's home module) and after lowering (so a `derive
		// Debug` suppresses the auto one). The synthesized
		// `impl Debug` blocks flow through Sweep A's defineSymbolStub like
		// any other impl, landing in the Impls / dispatch tables.
		extended = SynthesizeUniversalDebug(extended)
		proj.Files[key] = extended
		if len(errs) > 0 {
			deriveErrsByKey[key] = errs
		}
	}
	loweredEntry, entryLowerErrs := LowerDerives(entryNodes)
	extendedEntry, entryDeriveErrs := loweredEntry, entryLowerErrs
	extendedEntry = SynthesizeUniversalDebug(extendedEntry)
	entryNodes = extendedEntry

	// Build discovered modules' file builders first so their ModuleScopes
	// land in the cache; then build the entry's so it sees every other
	// module by name.
	//
	// Order: stdlib files first (in the canonical StdlibLoadOrder, plus
	// prelude after — which discovery reaches via auto-prepended imports
	// on user files), then user files in map order, then the entry file
	// last. Pre-cutover, stdlib was fully built before BuildProject ran
	// so user files always saw populated stdlib scopes; post-cutover
	// stdlib goes through the same Sweep A/B/C path and a `Context`
	// symbol resolution in a user file's `import std::context.Context`
	// would observe an empty std/context FA if Sweep A hadn't reached
	// std/context yet. Ordering stdlib before user files restores the
	// invariant.
	stdlibBuildOrder := make([]string, 0, len(StdlibLoadOrder)+1)
	seenStdlib := make(map[string]bool, len(proj.Files))
	appendNested := func(root string) {
		prefix := root + "/"
		var nested []string
		for key := range proj.Files {
			if !IsStdlibKey(key) || !strings.HasPrefix(key, prefix) {
				continue
			}
			nested = append(nested, key)
		}
		sort.Slice(nested, func(i, j int) bool {
			depthI := strings.Count(nested[i], "/")
			depthJ := strings.Count(nested[j], "/")
			if depthI != depthJ {
				return depthI > depthJ
			}
			return nested[i] < nested[j]
		})
		for _, key := range nested {
			if !seenStdlib[key] {
				stdlibBuildOrder = append(stdlibBuildOrder, key)
				seenStdlib[key] = true
			}
		}
	}
	for _, name := range StdlibLoadOrder {
		root := "std/" + name
		appendNested(root)
		stdlibBuildOrder = append(stdlibBuildOrder, root)
		seenStdlib[root] = true
	}
	stdlibBuildOrder = append(stdlibBuildOrder, "std/prelude")
	seenStdlib["std/prelude"] = true
	// Stdlib files in canonical order.
	for _, key := range stdlibBuildOrder {
		if nodes, ok := proj.Files[key]; ok {
			all = append(all, makeBuilder(nodes, key))
		}
	}
	// User files (and any stdlib files not in the canonical order — none
	// expected today, but the fallback keeps the loop honest if someone
	// adds a stdlib module without updating stdlibBuildOrder above).
	// Sorted, so every build of a program builds its files in one order and
	// a defect that depends on that order shows on every run or none.
	userKeys := make([]string, 0, len(proj.Files)+len(proj.reused))
	for key := range proj.Files {
		if IsStdlibKey(key) && seenStdlib[key] {
			continue
		}
		userKeys = append(userKeys, key)
	}
	for key := range proj.reused {
		userKeys = append(userKeys, key)
	}
	sort.Strings(userKeys)
	for _, key := range userKeys {
		if proj.reused[key] {
			// In the cache where its builder would have put it, so that the
			// files after it see it as they would in a build of every file.
			r := reused[key]
			cache[key] = r.fa
			all = append(all, &fileBuilder{key: key, nodes: r.nodes, fa: r.fa, reused: true})
			continue
		}
		fb := makeBuilder(proj.Files[key], key)
		if paths, ok := proj.imports[key]; ok && !IsStdlibKey(key) {
			// What importsOf finds in the nodes the file is built from: the
			// prelude's imports put before the loaded ones, and none in
			// what derive lowering and synthesis make.
			fb.fa.keepImports(append(slices.Clip(preludePaths), paths...))
		}
		all = append(all, fb)
	}
	entryFB := makeBuilder(entryNodes, "")
	if entryModRel != "" {
		// The entry is a file of the package like any other: its key names
		// it in the import graph and is the Origin of what it declares, so
		// its analysis is the one it gets when another file is the entry.
		cache[entryModRel] = entryFB.fa
		entryFB.fa.Origin = originForKey(entryModRel)
	}
	all = append(all, entryFB)
	loweredLen[""] = len(loweredEntry)
	for _, fb := range all {
		if fb.reused {
			continue
		}
		fb.fa.ownNodes = loweredLen[fb.key]
		if !IsStdlibKey(fb.key) {
			fb.fa.ownNodes -= len(preludeStmts)
		}
	}
	if preludeErr != nil {
		// Surface a parse failure in std/prelude.nomi as a single
		// build-blocking diagnostic on the entry FA — without this, a
		// silent swallow would produce mass "undefined name" errors
		// across every user file (prelude provides their implicit
		// imports) with no pointer back to the cause. Line/Col 1,1 is
		// a placeholder; the error message itself carries the prelude-
		// internal line/col.
		entryFB.fa.TypeErrors = append(entryFB.fa.TypeErrors, TypeError{
			Line: 1, Col: 1,
			Message: preludeErr.Error(),
		})
	}
	// Enforce nomi.toml's entry_points contract: every declared entry
	// point must have fn main; non-entry files must not define fn main. The check
	// noops when proj.Manifest is nil (single-file mode, ad-hoc test
	// fixtures), so no behavior change for callers without a manifest.
	// entryModRel comes from the caller (BuildProjectFromEntryWithManifest):
	// virtual-mode runs supply it from the FILE marker's base name, and
	// disk-based callers may still pass "" to skip the entry-side check, as
	// a test file's caller does with placeEntry false.
	placedEntry := ""
	if placeEntry {
		placedEntry = entryModRel
	}
	placementFiles := proj.Files
	if len(proj.reused) > 0 {
		placementFiles = maps.Clone(proj.Files)
		for key := range proj.reused {
			placementFiles[key] = reused[key].nodes
		}
	}
	if in != nil && in.programDiags != nil {
		for _, fb := range all {
			switch {
			case fb == entryFB && entryModRel != "":
				fb.fa.TypeErrors = append(fb.fa.TypeErrors, in.programDiags(entryModRel)...)
			case fb != entryFB && !fb.reused && !IsStdlibKey(fb.key):
				fb.fa.TypeErrors = append(fb.fa.TypeErrors, in.programDiags(fb.key)...)
			}
		}
	} else {
		entryFB.fa.TypeErrors = append(
			entryFB.fa.TypeErrors,
			CheckEntryPlacement(proj.Manifest, entryNodes, placedEntry, placementFiles)...,
		)
		exportFiles := make([]ExportFile, 0, len(all))
		for _, fb := range all {
			if !IsStdlibKey(fb.key) {
				exportFiles = append(exportFiles, ExportFile{Path: fb.fa.FilePath, Nodes: fb.nodes, FA: fb.fa})
			}
		}
		CheckExportNames(exportFiles)
	}
	// derive Attach validation errors to each file's FileAnalysis now
	// that the per-file FA exists.
	entryFB.fa.TypeErrors = append(entryFB.fa.TypeErrors, entryDeriveErrs...)
	for _, fb := range all {
		if fb.key == "" {
			continue
		}
		if errs, ok := deriveErrsByKey[fb.key]; ok {
			fb.fa.TypeErrors = append(fb.fa.TypeErrors, errs...)
		}
	}

	// The Context type the passed-in `modules` arg offers, which the
	// Program keeps only when the cache has no std/context (see the
	// ContextType comment after Sweep C-types).
	earlyContextType := findContextType(modules)
	// StdlibModuleScopes: stdlib module name (`io`, `fs/testing`) → defining module Scope, the
	// Program's StdlibModuleScopes, and given to every builder now since
	// the sweeps read it before the Program exists. Stdlib symbols carry
	// no SourceFile, so this is how a pass finds a stdlib module scope.
	// Prefer the cache's freshly-built "std/<name>" FAs (their scopes are
	// what import resolution hands user files post-cutover — the Scope
	// pointers are stable even though Sweep A hasn't filled them yet); the
	// legacy `modules` arg fills any gaps.
	stdlibScopes := make(map[string]*Scope)
	for key, cfa := range cache {
		if !IsStdlibKey(key) || cfa == nil || cfa.ModuleScope == nil {
			continue
		}
		if name := strings.TrimPrefix(key, "std/"); name != "" {
			stdlibScopes[name] = cfa.ModuleScope
		}
	}
	for name, scope := range modules {
		if _, ok := stdlibScopes[name]; !ok {
			stdlibScopes[name] = scope
		}
	}
	// built are the files the build declares, walks and types: every file
	// but those it was handed (reusedFile).
	built := all
	if len(proj.reused) > 0 {
		built = make([]*fileBuilder, 0, len(all))
		for _, fb := range all {
			if !fb.reused {
				built = append(built, fb)
			}
		}
	}
	for _, fb := range built {
		fb.builder.stdlibScopes = stdlibScopes
	}

	// Sweep A: register top-level symbols.
	for _, fb := range built {
		fb.builder.fileScope = fb.fa.ModuleScope
		for _, node := range fb.nodes {
			fb.builder.defineSymbolStub(node, fb.fa.ModuleScope)
		}
		fb.builder.defineImplicitSelfModule(fb.fa.ModuleScope)
		fb.builder.validateInlineOpaqueDecls(fb.nodes)
		fb.builder.validateSubtypeDecls(fb.nodes)
	}

	// Every file's re-exports, before any file's annotations read them.
	reexporters := make([]reexportFile, 0, len(built))
	for _, fb := range built {
		reexporters = append(reexporters, reexportFile{b: fb.builder, scope: fb.fa.ModuleScope, nodes: fb.nodes})
	}
	defineReexports(reexporters)

	// Sweep B-ann: walk type annotations across every file. This
	// populates each file's own Impls table via
	// defineImplBlockAnnotations. A file holds only its own impls; the
	// program's impl index (below) is where every file's are looked up.
	for _, fb := range built {
		for _, node := range fb.nodes {
			fb.builder.defineSymbolAnnotations(node, fb.fa.ModuleScope)
		}
		// Interface default-method registration: now that every impl block in
		// this file has been defined, register any interface defaults that no
		// user method overrides. Per-file: the
		// override set is local to each file's builder.
		fb.builder.registerImplDefaults(fb.fa.ModuleScope)
	}

	currentPackageName := ""
	if proj != nil && proj.Manifest != nil {
		currentPackageName = proj.Manifest.Name
	}

	// Project-wide IfaceMethodImpls index. Walks every file's `impl Iface for
	// T { ... }` blocks (IndexImplBlockFuncDefs) and records each method
	// FuncDef under (ifaceName → methodName → []FuncDef). Broadcast to every
	// file's FA so a checker running in any file sees the same project-wide
	// view — same broadcast pattern as AppType / ContextType. fb.key is
	// the import-form module key ("foo" or "sub/log"; "" for the project
	// entry file).
	ifaceImpls := make(map[string]map[string][]*ast.FuncDef)
	ifaceImplFiles := make(map[*ast.FuncDef]string)
	// implBlockReceivers maps each block-form impl method FuncDef to its
	// header receiver base name — coherence keys on this because a block
	// item's first parameter is `self` (unresolvable by the first-param
	// heuristic). inherentImpls collects inherent-block methods for the
	// inherent method index and duplicate function checks; inherentBlocks
	// collects source blocks for duplicate-block + same-file receiver checks.
	implBlockReceivers := make(map[*ast.FuncDef]string)
	implBlockInterfaceKeys := make(map[*ast.FuncDef]string)
	// Parallel extern index for block-form `host fn` interface impls — the
	// items the FuncDef maps above exclude. Carries them so go-to-def / hover
	// resolve an extern impl to its concrete source (see FileAnalysis docs).
	ifaceImplExterns := make(map[string]map[string][]*ast.ExternFunc)
	ifaceImplExternFiles := make(map[*ast.ExternFunc]string)
	implBlockInterfaceKeysExtern := make(map[*ast.ExternFunc]string)
	var inherentImpls []InherentMethodRecord
	var inherentBlocks []InherentImplBlockRecord
	declaredTypesByFile := make(map[string]map[string]bool)
	for _, fb := range all {
		implNodes := withoutRefusedSynthImpls(fb.fa, fb.nodes)
		IndexImplBlockFuncDefs(implNodes, fb.key, fb.fa.Definitions, fb.fa.ModuleScope, ifaceImpls, ifaceImplFiles, implBlockReceivers, implBlockInterfaceKeys, ifaceImplExterns, ifaceImplExternFiles, implBlockInterfaceKeysExtern, &inherentImpls)
		collectInherentImplBlocks(implNodes, fb.key, &inherentBlocks)
		names := make(map[string]bool)
		collectDeclaredTypeNames(fb.nodes, names)
		declaredTypesByFile[fb.key] = names
	}
	if in != nil && in.session {
		// A session's inputs are one file: a type an earlier input declared
		// is this input's too, so `impl Name` of it is an impl of a type.
		sessionTypes := make(map[string]bool)
		for _, fb := range all {
			if IsStdlibKey(fb.key) {
				continue
			}
			collectDeclaredTypeNames(fb.nodes, sessionTypes)
		}
		for _, fb := range all {
			for _, n := range fb.nodes {
				if iface, ok := n.(*ast.InterfaceDef); ok && !IsStdlibKey(fb.key) {
					delete(sessionTypes, iface.Name)
				}
			}
		}
		for i := range inherentBlocks {
			if sessionTypes[inherentBlocks[i].Receiver] {
				inherentBlocks[i].TypeReceiver = true
			}
		}
	}
	// Stdlib files first, then this build's own files (which win on any
	// key overlap). An impl whose home is stdlib must still find its
	// FileAnalysis here, or its receiver loses the module qualifier and
	// a project type of the same name looks like a duplicate impl.
	faByKey := make(map[string]*FileAnalysis, len(all)+len(cache))
	for key, fa := range cache {
		faByKey[key] = fa
	}
	for _, fb := range all {
		faByKey[fb.key] = fb.fa
	}
	qualifiedImplBlockReceivers := make(map[*ast.FuncDef]string, len(implBlockReceivers))
	for fn, recv := range implBlockReceivers {
		// nil primitives: this pass runs before BuildTypes, so it yields bare
		// names for everything regardless, and PopulateQualifiedReceivers
		// overwrites every entry below once types exist.
		qualifiedImplBlockReceivers[fn] = qualifyReceiver(faByKey[ifaceImplFiles[fn]], recv, nil, entryOriginOf(faByKey))
	}
	// The build's own impl-method tables, which its Program holds. A
	// file's own maps (fa.ImplBlockReceiver) are not guaranteed to contain
	// the FuncDefs from this index (stdlib FAs can be reached through both
	// the build and cache paths), so identity population reads these.
	own := &implTables{
		IfaceMethodImpls:            ifaceImpls,
		IfaceMethodImplFiles:        ifaceImplFiles,
		ImplBlockReceiver:           implBlockReceivers,
		ImplBlockInterfaceKey:       implBlockInterfaceKeys,
		IfaceMethodImplExterns:      ifaceImplExterns,
		IfaceMethodImplExternFiles:  ifaceImplExternFiles,
		ImplBlockInterfaceKeyExtern: implBlockInterfaceKeysExtern,
	}
	owned := make(map[*FileAnalysis]bool, len(all))
	for _, fb := range all {
		owned[fb.fa] = true
	}

	// filesByKey folds two sources together: `all` (every file in
	// `proj.Files` + the entry) and `cache` (files loaded on-demand
	// during the sweeps via resolveImport — notably stdlib files reached
	// through the auto-prepended `import std::prelude` chain, which
	// discovery walked PAST because the auto-prepend happens AFTER
	// DiscoverProject returns). Built here so the project impl index
	// (below) and downstream consumers (orphan check, etc.) share one
	// view of every reachable FA.
	filesByKey := make(map[string]*FileAnalysis, len(all)+len(cache)+len(stdlibFAs))
	for _, fb := range all {
		filesByKey[fb.key] = fb.fa
	}
	for key, fa := range cache {
		if _, present := filesByKey[key]; present {
			continue
		}
		filesByKey[key] = fa
	}
	// Eagerly fold every pre-analyzed stdlib FA into filesByKey so the
	// project impl index covers stdlib uniformly regardless of which
	// modules the entry program transitively imported. The prelude's
	// re-export chain pulls a handful of stdlib modules into discovery /
	// cache via the auto-prepend, but the rest don't appear in cache —
	// their `impl` blocks live in the module file itself and nothing in
	// prelude imports them. Without this fold, a program that only ever
	// mentions a prelude-promoted name would find no project-index entry
	// for that name's stdlib impls because the home module never reached
	// cache. stdlibFAs (lib.Files) already carries every analyzed stdlib
	// FA, so this fold is effectively free — just an extra "stdlib home"
	// union before the index walk.
	for name, fa := range stdlibFAs {
		key := "std/" + name
		if _, present := filesByKey[key]; present {
			continue
		}
		filesByKey[key] = fa
	}
	nodesByKey := make(map[string][]ast.Node, len(all))
	for _, fb := range all {
		nodesByKey[fb.key] = fb.nodes
	}
	// Project-level impl index: single source of truth for "which Ts
	// implement which Ifaces" across the whole reachable program.
	// The Program's ImplIndex. It folds every FA in filesByKey: `all`
	// (entry + discovery-walked siblings), `cache` (on-demand-resolved
	// siblings, plus every stdlib FA reached via resolveStdlibImport's
	// write-through), and the stdlibFAs eager fold above (every other
	// stdlib FA the prelude chain didn't touch).
	//
	// Order matters: this runs BEFORE Sweep B-bounds below, which is
	// given it. Inputs (each file's own fa.Impls and fa.ImplManifest, the
	// impl tables) are all populated by Sweep B-ann (above) plus std.Load()
	// for stdlib FAs.
	//
	// Over the stdlib's base the build folds only its own files and lays them
	// over the base's index (StdBase); share is that build's own part, and
	// nil when the build folds every file itself.
	share := newProgramShare(stdlibFAs, filesByKey, entryOriginOf(filesByKey))
	var implIndex *ProjectImplIndex
	if share != nil {
		implIndex = share.fold(own, owned)
	} else {
		implIndex = buildProjectImplIndex(filesByKey, own, owned)
	}
	// A module this build loaded on demand (resolveImport) has a Program of
	// its own with no index; it gets one holding this index when the build
	// is complete. A stdlib analysis this build was handed is shared by
	// every build in the process, so it is never given this build's index:
	// that once handed a later, unrelated build an index assembled for a
	// different project, which showed up as an intermittent
	// dispatch-collision panic where a stdlib impl lost its module
	// qualifier.
	shared := make(map[*FileAnalysis]bool, len(stdlibFAs))
	for _, fa := range stdlibFAs {
		shared[fa] = true
	}
	var loadedOnDemand []*FileAnalysis
	for _, fa := range filesByKey {
		if !owned[fa] && !shared[fa] && fa.Program().ImplIndex == nil {
			loadedOnDemand = append(loadedOnDemand, fa)
		}
	}

	// Sweep B-bounds: the JSON derive gates (CheckDeriveBounds), which read
	// a part's written type through the aliases of every file of the
	// build. That each part has the derived interface is the checker's
	// demand (checkDerivedParts).
	fileOf := buildDeclFiles(filesByKey)
	for _, fb := range built {
		fb.fa.TypeErrors = append(fb.fa.TypeErrors, CheckDeriveBounds(fb.fa, fb.nodes, fileOf)...)
		fb.fa.TypeErrors = append(fb.fa.TypeErrors, CheckForeignDeriveBounds(fb.fa, fb.nodes, fileOf)...)
	}

	// The declarations are done. Each of the build's own files keeps what
	// they left in the fields its bodies add to, so its bodies can be thrown
	// away and walked and checked again (rebuildBodies). The stdlib's files
	// are checked once and never rebuilt, and when they are built from their
	// interfaces they are kept the same way, for that one check.
	deferStd := in != nil && in.deferStdBodies
	for _, fb := range built {
		if !IsStdlibKey(fb.key) || deferStd {
			fb.fa.keepDecls(fb.builder)
		}
	}

	// Sweep B-bodies: walk function bodies. By now every file's
	// symbols and impls are visible, so cross-file references in
	// expressions resolve cleanly.
	for _, fb := range built {
		fb.builder.buildModuleBodies(fb.nodes, fb.fa.ModuleScope)
	}

	// Unused checks: run immediately after Sweep B-bodies because
	// that sweep completes fa.References (annotations + impl headers +
	// bounds + @derive args landed in Sweep A/B-ann; expression, pattern,
	// and typed-literal-tag references land here) and BEFORE CheckTypes,
	// which rewrites References entries with per-call-site proxy copies.
	// Single-file callers get the same checks at the tail of buildModule;
	// on-demand resolveImport loads go through buildModule too, so files
	// in `cache` but not `all` are already covered.
	for _, fb := range built {
		if deferStd && IsStdlibKey(fb.key) {
			continue
		}
		fb.fa.TypeErrors = append(fb.fa.TypeErrors, checkUnused(fb.fa, fb.nodes)...)
	}

	// Sweep C-shells: pre-populate every type symbol's `.Type` with a
	// shell pointer (empty struct/enum/distinct, final interface/extern).
	// BuildTypes for one file resolves another file's imported type via
	// `sym.Resolved.Type` — without this pre-pass, file order in
	// Sweep C-types determines whether that pointer is set, and a struct
	// field whose annotation is the un-yet-built imported type silently
	// drops out (e.g. `logger: Logger` in runtime.nomi when log.nomi's
	// Pass 1 hadn't run yet). The pre-pass eliminates that order
	// dependency: every file's shells are in place before any file's
	// Pass 2 (resolveTypeExpr) consults them.
	for _, fb := range built {
		BuildTypeShells(fb.fa, fb.nodes)
	}
	// Before BuildTypes, which reads TypeBool and TypeOrdering. See
	// installCanonicalStdTypes.
	installCanonicalStdTypes(cache)

	// Sweep C-types: BuildTypes. BuildTypes returns its diagnostics as a
	// slice (it does not append to fa.TypeErrors itself), so capture
	// them here. Callers that layer CheckTypes / AnalyzeIterSensitivity
	// on top should append to fa.TypeErrors rather than overwrite it.
	//
	// Every file takes each of BuildTypes' steps (fileTyping) before any
	// file takes the next, since a step reads what an earlier one built of
	// declarations in other files: an impl over a generic struct reads the
	// struct's type parameters, and the impl type-argument pass
	// (recordImplTypeArgs) the interface's. Typed a file at a time, `impl
	// Greets for Wrap<T>` and `impl Holds<Int> for Box` in a file built
	// before Wrap's or Holds's read a shell with no type parameters. Each
	// file's errors keep the order buildTypes gives them.
	type fileTyped struct {
		*fileTyping
		from               int
		declErrs, bodyErrs []TypeError
	}
	//
	// Every file takes pass 1 before any file builds its declarations, so
	// that a struct field, enum payload or alias typed with another file's
	// typealias builds that alias in its own file at the first lookup
	// (projectAliases), whichever file is typed first.
	typed := make([]fileTyped, len(built))
	aliases := newProjectAliases()
	for i, fb := range built {
		typed[i].from = len(fb.fa.TypeErrors)
		typed[i].fileTyping = startFileTyping(fb.fa, fb.nodes, aliases)
	}
	for i := range typed {
		typed[i].typeDeclarations()
	}
	for _, ft := range typed {
		ft.typeSignatures()
	}
	for i := range typed {
		typed[i].declErrs, typed[i].bodyErrs = typed[i].finish()
	}
	for i, fb := range built {
		ft := typed[i]
		recordImplTypeArgs(fb.fa, ft.reg, fb.nodes)
		if k := fb.fa.keptDecls(); k != nil {
			k.typeErrors = append(slices.Clone(fb.fa.TypeErrors[ft.from:]), ft.declErrs...)
		}
		fb.fa.TypeErrors = append(fb.fa.TypeErrors, ft.declErrs...)
		fb.fa.TypeErrors = append(fb.fa.TypeErrors, ft.bodyErrs...)
	}

	// The build's files now have their types, and with them the primitives
	// they declare. One declared under a name the stdlib's identity passes
	// resolve would change the stdlib's answers, so such a build folds every
	// file itself after all, into the index the fold answered.
	if share != nil && !share.identitiesFit() {
		*implIndex = *buildProjectImplIndex(filesByKey, own, owned)
		share = nil
	}
	// The interface type-argument templates, which BuildTypes (Sweep C-types,
	// just above) recorded, folded into the index in this order: the
	// precompiled stdlib FAs first, then cache, then `all`, so a
	// freshly-built template wins over a (possibly stale/empty) precompiled
	// one on a name collision. buildProjectImplIndex ran before BuildTypes,
	// so its fold of them saw none of the program's own. The checker's
	// CheckTypes uses ImplTypeArgs to bind a generic interface's type params
	// when unifying an interface-typed parameter against a concrete argument
	// (e.g. an `Iter<T>`-typed param against a custom `impl Iter` argument —
	// Set, the std/iter.nomi lazy wrappers). Without this, inline-lambda
	// inference through those HOFs fails ("`*` needs two values of one type, and these are T and
	// Int"). Over a base the stdlib's are in it already.
	var typeArgFiles []*FileAnalysis
	if share == nil {
		names := make([]string, 0, len(stdlibFAs))
		for name := range stdlibFAs {
			names = append(names, name)
		}
		sort.Strings(names)
		for _, name := range names {
			typeArgFiles = append(typeArgFiles, stdlibFAs[name])
		}
	}
	for _, key := range stdlibFirstKeys(cache) {
		if share == nil || !IsStdlibKey(key) {
			typeArgFiles = append(typeArgFiles, cache[key])
		}
	}
	for _, fb := range all {
		typeArgFiles = append(typeArgFiles, fb.fa)
	}
	if share != nil {
		populateInherentReceiverOrigins(inherentImpls, filesByKey, share.primitives)
		share.populate(implIndex, filesByKey, typeArgFiles)
		for fn, qualified := range share.index.QualifiedReceiver {
			qualifiedImplBlockReceivers[fn] = qualified
		}
	} else {
		populateProgramIndex(implIndex, filesByKey, inherentImpls, typeArgFiles)
		for fn, qualified := range implIndex.QualifiedReceiver {
			qualifiedImplBlockReceivers[fn] = qualified
		}
	}

	// ContextType comes from the cache now that std/context.nomi's
	// BuildTypes has populated its `Context` symbol's Type field.
	// Stdlib flows through discovery so std/context
	// lives in `cache`; lib.Modules from a parallel std.Load() carries
	// a DIFFERENT Context instance with no shared pointer identity.
	// User code's `context: Context` field is resolved via the cache
	// chain (auto-prepended `import std::context.Context` flows
	// through resolveImport→cache), so ContextType must match. Without
	// it the no-boot synthesized `App` and any cross-file
	// `expected Context, got Context` argument-type comparisons fire
	// pointer-inequality errors despite identical names.
	contextType := earlyContextType
	if fromCache := findContextTypeFromCache(cache); fromCache != nil {
		contextType = fromCache
	}

	// Every function of the project and every entry boot: a top-level
	// `fn boot` in a file that defines `fn main`. The application-field root
	// check (app_fields.go) follows calls across files, and a `group`
	// group's `boot` line names one of these boots.
	scopedFunctions := map[*ast.FuncDef]*FileAnalysis{}
	bootFunctions := map[*ast.FuncDef]bool{}
	type entryBoot struct {
		fn *ast.FuncDef
		fb *fileBuilder
	}
	var entryBoots []entryBoot
	for _, fb := range all {
		if fb.reused {
			// Worked out again below, from its declarations as they are.
			fb.fa.BootErrors = nil
		}
		if fn := findBootFunc(fb.nodes); fn != nil {
			if hasTopLevelMain(fb.nodes) {
				bootFunctions[fn] = true
				entryBoots = append(entryBoots, entryBoot{fn: fn, fb: fb})
			} else {
				fb.fa.BootErrors = append(fb.fa.BootErrors, TypeError{
					Line: fn.Line, Col: fn.Col,
					Message: "`boot` belongs in an entry file, one that defines `fn main`; a `group` names an entry's boot with `boot entry.boot(startup)`",
				})
			}
		}
		if fb.reused {
			for _, fn := range reused[fb.key].funcs {
				scopedFunctions[fn] = fb.fa
			}
			continue
		}
		for _, node := range fb.nodes {
			WalkNodes(node, func(n ast.Node) {
				if fn, ok := n.(*ast.FuncDef); ok {
					scopedFunctions[fn] = fb.fa
				}
			})
		}
	}
	var appTypes []*StructType
	for _, eb := range entryBoots {
		if st := validateScopedBootSignature(eb.fb.fa, eb.fn, contextType); st != nil {
			appTypes = append(appTypes, st)
		}
	}
	if in != nil && in.appTypes != nil {
		given := in.appTypes(filesByKey)
		if in.session {
			for _, st := range appTypes {
				if !slices.Contains(given, st) {
					given = append(given, st)
				}
			}
		}
		appTypes = given
	}
	onces := NewOnceTable()
	for _, fb := range all {
		onces.Index(fb.fa, fb.nodes)
		onces.IndexDefaults(fb.fa, fb.nodes)
	}

	// Coherence: reject duplicate (interface, type) impls. The dispatch
	// table is keyed (iface.method, typeName) and a second registration is
	// a silent last-wins overwrite, so two impls for one pair would produce
	// load-order-dependent behavior.
	//
	// The index is CollisionImplIndex, which unions the reachable set with
	// the project index and dedupes BY DECLARATION. Neither input alone is
	// right and both failure modes were measured — see that function's
	// header. `qualifiedImplBlockReceivers` already folds
	// implIndex.QualifiedReceiver (above), and the interface-key map is
	// merged the same way, so every member of the union groups on the same
	// key shape.
	//
	// These checks and the orphan rule below are about the program, not
	// about the file that happens to be its entry: their errors are the
	// Program's (Program.Errors), and a caller reports them where it likes.
	//
	// They read the declarations' nodes for the positions they report, so
	// a recheck that moves a file's declarations (rebuildEditedBodies) asks
	// for them again (Program.programErrors); the inherent blocks, which
	// hold positions of their own, are collected again then.
	recollect := false
	// The primitive receivers' declaring files, for the inherent-impl name
	// clash check's receiver identities.
	var clashPrimitives map[string]string
	if share != nil {
		clashPrimitives = share.primitives
	} else {
		clashPrimitives = primitiveOriginIndex(filesByKey)
	}
	programErrors := func() []TypeError {
		inherentBlocks := inherentBlocks
		if recollect {
			inherentBlocks = nil
			for _, fb := range all {
				collectInherentImplBlocks(withoutRefusedSynthImpls(fb.fa, fb.nodes), fb.key, &inherentBlocks)
			}
		}
		recollect = true
		// Each error names the file its position is in (TypeError.File),
		// which need not be the entry.
		pathOf := func(key string) string {
			if fa := filesByKey[key]; fa != nil {
				return fa.FilePath
			}
			return ""
		}
		var programErrs []TypeError
		if share != nil {
			programErrs = append(programErrs, share.implCollisions(pathOf)...)
		} else {
			programErrs = append(programErrs, detectImplCollisions(programImplBlocks(filesByKey), receiverNames{entry: entryOriginOf(filesByKey), primitives: clashPrimitives}, pathOf)...)
		}
		// Inherent type-function name collisions (two type-body `fn m` items
		// for one type after lowering).
		programErrs = append(
			programErrs, detectInherentImplCollisions(inherentImpls, pathOf)...,
		)
		// A type's own function named as one of its interface impls'
		// functions, which `Type.name(...)` would never reach.
		programErrs = append(
			programErrs, detectInherentImplNameClashes(inherentImpls, ifaceImpls, ifaceImplFiles, implBlockReceivers, implBlockInterfaceKeys, filesByKey, clashPrimitives, pathOf)...,
		)
		// A type's own function named as a default one of its interfaces
		// gives it and its impl leaves unwritten.
		implFiles := make([]implFileBlocks, 0, len(all))
		for _, fb := range all {
			var blocks []*ast.ImplBlock
			for _, n := range withoutRefusedSynthImpls(fb.fa, fb.nodes) {
				if blk, ok := n.(*ast.ImplBlock); ok && blk.Interface != nil {
					blocks = append(blocks, blk)
				}
			}
			if len(blocks) > 0 {
				implFiles = append(implFiles, implFileBlocks{key: fb.key, fa: fb.fa, blocks: blocks})
			}
		}
		programErrs = append(
			programErrs, detectInherentDefaultClashes(inherentImpls, implFiles, clashPrimitives, pathOf)...,
		)
		// Synthesized inherent-block collisions with the same receiver/signature
		// in one file.
		programErrs = append(
			programErrs, detectInherentImplBlockCollisions(inherentBlocks, pathOf)...,
		)

		// Orphan rule check fires later in this function (declaringPackageIndex
		// + detectOrphanImpls below) — see the cross-module-segments setup
		// and the detectOrphanImpls call site for the orphan-check body.
		//
		// Orphan rule: every impl must declare either its interface or its
		// receiver type in the implementing package. Without that anchor two
		// independent libraries could ship the same (Iface, Type) pair and
		// detectImplCollisions would have nothing to compare them against
		// at any single user's build. Post-stdlib-as-package cutover, stdlib
		// files are in `filesByKey` just like any other module, so
		// declaringPackageIndex picks up stdlib-declared names from the
		// regular files walk — the helper's stdlibInterfaces/stdlibTypes
		// parameters are passed nil (legacy signature, kept for
		// backward-compat with hand-rolled callers in tests).
		crossPackageSegments := map[string]bool{}
		if proj != nil {
			for name := range proj.PackageIndex.Roots {
				crossPackageSegments[name] = true
			}
		}
		ownPackage := orphanRulePackage(currentPackageName, proj)
		var declPackage map[string][]string
		if share != nil {
			declPackage = share.declaringPackages(orphanRuleNames(ifaceImpls, implBlockReceivers), ownPackage, crossPackageSegments)
		} else {
			declPackage = declaringPackageIndex(filesByKey, ownPackage, crossPackageSegments)
		}
		implPackageOf := func(fn *ast.FuncDef) string {
			return packageNameFromKey(ifaceImplFiles[fn], ownPackage, crossPackageSegments)
		}
		facts := &orphanFacts{
			typeArgs: func(fn *ast.FuncDef, iface, recv string) (*ImplTypeArgs, *InterfaceType) {
				return implTypeArgsIn(filesByKey[ifaceImplFiles[fn]], fn, iface, recv)
			},
			originPackage: func(origin string) string {
				key := origin
				if origin == OriginEntry {
					key = ""
				}
				return packageNameFromKey(key, ownPackage, crossPackageSegments)
			},
		}
		programErrs = append(
			programErrs,
			detectOrphanImpls(ifaceImpls, declPackage, implPackageOf, implBlockReceivers, facts, func(fn *ast.FuncDef) string {
				return pathOf(ifaceImplFiles[fn])
			})...,
		)
		// Inherent-block orphan rule: the receiver type must be declared in the
		// same file as the inherent impl. Type-qualified functions are the type's
		// own API, not extension methods.
		inherentDeclaredLocally := func(module, name string) bool {
			if in != nil && in.session {
				for _, types := range declaredTypesByFile {
					if types[name] {
						return true
					}
				}
			}
			return declaredTypesByFile[module][name]
		}
		programErrs = append(
			programErrs,
			detectInherentImplBlockOrphans(inherentBlocks, inherentDeclaredLocally, pathOf)...,
		)
		programErrs = append(programErrs, detectInherentImplsOfTypes(inherentBlocks, pathOf)...)
		return repointSynthBandErrors(programErrs, func(each func(path string, nodes []ast.Node)) {
			for _, fb := range all {
				each(pathOf(fb.key), fb.nodes)
			}
		})
	}
	programErrs := programErrors()

	// Missing-impl diagnostic does NOT run here — BuildProjectWithCache
	// finishes before CheckTypes, and the recording sites that matter
	// (CallSite, GenericBoundCheck, TypedLiteralSlot,
	// InterfaceTypedParam) only fire during CheckTypes. Running
	// DetectMissingImpls at this point would see only the derive-time
	// recordings (the four CheckTypes-driven kinds wouldn't be in the
	// manifest yet), so the diagnostic would silently not fire for the
	// common cases. The collision and orphan checks above are correctly
	// placed here because they only depend on impl declarations (Sweep
	// B output), not on CheckTypes recordings.
	//
	// Instead, callers that layer CheckTypes on top of BuildProjectWithCache
	// (internal/frontend's Checker.Analyze, stdcompiler, analysis/document.go's
	// LSP path) call analysis.FinalizeCoherence at the end of their pipeline,
	// once every file it reads has been checked. It folds each file's own
	// ImplManifest; nothing copies one file's demands into another's.

	// Build the per-sibling nodes map for callers that need to layer
	// CheckTypes onto each sibling. proj.Files is already keyed by the
	// same "/"-joined module path the cache uses, and the slices were
	// in-place updated by the @derive synthesis pass above so the nodes
	// returned here exactly match what's in each sibling FA's builder.
	siblingNodes := make(map[string][]ast.Node, len(proj.Files))
	for key, nodes := range proj.Files {
		siblingNodes[key] = nodes
	}
	for key := range proj.reused {
		siblingNodes[key] = reused[key].nodes
	}
	siblingFAs := cache
	if entryModRel != "" {
		siblingFAs = make(map[string]*FileAnalysis, len(cache))
		for key, fa := range cache {
			if key == entryModRel {
				continue
			}
			siblingFAs[key] = fa
		}
	}

	// The Program is complete: hand it to every file of the build. Nothing
	// writes it from here on. Its files are those the impl index folded and
	// any module a function body's import loaded since.
	var unindexed []*FileAnalysis
	for key, fa := range cache {
		if _, present := filesByKey[key]; !present {
			filesByKey[key] = fa
			unindexed = append(unindexed, fa)
		}
	}
	program := &Program{
		ImplIndex:           implIndex,
		implTables:          *own,
		Onces:               onces,
		ScopedFunctionFiles: scopedFunctions,
		BootFunctions:       bootFunctions,
		AppTypes:            appTypes,
		ContextType:         contextType,
		StdlibModuleScopes:  stdlibScopes,
		Packages:            proj.PackageIndex,
		unindexedImpls:      unionImpls(unindexed),
		unindexedOrigins:    originsOf(unindexed),
		Errors:              programErrs,
		programErrors:       programErrors,
		results:             newProgramResults(),
	}
	if share != nil {
		program.stdBase = share.base
	}
	program.setFiles(filesByKey)
	for _, fb := range all {
		fb.fa.program = program
	}
	for _, fa := range loadedOnDemand {
		indexed := *fa.Program()
		indexed.ImplIndex = implIndex
		fa.program = &indexed
	}

	return entryFB.fa, siblingFAs, siblingNodes
}

// populateProgramIndex runs the passes that fill a program's impl index from
// its files' typed declarations, once BuildTypes has run: the receiver,
// interface, inherent-receiver and conformance identities, typeArgFiles'
// interface type-argument templates in order, the impl function types, the
// typed type-method symbols and their identities, and the enum declarations.
func populateProgramIndex(idx *ProjectImplIndex, filesByKey map[string]*FileAnalysis, inherents []InherentMethodRecord, typeArgFiles []*FileAnalysis) {
	primitives := primitiveOriginIndex(filesByKey)
	// Receiver identities, now that types exist to read Origin from.
	populateQualifiedReceivers(idx, filesByKey, primitives)
	// Interface identities, same precondition and the same reason: two
	// same-named interfaces are two interfaces. See interface_identity.go.
	PopulateImplIfaceOrigins(idx, filesByKey)
	// Inherent (type-owned) receiver identities, same precondition again:
	// without them `detectInherentImplCollisions` groups a local `Date.new`
	// with `std/calendar`'s. See inherent_identity.go.
	populateInherentReceiverOrigins(inherents, filesByKey, primitives)
	// Conformance identities, same precondition once more: without them
	// `DetectMissingImpls` judges an `Equatable` demand on a user's own
	// `Error` satisfied by std/calendar's `derive Equatable for Error`, and
	// accepts a program with no impl of its own. See missing_impl_identity.go.
	covered, blocked := recordImplsByIdentity(idx, filesByKey, filesByKey, primitives)
	idx.implNamesWithIdentity = coveredNotBlocked(covered, blocked)
	addImplTypeArgs(idx, typeArgFiles)
	// Now that BuildTypes has populated sym.Type on every impl's owning
	// Symbol, fill the impl-FuncType index. Read by the checker's
	// module-qualified dispatch path to recover the actually-resolved impl's
	// return type when a module exports collapse multi-impl methods to one
	// signature.
	PopulateProjectImplFuncTypes(idx, filesByKey)
	PopulateProjectTypeMethodSymbols(idx, filesByKey)
	// Same precondition, and it must run AFTER the refresh above so it
	// re-keys the post-BuildTypes symbols: `Type.method` resolution needs
	// the receiver's declaring module, or three same-named receivers share
	// one slot and map iteration order picks the winner.
	populateTypeMethodIdentities(idx, filesByKey, primitives)
	PopulateEnumDecls(idx, filesByKey)
}

// inferAppStruct resolves the declared struct result of a boot function.
func inferAppStruct(bootFn *ast.FuncDef, fas []*FileAnalysis) (Type, *Symbol) {
	for _, fa := range fas {
		sym := fa.Definitions[Pos{Line: bootFn.Line, Col: bootFn.Col}]
		if sym == nil || sym.Node != bootFn {
			continue
		}
		ft, ok := sym.Type.(*FuncType)
		if !ok {
			continue
		}
		st := BootAppType(ft.Return)
		if !isScopedSchema(st) {
			return nil, nil
		}
		for _, candidate := range fa.References {
			real := candidate
			for real.Resolved != nil {
				real = real.Resolved
			}
			if real.Type != nil && TypesEqual(real.Type, st) && real.Kind == SymbolStruct {
				return st, real
			}
		}
		return st, nil
	}
	return nil, nil
}

// bootSignatureMsg rejects an entry boot that takes anything but no parameter
// or one Startup.
const bootSignatureMsg = "boot must be `fn boot() -> Result<App, E>` or `fn boot(startup: Startup) -> Result<App, E>`, taking no parameter or one Startup and returning the application struct in a Result"

// BootResultMsg rejects an entry boot whose result is not a Result of the
// application struct.
const BootResultMsg = "boot must return `Result<App, E>`: the application struct, or the error that stops the program"

// BootResultCode tags BootResultMsg's diagnostic for the language server's
// quick fix.
const BootResultCode = "boot-result"

// BootAppType is the application type a boot's result names: the Ok type of
// a `Result<App, E>`. Any other result answers itself, so a boot rejected for
// returning the struct bare still types the program's field reads.
func BootAppType(result Type) Type {
	if et, ok := resolveTypeVar(result).(*EnumType); ok && isStdType(et, stdResultType) && len(et.TypeArgs) == 2 {
		return et.TypeArgs[0]
	}
	return result
}

// reportBootResult reports a boot whose result is not `Result<App, E>`, at
// its result annotation. app is the struct it returns bare, or nil.
func reportBootResult(fa *FileAnalysis, fn *ast.FuncDef, app Type) {
	e := TypeError{Line: fn.Line, Col: fn.Col}
	if fn.ReturnTypeExpr != nil {
		e = errAt(fn.ReturnTypeExpr, "")
	}
	e.Message, e.Code = BootResultMsg, BootResultCode
	name := "App"
	if app != nil {
		name = typeLabel(app)
	}
	e.Hints = []string{fmt.Sprintf("declare `-> Result<%s, String>`, or another error type, and wrap the value boot returns in `Ok(...)`", name)}
	fa.BootErrors = append(fa.BootErrors, e)
}

// validateScopedBootSignature checks an entry boot's signature: it takes no
// parameter or one `Startup`, which may have a default, and returns a
// `Result` whose Ok type is a struct or an anonymous record with at most one
// Context-typed field. It answers the struct a valid boot returns, which is
// an application type, or nil. A boot that returns the struct bare is an
// error at its annotation and still answers the struct, so the program's
// field reads resolve and report nothing more.
func validateScopedBootSignature(fa *FileAnalysis, fn *ast.FuncDef, contextType Type) *StructType {
	sym := fa.Definitions[Pos{Line: fn.Line, Col: fn.Col}]
	if sym == nil {
		return nil
	}
	report := func(message string) *StructType {
		fa.BootErrors = append(fa.BootErrors, TypeError{Line: fn.Line, Col: fn.Col, Message: message})
		return nil
	}
	ft, ok := sym.Type.(*FuncType)
	if !ok || len(fn.TypeParams) > 0 || len(ft.Params) > 1 {
		return report(bootSignatureMsg)
	}
	if len(ft.Params) == 1 {
		startup, ok := ft.Params[0].(*StructType)
		if !ok || startup.Name != "Startup" || startup.Origin != "std/startup" {
			return report(bootSignatureMsg)
		}
	}
	app := BootAppType(ft.Return)
	if !isScopedSchema(app) {
		reportBootResult(fa, fn, nil)
		return nil
	}
	contexts := 0
	for _, field := range SchemaFields(app) {
		if SameScopedType(field.Type, contextType) {
			contexts++
		}
	}
	if contexts > 1 {
		return report("an application struct may have at most one Context-typed field")
	}
	if app == ft.Return {
		reportBootResult(fa, fn, app)
	}
	st, _ := app.(*StructType)
	return st
}

func findBootFunc(nodes []ast.Node) *ast.FuncDef {
	for _, n := range nodes {
		fn, ok := n.(*ast.FuncDef)
		if ok && fn.Name == "boot" {
			return fn
		}
	}
	return nil
}

func hasTopLevelMain(nodes []ast.Node) bool {
	for _, n := range nodes {
		fn, ok := n.(*ast.FuncDef)
		if ok && fn.Name == "main" {
			return true
		}
	}
	return false
}

func lookupSymbolDeep(scope *Scope, name string) *Symbol {
	return lookupSymbolDeepSeen(scope, name, make(map[*Scope]bool))
}

func lookupSymbolDeepSeen(scope *Scope, name string, seen map[*Scope]bool) *Symbol {
	if scope == nil || name == "" {
		return nil
	}
	if seen[scope] {
		return nil
	}
	seen[scope] = true
	if sym := scope.Lookup(name); sym != nil {
		return sym
	}
	// The modules in name order: two of them may declare name, and the
	// one found must not depend on map order.
	var modNames []string
	for modName, sym := range scope.Symbols {
		real := sym
		for real != nil && real.Resolved != nil {
			real = real.Resolved
		}
		if real != nil && real.Kind == SymbolModule && real.ModuleScope != nil {
			modNames = append(modNames, modName)
		}
	}
	slices.Sort(modNames)
	for _, modName := range modNames {
		real := scope.Symbols[modName]
		for real.Resolved != nil {
			real = real.Resolved
		}
		if found := lookupSymbolDeepSeen(real.ModuleScope, name, seen); found != nil {
			return found
		}
	}
	return nil
}

func lastSegment(modKey string) string {
	if i := strings.LastIndex(modKey, "/"); i >= 0 {
		return modKey[i+1:]
	}
	return modKey
}

// IsStdlibKey reports whether the given FileAnalysis cache key (or
// module path) names a stdlib file (first "/" segment == "std"). Used
// by the auto-prepend pass to skip stdlib files (which import their
// dependencies explicitly), by the impl-union/manifest paths to avoid
// double-counting stdlib impls that flow through the regular project
// pipeline, and by the runtime extern validator to skip stdlib externs
// (whose Go-side implementations live in the language runtime, not in
// the embedder's RegisterExternFunc map). Exported so the runtime
// package and any other consumer that classifies module keys uses the
// same single source of truth — historically the check was duplicated
// as `strings.HasPrefix(modulePath, "std/")` in extern_validate.go,
// which doesn't match a bare `"std"` (single-segment) key the way
// this helper does.
func IsStdlibKey(modKey string) bool {
	if modKey == "" {
		return false
	}
	if i := strings.IndexByte(modKey, '/'); i >= 0 {
		return modKey[:i] == "std"
	}
	return modKey == "std"
}

// QualifyIntraStdlibImport rewrites a bare import written INSIDE a stdlib
// source file onto the `std/<name>` form every module key in the toolchain
// uses. `importerKey` is the importing file's own module key.
//
// The stdlib is one package, so `std/lists.nomi` names its siblings bare
// — `import iter.Iter` — exactly as a user package's files name each other.
// Every consumer of a module key, on the other hand, spells the stdlib
// `std/<name>`: IsStdlibKey, originForKey, resolveStdlibImport, the
// `filesByKey` the orphan rule and impl coherence read, the `Origin` on every
// declaration, and the runtime's dispatch qualifier. Prefixing here is what
// makes ONE file ONE module key regardless of which spelling reached it.
//
// Leaving the bare form alone instead is not an option: `std/lists`'s `iter`
// and an outside `import std::iter` would then be two keys for one file, and
// every type it declares would have two declarations. That is the same defect
// the nested-facade layout produced at the runtime's key derivation, where it
// cost 26 attached-test failures reading "expected Date, got Date — same name,
// different declarations".
func QualifyIntraStdlibImport(importerKey string, modPath []string) []string {
	if len(modPath) == 0 || modPath[0] == "std" || !IsStdlibKey(importerKey) {
		return modPath
	}
	out := make([]string, 0, len(modPath)+1)
	out = append(out, "std")
	return append(out, modPath...)
}

// findContextTypeFromCache returns the Type of `Context` exported by
// std/context.nomi as discovered through the project's cache, or nil
// when the cache doesn't include `std/context`. Mirror of the
// `modules`-keyed findContextType but routed through the post-cutover
// cache so the Context identity matches what user files resolve via
// their auto-prepended `import std::context.Context` (or via
// import-side propagation through other modules).
func findContextTypeFromCache(cache map[string]*FileAnalysis) Type {
	ctxFA, ok := cache["std/context"]
	if !ok || ctxFA == nil {
		return nil
	}
	sym := ctxFA.ModuleScope.Lookup("Context")
	if sym == nil {
		return nil
	}
	if sym.Resolved != nil && sym.Resolved.Type != nil {
		return sym.Resolved.Type
	}
	return sym.Type
}

// repointSynthBandErrors moves each program error whose position is in an
// impl the compiler synthesized (a derive, the universal Debug) onto the
// declaration it was synthesized for, as repointSynthErrors does for a
// file's own errors. The coherence checks anchor an error at the impl
// function, whose position is in the synthesized band, a line no one can
// navigate to.
//
// files calls each with every file's path, as the errors name it, and nodes.
func repointSynthBandErrors(errs []TypeError, files func(each func(path string, nodes []ast.Node))) []TypeError {
	band := false
	for _, e := range errs {
		band = band || IsSynthesizedLine(e.Line)
	}
	if !band {
		return errs
	}
	type slotKey struct {
		file string
		base int
	}
	origins := map[slotKey]*ast.ImplBlock{}
	files(func(path string, nodes []ast.Node) {
		for _, n := range nodes {
			if blk, ok := n.(*ast.ImplBlock); ok && blk.SynthOriginLine > 0 && IsSynthesizedLine(blk.Line) {
				origins[slotKey{path, synthSlotBase(blk.Line)}] = blk
			}
		}
	})
	out := slices.Clone(errs)
	for i, e := range out {
		if !IsSynthesizedLine(e.Line) {
			continue
		}
		if blk := origins[slotKey{e.File, synthSlotBase(e.Line)}]; blk != nil {
			repointSynthErrors(blk, out[i:i+1])
		}
	}
	return out
}

// synthSlotBase is the first line of the slot holding synthesized line:
// one synthLineStride wide, or synthBlockLines in the slot the Debug of
// the types declared in bodies shares (synthOriginBlock).
func synthSlotBase(line int) int {
	if block := synthSlot(synthOriginBlock, 0, 0); line >= block {
		return block + (line-block)/synthBlockLines*synthBlockLines
	}
	return synthLineBase + (line-synthLineBase)/synthLineStride*synthLineStride
}
