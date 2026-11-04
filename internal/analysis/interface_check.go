package analysis

import (
	"errors"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/syntheticextern"
)

// Checking a file against interfaces. A file F of a program is built from
// its source, and every other file its check reads from that file's
// interface (interface.go), decoded from bytes:
//
//   - the files of F's import closure, the prelude's closure being the
//     shared stdlib's;
//   - of every other file, the impls F can see: an impl whose interface,
//     receiver and type arguments are all declared in F's closure, the
//     stdlib or F (the relevant impl set, docs/design "Impls"). Such a
//     file is given as its imports and those impl blocks alone.
//
// No other file of the program's module is read. A file of another module
// (a dependency) is read from its source, as the program's check reads it.
// The program facts F's check depends on are given to the build rather
// than worked out from its files, which are not all the program's: the
// application types declared in F's closure, and the diagnostics of the
// checks that read every file's declarations (entry placement and exported
// names). The diagnostics the program reduces over every file's bodies
// (application-field roots, unused whole-file imports, coherence, boot-only
// calls, message agreement) are the program's and are not a file's check.
//
// F that is not the program's entry is built as a file its build reaches
// (buildInputs.roots) from an entry with no declarations, so that it is
// checked as a file other than the entry, as in the program.

// errNotInClosure is the loader's answer for a file a check against
// interfaces does not read.
var errNotInClosure = errors.New("not read by this check")

// SourceProgram is a program checked from source, as checking its files
// against interfaces reads it: how the check was built, and what it found
// of each file's declarations.
type SourceProgram struct {
	// Root is the project root, Entry the entry's module key ("" when it
	// has none) and EntryPath its absolute path, as the check's build was
	// given them, and PlaceEntry whether the build checked the entry's
	// placement.
	Root, Entry, EntryPath string
	PlaceEntry             bool
	// VirtualManifest is the manifest the build was given, nil for one it
	// read from Root, and Manifest the one it used, nil for none.
	VirtualManifest, Manifest *Manifest
	// Files and Nodes are every file the build reached, the stdlib
	// excluded, the entry under Entry, as the check left them.
	Files map[string]*FileAnalysis
	Nodes map[string][]ast.Node
	// Source answers the nodes the build was given for the project file
	// with key, freshly made each call (a build changes the nodes it is
	// given): parsed, with Go bindings injected and keyword declarations
	// expanded, and for the entry before derive lowering. It answers false
	// for a file it cannot give, which is then read from its source
	// through Loader as the check read it.
	Source func(key string) ([]ast.Node, bool)
	// PrepareEntry lowers and synthesizes the entry's nodes as the check
	// did, answering the errors reported before analysis.
	PrepareEntry func(nodes []ast.Node) ([]ast.Node, []TypeError)
	// Loader loads the stdlib and the files of other modules.
	Loader FileLoader
	// The shared stdlib the check was built against.
	Primitives *Scope
	Modules    map[string]*Scope
	StdlibFAs  map[string]*FileAnalysis
	// AppTypes are the program's application types.
	AppTypes []*StructType
}

// ProgramInterfaces are a program's files' interfaces, encoded, and what
// checking one of its files against them is given.
type ProgramInterfaces struct {
	sp *SourceProgram
	// encoded holds each project file's interface by module key, and
	// imports the keys of the project files it imports.
	encoded map[string][]byte
	imports map[string][]string
	// diags holds the placement and exported-name diagnostics of each file
	// by key, worked out over every file's declarations.
	diags map[string][]TypeError
	// manifestName and index classify an import as discovery does.
	manifestName string
	index        ModuleIndex
}

