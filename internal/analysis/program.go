package analysis

import (
	"slices"
	"sort"
	"strings"
	"sync"
	"sync/atomic"

	"github.com/nomi-language/nomi/internal/ast"
)

// Program is what one build knows about the whole program rather than about
// one file: the impl index, the impl-method tables of the build's own files,
// the `once` table, the entry boots and application types, and the stdlib's
// module scopes. Every file a build analyzes holds a pointer to the same
// Program (FileAnalysis.Program).
//
// A build hands its files their Program only once the Program is complete,
// every identity pass and impl type-argument template included, so before any
// CheckTypes runs. Nothing writes a Program's fields or maps after that. The
// passes inside a build that need part of it earlier (the builder, BuildTypes,
// the boot signature check) are given what they read as arguments.
//
// The one part that changes after that is Onces' inference state, and only
// in the phase the program's first CheckTypes runs before it checks
// anything: every unannotated `once` gets its type there, in a fixed order,
// and the table is read-only from then on. See OnceTable.
type Program struct {
	// ImplIndex is the impl index of every file the program reaches, the
	// stdlib's included. Nil for a file analyzed on its own with no stdlib
	// index attached.
	ImplIndex *ProjectImplIndex

	implTables

	// Onces is the program's module-level `once` bindings.
	Onces *OnceTable

	// ScopedFunctionFiles maps every function of the build's own files to
	// the analysis of the file that declares it, and BootFunctions holds
	// every entry boot (a top-level `fn boot` in a file that defines
	// `fn main`), so the application-field root check can follow calls
	// across files (app_fields.go). AppTypes are the structs those boots
	// return: `T.field` is an application-field read exactly when T is one
	// of them.
	ScopedFunctionFiles map[*ast.FuncDef]*FileAnalysis
	BootFunctions       map[*ast.FuncDef]bool
	AppTypes            []*StructType

	// Errors are the build's diagnostics about the program as a whole
	// rather than about one of its files: duplicate impls and impls that
	// break the orphan rule, each positioned at an impl. The front end
	// reports them with the entry's diagnostics, right after the entry's
	// build-phase errors.
	Errors []TypeError
	// programErrors works Errors out again from the program's declarations
	// as they are now; nil for a program no project build made.
	programErrors func() []TypeError
	// revision counts the rechecks that rewrote the program in place
	// (FileAnalysis.Revision).
	revision int
	// sources, set on a program built against other files' interfaces
	// (stored_program.go), answers those files' declarations as their
	// sources have them (DeclarationSource).
	sources *declarationSources
	// bootGraph is the boot-only check's graph of the program's functions
	// and the summaries it was built from, kept until one changes
	// (programBootGraph). The check fills it on first use, under bootMu.
	bootGraph *bootGraphCache
	// onceGraph is the once-cycle check's graph of the program's `once`
	// bindings and functions and the summaries it was built from, kept
	// until one changes (programOnceGraph). The check fills it on first
	// use, under onceMu.
	onceGraph *onceGraphCache

	// ContextType is the canonical std/context.Context identity.
	ContextType Type
	// Packages is the package index the program's files were built with
	// (Project.PackageIndex): which package each key name is and whether a
	// fetch supplied it. Empty for a program built with no package graph.
	Packages PackageIndex
	// StdlibModuleScopes maps each stdlib module's short name ("iter",
	// "maps", ...) to its defining module Scope. Stdlib symbols carry no
	// SourceFile, so this is how a pass finds the scope that defines a
	// stdlib symbol (the iter-sensitivity pass, derive synthesis, the IR
	// builder).
	StdlibModuleScopes map[string]*Scope

	// files is every file the program reaches, the stdlib's analyses
	// included, in module-key order: the files whose own facts the
	// program-wide reductions fold. filesByKey holds them by module key.
	files      []*FileAnalysis
	filesByKey map[string]*FileAnalysis
	// editedStd is the shared stdlib's analysis of the std module the
	// program checks from edited text (AttachEditedStdlibImpls), which
	// files holds in its place. The stdlib's scopes still name that
	// analysis's declarations (an attached test's `import std::hex` in
	// std/hex), so a call's record may name one (reachedFiles).
	editedStd []*FileAnalysis

	// unindexedImpls is the union of the Impls of the program's files that
	// ImplIndex does not fold: a project build's modules a function body's
	// import loaded after the index was built, and a file analyzed on its own
	// with the user modules its imports loaded. A file holds only its own
	// impls, so this is how such a file sees another's.
	unindexedImpls map[string]map[string]bool
	// unindexedOrigins is those files' Origins. ImplIndex holds none of
	// their impls, so where they write an impl of an interface's name for
	// a type of the name, its identity entries cannot say whether a type
	// they declare supplies it, and the bare-name answer stands
	// (suppliesReceiver, unindexedFiles).
	unindexedOrigins map[string]bool

	// results holds what the checks that run once every file is checked
	// decide about the program, and only that: no file's analysis records
	// it. Those checks write it; nothing else does.
	results *programResults

	// demands is FinalizeCoherence's cache of what each file demands and
	// the diagnostics the demands draw, which it keeps up to date as files'
	// bodies are rebuilt (programDemands), and entryDemands the language
	// server's for its entry document (Program.entryCoherence). implUses
	// is CheckImplImports' kept the same way (checkImplImportsKept).
	// demandsMu guards the three.
	demandsMu    sync.Mutex
	demands      *programDemands
	entryDemands *programDemands
	implUses     *keptImplUses

	// stdBase is the stdlib's share of the program's facts when the program
	// takes it from a base rather than from its stdlib files (StdBase): its
	// ImplIndex holds every impl of the base's files, and the checks that
	// fold every file's facts after checking (MissingImpls,
	// CheckImplImports) take the base's files' part from it.
	stdBase *StdBase

	// formsBase is set on the stdlib's own programs only: the base its files
	// form (BuildStdBase), which a build given those files takes. A stdlib
	// built a module at a time sets it again for each larger stdlib, while
	// other goroutines may be reading it.
	formsBase atomic.Pointer[StdBase]
}

