package analysis

// Derive lowering: the AST->AST pass that turns source derive declarations
// into the same impl machinery manual implementations use. `*ast.ImplBlock` is
// the convergence core form: parsed directly for source
// `impl Iface for Type { ... }` blocks, and synthesized here for structural
// derives.
//
// The surface forms it lowers:
//
//	struct Point {
//	  field x: Int
//	}
//	derive Debug for Point
//
// The source implementation form `impl Iface for Type { ... }` is NOT lowered
// here — it parses directly into a complete `*ast.ImplBlock` and passes through
// this pass untouched.
//
// A `derive Iface for Type` declaration emits the same synthesized block the
// internal `@derive` marker produces
// (synthesizeDeriveFor). After lowering, derive entries are consumed, so the
// impl manifest, dispatch registration, coherence (`detectImplCollisions`),
// orphan rule, `DetectMissingImpls`, derive/universal-Debug synthesis, and the
// IR builder all operate on the lowered form unchanged. (`@derive` decorators
// on the decl remain handled separately by the later SynthesizeDerives pass.)
//
// THE INTERFACE IS NAMED BY IDENTITY. Lowering runs before names resolve,
// so it reads the interface as written only by its base name, to choose the
// body to synthesize (deriveSupported). The block's header is the interface
// as written (`ToJson`, `json.ToJson`), at the derive's own position, and it
// resolves through the file's scope as a hand-written header does. What a
// derive means is decided after resolution, by the interface's identity:
//
//   - checkDerivedInterface (the checker) holds the header to the one of
//     derivableInterfaces of its name: a file's own `interface ToJson` is
//     not std's, and `derive ToJson` meaning it is one error at the derive.
//   - A derive beside a hand-written impl of the same interface for the same
//     type is a duplicate impl, which coherence (detectImplCollisions)
//     reports by identity, whatever spelling either header uses.
//
// The synthesized body names what it calls through std's modules
// (jsonModuleAlias), so a file's own `ToJson` changes nothing in it.
//
// PLACEMENT: the pass runs immediately BEFORE SynthesizeDerives at every
// SynthesizeDerives call site (internal/frontend's Checker.Prepare, analysis
// buildModule, analysis BuildProjectWithCache, internal/highlight) — lowering must come first because derive and
// universal-Debug synthesis scan top-level impl blocks to decide what to
// emit (a hand-written `Debug` implementation must suppress the auto Debug impl,
// and a hand-written `Display` implementation must collide with `derive Display`,
// exactly like their hand-written top-level equivalents).
//
// CONSUME SEMANTICS: lowering consumes source derive declarations by replacing
// them with synthesized impl blocks. Two reasons:
//
//   - Idempotency for free. Several pipelines lower the same node slice
//     more than once (the front end lowers the entry slice, then its
//     analysis reaches BuildProjectWithCache which lowers again; buildModule
//     lowers slices BuildProject may already have processed). With derived
//     derive nodes consumed, a second pass finds nothing to lower and returns the
//     input unchanged — mirroring SynthesizeDerives' idempotency contract.
//   - No double-walking. Derived impl blocks are synthesized once; leaving the
//     source derive declarations reachable would invite a
//     future pass to synthesize or validate them twice.
//
// FORMATTER ISOLATION (why consuming is safe): the formatter never sees a
// lowered AST. `format.Source` runs its own `parser.ParseFile` on the
// source text (see format/format.go), and lowering runs only inside the
// front-end pipelines listed above — there is no shared slice between
// them.
//
// ERRORS: the parser owns all shape errors (`field` in an enum body,
// functions in a type body, decorators on `derive`, ...). This pass owns the
// derive semantic checks before lowering consumes the source declarations and
// nothing downstream can see their source shape:
//
//   - duplicate derive declarations.
//   - `derive X for T` where no derivable interface is named X.
//   - `derive Variants for T` where T is not an enum without type parameters
//     whose variants all carry no data (variantsDeriveError).

import (
	"fmt"
	"slices"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
)

