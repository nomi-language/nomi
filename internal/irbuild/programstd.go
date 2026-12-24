package irbuild

import (
	"slices"
	"strings"
	"sync"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/std"
)

// Std modules lowered with the program that reaches them.
//
// Most of the stdlib is lowered once per process (stdlibLowering), and a
// shared body can only name a type that has a process-wide representation:
// an rt Go type with a row in stdstruct.go, stdenum.go or opaque.go, a type
// a shared module declares in Nomi, whose def the process builds once
// (stdtypes.go), and for an interface used as a value an rt dispatch table
// (stdiface.go). A module listed in programStdModules keeps its types in
// each program's registry instead. GenerateIR appends each one
// a program's files import, directly or through another listed module, to
// the program as one more Module, built from the shared analysis
// (std.Shared), and lowers it as it lowers the program's own files: its types
// are the program's types, keyed by their declaration node in the program's
// type registry, so a program has one descriptor for each, which every file
// of the program names; its interfaces are program interfaces, boxed and
// dispatched by the VM's ordinary path; a
// shared generic std body over one of its types (List<Uuid>, a Map key,
// Iter.sort, Debug, Display, equality, hashing) is instantiated per program,
// as it is for any type the program declares (stdinst.go). Which modules a
// program reaches is read from the stdlib's import index
// (std.StdLib.ModuleImports), so finding them checks no body.
//
// A program links the bodies of the modules it reaches from one lowering the
// process keeps (programstdlink.go), and then checks a module's bodies only
// if it lowers something of it (gen.needBodies). A program that links none
// lowers the modules itself, and GenerateIR has their bodies checked before
// it reads any of them.
//
// # Which modules are listed
//
// The rule is the list below, checked by TestProgramStdModulesQualify. A
// listed module
//
//   - declares no `host fn` and no `host type`: every body is Nomi, and the
//     builder lowers it as it lowers a program's own file;
//   - is imported by no module lowered once for the process, since a shared
//     body cannot name a type each program declares again (the prelude,
//     which declares nothing and only re-exports, may import one);
//   - checks and lowers with no error or decline, its `//!` cases included.
//
// The prelude types, the collections, Iter, Option and Result, and every
// module with a host function stay shared: the VM has intrinsics and rows
// for them, and their host functions cross into Go over rt types. A new
// module written in Nomi needs no rt type and no row: list it here.
var programStdModules = map[string]bool{
	"canvas":           true,
	"embed":            true,
	"fs":               true,
	"fs/testing":       true,
	"html":             true,
	"http":             true,
	"http/testing":     true,
	"jobs":             true,
	"jobs/testing":     true,
	"literals/testing": true,
	"log":              true,
	"log/testing":      true,
	"mail":             true,
	"mail/testing":     true,
	"phrase":           true,
	"pitch":            true,
	"presence":         true,
	"money":            true,
	"net":              true,
	"passwords":        true,
	"cipher":           true,
	"compress":         true,
	"key_exchange":     true,
	"system":           true,
	"parse":            true,
	"process":          true,
	"process/testing":  true,
	"reverse":          true,
	"secret":           true,
	"sessions":         true,
	"signals":          true,
	"sound":            true,
	"jwt":              true,
	"actors":           true,
	"csv":              true,
	"xml":              true,
	"sql":              true,
	"storage":          true,
	"streams":          true,
	"storage/testing":  true,
	"terminal":         true,
	"tls":              true,
	"udp":              true,
	"url":              true,
	"toml":             true,
	"sql/testing":      true,
	"uuid":             true,
	"wasm":             true,
	"websocket":        true,
}

// isProgramStd reports whether the std module named name (`uuid`, without
// `std/`) is lowered with each program rather than once for the process. A
// test-only module under `_fixtures/` (std.FixturesLoaded) always is: that
// is what the fixtures are for.
func isProgramStd(name string) bool {
	return programStdModules[name] || strings.HasPrefix(name, "_fixtures/")
}