// programResults are the program-wide decisions made after every file is
// checked.
type programResults struct {
	// implImportsUnused holds each whole-file import CheckImplImports
	// settled, and whether the program uses none of its file's impl blocks.
	implImportsUnused map[*ImplImport]bool
}

// newProgramResults answers an empty set of results.
func newProgramResults() *programResults {
	return &programResults{implImportsUnused: map[*ImplImport]bool{}}
}

// settleImplImport records CheckImplImports' decision on ii.
func (p *Program) settleImplImport(ii *ImplImport, unused bool) {
	if p.results == nil {
		return
	}
	p.results.implImportsUnused[ii] = unused
}

// ImplImportUnused reports whether CheckImplImports found that the program
// uses none of the impl blocks of the file ii imports. An import it has not
// settled counts as used.
func (p *Program) ImplImportUnused(ii *ImplImport) bool {
	return p.results != nil && p.results.implImportsUnused[ii]
}

// originsOf answers the set of files' Origins, or nil when none has one.
func originsOf(files []*FileAnalysis) map[string]bool {
	var out map[string]bool
	for _, fa := range files {
		if fa.Origin == OriginUnresolved {
			continue
		}
		if out == nil {
			out = make(map[string]bool, len(files))
		}
		out[fa.Origin] = true
	}
	return out
}

// unionImpls answers the union of files' own Impls, or nil when they have
// none.
func unionImpls(files []*FileAnalysis) map[string]map[string]bool {
	var out map[string]map[string]bool
	for _, fa := range files {
		for typeName, ifaces := range fa.Impls {
			if out == nil {
				out = make(map[string]map[string]bool)
			}
			if out[typeName] == nil {
				out[typeName] = make(map[string]bool, len(ifaces))
			}
			for iface := range ifaces {
				out[typeName][iface] = true
			}
		}
	}
	return out
}

// HasImpl reports whether an impl fa can see supplies (typeName, iface), by
// bare name: one fa declares, one the program's impl index holds, or one of
// a file of the program the index does not fold.
func (fa *FileAnalysis) HasImpl(typeName, iface string) bool {
	if fa == nil {
		return false
	}
	if fa.Impls[typeName][iface] {
		return true
	}
	p := fa.Program()
	return (p.ImplIndex != nil && p.ImplIndex.Impls[typeName][iface]) || p.unindexedImpls[typeName][iface]
}

// ImplementedInterfaces answers, sorted, the names of the interfaces t
// implements by its own declaration (interfacesImplementedBy): a type does
// not list what a same-named type of another module implements. A t with
// no declaring origin (a built-in primitive, a list) keeps the bare-name
// answer.
func (fa *FileAnalysis) ImplementedInterfaces(t Type) []string {
	if fa == nil {
		return nil
	}
	t = resolveTypeVar(t)
	origin, ok := nominalOrigin(t)
	if !ok {
		origin = OriginUnresolved
	}
	seen := map[string]bool{}
	var out []string
	for _, id := range fa.interfacesImplementedBy(TypeOwnerName(t), origin) {
		if !seen[id.Name] {
			seen[id.Name] = true
			out = append(out, id.Name)
		}
	}
	return out
}