// LowerDerives walks the file's top-level nodes and lowers each
// `derive Iface for Type` declaration into top-level `*ast.ImplBlock` nodes.
// Type declarations pass through unchanged; the synthesized blocks appear where
// the derive declaration was written. Declarations without derives pass through
// untouched (as do top-level impl blocks, which the parser already emits as
// complete `*ast.ImplBlock` nodes); if nothing in the slice needs lowering the
// input slice is returned as-is.
//
// Lowered shapes:
//
//   - `derive Iface for Type` → the structural block synthesizeDeriveFor
//     produces, with the interface re-pointed at the derive entry's real
//     position.
//
// A `phrase` no build expanded at its site (ExpandDeclarations) is
// expanded here with none, as a file with no project: every path that
// prepares a file for analysis lowers it, and none may leave one.
func LowerDerives(nodes []ast.Node) ([]ast.Node, []TypeError) {
	return LowerDerivesWith(nodes, nil)
}

// LowerDerivesWith is LowerDerives for a file that may derive for a type
// another file declares: imported answers the declaration of a type the
// file does not declare, nil for none. A REPL input's file derives for a
// type an earlier input's file declares, as the inputs could when they
// were one file; the derived impl is the input's.
func LowerDerivesWith(nodes []ast.Node, imported func(name string) ast.Node) ([]ast.Node, []TypeError) {
	nodes = ExpandDeclarations(nodes, nil)
	var errs []TypeError
	out, changed := lowerNodeListDerives(nodes, imported, &errs)
	if !changed {
		return nodes, errs
	}
	return out, errs
}

func lowerNodeListDerives(nodes []ast.Node, imported func(name string) ast.Node, errs *[]TypeError) ([]ast.Node, bool) {
	decls := typeDeclsInNodeList(nodes)
	if imported != nil {
		for _, n := range nodes {
			if conf, ok := n.(*ast.ImplConformance); ok && conf.Derive && conf.Receiver != nil {
				name := TypeExprBaseName(conf.Receiver)
				if decls[name] == nil {
					if decl := imported(name); decl != nil {
						// A copy: the lowering marks the declaration it
						// derives for, and the other file's is not this
						// file's to mark.
						decls[name] = copyTypeDecl(decl)
					}
				}
			}
		}
	}
	seenDerives := map[string]map[string]bool{}
	var out []ast.Node
	changed := false
	index := sourceIndices(nodes)
	for i, n := range nodes {
		if conf, ok := n.(*ast.ImplConformance); ok && conf.Derive && conf.Receiver != nil {
			replacement := lowerTopLevelDerive(conf, nodes, index[i], decls, seenDerives, errs)
			if !changed {
				out = append(out, nodes[:i]...)
				changed = true
			}
			out = append(out, replacement...)
			continue
		}

		if changed {
			out = append(out, n)
		}
	}
	if !changed {
		return nodes, false
	}
	return out, true
}

// withJsonImport answers nodes with jsonImport when they derive ToJson or
// FromJson and lack it: after the imports a build prepends, so a file
// prepared before its prelude is added and one prepared after it hold the
// same imports in the same order.
func withJsonImport(nodes []ast.Node) []ast.Node {
	if !derivesJson(nodes) || hasJsonImport(nodes) {
		return nodes
	}
	at := 0
	for at < len(nodes) && isPreludeInjectLine(nodes[at].LineNum()) {
		at++
	}
	out := make([]ast.Node, 0, len(nodes)+1)
	out = append(out, nodes[:at]...)
	out = append(out, jsonImport())
	return append(out, nodes[at:]...)
}

// derivesJson reports whether nodes hold a `derive ToJson` or
// `derive FromJson`.
func derivesJson(nodes []ast.Node) bool {
	for _, n := range nodes {
		conf, ok := n.(*ast.ImplConformance)
		if !ok || !conf.Derive {
			continue
		}
		for _, iface := range conformanceInterfaces(conf) {
			if name := TypeExprBaseName(iface); name == "ToJson" || name == "FromJson" {
				return true
			}
		}
	}
	return false
}

