package std

import (
	"embed"
	"fmt"
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/fileuri"
	"github.com/nomi-language/nomi/internal/lexer"
	"github.com/nomi-language/nomi/internal/parser"
	"github.com/nomi-language/nomi/internal/stdcache"
	"hash/crc32"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
)

// The stdlib is one Nomi module: every public module is a `<name>.nomi` here,
// which `*.nomi` covers, or a module nested in its parent's directory,
// `<parent>/<name>.nomi` (`storage/testing.nomi` is std::storage::testing),
// which `*/*.nomi` covers, plus the one `nomi.toml` that declares it.
// `all:_fixtures` covers the test-only tree under a `_`-prefixed directory
// that `embed` otherwise skips. The Go support for Go-backed modules lives in
// sibling packages (`nomi/stdcalendar` and friends), so `std/` holds Nomi
// source and this file, and the pattern names what it wants instead of
// everything.
//
//go:embed *.nomi */*.nomi nomi.toml all:_fixtures
var stdlibFS embed.FS

// loadMu serializes Load.
//
// The process-wide writes to analysis.TypeBool, TypeOrdering and
// TypeAssertionFailure happen inside BuildProjectWithCache
// (analysis.installCanonicalStdTypes), under sync.Once. A sync.Once orders its
// function against other Do callers only. Another goroutine's Load reads
// TypeBool in analysis.NewTypeRegistry without calling Do, so two concurrent
// Loads race.
//
// The lock is here rather than as accessors in analysis because the three
// variables have about forty read sites across analysis/checker.go,
// type_registry.go, type_builder.go, internal/hoverdoc and internal/irbuild,
// and turning each into an atomic accessor would be a forty-site refactor.
// It is also aimed at the wrong
// thing: the write happens in exactly one place, once per process, and the
// racing read happens inside the same call to Load. Making Load a critical
// section puts both accesses under one lock, and a reader outside Load is
// ordered by its own Load — every analysis pass in the repository gets its
// *StdLib from one.
//
// Load takes tens of milliseconds and is not memoized, so serializing it
// costs a concurrent caller at most one Load's wait, which is small next to
// a stdlib lowering.
//
// Load itself still builds a fresh analysis per call; the memoized one is
// Shared, which the front end and internal/irbuild read.
var loadMu sync.Mutex

// loadCount is how many times the stdlib was built in this process.
var loadCount atomic.Int64

// LoadCount reports how many times the stdlib was built in this process:
// each Load, and Shared once.
//
// Each is a full stdlib build, and a caller that asks it a fixed
// question per module or per signature multiplies that cost by the number of
// modules or signatures. Tests read this to hold the count to a small constant
// (internal/irbuild/stdloadcount_test.go).
func LoadCount() int64 { return loadCount.Load() }

// StdLib holds the parsed stdlib data — the prelude scope and per-module scopes.
type StdLib struct {
	// Primitives is the prelude module scope (loaded from std/prelude.nomi),
	// the parent scope for every user file. Stdlib modules themselves do not
	// receive it; they import their dependencies explicitly.
	Primitives *analysis.Scope
	Modules    map[string]*analysis.Scope
	Files      map[string]*analysis.FileAnalysis
	// Nodes is each module's post-synthesis, analyzed AST — the exact node
	// slice CheckTypes ran over, keyed the same way as Files. Retained rather
	// than discarded because a backend that lowers stdlib source has to lower
	// the tree the analyzer checked: re-parsing the embedded .nomi would run a
	// second, drifting front end, and the two would disagree silently the
	// first time a synthesis pass changed.
	Nodes map[string][]ast.Node
	// Errors holds every diagnostic analyzing the stdlib produced, keyed by
	// module name: the build-phase errors in each FileAnalysis and the
	// CheckTypes errors. A stdlib that analyzes cleanly leaves it empty, and
	// TestStdlib_AnalyzesWithoutErrors holds it there. The front end and the
	// language server report them to every program (CheckError), after
	// SyntaxErrors, since a body that does not check must not be lowered and
	// run as if it did.
	Errors map[string][]analysis.TypeError
	// SyntaxErrors holds the parse errors of each module's embedded source,
	// keyed by module name. The loader parses with recovery, so a module with
	// one still loads as far as recovery read it, and what the checker then
	// says about it (an unused import, an undefined name) follows from the
	// syntax error. A stdlib that parses leaves it empty, and
	// TestEmbeddedStdlibParses holds every file to the strict parser. The
	// front end and the language server report these ahead of anything else
	// (SyntaxError).
	SyntaxErrors map[string][]parser.ParseError
	// Base is the stdlib's share of a program's whole-program facts
	// (analysis.StdBase), which a build given Files takes rather than
	// folding the stdlib's files itself. Nil when the stdlib does not fit
	// one, and every build then folds them.
	Base *analysis.StdBase
	// deferred is set when the stdlib was built from its modules'
	// interfaces (Shared): a module's bodies are checked when Bodies asks.
	deferred *deferredBodies
	// core is the stdlib built a module at a time this is a snapshot of,
	// nil for one analyzed whole (Load): Ensure builds more of it.
	core *stdCore
	// baseOnce builds Base for a snapshot of a core, when a build first
	// asks for it (stdBase).
	baseOnce *sync.Once
}