// interfacesImplementedBy returns every interface `typeName` impl,
// per-file union project-wide, each by its identity: the impls of a name
// for a receiver name the declarations IfaceOriginByPair records, so a
// type with `impl a.Show` and `impl b.Show` implements two interfaces.
// There is NO requirement that the checking file's type registry can
// resolve the interface.
//
// That is the whole difference from interfacesDeclaringMethod, which
// filters this list, and it exists because the registry requirement is a
// false negative rather than a filter: an interface declared in a sibling
// file the current file never imported is absent from the checker's
// registry while its impl IS in the project index. Callers that need the
// interface's own contract read it by its identity (implementedInterface);
// fromFragmentsRival needs only the (interface, receiver, method) triple,
// which resolveConcreteImpl answers off the same index.
//
// origin is the receiver's declaring origin. An interface counts only when
// the receiver supplies it by its own declaration (suppliesOrigin), so a
// program's `type Shout` does not implement what another file's `Shout`
// does. OriginUnresolved keeps the bare-name answer.
func (fa *FileAnalysis) interfacesImplementedBy(typeName, origin string) []ifaceIdentity {
	if fa == nil || typeName == "" {
		return nil
	}
	p := fa.Program()
	seen := map[ifaceIdentity]bool{}
	var out []ifaceIdentity
	for _, ifaces := range fa.implsOf(typeName) {
		for iface := range ifaces {
			for _, ifaceOrigin := range p.ImplIndex.implIfaceOrigins(typeName, iface) {
				id := ifaceIdentity{Origin: ifaceOrigin, Name: iface}
				if seen[id] {
					continue
				}
				seen[id] = true
				if p.ImplIndex.suppliesOrigin(origin, typeName, ifaceOrigin, iface, p.unindexed()) {
					out = append(out, id)
				}
			}
		}
	}
	sortIfaceIdentities(out)
	return out
}

// implsOf answers the impl tables HasImpl reads, each narrowed to typeName.
func (fa *FileAnalysis) implsOf(typeName string) []map[string]bool {
	p := fa.Program()
	out := []map[string]bool{fa.Impls[typeName]}
	if p.ImplIndex != nil {
		out = append(out, p.ImplIndex.Impls[typeName])
	}
	return append(out, p.unindexedImpls[typeName])
}

// ProgramHolds reports whether other is one of the files of fa's program:
// one fa's build built or was handed, whose impls its index holds.
func (fa *FileAnalysis) ProgramHolds(other *FileAnalysis) bool {
	return other != nil && slices.Contains(fa.Program().Files(), other)
}

// setFiles records byKey as the program's files.
func (p *Program) setFiles(byKey map[string]*FileAnalysis) {
	p.filesByKey = byKey
	p.files = filesInKeyOrder(byKey)
	p.forgetStdFuncs()
}

// File answers the analysis of the program's file with module key key ("std/iter",
// "shapes"), or nil.
func (p *Program) File(key string) *FileAnalysis {
	return p.filesByKey[key]
}

// entryOrigin is the Origin of the program's entry: its module key, or
// OriginEntry when the build was given none.
func (p *Program) entryOrigin() string {
	return entryOriginOf(p.filesByKey)
}

// entryOriginOf is the Origin of the entry among a build's files by key,
// which holds the entry under "".
func entryOriginOf(filesByKey map[string]*FileAnalysis) string {
	if entry := filesByKey[""]; entry != nil {
		return entry.Origin
	}
	return OriginEntry
}

// Files answers every file the program reaches, the stdlib's included, in
// module-key order.
func (p *Program) Files() []*FileAnalysis {
	return p.files
}

// reachedFiles is every file whose declarations the program's records
// may name: its files, and the shared analysis of a std module it checks
// from edited text (editedStd).
func (p *Program) reachedFiles() []*FileAnalysis {
	if len(p.editedStd) == 0 {
		return p.files
	}
	return append(slices.Clip(p.files), p.editedStd...)
}