// programStdModuleNodes is each listed module's analyzed nodes from the shared
// analysis, with their tail calls marked once for the process: std.Load does
// not mark them (stdModuleContext's reason), and the nodes are shared by
// every program that lowers them, possibly at once.
var programStdModuleNodes = perStd(func() map[string][]ast.Node {
	lib := std.Shared()
	out := map[string][]ast.Node{}
	tailMarked.Lock()
	defer tailMarked.Unlock()
	for name, nodes := range lib.Nodes {
		if isProgramStd(name) {
			if !tailMarked.modules[name] {
				analysis.MarkTailCalls(nodes)
				tailMarked.modules[name] = true
			}
			out[name] = nodes
		}
	}
	return out
})

// tailMarked is the listed modules whose nodes programStdModuleNodes has
// marked, once each: the stdlib it answers from grows, and a module marked
// is being read by the programs lowering it.
var tailMarked = struct {
	sync.Mutex
	modules map[string]bool
}{modules: map[string]bool{}}

// withProgramStd answers p with every listed std module its files reach
// appended as a Module, or p itself when they reach none. p's own Modules are
// left as they were: a caller reads them as the program's files.
func withProgramStd(p *Program) *Program {
	if len(programStdModuleNodes()) == 0 {
		return p
	}
	seen := map[string]bool{}
	for i := range p.Modules {
		// A listed module that is itself the entry: its `//!` cases
		// (generateProgramStdTestIR).
		if name, inStd := strings.CutPrefix(p.Modules[i].Name, "std/"); inStd {
			seen[name] = true
		}
	}
	var added []string
	add := func(name string) {
		if isProgramStd(name) && !seen[name] {
			seen[name] = true
			added = append(added, name)
		}
	}
	for i := range p.Modules {
		_, inStd := strings.CutPrefix(p.Modules[i].Name, "std/")
		for _, name := range importedStdModules(p.Modules[i].Nodes, inStd) {
			if !isProgramStd(name) {
				continue
			}
			add(name)
			// Its bodies' and `//!` prompts' imports included, which its
			// nodes lack until its bodies are checked.
			for _, reached := range std.Shared().ModuleImports(name) {
				add(reached)
			}
		}
	}
	if len(added) == 0 {
		return p
	}
	slices.Sort(added)
	std.Shared().Ensure(added...)
	q := *p
	q.Modules = append(slices.Clip(p.Modules), make([]Module, 0, len(added))...)
	for _, name := range added {
		q.Modules = append(q.Modules, programStdModule(name))
	}
	return &q
}

// importedStdModules is the std module of each `import` in nodes, at the top
// level and in blocks, and of each path written below an import's name
// (PathUses), by its name under std/ (`uuid`). A program's file
// writes the module as `std/uuid`; a std module names a sibling bare
// (`import uuid.Uuid`), which inStd says, but its `//!` prompts are written
// as a program's code and name it `std/uuid` (`//! import std::sql::testing.Fake`
// in std/sql.nomi), so a std/ path counts in a std module too.
func importedStdModules(nodes []ast.Node, inStd bool) []string {
	var out []string
	var named map[string]bool
	add := func(s *ast.ImportStmt) {
		if !inStd && analysis.IsPreludeImport(s) && len(s.Names) > 0 {
			// A prelude import reaches its module only when the file names
			// what it imports: every user file imports std/phrase's `Phrase`
			// and `Noun` through the prelude, and a program that names
			// neither, nor declares a phrase or noun (whose expansion imports
			// the module under its own alias), lowers none of it.
			if named == nil {
				named = namesIn(nodes)
			}
			used := false
			for _, n := range s.Names {
				used = used || named[ast.ImportNodeName(n)]
			}
			if !used {
				return
			}
		}
		n := s.FileSegments
		if n <= 0 || n > len(s.ModulePath) {
			n = len(s.ModulePath)
		}
		segs := make([]string, 0, n)
		for _, seg := range s.ModulePath[:n] {
			segs = append(segs, strings.Split(ast.ImportNodeName(seg), "/")...)
		}
		reaches := func(segs []string) {
			switch {
			case len(segs) >= 2 && segs[0] == "std":
				segs = segs[1:]
			case !inStd:
				return
			}
			out = append(out, strings.Join(segs, "/"))
		}
		reaches(segs)
		// A path written below the import's name reaches a module of its
		// own: std::log::testing for `log::testing` after `import std::log`.
		for _, use := range s.PathUses {
			reaches(append(slices.Clone(segs), strings.Split(use, ast.PathSeparator)...))
		}
	}
	for _, n := range nodes {
		ast.Inspect(n, func(m ast.Node) bool {
			switch s := m.(type) {
			case *ast.ImportStmt:
				add(s)
				return false
			case *ast.ImportBlock:
				for _, e := range s.Entries {
					add(e)
				}
				return false
			}
			return true
		})
	}
	if !inStd {
		// A program's file names the prelude's names with no import
		// statement in its nodes: `fn show(p: Phrase)` reaches std/phrase
		// as an import of `Phrase` would.
		if named == nil {
			named = namesIn(nodes)
		}
		for name, module := range preludeListedNames() {
			if named[name] && !slices.Contains(out, module) {
				out = append(out, module)
			}
		}
	}
	return out
}

