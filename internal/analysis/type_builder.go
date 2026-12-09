package analysis

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// declaredOrigin is the nominal-identity Origin stamped on every type a
// file declares. See analysis/nominal_identity.go.
func declaredOrigin(fa *FileAnalysis) string {
	if fa == nil {
		return OriginUnresolved
	}
	return fa.Origin
}

// BuildTypeShells pre-populates each top-level type declaration's symbol
// with a shell Type pointer (empty StructType/EnumType/etc., a final
// InterfaceType/ExternType). Other files' BuildTypes calls — running
// after this for ALL files in the project — can then look up the
// imported type's symbol via the Resolved chain and find a usable
// pointer in `.Type` rather than nil.
//
// Without this pre-pass, file order in BuildProject's Sweep C
// determines whether an imported type's `.Type` is set when its
// importer's BuildTypes runs Pass 2 (resolveTypeExpr), which silently
// drops fields whose annotation can't resolve. A struct field
// `logger: Logger` in environment.nomi disappears from the StructType if
// log.nomi's BuildTypes hasn't yet run when environment.nomi's does — and
// the missing field only surfaces when active app field validation consults
// the struct's Fields.
//
// Idempotent: calling BuildTypeShells twice for the same file leaves
// the same shell pointers in place. BuildTypes consults the shells via
// fa.ModuleScope (its existing import-symbol loop) and reuses the
// same pointers.
func BuildTypeShells(fa *FileAnalysis, nodes []ast.Node) {
	for _, node := range nodes {
		buildTypeShellInScope(fa, fa.ModuleScope, node)
	}
}

// typeDeclSymbol returns the symbol a type declaration defined, found by
// the declaration's own position, and whether that symbol is what `name`
// means in `scope`.
//
// The two can differ. A declaration of a prelude name (`enum Ordering` in a
// user file) is reported by checkReservedTypeName, and the prelude's
// synthesized import then takes the module-scope slot
// (importMayTakeScopeSlot lets a synthesized import land last). Looking the
// declaration up by NAME therefore returns the prelude's import symbol, and
// writing the declaration's type onto it made one name mean two
// declarations: a type annotation resolved through the registry to the
// local enum, while `Ordering.Equal` resolved through the scope to
// std/comparable's. So a declaration's type goes on the declaration's own
// symbol, and it is registered under its name only when that symbol owns
// the name. Everything that resolves the name then goes through the scope
// slot, which is the one lookup.
func typeDeclSymbol(fa *FileAnalysis, scope *Scope, name string, line, col int) (*Symbol, bool) {
	if fa != nil {
		if sym := fa.Definitions[Pos{Line: line, Col: col}]; sym != nil && sym.Name == name {
			return sym, scope == nil || scope.Lookup(name) == sym
		}
	}
	if scope == nil {
		return nil, false
	}
	sym := scope.Lookup(name)
	return sym, sym != nil
}

// isAutoSynthImplFor reports whether n is a universal Debug impl the
// compiler synthesized (every item AutoSynth) for a receiver named in names.
func isAutoSynthImplFor(n *ast.ImplBlock, names map[string]bool) bool {
	if len(names) == 0 || !IsSynthesizedLine(n.Line) || !names[TypeExprBaseName(n.Receiver)] {
		return false
	}
	fns := implBlockFuncDefs(n)
	if len(fns) == 0 {
		return false
	}
	for _, fn := range fns {
		if !fn.AutoSynth {
			return false
		}
	}
	return true
}

// ownRegistry is the registry Pass 2 builds a top-level declaration against.
// For a declaration that owns its name it is the file's registry. For one
// that does not (typeDeclSymbol), the file's registry maps the name to the
// declaration that owns it, often std's own type, and the per-declaration
// builders look their type up by name and fill it in; so such a declaration
// is built against a child registry that maps its name to its own type, and
// whatever it registers stays there.
func ownRegistry(fa *FileAnalysis, reg *TypeRegistry, name string, line, col int) *TypeRegistry {
	sym, owns := typeDeclSymbol(fa, fa.ModuleScope, name, line, col)
	if sym == nil || owns {
		return reg
	}
	child := NewChildTypeRegistry(reg)
	if sym.Type != nil {
		child.Register(name, sym.Type)
	}
	return child
}

func buildTypeShellInScope(fa *FileAnalysis, scope *Scope, node ast.Node) {
	if scope == nil || node == nil {
		return
	}
	switch n := node.(type) {
	case *ast.StructDef:
		if sym, _ := typeDeclSymbol(fa, scope, n.Name, n.Line, n.Col); sym != nil && sym.Type == nil {
			sym.Type = &StructType{
				Origin:           declaredOrigin(fa),
				Name:             n.Name,
				Opaque:           sym.Opaque,
				OwningSourceFile: sym.SourceFile,
				Rule:             RuleText(n.Rule),
				unbuilt:          newUnbuilt(n.TypeParams),
			}
		}
	case *ast.EnumDef:
		if sym, _ := typeDeclSymbol(fa, scope, n.Name, n.Line, n.Col); sym != nil && sym.Type == nil {
			sym.Type = &EnumType{
				Origin:           declaredOrigin(fa),
				Name:             n.Name,
				Opaque:           sym.Opaque,
				OwningSourceFile: sym.SourceFile,
				unbuilt:          newUnbuilt(n.TypeParams),
			}
		}
	case *ast.TypeDef:
		if sym, _ := typeDeclSymbol(fa, scope, n.Name, n.Line, n.Col); sym != nil && sym.Type == nil {
			sym.Type = &DistinctType{
				Origin:           declaredOrigin(fa),
				Name:             n.Name,
				Opaque:           sym.Opaque,
				OwningSourceFile: sym.SourceFile,
				Rule:             RuleText(n.Rule),
				Subtype:          n.Subtype,
				unbuilt:          newUnbuilt(n.TypeParams),
			}
		}
	case *ast.InterfaceDef:
		if sym, _ := typeDeclSymbol(fa, scope, n.Name, n.Line, n.Col); sym != nil && sym.Type == nil {
			sym.Type = &InterfaceType{
				Origin:     declaredOrigin(fa),
				Name:       n.Name,
				TypeParams: typeParamNames(n.TypeParams),
				unbuilt:    newUnbuilt(n.TypeParams),
			}
		}
	case *ast.ExternType:
		if sym, _ := typeDeclSymbol(fa, scope, n.Name, n.Line, n.Col); sym != nil && sym.Type == nil {
			sym.Type = buildExternTypeShell(fa, n)
		}
	}
}

// buildExternTypeShell builds the Type carried on an `host type ...`
// declaration's symbol. The non-generic case is a PrimitiveType: the
// built-in singleton for a built-in name, otherwise one identified by
// (Origin, Name). The generic case (`host type Task<T>`, `host type Channel<T>`)
// produces a DistinctType shell carrying the type-param scaffolding so
// downstream annotation sites (`task: Task<T>`, `ch: Channel<Int>`) get
// instantiated forms that participate in generic-call unification.
//
// The shared TypeParam_ pointers (one per declared param) are reused
// across the declaration and every use site: ResolveTypeExpr's
// GenericType branch clones the shell with TypeArgs populated, and
// extern-fn parameter / return resolution sees the same TypeParam_
// pointer for `T` in both the declaration's annotation and the func's
// inferred params — without that shared identity, unification at the
// call site couldn't bind T (the two T's would be different unification
// variables).
//
// # ORIGIN
//
// The generic case is stamped with the declaring file's Origin, like every
// other arm of buildTypeShellInScope. Without it `pub host type Sender<T>`
// and `pub host type Task<T>` would carry OriginUnresolved, which
// sameNominalIdentity treats as matching ANY origin, so two unrelated modules'
// same-named generic host types would be one type to the checker. The Origin
// is also what lets internal/irbuild key a std generic host type on the
// (Origin, Name) rule every other std type family uses.
//
// The non-generic case is stamped too, unless the name is a built-in:
// `pub host type Bytes` resolves to the analyzer's `primitiveTypes` singleton,
// which is one object process-wide and needs no Origin. Any other name gets a
// PrimitiveType of its own carrying the Origin, so a second analysis of the
// same declaration (a stdlib module re-checked from source, an LSP rebuild)
// produces the same type rather than a stranger with the same name.
func buildExternTypeShell(fa *FileAnalysis, n *ast.ExternType) Type {
	if len(n.TypeParams) == 0 {
		if pt, ok := primitiveTypes[n.Name]; ok {
			return pt
		}
		return &PrimitiveType{Name_: n.Name, Origin: declaredOrigin(fa)}
	}
	params := make([]string, len(n.TypeParams))
	defs := make([]*TypeParam_, len(n.TypeParams))
	for i, tp := range n.TypeParams {
		params[i] = tp.Name
		defs[i] = &TypeParam_{Name_: tp.Name}
	}
	return &DistinctType{
		Origin:        declaredOrigin(fa),
		Name:          n.Name,
		Opaque:        true,
		TypeParams:    params,
		TypeParamDefs: defs,
	}
}

// BuildTypes resolves type annotations and attaches types to symbols.
// It runs two passes:
//  1. Register all user-defined type names so they can reference each other.
//  2. Resolve type details and attach to symbols.
func BuildTypes(fa *FileAnalysis, nodes []ast.Node) []TypeError {
	ft := startFileTyping(fa, nodes, nil)
	ft.typeDeclarations()
	ft.typeSignatures()
	declErrs, bodyErrs := ft.finish()
	recordImplTypeArgs(fa, ft.reg, nodes)
	return append(declErrs, bodyErrs...)
}

// fileTyping is BuildTypes over one file in steps, so a project build can
// take every file through one step before any file takes the next: what a
// later step reads of a declaration may be declared in another file. In
// order: startFileTyping (pass 1), typeDeclarations and typeSignatures
// (pass 2), finish (pass 2b), and recordImplTypeArgs (pass 3). The impl
// type-argument pass appends its own errors to fa.TypeErrors; finish
// answers the rest in two halves, those about the file's declarations and
// those about what its bodies declare (buildBodyTypes). When fa is kept
// (keepDecls), the work on declarations is recorded (typingDecls), and so
// is the registry the bodies are typed with.
type fileTyping struct {
	fa    *FileAnalysis
	nodes []ast.Node
	// reg is the registry the file is typed with, which every step reads.
	reg   *TypeRegistry
	decls *declTyping
}

// startFileTyping is BuildTypes' pass 1 over fa: the registry of the
// file's own types and the ones it sees. A project build passes aliases,
// which builds another file's typealias on demand and to which the file's
// own aliases are added; BuildTypes over one file passes nil.
func startFileTyping(fa *FileAnalysis, nodes []ast.Node, aliases *projectAliases) *fileTyping {
	reg := NewTypeRegistry()
	reg.suggest = fa.scopeNames(true)

	// Pre-populate registry with types from parent scopes (e.g. primitives types
	// like Result, Option) so that modules can reference them. The
	// parent scope is the prelude's ModuleScope when this is a user file —
	// most type symbols there are import aliases (Resolved → real type), so
	// follow the Resolved chain when checking for a type.
	if parent := fa.ModuleScope.Parent; parent != nil {
		for _, sym := range parent.Symbols {
			// File-local imports resolve through this project's declaration
			// graph. A preloaded prelude may hold a separate host-type instance.
			if fa.ModuleScope.Symbols[sym.Name] != nil {
				continue
			}
			real := sym
			if real.Resolved != nil {
				real = real.Resolved
			}
			if real.Type != nil && (real.Kind == SymbolType || real.Kind == SymbolEnum || real.Kind == SymbolStruct || real.Kind == SymbolTypeAlias || real.Kind == SymbolInterface) {
				reg.Register(sym.Name, real.Type)
			}
		}
	}

	// Pass 1: register user-defined type names. If BuildTypeShells has
	// already attached a shell pointer to the symbol, reuse it so other
	// files' BuildTypes runs (which copied that pointer into their own
	// registries via the imports loop) share the same instance — Pass 2
	// will mutate Fields/Methods on this same pointer.
	//
	// The type goes on the declaration's own symbol, and the name is
	// registered only when that symbol owns the name in module scope
	// (typeDeclSymbol). A declaration that lost its slot — a prelude name,
	// already reported as reserved — keeps a type for its own hover and
	// members, and the name resolves to whatever the scope says it means,
	// in a type annotation exactly as in an expression.
	//
	// unnamed holds the declarations whose name belongs to something else in
	// this file. Pass 2 builds each against a registry of its own, and skips
	// the Debug impl synthesized for it.
	var unnamed map[string]bool
	for _, node := range nodes {
		var name string
		var line, col int
		var shell func(sym *Symbol) Type
		switch n := node.(type) {
		case *ast.StructDef:
			name, line, col = n.Name, n.Line, n.Col
			shell = func(sym *Symbol) Type {
				st := &StructType{Origin: declaredOrigin(fa), Name: n.Name, Rule: RuleText(n.Rule), unbuilt: newUnbuilt(n.TypeParams)}
				if sym != nil {
					st.Opaque, st.OwningSourceFile = sym.Opaque, sym.SourceFile
				}
				return st
			}
		case *ast.EnumDef:
			name, line, col = n.Name, n.Line, n.Col
			shell = func(sym *Symbol) Type {
				et := &EnumType{Origin: declaredOrigin(fa), Name: n.Name, unbuilt: newUnbuilt(n.TypeParams)}
				if sym != nil {
					et.Opaque, et.OwningSourceFile = sym.Opaque, sym.SourceFile
				}
				return et
			}
		case *ast.TypeDef:
			name, line, col = n.Name, n.Line, n.Col
			shell = func(sym *Symbol) Type {
				dt := &DistinctType{Origin: declaredOrigin(fa), Name: n.Name, Rule: RuleText(n.Rule), Subtype: n.Subtype, unbuilt: newUnbuilt(n.TypeParams)}
				if sym != nil {
					dt.Opaque, dt.OwningSourceFile = sym.Opaque, sym.SourceFile
				}
				return dt
			}
		case *ast.InterfaceDef:
			name, line, col = n.Name, n.Line, n.Col
			shell = func(*Symbol) Type {
				return &InterfaceType{Origin: declaredOrigin(fa), Name: n.Name, TypeParams: typeParamNames(n.TypeParams), unbuilt: newUnbuilt(n.TypeParams)}
			}
		case *ast.ExternType:
			name, line, col = n.Name, n.Line, n.Col
			shell = func(*Symbol) Type { return buildExternTypeShell(fa, n) }
		default:
			continue
		}
		sym, owns := typeDeclSymbol(fa, fa.ModuleScope, name, line, col)
		if sym == nil {
			reg.Register(name, shell(nil))
			continue
		}
		if sym.Type == nil {
			sym.Type = shell(sym)
		}
		if owns {
			reg.Register(name, sym.Type)
		} else {
			if unnamed == nil {
				unnamed = map[string]bool{}
			}
			unnamed[name] = true
		}
	}

	// Register imported types so local type annotations can reference them.
	// A type another file re-exports (`pub import other.{Helper}`) is an
	// import of an import, so the chain is followed to the declaration. An
	// imported typealias another file has not built yet is registered for
	// the first lookup (registerAliasLater): a struct field typed with it is
	// built before the files' signatures, in an order this file does not
	// control.
	for _, sym := range fa.ModuleScope.Symbols {
		real := sym
		for real.Resolved != nil && real.Resolved != real {
			real = real.Resolved
		}
		if real != sym && real.Type == nil && real.Kind == SymbolTypeAlias {
			registerAliasLater(reg, sym.Name, real, aliases)
			continue
		}
		if real.Type != nil && (real.Kind == SymbolStruct || real.Kind == SymbolEnum || real.Kind == SymbolType || real.Kind == SymbolTypeAlias || real.Kind == SymbolInterface) {
			if reg.Lookup(sym.Name) == nil {
				reg.Register(sym.Name, real.Type)
			}
		}
	}
	// Register module-qualified type names (e.g. `dynamic.Dynamic`) so a
	// type annotation written as `d: dynamic.Dynamic` after a bare
	// `import std::dynamic` (without destructuring) resolves through
	// ResolveTypeExpr's QualifiedType branch, which looks up by the full
	// dotted name. Without this, only the destructured-import form
	// (`import std::dynamic.{Dynamic}` — lifts `Dynamic` directly into
	// file scope) would resolve, and the qualified form would fail with
	// `unknown type "dynamic.Dynamic"`. The two import shapes are
	// supposed to be symmetric.
	registerModuleQualifiedTypes(reg, fa.ModuleScope, aliases)

	decls := newDeclTyping(fa, reg, nodes, unnamed)
	aliases.add(decls.aliases)
	return &fileTyping{fa: fa, nodes: nodes, reg: reg, decls: decls}
}