// typeDeclsInNodeList maps each declared type name to its first declaration.
// The builder keeps the first and reports a later one as a redeclaration, so
// a derive lowered against a later one would build a body for a type the
// name does not denote.
func typeDeclsInNodeList(nodes []ast.Node) map[string]ast.Node {
	decls := map[string]ast.Node{}
	for _, n := range nodes {
		if name, ok := typeDeclName(n); ok && name != "" && decls[name] == nil {
			decls[name] = n
		}
	}
	return decls
}

// typeAliasInNodeList is the typealias named name among nodes, or nil.
func typeAliasInNodeList(nodes []ast.Node, name string) *ast.TypeAlias {
	for _, n := range nodes {
		if ta, ok := n.(*ast.TypeAlias); ok && ta.Name == name {
			return ta
		}
	}
	return nil
}

// conformanceText is a derive's interface list as written (`Debug, Equatable`).
func conformanceText(conf *ast.ImplConformance) string {
	ifaces := conformanceInterfaces(conf)
	parts := make([]string, len(ifaces))
	for i, iface := range ifaces {
		parts[i] = iface.TypeString()
	}
	return strings.Join(parts, ", ")
}

func lowerTopLevelDerive(conf *ast.ImplConformance, nodes []ast.Node, index int, decls map[string]ast.Node, seen map[string]map[string]bool, errs *[]TypeError) []ast.Node {
	addErr := func(line, col int, format string, args ...interface{}) {
		*errs = append(*errs, TypeError{Line: line, Col: col, Message: fmt.Sprintf(format, args...)})
	}
	recvName := TypeExprBaseName(conf.Receiver)
	if recvName == "" {
		addErr(conf.Line, conf.Col, "`derive` receiver must be a named type")
		return nil
	}
	decl := decls[recvName]
	if alias := typeAliasInNodeList(nodes, recvName); decl == nil && alias != nil {
		target := aliasTargetText(&Symbol{Node: alias})
		addErr(conf.Line, conf.Col, "`%s` is a typealias for `%s`; write `derive %s for %s`", recvName, target, conformanceText(conf), target)
		return nil
	}
	if decl == nil {
		addErr(conf.Line, conf.Col, "`derive ... for %s` must be written in the file that declares `%s`, or in that file's partner test file (its name with `_test` before `.nomi`)", conf.Receiver.TypeString(), recvName)
		return nil
	}

	var out []ast.Node
	for _, iface := range conformanceInterfaces(conf) {
		ifaceName := TypeExprBaseName(iface)
		line, col := typeExprPos(iface, conf.Line, conf.Col)
		if ifaceName == "" {
			addErr(line, col, "internal: derive declaration has an unresolvable interface name (parser should have rejected it)")
			continue
		}
		if seen[recvName] == nil {
			seen[recvName] = map[string]bool{}
		}
		if seen[recvName][ifaceName] {
			addErr(line, col, "duplicate `derive %s for %s` declaration", ifaceName, recvName)
			continue
		}
		seen[recvName][ifaceName] = true
		if !deriveSupported[ifaceName] {
			addErr(line, col, "`derive %s for %s`: `%s` is not an interface derive can write; derive writes %s", iface.TypeString(), recvName, iface.TypeString(), deriveSupportedDescription())
			continue
		}
		if _, optErrs := validateDeriveOptions(iface, conf.Options, conf.Line, conf.Col); len(optErrs) > 0 {
			*errs = append(*errs, optErrs...)
			continue
		}
		if ifaceName == "Variants" {
			if msg := variantsDeriveError(decl); msg != "" {
				addErr(line, col, "%s", msg)
				continue
			}
		}
		one := *conf
		one.Interface = iface
		one.Interfaces = nil
		appendDeriveDecorator(decl, &one)
		// The site is the `derive` STATEMENT (its own region, indexed by its
		// position in the pre-lowering node list), but the origin a
		// diagnostic reports is the declaration it names — that is the
		// source the programmer navigates to.
		site := synthSite{origin: synthOriginConformance, index: index, wrapping: wrappingDistincts(decls)}
		site.line, site.col = declPos(decl)
		foreign := typeDeclsInNodeList(nodes)[recvName] != decl
		if foreign {
			// A type another file declares: the derived impl's origin is
			// the derive itself, the one declaration of this file it
			// comes from.
			site.line, site.col = conf.Line, conf.Col
		}
		blocks := synthesizeDeriveFor(ifaceName, decl, one.Options, site)
		for _, n := range blocks {
			if block, ok := n.(*ast.ImplBlock); ok {
				// The header names the interface as written, at the
				// derive's position: it resolves through this file's
				// scope as a written header does, and counts as a use.
				block.Interface = iface
				block.Receiver = appliedDeriveReceiver(conf.Receiver, typeDeclTypeParams(decl), block.Line)
				block.WhereClauses = conf.WhereClauses
				if len(conf.Generics) > 0 {
					block.Generics = inheritedTypeParams(conf.Generics)
				}
			}
		}
		out = append(out, blocks...)
	}
	return out
}