// implTables are the impl-method tables of a build's own files.
//
// IfaceMethodImpls indexes every `impl Iface for T { fn method(...) }` method:
// interface name → method name → the impl FuncDefs. Unlike
// ProjectImplIndex.IfaceMethodImpls it holds no shared stdlib file's impls,
// except in the stdlib's own build. IfaceMethodImplFiles maps each of those
// FuncDefs to the module key of its file ("foo", "sub/log"; "" for the
// entry), which the LSP's `textDocument/implementation` turns back into a
// path.
//
// ImplBlockReceiver and ImplBlockInterfaceKey give each impl-block item
// FuncDef the receiver base name and interface key from its block header. A
// file analyzed on its own holds its own maps here
// (FileAnalysis.ImplBlockReceiver).
//
// The Extern maps are the `host fn` parallels, for go-to-definition and hover
// on an extern interface impl.
type implTables struct {
	IfaceMethodImpls            map[string]map[string][]*ast.FuncDef
	IfaceMethodImplFiles        map[*ast.FuncDef]string
	ImplBlockReceiver           map[*ast.FuncDef]string
	ImplBlockInterfaceKey       map[*ast.FuncDef]string
	IfaceMethodImplExterns      map[string]map[string][]*ast.ExternFunc
	IfaceMethodImplExternFiles  map[*ast.ExternFunc]string
	ImplBlockInterfaceKeyExtern map[*ast.ExternFunc]string
}

// fileImplTables are the tables of one file's own impl blocks, as the
// builder recorded them.
func fileImplTables(fa *FileAnalysis) implTables {
	return implTables{
		ImplBlockReceiver:           fa.ImplBlockReceiver,
		ImplBlockInterfaceKey:       fa.ImplBlockInterfaceKey,
		ImplBlockInterfaceKeyExtern: fa.ImplBlockInterfaceKeyExtern,
	}
}

// noProgram is the Program of an analysis that was given none: every field
// is empty. It is never written.
var noProgram = &Program{}

// Program answers the program fa belongs to, or an empty one when fa was
// given none.
func (fa *FileAnalysis) Program() *Program {
	if fa == nil || fa.program == nil {
		return noProgram
	}
	return fa.program
}

// standaloneProgram is the Program of a file analyzed on its own: its own
// impl-block tables and `once` bindings, the stdlib it was built against, and
// impls (nil, or an index over the stdlib). Its files are fa and the modules
// its build loaded (loaded, by module key).
func standaloneProgram(fa *FileAnalysis, nodes []ast.Node, impls *ProjectImplIndex, stdlibScopes map[string]*Scope, contextType Type, loaded map[string]*FileAnalysis) *Program {
	onces := NewOnceTable()
	onces.Index(fa, nodes)
	onces.IndexDefaults(fa, nodes)
	files := map[string]*FileAnalysis{"": fa}
	users := []*FileAnalysis{fa}
	for key, file := range loaded {
		if file != fa {
			files[key] = file
			if !IsStdlibKey(key) {
				users = append(users, file)
			}
		}
	}
	p := &Program{
		ImplIndex:          impls,
		implTables:         fileImplTables(fa),
		Onces:              onces,
		ContextType:        contextType,
		StdlibModuleScopes: stdlibScopes,
		// The user modules' impls. The stdlib's are not among them: an
		// index over the stdlib, when one is attached, holds those.
		unindexedImpls:   unionImpls(users),
		unindexedOrigins: originsOf(users),
		results:          newProgramResults(),
	}
	p.setFiles(files)
	return p
}