// typeDeclarations is pass 2's first half (declTyping.typeDeclarations).
func (ft *fileTyping) typeDeclarations() {
	ft.fa.typingDecls(ft.decls.typeDeclarations)
}

// typeSignatures is pass 2's second half (declTyping.typeSignatures).
func (ft *fileTyping) typeSignatures() {
	ft.fa.typingDecls(ft.decls.typeSignatures)
}

// finish types what the file's bodies declare (pass 2b) and answers pass
// 2's errors and pass 2b's. When fa is kept, it records the registry.
func (ft *fileTyping) finish() (declErrs, bodyErrs []TypeError) {
	declErrs = ft.decls.errors()
	bodyErrs = buildBodyTypes(ft.fa, ft.reg, ft.nodes)
	if ft.fa.keptDecls() != nil {
		ft.fa.keptDecls().types = ft.reg
	}
	return declErrs, bodyErrs
}

// recordImplTypeArgs is BuildTypes' pass 3: after all impl method signatures
// are resolved, it solves the interface type-argument template for each
// `impl Iface for T` block in nodes, and appends its errors to
// fa.TypeErrors. The unifier consults these templates to bind any generic
// interface's type parameters from a concrete receiver: `Iter<T>` against
// std/iter's `Seq` or a user iterator binds `T` from `each_while?`'s
// `yield: (T) -> Bool` parameter, and a user `Chooser<T>` binds `T` from
// whichever method carries it. See recordImplTypeArgsFromBlock.
//
// The pass reads each named interface's type parameters and method
// signatures, so it runs once that interface is built. A project build runs
// it for every file after every file's passes 1 and 2 (buildProject's Sweep
// C-types), since an interface declared in a file built later is a shell
// with neither until its own file is typed.
func recordImplTypeArgs(fa *FileAnalysis, reg *TypeRegistry, nodes []ast.Node) {
	fa.typingDecls(func() { recordImplTypeArgsInNodes(fa, reg, nodes) })
}

// declTyping is BuildTypes' pass 2 over one file: it types the file's
// declarations against reg, each declaration whose name belongs to
// something else in the file (unnamed) against a registry of its own. It
// runs in two steps. typeDeclarations builds the types (structs, enums,
// distinct types, interfaces, aliases, host types); typeSignatures then
// types what reads their shapes (functions, onces, host functions, impls).
// An impl over a generic type takes that type's parameters and their
// bounds (`impl Greets for Wrap<T>` binds T as Wrap declares it), so it is
// typed once the type is built, wherever the type is declared: below the
// impl, or in a file a project build types later, which is why a project
// build runs the first step for every file before the second
// (buildProject's Sweep C-types).
type declTyping struct {
	fa      *FileAnalysis
	reg     *TypeRegistry
	nodes   []ast.Node
	unnamed map[string]bool
	// An alias is built at its declaration or at the first lookup of its
	// name, whichever comes first (newAliasBuilder).
	aliases *aliasBuilder
	// errs holds each node's errors, by its index in nodes.
	errs [][]TypeError
}

func newDeclTyping(fa *FileAnalysis, reg *TypeRegistry, nodes []ast.Node, unnamed map[string]bool) *declTyping {
	return &declTyping{
		fa: fa, reg: reg, nodes: nodes, unnamed: unnamed,
		aliases: newAliasBuilder(fa, nodes, func(n *ast.TypeAlias) (*TypeRegistry, bool) {
			_, owns := typeDeclSymbol(fa, fa.ModuleScope, n.Name, n.Line, n.Col)
			return ownRegistry(fa, reg, n.Name, n.Line, n.Col), owns
		}),
		errs: make([][]TypeError, len(nodes)),
	}
}

// typeDeclarations builds the file's types.
func (d *declTyping) typeDeclarations() {
	fa, reg := d.fa, d.reg
	for i, node := range d.nodes {
		switch n := node.(type) {
		case *ast.TypeAlias:
			d.aliases.build(n)
		case *ast.StructDef:
			d.errs[i] = buildStructType(fa, ownRegistry(fa, reg, n.Name, n.Line, n.Col), n)
		case *ast.EnumDef:
			d.errs[i] = buildEnumType(fa, ownRegistry(fa, reg, n.Name, n.Line, n.Col), n)
		case *ast.TypeDef:
			d.errs[i] = buildTypeDef(fa, ownRegistry(fa, reg, n.Name, n.Line, n.Col), n)
		case *ast.InterfaceDef:
			d.errs[i] = buildInterfaceMethods(fa, ownRegistry(fa, reg, n.Name, n.Line, n.Col), n)
		case *ast.ExternType:
			if sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]; sym != nil && sym.Type == nil {
				sym.Type = buildExternTypeShell(fa, n)
			}
			d.errs[i] = buildExternType(fa, reg, n)
		}
	}
}

// typeSignatures types the file's functions, onces, host functions and
// impls, once typeDeclarations has built the types they read.
func (d *declTyping) typeSignatures() {
	fa, reg := d.fa, d.reg
	for i, node := range d.nodes {
		switch n := node.(type) {
		case *ast.FuncDef:
			d.errs[i] = buildFuncType(fa, reg, n)
		case *ast.OnceBinding:
			// Imported reads need the declared type before function bodies
			// infer lambda results, regardless of the files' checking order.
			d.errs[i] = buildOnceTypeWithBase(fa, reg, n, nil)
		case *ast.ExternFunc:
			d.errs[i] = buildExternFuncType(fa, reg, n)
		case *ast.ImplBlock:
			// The universal Debug impl synthesized for a declaration that does
			// not own its name would be typed against the type the name does
			// mean (std's `List`, not the local `struct List`), and report
			// errors about a declaration the user never wrote. The
			// declaration is already an error at its own site.
			if isAutoSynthImplFor(n, d.unnamed) {
				continue
			}
			d.errs[i] = buildImplBlockTypes(fa, reg, n)
		}
	}
}

// errors answers pass 2's errors: each declaration's in the order the file
// declares them, then the aliases'.
func (d *declTyping) errors() []TypeError {
	var errs []TypeError
	for _, e := range d.errs {
		errs = append(errs, e...)
	}
	return append(errs, d.aliases.errs...)
}

// buildBodyTypes is BuildTypes' pass 2b, which types what the file's bodies
// declare against reg, the registry of the file's own types.
func buildBodyTypes(fa *FileAnalysis, reg *TypeRegistry, nodes []ast.Node) []TypeError {
	var errs []TypeError
	// Pass 2b: resolve nested fn signatures inside function bodies. Their
	// Symbols were registered by the builder; we just need to attach FuncType.
	// Also reject declarations that only make sense at module level.
	//
	// A `test` body is walked for the same reason a `fn` body is, and it was
	// added because omitting it was a SILENT hole rather than a missing
	// diagnostic. A `fn` declared inside a test body had its Symbol registered
	// and its Type left nil, so checkNestedFunc's `sym.Type.(*FuncType)` missed
	// and the body went unchecked — which meant no generic call inside it ever
	// recorded an instantiated CallType, and the IR builder refused `Some(1)`
	// inside `test "…" { fn f() -> Option<Int> { Some(1) } }` under `generic enum
	// over a type parameter` while the identical declaration inside `fn main`
	// lowered.
	//
	// validateNoIllegalNestedDecls is deliberately NOT extended here. It
	// REJECTS constructs, so running it over test bodies for the first time
	// would turn programs that analyze today into errors; the signature walk
	// only ADDS a fact nothing yet had.
	for _, node := range nodes {
		switch n := node.(type) {
		case *ast.FuncDef:
			errs = append(errs, buildDeclNestedFuncTypes(fa, reg, n.Params, n.Body)...)
			if n.Body != nil {
				errs = append(errs, validateNoIllegalNestedDecls(n.Body)...)
			}
		case *ast.ImplBlock:
			// An impl's functions, as a module-level one: without their
			// nested fns' signatures, those bodies went unchecked and their
			// calls had no type.
			for _, item := range n.Items {
				if fn, ok := item.(*ast.FuncDef); ok {
					errs = append(errs, buildDeclNestedFuncTypes(fa, reg, fn.Params, fn.Body)...)
				}
			}
		case *ast.InterfaceDef:
			for i := range n.Methods {
				m := &n.Methods[i]
				errs = append(errs, buildDeclNestedFuncTypes(fa, reg, m.Params, m.Body)...)
			}
		case *ast.TestDecl:
			errs = append(errs, buildTestDeclFuncTypes(fa, reg, n)...)
		case *ast.StructDef:
			// A field's default may declare a `fn` in a block, as a `once`
			// may; without its signature its body went unchecked and its
			// call had no type.
			errs = append(errs, buildFieldDefaultFuncTypes(fa, reg, n.Fields)...)
		case *ast.EnumDef:
			for _, v := range n.Variants {
				errs = append(errs, buildFieldDefaultFuncTypes(fa, reg, v.Fields)...)
			}
		}
		// A module-level `once`'s value may declare a `fn` in a block,
		// `once g = { fn h(x: Int) -> Int { x + 1 } \n h(4) }`; without its
		// signature `h(4)` had no type and neither did `g`.
		for _, once := range moduleOnces(node) {
			if once.Value != nil {
				errs = append(errs, buildNestedFuncTypes(fa, reg, once.Value)...)
			}
		}
		errs = append(errs, buildAttachedTestTypes(fa, reg, node)...)
	}
	return errs
}

// buildDeclNestedFuncTypes resolves the signatures of the `fn`s declared in
// a declared function's parameter defaults and body: a module-level fn's,
// an impl's or an interface's default.
func buildDeclNestedFuncTypes(fa *FileAnalysis, reg *TypeRegistry, params []ast.Param, body ast.Node) []TypeError {
	var errs []TypeError
	for _, p := range params {
		if p.Default != nil {
			errs = append(errs, buildNestedFuncTypes(fa, reg, p.Default)...)
		}
	}
	if body != nil {
		errs = append(errs, buildNestedFuncTypes(fa, reg, body)...)
	}
	return errs
}

// buildFieldDefaultFuncTypes resolves the signatures of the `fn`s declared in
// struct or record-variant field defaults.
func buildFieldDefaultFuncTypes(fa *FileAnalysis, reg *TypeRegistry, fields []ast.StructField) []TypeError {
	var errs []TypeError
	for _, f := range fields {
		if f.Default != nil {
			errs = append(errs, buildNestedFuncTypes(fa, reg, f.Default)...)
		}
	}
	return errs
}

func recordImplTypeArgsInNodes(fa *FileAnalysis, reg *TypeRegistry, nodes []ast.Node) {
	for _, node := range nodes {
		switch n := node.(type) {
		case *ast.ImplBlock:
			recordImplTypeArgsFromBlock(fa, reg, n)
		}
	}
}