func conformanceInterfaces(conf *ast.ImplConformance) []ast.TypeExpr {
	if len(conf.Interfaces) > 0 {
		return conf.Interfaces
	}
	if conf.Interface != nil {
		return []ast.TypeExpr{conf.Interface}
	}
	return nil
}

func typeExprPos(t ast.TypeExpr, fallbackLine, fallbackCol int) (int, int) {
	if t == nil {
		return fallbackLine, fallbackCol
	}
	switch v := t.(type) {
	case *ast.SimpleType:
		return v.Line, v.Col
	case *ast.GenericType:
		return v.Line, v.Col
	case *ast.QualifiedType:
		return v.ModuleLine, v.ModuleCol
	default:
		return t.LineNum(), fallbackCol
	}
}

// appendDeriveDecorator stamps a synthetic `@derive Iface` decorator onto a
// type declaration so a `derive Iface` conformance line is handled by the
// exact same downstream machinery as a hand-written derive. NOTE: `@derive`
// is not a SOURCE form (the parser rejects it); this synthetic
// `ast.Decorator{Name:"derive"}` is the ONLY producer of derive decorators,
// created here during lowering. The decorator node + its consumers
// (walkTypeDeclDecoratorArgs, CheckDeriveBounds, processTypeDeclDeriveDecorators,
// existingDerivedImpls, SynthesizeDerives) are this desugaring's target.
// Recording the derive demands directly here, without the synthetic
// decorator, would let the internal-only `@derive` handling be deleted.
//
// It is handled by the same downstream machinery as a hand-written derive — most
// importantly CheckDeriveBounds, which records the transitive
// `(Iface, component-type)` manifest demands the synthesized body dispatches
// through. The arg is the conformance line's interface type-expr (a real source
// position), so reference-recording / unused-import / go-to-def all land on the
// `derive Iface` text. The decorator's own position mirrors the
// conformance line; only its arg drives diagnostics (deriveArgName reads the
// arg).
func appendDeriveDecorator(decl ast.Node, conf *ast.ImplConformance) {
	dec := ast.Decorator{
		Name:    "derive",
		Args:    []ast.Node{conf.Interface},
		Options: conf.Options,
		Line:    conf.Line,
		Col:     conf.Col,
	}
	switch d := decl.(type) {
	case *ast.StructDef:
		d.Decorators = append(d.Decorators, dec)
	case *ast.EnumDef:
		d.Decorators = append(d.Decorators, dec)
	case *ast.TypeDef:
		d.Decorators = append(d.Decorators, dec)
	case *ast.ExternType:
		d.Decorators = append(d.Decorators, dec)
	}
}