// filesInKeyOrder answers the distinct analyses of byKey in module-key order.
func filesInKeyOrder(byKey map[string]*FileAnalysis) []*FileAnalysis {
	keys := make([]string, 0, len(byKey))
	for key := range byKey {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	out := make([]*FileAnalysis, 0, len(keys))
	seen := make(map[*FileAnalysis]bool, len(keys))
	for _, key := range keys {
		if file := byKey[key]; file != nil && !seen[file] {
			seen[file] = true
			out = append(out, file)
		}
	}
	return out
}

// implTablesOf answers the impl-method tables fa's impls are listed in: own
// for a file of the build being assembled (owned), fa's Program's for a file
// another build analyzed, and fa's own impl blocks' for a file with no
// Program.
func implTablesOf(fa *FileAnalysis, own *implTables, owned map[*FileAnalysis]bool) *implTables {
	if owned[fa] && own != nil {
		return own
	}
	if fa.program != nil {
		return &fa.program.implTables
	}
	tables := fileImplTables(fa)
	return &tables
}

// unimportedInterface finds the declaration of iface, an interface an impl
// for typeName implements, when fa need not name the interface, and answers
// it with the file whose scope names it. method, when not "", is a function
// the declaration must declare. The impl's written functions say where the
// interface was declared: a `fn`'s ImplIfaceOrigin, or a `host fn`'s home
// file, which names it. The impl's receiver must be typeName's declaration
// as fa reads it (sameReceiver). An impl that writes no function at all
// leaves no such record, and its interface is then not found here.
func (fa *FileAnalysis) unimportedInterface(typeName, iface, method string) (*InterfaceType, *FileAnalysis) {
	if fa == nil {
		return nil, nil
	}
	p := fa.Program()
	idx := p.ImplIndex
	if idx == nil {
		return nil, nil
	}
	entry := p.entryOrigin()
	caller := qualifyReceiver(fa, typeName, nil, entry)
	tried := map[string]bool{}
	declaredIn := func(origin string) (*InterfaceType, *FileAnalysis) {
		if origin == "" || origin == OriginUnresolved || tried[origin] {
			return nil, nil
		}
		tried[origin] = true
		home := p.File(origin)
		if home == nil && origin == entry {
			home = p.File("")
		}
		it := lookupInterfaceType(home, nil, iface)
		if it == nil || (method != "" && interfaceMethodFuncType(it, method) == nil) {
			return nil, nil
		}
		return it, home
	}
	for _, m := range sortedKeys(idx.IfaceMethodImpls[iface]) {
		for _, fn := range idx.IfaceMethodImpls[iface][m] {
			if fn == nil || idx.ReceiverOf(fn) != typeName || !fa.sameReceiver(typeName, caller, idx.QualifiedReceiver[fn]) {
				continue
			}
			if it, home := declaredIn(idx.ImplIfaceOrigin[fn]); it != nil {
				return it, home
			}
		}
	}
	// An impl whose written functions are all `host fn`s (std's `impl
	// Comparable for Int`), which ImplIfaceOrigin does not record.
	homes := map[string]bool{}
	for _, m := range sortedKeys(idx.IfaceMethodImplExterns[iface]) {
		for _, ext := range idx.IfaceMethodImplExterns[iface][m] {
			if ext == nil || idx.ImplBlockReceiverExtern[ext] != typeName {
				continue
			}
			key := idx.ImplExternFiles[ext]
			if homes[key] {
				continue
			}
			homes[key] = true
			home := p.File(key)
			if home == nil || !fa.sameReceiver(typeName, caller, qualifyReceiver(home, typeName, nil, entry)) {
				continue
			}
			if it, decl := declaredIn(declaringOriginOfInterface(home, iface)); it != nil {
				return it, decl
			}
		}
	}
	return nil, nil
}

// sameReceiver reports whether an impl whose receiver its home file
// qualifies as impl is for typeName as fa qualifies it, caller. A built-in
// type is one type wherever it is named, and a file that imports it may
// leave it unqualified, so it matches its declaring module's qualified
// spelling. An impl with no qualified receiver recorded matches by name.
func (fa *FileAnalysis) sameReceiver(typeName, caller, impl string) bool {
	if impl == "" || impl == caller {
		return true
	}
	if caller != typeName || fa.ModuleScope == nil {
		return false
	}
	sym := fa.ModuleScope.Lookup(typeNameHead(typeName))
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym == nil {
		return false
	}
	_, builtin := sym.Type.(*PrimitiveType)
	return builtin && strings.HasSuffix(impl, receiverOriginSep+typeName)
}

// TypeDefaultFunctions answers the default functions typeName inherits from
// the interfaces it implements, by name, each the interface's own function:
// what `Type.name(...)` reaches when the type's impl leaves the default
// unwritten (spec §12 *Item kinds*). The interface need not be
// one fa names. A name two of its interfaces declare is left out, since
// `Type.name` is then ambiguous. A default the type's impl overrides is
// answered too; the type's own function, from its type-method tables, is
// laid over it by the caller.
func (fa *FileAnalysis) TypeDefaultFunctions(typeName string) map[string]*Symbol {
	out := map[string]*Symbol{}
	if fa == nil {
		return out
	}
	seen := map[string]bool{}
	declared := map[string]int{}
	for _, ifaces := range fa.implsOf(typeName) {
		for iface := range ifaces {
			if seen[iface] {
				continue
			}
			seen[iface] = true
			it, home := lookupInterfaceType(fa, nil, iface), fa
			if it == nil {
				it, home = fa.unimportedInterface(typeName, iface, "")
			}
			if it == nil {
				continue
			}
			for _, m := range it.Methods {
				declared[m.Name]++
				if !m.HasDefault {
					continue
				}
				if sym := interfaceMemberIn(home, iface, m.Name); sym != nil {
					out[m.Name] = sym
				}
			}
		}
	}
	for name := range out {
		if declared[name] > 1 {
			delete(out, name)
		}
	}
	return out
}