// SyntaxError answers every parse error in the embedded stdlib, one
// "std/<module>.nomi:line:col: message" line each in module order, or nil
// when the stdlib parses.
func (lib *StdLib) SyntaxError() error {
	if lib == nil || len(lib.SyntaxErrors) == 0 {
		return nil
	}
	var lines []string
	for _, name := range lib.SyntaxErrorModules() {
		for _, e := range lib.SyntaxErrors[name] {
			lines = append(lines, fmt.Sprintf("std/%s.nomi:%d:%d: %s", name, e.Line, e.Col, e.Message))
		}
	}
	return fmt.Errorf("the standard library built into this nomi does not parse:\n%s", strings.Join(lines, "\n"))
}

// CheckError answers every check error in the embedded stdlib (Errors), one
// "std/<module>.nomi:line:col: message" line each in module order, or nil
// when the stdlib checks.
func (lib *StdLib) CheckError() error {
	if lib == nil || len(lib.Errors) == 0 {
		return nil
	}
	var lines []string
	for _, name := range lib.ErrorModules() {
		for _, e := range lib.Errors[name] {
			lines = append(lines, fmt.Sprintf("std/%s.nomi:%d:%d: %s", name, e.Line, e.Col, e.Message))
		}
	}
	return fmt.Errorf("the standard library built into this nomi does not check:\n%s", strings.Join(lines, "\n"))
}

// ErrorModules answers the names of the modules Errors holds, sorted.
func (lib *StdLib) ErrorModules() []string {
	names := make([]string, 0, len(lib.Errors))
	for name := range lib.Errors {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}

// SyntaxErrorModules answers the names of the modules SyntaxErrors holds,
// sorted.
func (lib *StdLib) SyntaxErrorModules() []string {
	names := make([]string, 0, len(lib.SyntaxErrors))
	for name := range lib.SyntaxErrors {
		names = append(names, name)
	}
	sort.Strings(names)
	return names
}

// stdlibRoot is analysis.StdlibPath, asked once per process: it reads the
// environment, resolves the executable and stats candidate directories, and
// its answer does not change while the process runs.
var stdlibRoot = sync.OnceValues(analysis.StdlibPath)

// SourcePath is the path a module's source is named by in positions and
// messages: the file in the bundled source tree when there is one, and
// otherwise where FileURI would materialize it. Unlike FileURI it touches no
// file: no per-module stat and no materialization, which only an editor
// opening the file needs. The lowering names every stdlib module's positions
// by it at startup.
func (lib *StdLib) SourcePath(moduleName string) string {
	physicalPath, ok := embeddedStdlibSourcePath(moduleName)
	if !ok {
		physicalPath = moduleName + ".nomi"
	}
	if ok {
		if root, err := stdlibRoot(); err == nil {
			abs, _ := filepath.Abs(filepath.Join(root, filepath.FromSlash(physicalPath)))
			return abs
		}
	}
	return materialized().Location(physicalPath)
}

// materialized is this process's directory for the embedded std's source:
// one directory per std version under stdcache.DefaultRoot, so a server never
// rewrites a file another server's editor has open.
var materialized = sync.OnceValue(func() *stdcache.Dir {
	return stdcache.New(stdcache.DefaultRoot(), stdlibFS)
})

// CacheVersion is the name of this std's version directories
// (internal/stdcache): a hash of the .nomi files this binary embeds, so a
// directory of that name holds this std, byte for byte, as it was written.
func CacheVersion() string { return materialized().Version() }

// navigator chooses, per file, between the bundled source tree and the
// materialized directory (stdcache.Navigator).
var navigator = sync.OnceValue(func() *stdcache.Navigator {
	root, err := stdlibRoot()
	if err != nil {
		root = ""
	}
	return stdcache.NewNavigator(root, materialized())
})

// FileURI returns a file:// URI for the given module's .nomi file. When the
// bundled source tree has the file and its content is the std this process
// embeds, it names that file, so editor navigation stays in the checkout.
// Otherwise (no source tree, or a checkout changed since this binary was
// built) it names the file in this std version's own materialized directory,
// whose lines are the ones this process's analysis names.
func (lib *StdLib) FileURI(moduleName string) string {
	physicalPath, ok := embeddedStdlibSourcePath(moduleName)
	if !ok {
		return MaterializedURI(moduleName + ".nomi")
	}
	return fileuri.FromPath(navigator().Path(physicalPath))
}

// sourcePaths maps the path positions name each embedded module's source by
// (SourcePath) to the module's file under std/.
var sourcePaths = sync.OnceValue(func() map[string]string {
	out := map[string]string{}
	_ = fs.WalkDir(stdlibFS, ".", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !isEmbeddedStdlibSource(path) {
			return err
		}
		out[(*StdLib)(nil).SourcePath(strings.TrimSuffix(path, ".nomi"))] = path
		return nil
	})
	return out
})