// recordImplTypeArgsFromBlock solves the interface type-argument template for a
// block-form `impl Iface for T<...>` and records it in fa.ImplTypeArgs. The
// interface's type params are solved by unifying its declared method signatures
// (params + return, which reference the interface's TypeParam_s and SelfParam as
// unknowns) against the impl's concrete method signatures. Because unify binds
// the LEFT operand's type params first, passing the interface signature on the
// left and the impl signature on the right binds the interface's params to the
// impl's concrete types while leaving the impl type's own formal params alone —
// exactly the directional match the solve needs. The interface's element/key
// type(s) then read out of the resulting substitution.
func recordImplTypeArgsFromBlock(fa *FileAnalysis, reg *TypeRegistry, n *ast.ImplBlock) {
	if n.Interface == nil {
		return
	}
	ifaceName := TypeExprBaseName(n.Interface)
	if ifaceName == "" {
		return
	}
	implTypeName := TypeExprBaseName(n.Receiver)
	if implTypeName == "" {
		return
	}
	// The interface the header names, through the module a qualified
	// header (`impl a.Show for User`, `impl calendar.DateParts for Q`)
	// names it with, beside any interface of the name this file binds.
	var iface *InterfaceType
	if module := implBlockInterfaceQualifier(n.Interface); module != "" {
		iface = interfaceThrough(fa, module, ifaceName)
	} else {
		iface = lookupInterfaceType(fa, reg, ifaceName)
	}
	if iface == nil && IsSynthesizedLine(n.Line) {
		// A universal or derived Debug block in a file whose scope does
		// not bind Debug names std's own (compilerKnownSynthTypeOf).
		iface, _ = compilerKnownSynthTypeOf(n.Interface, reg, nil, fa).(*InterfaceType)
	}
	if iface == nil {
		return
	}
	// The block is the impl of the declaration its header names, under
	// that declaration's name (implInterfaceName): `impl Freeable for
	// Lock` is Lock's Release.
	ifaceName = iface.Name

	blockTP, _ := buildImplBlockTypeParams(fa, reg, n)
	var receiver Type
	if recvResolved, err := ResolveDeclaredType(n.Receiver, reg, blockTP, fa); err == nil {
		receiver = recvResolved
	}
	var headerArgs []Type
	if ifaceResolved, err := ResolveTypeExpr(n.Interface, reg, blockTP, fa); err == nil {
		if instantiated, ok := ifaceResolved.(*InterfaceType); ok {
			headerArgs = instantiated.TypeArgs
		}
	}
	// The block's one record (FileAnalysis.ImplBlocks), which the
	// templates below share.
	info := fa.recordImplBlock(&ImplTypeArgs{Receiver: receiver, Block: n, Interface: ifaceName, Origin: iface.Origin, File: declaredOrigin(fa)}, implTypeName)
	if len(iface.TypeParamDefs) == 0 && !ContainsTypeParam(receiver) && len(concreteTypeArgs(receiver)) == 0 {
		// A non-generic interface on a receiver with no type arguments: the
		// receiver's name is the whole match, so it is no template.
		// One with type arguments (`impl OptionalAttribute for
		// Option<String>`) records its receiver, so an Option<Int> is refused
		// and a bare `None` is solved to the one instance that implements it
		// (unifyInterfaceAgainstConcrete).
		return
	}

	subs := map[*TypeParam_]Type{}
	var typeParamDefs []*TypeParam_
	for _, item := range n.Items {
		mName, mLine, mCol := implItemNameAndPos(item)
		if mName == "" {
			continue
		}
		var sig *MethodSig
		for i := range iface.Methods {
			if iface.Methods[i].Name == mName {
				sig = &iface.Methods[i]
				break
			}
		}
		if sig == nil {
			continue
		}
		msym := fa.Definitions[Pos{Line: mLine, Col: mCol}]
		if msym == nil {
			continue
		}
		ift, ok := msym.Type.(*FuncType)
		if !ok {
			continue
		}
		// Interface declared sig on the left (its TypeParam_s + SelfParam are the
		// unknowns to solve); impl concrete sig on the right.
		for k := 0; k < len(sig.Params) && k < len(ift.Params); k++ {
			if sig.Params[k] != nil && ift.Params[k] != nil {
				_ = UnifyWith(sig.Params[k], ift.Params[k], subs)
			}
		}
		if sig.Return != nil && ift.Return != nil {
			_ = UnifyWith(sig.Return, ift.Return, subs)
		}
		if typeParamDefs == nil {
			typeParamDefs = extractImplTypeParamDefs(ift)
		}
	}

	args := make([]Type, len(iface.TypeParamDefs))
	var open []bool
	if len(headerArgs) > 0 {
		copy(args, headerArgs)
		// The header (`Add<T, Box<T>>`) and the receiver (`Box<T>`) were
		// resolved against the same block type params, so the receiver's
		// params are the ones Args mentions. The method signature's params
		// are separate pointers; substituting those would leave the header's
		// T unbound at every use site.
		typeParamDefs = receiverTypeParamDefs(receiver)
	} else {
		for i, def := range iface.TypeParamDefs {
			if bound, ok := subs[def]; ok {
				args[i] = bound
			} else {
				args[i] = def // unconstrained by any method — stays a free param
				if open == nil {
					open = make([]bool, len(iface.TypeParamDefs))
				}
				open[i] = true
			}
		}
	}
	if fa.ImplTypeArgSets == nil {
		fa.ImplTypeArgSets = make(map[string]map[string][]*ImplTypeArgs)
	}
	if fa.ImplTypeArgSets[implTypeName] == nil {
		fa.ImplTypeArgSets[implTypeName] = make(map[string][]*ImplTypeArgs)
	}
	info.TypeParamDefs, info.Args, info.Open = typeParamDefs, args, open
	info.Written = len(headerArgs) > 0 || headerWritesTypeArgs(n.Interface)
	fa.ImplTypeArgSets[implTypeName][ifaceName] = append(fa.ImplTypeArgSets[implTypeName][ifaceName], info)
}

// lookupInterfaceType resolves an interface by name to its *InterfaceType,
// preferring the registry (which holds the fully-built MethodSigs) and falling
// back to the file's module scope.
func lookupInterfaceType(fa *FileAnalysis, reg *TypeRegistry, name string) *InterfaceType {
	if reg != nil {
		if it, ok := reg.Lookup(name).(*InterfaceType); ok {
			return it
		}
	}
	if fa != nil && fa.ModuleScope != nil {
		if sym := fa.ModuleScope.Lookup(name); sym != nil {
			real := sym
			if real.Resolved != nil {
				real = real.Resolved
			}
			if it, ok := real.Type.(*InterfaceType); ok {
				return it
			}
		}
	}
	return nil
}

// implItemNameAndPos returns the method name and definition position of an impl
// block item (a `fn` or `host fn`), or "" if the item is neither.
func implItemNameAndPos(item ast.Node) (string, int, int) {
	switch m := item.(type) {
	case *ast.FuncDef:
		return m.Name, m.Line, m.Col
	case *ast.ExternFunc:
		return m.Name, m.Line, m.Col
	}
	return "", 0, 0
}

// validateNoIllegalNestedDecls walks a function body and emits an error for
// any declaration that has module-level-only semantics (impl, extern). The
// parser accepts these inside blocks, but they
// pollute global state from a local-looking position — confusing at best,
// broken at worst (locally-declared method dispatch tables, host-binding
// shims that escape their owning scope).
//
// Nested `import` is allowed: imports bind names on the local env (cached
// underneath, so no per-call cost) and shadow module-level imports the
// same way local bindings shadow module-level ones.
func validateNoIllegalNestedDecls(node ast.Node) []TypeError {
	var errs []TypeError
	switch n := node.(type) {
	case *ast.ExternFunc:
		errs = append(errs, TypeError{
			Line: n.Line, Col: n.Col,
			Message: "a `host` declaration must be at the top level",
		})
	case *ast.ExternType:
		errs = append(errs, TypeError{
			Line: n.Line, Col: n.Col,
			Message: "a `host` declaration must be at the top level",
		})
	default:
		ast.Children(node, func(child ast.Node) {
			errs = append(errs, validateNoIllegalNestedDecls(child)...)
		})
	}
	return errs
}

// buildBlockNestedTypes scans the immediate statements of a Block for type
// declarations (struct/enum/typedef/typealias/interface) and registers them
// into a fresh child registry. Returns the child registry plus any errors
// from resolving type details. The child registry chains to `reg` so
// outer/module types remain visible.
//
// The block binds a name to its first type declaration of that name, as its
// scope does; a later one is the builder's "already defined in this scope"
// error. Such a declaration is still built, against a registry of its own
// that maps the name to its own type, so it never fills in the type the
// name binds (ownRegistry does the same for a top-level declaration).
func buildBlockNestedTypes(fa *FileAnalysis, reg *TypeRegistry, block *ast.Block) (*TypeRegistry, []TypeError) {
	if block == nil {
		return reg, nil
	}
	child := NewChildTypeRegistry(reg)
	binds := blockTypeDeclsBinding(block)
	// regFor is the registry the declaration n named name is built against.
	regFor := func(n ast.Node, name string) *TypeRegistry {
		if binds[n] {
			return child
		}
		own := NewChildTypeRegistry(child)
		if shell := blockTypeShell(fa, n); shell != nil {
			own.Register(name, shell)
		}
		return own
	}
	// Pass 1: register shells so types can reference each other.
	for _, stmt := range block.Stmts {
		if !binds[stmt] {
			continue
		}
		if shell := blockTypeShell(fa, stmt); shell != nil {
			child.Register(blockTypeDeclName(stmt), shell)
		}
	}
	// Pass 2: resolve details against the child registry, each alias at its
	// declaration or its first lookup (newAliasBuilder).
	var errs []TypeError
	aliases := newAliasBuilder(fa, block.Stmts, func(n *ast.TypeAlias) (*TypeRegistry, bool) {
		if binds[n] {
			return child, true
		}
		return NewChildTypeRegistry(child), false
	})
	for _, stmt := range block.Stmts {
		switch n := stmt.(type) {
		case *ast.TypeAlias:
			aliases.build(n)
		case *ast.StructDef:
			errs = append(errs, buildStructType(fa, regFor(n, n.Name), n)...)
		case *ast.EnumDef:
			errs = append(errs, buildEnumType(fa, regFor(n, n.Name), n)...)
		case *ast.TypeDef:
			errs = append(errs, buildTypeDef(fa, regFor(n, n.Name), n)...)
		case *ast.InterfaceDef:
			errs = append(errs, buildInterfaceMethods(fa, regFor(n, n.Name), n)...)
		}
	}
	errs = append(errs, aliases.errs...)
	return child, errs
}

// blockTypeDeclName answers the name a block's type declaration n
// declares, or "" when n is not one.
func blockTypeDeclName(n ast.Node) string {
	switch n := n.(type) {
	case *ast.StructDef:
		return n.Name
	case *ast.EnumDef:
		return n.Name
	case *ast.TypeDef:
		return n.Name
	case *ast.TypeAlias:
		return n.Name
	case *ast.InterfaceDef:
		return n.Name
	}
	return ""
}

// blockTypeDeclsBinding answers the type declarations of block that bind
// their names: the first declaration of each name.
func blockTypeDeclsBinding(block *ast.Block) map[ast.Node]bool {
	binds := map[ast.Node]bool{}
	seen := map[string]bool{}
	for _, stmt := range block.Stmts {
		name := blockTypeDeclName(stmt)
		if name == "" || seen[name] {
			continue
		}
		seen[name] = true
		binds[stmt] = true
	}
	return binds
}

// blockTypeShell answers the unbuilt type a block's type declaration n
// fills in, or nil for an alias, which registers its target when built. A
// struct, enum, distinct type or interface has the origin of its
// declaration (BodyOrigin), not the file's.
func blockTypeShell(fa *FileAnalysis, n ast.Node) Type {
	switch n := n.(type) {
	case *ast.StructDef:
		return &StructType{Origin: BodyOrigin(declaredOrigin(fa), n.Line, n.Col), Name: n.Name, unbuilt: newUnbuilt(n.TypeParams)}
	case *ast.EnumDef:
		return &EnumType{Origin: BodyOrigin(declaredOrigin(fa), n.Line, n.Col), Name: n.Name, unbuilt: newUnbuilt(n.TypeParams)}
	case *ast.TypeDef:
		return &DistinctType{Origin: BodyOrigin(declaredOrigin(fa), n.Line, n.Col), Name: n.Name, unbuilt: newUnbuilt(n.TypeParams)}
	case *ast.InterfaceDef:
		return &InterfaceType{Origin: BodyOrigin(declaredOrigin(fa), n.Line, n.Col), Name: n.Name, TypeParams: typeParamNames(n.TypeParams), unbuilt: newUnbuilt(n.TypeParams)}
	}
	return nil
}

// buildNestedFuncTypes walks a function body looking for nested FuncDef
// declarations and resolves their signatures via buildFuncType. It descends
// into every child of every node, so a `fn` declared in a block that is a list
// element, a struct field, an operand, a lambda body or an interpolation gets
// its signature exactly as one in a statement position does; a nested fn left
// without one is never checked (checkFunc needs its FuncType). When entering
// a Block, builds a child type registry populated with any type declarations
// at that block level so nested fns can reference them.
func buildNestedFuncTypes(fa *FileAnalysis, reg *TypeRegistry, node ast.Node) []TypeError {
	var errs []TypeError
	switch n := node.(type) {
	case nil:
	case *ast.FuncDef:
		// Only a nested fn the resolver recorded at its position is typed,
		// as checkNestedFunc checks only those. buildFuncType falls back to
		// a module-scope lookup by name, which for an unrecorded nested fn
		// (an impl's function in an impl block a parse error left inside a
		// body) wrote its signature onto another declaration of the name,
		// such as an interface's method.
		if fa.Definitions[Pos{Line: n.Line, Col: n.Col}] != nil {
			errs = append(errs, buildFuncType(fa, reg, n)...)
		}
		ast.Children(n, func(child ast.Node) {
			errs = append(errs, buildNestedFuncTypes(fa, reg, child)...)
		})
	case *ast.Block:
		// Build a child registry containing this block's nested type defs,
		// then process the block's statements with that registry visible.
		// Both see the types the block's own imports bind, as the checker's
		// walk of the block does (enterBlock).
		if imported := blockImportTypes(fa, reg, n); imported != nil {
			reg = imported
		}
		childReg, typeErrs := buildBlockNestedTypes(fa, reg, n)
		errs = append(errs, typeErrs...)
		for _, stmt := range n.Stmts {
			errs = append(errs, buildNestedFuncTypes(fa, childReg, stmt)...)
		}
		// The universal Debug of each type the block declares, which the
		// builder wrote and resolved in the block (FileBodies.BlockDebug).
		for _, stmt := range n.Stmts {
			if impl := fa.BlockDebug[stmt]; impl != nil {
				errs = append(errs, buildImplBlockTypes(fa, childReg, impl)...)
			}
		}
	default:
		ast.Children(n, func(child ast.Node) {
			errs = append(errs, buildNestedFuncTypes(fa, reg, child)...)
		})
	}
	return errs
}