// NewProgramInterfaces extracts and writes the interface of every file of
// sp that Source gives.
func NewProgramInterfaces(sp *SourceProgram) *ProgramInterfaces {
	pi := &ProgramInterfaces{
		sp:      sp,
		encoded: map[string][]byte{},
		imports: map[string][]string{},
	}
	if sp.Manifest != nil {
		pi.manifestName = sp.Manifest.Name
	}
	if sp.Root != "" {
		pi.index, _ = BuildModuleIndex(sp.Root)
	}
	ifaces := map[string]*FileInterface{}
	for key, fa := range sp.Files {
		nodes, ok := sp.Source(key)
		if !ok {
			continue
		}
		ifaces[key] = ExtractInterface(key, fa.FilePath, nodes)
		pi.encoded[key] = ifaces[key].Encode()
	}
	for key, fi := range ifaces {
		pi.imports[key] = pi.projectKeys(importsOf(fi.Nodes))
	}
	pi.diags = programDeclDiags(sp)
	return pi
}

// Keys answers the module keys of the files with an interface, sorted.
func (pi *ProgramInterfaces) Keys() []string {
	keys := make([]string, 0, len(pi.encoded))
	for key := range pi.encoded {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	return keys
}

// projectKeys answers the module keys of the program's files that paths
// name, as discovery classifies an import, in order and without repeats.
func (pi *ProgramInterfaces) projectKeys(paths [][]string) []string {
	var keys []string
	for _, mp := range paths {
		if len(mp) == 0 {
			continue
		}
		key := ""
		if rest, self := SelfNameImport(mp, pi.manifestName); self {
			key = strings.Join(rest, "/")
		} else {
			key = strings.Join(ShortNameImport(mp, pi.index, pi.manifestName), "/")
		}
		if _, ok := pi.encoded[key]; ok && !slices.Contains(keys, key) {
			keys = append(keys, key)
		}
	}
	return keys
}

// decode answers the interface of the file with key, decoded afresh.
func (pi *ProgramInterfaces) decode(key string) []ast.Node {
	fi, err := DecodeInterface(pi.encoded[key])
	if err != nil {
		panic("analysis: an interface written in this process does not decode: " + err.Error())
	}
	return fi.Nodes
}

// source answers the nodes of the file with key, which has an interface.
func (pi *ProgramInterfaces) source(key string) []ast.Node {
	nodes, _ := pi.sp.Source(key)
	return nodes
}

// closure answers the module keys of the files F's check reads whole: the
// project files F imports, and theirs, F excluded.
func (pi *ProgramInterfaces) closure(key string) map[string]bool {
	seen := map[string]bool{}
	queue := pi.projectKeys(importsOf(pi.source(key)))
	for len(queue) > 0 {
		k := queue[0]
		queue = queue[1:]
		if seen[k] || k == key {
			continue
		}
		seen[k] = true
		queue = append(queue, pi.imports[k]...)
	}
	return seen
}

// relevantImpls answers, for each project file outside visible, the
// positions of its impl blocks whose interface, receiver and type
// arguments are each declared in a file visible holds or in no project
// file (the stdlib), read from the program's check of that file.
func (pi *ProgramInterfaces) relevantImpls(visible map[string]bool) map[string]map[Pos]bool {
	keyOf := map[string]string{}
	for key, fa := range pi.sp.Files {
		keyOf[fa.FilePath] = key
	}
	out := map[string]map[Pos]bool{}
	for key, nodes := range pi.sp.Nodes {
		if _, ok := pi.encoded[key]; !ok || visible[key] {
			continue
		}
		fa := pi.sp.Files[key]
		for _, n := range nodes {
			block, ok := n.(*ast.ImplBlock)
			if !ok || block.Interface == nil {
				continue
			}
			params := map[string]bool{}
			for _, tp := range block.Generics {
				params[tp.Name] = true
			}
			seen := true
			for _, te := range []ast.TypeExpr{block.Interface, block.Receiver} {
				ast.Inspect(te, func(m ast.Node) bool {
					var name string
					var pos Pos
					switch t := m.(type) {
					case *ast.SimpleType:
						name, pos = t.Name, Pos{Line: t.Line, Col: t.Col}
					case *ast.GenericType:
						name, pos = t.Name, Pos{Line: t.Line, Col: t.Col}
					default:
						return true
					}
					if params[name] {
						return true
					}
					sym := resolvedSymbol(fa.References[pos])
					if sym == nil || sym.SourceFile == "" {
						return true
					}
					if k, ok := keyOf[sym.SourceFile]; ok && !visible[k] {
						seen = false
					}
					return true
				})
			}
			if !seen {
				continue
			}
			if out[key] == nil {
				out[key] = map[Pos]bool{}
			}
			out[key][Pos{Line: block.Line, Col: block.Col}] = true
			if block.SynthOriginLine != 0 {
				out[key][Pos{Line: block.SynthOriginLine, Col: block.SynthOriginCol}] = true
			}
		}
	}
	return out
}

// implsOnly keeps of nodes, a file's interface, its imports and the
// declarations at positions.
func implsOnly(nodes []ast.Node, positions map[Pos]bool) []ast.Node {
	var out []ast.Node
	for _, n := range nodes {
		switch n.(type) {
		case *ast.ImportStmt, *ast.ImportBlock:
			out = append(out, n)
			continue
		}
		if positions[topLevelPos(n)] {
			out = append(out, n)
		}
	}
	return out
}

// dependencyImport is an import of the project file with key that binds
// no name.
func dependencyImport(key string) *ast.ImportStmt {
	var path []ast.Node
	for _, seg := range strings.Split(key, "/") {
		path = append(path, &ast.Ident{Name: seg, Line: 1, Col: 1})
	}
	return &ast.ImportStmt{ModulePath: path, Line: 1, Col: 1}
}

// topLevelPos is a top-level declaration node's Line and Col.
func topLevelPos(n ast.Node) Pos {
	v := reflect.ValueOf(n)
	if v.Kind() != reflect.Pointer || v.IsNil() || v.Elem().Kind() != reflect.Struct {
		return Pos{}
	}
	line, col := v.Elem().FieldByName("Line"), v.Elem().FieldByName("Col")
	if !line.IsValid() || !col.IsValid() || line.Kind() != reflect.Int || col.Kind() != reflect.Int {
		return Pos{}
	}
	return Pos{Line: int(line.Int()), Col: int(col.Int())}
}

// programDeclDiags works out the diagnostics of the checks that read every
// file's declarations, by module key: the placement of entry callbacks,
// reported with the entry, and exported names, reported with each file.
func programDeclDiags(sp *SourceProgram) map[string][]TypeError {
	out := map[string][]TypeError{}
	files := map[string][]ast.Node{}
	for key, nodes := range sp.Nodes {
		if key != sp.Entry {
			files[key] = nodes
		}
	}
	placed := ""
	if sp.PlaceEntry {
		placed = sp.Entry
	}
	out[sp.Entry] = CheckEntryPlacement(sp.Manifest, sp.Nodes[sp.Entry], placed, files)
	// In the order a build checks them: the other files by key, then the
	// entry.
	keys := make([]string, 0, len(sp.Files))
	for key := range sp.Files {
		if key != sp.Entry && !IsStdlibKey(key) {
			keys = append(keys, key)
		}
	}
	sort.Strings(keys)
	keys = append(keys, sp.Entry)
	exports := make([]ExportFile, 0, len(keys))
	scratch := map[string]*FileAnalysis{}
	for _, key := range keys {
		scratch[key] = &FileAnalysis{}
		exports = append(exports, ExportFile{Path: sp.Files[key].FilePath, Nodes: sp.Nodes[key], FA: scratch[key]})
	}
	CheckExportNames(exports)
	for _, key := range keys {
		out[key] = append(out[key], scratch[key].TypeErrors...)
	}
	return out
}

// FileCheck is one file checked against interfaces: its analysis and
// nodes, and its own diagnostics by the check that found them.
type FileCheck struct {
	FA    *FileAnalysis
	Nodes []ast.Node
	// Build and Check are its build's and its check's errors: CheckTypes,
	// and for a file other than the entry the placement of its `break` and
	// `continue`. EntryChecks are the entry's own checks (its iteration,
	// concurrency and task-lifetime rules) and FrontEnd the errors reported
	// before analysis, both for the program's entry only.
	Build, Check, EntryChecks, FrontEnd []TypeError
}

// Check checks the file with key, which has an interface, against the
// program's interfaces.
func (pi *ProgramInterfaces) Check(key string) *FileCheck {
	sp := pi.sp
	closure := pi.closure(key)
	visible := map[string]bool{key: true}
	for k := range closure {
		visible[k] = true
	}
	relevant := pi.relevantImpls(visible)
	var roots []string
	for k := range relevant {
		roots = append(roots, k)
	}
	sort.Strings(roots)
	// The entry of F's build, when F is not the program's: no declarations,
	// and an import of F only when F has no nodes. Discovery passes over a
	// file with none, and the importing file's build loads it on demand,
	// as in the program's check.
	var entryNodes []ast.Node
	if key != sp.Entry {
		if pi.source(key) == nil {
			entryNodes = []ast.Node{dependencyImport(key)}
		} else {
			roots = append([]string{key}, roots...)
		}
	}

	loader := func(projectRoot string, modulePath []string) ([]ast.Node, error) {
		k := strings.Join(modulePath, "/")
		if IsStdlibKey(k) || len(modulePath) > 0 && modulePath[0] == "std" || filepath.Clean(projectRoot) != filepath.Clean(sp.Root) {
			return sp.Loader(projectRoot, modulePath)
		}
		if _, ok := pi.encoded[k]; !ok {
			// A file the check from source did not read from Source.
			return sp.Loader(projectRoot, modulePath)
		}
		switch {
		case k == key:
			return pi.source(k), nil
		case closure[k]:
			return pi.decode(k), nil
		case relevant[k] != nil:
			return implsOnly(pi.decode(k), relevant[k]), nil
		}
		return nil, errNotInClosure
	}

	// The program's application types declared in what the check reads.
	type decl struct{ origin, name string }
	var apps []decl
	for _, st := range sp.AppTypes {
		apps = append(apps, decl{st.Origin, st.Name})
	}
	in := &buildInputs{
		roots: roots,
		appTypes: func(files map[string]*FileAnalysis) []*StructType {
			var out []*StructType
			for _, app := range apps {
				for k, fa := range files {
					if !visible[k] || fa.Origin != app.origin || fa.ModuleScope == nil {
						continue
					}
					if sym := fa.ModuleScope.Symbols[app.name]; sym != nil {
						if st, ok := sym.Type.(*StructType); ok {
							out = append(out, st)
						}
					}
				}
			}
			return out
		},
		programDiags: func(k string) []TypeError { return pi.diags[k] },
	}

	out := &FileCheck{}
	if key == sp.Entry {
		prog, frontEnd := sp.PrepareEntry(pi.source(key))
		fa, _, _ := buildProjectWithCache(prog, sp.Primitives, sp.Modules, sp.StdlibFAs, sp.Root, sp.EntryPath, key, sp.PlaceEntry, loader, sp.VirtualManifest, in)
		out.FA, out.Nodes = fa, prog
		out.Build = slices.Clone(fa.TypeErrors)
		out.Check = CheckTypes(fa, prog)
		out.EntryChecks = AnalyzeIterSensitivity(fa, prog)
		out.EntryChecks = append(out.EntryChecks, CheckConcurrentScope(fa, prog)...)
		out.EntryChecks = append(out.EntryChecks, CheckTaskLifetime(fa, prog)...)
		out.FrontEnd = frontEnd
		MarkTailCalls(prog)
		return out
	}
	_, siblings, siblingNodes := buildProjectWithCache(entryNodes, sp.Primitives, sp.Modules, sp.StdlibFAs, sp.Root, "", "", false, loader, sp.VirtualManifest, in)
	out.FA, out.Nodes = siblings[key], siblingNodes[key]
	out.Build = slices.Clone(out.FA.TypeErrors)
	out.Check = checkSibling(out.FA, out.Nodes)
	MarkTailCalls(out.Nodes)
	return out
}

// sourceProgram describes full, a program dm checked, for checking its
// files against interfaces: every project file whose text full holds has
// an interface.
func (dm *DocumentManager) sourceProgram(full *CheckedProgram) *SourceProgram {
	dm.mu.RLock()
	primitives, modules, stdlibFAs := dm.primitives, dm.modules, dm.stdlibFAs
	dm.mu.RUnlock()
	manifest, _ := LoadManifest(full.Root)
	externs := dm.syntheticExternsForRoot(full.Root)
	read := func(path string) (string, bool) {
		if in, ok := full.Inputs[path]; ok {
			return in.Text, in.Found
		}
		return dm.readInput(path)
	}
	return &SourceProgram{
		Root:       full.Root,
		Entry:      full.Entry,
		EntryPath:  filepath.Join(full.Root, filepath.FromSlash(full.Entry)+".nomi"),
		PlaceEntry: true,
		Manifest:   manifest,
		Files:      full.Files,
		Nodes:      full.Nodes,
		Source: func(key string) ([]ast.Node, bool) {
			text, ok := full.Texts[key]
			if !ok {
				return nil, false
			}
			nodes := parseFile(text).nodes
			expand := func(nodes []ast.Node) []ast.Node {
				return ExpandDeclarations(nodes, dm.expansionSite(full.Root, key, manifest, read))
			}
			if key == full.Entry {
				nodes = expand(nodes)
				path := filepath.Join(full.Root, filepath.FromSlash(key)+".nomi")
				if injected, err := syntheticextern.Inject(nodes, externs, isFFIEntryPath(path)); err == nil {
					nodes = injected
				}
				return nodes, true
			}
			if injected, err := syntheticextern.Inject(nodes, externs, false); err == nil {
				nodes = injected
			}
			return expand(nodes), true
		},
		PrepareEntry: func(nodes []ast.Node) ([]ast.Node, []TypeError) {
			nodes, lowerErrs := LowerDerives(nodes)
			testNameErrs := CheckDuplicateTestNames(nodes)
			prog, _ := SynthesizeDerives(nodes)
			return SynthesizeUniversalDebug(prog), append(lowerErrs, testNameErrs...)
		},
		Loader:     dm.makeLoader(),
		Primitives: primitives,
		Modules:    modules,
		StdlibFAs:  stdlibFAs,
		AppTypes:   full.Files[full.Entry].Program().AppTypes,
	}
}

// CheckFromInterfacesForTest checks each project file of full, a program
// dm checked, against the interfaces of the program's files (extracted,
// written and read back), and answers the program made of those checks:
// each file's analysis, nodes and own diagnostics from its check against
// interfaces, and the program's diagnostics, which no one file's check
// makes, from full. A check against interfaces is right when the answer
// dumps as full does (FuzzCheckFromInterfacesMatchesFull).
func (dm *DocumentManager) CheckFromInterfacesForTest(full *CheckedProgram) *CheckedProgram {
	dm.lockBuild(true)
	defer dm.analyzeMu.Unlock()
	pi := NewProgramInterfaces(dm.sourceProgram(full))
	files := map[string]*FileCheck{}
	for _, key := range pi.Keys() {
		files[key] = pi.Check(key)
	}
	return full.withFiles(files)
}

// withFiles answers p with the files' analyses, nodes and own diagnostics
// replaced by those in files, and its program's diagnostics and facts as p
// holds them.
func (p *CheckedProgram) withFiles(files map[string]*FileCheck) *CheckedProgram {
	out := &CheckedProgram{
		Root: p.Root, Entry: p.Entry,
		Texts:     p.Texts,
		Files:     map[string]*FileAnalysis{},
		Nodes:     map[string][]ast.Node{},
		Syntax:    p.Syntax,
		Inputs:    p.Inputs,
		factsFrom: p,
	}
	for key, fa := range p.Files {
		out.Files[key], out.Nodes[key] = fa, p.Nodes[key]
		if f := files[key]; f != nil {
			out.Files[key], out.Nodes[key] = f.FA, f.Nodes
		}
	}
	c := p.checks
	local := func(key string) (build, check, entryChecks, frontEnd []TypeError) {
		if f := files[key]; f != nil {
			return f.Build, f.Check, f.EntryChecks, f.FrontEnd
		}
		if key == p.Entry {
			return c.build[key], c.check[key], c.entryChecks, c.frontEnd
		}
		return c.build[key], c.check[key], nil, nil
	}
	out.Errors = c.errorsWith(p, local)
	return out
}