// IsSourcePath reports whether path is the path positions name a stdlib
// module's source by (SourcePath).
func IsSourcePath(path string) bool {
	_, ok := sourcePaths()[path]
	return ok
}

// ImageName is how a built image names path when it is the path positions
// name a stdlib module's source by (SourcePath): `std/` and the module's
// file under it, the same on every machine, since the source is embedded in
// the binary. Any other path answers false.
func ImageName(path string) (string, bool) {
	rel, ok := sourcePaths()[path]
	if !ok {
		return "", false
	}
	return "std/" + rel, true
}

// EditorPath is the file an editor opens for path, a position's file: for a
// stdlib module, the file navigation into it opens (FileURI's choice, written
// out when it is the materialized copy); any other path is itself.
func EditorPath(path string) string {
	rel, ok := sourcePaths()[path]
	if !ok {
		return path
	}
	return navigator().Path(rel)
}

// PositionPath is EditorPath's inverse: for a file an editor opened in place of
// a stdlib module's source, the path positions name that module by; any other
// path is itself.
func PositionPath(path string) string {
	for source, rel := range sourcePaths() {
		if path == source || path == navigator().Path(rel) || path == materialized().Location(rel) {
			return source
		}
	}
	return path
}

// MaterializedURI is the file:// URI of rel, a slash-separated path under
// std/ such as "option.nomi", in this std version's materialized directory:
// ~/.cache/nomi/std/<version>/, where <version> is a hash of the embedded
// files (internal/stdcache). It writes the directory first if it is missing.
func MaterializedURI(rel string) string {
	return fileuri.FromPath(materialized().Path(rel))
}

// ReadFile reads a stdlib .nomi file by logical module name: "option" maps to
// option.nomi, and a nested module such as "storage/testing" maps to
// storage/testing.nomi.
func ReadFile(moduleName string) ([]byte, bool) {
	path, ok := embeddedStdlibSourcePath(moduleName)
	if !ok {
		return nil, false
	}
	content, err := stdlibFS.ReadFile(path)
	if err != nil {
		return nil, false
	}
	return content, true
}

func embeddedStdlibSourcePath(moduleName string) (string, bool) {
	direct := moduleName + ".nomi"
	if !isEmbeddedStdlibSource(direct) {
		return "", false
	}
	if info, err := fs.Stat(stdlibFS, direct); err != nil || info.IsDir() {
		return "", false
	}
	return direct, true
}

func isEmbeddedFile(path string) bool {
	return strings.HasSuffix(path, ".nomi")
}

func isEmbeddedStdlibSource(path string) bool {
	if !isEmbeddedFile(path) {
		return false
	}
	rest, fixture := strings.CutPrefix(path, "_fixtures/")
	return !fixture || (FixturesLoaded() && !strings.Contains(rest, "/"))
}