// buildTestDeclFuncTypes resolves the signatures of every `fn` declared inside
// a `test` or `group` declaration — its body, and the `boot` and `setup`
// expressions a group carries.
//
// Split out rather than inlined into pass 2b because a `group`'s children
// are TestDecls of their own, so the walk has to be able to re-enter itself
// through buildNestedFuncTypes.
func buildTestDeclFuncTypes(fa *FileAnalysis, reg *TypeRegistry, n *ast.TestDecl) []TypeError {
	if n == nil {
		return nil
	}
	var errs []TypeError
	if n.Boot != nil {
		errs = append(errs, buildNestedFuncTypes(fa, reg, n.Boot)...)
	}
	if n.Setup != nil {
		errs = append(errs, buildNestedFuncTypes(fa, reg, n.Setup)...)
	}
	if n.Body != nil {
		errs = append(errs, buildNestedFuncTypes(fa, reg, n.Body)...)
	}
	return errs
}

// missingParamType is the error for a declared function's parameter written
// without a type, `fn tag(_v) -> String`: a parameter of a `fn`, an impl's or
// an interface's function, or a `host fn` needs one (only a lambda's may be
// inferred). A synthesized declaration's parameters are the compiler's, and a
// destructuring parameter's pattern is reported where it is checked.
func missingParamType(p ast.Param) []TypeError {
	if IsSynthesizedLine(p.Line) || p.Destructure != nil {
		return nil
	}
	return []TypeError{{
		Line:    p.Line,
		Col:     p.Col,
		Message: fmt.Sprintf("parameter '%s' needs a type annotation", p.Name),
		Hints:   []string{fmt.Sprintf("write `%s: Type`; only a lambda's parameter types may be left out", p.Name)},
	}}
}

// buildAttachedTestTypes gives the types and nested fns declared in the body
// of each `//!` test attached to node, or to one of the items it holds (an
// impl's or a type's functions), what a `test` body's get: a `//! type
// TraceId String` was registered by the builder and left with no type, so a
// call to its constructor had none.
func buildAttachedTestTypes(fa *FileAnalysis, reg *TypeRegistry, node ast.Node) []TypeError {
	var errs []TypeError
	for _, t := range ast.AttachedTestsOf(node) {
		if t.Body != nil {
			errs = append(errs, buildNestedFuncTypes(fa, reg, t.Body)...)
		}
	}
	var items []ast.Node
	switch n := node.(type) {
	case *ast.ImplBlock:
		items = n.Items
	}
	for _, item := range items {
		errs = append(errs, buildAttachedTestTypes(fa, reg, item)...)
	}
	return errs
}

// extractImplTypeParamDefs walks the self parameter of an impl method's
// FuncType and returns the *TypeParam_ pointers in positional order. For
// `pick(s: Pair<T, U>)`, the FuncType's first param is StructType{Name:
// "Pair", TypeArgs: [TypeParam_("T"), TypeParam_("U")]}; we return those
// pointers so that substituteTypeParamDefs can identify them by identity
// when the caller supplies concrete TypeArgs.
//
// The built-in container types carry their formal param differently than a
// nominal struct/enum: a `self` typed `List<T>` resolves to a *ListType whose
// element is the param, and `Map<K, V>` to a *MapType. We mirror
// unify.go::concreteTypeArgs (List → [Elem], Map → [Key, Val]) so that
// `impl Iter for List`'s template gets TypeParamDefs=[T] (not empty) and
// the use-site substitution `T → Int` actually fires for `List<Int>`.
func extractImplTypeParamDefs(ft *FuncType) []*TypeParam_ {
	if len(ft.Params) == 0 {
		return nil
	}
	return receiverTypeParamDefs(ft.Params[0])
}

// receiverTypeParamDefs returns the formal *TypeParam_ pointers of a generic
// receiver type in positional order (`Pair<T, U>` → [T, U], `List<T>` → [T],
// `Map<K, V>` → [K, V]), or nil when the receiver is not generic or an
// argument is not a bare type parameter.
func receiverTypeParamDefs(recv Type) []*TypeParam_ {
	var args []Type
	switch p := recv.(type) {
	case *StructType:
		args = p.TypeArgs
	case *EnumType:
		args = p.TypeArgs
	case *DistinctType:
		args = p.TypeArgs
	case *ListType:
		args = []Type{p.Elem}
	case *MapType:
		args = []Type{p.Key, p.Val}
	default:
		return nil
	}
	defs := make([]*TypeParam_, 0, len(args))
	for _, a := range args {
		if tp, ok := a.(*TypeParam_); ok {
			defs = append(defs, tp)
		}
	}
	if len(defs) != len(args) {
		// Some arg wasn't a simple TypeParam_ — unsupported for now.
		return nil
	}
	return defs
}

// buildTypeParamsWithFA creates a map of type parameter names to TypeParam_
// values. Internal TypeParam bounds are resolved against the supplied
// registry when present; if reg is nil, bounds are skipped (caller can
// resolve later). When fa is non-nil, the corresponding type-param Symbol
// (registered by the AST builder at the same position) gets its Type field
// set to the TypeParam_ pointer — letting hover and other consumers read the
// bound from the Symbol directly.
func buildTypeParamsWithFA(tps []ast.TypeParam, reg *TypeRegistry, fa *FileAnalysis) map[string]*TypeParam_ {
	if len(tps) == 0 {
		return nil
	}
	m := make(map[string]*TypeParam_, len(tps))
	for _, tp := range tps {
		entry := &TypeParam_{Name_: tp.Name}
		m[tp.Name] = entry
		if fa != nil {
			pos := Pos{Line: tp.Line, Col: tp.Col}
			if sym, ok := fa.Definitions[pos]; ok && sym != nil {
				fa.attachDeclType(pos, sym, entry)
			}
		}
	}
	for _, tp := range tps {
		entry := m[tp.Name]
		if entry == nil {
			continue
		}
		if reg != nil {
			for _, b := range tp.Bounds {
				// Record the original textual form for display before resolving.
				// `where T: ShowAndTag` keeps "ShowAndTag" even when the alias
				// expands to multiple interfaces in `Bounds`.
				entry.AsWritten = append(entry.AsWritten, b.TypeString())

				// The parser does not populate ast.TypeParam.Bounds today
				// (there is no `<T: Iface>` surface form; bounds are `where`
				// clauses, and resolveWhereBounds is the live path), so this
				// loop is reached only by a constructed AST: a derive's.
				resolved, err := ResolveDeclaredType(b, reg, m, fa)
				if err != nil {
					continue
				}
				switch t := resolved.(type) {
				case *InterfaceType:
					entry.Bounds = append(entry.Bounds, t)
				case *ConjunctionType:
					// A conjunction (a bound alias): splice in its interfaces.
					entry.Bounds = append(entry.Bounds, t.Members...)
				}
			}
		}
	}
	return m
}

func buildSemanticTypeParamsWithWhere(fa *FileAnalysis, reg *TypeRegistry, name string, tps []ast.TypeParam, clauses []ast.WhereConstraint, context string) (map[string]*TypeParam_, []TypeError) {
	source := buildTypeParamsWithFA(tps, reg, fa)
	semantic := cloneTypeParamMapDeep(source)
	if semantic == nil {
		semantic = map[string]*TypeParam_{}
	}
	errs := applyWhereBoundsToTypeParams(fa, reg, semantic, clauses, context)
	errs = append(errs, resolveTypeParamDefaults(fa, reg, name, tps, semantic)...)
	return semantic, errs
}

// typeParamNames extracts a string slice of type parameter names.
func typeParamNames(tps []ast.TypeParam) []string {
	if len(tps) == 0 {
		return nil
	}
	names := make([]string, len(tps))
	for i, tp := range tps {
		names[i] = tp.Name
	}
	return names
}

// typeParamDefsFromMap extracts the *TypeParam_ pointers from the name→ptr map
// in the order given by tps. Used alongside typeParamNames so the type retains
// pointer identity for its own type parameters (keyed by definition order).
func typeParamDefsFromMap(tps []ast.TypeParam, m map[string]*TypeParam_) []*TypeParam_ {
	if len(tps) == 0 {
		return nil
	}
	defs := make([]*TypeParam_, len(tps))
	for i, tp := range tps {
		defs[i] = m[tp.Name]
	}
	return defs
}

func buildStructType(fa *FileAnalysis, reg *TypeRegistry, n *ast.StructDef) []TypeError {
	var errs []TypeError
	tp, whereErrs := buildSemanticTypeParamsWithWhere(fa, reg, n.Name, n.TypeParams, n.WhereClauses, fmt.Sprintf("struct '%s'", n.Name))
	errs = append(errs, whereErrs...)

	// Position-based lookup handles nested decls (not in module scope).
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}

	st, ok := reg.Lookup(n.Name).(*StructType)
	if !ok {
		return nil
	}

	fields := make([]FieldDef, 0, len(n.Fields))
	for _, f := range n.Fields {
		if f.TypeAnnotation == nil {
			if f.Default != nil {
				// `misses = 0`: the type comes from the default, which the
				// inference phase checks (default_type.go).
				fields = append(fields, FieldDef{Name: f.Name, Type: pendingDefault, HasDefault: true})
			}
			continue
		}
		resolved, err := ResolveDeclaredType(f.TypeAnnotation, reg, tp, fa)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
			// A field whose type names nothing is still a field, of no
			// type, as a parameter is (buildFuncTypeWithBase): a literal that
			// sets it and a read of it are quiet, and the error at its type
			// is the one error.
			fields = append(fields, FieldDef{Name: f.Name, HasDefault: f.Default != nil})
			continue
		}
		fields = append(fields, FieldDef{Name: f.Name, Type: resolved, HasDefault: f.Default != nil})

		// Attach type to field symbols in Definitions.
		attachFieldType(fa, f.Name, n.Line, resolved)
	}

	st.Fields = fields
	st.TypeParams = typeParamNames(n.TypeParams)
	st.TypeParamDefs = typeParamDefsFromMap(n.TypeParams, tp)
	structBuilt(st)
	if path := valueCycle(st); path != nil {
		errs = append(errs, valueCycleError("struct", n.Name, n.Line, n.Col, path))
	}
	sym.Type = st
	return errs
}