// preludeListedNames is each name the prelude re-exports from a listed std
// module (`Phrase` from phrase), by name.
var preludeListedNames = perStd(func() map[string]string {
	out := map[string]string{}
	add := func(s *ast.ImportStmt) {
		n := s.FileSegments
		if n <= 0 || n > len(s.ModulePath) {
			n = len(s.ModulePath)
		}
		segs := make([]string, 0, n)
		for _, seg := range s.ModulePath[:n] {
			segs = append(segs, strings.Split(ast.ImportNodeName(seg), "/")...)
		}
		module := strings.Join(segs, "/")
		if !isProgramStd(module) {
			return
		}
		for _, name := range s.Names {
			out[ast.ImportNodeName(name)] = module
		}
	}
	for _, n := range std.Shared().Nodes["prelude"] {
		switch s := n.(type) {
		case *ast.ImportStmt:
			add(s)
		case *ast.ImportBlock:
			for _, e := range s.Entries {
				add(e)
			}
		}
	}
	return out
})

// generateProgramStdTestIR builds the `//!` cases of a listed std module (`nomi
// test std/uuid.nomi`, a reference editor) as a test file's cases are built:
// the module is the entry, and every other listed module it reaches is lowered
// beside it. nodes and fa are the module as checked from edited source, or nil
// for the shared analysis's. hooks observe the lowering's declines.
func generateProgramStdTestIR(module string, nodes []ast.Node, fa *analysis.FileAnalysis, hooks DeclineHooks) (*Program, *Result, error) {
	lib := std.Shared()
	stdBodies(module)
	var twins map[ast.Node]ast.Node
	if nodes == nil {
		tests, err := lib.TestDecls(module)
		if err != nil {
			return nil, nil, err
		}
		nodes, fa = append(slices.Clip(programStdModuleNodes()[module]), tests...), lib.Files[module]
	} else {
		analysis.MarkTailCalls(nodes)
		twins = implFuncTwins(programStdModuleNodes()[module], nodes)
	}
	p := &Program{
		Modules:  []Module{{Path: lib.SourcePath(module), Name: "std/" + module, Nodes: nodes, FA: fa, twins: twins}},
		HasTests: true,
		Declines: hooks,
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		return nil, nil, err
	}
	return p, res, nil
}