// inheritedTypeParams returns the derive declaration's type parameters
// for use as a synthesized block's Generics. The slice is copied (the
// TypeParam structs are values; their Bounds type-exprs are shared) so callers
// can adjust the block without aliasing the derive node's slice.
// appliedDeriveReceiver is the receiver a derived impl block's header names.
// `derive FromJson for Pair` names a generic type bare, and the header
// applies it to the declaration's own type parameters, `Pair<T>`, as a
// hand-written `impl FromJson for Pair<T>` does. An interface whose functions
// take no `self` parameter (FromJson's `from_json(json: Json) -> Result<self,
// Json.ShapeError>`) reads `self` off the header alone, and a bare `Pair` made
// it the unapplied type, which no function returning `Pair<T>` matched. A
// receiver written with arguments, or a type with no parameters, is kept as
// written. The arguments sit at the block's synthesized line, so they name
// nothing in the source.
func appliedDeriveReceiver(recv ast.TypeExpr, params []ast.TypeParam, line int) ast.TypeExpr {
	if len(params) == 0 {
		return recv
	}
	apply := func(name string, col int) *ast.GenericType {
		args := make([]ast.TypeExpr, len(params))
		for i, tp := range params {
			args[i] = &ast.SimpleType{Name: tp.Name, Line: line, Col: 1}
		}
		return &ast.GenericType{Name: name, Params: args, Line: recv.LineNum(), Col: col}
	}
	switch r := recv.(type) {
	case *ast.SimpleType:
		g := apply(r.Name, r.Col)
		g.Span = r.Span
		return g
	case *ast.QualifiedType:
		if m, ok := r.Member.(*ast.SimpleType); ok {
			q := *r
			g := apply(m.Name, m.Col)
			g.Line, g.Span = m.Line, m.Span
			q.Member = g
			return &q
		}
	}
	return recv
}

func inheritedTypeParams(tps []ast.TypeParam) []ast.TypeParam {
	if len(tps) == 0 {
		return nil
	}
	return append([]ast.TypeParam(nil), tps...)
}

// ImportedTypeDecl answers, for a file's nodes, the declaration of a type
// one of its imports names by name from another file of the program, or
// nil: fileNodes answers that file's top-level nodes by module key. It is
// what LowerDerivesWith reads for a type a REPL input derives for and an
// earlier input declares.
func ImportedTypeDecl(nodes []ast.Node, fileNodes func(key string) ([]ast.Node, bool)) func(name string) ast.Node {
	return func(name string) ast.Node {
		for _, n := range nodes {
			imp, ok := n.(*ast.ImportStmt)
			if !ok {
				continue
			}
			named := false
			for i, id := range imp.Names {
				if i < len(imp.Aliases) && imp.Aliases[i] != nil {
					continue
				}
				if ti, ok := id.(*ast.TypeIdent); ok && ti.Name == name {
					named = true
				}
			}
			if !named {
				continue
			}
			var path []string
			for _, seg := range imp.ModulePath {
				switch id := seg.(type) {
				case *ast.Ident:
					path = append(path, id.Name)
				case *ast.TypeIdent:
					path = append(path, id.Name)
				}
			}
			decls, ok := fileNodes(strings.Join(path, "/"))
			if !ok {
				continue
			}
			if decl := typeDeclsInNodeList(decls)[name]; decl != nil {
				return decl
			}
		}
		return nil
	}
}

// copyTypeDecl is a shallow copy of a type declaration whose decorators a
// derive lowering may add to without touching decl's.
func copyTypeDecl(decl ast.Node) ast.Node {
	switch d := decl.(type) {
	case *ast.StructDef:
		c := *d
		c.Decorators = slices.Clip(c.Decorators)
		return &c
	case *ast.EnumDef:
		c := *d
		c.Decorators = slices.Clip(c.Decorators)
		return &c
	case *ast.TypeDef:
		c := *d
		c.Decorators = slices.Clip(c.Decorators)
		return &c
	case *ast.ExternType:
		c := *d
		c.Decorators = slices.Clip(c.Decorators)
		return &c
	}
	return decl
}