func buildEnumType(fa *FileAnalysis, reg *TypeRegistry, n *ast.EnumDef) []TypeError {
	var errs []TypeError
	tp, whereErrs := buildSemanticTypeParamsWithWhere(fa, reg, n.Name, n.TypeParams, n.WhereClauses, fmt.Sprintf("enum '%s'", n.Name))
	errs = append(errs, whereErrs...)

	// Position-based lookup handles nested decls (not in module scope).
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}

	et, ok := reg.Lookup(n.Name).(*EnumType)
	if !ok {
		return nil
	}

	variants := make([]VariantDef, 0, len(n.Variants))
	for _, v := range n.Variants {
		vd := VariantDef{Name: v.Name}

		switch v.Kind {
		case "bare":
			vd.Kind = VariantBare
		case "positional":
			vd.Kind = VariantPositional
			vd.WrittenAsParts = writtenParts(v.DataTypeExpr) != nil
			if v.DataTypeExpr != nil {
				resolved, err := ResolveDeclaredType(v.DataTypeExpr, reg, tp, fa)
				if err != nil {
					if te, ok := err.(TypeError); ok {
						errs = append(errs, te)
					}
				} else {
					vd.DataType = resolved
				}
			} else {
				// Positional with no type expr is effectively bare.
				vd.Kind = VariantBare
			}
		case "struct":
			vd.Kind = VariantStruct
			fields := make([]FieldDef, 0, len(v.Fields))
			for _, f := range v.Fields {
				if f.TypeAnnotation == nil {
					if f.Default != nil {
						fields = append(fields, FieldDef{Name: f.Name, Type: pendingDefault, HasDefault: true})
					}
					continue
				}
				resolved, err := ResolveDeclaredType(f.TypeAnnotation, reg, tp, fa)
				if err != nil {
					if te, ok := err.(TypeError); ok {
						errs = append(errs, te)
					}
					// Still a field, of no type, as a struct's is.
					fields = append(fields, FieldDef{Name: f.Name, HasDefault: f.Default != nil})
					continue
				}
				// HasDefault, which this loop omitted while the struct loop
				// above set it (:907). Nothing read a variant field's
				// HasDefault until the missing-required-field rule reached
				// checkStructVariantLit, so the omission was invisible: every
				// variant field read as required. It reported 14 defaulted
				// fields missing across 5 files the first time the rule ran,
				// including every field of `variant_field_defaults_test.nomi`,
				// the corpus file for this feature.
				fields = append(fields, FieldDef{Name: f.Name, Type: resolved, HasDefault: f.Default != nil})
				// Attach to the variant's field Symbol so hover shows the type.
				attachFieldType(fa, f.Name, f.Line, resolved)
			}
			vd.Fields = fields
		case "embedded":
			vd.Kind = VariantEmbedded
			if v.EmbeddedTypeExpr != nil {
				resolved, err := ResolveDeclaredType(v.EmbeddedTypeExpr, reg, tp, fa)
				if err != nil {
					if te, ok := err.(TypeError); ok {
						errs = append(errs, te)
					}
				} else if iface, ok := resolved.(*InterfaceType); ok {
					// `embeds` is for struct or distinct types only (spec §4 *Enums (Algebraic Data Types)*):
					// it makes the embedded type a subtype of the enum, which
					// has no meaning for an interface (that would be open
					// polymorphism, which spec §4 *Embedded Types* does not
					// allow). Without this check the line silently no-ops — declaration parses
					// but no constructor is created and no widening occurs.
					errs = append(errs, TypeError{
						Line: v.Line,
						Col:  v.Col,
						Message: "embeds requires a struct or distinct type, got interface " + iface.Name +
							"; for an interface-typed payload use a single-payload variant: `Name " + iface.Name + "`",
					})
				} else if inner, ok := resolved.(*EnumType); ok {
					// Enums do not embed enums (spec §4 *Embedded Types*):
					// every variant name traces to one definition. A
					// typealias naming an enum is that enum. A distinct
					// over an enum is a distinct type and embeds. The
					// payload is still recorded, so a construction or a
					// pattern that names the variant reports nothing more.
					errs = append(errs, embedsEnumError(v, n.Name, inner.Name))
					vd.Embedded = resolved
					vd.DataType = resolved
				} else {
					// The embedded type is the payload. A wrapping distinct
					// type's payload becomes its inner type once that is
					// known (embedDistinctPayloads).
					vd.Embedded = resolved
					vd.DataType = resolved
				}
			}
		default:
			// Bare variants have no Kind in the parser's spelling — they show
			// up as "positional" with no DataTypeExpr or as a fall-through here.
			vd.Kind = VariantBare
		}

		variants = append(variants, vd)
	}

	et.Variants = variants
	et.TypeParams = typeParamNames(n.TypeParams)
	et.TypeParamDefs = typeParamDefsFromMap(n.TypeParams, tp)
	enumBuilt(et)
	if path := valueCycle(et); path != nil {
		errs = append(errs, valueCycleError("enum", n.Name, n.Line, n.Col, path))
	}
	sym.Type = et

	// Build the enum's own type expression for variant return types.
	// For generic enums like Result<T, E>, this is EnumType with TypeArgs.
	var enumReturnTy Type = et
	if len(tp) > 0 {
		args := make([]Type, len(n.TypeParams))
		for i, p := range n.TypeParams {
			args[i] = tp[p.Name]
		}
		// The declaration's own identity, so a value a variant constructor
		// builds is `(Origin, Name)` like any other use of the enum.
		enumReturnTy = &EnumType{
			Origin:           et.Origin,
			Name:             et.Name,
			TypeArgs:         args,
			Variants:         et.Variants,
			TypeParams:       et.TypeParams,
			TypeParamDefs:    et.TypeParamDefs,
			Opaque:           et.Opaque,
			OwningSourceFile: et.OwningSourceFile,
		}
	}

	// Attach types to variant symbols. Embed variants live only in
	// `enumSym.Members` (not the module scope), so consult that map
	// before falling back to the bare-name lookup.
	for _, v := range n.Variants {
		var vsym *Symbol
		if sym != nil && sym.Members != nil {
			vsym = sym.Members[v.Name]
		}
		if vsym == nil {
			vsym = fa.ModuleScope.Lookup(v.Name)
		}
		if vsym == nil || vsym.Kind != SymbolEnumVariant {
			continue
		}
		vd := findVariant(et, v.Name)
		if vd == nil {
			continue
		}
		if !variantIsValue(vd, vd.DataType) {
			// Data-carrying variant: constructor function, e.g. Ok: (T) -> Result<T, E>
			vsym.Type = &FuncType{Params: []Type{vd.DataType}, Return: enumReturnTy}
		} else if len(vd.Fields) > 0 {
			// Struct variant: a struct has no positional form, so neither
			// does the variant (variant_construction.go). Its constructor as
			// a value takes the record call form's one argument, the record
			// of its fields: `f = Shape.Rect` then `f({w: 1.0, h: 2.0})`.
			vsym.Type = &FuncType{Params: []Type{&AnonStructType{Fields: vd.Fields}}, Return: enumReturnTy}
		} else {
			// Bare variant: the enum type itself, e.g. True: Bool
			vsym.Type = enumReturnTy
		}
	}
	embedDistinctPayloads(fa, sym, et, enumReturnTy)

	return errs
}

// embedDistinctPayloads gives each variant of et that embeds a wrapping
// distinct type (`embeds UserId` where `type UserId Int`) the inner type as
// its payload, so a pattern binds the inner value directly
// (`Identifier.UserId(n)` binds an Int) and the variant's constructor takes
// it. Subtype coercion (UserId fits Identifier) is unaffected:
// isEmbeddedTypeOf reads the variant's name, not its payload. A zero-sized
// distinct (`type Expired`) and a struct keep themselves as the payload.
//
// The inner type is read when the distinct type is built, which may be after
// et is: the distinct type may be declared below the enum, or in a file
// built later (unbuilt_decl.go).
func embedDistinctPayloads(fa *FileAnalysis, sym *Symbol, et *EnumType, enumReturnTy Type) {
	for i := range et.Variants {
		vd := &et.Variants[i]
		dt, ok := vd.Embedded.(*DistinctType)
		if !ok || vd.Kind != VariantEmbedded {
			continue
		}
		dt.unbuilt.whenBuilt(func() {
			if dt.Inner == nil {
				return
			}
			vd.DataType = dt.Inner
			var vsym *Symbol
			if sym != nil && sym.Members != nil {
				vsym = sym.Members[vd.Name]
			}
			if vsym == nil {
				vsym = fa.ModuleScope.Lookup(vd.Name)
			}
			if vsym != nil && vsym.Kind == SymbolEnumVariant {
				vsym.Type = &FuncType{Params: []Type{dt.Inner}, Return: enumReturnTy}
			}
		})
	}
}

func findVariant(et *EnumType, name string) *VariantDef {
	for i := range et.Variants {
		if et.Variants[i].Name == name {
			return &et.Variants[i]
		}
	}
	return nil
}

func buildTypeDef(fa *FileAnalysis, reg *TypeRegistry, n *ast.TypeDef) []TypeError {
	tp, errs := buildSemanticTypeParamsWithWhere(fa, reg, n.Name, n.TypeParams, n.WhereClauses, fmt.Sprintf("type '%s'", n.Name))
	// Position-based lookup handles nested decls (not in module scope).
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}

	dt, ok := reg.Lookup(n.Name).(*DistinctType)
	if !ok {
		return errs
	}
	// An enum built earlier that embeds dt waits for its inner type, which
	// is final when this returns, error or not (unbuilt_decl.go).
	defer distinctBuilt(dt)
	dt.TypeParams = typeParamNames(n.TypeParams)
	dt.TypeParamDefs = typeParamDefsFromMap(n.TypeParams, tp)
	dt.WrittenAsParts = writtenParts(n.InnerTypeExpr) != nil
	dt.InnerOfNoType = false

	if n.InnerTypeExpr != nil {
		resolved, err := ResolveDeclaredType(n.InnerTypeExpr, reg, tp, fa)
		if err != nil {
			// An inner type that names nothing is a part of no type: the
			// type is not zero-sized, and its uses are quiet.
			dt.InnerOfNoType = true
			if te, ok := err.(TypeError); ok {
				return append(errs, te)
			}
			return errs
		}
		if path := distinctCycle(dt, resolved); path != nil {
			// The inner type is left unset, so the type stays a finite
			// graph for everything that walks it after this error.
			dt.Inner = nil
			dt.InnerOfNoType = true
			errs = append(errs, distinctCycleError(n, path))
		} else {
			dt.Inner = resolved
			if path := valueCycle(dt); path != nil {
				errs = append(errs, valueCycleError("type", n.Name, n.Line, n.Col, path))
			}
		}
	}
	// A subtype's parents after the first. One that names a type, or
	// reaches dt through the parents of others, is left out, so the graph
	// of parents stays finite and acyclic.
	dt.MoreParents = nil
	for _, te := range n.MoreParents {
		resolved, err := ResolveDeclaredType(te, reg, tp, fa)
		if err != nil {
			if terr, ok := err.(TypeError); ok {
				errs = append(errs, terr)
			}
			continue
		}
		if path := distinctCycle(dt, resolved); path != nil {
			errs = append(errs, distinctCycleError(n, path))
			continue
		}
		dt.MoreParents = append(dt.MoreParents, resolved)
	}
	sym.Type = dt
	return errs
}

func buildExternType(fa *FileAnalysis, reg *TypeRegistry, n *ast.ExternType) []TypeError {
	tp, errs := buildSemanticTypeParamsWithWhere(fa, reg, n.Name, n.TypeParams, n.WhereClauses, fmt.Sprintf("host type '%s'", n.Name))
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}
	if sym == nil {
		return errs
	}
	dt, ok := sym.Type.(*DistinctType)
	if !ok {
		return errs
	}
	dt.TypeParams = typeParamNames(n.TypeParams)
	dt.TypeParamDefs = typeParamDefsFromMap(n.TypeParams, tp)
	return errs
}

// buildInterfaceMethods resolves each interface method's signature and stores
// it on the InterfaceType.Methods slice so the checker can consult the
// declared shape of `Interface.method(...)` calls. `self` references resolve
// to a dedicated TypeParam_ named "self" so use sites can substitute the
// actual implementor; the interface's type parameters likewise become
// TypeParam_ nodes shared with the method signature.
func buildInterfaceMethods(fa *FileAnalysis, reg *TypeRegistry, n *ast.InterfaceDef) []TypeError {
	// Position-based lookup handles nested decls (not in module scope).
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}
	if sym == nil {
		return nil
	}
	it, ok := sym.Type.(*InterfaceType)
	if !ok {
		// For nested interfaces, we registered an InterfaceType in the registry
		// but didn't yet attach to sym; do so now from the registry.
		if regIt, regOk := reg.Lookup(n.Name).(*InterfaceType); regOk {
			it = regIt
			sym.Type = it
		} else {
			return nil
		}
	}
	tp, whereErrs := buildSemanticTypeParamsWithWhere(fa, reg, n.Name, n.TypeParams, n.WhereClauses, fmt.Sprintf("interface '%s'", n.Name))
	var errs []TypeError
	errs = append(errs, whereErrs...)
	// self is a fresh type param scoped to the interface.
	tp["self"] = &TypeParam_{Name_: "self"}

	methods := make([]MethodSig, 0, len(n.Methods))
	for i := range n.Methods {
		m := &n.Methods[i]
		// Per-method scope: interface params + `self`, plus the method's
		// explicit `<K>` params. Interface methods intentionally do not invent
		// implicit method-local generics from bare PascalCase names in the
		// signature; a local like `K` must be introduced by `fn name<K>`.
		mtp := make(map[string]*TypeParam_, len(tp)+len(m.TypeParams))
		for k, v := range tp {
			mtp[k] = v
		}
		errs = append(errs, rejectFunctionTypeParamDefaults(m.TypeParams)...)
		mExplicit := buildTypeParamsWithFA(m.TypeParams, reg, fa)
		for k, v := range mExplicit {
			mtp[k] = v
		}
		params := make([]Type, 0, len(m.Params))
		paramNames := make([]string, 0, len(m.Params))
		for _, p := range m.Params {
			if p.TypeOnly || p.Destructure != nil {
				// `fn handle(h: self, Request)` and `fn tag(Req{path})`
				// name no parameter for a call to name or an impl to match.
				paramNames = append(paramNames, "")
			} else {
				paramNames = append(paramNames, p.Name)
			}
			if p.TypeAnnotation == nil && selfPatternParam(p) {
				// `self(n)` is a `self` taken apart, so its type is `self`.
				params = append(params, mtp["self"])
				continue
			}
			if p.TypeAnnotation == nil && p.Destructure != nil {
				// `fn tag(Req{path})` takes the type its pattern's head
				// names, as a declared fn's does (paramPatternType).
				resolved, err := paramPatternType(p, reg, mtp, fa)
				if err != nil {
					if te, ok := err.(TypeError); ok {
						errs = append(errs, te)
					}
					params = append(params, nil)
					continue
				}
				params = append(params, resolved)
				continue
			}
			if p.TypeAnnotation == nil && p.Default != nil {
				// `limit = 10`: the type comes from the default
				// (default_type.go).
				params = append(params, pendingDefault)
				continue
			}
			if p.TypeAnnotation == nil {
				errs = append(errs, missingParamType(p)...)
				params = append(params, nil)
				continue
			}
			resolved, err := resolveParamType(p, fa, reg, mtp, true)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					errs = append(errs, te)
				}
				params = append(params, nil)
				continue
			}
			params = append(params, resolved)
			// Attach to the default-impl param Symbol (when present) so
			// hover renders e.g. `value: self` rather than bare `value`.
			attachParamType(fa, p.Name, p.Line, p.Col, resolved)
		}
		var ret Type
		if m.ReturnTypeExpr != nil {
			resolved, err := ResolveDeclaredType(m.ReturnTypeExpr, reg, mtp, fa)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					errs = append(errs, te)
				}
			} else {
				ret = resolved
			}
		}
		// Default parameter values. A default param behaves exactly as on a free
		// `fn` — including a non-trailing default before a trailing-lambda
		// parameter (the call-site slot-mapping binds a trailing lambda to the
		// last param and fills the skipped middle default), which is how
		// `sort_by(xs, direction = Ascending, key)` lets callers write
		// `Iter.sort_by(xs, fn x -> key)`. The one restriction: only a
		// Nomi-bodied default method carries the default at runtime (its
		// DefaultFn is a FuncVal that applies it). A required method dispatches
		// to an impl that never saw the interface's default, and a host
		// (`extern`) default is a fixed-arity builtin — so a default on either
		// silently wouldn't apply. Reject both at the source.
		defaultCount := 0
		for _, p := range m.Params {
			if p.Default == nil {
				continue
			}
			defaultCount++
			if m.Body == nil {
				kind := "a required function"
				if m.Extern {
					kind = "a host-backed (`extern`) default"
				}
				errs = append(errs, TypeError{
					Line: p.Line, Col: p.Col,
					Message: fmt.Sprintf("interface function '%s': a default parameter value is only allowed on a default function with a Nomi body, not on %s", m.Name, kind),
				})
			}
		}
		// Method-level `where` constraints. Each names a type variable in
		// scope — the interface's own type param or an explicit method-local,
		// both present in `mtp` — and resolves to the SAME *TypeParam_ pointer
		// that lands in the call site's substitution map (it.TypeParamDefs
		// shares the `tp` pointers; method-locals are the `mtp` additions). So
		// the checker can look the concrete binding up by pointer at each
		// dispatch. The bound is NOT written onto the TypeParam_ itself — that
		// pointer is shared across the interface's methods, so bounding it
		// would leak the constraint onto `map`/`filter`/etc.; the constraint is
		// per-method, enforced and recorded at the call site only.
		takesApart, builds := selfShapeOf(m)
		typeClauses, selfClauses := splitSelfWhereClauses(m.WhereClauses)
		whereBounds, whereErrs := resolveWhereBounds(fa, reg, mtp, typeClauses, fmt.Sprintf("interface function '%s'", m.Name))
		errs = append(errs, whereErrs...)
		// `where self: X` bounds the implementing type for this one default.
		// A required function has no body for the bound to serve, so it
		// would only say which implementors must write the function, and
		// every implementor must write a required function already.
		var selfBounds []*InterfaceType
		if len(selfClauses) > 0 && m.Body == nil {
			wc := selfClauses[0]
			kind := "a required function"
			if m.Extern {
				kind = "a host-backed function"
			}
			errs = append(errs, TypeError{
				Line: wc.Line, Col: wc.Col,
				Message: fmt.Sprintf("interface function '%s': `where self` is only allowed on a default function, and '%s' is %s", m.Name, m.Name, kind),
			}.WithHint(fmt.Sprintf("every implementor writes a required function, so the bound has nothing to restrict; drop it, or give `fn %s` a default body that uses %s", m.Name, whereBoundsText(wc))))
		} else if len(selfClauses) > 0 {
			selfWhere, selfErrs := resolveWhereBounds(fa, reg, mtp, selfClauses, fmt.Sprintf("interface function '%s'", m.Name))
			errs = append(errs, selfErrs...)
			for _, wb := range selfWhere {
				selfBounds = append(selfBounds, wb.Bounds...)
			}
		}
		retForCheck := ret
		if m.ReturnTypeExpr == nil {
			retForCheck = TypeUnit
		}
		errs = append(errs, functionTypeParamErrors(m.Name, m.TypeParams, mExplicit, params, retForCheck, whereBounds)...)
		errs = append(errs, predicateNameErrors(m.Name, m.Line, m.Col, retForCheck)...)
		methods = append(methods, MethodSig{
			Name:           m.Name,
			ParamNames:     paramNames,
			Params:         params,
			Return:         ret,
			HasDefault:     m.Body != nil,
			DefaultCount:   defaultCount,
			Open:           m.Open,
			Extern:         m.Extern,
			WhereBounds:    whereBounds,
			SelfBounds:     selfBounds,
			TakesSelfApart: takesApart,
			BuildsSelf:     builds,
		})
	}
	it.Methods = methods

	it.TypeParamDefs = typeParamDefsFromMap(n.TypeParams, tp)
	it.SelfParam = tp["self"]
	interfaceBuilt(it)
	return errs
}