// Digest is a checksum of the stdlib this process analyzes: every embedded
// module's path and source, the test-only fixtures included when they are
// loaded. Something built from one stdlib checks it against another's before
// it is used (internal/irbuild's std bundle, the std artifact). Every
// process reads it at startup, so it is two CRC-32s, which the hardware
// computes, over the sources read in place.
var Digest = sync.OnceValue(func() string {
	ieee, castagnoli := crc32.NewIEEE(), crc32.New(crc32.MakeTable(crc32.Castagnoli))
	h := io.MultiWriter(ieee, castagnoli)
	buf := make([]byte, 32<<10)
	_ = fs.WalkDir(stdlibFS, ".", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !isEmbeddedStdlibSource(path) {
			return err
		}
		f, err := stdlibFS.Open(path)
		if err != nil {
			return err
		}
		defer f.Close()
		info, err := f.Stat()
		if err != nil {
			return err
		}
		fmt.Fprintf(h, "%s\x00%d\x00", path, info.Size())
		_, err = io.CopyBuffer(h, f, buf)
		return err
	})
	return fmt.Sprintf("%08x%08x", ieee.Sum32(), castagnoli.Sum32())
})

// FixturesLoaded reports whether this process's stdlib holds the test-only
// modules directly under `_fixtures/` (`std/_fixtures/conn`): only in a
// test binary run with NOMI_STD_FIXTURES=1, which a test sets for a child
// process of its own, so no other test sees a stdlib with them. The nested
// tree under `_fixtures/` is never a module.
var FixturesLoaded = sync.OnceValue(func() bool {
	return testing.Testing() && os.Getenv("NOMI_STD_FIXTURES") == "1"
})

// MakeLoader returns the analysis.FileLoader the front end loads with.
// Stdlib-routed loads use embedded
// stdlib files; ordinary project loads read disk first so a local file
// such as json.nomi is not shadowed by std/json.nomi. Centralised here
// so both call sites share one implementation — runtime.makeLoader
func MakeLoader() analysis.FileLoader { return MakeReportingLoader(nil) }

// MakeReportingLoader is MakeLoader that hands the syntax errors of every
// project file it reads to report, with the file's path. A file with syntax
// errors still loads, as far as recovery reads it. Nil reports nothing.
// An embedded stdlib module's syntax errors are not reported here; Load
// records them (StdLib.SyntaxErrors).
func MakeReportingLoader(report func(path string, errs []parser.ParseError)) analysis.FileLoader {
	return makeLoader(report, nil)
}

// makeLoader is MakeReportingLoader that also hands the syntax errors of
// every embedded stdlib module it parses to reportStd, with the module's
// name, when reportStd is not nil.
func makeLoader(report func(path string, errs []parser.ParseError), reportStd func(name string, errs []parser.ParseError)) analysis.FileLoader {
	parseStd := func(name string, data []byte) []ast.Node {
		nodes, errs := parser.ParseWithRecovery(lexer.Lex(string(data)))
		if reportStd != nil {
			reportStd(name, errs)
		}
		return nodes
	}
	return func(projectRoot string, modulePath []string) ([]ast.Node, error) {
		stdlibLoad := isStdlibLoad(projectRoot, modulePath)
		stdlibName := embeddedStdlibName(modulePath)
		if stdlibLoad {
			if _, ok := embeddedStdlibSourcePath(stdlibName); !ok {
				return nil, missingStdModule(stdlibName, modulePath)
			}
		}
		if stdlibLoad {
			if data, ok := ReadFile(stdlibName); ok {
				return parseStd(stdlibName, data), nil
			}
		}
		filePath := filepath.Join(projectRoot, filepath.Join(modulePath...)) + ".nomi"
		if data, err := os.ReadFile(filePath); err == nil {
			nodes, errs := parser.ParseWithRecovery(lexer.Lex(string(data)))
			if report != nil && !stdlibLoad {
				report(filePath, errs)
			}
			return nodes, nil
		}
		// The filesystem read failed for a stdlib-routed load — either there is
		// no filesystem (GOOS=js wasm) or the materialized stdlib path is absent.
		// Fall back to the embedded stdlib so stdlib modules resolve straight
		// from the binary.
		if stdlibLoad {
			if data, ok := ReadFile(stdlibName); ok {
				return parseStd(stdlibName, data), nil
			}
		}
		return nil, fmt.Errorf("module not found: %s", filepath.Join(modulePath...))
	}
}

// missingStdModule is a loader's error for name, a path under std/ that
// names no module: one the disk need not be asked about (ErrNoSuchModule)
// unless it names one of the embedded directories.
func missingStdModule(name string, modulePath []string) error {
	err := fmt.Errorf("module not found: %s", filepath.Join(modulePath...))
	if info, statErr := fs.Stat(stdlibFS, name); statErr == nil && info.IsDir() {
		return err
	}
	return fmt.Errorf("%w: %w", err, analysis.ErrNoSuchModule)
}