// implFuncTwins maps each top-level declaration, interface function, impl
// function and impl block's `once` of shared, the shared analysis's copy of
// a std module, to the one of the same kind and name (and, in an impl
// block, the same receiver and interface) in edited, the module checked
// from edited source. A check of the edited module resolves a typed
// literal's handler through the stdlib's impl index (Symbol.DispatchImpl),
// and a `//!` prompt's import of the module by its std path, and a block
// import of the module's own names, which a reference editor's context
// writes, through the stdlib's module scopes: each names the shared copy,
// and the program lowers the edited one. The builder reads every record
// that names a declaration through the map (ownDecl; the irbuild package
// doc, "Linkage names"), for a listed module (Module.twins) and a shared
// one (stdModuleView.twins) alike.
func implFuncTwins(shared, edited []ast.Node) map[ast.Node]ast.Node {
	keys := func(nodes []ast.Node, each func(key string, n ast.Node)) {
		for _, n := range nodes {
			switch d := n.(type) {
			case *ast.ImplBlock:
				for _, item := range d.Items {
					switch it := item.(type) {
					case *ast.FuncDef:
						each("impl "+typeText(d.Receiver)+" "+typeText(d.Interface)+" "+it.Name, it)
					case *ast.OnceBinding:
						each("impl "+typeText(d.Receiver)+" "+typeText(d.Interface)+" once "+it.Name, it)
					}
				}
			case *ast.StructDef:
				each("struct "+d.Name, d)
			case *ast.EnumDef:
				each("enum "+d.Name, d)
			case *ast.TypeDef:
				each("type "+d.Name, d)
			case *ast.InterfaceDef:
				each("interface "+d.Name, d)
				for i := range d.Methods {
					each("interface "+d.Name+" fn "+d.Methods[i].Name, &d.Methods[i])
				}
			case *ast.FuncDef:
				each("fn "+d.Name, d)
			case *ast.ExternFunc:
				each("fn "+d.Name, d)
			case *ast.OnceBinding:
				each("once "+d.Name, d)
			}
		}
	}
	byKey := map[string]ast.Node{}
	keys(edited, func(key string, n ast.Node) { byKey[key] = n })
	twins := map[ast.Node]ast.Node{}
	keys(shared, func(key string, n ast.Node) {
		if twin := byKey[key]; twin != nil {
			twins[n] = twin
		}
	})
	return twins
}

// twinOf reports whether a, a symbol of the shared analysis's copy of this
// module, declares what b declares in this module checked from edited
// source: a block import of the module's own names in its edited copy.
func (g *gen) twinOf(a, b *analysis.Symbol) bool {
	return a != nil && b != nil && a.Node != nil && g.twins[a.Node] == b.Node
}

// generateProgramStdReferenceIR is GenerateStdlibReferenceIR for a listed
// module: the module and every listed module it reaches link the kept
// lowering (Program.linkAllStd), and the module's gen lowers test alone,
// checked into fa, the shared analysis's copy (CheckAddedTest). hooks observe
// the lowering's declines.
func generateProgramStdReferenceIR(module string, test *ast.TestDecl, fa *analysis.FileAnalysis, hooks DeclineHooks) (*Program, *Result, error) {
	lib := std.Shared()
	stdBodies(module)
	shared := programStdModuleNodes()[module]
	cases := []ast.Node{test}
	p := &Program{
		Modules:    []Module{{Path: lib.SourcePath(module), Name: "std/" + module, Nodes: shared, FA: fa}},
		HasTests:   true,
		linkAllStd: true,
		Declines:   hooks,
	}
	p.stdCases = func(b *programBuild) *gen {
		b.reg.gens[0].lowerStdCases(cases)
		return nil
	}
	res, _, err := GenerateIR(p)
	if err != nil {
		return nil, nil, err
	}
	prog := &Program{
		Modules:  []Module{{Path: lib.SourcePath(module), Name: "std/" + module, Nodes: append(slices.Clip(shared), test), FA: fa, DeclaresTests: true}},
		HasTests: true,
	}
	return prog, res, nil
}

// namesIn is every name nodes write as an identifier or a type name, outside
// their imports.
func namesIn(nodes []ast.Node) map[string]bool {
	out := map[string]bool{}
	for _, n := range nodes {
		ast.Inspect(n, func(m ast.Node) bool {
			switch x := m.(type) {
			case *ast.ImportStmt, *ast.ImportBlock:
				return false
			case *ast.Ident:
				out[x.Name] = true
			case *ast.TypeIdent:
				out[x.Name] = true
			case *ast.SimpleType:
				out[x.Name] = true
			case *ast.GenericType:
				out[x.Name] = true
			}
			return true
		})
	}
	return out
}