func buildOnceTypeWithBase(fa *FileAnalysis, reg *TypeRegistry, n *ast.OnceBinding, base map[string]*TypeParam_) []TypeError {
	if n.TypeAnnotation == nil {
		return nil
	}
	resolved, err := ResolveDeclaredType(n.TypeAnnotation, reg, base, fa)
	if err != nil {
		if te, ok := err.(TypeError); ok {
			return []TypeError{te}
		}
		return nil
	}
	if sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]; sym != nil {
		sym.Type = resolved
	}
	return nil
}

func buildTypeAlias(fa *FileAnalysis, reg *TypeRegistry, n *ast.TypeAlias) []TypeError {
	// Position-based lookup handles nested aliases (not in module scope).
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}

	// A generic alias, `typealias Pair<T> (T, T)`: its target over its
	// own parameters, which a use instantiates (AliasTemplate).
	var typeParams map[string]*TypeParam_
	var params []*TypeParam_
	if len(n.TypeParams) > 0 {
		typeParams = buildTypeParamsWithFA(n.TypeParams, reg, fa)
		for _, tp := range n.TypeParams {
			params = append(params, typeParams[tp.Name])
		}
	}
	register := func(t Type) {
		if len(params) > 0 {
			t = &AliasTemplate{Name: n.Name, Params: params, Target: t}
		}
		if sym != nil {
			sym.Type = t
		}
		reg.Register(n.Name, t)
	}
	var errs []TypeError
	if len(n.WhereClauses) > 0 {
		errs = append(errs, applyWhereBoundsToTypeParams(fa, reg, typeParams, n.WhereClauses, "typealias "+n.Name)...)
	}

	// `typealias Name A and B`: an intersection of subtypes, or of
	// interfaces, which in a `where` bound is a list of bounds.
	if len(n.Bounds) > 0 && (len(params) > 0 || boundsNameSubtype(n.Bounds, reg)) {
		conj := &ast.ConjunctionType{Members: n.Bounds, Line: n.Line, Col: n.Col}
		resolved, err := ResolveDeclaredType(conj, reg, typeParams, fa)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
			return errs
		}
		register(resolved)
		return errs
	}

	// Bound-alias form: `typealias Name A and B` — RHS is a conjunction
	// of interfaces. It names their ConjunctionType, a value type and a bound.
	if len(n.Bounds) > 0 {
		ifaces := make([]*InterfaceType, 0, len(n.Bounds))
		for _, b := range n.Bounds {
			resolved, err := ResolveDeclaredType(b, reg, nil, fa)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					errs = append(errs, te)
				}
				continue
			}
			if members := InterfaceMembers(resolved); members != nil {
				ifaces = append(ifaces, members...)
			} else {
				errs = append(errs, errAt(b, conjunctionMemberError(resolved)))
			}
		}
		if len(ifaces) == 0 {
			return errs
		}
		conj := NewConjunction(ifaces)
		if sym != nil {
			sym.Type = conj
		}
		reg.Register(n.Name, conj)
		return errs
	}

	if n.TargetTypeExpr == nil {
		return errs
	}
	resolved, err := ResolveDeclaredType(n.TargetTypeExpr, reg, typeParams, fa)
	if err != nil {
		if te, ok := err.(TypeError); ok {
			return append(errs, te)
		}
		return errs
	}
	// Transparent alias: sym.Type points directly to the target type.
	register(resolved)
	return errs
}

// boundsNameSubtype reports whether a member of a typealias's `A and B`
// names a subtype, which makes the alias an intersection of subtypes.
func boundsNameSubtype(bounds []ast.TypeExpr, reg *TypeRegistry) bool {
	for _, b := range bounds {
		if t, err := ResolveTypeExpr(b, reg, nil, nil); err == nil && subtypeOf(t) != nil {
			return true
		}
	}
	return false
}

func buildFuncType(fa *FileAnalysis, reg *TypeRegistry, n *ast.FuncDef) []TypeError {
	return buildFuncTypeWithBase(fa, reg, n, nil)
}

func buildFuncTypeWithBase(fa *FileAnalysis, reg *TypeRegistry, n *ast.FuncDef, base map[string]*TypeParam_) []TypeError {
	errs := rejectFunctionTypeParamDefaults(n.TypeParams)
	tp := cloneTypeParamMap(base)
	explicit := buildTypeParamsWithFA(n.TypeParams, reg, fa)
	for k, v := range explicit {
		tp[k] = v
	}
	// Look up by position first (handles impl/extend methods that share names),
	// then fall back to name lookup for regular functions.
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}
	if sym == nil {
		return nil
	}

	params := make([]Type, 0, len(n.Params))
	for _, p := range n.Params {
		// Destructuring param: the type comes from the annotation OR the
		// self-typing pattern head (`fn unwrap(Dur(x)) -> Int` derives Dur).
		// paramPatternType resolves both and reports the missing-annotation
		// error for type-less shapes. The bound inner names are typed later
		// by checkFunc via checkPattern; here we only need the slot type so
		// call-site argument checks see the right parameter type.
		if p.Destructure != nil {
			resolved, err := paramPatternType(p, reg, tp, fa)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					errs = append(errs, te)
				}
				params = append(params, nil)
				continue
			}
			params = append(params, resolved)
			continue
		}
		if p.TypeAnnotation == nil && p.Default != nil {
			// `limit = 10`: the type comes from the default
			// (default_type.go).
			params = append(params, pendingDefault)
			continue
		}
		if p.TypeAnnotation == nil {
			errs = append(errs, missingParamType(p)...)
			params = append(params, nil)
			continue
		}
		resolved, err := resolveParamType(p, fa, reg, tp, true)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
			params = append(params, nil)
			continue
		}
		params = append(params, resolved)

		// Attach type to param symbols in Definitions.
		attachParamType(fa, p.Name, p.Line, p.Col, resolved)
	}

	var retType Type = TypeUnit
	if n.ReturnTypeExpr != nil {
		resolved, err := ResolveDeclaredType(n.ReturnTypeExpr, reg, tp, fa)
		if err != nil {
			// An unknown type is unknown (nil), not Unit, so the body and the
			// calls are not also mismatches against a type nobody wrote.
			retType = nil
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
		} else {
			retType = resolved
		}
	}

	// Count every defaulted param, not just trailing ones — defaults can
	// appear anywhere in the list (spec §7 *Default Arguments*). Required
	// non-trailing slots are still enforced per-slot at the call site.
	defaultCount := 0
	for _, p := range n.Params {
		if p.Default != nil {
			defaultCount++
		}
	}

	whereBounds, whereErrs := resolveWhereBounds(fa, reg, tp, n.WhereClauses, fmt.Sprintf("function '%s'", n.Name))
	errs = append(errs, whereErrs...)
	errs = append(errs, functionTypeParamErrors(n.Name, n.TypeParams, explicit, params, retType, whereBounds)...)
	errs = append(errs, predicateNameErrors(n.Name, n.Line, n.Col, retType)...)

	ft := &FuncType{Params: params, Return: retType, DefaultCount: defaultCount, WhereBounds: whereBounds}
	sym.Type = ft
	return errs
}

func cloneTypeParamMap(base map[string]*TypeParam_) map[string]*TypeParam_ {
	out := make(map[string]*TypeParam_, len(base))
	for k, v := range base {
		out[k] = v
	}
	return out
}

func cloneTypeParamMapDeep(base map[string]*TypeParam_) map[string]*TypeParam_ {
	if len(base) == 0 {
		return nil
	}
	out := make(map[string]*TypeParam_, len(base))
	for k, v := range base {
		if v == nil {
			continue
		}
		cp := *v
		cp.Bounds = append([]*InterfaceType(nil), v.Bounds...)
		cp.AsWritten = append([]string(nil), v.AsWritten...)
		out[k] = &cp
	}
	return out
}

func buildImplBlockTypeParams(fa *FileAnalysis, reg *TypeRegistry, n *ast.ImplBlock) (map[string]*TypeParam_, []TypeError) {
	blockTP := cloneTypeParamMapDeep(buildTypeParamsWithFA(n.Generics, reg, fa))
	if blockTP == nil {
		blockTP = map[string]*TypeParam_{}
	}
	mergeReceiverTypeParams(reg, n.Receiver, blockTP)
	attachReceiverTypeParams(fa, n.Receiver, blockTP)
	errs := applyWhereBoundsToTypeParams(fa, reg, blockTP, n.WhereClauses, "impl block")
	return blockTP, errs
}

// attachReceiverTypeParams gives each type parameter a generic receiver
// names without a `<T>` clause (`impl FromJson for List<T>`), whose symbol
// the receiver's argument declares (inferReceiverTypeParams), its type: the
// block's parameter, as buildTypeParamsWithFA gives a written one's. A name
// that qualifies a call (`T.from_json(j)`) then resolves to the type
// parameter (QualifierOfSymbol), as a function's own does.
func attachReceiverTypeParams(fa *FileAnalysis, receiver ast.TypeExpr, blockTP map[string]*TypeParam_) {
	if fa == nil {
		return
	}
	for _, arg := range receiverGenericArgs(receiver) {
		st, ok := arg.(*ast.SimpleType)
		if !ok || blockTP[st.Name] == nil {
			continue
		}
		pos := Pos{Line: st.Line, Col: st.Col}
		if sym := fa.Definitions[pos]; sym != nil && sym.Kind == SymbolType && sym.Node == nil && sym.Name == st.Name {
			fa.attachDeclType(pos, sym, blockTP[st.Name])
		}
	}
}

func mergeReceiverTypeParams(reg *TypeRegistry, receiver ast.TypeExpr, out map[string]*TypeParam_) {
	if reg == nil || receiver == nil || out == nil {
		return
	}
	head, args := receiverGenericHead(receiver)
	if head == "" || len(args) == 0 {
		return
	}
	declDefs := typeParamDefsForType(reg.Lookup(head))
	if len(declDefs) == 0 {
		if base := TypeExprBaseName(receiver); base != "" && base != head {
			declDefs = typeParamDefsForType(reg.Lookup(base))
		}
	}
	if len(declDefs) == 0 {
		return
	}
	targets := make([]*TypeParam_, len(args))
	for i, name := range ReceiverTypeParamNames(receiver, func(n string) bool { return reg.Lookup(n) != nil }) {
		if name == "" {
			continue
		}
		tp := out[name]
		if tp == nil {
			tp = &TypeParam_{Name_: name}
			out[name] = tp
		}
		targets[i] = tp
	}
	subs := map[*TypeParam_]Type{}
	for i, target := range targets {
		if target == nil || i >= len(declDefs) || declDefs[i] == nil {
			continue
		}
		subs[declDefs[i]] = target
	}
	for i, target := range targets {
		if target == nil || i >= len(declDefs) || declDefs[i] == nil {
			continue
		}
		mergeTypeParamBounds(target, declDefs[i], subs)
	}
}