func embeddedStdlibName(modulePath []string) string {
	if len(modulePath) > 1 && modulePath[0] == "std" {
		return strings.Join(modulePath[1:], "/")
	}
	return strings.Join(modulePath, "/")
}

// embeddedStdlibLogicalName is analysis.StdlibLogicalModuleName over an
// embedded path. Delegated rather than repeated: runtime derived the same
// collapse independently and got it wrong, which loaded std/calendar twice.
func embeddedStdlibLogicalName(path string) string {
	return analysis.StdlibLogicalModuleName(path)
}

// embeddedStdlibNames returns every logical stdlib source path, preserving
// canonical dependency order while collapsing a co-located root facade such
// as regex/regex.nomi to the public module name regex.
func embeddedStdlibNames() []string {
	embedded := make(map[string]bool)
	var discovered []string
	_ = fs.WalkDir(stdlibFS, ".", func(path string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() || !isEmbeddedStdlibSource(path) {
			return err
		}
		name := embeddedStdlibLogicalName(path)
		if name != "prelude" {
			embedded[name] = true
			discovered = append(discovered, name)
		}
		return nil
	})

	names := make([]string, 0, len(embedded))
	seen := make(map[string]bool, len(embedded))
	for _, name := range analysis.StdlibLoadOrder {
		if embedded[name] {
			names = append(names, name)
			seen[name] = true
		}
	}
	for _, name := range discovered {
		if !seen[name] {
			names = append(names, name)
			seen[name] = true
		}
	}
	return names
}

func isStdlibLoad(projectRoot string, modulePath []string) bool {
	if len(modulePath) > 0 && modulePath[0] == "std" {
		return true
	}
	if projectRoot == "" {
		return true
	}
	// stdlibRoot, not analysis.StdlibPath: this runs on every module load (144
	// times for hello world, 95 of them inside std.Load), and an uncached
	// StdlibPath resolves the executable, walks its symlinks (an lstat per path
	// component) and stats candidate directories, about 16 us each time.
	stdRoot, err := stdlibRoot()
	if err != nil {
		return false
	}
	return filepath.Clean(projectRoot) == filepath.Clean(stdRoot)
}

func stdlibDependencyImport(name string, line int) *ast.ImportStmt {
	parts := strings.Split(name, "/")
	nodes := make([]ast.Node, 0, len(parts)+1)
	nodes = append(nodes, &ast.Ident{Name: "std", Line: line, Col: 8})
	col := 12
	for _, part := range parts {
		nodes = append(nodes, &ast.Ident{Name: part, Line: line, Col: col})
		col += len(part) + 1
	}
	return &ast.ImportStmt{
		ModulePath: nodes,
		Line:       line,
		Col:        1,
	}
}

// Load parses all embedded stdlib .nomi files and returns the analyzed
// result. Internally delegates to BuildProjectWithCache so every stdlib
// FA flows through the same Sweep A/B/C two-pass user code uses,
// including cyclic-import support (file A imports B, file B imports A).
//
// Mechanism: synthesize a throwaway entry that imports every stdlib
// module so DiscoverProject walks them all into proj.Files, then let
// BuildProjectWithCache orchestrate the sweeps. The entry FA is
// discarded; we repackage the per-stdlib cache into *StdLib.
//
// Serialized for the whole body: both the write to analysis.TypeBool and the
// racing read of it are inside BuildProjectWithCache. See loadMu.
func Load() *StdLib {
	loadMu.Lock()
	defer loadMu.Unlock()
	loadCount.Add(1)
	return load()
}