// ReceiverTypeParamNames is the type parameter each of an impl receiver's type
// ARGUMENTS contributes, BY ARGUMENT POSITION — "" where that argument is a
// concrete type rather than a parameter, so the result stays index-aligned with
// the declaration's own TypeParamDefs. nil when the receiver has no generic head.
//
// `impl Hashable for Map<K, V>` contributes ["K", "V"]; `impl ToJson for
// Map<String, V>` contributes ["", "V"]. The rule is the one this file has always
// applied and which used to live in a private `simpleReceiverTypeParamArg`, now
// folded in here so there is one copy: a bare *ast.SimpleType argument whose name
// is not a KNOWN TYPE is a parameter.
//
// EXPORTED because the backend asks the same question and had its own answer,
// which was wrong. `internal/irbuild`'s collectStdCandidates classified an impl
// block as generic from `t.Generics` and `t.WhereClauses` alone — and
// *ast.ImplBlock.Generics is POPULATED for a derive-synthesized block
// (`derive Debug for Channel<T>`) and EMPTY for a hand-written one
// (`impl Hashable for Map<K, V>`), so its test answered correctly for exactly the
// half that does not matter. 31 std declarations were consequently refused as
// `stdlib function outside the scalar subset` — a claim that a REPRESENTATION is
// missing — over a signature whose invalid position holds a type PARAMETER, which
// no representation can ever anchor. See internal/irbuild/stdrecvgeneric.go.
//
// `known` rather than a *TypeRegistry so a caller outside this package can supply
// its own resolver: the builder passes `reg.Lookup`, the backend passes the
// module scope. One implementation of the RULE, two resolvers for "is this name a
// type here" — which is the split that keeps the rule from being copied.
func ReceiverTypeParamNames(receiver ast.TypeExpr, known func(string) bool) []string {
	if receiver == nil || known == nil {
		return nil
	}
	head, args := receiverGenericHead(receiver)
	if head == "" || len(args) == 0 {
		return nil
	}
	out := make([]string, len(args))
	for i, arg := range args {
		st, simple := arg.(*ast.SimpleType)
		if !simple || st.Name == "" || known(st.Name) {
			continue
		}
		out[i] = st.Name
	}
	return out
}

func receiverGenericHead(receiver ast.TypeExpr) (string, []ast.TypeExpr) {
	switch t := receiver.(type) {
	case *ast.GenericType:
		return t.Name, t.Params
	case *ast.QualifiedType:
		head, args := receiverGenericHead(t.Member)
		if head == "" {
			return "", nil
		}
		return t.Module + "." + head, args
	default:
		return "", nil
	}
}

func typeParamDefsForType(t Type) []*TypeParam_ {
	switch ty := t.(type) {
	case *StructType:
		return ty.TypeParamDefs
	case *EnumType:
		return ty.TypeParamDefs
	case *DistinctType:
		return ty.TypeParamDefs
	case *InterfaceType:
		return ty.TypeParamDefs
	default:
		return nil
	}
}

func mergeTypeParamBounds(target, source *TypeParam_, subs map[*TypeParam_]Type) {
	if target == nil || source == nil {
		return
	}
	for _, written := range source.AsWritten {
		appendUniqueString(&target.AsWritten, written)
	}
	for _, bound := range source.Bounds {
		if bound == nil {
			continue
		}
		resolved := Substitute(bound, subs)
		if iface, ok := resolved.(*InterfaceType); ok {
			appendUniqueInterface(&target.Bounds, iface)
		}
	}
}

func appendUniqueString(items *[]string, value string) {
	if value == "" {
		return
	}
	for _, existing := range *items {
		if existing == value {
			return
		}
	}
	*items = append(*items, value)
}

func appendUniqueInterface(items *[]*InterfaceType, value *InterfaceType) {
	if value == nil {
		return
	}
	key := value.String()
	for _, existing := range *items {
		if existing != nil && existing.String() == key {
			return
		}
	}
	*items = append(*items, value)
}

// compilerKnownSynthType resolves a type name that derive SYNTHESIZED code
// may write in an item signature without the deriving file having it in
// scope, and the `Debug` a synthesized block's header names in a std file,
// which has no prelude and need not import it
// (recordImplTypeArgsFromBlock). `Ordering` is the one signature type
// that needs an entry: the other signature types
// synthesis emits (String, Int, Bool, the receiver itself) are registry
// builtins or declared in the deriving file, and `Json` and
// `Json.ShapeError` are named through the hidden `json$` import
// (jsonType). Returns nil for anything
// else — the caller then reports the ordinary resolution error, so a
// synthesizer emitting an unexpected name still fails loudly.
func compilerKnownSynthType(te ast.TypeExpr, reg *TypeRegistry, tp map[string]*TypeParam_, fa *FileAnalysis) Type {
	t := compilerKnownSynthTypeOf(te, reg, tp, fa)
	if t != nil {
		fa.recordTypeExprType(te, t)
	}
	return t
}

// compilerKnownSynthNamed is compilerKnownSynthTypeOf for a name written
// bare, or nil.
func compilerKnownSynthNamed(name string, reg *TypeRegistry) Type {
	switch name {
	case "Ordering":
		return TypeOrdering
	case "Debug":
		if stdDebugDecl != nil {
			return stdDebugDecl
		}
	case "Result":
		if reg != nil {
			if ty := reg.Lookup("Result"); ty != nil {
				return ty
			}
		}
	}
	return nil
}

// compilerKnownSynthTypeOf is compilerKnownSynthType before it records.
func compilerKnownSynthTypeOf(te ast.TypeExpr, reg *TypeRegistry, tp map[string]*TypeParam_, fa *FileAnalysis) Type {
	switch t := te.(type) {
	case *ast.SimpleType:
		return compilerKnownSynthNamed(t.Name, reg)
	case *ast.GenericType:
		if t.Name != "Result" {
			return nil
		}
		args := make([]Type, len(t.Params))
		for i, p := range t.Params {
			resolved, err := ResolveTypeExpr(p, reg, tp, fa)
			if err != nil {
				resolved = compilerKnownSynthType(p, reg, tp, fa)
			}
			if resolved == nil {
				return nil
			}
			args[i] = resolved
		}
		return &EnumType{Origin: stdResultType.Module, Name: stdResultType.Name, TypeArgs: args}
	}
	return nil
}

// buildImplBlockTypes resolves the signatures of an impl block's items. Each
// item's resolved FuncType is attached to its symbol (looked up by position,
// since impl-block fns are not always in module scope). Item-local type params
// (`fn map<U>(...)`) layer on top of the block's generic params.
func buildImplBlockTypes(fa *FileAnalysis, reg *TypeRegistry, n *ast.ImplBlock) []TypeError {
	var errs []TypeError

	// Derive-/auto-synthesized blocks (position in the synth band) are
	// compiler output: their signatures may name `Ordering` (a synthesized
	// `compare` returns it) without the deriving file having it in scope.
	// Those names resolve through the compiler-known route
	// (compilerKnownSynthType) instead of erroring; hand-written blocks
	// keep ordinary scope/registry resolution.
	synthBlock := IsSynthesizedLine(n.Line)

	// Block-level generics shared by every item signature. Use semantic clones
	// so receiver-declared and block-level `where` constraints affect checking
	// without making declaration hovers look as though the bounds were written
	// inline on the impl header.
	blockTP, blockErrs := buildImplBlockTypeParams(fa, reg, n)
	errs = append(errs, blockErrs...)

	// The receiver's type, recorded with the declarations
	// (TypeExprTypes), so a file built from its interface and never
	// checked holds it as a checked one does. Its error is the checker's
	// to report (checkImplReceiverDeclared).
	if n.Receiver != nil {
		_, _ = ResolveTypeExpr(n.Receiver, reg, blockTP, fa)
	}

	for _, item := range n.Items {
		if once, ok := item.(*ast.OnceBinding); ok {
			errs = append(errs, buildOnceTypeWithBase(fa, reg, once, blockTP)...)
		}
	}

	for _, fn := range implBlockFuncDefs(n) {
		// Per-item type-param scope: block generics + item generics.
		tp := make(map[string]*TypeParam_, len(blockTP))
		for k, v := range blockTP {
			tp[k] = v
		}
		fnExplicit := buildTypeParamsWithFA(fn.TypeParams, reg, fa)
		for k, v := range fnExplicit {
			tp[k] = v
		}
		sym := fa.Definitions[Pos{Line: fn.Line, Col: fn.Col}]
		if sym == nil {
			continue
		}

		params := make([]Type, 0, len(fn.Params))
		for _, p := range fn.Params {
			// Destructuring param: the slot type comes from the annotation OR
			// the self-typing pattern head (`fn as_nanos(Dur(ns)) -> Int` derives
			// Dur). Mirror buildFuncType — without this the self-typed head was
			// ignored (only p.TypeAnnotation, nil here, was consulted), the slot
			// stayed nil, and checkPattern never typed the inner bindings. The
			// bound inner names are typed later by checkFunc via checkPattern.
			if p.Destructure != nil {
				resolved, err := paramPatternType(p, reg, tp, fa)
				if err != nil {
					if te, ok := err.(TypeError); ok {
						errs = append(errs, te)
					}
					params = append(params, nil)
					continue
				}
				params = append(params, resolved)
				continue
			}
			if p.TypeAnnotation == nil && p.Default != nil {
				// `limit = 10`: the type comes from the default
				// (default_type.go).
				params = append(params, pendingDefault)
				continue
			}
			if p.TypeAnnotation == nil {
				errs = append(errs, missingParamType(p)...)
				params = append(params, nil)
				continue
			}
			te := p.TypeAnnotation
			resolved, err := resolveParamType(p, fa, reg, tp, true)
			if err != nil {
				if synthBlock {
					if known := compilerKnownSynthType(te, reg, tp, fa); known != nil {
						params = append(params, known)
						continue
					}
				}
				if terr, ok := err.(TypeError); ok {
					errs = append(errs, terr)
				}
				params = append(params, nil)
				continue
			}
			params = append(params, resolved)
			attachParamType(fa, p.Name, p.Line, p.Col, resolved)
		}

		var retType Type = TypeUnit
		if fn.ReturnTypeExpr != nil {
			resolved, err := ResolveDeclaredType(fn.ReturnTypeExpr, reg, tp, fa)
			if err != nil {
				retType = nil
				if known := compilerKnownSynthType(fn.ReturnTypeExpr, reg, tp, fa); synthBlock && known != nil {
					retType = known
				} else if terr, ok := err.(TypeError); ok {
					errs = append(errs, terr)
				}
			} else {
				retType = resolved
			}
		}

		defaultCount := 0
		for _, p := range fn.Params {
			if p.Default != nil {
				defaultCount++
			}
		}
		whereBounds, whereErrs := resolveWhereBounds(fa, reg, tp, fn.WhereClauses, fmt.Sprintf("function '%s'", fn.Name))
		errs = append(errs, whereErrs...)
		errs = append(errs, functionTypeParamErrors(fn.Name, fn.TypeParams, fnExplicit, params, retType, whereBounds)...)
		if n.Interface == nil {
			// An interface's function is named by the interface.
			errs = append(errs, predicateNameErrors(fn.Name, fn.Line, fn.Col, retType)...)
		}
		sym.Type = &FuncType{Params: params, Return: retType, DefaultCount: defaultCount, WhereBounds: whereBounds}
	}

	// ExternFunc items: resolve their signatures the same way.
	for _, item := range n.Items {
		ef, ok := item.(*ast.ExternFunc)
		if !ok {
			continue
		}
		tp := make(map[string]*TypeParam_, len(blockTP))
		for k, v := range blockTP {
			tp[k] = v
		}
		efExplicit := buildTypeParamsWithFA(ef.TypeParams, reg, fa)
		for k, v := range efExplicit {
			tp[k] = v
		}
		sym := fa.Definitions[Pos{Line: ef.Line, Col: ef.Col}]
		if sym == nil {
			continue
		}
		params := make([]Type, 0, len(ef.Params))
		for _, p := range ef.Params {
			if p.TypeAnnotation == nil && p.Default != nil {
				// `limit = 10`: the type comes from the default
				// (default_type.go).
				params = append(params, pendingDefault)
				continue
			}
			if p.TypeAnnotation == nil {
				errs = append(errs, missingParamType(p)...)
				params = append(params, nil)
				continue
			}
			resolved, err := resolveParamType(p, fa, reg, tp, true)
			if err != nil {
				if terr, ok := err.(TypeError); ok {
					errs = append(errs, terr)
				}
				params = append(params, nil)
				continue
			}
			params = append(params, resolved)
			attachParamType(fa, p.Name, p.Line, p.Col, resolved)
		}
		var retType Type = TypeUnit
		if ef.ReturnTypeExpr != nil {
			if resolved, err := ResolveDeclaredType(ef.ReturnTypeExpr, reg, tp, fa); err == nil {
				retType = resolved
			} else if terr, ok := err.(TypeError); ok {
				errs = append(errs, terr)
			}
		}
		whereBounds, whereErrs := resolveWhereBounds(fa, reg, tp, ef.WhereClauses, fmt.Sprintf("host function '%s'", ef.Name))
		errs = append(errs, whereErrs...)
		errs = append(errs, functionTypeParamErrors(ef.Name, ef.TypeParams, efExplicit, params, retType, whereBounds)...)
		if n.Interface == nil {
			errs = append(errs, predicateNameErrors(ef.Name, ef.Line, ef.Col, retType)...)
		}
		// Defaults count here as they do for a module-level extern (see
		// buildExternFuncTypeWithBase). This is the path a member of
		// `host type T { ... }` takes: the body is lowered into an
		// inherent impl block, so `Supervisor.new`'s signature is built
		// right here rather than there.
		externDefaultCount := 0
		for _, p := range ef.Params {
			if p.Default != nil {
				externDefaultCount++
			}
		}
		sym.Type = &FuncType{Params: params, Return: retType, DefaultCount: externDefaultCount, WhereBounds: whereBounds}
	}
	// A synthesized block's signature errors carry the synth band too. Same
	// rule as the checker's — keep the diagnostic, move the address. See
	// checker.repointSynthDiagnostics.
	repointSynthErrors(n, errs)
	return errs
}