// load is Load under loadMu, uncounted: Shared counts itself once, whether
// or not it analyzes the stdlib from source to make its facts.
func load() *StdLib {

	lib := &StdLib{
		Modules: make(map[string]*analysis.Scope),
		Files:   make(map[string]*analysis.FileAnalysis),
		Nodes:   make(map[string][]ast.Node),
		Errors:  make(map[string][]analysis.TypeError),

		SyntaxErrors: make(map[string][]parser.ParseError),
	}

	// Synthesize an internal entry whose imports cover every stdlib module,
	// making DiscoverProject walk them all. Bare module imports are not
	// surface syntax, but the bootstrapper still needs a dependency-only
	// edge that doesn't bind an API name in user code.
	entryNodes := stdEntryNodes()

	loader := makeLoader(nil, func(name string, errs []parser.ParseError) {
		if len(errs) == 0 {
			delete(lib.SyntaxErrors, name)
			return
		}
		lib.SyntaxErrors[name] = errs
	})
	// projectRoot = "" so DiscoverProject skips manifest + go.mod loading
	// for the synthetic entry. This matters because stdlib's own nomi.toml
	// declares `name = "std"`, which the manifest validator (rightly)
	// rejects when loaded as a user project — without this, the synthetic
	// entry would fail discovery with "[package] name 'std' is reserved".
	// Stdlib lookups still resolve via the always-on stdlib injection in
	// discovery.go (ModuleIndex["std"] = StdlibPath()), and file content
	// comes from MakeLoader which reads embed first.
	_, cache, extendedNodes := analysis.BuildProjectWithCache(
		entryNodes,
		nil, // primitives: we're building the prelude scope right now
		nil, // modules:    we're building the per-module scopes right now
		nil, // stdlibFAs:  we're building the stdlib FAs right now
		"",
		loader,
	)

	// analysis.TypeBool, TypeOrdering and TypeAssertionFailure are installed by
	// BuildProjectWithCache above, between its type-shell sweep and its
	// BuildTypes sweep (analysis.installCanonicalStdTypes). They must be in
	// place before BuildTypes: it resolves every std file's `Bool` through
	// NewTypeRegistry, which reads TypeBool, and an install after it would
	// give the first load in a process std signatures carrying the
	// hand-written fallback Bool from analysis/types.go (no Origin, no
	// `embeds` payloads). internal/irbuild caches one stdlib lowering per
	// process, so a process that lowered std before analyzing any program
	// would keep that state: std/json would lose `impl FromJson for Bool`,
	// and a derived FromJson for a struct with a Bool field would be refused.
	// TestStdOrder_LoweringStdFirstMatchesAnalyzingFirst guards it.
	names := make([]string, 0, len(cache))
	for key := range cache {
		if !strings.HasPrefix(key, "std/") {
			continue
		}
		name := strings.TrimPrefix(key, "std/")
		names = append(names, name)
		lib.Files[name] = cache[key]
		lib.Modules[name] = cache[key].ModuleScope
		lib.Nodes[name] = extendedNodes[key]
	}
	// Sorted so the checking order is a function of the stdlib and not of map
	// iteration, which leaves one fewer place an ordering fault could hide.
	sort.Strings(names)

	// CheckTypes per stdlib FA. BuildProjectWithCache stops after Sweep
	// C-types; CheckTypes adds impl-body conformance recordings to
	// fa.ImplManifest, which the runtime impl-bridge consumes. Diagnostics
	// are kept in lib.Errors, which every program's check reports
	// (CheckError): a stdlib error is a defect in this repository, caught
	// first by TestStdlib_AnalyzesWithoutErrors.
	checked := make(map[string][]analysis.TypeError, len(names))
	for _, name := range names {
		errs := append([]analysis.TypeError(nil), lib.Files[name].TypeErrors...)
		checked[name] = append(errs, analysis.CheckTypes(lib.Files[name], lib.Nodes[name])...)
	}
	// Two `impl T { ... }` blocks for one type in one file, which a
	// program's build checks only among its own files.
	for name, errs := range analysis.StdImplBlockErrors(lib.Files, lib.Nodes) {
		checked[name] = append(checked[name], errs...)
	}
	// The application-field roots, once every module is checked.
	for _, name := range names {
		errs := append(checked[name], analysis.CheckAppRoots(lib.Files[name], lib.Nodes[name])...)
		if len(errs) > 0 {
			lib.Errors[name] = errs
		}
	}

	if preludeFA, ok := lib.Files["prelude"]; ok {
		lib.Primitives = preludeFA.ModuleScope
	} else {
		lib.Primitives = analysis.NewScope(nil)
	}

	// Every later build parents user scopes under these. Marked only now,
	// so the stdlib's own lexical scopes are recorded while it is analyzed.
	lib.Primitives.MarkShared()
	for _, scope := range lib.Modules {
		scope.MarkShared()
	}
	for _, fa := range lib.Files {
		if fa.ModuleScope != nil {
			fa.ModuleScope.MarkShared()
		}
	}

	// The stdlib's share of every program's whole-program facts, worked out
	// once now that every module is checked. A program built against these
	// analyses folds only its own files over it.
	lib.Base = analysis.BuildStdBase(lib.Files)

	return lib
}