// attachParamType finds a param symbol in Definitions and sets its Type.
func attachParamType(fa *FileAnalysis, name string, line, col int, typ Type) {
	pos := Pos{Line: line, Col: col}
	if sym, ok := fa.Definitions[pos]; ok && sym.Kind == SymbolParam && sym.Name == name {
		fa.attachDeclType(pos, sym, typ)
	}
}

// attachFieldType finds field symbols in Definitions matching the given name
// that are on or after the given struct line.
func attachFieldType(fa *FileAnalysis, name string, structLine int, typ Type) {
	for pos, sym := range fa.Definitions {
		if sym.Kind == SymbolField && sym.Name == name && sym.Pos.Line >= structLine {
			fa.attachDeclType(pos, sym, typ)
		}
	}
}

func buildExternFuncType(fa *FileAnalysis, reg *TypeRegistry, n *ast.ExternFunc) []TypeError {
	return buildExternFuncTypeWithBase(fa, reg, n, nil)
}

func buildExternFuncTypeWithBase(fa *FileAnalysis, reg *TypeRegistry, n *ast.ExternFunc, base map[string]*TypeParam_) []TypeError {
	// Type params come from two sources:
	//   - Explicit `<T, U>` clause — captures intentionally declared
	//     function-local type parameters.
	//   - Implicit fallback: scan parameter / return annotations for
	//     PascalCase names not in the type registry and treat each as an
	//     unbound TypeParam_. Preserves the bare `fn f(x: T) -> T` shape
	//     that the rest of the stdlib uses.
	tp := cloneTypeParamMap(base)
	explicit := buildTypeParamsWithFA(n.TypeParams, reg, fa)
	for k, v := range explicit {
		tp[k] = v
	}
	sym := fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = fa.ModuleScope.Lookup(n.Name)
	}
	if sym == nil {
		return nil
	}

	var errs []TypeError
	params := make([]Type, 0, len(n.Params))
	for _, p := range n.Params {
		if p.TypeAnnotation == nil && p.Default != nil {
			// `limit = 10`: the type comes from the default
			// (default_type.go).
			params = append(params, pendingDefault)
			continue
		}
		if p.TypeAnnotation == nil {
			errs = append(errs, missingParamType(p)...)
			params = append(params, nil)
			continue
		}
		resolved, err := resolveParamType(p, fa, reg, tp, true)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
			params = append(params, nil)
			continue
		}
		params = append(params, resolved)
		attachParamType(fa, p.Name, p.Line, p.Col, resolved)
	}

	var retType Type = TypeUnit
	if n.ReturnTypeExpr != nil {
		resolved, err := ResolveDeclaredType(n.ReturnTypeExpr, reg, tp, fa)
		if err != nil {
			// An unknown type is unknown (nil), not Unit, so the body and the
			// calls are not also mismatches against a type nobody wrote.
			retType = nil
			if te, ok := err.(TypeError); ok {
				errs = append(errs, te)
			}
		} else {
			retType = resolved
		}
	}

	whereBounds, whereErrs := resolveWhereBounds(fa, reg, tp, n.WhereClauses, fmt.Sprintf("host function '%s'", n.Name))
	errs = append(errs, whereErrs...)
	errs = append(errs, functionTypeParamErrors(n.Name, n.TypeParams, explicit, params, retType, whereBounds)...)
	errs = append(errs, predicateNameErrors(n.Name, n.Line, n.Col, retType)...)

	// An extern param may carry a default, exactly as an ordinary `fn`
	// param may. What differs is who supplies the value: the declaration
	// states the default so the analyzer can accept the shorter call and
	// so readers and the LSP can see it, while the host implementation is
	// what actually fills the slot. That split is inherent to an extern —
	// the `.nomi` is a declaration and the behavior lives in Go.
	defaultCount := 0
	for _, p := range n.Params {
		if p.Default != nil {
			defaultCount++
		}
	}

	ft := &FuncType{Params: params, Return: retType, DefaultCount: defaultCount, WhereBounds: whereBounds}
	sym.Type = ft
	return errs
}

// splitSelfWhereClauses separates an interface function's `where self: ...`
// constraints from the ones on its type variables.
func splitSelfWhereClauses(clauses []ast.WhereConstraint) (typeVars, self []ast.WhereConstraint) {
	for _, wc := range clauses {
		if wc.Name == "self" {
			self = append(self, wc)
		} else {
			typeVars = append(typeVars, wc)
		}
	}
	return typeVars, self
}

// whereBoundsText renders a constraint's bound list as written, `Display`
// or `Display and Hashable`.
func whereBoundsText(wc ast.WhereConstraint) string {
	parts := make([]string, 0, len(wc.Bounds))
	for _, b := range wc.Bounds {
		parts = append(parts, b.TypeString())
	}
	return strings.Join(parts, " and ")
}

func resolveWhereBounds(fa *FileAnalysis, reg *TypeRegistry, typeParams map[string]*TypeParam_, clauses []ast.WhereConstraint, context string) ([]WhereBound, []TypeError) {
	if len(clauses) == 0 {
		return nil, nil
	}
	var (
		out  []WhereBound
		errs []TypeError
	)
	for _, wc := range clauses {
		param, known := typeParams[wc.Name]
		if !known && wc.Name == "self" {
			errs = append(errs, TypeError{
				Line: wc.Line, Col: wc.Col,
				Message: fmt.Sprintf("%s: `where self` is only allowed on an interface's default function", context),
			})
			continue
		}
		if !known {
			errs = append(errs, TypeError{
				Line: wc.Line, Col: wc.Col,
				Message: fmt.Sprintf("%s: `where` names unknown type variable `%s`", context, wc.Name),
			})
			continue
		}
		var bounds []*InterfaceType
		for _, b := range wc.Bounds {
			resolved, err := ResolveDeclaredType(b, reg, typeParams, fa)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					errs = append(errs, te)
				}
				continue
			}
			switch t := resolved.(type) {
			case *InterfaceType:
				bounds = append(bounds, t)
			case *ConjunctionType:
				bounds = append(bounds, t.Members...)
			default:
				errs = append(errs, TypeError{
					Line: wc.Line, Col: wc.Col,
					Message: fmt.Sprintf("%s: `where %s: ...` bound must be an interface, got %s", context, wc.Name, resolved),
				})
			}
		}
		if len(bounds) > 0 {
			out = append(out, WhereBound{Param: param, Bounds: bounds})
		}
	}
	return out, errs
}

func applyWhereBoundsToTypeParams(fa *FileAnalysis, reg *TypeRegistry, typeParams map[string]*TypeParam_, clauses []ast.WhereConstraint, context string) []TypeError {
	whereBounds, errs := resolveWhereBounds(fa, reg, typeParams, clauses, context)
	for _, wb := range whereBounds {
		if wb.Param == nil || len(wb.Bounds) == 0 {
			continue
		}
		wb.Param.Bounds = append(wb.Param.Bounds, wb.Bounds...)
		for _, bound := range wb.Bounds {
			if bound != nil {
				wb.Param.AsWritten = append(wb.Param.AsWritten, bound.String())
			}
		}
	}
	return errs
}

// registerModuleQualifiedTypes walks `scope`'s direct symbols looking
// for SymbolModule entries (bare `import std::dynamic` etc.) and
// registers each type member of the imported module's scope in `reg`
// under the qualified name `<alias>.<TypeName>`. This makes the
// QualifiedType branch of ResolveTypeExpr — which keys lookups on
// `n.TypeString()` — symmetric with destructured imports: a user can
// write `d: dynamic.Dynamic` after `import std::dynamic` and the type
// resolves to the same `*PrimitiveType{Name_: "Dynamic"}` the
// destructured form (`import std::dynamic.{Dynamic}` → bare-name
// `Dynamic` lookup) produces. Symmetric resolution is a prerequisite
// for symmetric impl-manifest recording downstream — the same
// `(Debug, Dynamic)` pair lands either way.
//
// Only types whose owning Symbol has a non-nil `Type` are registered
// (the same gate the bare-name imported-types loop uses). The aliased
// module symbol's Resolved pointer (if any) is followed to its
// underlying scope so re-exported / aliased imports work too.
func registerModuleQualifiedTypes(reg *TypeRegistry, scope *Scope, aliases *projectAliases) {
	if scope == nil {
		return
	}
	registerQualifiedTypesFromScope(reg, "", scope, aliases)
	for _, modSym := range scope.Symbols {
		real := modSym
		if real.Resolved != nil {
			real = real.Resolved
		}
		if real.Kind != SymbolModule || real.ModuleScope == nil {
			continue
		}
		alias := modSym.Name
		registerQualifiedTypesFromScope(reg, alias, real.ModuleScope, aliases)
	}
}

func registerQualifiedTypesFromScope(reg *TypeRegistry, prefix string, scope *Scope, aliases *projectAliases) {
	if reg == nil || scope == nil {
		return
	}
	for _, ts := range scope.Symbols {
		tReal := ts
		if tReal.Resolved != nil {
			tReal = tReal.Resolved
		}
		name := ts.Name
		if prefix != "" {
			name = prefix + "." + ts.Name
		}
		if tReal.Type == nil && tReal.Kind == SymbolTypeAlias && prefix != "" {
			// Another module's `typealias` this file reaches through its
			// qualifier (`sqlkit.Migration`) may not be resolved yet: modules
			// build their types in an order this file does not control. Its
			// qualified name is registered for the first lookup instead.
			registerAliasLater(reg, name, tReal, aliases)
			continue
		}
		if tReal.Type != nil {
			switch tReal.Kind {
			case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
				if !reg.holds(name) {
					reg.Register(name, tReal.Type)
				}
				registerQualifiedTypeMembers(reg, name, tReal)
			}
		}
	}
}

// registerAliasLater registers name, another file's typealias alias as
// this file names it (`ReactionType` or `models.ReactionType`), for the
// first lookup. The lookup builds the alias in its own file, against that
// file's registry, when the build holds it (aliases) and it is not built
// yet. A lookup that still finds it unbuilt (one on a cycle of aliases, or
// outside a project build) finds nothing and leaves the registration in
// place for the next one.
func registerAliasLater(reg *TypeRegistry, name string, alias *Symbol, aliases *projectAliases) {
	reg.RegisterLazy(name, func() {
		aliases.build(alias)
		if alias.Type == nil {
			registerAliasLater(reg, name, alias, aliases)
			return
		}
		reg.Register(name, alias.Type)
	})
}

// projectAliases holds the alias builders of every file a project build
// types, so that a file can build a typealias another file declares at its
// first lookup (registerAliasLater). The build takes every file through
// pass 1 (startFileTyping) before any file builds its declarations, so the
// builders are all here by the time a lookup asks for one.
type projectAliases struct {
	byDecl map[*ast.TypeAlias]*aliasBuilder
}

func newProjectAliases() *projectAliases {
	return &projectAliases{byDecl: map[*ast.TypeAlias]*aliasBuilder{}}
}

// add records the aliases ab builds.
func (p *projectAliases) add(ab *aliasBuilder) {
	if p == nil {
		return
	}
	for n := range ab.pending {
		p.byDecl[n] = ab
	}
}

// build builds the typealias alias declares, in its own file, unless it is
// built already or no file of the build declares it.
func (p *projectAliases) build(alias *Symbol) {
	if p == nil || alias.Type != nil {
		return
	}
	n, ok := alias.Node.(*ast.TypeAlias)
	if !ok {
		return
	}
	if ab := p.byDecl[n]; ab != nil {
		ab.fa.typingDecls(func() { ab.build(n) })
	}
}

func registerQualifiedTypeMembers(reg *TypeRegistry, prefix string, sym *Symbol) {
	if reg == nil || sym == nil || len(sym.Members) == 0 {
		return
	}
	for memberName, memberSym := range sym.Members {
		real := memberSym
		if real.Resolved != nil {
			real = real.Resolved
		}
		if real.Type == nil {
			continue
		}
		name := prefix + "." + memberName
		switch real.Kind {
		case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
			if !reg.holds(name) {
				reg.Register(name, real.Type)
			}
			registerQualifiedTypeMembers(reg, name, real)
		}
	}
}

// embedsEnumError is the error for `embeds Inner` in the enum outer when
// Inner names the enum inner, placed on the embedded name. Its help gives
// the variant that carries the enum as its payload.
func embedsEnumError(v ast.EnumVariant, outer, inner string) TypeError {
	msg := "`" + inner + "` is an enum, and an enum cannot be embedded in another enum"
	if v.Name != inner {
		msg = "`" + v.Name + "` names the enum `" + inner + "`, and an enum cannot be embedded in another enum"
	}
	return TypeError{
		Line: v.Line, Col: v.Col, EndLine: v.Line, EndCol: v.Col + len(v.Name),
		Message: msg,
	}.WithHint("to hold a `" + inner + "` in `" + outer + "`, declare a variant whose payload is the enum: `" + v.Name + " " + v.Name + "`")
}
