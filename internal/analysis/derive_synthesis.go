package analysis

import (
	"fmt"
	"slices"
	"strconv"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/format"
)

// deriveSupportedList lists the interfaces `derive` can synthesize, in the
// order of spec §12's *Derivable interfaces* table.
//
// Use a map for O(1) membership but keep the canonical list as a slice so the
// "unknown protocol" error message can name the supported set in deterministic
// order.
var deriveSupportedList = []string{"Equatable", "Hashable", "Comparable", "Debug", "Display", "ToJson", "FromJson", "Variants"}

var deriveSupported = func() map[string]bool {
	m := make(map[string]bool, len(deriveSupportedList))
	for _, name := range deriveSupportedList {
		m[name] = true
	}
	return m
}()

// deriveProtocolHomeModule maps each derivable protocol to its stdlib home
// module. Used by the derive-arg scope check (walkTypeDeclDecoratorArgs) to
// suggest the exact import in its diagnostic: a `@derive Comparable` arg
// names `Comparable` in visible source text, so the file must have it in
// scope — "`Comparable` is not in scope — import `std::comparable.Comparable`".
// Debug is exempt (compiler-known universally: every type is Debug-conformant,
// synthesis is automatic, and the impl headers resolve without the name).
var deriveProtocolHomeModule = map[string]string{
	"Equatable":  "std/equatable",
	"Hashable":   "std/hashable",
	"Comparable": "std/comparable",
	"Display":    "std/display",
	"Debug":      "std/debug",
	"ToJson":     "std/json",
	"FromJson":   "std/json",
	"Variants":   "std/variants",
}

// synthSupportNames is the closed set of names synthesized derive /
// universal-Debug code may reference beyond the receiver type's own
// fields and variants: the five protocol interfaces (recursion callees
// like `Equatable.equal(...)`), the `Ordering` enum (Comparable
// signatures + the qualifier of `Ordering.Less` value/pattern refs), the
// Bool singletons (Equatable bodies), and the primitive result types.
// Synthesized code is compiler output — these names resolve through the
// compiler-known route, never through the deriving file's imports, so the
// checker suppresses its undefined-name diagnostics for exactly this set
// at synthesized positions (and ONLY this set: any other unresolved name
// in a synthesized body still errors loudly, keeping the synthesizer-bug
// net intact).
//
// The `Ordering` *variants* (Equal/Less/Greater) are deliberately absent:
// synthesized code names them qualified as `Ordering.Less`, so they
// resolve as member access on `Ordering` (already in this set) rather
// than as bare names — which is exactly what lets them stay out of the
// prelude. The Bool singletons True/False are still bare (Bool's variants
// remain prelude-exported), so they keep their entries.
//
// `Json` and `Json.ShapeError` are absent too: derived code names them
// through the hidden `json$` import (jsonType).
var synthSupportNames = map[string]bool{
	"Equatable":  true,
	"Comparable": true,
	"Hashable":   true,
	"Display":    true,
	"Debug":      true,
	"ToJson":     true,
	"FromJson":   true,
	"Variants":   true,
	"Result":     true,
	"Map":        true,
	"maps":       true,
	"Ok":         true,
	"Err":        true,
	"Some":       true,
	"None":       true,
	"Ordering":   true,
	"True":       true,
	"False":      true,
	"String":     true,
	"Int":        true,
	"Bool":       true,
}

type deriveOptions struct {
	RenameAll string
}

func defaultDeriveOptions() deriveOptions {
	return deriveOptions{RenameAll: "Snake"}
}

func validateDeriveOptions(ifaceName string, options ast.Node, line, col int) (deriveOptions, []TypeError) {
	opts := defaultDeriveOptions()
	if options == nil {
		return opts, nil
	}
	if ifaceName != "ToJson" && ifaceName != "FromJson" {
		return opts, []TypeError{{Line: line, Col: col, Message: fmt.Sprintf("`derive %s` does not accept options", ifaceName)}}
	}
	lit, ok := options.(*ast.StructLit)
	if !ok || lit.TypeName == nil {
		return opts, []TypeError{{Line: line, Col: col, Message: fmt.Sprintf("`derive %s` options must be `%s.Options{...}`", ifaceName, ifaceName)}}
	}
	want := ifaceName + ".Options"
	if lit.TypeName.TypeString() != want {
		return opts, []TypeError{{Line: line, Col: col, Message: fmt.Sprintf("`derive %s` options must use `%s`, got `%s`", ifaceName, want, lit.TypeName.TypeString())}}
	}
	seen := map[string]bool{}
	var errs []TypeError
	for _, field := range lit.Fields {
		if seen[field.Name] {
			errs = append(errs, TypeError{Line: field.Line, Col: field.Col, Message: fmt.Sprintf("duplicate derive option `%s`", field.Name)})
			continue
		}
		seen[field.Name] = true
		switch field.Name {
		case "rename_all":
			caseName, ok := jsonCaseOptionName(field.Value)
			if !ok {
				errs = append(errs, TypeError{Line: field.Line, Col: field.Col, Message: "`rename_all` must be a `Json.Case` variant such as `Json.Case.Camel`"})
				continue
			}
			opts.RenameAll = caseName
		default:
			errs = append(errs, TypeError{Line: field.Line, Col: field.Col, Message: fmt.Sprintf("unknown derive option `%s` for `%s`", field.Name, want)})
		}
	}
	return opts, errs
}

func parseDeriveOptionsForSynthesis(ifaceName string, options ast.Node) deriveOptions {
	opts, _ := validateDeriveOptions(ifaceName, options, 0, 0)
	return opts
}

func jsonCaseOptionName(n ast.Node) (string, bool) {
	parts := valuePathParts(n)
	switch len(parts) {
	case 1:
		return jsonCaseVariantName(parts[0])
	case 3:
		if parts[0] == "Json" && parts[1] == "Case" {
			return jsonCaseVariantName(parts[2])
		}
	}
	return "", false
}

func jsonCaseVariantName(name string) (string, bool) {
	switch name {
	case "Snake", "Camel", "Pascal", "Kebab", "ScreamingSnake":
		return name, true
	default:
		return "", false
	}
}

func valuePathParts(n ast.Node) []string {
	switch v := n.(type) {
	case *ast.TypeIdent:
		if v.Name == "" {
			return nil
		}
		return strings.Split(v.Name, ".")
	case *ast.Ident:
		if v.Name == "" {
			return nil
		}
		return strings.Split(v.Name, ".")
	case *ast.FieldAccess:
		if v.Field == nil {
			return nil
		}
		parts := valuePathParts(v.Object)
		if len(parts) == 0 {
			return nil
		}
		return append(parts, v.Field.Name)
	default:
		return nil
	}
}

// Synthesized AST nodes need positions that never alias parser output and
// never alias each other. Real source positions are 1-based lines always well
// below 2^30, so synthesized nodes reserve a disjoint band starting at
// synthLineBase. The analyzer's References / Definitions maps key by Pos, and
// without disjoint positions every node inside one synthesized FuncDef would
// share the type-decl's (line, col) and clobber each other (and the type
// decl's own symbol). Each synthesized FuncDef therefore gets its own SLOT —
// a range synthLineStride lines wide — and uniquifyPositions assigns cols 1,
// 2, 3, … within it.
//
// # The slot is a pure function of the declaration, not of execution history
//
// A slot drawn from a process-wide counter would vary with the order files
// are synthesized in, with the prelude-inject path drawing from the same
// counter, and with concurrency (LSP fan-out). Two observable consequences: a
// checker diagnostic that names a different line number on every run, and a
// lowering that is NOT reproducible, because a `case` inside a synthesized
// Debug body carries a synth-band line into its no-match fault.
//
// So the slot is derived from WHAT is being synthesized: the declaration's
// index among its file's top-level nodes, and which protocol is being
// synthesized for it. Both are facts about the source, so the same source
// yields the same positions in every process, under any goroutine
// interleaving, in any file order. Nothing has to be serialized to get there,
// which is why this is preferred over scoping a counter to the build.
//
// Uniqueness is by construction rather than by probability: two declarations
// in one file have different indices, and one declaration's several
// synthesized impls have different kinds. It is a PER-FILE guarantee, which is
// the scope that matters — References / Definitions are per-FileAnalysis. The
// one structure shared ACROSS files is the prelude-import clone cache, and it
// gets its own reserved region below so it cannot collide with any file.
//
// # The slot space is bounded, and that is a fix rather than a limitation
//
// The old counter was unbounded: a long-lived LSP session re-synthesizes on
// every keystroke, so after ~2^18 draws its lines passed 2^32 — and
// protocol.Position.Line is a uint32, so a leaked position would wrap into
// something IsSynthesizedLine reads as REAL source. Every slot below stays
// under 2^32.
const (
	synthLineBase   = 1 << 30
	synthLineStride = 16384
	// (1<<31 - synthLineBase) / synthLineStride — every slot's base line
	// stays below 2^31, i.e. inside a 32-bit signed int. That bound is not
	// cosmetic. A synthesized `case`'s line reaches `rt.NoCaseMatchError(line)`
	// as an `int`, which is 32 bits on a 32-bit GOARCH;
	// protocol.Position.Line is a uint32 besides.
	synthSlotCount = 65536
	// One region per synthesis origin (see synthOrigin). Regions are
	// disjoint, so two origins cannot alias no matter what indices they
	// hand out.
	synthRegionSize = synthSlotCount / int(synthOriginEnd)
	// Indices per region. 2730 is more top-level nodes than the largest
	// file in this repo has (its longest is 1398 LINES); the modulo in
	// synthSlot keeps a pathological file inside the band rather than
	// letting it walk out of it.
	synthIndexCap = synthRegionSize / synthKindCount
)

// synthOrigin names WHERE a synthesized node came from. Each origin indexes
// its own space — a file's top-level nodes, a file's `derive` statements, the
// prelude's re-exports — and those three spaces are unrelated, so each gets a
// disjoint region.
type synthOrigin int

const (
	// synthOriginDecl is the `@derive`-decorator and universal-default-Debug
	// path, indexed by the declaration's position among its file's top-level
	// nodes.
	synthOriginDecl synthOrigin = iota
	// synthOriginConformance is the top-level `derive Iface for T` statement
	// path, indexed by the statement's position in the PRE-lowering node
	// list. It needs its own region rather than sharing synthOriginDecl's:
	// lowering removes the statement from the list, so the two passes that
	// run afterwards index a SHORTER slice and the same integer means a
	// different node.
	synthOriginConformance
	// synthOriginPrelude is the prelude-import clone cache, indexed by the
	// clone's position in prelude.nomi's own statement list. Its own region
	// for a stronger reason than the others: the cache hands the SAME
	// pointers to every file in the build, while a per-file index is only a
	// per-file guarantee, so a shared region would let one clone collide
	// with some file's own synthesized impl.
	synthOriginPrelude
	synthOriginEnd
)

// synthKind names which impl is being synthesized for one site. One slot per
// kind, so a type that derives four protocols gets four disjoint ranges and no
// arithmetic decides which.
type synthKind int

const (
	synthKindEquatable synthKind = iota
	synthKindHashable
	synthKindComparable
	synthKindDebug
	synthKindDisplay
	synthKindToJson
	synthKindFromJson
	synthKindVariants
	// synthKindAutoDebug is the universal-default Debug pass. It is a
	// separate slot from synthKindDebug even though the two never fire for
	// one declaration (SynthesizeUniversalDebug skips types that already
	// have an explicit Debug), so disjointness does not depend on that skip
	// staying correct.
	synthKindAutoDebug
	synthKindEnd
)

const synthKindCount = int(synthKindEnd)

// synthSlot is the whole scheme: a base line that is a pure function of what
// is being synthesized and nothing else.
func synthSlot(origin synthOrigin, index int, k synthKind) int {
	slot := int(origin)*synthRegionSize + (index%synthIndexCap)*synthKindCount + int(k)
	return synthLineBase + slot*synthLineStride
}

// synthSite identifies the declaration an impl is being synthesized FOR.
// Everything about a synthesized position is a pure function of it.
type synthSite struct {
	origin synthOrigin
	// index is the 0-based index within the origin's own space. Unique
	// there by construction.
	index int
	// line and col are the DECLARATION's own source position. They are not
	// part of the slot arithmetic; they are what a diagnostic about the
	// synthesized impl reports, since the impl has no navigable position of
	// its own. See ast.ImplBlock.SynthOriginLine.
	line int
	col  int
	// wrapping names the file's wrapping distinct types (`type Id Int`). A
	// synthesized Display/Debug arm for `embeds Id` rebuilds the `Id` from the
	// inner value the variant pattern binds, so the enum renders the embedded
	// value as the embedded type renders itself (`Id(5)`, not `5`).
	wrapping map[string]bool
}

// wrappingDistincts is the set of wrapping distinct types among a file's
// declarations. See synthSite.wrapping.
func wrappingDistincts(decls map[string]ast.Node) map[string]bool {
	out := map[string]bool{}
	for name, n := range decls {
		if td, ok := n.(*ast.TypeDef); ok && td.InnerTypeExpr != nil && !td.Subtype {
			out[name] = true
		}
	}
	return out
}

// base is the first line of this site's slot for kind k.
func (s synthSite) base(k synthKind) int { return synthSlot(s.origin, s.index, k) }

// synthPreludeBase is the slot for the i'th cloned prelude import statement.
func synthPreludeBase(i int) int {
	return synthSlot(synthOriginPrelude, i, synthKindEquatable)
}

// isPreludeInjectLine reports whether line lies in the band synthPreludeBase
// allocates from: the line of a prelude import a project build prepended to
// a user file.
func isPreludeInjectLine(line int) bool {
	lo := synthLineBase + int(synthOriginPrelude)*synthRegionSize*synthLineStride
	return line >= lo && line < lo+synthRegionSize*synthLineStride
}

// IsPreludeImport reports whether s is one of the prelude imports a build
// prepended to a user file, rather than an import its source writes or an
// expansion's hidden import (whose alias holds a `$`).
func IsPreludeImport(s *ast.ImportStmt) bool {
	return isPreludeInjectLine(s.Line) && s.ModuleAlias == nil
}

// IsSynthesizedLine reports whether a (1-based) source line falls in the
// synthesized-position band that derive synthesis allocates from. Callers
// that walk fa.Definitions or References across an entire file may want to
// skip these so synthesized symbols (e.g., the inner-destructure binding
// in a synth Debug body) don't surface as user-visible defs.
func IsSynthesizedLine(line int) bool {
	return line >= synthLineBase
}

// SynthesizeDerives walks the file's top-level nodes, processes each type
// decl's `@derive` decorators, and returns a node list with synthesized
// `impl` blocks appended. The original input slice is not mutated.
//
// Validation errors (unknown interface, duplicate interface on one decl,
// non-derive decorator that slipped past the parser gate) are returned in
// the second slice; callers attach them to the appropriate FileAnalysis's
// TypeErrors slice. Each supported interface dispatches to a per-protocol
// synthesizer (Equatable / Hashable / Comparable / Debug), each of which
// emits a full structural body.
//
// Idempotent: calling SynthesizeDerives twice on the same slice produces
// the same extended slice the second time around. The front end
// (internal/frontend's Checker.Prepare) calls SynthesizeDerives once before
// analysis; BuildProject also runs it on each discovered file's nodes
// (because the analyzer's LSP callers reach BuildProject directly without
// going through the front end).
// The idempotency comes from existingDerivedImpls below, which records
// (typeName, ifaceName) pairs already synthesized in the input. That
// scan also distinguishes user-written collisions (manual `impl Iface
// for T` block alongside `derive Iface`) and surfaces them as compile errors per
// spec §12 *Derive*.
func SynthesizeDerives(nodes []ast.Node) ([]ast.Node, []TypeError) {
	prior := existingDerivedImpls(nodes)
	wrapping := wrappingDistincts(typeDeclsInNodeList(nodes))
	var synthesized []ast.Node
	var errs []TypeError
	index := sourceIndices(nodes)
	for i, n := range nodes {
		site := synthSiteOf(index[i], n)
		site.wrapping = wrapping
		decls, decErrs := processTypeDeclDeriveDecorators(n, site, prior)
		synthesized = append(synthesized, decls...)
		errs = append(errs, decErrs...)
	}
	if len(synthesized) == 0 {
		return nodes, errs
	}
	// APPEND only. SynthesizeUniversalDebug runs on this slice next and
	// derives its own slots from the same top-level indices, so prepending
	// here would shift every declaration into a different slot between the
	// two passes.
	out := make([]ast.Node, 0, len(nodes)+len(synthesized))
	out = append(out, nodes...)
	out = append(out, synthesized...)
	return out, errs
}

// sourceIndices answers each node's index among the nodes the file's source
// wrote. A prelude import a project build prepends to a user file takes no
// index, so a declaration's synthesized positions are the same whether its
// file was synthesized before the build prepended them (the front end's and
// the language server's entry) or after (every other file of the build).
func sourceIndices(nodes []ast.Node) []int {
	out := make([]int, len(nodes))
	next := 0
	for i, n := range nodes {
		out[i] = next
		if imp, ok := n.(*ast.ImportStmt); ok && isPreludeInjectLine(imp.Line) {
			continue
		}
		next++
	}
	return out
}

// synthSiteOf builds the site for the declaration at top-level index i.
func synthSiteOf(i int, n ast.Node) synthSite {
	s := synthSite{origin: synthOriginDecl, index: i}
	s.line, s.col = declPos(n)
	return s
}

// declPos is a type declaration's own source position — what a diagnostic
// about an impl synthesized for it should name. Zero for anything else.
func declPos(n ast.Node) (int, int) {
	switch d := n.(type) {
	case *ast.StructDef:
		return d.Line, d.Col
	case *ast.EnumDef:
		return d.Line, d.Col
	case *ast.TypeDef:
		return d.Line, d.Col
	case *ast.ExternType:
		return d.Line, d.Col
	}
	return 0, 0
}

// priorDeriveImpls partitions in-slice `impl Iface for T` blocks that target
// `@derive`d types into two buckets: those previously synthesized by this
// pass (`synth` — distinguished by the disjoint synthLineBase position
// band stamped by uniquifyPositions) and those the user wrote by hand
// (`manual`). Idempotency consults `synth`; collision diagnostics consult
// `manual`. Keying by (typeName, ifaceName) lets the per-decl walker look
// each pair up in O(1).
type priorDeriveImpls struct {
	synth  map[string]map[string]bool         // (typeName, ifaceName) already covered by a synthesized FuncDef
	manual map[string]map[string]*ast.FuncDef // (typeName, ifaceName) → user-written colliding impl
}

// existingDerivedImpls scans `nodes` for `impl Iface for T` blocks
// targeting a `@derive`d type — i.e. name an interface <Iface> that
// is one of the supported derivable protocols, and whose receiver type
// names a struct/enum/typedef in the same file that
// ALSO carries `@derive <Iface>`. Returns a priorDeriveImpls that
// separates synthesized matches (used for idempotency) from user-written
// matches (used for spec §12 *Derive* collision errors).
//
// Synth-band detection: every synthesized FuncDef's Line lands at
// `synthLineBase + k*16384` (see nextSynthBase / uniquifyPositions).
// Real source positions are 1-based and far below 2^30. So `fn.Line >=
// synthLineBase` is a reliable origin marker; user-written impls land in
// the `synth` bucket only by collision with that band, which a real
// source file cannot reach (32k cols × 1<<30/16384 lines worth of
// header).
//
// This shape handles the front-end-then-analyzer call sequence:
// SynthesizeDerives runs once in internal/frontend's Checker.Prepare,
// extending the slice; BuildProject's own call then sees the same slice and detects
// "already done" via `synth`. A user-written `impl Iface for T { fn ... }` for a
// `@derive`d type — which must collide because both register the same
// dispatch tuple — lands in `manual` and produces a targeted compile
// error rather than slipping past the synthesizer's skip and emerging
// later as "no impl found" or as silent override.
func existingDerivedImpls(nodes []ast.Node) priorDeriveImpls {
	// Index type-decl names that carry `@derive <Iface>` so we can match
	// them against subsequent `impl <Iface> for T` blocks.
	derived := map[string]map[string]bool{} // typeName → ifaceName → seen
	for _, n := range nodes {
		var name string
		var decs []ast.Decorator
		switch d := n.(type) {
		case *ast.StructDef:
			name, decs = d.Name, d.Decorators
		case *ast.EnumDef:
			name, decs = d.Name, d.Decorators
		case *ast.TypeDef:
			name, decs = d.Name, d.Decorators
		case *ast.ExternType:
			name, decs = d.Name, d.Decorators
		default:
			continue
		}
		if name == "" {
			continue
		}
		for i := range decs {
			d := &decs[i]
			if d.Name != "derive" {
				continue
			}
			for _, arg := range d.Args {
				if t, ok := arg.(*ast.SimpleType); ok && deriveSupported[t.Name] {
					if derived[name] == nil {
						derived[name] = map[string]bool{}
					}
					// Marker only — the second pass below decides whether
					// to skip based on a matching `impl Iface for T` block already
					// being present.
					derived[name][t.Name] = true
				}
			}
		}
	}
	// Now scan impls that name a derivable protocol and whose receiver matches
	// one of those `@derive`d type-decl names. Bucket each match by origin
	// (synth band vs source position). Impls take the block form
	// `impl Iface for T { fn }` (what synthesis now emits AND what
	// hand-written stdlib + user code use).
	out := priorDeriveImpls{
		synth:  map[string]map[string]bool{},
		manual: map[string]map[string]*ast.FuncDef{},
	}
	// record buckets one (typeName, ifaceName) pair, gated by the derive
	// index; `line` decides synth vs manual, `manualFn` is the FuncDef the
	// collision diagnostic points at (the impl block's method item).
	record := func(typeName, ifaceName string, line int, manualFn *ast.FuncDef) {
		if !deriveSupported[ifaceName] || !derived[typeName][ifaceName] {
			return
		}
		if line >= synthLineBase {
			if out.synth[typeName] == nil {
				out.synth[typeName] = map[string]bool{}
			}
			out.synth[typeName][ifaceName] = true
			return
		}
		if out.manual[typeName] == nil {
			out.manual[typeName] = map[string]*ast.FuncDef{}
		}
		// First-wins: if a file lists multiple manual impls for the same
		// (T, Iface), the duplicate-method check elsewhere catches the
		// second; we just need one to attach the collision diagnostic to.
		if _, dupe := out.manual[typeName][ifaceName]; !dupe {
			out.manual[typeName][ifaceName] = manualFn
		}
	}
	for _, n := range nodes {
		block, ok := n.(*ast.ImplBlock)
		if !ok || block.Interface == nil {
			continue
		}
		recvName := TypeExprBaseName(block.Receiver)
		ifaceName := TypeExprBaseName(block.Interface)
		if recvName == "" || ifaceName == "" {
			continue
		}
		if _, isDerivedType := derived[recvName]; !isDerivedType {
			continue
		}
		record(recvName, ifaceName, block.Line, firstFuncDefItem(block))
	}
	return out
}

// firstFuncDefItem returns the first `fn` item in an impl block, or nil for an
// bodyless impl. Used to point a collision diagnostic at a manual
// impl method when one exists.
func firstFuncDefItem(ib *ast.ImplBlock) *ast.FuncDef {
	if ib == nil {
		return nil
	}
	for _, item := range ib.Items {
		if fn, ok := item.(*ast.FuncDef); ok {
			return fn
		}
	}
	return nil
}

// builderSynthesizeDerives is the per-builder shim retained for the
// BuildFileWithStdlib → buildModule path. The free function above is the
// canonical entrypoint everywhere else.
func (b *builder) SynthesizeDerives(nodes []ast.Node) []ast.Node {
	out, errs := SynthesizeDerives(nodes)
	b.file.TypeErrors = append(b.file.TypeErrors, errs...)
	return out
}

// processTypeDeclDeriveDecorators returns synthesized FuncDef nodes for any
// `@derive` decorators on the given type-decl, plus any validation errors
// hit (unknown interface, duplicates, malformed args, manual-impl
// collisions per spec §12 *Derive*). Returns (nil, nil) for non-type nodes or
// nodes without decorators. The `prior` info — produced by
// existingDerivedImpls — short-circuits emission for (typeName,
// ifaceName) pairs already covered by a previously-synthesized impl, and
// surfaces collisions where the user wrote a manual `impl Iface for T` block
// alongside `@derive Iface`. Validation still runs for skipped pairs so
// duplicate-arg errors fire even on the second call.
func processTypeDeclDeriveDecorators(n ast.Node, site synthSite, prior priorDeriveImpls) ([]ast.Node, []TypeError) {
	var typeName string
	var decorators []ast.Decorator

	switch d := n.(type) {
	case *ast.StructDef:
		typeName, decorators = d.Name, d.Decorators
	case *ast.EnumDef:
		typeName, decorators = d.Name, d.Decorators
	case *ast.TypeDef:
		typeName, decorators = d.Name, d.Decorators
	case *ast.ExternType:
		typeName, decorators = d.Name, d.Decorators
	default:
		return nil, nil
	}
	if len(decorators) == 0 {
		return nil, nil
	}

	var out []ast.Node
	var errs []TypeError
	// Track interfaces seen across all `@derive` decorators on this decl —
	// `@derive Eq @derive Eq` (stacked form) and `@derive Eq, Eq` (comma form)
	// must both surface as duplicates.
	seenIfaces := map[string]bool{}

	for i := range decorators {
		dec := &decorators[i]
		if dec.Name != "derive" {
			// The parser gates type-decl decorators to `@derive`. Anything else
			// reaching here would mean the parser gate broke; record an
			// analyzer-side error rather than silently ignoring so the
			// regression is visible.
			errs = append(errs, TypeError{
				Line:    dec.Line,
				Col:     dec.Col,
				Message: fmt.Sprintf("decorator '@%s' on type '%s': only @derive is supported on type declarations", dec.Name, typeName),
			})
			continue
		}
		if len(dec.Args) == 0 {
			errs = append(errs, TypeError{
				Line:    dec.Line,
				Col:     dec.Col,
				Message: fmt.Sprintf("@derive on type '%s' requires at least one interface argument", typeName),
			})
			continue
		}
		for _, arg := range dec.Args {
			ifaceName, argLine, argCol := deriveArgName(arg, dec)
			if ifaceName == "" {
				errs = append(errs, TypeError{
					Line:    argLine,
					Col:     argCol,
					Message: fmt.Sprintf("@derive arg on type '%s' must be an interface name (PascalCase)", typeName),
				})
				continue
			}
			if !deriveSupported[ifaceName] {
				errs = append(errs, TypeError{
					Line:    argLine,
					Col:     argCol,
					Message: fmt.Sprintf("@derive %s on type '%s': unknown derivable protocol (v1 supports %s)", ifaceName, typeName, deriveSupportedDescription()),
				})
				continue
			}
			if seenIfaces[ifaceName] {
				errs = append(errs, TypeError{
					Line:    argLine,
					Col:     argCol,
					Message: fmt.Sprintf("duplicate @derive %s on type '%s'", ifaceName, typeName),
				})
				continue
			}
			seenIfaces[ifaceName] = true
			if _, optErrs := validateDeriveOptions(ifaceName, dec.Options, argLine, argCol); len(optErrs) > 0 {
				errs = append(errs, optErrs...)
				continue
			}

			// Spec §12 *Derive*: a manual `impl Iface for T { fn ... }` alongside
			// `@derive Iface` on the same type is a compile error.
			// Surface it here and skip emission so the analyzer's
			// duplicate-method validation doesn't pile a misleading
			// "duplicate equals fn" diagnostic on top.
			if prior.manual != nil {
				if manualFn, hit := prior.manual[typeName][ifaceName]; hit && manualFn != nil {
					errs = append(errs, TypeError{
						Line: argLine,
						Col:  argCol,
						Message: fmt.Sprintf(
							"@derive %s on type '%s' collides with manual impl %s for %s (fn %s at %d:%d) — remove one of the two",
							ifaceName, typeName, ifaceName, typeName, manualFn.Name, manualFn.Line, manualFn.Col,
						),
					})
					continue
				}
			}

			// Skip emission if a previous SynthesizeDerives call already
			// added the impl block for this (type, iface) pair. The
			// validation above (duplicates, unknowns) still ran, so users
			// continue to see those errors on every pass.
			if prior.synth != nil && prior.synth[typeName][ifaceName] {
				continue
			}
			out = append(out, synthesizeDeriveFor(ifaceName, n, dec.Options, site)...)
		}
	}
	return out, errs
}

// synthesizeDeriveFor dispatches to the per-protocol synthesizer for a
// validated (supported) interface name. Each synthesizer emits a full
// structural body (Equatable / Hashable / Comparable / Debug).
func synthesizeDeriveFor(ifaceName string, typeNode ast.Node, options ast.Node, site synthSite) []ast.Node {
	typeNode = withoutRepeatedNames(typeNode)
	var fns []ast.Node
	opts := parseDeriveOptionsForSynthesis(ifaceName, options)
	switch ifaceName {
	case "Equatable":
		fns = synthesizeDeriveEquatable(typeNode, site)
	case "Hashable":
		fns = synthesizeDeriveHashable(typeNode, site)
	case "Comparable":
		fns = synthesizeDeriveComparable(typeNode, site)
	case "Debug":
		fns = synthesizeDeriveDebug(typeNode, site, synthKindDebug)
	case "Display":
		fns = synthesizeDeriveDisplay(typeNode, site)
	case "ToJson":
		fns = synthesizeDeriveToJson(typeNode, opts, site)
	case "FromJson":
		fns = synthesizeDeriveFromJson(typeNode, opts, site)
	case "Variants":
		fns = synthesizeDeriveVariants(typeNode, site)
	default:
		// deriveSupported gate above guarantees this is unreachable; kept as
		// a belt-and-braces guard so a future addition to deriveSupported
		// without a matching case here surfaces immediately rather than
		// silently emitting nothing.
		return nil
	}
	return wrapSynthAsImplBlocks(fns, ifaceName, site)
}

// wrapSynthAsImplBlocks wraps each synthesized method FuncDef into
// the equivalent block-form `*ast.ImplBlock`, so synthesis emits the SAME shape
// hand-written code uses — `@derive` and universal Debug produce `impl Iface for
// T { fn }` blocks. The interface comes from the caller-supplied
// ifaceName, the receiver from the FuncDef's first param type except for
// receiver-less constructor interfaces such as FromJson, whose receiver is
// recovered from `Result<Receiver, Json.ShapeError>`, and Variants, whose
// `variants()` takes nothing and returns `List<Receiver>`. Generics are COPIED onto the block
// header (so the receiver `Box<T>` resolves through the block) AND kept on the
// FuncDef (checkImplBlock checks each item via checkFunc, which reads
// fn.TypeParams to bring T into scope; the generic-derive tests also read the
// bound off fn.TypeParams). The block inherits the FuncDef's synth-band position
// so synth-vs-user origin detection (Line >= synthLineBase) and orphan-rule
// home-module attribution keep working; the FuncDef item keeps its AutoSynth
// flag for Debug precedence. Param-less FuncDefs (and any non-FuncDef node)
// pass through unchanged.
func wrapSynthAsImplBlocks(nodes []ast.Node, ifaceName string, site synthSite) []ast.Node {
	out := make([]ast.Node, 0, len(nodes))
	for _, n := range nodes {
		fn, ok := n.(*ast.FuncDef)
		if !ok {
			out = append(out, n) // not a synth method — leave as-is
			continue
		}
		receiver := synthImplReceiver(fn, ifaceName)
		if receiver == nil {
			out = append(out, n)
			continue
		}
		generics := fn.TypeParams
		if len(fn.Params) == 0 || ifaceName == "FromJson" {
			// A function with no self-position parameter reads `self` off
			// the header, so its `T` must be the header's: one of its own
			// would be a second, distinct `T`, and `Result<Pair<T>, ...>`
			// would match no `self` the header applies. The header alone
			// declares them, as in a hand-written `impl FromJson for
			// Pair<T> where T: FromJson`.
			fn.TypeParams = nil
		}
		out = append(out, &ast.ImplBlock{
			// Header interface from the caller's protocol name; receiver from the
			// method's first param type. The interface node reuses the fn's
			// (already-uniquified) synth-band position — aliasing within the
			// synth band is filtered by IsSynthesizedLine, so it never surfaces.
			Interface: &ast.SimpleType{Name: ifaceName, Line: fn.Line, Col: fn.Col},
			Receiver:  receiver,
			Generics:  generics,
			Items:     []ast.Node{fn},
			Line:      fn.Line,
			Col:       fn.Col,
			// Where a diagnostic about this block should point. The block's
			// own position is in the synth band and names nothing a
			// programmer can navigate to; the declaration it was synthesized
			// for is real source.
			SynthOriginLine: site.line,
			SynthOriginCol:  site.col,
		})
	}
	return out
}

func synthImplReceiver(fn *ast.FuncDef, ifaceName string) ast.TypeExpr {
	if ifaceName == "FromJson" {
		if ret, ok := fn.ReturnTypeExpr.(*ast.GenericType); ok && ret.Name == "Result" && len(ret.Params) >= 1 {
			return ret.Params[0]
		}
		return nil
	}
	if ifaceName == "Variants" {
		if ret, ok := fn.ReturnTypeExpr.(*ast.GenericType); ok && ret.Name == "List" && len(ret.Params) == 1 {
			return ret.Params[0]
		}
		return nil
	}
	if len(fn.Params) == 0 {
		return nil
	}
	return fn.Params[0].TypeAnnotation
}

// ---------------------------------------------------------------------------
// Universal default Debug (auto-synthesis)
// ---------------------------------------------------------------------------

// SynthesizeUniversalDebug is the eager universal-Debug pass. After
// SynthesizeDerives has run (so any explicit `@derive Debug` impls are
// already in `nodes`), this walks every top-level type declaration and
// appends an auto-synthesized `impl Debug` block for each type that lacks ANY
// explicit Debug — neither a hand-written `impl Debug for T` block nor an explicit
// `@derive Debug`. The result is that every declared nominal type is
// Debug-inspectable with no `@derive`/`impl` required (spec: universal
// default Debug).
//
// Precedence is enforced by the "skip if any explicit Debug exists" guard:
// explicit `impl Debug` block > explicit `@derive Debug` > auto-synth. That guard
// is also what keeps the coherence checks happy — the pass never adds a
// second impl for an existing (Debug, T) pair, so detectImplCollisions
// stays quiet.
//
// Run per-file (mirroring SynthesizeDerives' call shape in BuildProject):
// each auto-impl lands in the declaring file's node slice, which gives the
// orphan rule correct home-module attribution automatically (T is always
// local to the file that declares it). The original input slice is not
// mutated.
//
// Idempotent: a synthesized auto-Debug impl, like a derived one, is an
// `impl Debug for T` block targeting the type, so a second run of this pass
// sees it via the same explicit-Debug scan and skips re-emission.
func SynthesizeUniversalDebug(nodes []ast.Node) []ast.Node {
	explicit := typesWithExplicitDebug(nodes)
	wrapping := wrappingDistincts(typeDeclsInNodeList(nodes))
	var synthesized []ast.Node
	index := sourceIndices(nodes)
	for i, n := range nodes {
		// typeDeclName recognises struct/enum/typedef AND host types:
		// declared host types are nominal types too — values of them
		// reach Debug dispatch (e.g. a zero-sized extern singleton bound
		// from an `embeds` variant pattern), so they get the name-only
		// auto default like every other declared type, and so do the Go
		// handles the VM holds as rt.HostHandle.
		typeName, ok := typeDeclName(n)
		if !ok {
			// Not a type decl (FuncDef, import, etc.) — universal Debug only
			// synthesizes for declared nominal types. Non-nominal structural
			// kinds (tuples, anon structs) and built-in value kinds are
			// rendered structurally by rt.DebugText, not here.
			continue
		}
		if explicit[typeName] || isDistinctRefinementDecl(n) {
			// A distinct refinement has its base's Debug: its value is
			// the base's at run time (refinement.go).
			continue
		}
		// One impl per name. A second declaration of the same name is a
		// redeclaration the builder reports at its own line; a second
		// synthesized impl would add a duplicate-impl error at a
		// synthesized line that says nothing about the real cause.
		explicit[typeName] = true
		site := synthSiteOf(index[i], n)
		site.wrapping = wrapping
		synthesized = append(synthesized, synthesizeAutoDebug(n, site)...)
	}
	// Each refinement's `try_from` and `unchecked` (refinement_synthesis.go),
	// in this pass because it runs wherever a file's declarations are
	// completed with what the front end writes for them.
	synthesized = append(synthesized, synthesizeRefinements(nodes, index)...)
	if len(synthesized) == 0 {
		return nodes
	}
	out := make([]ast.Node, 0, len(nodes)+len(synthesized))
	out = append(out, nodes...)
	out = append(out, synthesized...)
	return out
}

// UniversalDebugTypes is the type each type expression of impls resolves
// to, where impls is what SynthesizeUniversalDebug writes for the
// declaration named name and t is the checker's type for that
// declaration: name is t (at the arguments written, for a generic one),
// a type parameter of t is its TypeParam_, and a primitive's name is the
// primitive. variants holds what PatternVariants would for its patterns:
// each head `name.V` names t's variant V. The builder lowers that impl for
// a type a block declares, which no impl the checker checks can name, and
// reads these as it reads TypeExprTypes and PatternVariants.
func UniversalDebugTypes(impls []ast.Node, name string, t Type) (types map[ast.TypeExpr]Type, variants map[ast.TypeExpr]string) {
	params := map[string]*TypeParam_{}
	var defs []*TypeParam_
	switch d := t.(type) {
	case *StructType:
		defs = d.TypeParamDefs
	case *EnumType:
		defs = d.TypeParamDefs
	case *DistinctType:
		defs = d.TypeParamDefs
	}
	for _, p := range defs {
		params[p.Name_] = p
	}
	out := map[ast.TypeExpr]Type{}
	variants = map[ast.TypeExpr]string{}
	var resolve func(te ast.TypeExpr) Type
	resolve = func(te ast.TypeExpr) Type {
		var r Type
		switch n := te.(type) {
		case *ast.QualifiedType:
			if member, isSimple := n.Member.(*ast.SimpleType); isSimple && n.Module == name {
				if et, isEnum := t.(*EnumType); isEnum && findVariant(et, member.Name) != nil {
					variants[te] = member.Name
				}
			}
		case *ast.SimpleType:
			if p, isParam := params[n.Name]; isParam {
				r = p
			} else if n.Name == name && len(defs) == 0 {
				r = t
			} else if p, isPrim := primitiveTypes[n.Name]; isPrim {
				r = p
			}
		case *ast.GenericType:
			args := make([]Type, len(n.Params))
			for i, a := range n.Params {
				args[i] = resolve(a)
			}
			if n.Name == name && len(args) == len(defs) && !slices.Contains(args, nil) {
				r = instantiateNominal(t, args)
			}
		}
		if r != nil {
			out[te] = r
		}
		return r
	}
	for _, n := range impls {
		ast.Inspect(n, func(m ast.Node) bool {
			if te, ok := m.(ast.TypeExpr); ok {
				resolve(te)
				return false
			}
			return true
		})
	}
	return out, variants
}

// builderSynthesizeUniversalDebug is the per-builder shim mirroring
// builderSynthesizeDerives — kept so the BuildProject call site reads
// uniformly (`nodes = b.SynthesizeUniversalDebug(nodes)`). The pass itself
// produces no errors (it only emits well-formed structural / name-only
// impls), so there is nothing to fold into b.file.TypeErrors.
func (b *builder) SynthesizeUniversalDebug(nodes []ast.Node) []ast.Node {
	return SynthesizeUniversalDebug(nodes)
}

// typesWithExplicitDebug returns the set of type names that already carry an
// explicit Debug — either a hand-written `impl Debug for T { fn inspect(value: T) }`
// block, or an explicit `@derive Debug` decorator on the type decl
// (whose synthesized impl block SynthesizeDerives produced, also captured here via
// the impl-block scan). Both forms suppress auto-synthesis for that type.
//
// The `@derive Debug` decorator is scanned directly (not only via the
// produced FuncDef) so the guard is robust even if SynthesizeUniversalDebug
// is somehow run before SynthesizeDerives — the auto path still defers to
// the explicit derive.
func typesWithExplicitDebug(nodes []ast.Node) map[string]bool {
	out := map[string]bool{}
	for _, n := range nodes {
		// Explicit block-form `impl Debug for T { ... }` (hand-written OR
		// derive-/auto-synthesized — all synthesis emits blocks). A Debug block
		// suppresses auto-synthesis for its receiver type.
		if blk, ok := n.(*ast.ImplBlock); ok {
			if blk.Interface != nil && TypeExprBaseName(blk.Interface) == "Debug" {
				if recv := TypeExprBaseName(blk.Receiver); recv != "" {
					out[recv] = true
				}
			}
			continue
		}
		// Explicit @derive Debug decorator on the type decl.
		var typeName string
		var decs []ast.Decorator
		switch d := n.(type) {
		case *ast.StructDef:
			typeName, decs = d.Name, d.Decorators
		case *ast.EnumDef:
			typeName, decs = d.Name, d.Decorators
		case *ast.TypeDef:
			typeName, decs = d.Name, d.Decorators
		case *ast.ExternType:
			typeName, decs = d.Name, d.Decorators
		default:
			continue
		}
		for i := range decs {
			d := &decs[i]
			if d.Name != "derive" {
				continue
			}
			for _, arg := range d.Args {
				if st, ok := arg.(*ast.SimpleType); ok && st.Name == "Debug" {
					out[typeName] = true
				}
			}
		}
	}
	return out
}

// synthesizeAutoDebug produces the auto/universal-default Debug `impl` block for a
// single type declaration. It owns two degenerate-body rules:
//
//   - OPAQUE: for an opaque struct/enum/distinct type the auto-default is a
//     name-only body `"<opaque TypeName>"` — a global structural impl would
//     leak exactly the internals `opaque` exists to hide (spec §4, *Opaque distinct types*).
//   - EXTERN: for a declared `host type` the auto-default is the bare type
//     name `"TypeName"` — the declaration carries no payload shape the
//     synthesizer can see (internals are host-side), which is the same shape
//     as a zero-sized distinct, and those render as their bare name. The bare
//     name (no `<...>` marker) is also what makes `embeds`-variant delegation
//     come out right: an enum embedding a zero-sized extern singleton
//     (`embeds True`) renders the variant as `True`, exactly like a
//     zero-sized distinct embed.
//
// For every other (non-opaque, non-extern) type it delegates to the existing
// STRUCTURAL synthesizer (synthesizeDeriveDebug), producing output
// byte-identical to an explicit `@derive Debug`.
//
// The opaque branch lives here, not inside synthesizeDeriveStringify, on
// purpose: an explicit `@derive Debug` on an opaque type is a deliberate
// structural OVERRIDE (`NonZeroInt(5)`), so the structural synthesizer must
// stay opacity-blind. Only this auto path goes name-only for opaque types.
func synthesizeAutoDebug(typeNode ast.Node, site synthSite) []ast.Node {
	typeNode = withoutRepeatedNames(typeNode)
	var out []ast.Node
	if et, ok := typeNode.(*ast.ExternType); ok {
		out = synthesizeExternNameOnlyDebug(et, site)
	} else if typeDeclIsOpaque(typeNode) {
		out = synthesizeOpaqueNameOnlyDebug(typeNode, site)
	} else {
		out = synthesizeDeriveDebug(typeNode, site, synthKindAutoDebug)
	}
	// Tag every emitted impl as auto-synthesized so the coherence check can
	// let an explicit (hand-written / @derive) Debug impl
	// win over this one for the same (Debug, T) — see ast.FuncDef.AutoSynth.
	// Tag BEFORE wrapping so the flag lands on the FuncDef item, then wrap into
	// block form (synthesis emits `impl Debug for T { fn }`).
	for _, n := range out {
		if fn, ok := n.(*ast.FuncDef); ok {
			fn.AutoSynth = true
		}
	}
	return wrapSynthAsImplBlocks(out, "Debug", site)
}

// typeDeclIsOpaque reports whether the type-decl node carries the `opaque`
// modifier. Returns false for non-type nodes.
func typeDeclIsOpaque(n ast.Node) bool {
	switch v := n.(type) {
	case *ast.StructDef:
		return v.Opaque
	case *ast.EnumDef:
		return v.Opaque
	case *ast.TypeDef:
		return v.Opaque
	}
	return false
}

// synthesizeOpaqueNameOnlyDebug emits the degenerate name-only Debug impl for
// an opaque type: `impl Debug for T { fn inspect(value: T) -> String { "<opaque T>" } }`.
// The body is a single static StringLit — no field access, no recursion —
// so nothing about the type's hidden representation is exposed. Generic
// opaque types still carry their type params on the impl (with a harmless
// Debug bound, auto-satisfied by the checker) so the receiver type-expr
// resolves through the same generic-instantiation path as the structural
// synthesizer.
func synthesizeOpaqueNameOnlyDebug(typeNode ast.Node, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(synthKindAutoDebug)
	col := 1

	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:           "inspect",
		TypeParams:     boundedTypeParams(srcParams, "Debug", line, col),
		Params:         []ast.Param{{Name: "value", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col}},
		ReturnTypeExpr: &ast.SimpleType{Name: "String", Line: line, Col: col},
		Body: &ast.Block{
			Stmts: []ast.Node{exprStmt(staticString("<opaque "+typeName+">", line, col), line, col)},
			Line:  line,
			Col:   col,
		},
		Line: line,
		Col:  col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// synthesizeExternNameOnlyDebug emits the bare-name Debug impl for a declared
// `host type`: `impl Debug for T { fn inspect(value: T) -> String { "T" } }`.
// Like the opaque body it is a single static StringLit — extern internals are
// host-side, so there is nothing structural for the body to reach — but the
// rendering is the BARE name (matching zero-sized distincts like
// `type Expired` → "Expired"), not an `<...>`-marked placeholder: a
// zero-sized extern singleton flowing out of an `embeds` pattern binding
// (`embeds True` -> a bare `True` value) must inspect as `True`.
// Generic host types (`host type Task<T>`) carry their type params on the
// impl the same way the opaque synthesizer does.
func synthesizeExternNameOnlyDebug(et *ast.ExternType, site synthSite) []ast.Node {
	line := site.base(synthKindAutoDebug)
	col := 1

	srcParams := et.TypeParams
	fn := &ast.FuncDef{
		Name:           "inspect",
		TypeParams:     boundedTypeParams(srcParams, "Debug", line, col),
		Params:         []ast.Param{{Name: "value", TypeAnnotation: receiverTypeExpr(et.Name, srcParams, line, col), Line: line, Col: col}},
		ReturnTypeExpr: &ast.SimpleType{Name: "String", Line: line, Col: col},
		Body: &ast.Block{
			Stmts: []ast.Node{exprStmt(staticString(et.Name, line, col), line, col)},
			Line:  line,
			Col:   col,
		},
		Line: line,
		Col:  col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// ---------------------------------------------------------------------------
// Equatable synthesizer
// ---------------------------------------------------------------------------

// synthesizeDeriveEquatable emits a single `impl Equatable for T { fn equal(a: T, b:
// T) -> Bool { ... } }` block whose body is structurally appropriate for the
// type's shape:
//
//   - Struct: AND-chain of pairwise `Equatable.equal(a.f, b.f)` calls; for a
//     0-field struct the body is bare `True`.
//   - Enum: outer `case a` with one branch per variant; each branch is a
//     nested `case b` that matches the same variant (returning the structural
//     comparison of payload components) or `_ -> False`. Nested case is used
//     uniformly because Nomi's tuple patterns don't accept struct-shaped
//     variant payloads inside `case (a, b) { ... }`, and the nested form
//     handles every variant kind without special-casing.
//   - Distinct type: zero-sized → `True`; tuple inner → AND-chain of
//     pairwise `Equatable.equal(a_unwrapped.<i>, b_unwrapped.<i>)`; primitive
//     or generic inner → single `Equatable.equal` on the unwrapped values.
//
// Position info on every synthesized node points at the type decl's own
// line/col so diagnostics that follow back to the synthesized fn land on the
// `@derive` site rather than off-by-N somewhere in space.
func synthesizeDeriveEquatable(typeNode ast.Node, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		// Defensive: only struct/enum/typedef should reach here, but if a
		// future caller widens the dispatch we want a clear "no-op" rather
		// than a panic.
		return nil
	}
	// Take this site's Equatable slot. We build the AST with this single
	// (line, col) on every node, then walk the resulting tree once and
	// assign a unique (line, col) per node so the analyzer's References /
	// Definitions maps don't suffer from position aliasing. Real source
	// positions are 1-based < 2^30, so the slot band is disjoint from real
	// input.
	line := site.base(synthKindEquatable)
	col := 1

	body := equatableBody(typeNode, line, col)
	if body == nil {
		return nil
	}

	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       "equal",
		TypeParams: boundedTypeParams(srcParams, "Equatable", line, col),
		Params: []ast.Param{
			{Name: "a", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
			{Name: "b", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: &ast.SimpleType{Name: "Bool", Line: line, Col: col},
		Body:           &ast.Block{Stmts: body, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// equatableBody returns the statement list for the synthesized fn body,
// dispatched on the type decl's shape. Each value-position expression is
// wrapped in *ast.ExprStmt to match what the parser produces for top-level
// block statements — without the wrapper the analyzer's body walker
// silently skips nodes that aren't recognised statements.
func equatableBody(typeNode ast.Node, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(equatableStructExpr(t.Fields, "a", "b", line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(equatableEnumExpr(t, line, col), line, col)}
	case *ast.TypeDef:
		return equatableDistinctStmts(t, line, col)
	case *ast.ExternType:
		// Derive-as-assertion: `@derive` on an host type asserts trivial
		// structure (a zero-sized singleton — one inhabitant), so any two
		// values are equal. Same constant body as a zero-sized distinct.
		return []ast.Node{exprStmt(trueLit(line, col), line, col)}
	}
	return nil
}

// equatableStructExpr builds the AND-chain of `Equatable.equal(<obj1>.f, <obj2>.f)`
// for each of the named struct's fields. obj1 and obj2 name the two
// receivers (e.g. "a", "b" for direct field access, or "av", "bv" inside a
// destructured nested case body — currently only the top-level "a"/"b"
// shape is used by the synthesizer). For 0-field structs the body is the
// bare True variant ident (matches the spec's "two empty records are
// equal" rule).
func equatableStructExpr(fields []ast.StructField, obj1, obj2 string, line, col int) ast.Node {
	if len(fields) == 0 {
		return trueLit(line, col)
	}
	parts := make([]ast.Node, len(fields))
	for i, f := range fields {
		parts[i] = equatableEqualsCall(
			fieldAccess(identExpr(obj1, line, col), f.Name, line, col),
			fieldAccess(identExpr(obj2, line, col), f.Name, line, col),
			line, col,
		)
	}
	return andChain(parts, line, col)
}

// equatableEnumExpr builds the outer `case a { ... }` expression. Each
// variant in the enum gets one branch whose body is a nested
// `case b { Variant(...) -> <equality> | _ -> False }`. This nested-case
// shape is uniform across bare / positional / struct / embedded variants —
// the alternative tuple-pattern form `case (a, b) { (V(x), V(y)) -> ... }`
// can't carry struct-shaped variant patterns inside the tuple, so we always
// nest.
func equatableEnumExpr(e *ast.EnumDef, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants))
	for _, v := range e.Variants {
		branches = append(branches, ast.CaseBranch{
			Pattern: enumVariantPatternForA(e.Name, v, line, col),
			Body:    equatableNestedCaseOnB(e.Name, v, line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{
		Value:    identExpr("a", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// enumVariantPatternForA builds the outer-case pattern that matches the
// variant in `a` and binds its payload components to a-side names
// (`a0`, `a1`, ...) for positional / embedded variants, or `a_<field>` for
// struct variants. Bare variants produce a bare EnumPattern with no
// payload bindings.
func enumVariantPatternForA(enumName string, v ast.EnumVariant, line, col int) ast.Node {
	return enumVariantPattern(enumName, v, "_a", line, col)
}

// enumVariantPatternForB is the b-side mirror: bind names with a `_b`
// suffix so the inner case branch body can reference both sides without
// collision (`a0` / `b0`, or `a_<field>` / `b_<field>`).
func enumVariantPatternForB(enumName string, v ast.EnumVariant, line, col int) ast.Node {
	return enumVariantPattern(enumName, v, "_b", line, col)
}

// enumVariantPattern returns an EnumPattern whose Variant is the qualified
// `EnumName.Variant` and whose payload bindings are named with the given
// suffix (`_a` or `_b`). The shape depends on the variant kind:
//
//   - bare:       no payload, just `EnumName.Variant`
//   - positional: arity 1 → Binding=<name>; arity ≥ 2 → flat tuple pattern
//   - struct:     StructPattern with field-bound names
//   - embedded:   single positional binding (treat the embedded type as
//     one payload value the user already has destructure for —
//     we just pass the whole thing through `Equatable.equal`)
func enumVariantPattern(enumName string, v ast.EnumVariant, suffix string, line, col int) ast.Node {
	variantTypeExpr := qualifiedTypeExpr(enumName, v.Name, line, col)
	switch v.Kind {
	case "bare":
		return &ast.EnumPattern{Variant: variantTypeExpr, Line: line, Col: col}
	case "positional":
		// DataTypeExpr is either a single type or a FuncType (tuple) for
		// arity ≥ 2. Single → one ident binding. Tuple → nested tuple
		// pattern with one ident per arg: `Variant((a0, a1, ...))`.
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			patterns := make([]ast.Node, len(ft.Params))
			for i := range ft.Params {
				name := positionalBindName(i, suffix)
				patterns[i] = &ast.IdentPattern{Name: name, Line: line, Col: col}
			}
			return &ast.EnumPattern{
				Variant: variantTypeExpr,
				Payload: &ast.TuplePattern{Patterns: patterns, Line: line, Col: col},
				Line:    line,
				Col:     col,
			}
		}
		return &ast.EnumPattern{
			Variant:    variantTypeExpr,
			Binding:    positionalBindName(0, suffix),
			BindingCol: col,
			Line:       line,
			Col:        col,
		}
	case "struct":
		fields := make([]ast.StructPatternField, len(v.Fields))
		for i, f := range v.Fields {
			fields[i] = ast.StructPatternField{
				Name:    f.Name,
				Binding: fieldBindName(f.Name, suffix),
			}
		}
		return &ast.StructPattern{
			TypeName: variantTypeExpr,
			Fields:   fields,
			Line:     line,
			Col:      col,
		}
	case "embedded":
		// Treat the embedded type as a single-binding payload; the body
		// recurses into `Equatable.equal` on the bound value.
		return &ast.EnumPattern{
			Variant:    variantTypeExpr,
			Binding:    positionalBindName(0, suffix),
			BindingCol: col,
			Line:       line,
			Col:        col,
		}
	}
	// Defensive default: bare-variant pattern.
	return &ast.EnumPattern{Variant: variantTypeExpr, Line: line, Col: col}
}

// positionalBindName returns the per-position binding name for a flat
// tuple destructure: `a0`/`b0`, `a1`/`b1`, etc. The arity-1 form ("a"/"b"
// would shadow the function params) instead uses the suffixed numeric form
// `a0` / `b0` — uniform across arities. `suffix` is "_a" or "_b"; we strip
// the leading underscore so the binding is a clean identifier.
func positionalBindName(i int, suffix string) string {
	return suffix[1:] + strconv.Itoa(i)
}

// fieldBindName returns the binding a struct-variant pattern gives field
// `field`: the side letter, an underscore, then the field name (`a_w`,
// `b_w`, `v_w`). The letter comes first so a field spelled with a leading
// underscore (`_w`) still binds a readable name; `_w_a` would be a discard.
func fieldBindName(field, suffix string) string {
	return suffix[1:] + "_" + field
}

// equatableNestedCaseOnB builds the inner `case b { Variant(...) -> <eq> | _ -> False }`
// for one outer-variant branch. The variant-match body is the structural
// equality between the matched-on-a payload and the matched-on-b payload;
// the wildcard branch returns False.
func equatableNestedCaseOnB(enumName string, v ast.EnumVariant, line, col int) ast.Node {
	branches := []ast.CaseBranch{
		{
			Pattern: enumVariantPatternForB(enumName, v, line, col),
			Body:    equatableVariantPayloadEq(v, line, col),
			Line:    line,
			Col:     col,
		},
		{
			Pattern: &ast.WildcardPattern{Line: line, Col: col},
			Body:    falseLit(line, col),
			Line:    line,
			Col:     col,
		},
	}
	return &ast.Case{
		Value:    identExpr("b", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// equatableVariantPayloadEq builds the equality body for one variant arm:
//
//   - bare:       True (no payload to compare)
//   - positional arity 1: Equatable.equal(a0, b0)
//   - positional arity N: AND-chain of Equatable.equal(aI, bI)
//   - struct:     AND-chain of Equatable.equal(a_<field>, b_<field>)
//   - embedded:   Equatable.equal(a0, b0) on the bound embedded value
func equatableVariantPayloadEq(v ast.EnumVariant, line, col int) ast.Node {
	switch v.Kind {
	case "bare":
		return trueLit(line, col)
	case "positional":
		arity := 1
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			arity = len(ft.Params)
		}
		parts := make([]ast.Node, arity)
		for i := 0; i < arity; i++ {
			parts[i] = equatableEqualsCall(
				identExpr(positionalBindName(i, "_a"), line, col),
				identExpr(positionalBindName(i, "_b"), line, col),
				line, col,
			)
		}
		return andChain(parts, line, col)
	case "struct":
		if len(v.Fields) == 0 {
			return trueLit(line, col)
		}
		parts := make([]ast.Node, len(v.Fields))
		for i, f := range v.Fields {
			parts[i] = equatableEqualsCall(
				identExpr(fieldBindName(f.Name, "_a"), line, col),
				identExpr(fieldBindName(f.Name, "_b"), line, col),
				line, col,
			)
		}
		return andChain(parts, line, col)
	case "embedded":
		return equatableEqualsCall(
			identExpr(positionalBindName(0, "_a"), line, col),
			identExpr(positionalBindName(0, "_b"), line, col),
			line, col,
		)
	}
	return trueLit(line, col)
}

// equatableDistinctStmts handles `type Name InnerType` and the zero-sized
// `type Name`. For zero-sized: body is True. For tuple inner: unwrap into
// `Name(av) = a; Name(bv) = b;` and AND-chain
// `Equatable.equal(av.<i>, bv.<i>)` over all tuple positions. For
// non-tuple inner (primitive / generic / qualified): unwrap and compare
// the single inner values via Equatable.equal.
func equatableDistinctStmts(t *ast.TypeDef, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(trueLit(line, col), line, col)}
	}
	// Unwrap both sides into `av` / `bv`. DistinctDestructure is a
	// statement node, not an expression — no ExprStmt wrap.
	stmts := []ast.Node{
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "av", Line: line, Col: col},
			Value:    identExpr("a", line, col),
			Line:     line,
			Col:      col,
		},
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "bv", Line: line, Col: col},
			Value:    identExpr("b", line, col),
			Line:     line,
			Col:      col,
		},
	}
	// Tuple inner type → element-wise equality on `.first`, `.second`, ...
	if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 1 {
		// Note: a 1-arity FuncType with Return == nil shouldn't occur from
		// the parser (`type Name (Int)` is grouped, not a tuple), but if
		// it ever does this still produces a single-component AND-chain
		// which is just one Equatable.equal call — semantically correct.
		parts := make([]ast.Node, len(ft.Params))
		for i := range ft.Params {
			parts[i] = equatableEqualsCall(
				fieldAccess(identExpr("av", line, col), tupleItemName(i), line, col),
				fieldAccess(identExpr("bv", line, col), tupleItemName(i), line, col),
				line, col,
			)
		}
		stmts = append(stmts, exprStmt(andChain(parts, line, col), line, col))
		return stmts
	}
	// Single inner value → recurse via Equatable.equal on the unwrapped
	// values.
	stmts = append(stmts, exprStmt(equatableEqualsCall(
		identExpr("av", line, col),
		identExpr("bv", line, col),
		line, col,
	), line, col))
	return stmts
}

// ---------------------------------------------------------------------------
// AST construction helpers
// ---------------------------------------------------------------------------

// uniquifyPositions walks the synthesized FuncDef and stamps every
// position-bearing node with a unique (line, col) within the FuncDef's
// reserved line band. Construction left every node sharing the FuncDef's
// (line, col); the analyzer's References / Definitions maps key by
// position, so the shared-position state would alias unrelated nodes
// (struct symbols clobbered by FuncDef symbols, body field-access
// References overwriting each other, etc.). This walker is the single
// place that hands out unique positions; it runs once per FuncDef right
// after construction.
//
// The reserved band starts at `baseLine`; we walk by column within that
// line and roll to baseLine+1 once a line would exceed 16383 columns.
// Callers (synthesizeDeriveEquatable) call nextSynthBase() to claim a
// disjoint band per FuncDef.
//
// Contract for new synthesizers (Tasks 10-12 — Hashable, Comparable,
// Debug — and any future @derive emitters): every synthesizer must
// extend the uniquifyState.node walker when it introduces a new
// ast.Node kind into synthesized output (Block, IntLit, StringLit,
// Lambda, If, StructLit, etc.). The walker's default case panics so
// unhandled types fail loudly during development rather than silently
// retaining the FuncDef's (line, col) and triggering position-aliasing
// bugs in the analyzer's References / Definitions maps.
func uniquifyPositions(fn *ast.FuncDef, baseLine int) {
	state := &uniquifyState{line: baseLine, col: 0}
	state.fn(fn)
}

type uniquifyState struct {
	line int
	col  int
}

func (s *uniquifyState) bump() (int, int) {
	s.col++
	if s.col > 16383 {
		s.line++
		s.col = 1
	}
	return s.line, s.col
}

func (s *uniquifyState) fn(fn *ast.FuncDef) {
	fn.Line, fn.Col = s.bump()
	for i := range fn.Decorators {
		s.decorator(&fn.Decorators[i])
	}
	for i := range fn.TypeParams {
		s.typeParam(&fn.TypeParams[i])
	}
	for i := range fn.Params {
		s.param(&fn.Params[i])
	}
	if fn.ReturnTypeExpr != nil {
		s.typeExpr(fn.ReturnTypeExpr)
	}
	if fn.Body != nil {
		fn.Body.Line, fn.Body.Col = s.bump()
		for _, stmt := range fn.Body.Stmts {
			s.node(stmt)
		}
	}
}

// typeParam walks a TypeParam — its name position plus each bound's
// type-expression. The TypeParam's own Line/Col is the binder, used by
// the analyzer's defineTypeParams to register the param symbol; bounds are
// walked as type expressions so each interface name registers as a
// Reference.
func (s *uniquifyState) typeParam(tp *ast.TypeParam) {
	tp.Line, tp.Col = s.bump()
	for _, bound := range tp.Bounds {
		s.typeExpr(bound)
	}
}

func (s *uniquifyState) decorator(d *ast.Decorator) {
	d.Line, d.Col = s.bump()
	for _, arg := range d.Args {
		// Decorator.Args may be a TypeExpr (e.g. `@derive Equatable` →
		// *ast.SimpleType) or a value-position node. Dispatch by interface
		// to keep both paths flowing through the position-bumping walker.
		if te, ok := arg.(ast.TypeExpr); ok {
			s.typeExpr(te)
			continue
		}
		s.node(arg)
	}
	if d.Options != nil {
		s.node(d.Options)
	}
}

func (s *uniquifyState) param(p *ast.Param) {
	p.Line, p.Col = s.bump()
	if p.TypeAnnotation != nil {
		s.typeExpr(p.TypeAnnotation)
	}
}

func (s *uniquifyState) typeExpr(te ast.TypeExpr) {
	switch t := te.(type) {
	case *ast.SimpleType:
		t.Line, t.Col = s.bump()
	case *ast.RefinementBaseType:
		t.Line, t.Col = s.bump()
		for _, p := range t.Params {
			s.typeExpr(p)
		}
	case *ast.QualifiedType:
		t.ModuleLine, t.ModuleCol = s.bump()
		s.typeExpr(t.Member)
	case *ast.GenericType:
		t.Line, t.Col = s.bump()
		for _, p := range t.Params {
			s.typeExpr(p)
		}
	case *ast.FuncType:
		t.Line, t.Col = s.bump()
		for _, p := range t.Params {
			s.typeExpr(p)
		}
		if t.Return != nil {
			s.typeExpr(t.Return)
		}
	}
}

func (s *uniquifyState) node(n ast.Node) {
	if n == nil {
		return
	}
	switch e := n.(type) {
	case *ast.EmbeddedFiles:
		e.Line, e.Col = s.bump()
	case *ast.ExprStmt:
		e.Line, e.Col = s.bump()
		s.node(e.Expr)
	case *ast.Binary:
		e.Line, e.Col = s.bump()
		s.node(e.Left)
		s.node(e.Right)
	case *ast.Call:
		e.Line, e.Col = s.bump()
		s.node(e.Func)
		for _, ta := range e.TypeArgs {
			s.typeExpr(ta)
		}
		for _, a := range e.Args {
			s.node(a)
		}
	case *ast.StructLit:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for i := range e.Fields {
			e.Fields[i].Line, e.Fields[i].Col = s.bump()
			s.node(e.Fields[i].Value)
		}
	case *ast.ListLit:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for _, item := range e.Items {
			s.node(item)
		}
	case *ast.MapLit:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for _, entry := range e.Entries {
			s.node(entry.Key)
			s.node(entry.Value)
		}
	case *ast.TupleLit:
		e.Line, e.Col = s.bump()
		for _, item := range e.Items {
			s.node(item)
		}
	case *ast.FieldAccess:
		e.Line, e.Col = s.bump()
		// The Field ident also needs a unique position because
		// checkFieldAccess keys c.fa.References by Field.Line/Col.
		e.Field.Line, e.Field.Col = s.bump()
		s.node(e.Object)
	case *ast.DotVariant:
		e.Line, e.Col = s.bump()
	case *ast.Ident:
		e.Line, e.Col = s.bump()
	case *ast.TypeIdent:
		e.Line, e.Col = s.bump()
	case *ast.SimpleType:
		s.typeExpr(e)
	case *ast.GenericType:
		s.typeExpr(e)
	case *ast.QualifiedType:
		s.typeExpr(e)
	case *ast.FuncType:
		s.typeExpr(e)
	case *ast.Case:
		e.Line, e.Col = s.bump()
		s.node(e.Value)
		for i := range e.Branches {
			br := &e.Branches[i]
			br.Line, br.Col = s.bump()
			s.node(br.Pattern)
			if br.Guard != nil {
				s.node(br.Guard)
			}
			s.node(br.Body)
		}
	case *ast.WildcardPattern:
		e.Line, e.Col = s.bump()
	case *ast.IdentPattern:
		e.Line, e.Col = s.bump()
	case *ast.AsPattern:
		e.Line, e.Col = s.bump()
		s.node(e.Pattern)
		e.NameLine, e.NameCol = s.bump()
	case *ast.OrPattern:
		e.Line, e.Col = s.bump()
		for _, alt := range e.Alternatives {
			s.node(alt)
		}
	case *ast.EnumPattern:
		e.Line, e.Col = s.bump()
		if e.Binding != "" {
			// The binding is defined at (e.Line, BindingCol), so it needs a
			// column of its own: left at the synthesizer's column it keyed
			// the same Definitions slot as the impl function, and a
			// function-typed payload binding then read as the function's
			// signature. It must share the pattern's line.
			l, c := s.bump()
			if l != e.Line {
				e.Line, e.Col = l, c
				_, c = s.bump()
			}
			e.BindingCol = c
		}
		s.typeExpr(e.Variant)
		if e.Payload != nil {
			s.node(e.Payload)
		}
	case *ast.StructPattern:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for i := range e.Fields {
			// StructPatternField has no Line, but NameLine/NameCol —
			// reuse the bump for the field name pos.
			f := &e.Fields[i]
			f.NameLine, f.NameCol = s.bump()
			if f.Binding != "" && f.Binding != f.Name {
				// A renaming binding (`width: a_width`) is defined at its
				// own position: left at column 0, every binding of the
				// pattern keyed one Definitions slot and each took the
				// type of the last.
				f.BindingLine, f.BindingCol = s.bump()
			} else if f.Binding != "" {
				f.BindingLine, f.BindingCol = f.NameLine, f.NameCol
			}
			if f.Pattern != nil {
				s.node(f.Pattern)
			}
		}
	case *ast.TuplePattern:
		e.Line, e.Col = s.bump()
		for _, p := range e.Patterns {
			s.node(p)
		}
	case *ast.ListPattern:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for _, p := range e.Heads {
			s.node(p)
		}
		if e.TailSpread != nil {
			s.node(e.TailSpread)
		}
		for _, p := range e.Tails {
			s.node(p)
		}
	case *ast.MapPattern:
		e.Line, e.Col = s.bump()
		if e.TypeName != nil {
			s.typeExpr(e.TypeName)
		}
		for _, entry := range e.Entries {
			s.node(entry.Key)
			s.node(entry.Pattern)
		}
	case *ast.DistinctDestructure:
		e.Line, e.Col = s.bump()
		if e.Binding != nil {
			e.Binding.Line, e.Binding.Col = s.bump()
		}
		s.node(e.Value)
	case *ast.IntLit:
		// Leaf node — Hashable synthesizer emits these for the mix
		// multiplier (31) and per-variant tag indices.
		e.Line, e.Col = s.bump()
	case *ast.StringLit:
		// Leaf node — Debug synthesizer emits these for static-string
		// bodies (empty struct, bare enum variant, zero-sized distinct).
		e.Line, e.Col = s.bump()
	case *ast.StringInterp:
		// Debug synthesizer emits these for `"TypeName{... ${dbg(...)}
		// ...}"` style bodies. Parts is a slice of StringText (value)
		// and StringExpr (value) — the StringExpr's inner Expr is a
		// regular Node and needs walking; StringText is a pure
		// position-less leaf.
		e.Line, e.Col = s.bump()
		for _, part := range e.Parts {
			if se, ok := part.(ast.StringExpr); ok {
				s.node(se.Expr)
			}
		}
	case *ast.Binding:
		e.Line, e.Col = s.bump()
		if e.TypeAnnotation != nil {
			s.typeExpr(e.TypeAnnotation)
		}
		s.node(e.Value)
	case *ast.If:
		e.Line, e.Col = s.bump()
		s.node(e.Cond)
		s.node(e.Then)
		if e.Else != nil {
			s.node(e.Else)
		}
	case *ast.Block:
		e.Line, e.Col = s.bump()
		for _, stmt := range e.Stmts {
			s.node(stmt)
		}
	case *ast.UncheckedRefinement:
		e.Line, e.Col = s.bump()
		s.node(e.Value)
	case *ast.RefinementRule:
		e.Line, e.Col = s.bump()
		s.node(e.Rule)
		s.node(e.Value)
	case *ast.RefinementParentCheck:
		e.Line, e.Col = s.bump()
		if e.Parent != nil {
			s.typeExpr(e.Parent)
		}
		if e.Refined != nil {
			s.node(e.Refined)
		}
		s.node(e.Plain)
	default:
		// Synthesizer-bug guard: any new ast.Node kind emitted by a
		// derive synthesizer must add a case here. Falling through
		// would leave the node sharing the FuncDef's (line, col) and
		// alias unrelated symbols downstream. Panic loudly so the
		// drift surfaces during dev rather than as a confusing
		// analyzer error later.
		panic(fmt.Sprintf("uniquifyPositions: unhandled ast.Node type %T — add a case to keep synthesized positions disjoint", n))
	}
}

// identExpr returns `*ast.Ident{Name: name, ...}` — used wherever a Go
// helper needs to emit a value-position name reference.
func identExpr(name string, line, col int) *ast.Ident {
	return &ast.Ident{Name: name, Line: line, Col: col}
}

// exprStmt wraps an expression in *ast.ExprStmt — the parser does this for
// every value-position expression at block-statement scope, and the
// analyzer's body walker dispatches on ExprStmt to recurse into the
// expression. Synthesized bodies need the same wrapping or the body's
// expressions don't get type-checked (and the unwrapped Call nodes get
// misclassified as something else, e.g. lambda invocations).
func exprStmt(e ast.Node, line, col int) *ast.ExprStmt {
	return &ast.ExprStmt{Expr: e, Line: line, Col: col}
}

// tupleItemName is the ordinal name a derived body reads a named tuple's
// item i by (`inner.first`). A tuple wider than the ordinals go has no name
// for its later items, and a derive over one reports the missing field.
func tupleItemName(i int) string {
	name, _ := ast.TupleOrdinal(i)
	return name
}

// fieldAccess returns `*ast.FieldAccess{Object: obj, Field: name, ...}`,
// matching the postfix-DOT shape the parser produces for `expr.field`.
// Used to build both `a.x` (struct fields) and `av.first` (tuple item by
// ordinal name).
func fieldAccess(obj ast.Node, fieldName string, line, col int) *ast.FieldAccess {
	return &ast.FieldAccess{
		Object: obj,
		Field:  &ast.Ident{Name: fieldName, Line: line, Col: col},
		Line:   line,
		Col:    col,
	}
}

// equatableEqualsCall wraps two argument expressions in
// `Equatable.equal(<a>, <b>)`. The callee is a FieldAccess on the
// `Equatable` type-ident — same shape the parser produces for any
// interface-qualified call.
func equatableEqualsCall(a, b ast.Node, line, col int) ast.Node {
	callee := &ast.FieldAccess{
		Object: &ast.TypeIdent{Name: "Equatable", Line: line, Col: col},
		Field:  &ast.Ident{Name: "equal", Line: line, Col: col},
		Line:   line,
		Col:    col,
	}
	return &ast.Call{
		Func: callee,
		Args: []ast.Node{a, b},
		Line: line,
		Col:  col,
	}
}

// andChain folds a list of bool expressions into a left-associative AND
// chain: `[p, q, r]` → `(p and q) and r`. Empty list returns True; single
// element returns itself unchanged.
func andChain(parts []ast.Node, line, col int) ast.Node {
	if len(parts) == 0 {
		return trueLit(line, col)
	}
	out := parts[0]
	for _, p := range parts[1:] {
		out = &ast.Binary{Left: out, Op: "and", Right: p, Line: line, Col: col}
	}
	return out
}

// trueLit returns the source-form `True` — Nomi has no dedicated bool
// literal node; True/False are bare enum-variant idents in expression
// position. *ast.TypeIdent matches what the parser produces for a
// PascalCase token used as a value.
func trueLit(line, col int) ast.Node {
	return &ast.TypeIdent{Name: "True", Line: line, Col: col}
}

// falseLit returns the source-form `False` (see trueLit).
func falseLit(line, col int) ast.Node {
	return &ast.TypeIdent{Name: "False", Line: line, Col: col}
}

// qualifiedTypeExpr returns `*ast.QualifiedType{Module: mod, Member:
// SimpleType{Name: member}}` — the shape the parser produces for
// `Mod.Member` in type-expression position (variant references in
// patterns, qualified type names, etc.).
func qualifiedTypeExpr(mod, member string, line, col int) ast.TypeExpr {
	return &ast.QualifiedType{
		Module:     mod,
		ModuleLine: line,
		ModuleCol:  col,
		Member:     &ast.SimpleType{Name: member, Line: line, Col: col},
	}
}

// typeDeclName returns the user-visible name of a type-decl node and
// `true` on the recognised kinds (struct / enum / typedef / host type).
// Caller treats `false` as "skip".
func typeDeclName(n ast.Node) (string, bool) {
	switch v := n.(type) {
	case *ast.StructDef:
		return v.Name, true
	case *ast.EnumDef:
		return v.Name, true
	case *ast.TypeDef:
		return v.Name, true
	case *ast.ExternType:
		return v.Name, true
	}
	return "", false
}

// typeDeclTypeParams returns the (possibly empty) TypeParams of a type-decl
// node. Returns nil for nodes that aren't a recognised type-decl kind.
func typeDeclTypeParams(n ast.Node) []ast.TypeParam {
	switch v := n.(type) {
	case *ast.StructDef:
		return v.TypeParams
	case *ast.EnumDef:
		return v.TypeParams
	case *ast.TypeDef:
		return v.TypeParams
	case *ast.ExternType:
		return v.TypeParams
	}
	return nil
}

// receiverTypeExpr returns the param/return type expression naming the
// type being derived. For non-generic types this is `*ast.SimpleType{Name:
// typeName}`; for generic types `Foo<A, B>` the result is
// `*ast.GenericType{Name: "Foo", Params: [SimpleType{A}, SimpleType{B}]}`.
// The synthesized fn references this exact type-expr at every parameter /
// return position so the type checker resolves through the same generic-
// instantiation path user-written code uses.
func receiverTypeExpr(typeName string, typeParams []ast.TypeParam, line, col int) ast.TypeExpr {
	if len(typeParams) == 0 {
		return &ast.SimpleType{Name: typeName, Line: line, Col: col}
	}
	params := make([]ast.TypeExpr, len(typeParams))
	for i, tp := range typeParams {
		params[i] = &ast.SimpleType{Name: tp.Name, Line: line, Col: col}
	}
	return &ast.GenericType{Name: typeName, Params: params, Line: line, Col: col}
}

// CheckDeriveBounds walks the file's top-level type decls and, for every
// `@derive Iface` decorator, verifies that each component type the derived
// impl will recurse into (struct field, enum variant payload, distinct
// inner type) has an `Iface` impl visible from this file. Without this
// check the structural-eq / hash / compare / debug body emitted by the
// synthesizer compiles fine but blows up at runtime with `Iface.method:
// no implementation for type 'X'` pointing at a synth-band position —
// useless for diagnosing the user's actual mistake.
//
// The check is run AFTER `defineTopLevel` completes so b.file.Impls is
// fully populated. By that point, the (T, Iface) entries for the
// @derive'd types themselves are in b.file.Impls (registered by
// recordInterfaceImpl via the synthesizer's emitted impl block),
// which means recursive types
// (`struct List { head: Int, tail: List }`) and mutually-recursive types
// (`struct A { b: B }` / `struct B { a: A }` both `@derive Iface`) just
// look themselves up in the impl table and pass.
//
// Type-parameter references (`T` in `struct Box<T> { value: T }`) are
// recognized by name match against the source decl's TypeParams and
// skipped — the synthesized fn carries an implicit
// `T: Iface` bound that the call-site's interface-bound enforcement
// catches.
//
// When impls is nil (typical for `buildTypesFromSource` /
// BuildFileWithStdlib unit tests that skip the project pipeline), the
// check is a no-op: we can't tell whether Int / String / Bool genuinely
// lack impls or are simply missing because no project-level index was
// built. Returning no errors in that case lets stdlib-less tests
// continue to exercise the @derive validation pass without false
// positives.
//
// BuildProjectWithCache passes the impl index it is assembling, which is
// complete for impls by Sweep B-bounds, so the project path gets full
// project-wide impl knowledge here.
//
// Errors are appended to fa.TypeErrors at the @derive arg's position so
// the squiggle lands on the offending interface name rather than on the
// type decl. The message names the field/variant/payload so the user
// knows exactly which component type lacks the impl.
func CheckDeriveBounds(fa *FileAnalysis, nodes []ast.Node, impls *ProjectImplIndex, fileOf declFiles) []TypeError {
	if fa == nil || impls == nil {
		// Single-file path (BuildFileWithStdlib / buildTypesFromSource):
		// no project-level impl index was built. The check would flag
		// every primitive-typed field as missing; skip rather than
		// surface false positives. See doc comment above.
		return nil
	}
	var errs []TypeError
	for _, n := range nodes {
		var typeName string
		var decorators []ast.Decorator
		var typeParams []ast.TypeParam
		switch d := n.(type) {
		case *ast.StructDef:
			typeName, decorators, typeParams = d.Name, d.Decorators, d.TypeParams
		case *ast.EnumDef:
			typeName, decorators, typeParams = d.Name, d.Decorators, d.TypeParams
		case *ast.TypeDef:
			typeName, decorators, typeParams = d.Name, d.Decorators, d.TypeParams
		case *ast.ExternType:
			// `@derive` on an host type is vacuously satisfied: the
			// declaration has no components (fields / variant payloads /
			// inner type) for the synthesized body to recurse into — the
			// trivial constant bodies dispatch on nothing — so there are
			// no component-impl requirements to check and no payload
			// manifest demands to record.
			continue
		default:
			continue
		}
		if len(decorators) == 0 {
			continue
		}
		typeParamSet := make(map[string]bool, len(typeParams))
		for _, tp := range typeParams {
			typeParamSet[tp.Name] = true
		}
		for i := range decorators {
			dec := &decorators[i]
			if dec.Name != "derive" {
				continue
			}
			for _, arg := range dec.Args {
				st, ok := arg.(*ast.SimpleType)
				if !ok || !deriveSupported[st.Name] {
					continue
				}
				ifaceName := st.Name
				ifaceLine, ifaceCol := st.Line, st.Col
				derivePos := Pos{File: fa.FilePath, Line: ifaceLine, Col: ifaceCol}
				errs = append(errs, checkDeriveComponentTypes(fa, fa, impls, fileOf, n, typeName, ifaceName, derivePos, typeParamSet)...)
				// Synth bodies for Display/Debug emit StringInterp literals like
				// "Some(${Iface.to_string(_v0)})". At runtime, evalStringInterp
				// re-dispatches Display.to_string on the inner String parts
				// (the to_string return values), so (String, Display) must be
				// in the manifest regardless of which payload types the
				// @derive covers. Equatable/Hashable/Comparable synth bodies
				// don't emit StringInterp, so this only fires for Display and
				// Debug.
				if ifaceName == "Display" || ifaceName == "Debug" {
					fa.RecordManifest("String", "Display", Recording{
						Pos:  derivePos,
						Kind: RecordingKindDerivePayload,
						Derive: &DeriveCtx{
							Iface:     ifaceName,
							TypeName:  typeName,
							DerivePos: derivePos,
						},
					})
				}
			}
		}
	}
	return errs
}

// checkDeriveComponentTypes walks one (typeNode, ifaceName) pair and
// reports each component type that lacks an Iface impl. Component types
// are: struct fields (StructDef.Fields), enum variant payloads
// (EnumDef.Variants — DataTypeExpr for positional, Fields for struct
// variants, EmbeddedTypeExpr for embedded), or the distinct inner
// (TypeDef.InnerTypeExpr).
//
// Each component report names the field/variant/payload so the diagnostic
// is actionable. Position of the *error* is the @derive arg's site
// (`derivePos`), not the field's, because that's where the user adds or
// removes the derive. Recordings, however, carry richer context via
// DeriveCtx: the @derive position, the offending field's name, and the
// field's source position. The component's own position drives the
// Recording.Pos so the missing-impl diagnostic can render "Holder.w on
// foo.nomi:7" instead of pointing at the bare `@derive` line.
//
// Generic-instantiation recursion: when a component's base type itself
// has an Iface impl AND carries type arguments (e.g. `w: Wrapper<C>`
// where Wrapper @derives Display), the synthesized Display body on
// Wrapper will recursively dispatch Display.to_string on its inner
// C-typed field at runtime. To pre-register that dispatch entry, each
// TypeArg gets its own Recording attributed to the *current* field
// (Holder.w), not Wrapper's synth body. Without this, a (Display, C)
// demand from Holder's perspective is unrecorded and the runtime
// fails with "Display.to_string: no implementation for type 'C'" at
// a synth-band position. The recursion uses the same DeriveCtx as the
// outer field — the user's actionable fix is on Holder's `w` field,
// not Wrapper's synthesizer.
//
// fa is the analysis of the file that declares typeNode, which names the
// component types; into is that of the file the derived impl belongs to,
// whose manifest the demands go in. They differ for a derive written for
// another file's type (CheckForeignDeriveBounds): the impl, and so what its
// body demands, is the deriving file's, and a check that rebuilds one file
// and keeps the other must find each demand once, in the file it rebuilt.
func checkDeriveComponentTypes(fa, into *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, typeNode ast.Node, typeName, ifaceName string, derivePos Pos, typeParamSet map[string]bool) []TypeError {
	var errs []TypeError
	declFA := fa
	var report func(fa *FileAnalysis, componentDesc, fieldName string, fieldPos Pos, te ast.TypeExpr)
	report = func(fa *FileAnalysis, componentDesc, fieldName string, fieldPos Pos, te ast.TypeExpr) {
		if te == nil {
			return
		}
		if target, targetFA := deriveAliasTarget(fa, fileOf, te, map[*Symbol]bool{}); target != te {
			// `m: Map<Key, Int>` under `typealias Key String`, or
			// `m: counts.Counts` under another file's alias: the field's
			// type is the alias's target, read in the file that declares
			// it, whose impls the body reaches.
			report(targetFA, componentDesc, fieldName, fieldPos, target)
			return
		}
		if fn := functionTypeIn(te); fn != nil && noEqualityIface[ifaceName] {
			// A function value has no equality, so no hash or order: a
			// derived body would compare it.
			errs = append(errs, TypeError{
				Line: fieldPos.Line, Col: fieldPos.Col, File: fieldPos.File,
				Message: fmt.Sprintf("no impl of `%s` for `%s` (required via `derive %s for %s`, field `%s`)",
					ifaceName, fn.TypeString(), ifaceName, typeName, fieldName),
			}.WithHint(fmt.Sprintf("a function value has no equality; write an `impl %s for %s` that leaves the field out", ifaceName, typeName)))
			return
		}
		if ifaceName == "ToJson" || ifaceName == "FromJson" {
			if bad, help := jsonFieldGap(fa, fileOf, te, map[*Symbol]bool{}); bad != nil {
				errs = append(errs, TypeError{
					Line: fieldPos.Line, Col: fieldPos.Col, File: fieldPos.File,
					Message: fmt.Sprintf("no impl of `%s` for `%s` (required via `derive %s for %s`, field `%s`)",
						ifaceName, bad.TypeString(), ifaceName, typeName, fieldName),
				}.WithHint(help))
				return
			}
		}
		if parts, ok := structuralDeriveParts(te, ifaceName); ok {
			// A tuple or anonymous struct implements the interface when
			// each part does (spec §12 *Tuples, anonymous structs and
			// functions*), so the derived body's demand is each part's.
			for _, p := range parts {
				report(fa, componentDesc, fieldName, fieldPos, p)
			}
			return
		}
		baseName := TypeExprBaseName(te)
		if baseName == "" {
			// Function/anonymous types — synthesizer doesn't recurse into
			// these as `Iface.method` callees today; skipping matches what
			// the runtime would do and avoids a confusing "function type
			// has no impl" error.
			return
		}
		if typeParamSet[baseName] {
			// Type-param reference — the implicit `T: Iface` bound carries the
			// requirement to the call site.
			return
		}
		if base, baseFA, ok := deriveSubtypeBase(fa, fileOf, baseName); ok && ifaceName != "FromJson" {
			// A subtype's value is its base's and has the base's impls
			// (spec §4 *Subtypes*), so the derived body's demand is the
			// base's: `year: Int64` is Int's Comparable. FromJson is not:
			// the base's would build a value the subtype's rule never
			// checked.
			report(baseFA, componentDesc, fieldName, fieldPos, base)
			return
		}
		if isInterfaceTypeName(fa, baseName) {
			// Interface-typed field/payload (existential): the runtime
			// value at this slot is of some concrete type that implements
			// `baseName`, but we don't know which at the @derive site.
			// Iface dispatch on the value happens at runtime against the
			// stored type's impl — if that impl isn't there, the runtime
			// surfaces the failure with the actual type name. The static
			// check can't verify this case, so skip rather than emit a
			// blanket "interface 'X' does not implement Y" error that
			// the user can't act on without writing a manual impl.
			return
		}
		// Build the DeriveCtx once; both the outer-component recording and
		// any inner type-arg recursions share the same provenance shape:
		// the user's fix point is the field, not the synthesizer.
		ctx := &DeriveCtx{
			Iface:     ifaceName,
			TypeName:  typeName,
			DerivePos: derivePos,
			FieldName: fieldName,
			FieldPos:  fieldPos,
		}
		// Record (component, iface) unconditionally. When the impl
		// exists, this gives the manifest an entry for the impl that
		// the synthesized derive body will dispatch through. When the impl is MISSING, DetectMissingImpls
		// (run later by FinalizeCoherence) consumes the same manifest
		// entry to surface a "no impl of `Iface` for T" diagnostic with
		// the field's DeriveCtx provenance. Both consumers want the
		// recording; the legacy gate that skipped recording for the
		// missing case forced CheckDeriveBounds to emit its own terser
		// error and left FinalizeCoherence with nothing to diagnose.
		//
		// CheckDeriveBounds no longer emits its own field-impl error
		// for the missing case. The FinalizeCoherence path
		// (DetectMissingImpls) renders the richer "no impl of `Iface`
		// for T" diagnostic with full DeriveCtx provenance. Emitting
		// both produced two reports for one fix. CheckDeriveBounds's
		// outer Program().ImplIndex-nil guard already short-circuits the
		// whole pass for raw-test callers (BuildFile without an
		// AttachStdlibProjectImpls), so no graceful-degradation branch
		// is needed here — if we got past that guard, FinalizeCoherence
		// is the diagnostic owner.
		if deriveComponentHasEquality(fa, impls, fileOf, baseName, ifaceName) {
			// A declared type with equality and no impl of its own meets
			// Equatable and Hashable by it, as a bound does
			// (structural_bounds.go); its type arguments still must.
			for _, ta := range typeArgs(te) {
				errs = append(errs, recordDeriveTypeArg(fa, into, impls, fileOf, ifaceName, ta, ctx, typeParamSet)...)
			}
			return
		}
		ctx.NoEquality = deriveDemandNoEquality(fa, impls, fileOf, baseName, ifaceName)
		rec := Recording{
			Pos:        fieldPos,
			Kind:       RecordingKindDeriveSynth,
			Derive:     ctx,
			TypeOrigin: deriveComponentOrigin(fa, baseName),
		}
		into.RecordManifest(baseName, ifaceName, rec)
		errs = append(errs, stdDeriveGap(fa, impls, baseName, ifaceName, rec)...)
		if hasInterfaceImpl(fa, impls, baseName, ifaceName) && !phantomTypeArgs(baseName) {
			// Generic-instantiation recursion: when the base type itself
			// implements `ifaceName` and is being instantiated with type
			// arguments, the base type's @derive'd body will dispatch
			// Iface.method on each TypeArg slot. Attribute those nested
			// recordings to the *current* field so the diagnostic points
			// at the user's `w: Wrapper<C>` site, not Wrapper's synth.
			for _, ta := range typeArgs(te) {
				errs = append(errs, recordDeriveTypeArg(fa, into, impls, fileOf, ifaceName, ta, ctx, typeParamSet)...)
			}
		}
	}
	switch t := typeNode.(type) {
	case *ast.StructDef:
		for _, f := range t.Fields {
			if f.TypeAnnotation == nil {
				errs = append(errs, untypedFieldDerive(fa, f, typeName, ifaceName)...)
				continue
			}
			report(declFA, fmt.Sprintf("field '%s'", f.Name), f.Name, Pos{File: fa.FilePath, Line: f.Line, Col: f.Col}, f.TypeAnnotation)
		}
	case *ast.EnumDef:
		for _, v := range t.Variants {
			variantPos := Pos{File: fa.FilePath, Line: v.Line, Col: v.Col}
			switch v.Kind {
			case "bare":
				// No payload to verify.
			case "positional":
				// DataTypeExpr is either a single type or a FuncType (tuple)
				// for arity ≥ 2. Walk each arity slot independently so the
				// error message names the slot index.
				if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
					for i, p := range ft.Params {
						report(declFA, fmt.Sprintf("variant '%s' payload[%d]", v.Name, i), fmt.Sprintf("%s[%d]", v.Name, i), variantPos, p)
					}
				} else if v.DataTypeExpr != nil {
					report(declFA, fmt.Sprintf("variant '%s' payload", v.Name), v.Name, variantPos, v.DataTypeExpr)
				}
			case "struct":
				for _, f := range v.Fields {
					if f.TypeAnnotation == nil {
						errs = append(errs, untypedFieldDerive(fa, f, typeName, ifaceName)...)
						continue
					}
					report(declFA, fmt.Sprintf("variant '%s' field '%s'", v.Name, f.Name), v.Name+"."+f.Name, Pos{File: fa.FilePath, Line: f.Line, Col: f.Col}, f.TypeAnnotation)
				}
			case "embedded":
				report(declFA, fmt.Sprintf("variant '%s' embedded type", v.Name), v.Name, variantPos, v.EmbeddedTypeExpr)
			}
		}
	case *ast.TypeDef:
		if t.InnerTypeExpr == nil {
			// Zero-sized — body is the static-true / index-0 / "TypeName"
			// shape, no nested call to verify.
			return errs
		}
		innerPos := Pos{File: fa.FilePath, Line: t.Line, Col: t.Col}
		// Tuple inner: verify each element. Non-tuple inner: verify the
		// single inner type.
		if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 1 {
			for i, p := range ft.Params {
				report(declFA, fmt.Sprintf("inner tuple component[%d]", i), fmt.Sprintf("inner[%d]", i), innerPos, p)
			}
		} else {
			report(declFA, "inner type", "inner", innerPos, t.InnerTypeExpr)
		}
	}
	return errs
}

// untypedFieldDerive is the error at a field whose type comes from its
// default (`misses = 0`) under a derive that names each field's type: a
// derived from_json decodes a field by calling its type's from_json, which
// it writes from the annotation. The other derives read the fields' values
// only, and their bodies are checked as written ones are.
func untypedFieldDerive(fa *FileAnalysis, f ast.StructField, typeName, ifaceName string) []TypeError {
	if ifaceName != "FromJson" || f.Default == nil {
		return nil
	}
	return []TypeError{TypeError{
		Line: f.Line, Col: f.Col, File: fa.FilePath,
		Message: fmt.Sprintf("`derive FromJson for %s` needs field '%s' to have a written type", typeName, f.Name),
	}.WithHint(fmt.Sprintf("write its type: `%s: T = %s`", f.Name, format.RenderNode(f.Default)))}
}

// structuralDeriveParts answers the parts of te when te is a tuple or
// anonymous struct type that implements ifaceName when each part does: a
// tuple for Equatable, Hashable, Comparable and Display, an anonymous
// struct for all of them but Comparable, which it cannot implement, and for
// ToJson and FromJson.
func structuralDeriveParts(te ast.TypeExpr, ifaceName string) ([]ast.TypeExpr, bool) {
	switch t := te.(type) {
	case *ast.FuncType:
		if t.Return != nil {
			return nil, false
		}
		switch ifaceName {
		case "Equatable", "Hashable", "Comparable", "Display":
			return t.Params, true
		}
	case *ast.AnonStructType:
		switch ifaceName {
		case "Equatable", "Hashable", "Display", "ToJson", "FromJson":
			parts := make([]ast.TypeExpr, len(t.Fields))
			for i, f := range t.Fields {
				parts[i] = f.TypeAnnotation
			}
			return parts, true
		}
	}
	return nil, false
}

// jsonFieldGap answers the part of te, a field type under a derived ToJson
// or FromJson, that no impl of either covers, with the help for it, or nil:
// a tuple, which implements neither (spec §12 *Tuples, anonymous structs
// and functions*), and a Map whose key is not String, since std implements
// both for Map<String, V> alone (a JSON object's keys are strings). It
// looks through aliases, anonymous struct fields and std's containers,
// whose impls need their elements to implement the interface. A function
// is left to the other checks.
func jsonFieldGap(fa *FileAnalysis, fileOf declFiles, te ast.TypeExpr, seen map[*Symbol]bool) (ast.TypeExpr, string) {
	switch t := te.(type) {
	case nil:
		return nil, ""
	case *ast.FuncType:
		if t.Return != nil {
			return nil, ""
		}
		return te, "a tuple implements neither `ToJson` nor `FromJson`, since JSON has no tuple; use an anonymous struct, `{a: Int, b: String}`, or a list"
	case *ast.AnonStructType:
		for _, f := range t.Fields {
			if bad, help := jsonFieldGap(fa, fileOf, f.TypeAnnotation, seen); bad != nil {
				return bad, help
			}
		}
		return nil, ""
	case *ast.GenericType:
		switch t.Name {
		case "Map":
			if len(t.Params) == 2 {
				if key, _ := deriveAliasTarget(fa, fileOf, t.Params[0], seen); !isStringTypeExpr(key) {
					return te, "std implements `ToJson` and `FromJson` for `Map<String, V>` alone, since a JSON object's keys are strings; key the map by String"
				}
				return jsonFieldGap(fa, fileOf, t.Params[1], seen)
			}
		case "List", "Vector", "Set", "Maybe":
			for _, p := range t.Params {
				if bad, help := jsonFieldGap(fa, fileOf, p, seen); bad != nil {
					return bad, help
				}
			}
		}
		return nil, ""
	case *ast.SimpleType, *ast.QualifiedType:
		if target, targetFA := deriveAliasTarget(fa, fileOf, te, seen); target != te {
			return jsonFieldGap(targetFA, fileOf, target, seen)
		}
	}
	return nil, ""
}

// deriveAliasTarget answers the type a `typealias` named by te stands for,
// through chains of aliases, with the analysis of the file that declares
// it, or te itself and fa: a derive's component type, or a type argument of
// one, is what the alias names, whose impls the derived body reaches. The
// alias is the symbol the file resolved te's name to, written bare or
// imported (`Counts`) or through its file (`counts.Counts`), and its target
// names types in its own file's scope.
func deriveAliasTarget(fa *FileAnalysis, fileOf declFiles, te ast.TypeExpr, seen map[*Symbol]bool) (ast.TypeExpr, *FileAnalysis) {
	for {
		alias := resolvedTypeAlias(typeExprSymbol(fa, te))
		if alias == nil || seen[alias] {
			return te, fa
		}
		node, ok := alias.Node.(*ast.TypeAlias)
		if !ok || node.TargetTypeExpr == nil {
			return te, fa
		}
		seen[alias] = true
		if alias.SourceFile != "" && fileOf != nil {
			if decl := fileOf(alias.SourceFile, alias); decl != nil {
				fa = decl
			}
		}
		te = node.TargetTypeExpr
	}
}

// typeExprSymbol is the symbol fa resolved te's name to, for a type written
// as a name, bare or through its file (`Counts`, `counts.Counts`), or nil.
func typeExprSymbol(fa *FileAnalysis, te ast.TypeExpr) *Symbol {
	if fa == nil {
		return nil
	}
	switch t := te.(type) {
	case *ast.SimpleType:
		if sym := fa.References[Pos{Line: t.Line, Col: t.Col}]; sym != nil {
			return sym
		}
		if fa.ModuleScope != nil {
			return fa.ModuleScope.Lookup(t.Name)
		}
	case *ast.QualifiedType:
		if m, ok := t.Member.(*ast.SimpleType); ok {
			return fa.References[Pos{Line: m.Line, Col: m.Col}]
		}
	}
	return nil
}

// isStringTypeExpr reports whether te names std's String.
func isStringTypeExpr(te ast.TypeExpr) bool {
	st, ok := te.(*ast.SimpleType)
	return ok && st.Name == "String"
}

// noEqualityIface is the derivable interfaces whose derived body compares
// each component, so a component with no equality cannot have one.
var noEqualityIface = map[string]bool{"Equatable": true, "Hashable": true, "Comparable": true}

// functionTypeIn answers the first function type te is or holds, through
// tuples, type arguments and a module qualifier, or nil.
func functionTypeIn(te ast.TypeExpr) *ast.FuncType {
	switch t := te.(type) {
	case *ast.FuncType:
		if t.Return != nil {
			return t
		}
		for _, p := range t.Params {
			if fn := functionTypeIn(p); fn != nil {
				return fn
			}
		}
	case *ast.GenericType:
		for _, p := range t.Params {
			if fn := functionTypeIn(p); fn != nil {
				return fn
			}
		}
	case *ast.QualifiedType:
		return functionTypeIn(t.Member)
	}
	return nil
}

// typeArgs returns the type-argument list of a TypeExpr — non-empty for
// GenericType, empty otherwise. Used by checkDeriveComponentTypes to
// recurse into nested generic instantiations the parent type's @derive
// will dispatch through.
func typeArgs(te ast.TypeExpr) []ast.TypeExpr {
	switch t := te.(type) {
	case *ast.GenericType:
		return t.Params
	case *ast.QualifiedType:
		return typeArgs(t.Member)
	}
	return nil
}

// phantomTypeArgs reports whether a type's arguments are phantom, so no
// derived body dispatches on them: std/regex's `Regex<C>`, whose C only
// types what `String.captures` answers (regex_literal.go). The walk here
// keys types by bare name, as the impl manifest does.
func phantomTypeArgs(baseName string) bool {
	return baseName == regexName
}

// recordDeriveTypeArg records (typeArg's base name, ifaceName) in into's
// manifest, attributed to the same DeriveCtx as the parent field, with te
// resolved in fa (checkDeriveComponentTypes). Recurses into the type-arg's
// own TypeArgs when the base type itself has an impl — same rationale as
// the outer report closure's generic-instantiation recursion: the impl's
// synth body will dispatch through each TypeArg slot too.
func recordDeriveTypeArg(fa, into *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, ifaceName string, te ast.TypeExpr, ctx *DeriveCtx, typeParamSet map[string]bool) []TypeError {
	if te == nil {
		return nil
	}
	// A type argument naming an alias (`Map<Key, V>` under `typealias Key
	// String`) is the alias's target, read in the file that declares it.
	te, fa = deriveAliasTarget(fa, fileOf, te, map[*Symbol]bool{})
	baseName := TypeExprBaseName(te)
	if baseName == "" {
		return nil
	}
	if typeParamSet[baseName] {
		// Type-param at the inner position — the outer @derive's
		// implicit bound carries the requirement.
		return nil
	}
	if isInterfaceTypeName(fa, baseName) {
		// Existential at the inner position — runtime resolves.
		return nil
	}
	if deriveComponentHasEquality(fa, impls, fileOf, baseName, ifaceName) {
		var errs []TypeError
		for _, ta := range typeArgs(te) {
			errs = append(errs, recordDeriveTypeArg(fa, into, impls, fileOf, ifaceName, ta, ctx, typeParamSet)...)
		}
		return errs
	}
	recCtx := ctx
	if holds := deriveDemandNoEquality(fa, impls, fileOf, baseName, ifaceName); holds != ctx.NoEquality {
		// The field's context, saying what this type argument holds.
		argCtx := *ctx
		argCtx.NoEquality = holds
		recCtx = &argCtx
	}
	rec := Recording{
		Pos:        ctx.FieldPos,
		Kind:       RecordingKindDeriveSynth,
		Derive:     recCtx,
		TypeOrigin: deriveComponentOrigin(fa, baseName),
	}
	into.RecordManifest(baseName, ifaceName, rec)
	errs := stdDeriveGap(fa, impls, baseName, ifaceName, rec)
	// Recurse further: an impl on a generic type will dispatch through
	// each layer of its TypeArgs in turn.
	if hasInterfaceImpl(fa, impls, baseName, ifaceName) && !phantomTypeArgs(baseName) {
		for _, inner := range typeArgs(te) {
			errs = append(errs, recordDeriveTypeArg(fa, into, impls, fileOf, ifaceName, inner, ctx, typeParamSet)...)
		}
	}
	return errs
}

// deriveComponentHasEquality reports whether baseName, a derive's component
// type, meets ifaceName (Equatable or Hashable) by its equality, as a bound
// does (structuralEqualityConformance): a struct, enum or distinct type the
// file can name, with no impl of the interface, whose components all have
// equality. Types are not resolved when derives are checked, so this reads
// the declarations: a component has equality when it is no function type,
// no Iter and no host type without an `impl Equatable`, at any depth.
func deriveComponentHasEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, baseName, ifaceName string) bool {
	if ifaceName != "Equatable" && ifaceName != "Hashable" || hasInterfaceImpl(fa, impls, baseName, ifaceName) {
		return false
	}
	return deriveDeclHasEquality(fa, impls, fileOf, baseName, map[string]bool{})
}

// deriveDeclHasEquality reports whether the declaration baseName names has
// equality: its own `impl Equatable`, or components that all have it.
func deriveDeclHasEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, baseName string, seen map[string]bool) bool {
	_, has := deriveDeclEquality(fa, impls, fileOf, baseName, seen)
	return has
}

// deriveNoEquality is what deriveComponentHasEquality found with no
// equality in baseName, for the help of the derive's missing impl: a part
// it holds (`(Int) -> Int`, a function value), or "" when baseName is
// itself the type with none, or the walk could not read its declaration.
// A derive's demand reaches the missing-impl diagnostic by names alone, so
// the recording carries it (DeriveCtx.NoEquality).
func deriveNoEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, baseName string) string {
	holds, has := deriveDeclEquality(fa, impls, fileOf, baseName, map[string]bool{})
	if has || strings.HasPrefix(holds, "`"+baseName+"`,") {
		return ""
	}
	return holds
}

// deriveDemandNoEquality is deriveNoEquality for a derive's demand of
// ifaceName on baseName: "" unless the demand is Equatable or Hashable,
// which baseName has no impl of.
func deriveDemandNoEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, baseName, ifaceName string) string {
	if ifaceName != "Equatable" && ifaceName != "Hashable" || hasInterfaceImpl(fa, impls, baseName, ifaceName) {
		return ""
	}
	return deriveNoEquality(fa, impls, fileOf, baseName)
}

// deriveDeclEquality is deriveDeclHasEquality, and when the declaration has
// no equality, the part of it that has none (deriveNoEquality), or "" when
// it is a host type or a name the walk cannot read.
func deriveDeclEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, baseName string, seen map[string]bool) (string, bool) {
	if hasInterfaceImpl(fa, impls, baseName, "Equatable") || seen[baseName] {
		return "", true
	}
	seen[baseName] = true
	if fa == nil || fa.ModuleScope == nil {
		return "", false
	}
	sym := fa.ModuleScope.Lookup(baseName)
	if sym == nil {
		return "", false
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Type != nil && IsRefinement(sym.Type) {
		// A subtype's values are its base's (spec §4 *Subtypes*), so it
		// has the base's equality. Its parents are named in its declaring
		// file, which a std subtype's deriving file may not import
		// (`PositiveDuration` over `NonNegativeDuration`), so the base is
		// read from the resolved type rather than from the declaration.
		base := RefinementBase(sym.Type)
		if name := concreteTypeName(base); name != "" && name != baseName {
			if hasInterfaceImpl(fa, impls, name, "Equatable") {
				return "", true
			}
			if _, isPrim := base.(*PrimitiveType); isPrim {
				return "", true
			}
		}
	}
	if td, isSubtype := sym.Node.(*ast.TypeDef); isSubtype && td.Subtype && sym.Type == nil && sym.SourceFile == "" {
		// A std subtype read before std's types are resolved, whose
		// declaring file this pass cannot reach. Every std subtype is over
		// a type with equality (a number, a Duration, a collection, a
		// range, a string, Json), and the caller checks its type
		// arguments.
		return "", true
	}
	// The declaration's parts name types in the file that declares it,
	// which the deriving file may not import: an `embeds Spot` of another
	// file's enum is that file's Spot.
	declFA, known := declaringFile(fa, fileOf, sym)
	if !known && sym.Type != nil {
		// A declaration out of reach (a std type seen from another file)
		// whose type is resolved: its equality is the type's, as `==`
		// decides it.
		hasImpl := func(t Type) bool {
			name := concreteTypeName(t)
			return name != "" && hasInterfaceImpl(fa, impls, name, "Equatable")
		}
		if part, none := noEqualityPartWith(sym.Type, hasImpl, map[Type]bool{}); none {
			return fmt.Sprintf("`%s`, %s", part, noEqualityWhat(part)), false
		}
		return "", true
	}
	fa = declFA
	params := map[string]bool{}
	var parts []ast.TypeExpr
	switch d := sym.Node.(type) {
	case *ast.StructDef:
		for _, tp := range d.TypeParams {
			params[tp.Name] = true
		}
		for _, f := range d.Fields {
			parts = append(parts, f.TypeAnnotation)
		}
	case *ast.EnumDef:
		for _, tp := range d.TypeParams {
			params[tp.Name] = true
		}
		for _, v := range d.Variants {
			parts = append(parts, v.DataTypeExpr, v.EmbeddedTypeExpr)
			for _, f := range v.Fields {
				parts = append(parts, f.TypeAnnotation)
			}
		}
	case *ast.TypeDef:
		for _, tp := range d.TypeParams {
			params[tp.Name] = true
		}
		parts = append(parts, d.InnerTypeExpr)
	case *ast.ExternType:
		// A host type, whose equality only its own impl gives.
		return fmt.Sprintf("`%s`, a host type with no `impl Equatable`", baseName), false
	default:
		// A name that is no declared type.
		return "", false
	}
	for _, te := range parts {
		if holds, has := deriveTypeEquality(fa, impls, fileOf, te, params, seen); !has {
			return holds, false
		}
	}
	return "", true
}

// deriveSubtypeBase is a parent of the non-generic subtype baseName names
// in fa, written as a type the returned file resolves, or false when
// baseName is no such subtype. A subtype's values are its base's, so any
// parent stands for it (spec §4 *Subtypes*). Types may not be resolved when
// derives are checked, so it reads the declaration when the file that
// declares it is in reach, and otherwise the resolved type.
func deriveSubtypeBase(fa *FileAnalysis, fileOf declFiles, baseName string) (ast.TypeExpr, *FileAnalysis, bool) {
	if fa == nil || fa.ModuleScope == nil {
		return nil, nil, false
	}
	sym := fa.ModuleScope.Lookup(baseName)
	if sym == nil {
		return nil, nil, false
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	td, ok := sym.Node.(*ast.TypeDef)
	if !ok {
		// A symbol read from a module's interface carries its type and no
		// declaration.
		return subtypeBaseFromType(fa, sym)
	}
	if !td.Subtype || td.InnerTypeExpr == nil || len(td.TypeParams) != 0 {
		return nil, nil, false
	}
	declFA, known := declaringFile(fa, fileOf, sym)
	if known && typeExprSymbol(declFA, td.InnerTypeExpr) != nil {
		return td.InnerTypeExpr, declFA, true
	}
	if sym.Type != nil || known {
		// The parent is written in a file out of reach: a std subtype
		// (`PositiveInt` over `NonNegativeInt`, in std/int) seen from
		// another file. The declaration's positions mean nothing in fa, and
		// its parent's name may not resolve there, so the parent is read
		// from the resolved type.
		return subtypeBaseFromType(fa, sym)
	}
	// Std's own types are not resolved yet, and the file declaring sym is
	// out of reach: the parent is looked up in fa by its name alone, as
	// `Int64`'s `Int` is everywhere. One fa cannot name leaves the
	// component checked as the subtype itself (deriveDeclHasEquality).
	if st, ok := td.InnerTypeExpr.(*ast.SimpleType); ok && fa.ModuleScope.Lookup(st.Name) != nil {
		return &ast.SimpleType{Name: st.Name}, fa, true
	}
	return nil, nil, false
}

// subtypeBaseFromType is deriveSubtypeBase from sym's resolved type: the
// nearest ancestor of the non-generic subtype that fa names as the same
// type. `PositiveInt` seen from a file that names neither `NonNegativeInt`
// nor `NonZeroInt` is `Int`, the base every parent reaches.
func subtypeBaseFromType(fa *FileAnalysis, sym *Symbol) (ast.TypeExpr, *FileAnalysis, bool) {
	dt, ok := sym.Type.(*DistinctType)
	if !ok || !dt.Subtype || dt.Inner == nil || len(dt.TypeParams) != 0 {
		return nil, nil, false
	}
	seen := map[Type]bool{dt: true}
	queue := RefinementParents(dt)
	for len(queue) > 0 {
		p := resolveTypeVar(queue[0])
		queue = queue[1:]
		if p == nil || seen[p] {
			continue
		}
		seen[p] = true
		if te := typeNamedIn(fa, p); te != nil {
			return te, fa, true
		}
		queue = append(queue, RefinementParents(p)...)
	}
	return nil, nil, false
}

// typeNamedIn is a type expression naming t, a non-generic nominal type, by
// its name when fa's scope resolves that name to t, or nil.
func typeNamedIn(fa *FileAnalysis, t Type) ast.TypeExpr {
	var name string
	switch ty := t.(type) {
	case *PrimitiveType:
		name = ty.Name_
	case *DistinctType:
		if len(ty.TypeArgs) == 0 && !ty.Intersection {
			name = ty.Name
		}
	case *StructType:
		if len(ty.TypeArgs) == 0 {
			name = ty.Name
		}
	case *EnumType:
		if len(ty.TypeArgs) == 0 {
			name = ty.Name
		}
	}
	if name == "" || fa == nil || fa.ModuleScope == nil {
		return nil
	}
	sym := fa.ModuleScope.Lookup(name)
	if sym == nil {
		return nil
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Type != t {
		return nil
	}
	return &ast.SimpleType{Name: name}
}

// declFiles finds the analysis of a file of the build that declares sym:
// by path, the SourceFile of a symbol of the program's own files, or for a
// symbol with none, a std module's, the build's file whose definitions
// hold it. Nil when the build has no such file, and a nil declFiles finds
// none.
type declFiles func(path string, sym *Symbol) *FileAnalysis

// buildDeclFiles is the declFiles over a build's files, which remembers
// the file it found for each symbol with no path.
func buildDeclFiles(files map[string]*FileAnalysis) declFiles {
	byPath := make(map[string]*FileAnalysis, len(files))
	for _, fa := range files {
		if fa != nil && fa.FilePath != "" {
			byPath[fa.FilePath] = fa
		}
	}
	found := map[*Symbol]*FileAnalysis{}
	return func(path string, sym *Symbol) *FileAnalysis {
		if path != "" {
			return byPath[path]
		}
		if sym == nil {
			return nil
		}
		if fa, ok := found[sym]; ok {
			return fa
		}
		var decl *FileAnalysis
		for _, fa := range files {
			if fa != nil && fa.Definitions[sym.Pos] == sym {
				decl = fa
				break
			}
		}
		found[sym] = decl
		return decl
	}
}

// declaringFile answers the analysis of the file that declares sym, and
// true: fa when fa declares it, or a file of the build that fileOf finds.
// Otherwise it answers fa and false: sym is declared in a file out of reach
// (a std module's, seen from a file checked against std's interfaces),
// whose positions mean nothing in fa, though its names may still be looked
// up there.
func declaringFile(fa *FileAnalysis, fileOf declFiles, sym *Symbol) (*FileAnalysis, bool) {
	if fa == nil || sym == nil {
		return fa, false
	}
	if (sym.SourceFile != "" && sym.SourceFile == fa.FilePath) || fa.Definitions[sym.Pos] == sym {
		return fa, true
	}
	if fileOf != nil {
		if decl := fileOf(sym.SourceFile, sym); decl != nil && decl.ModuleScope != nil {
			return decl, true
		}
	}
	return fa, false
}

// deriveTypeEquality reports whether te, a component type written in a
// declaration whose type parameters are params, has equality, and when it
// has none, the part that has none (deriveNoEquality).
func deriveTypeEquality(fa *FileAnalysis, impls *ProjectImplIndex, fileOf declFiles, te ast.TypeExpr, params map[string]bool, seen map[string]bool) (string, bool) {
	if te == nil {
		return "", true
	}
	if fn := functionTypeIn(te); fn != nil {
		return fmt.Sprintf("`%s`, a function value", fn.TypeString()), false
	}
	if parts, ok := structuralDeriveParts(te, "Equatable"); ok {
		for _, p := range parts {
			if holds, has := deriveTypeEquality(fa, impls, fileOf, p, params, seen); !has {
				return holds, false
			}
		}
		return "", true
	}
	baseName := TypeExprBaseName(te)
	if baseName == "" || params[baseName] {
		return "", true
	}
	for _, ta := range typeArgs(te) {
		if holds, has := deriveTypeEquality(fa, impls, fileOf, ta, params, seen); !has {
			return holds, false
		}
	}
	if isInterfaceTypeName(fa, baseName) {
		if baseName == "Iter" {
			return "an Iter", false
		}
		return "", true
	}
	return deriveDeclEquality(fa, impls, fileOf, baseName, seen)
}

// deriveComponentOrigin is the build key of the file that declares the
// component type named baseName as fa sees it (`std/json` for
// `Json.ShapeError`), or "" when the name resolves to no nominal type. A
// derive demand carries it so the missing-impl diagnostic can tell a std
// type, which the program cannot derive or implement, from its own.
func deriveComponentOrigin(fa *FileAnalysis, baseName string) string {
	if fa == nil || fa.ModuleScope == nil {
		return ""
	}
	sym := fa.ModuleScope.Lookup(baseName)
	if sym == nil {
		return ""
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Type == nil {
		return ""
	}
	if origin, ok := nominalOrigin(sym.Type); ok {
		return origin
	}
	return ""
}

// stdDeriveGap is the error for a derive in a std file whose component
// rec names has no impl of iface. DetectMissingImpls leaves out a demand
// every recording of which is the stdlib's (its hands-off rule), so a std
// derive over such a component would pass the front end, and the builder
// would then decline the derived body. A program never declares std's
// derives, so the error is reported here, where std's own analysis sees it.
func stdDeriveGap(fa *FileAnalysis, impls *ProjectImplIndex, baseName, iface string, rec Recording) []TypeError {
	if !missingImplsChecked(iface) || !isStdlibRecording(rec) || hasInterfaceImpl(fa, impls, baseName, iface) {
		return nil
	}
	return []TypeError{TypeError{
		File: rec.Pos.File, Line: rec.Pos.Line, Col: rec.Pos.Col,
		Message: fmt.Sprintf("no impl of `%s` for `%s` (required via %s)", iface, baseName, formatRecordingVia(rec)),
	}.WithHint(missingImplHelp(iface, baseName, rec.TypeOrigin, []Recording{rec}))}
}

// hasInterfaceImpl reports whether the named type has an Iface impl
// visible from this file's analysis. Consults two sources in order:
//
//   - fa.Impls — the file's own impl table, which carries the @derive
//     synthesizer's own emitted entries from the earlier build pass.
//   - impls.Impls — the project-level impl index built by
//     buildProjectImplIndex (covers stdlib + sibling impls). In
//     BuildProjectWithCache it is built BEFORE CheckDeriveBounds
//     runs, so this branch is the load-bearing
//     source for cross-file / stdlib impl knowledge here.
//
// Caller treats `false` as "no impl found, error" — boolean is sufficient
// because the per-component report names both the type and the missing
// interface.
func hasInterfaceImpl(fa *FileAnalysis, impls *ProjectImplIndex, typeName, ifaceName string) bool {
	if fa != nil && fa.Impls != nil {
		if ifaces, ok := fa.Impls[typeName]; ok && ifaces[ifaceName] {
			return true
		}
	}
	if impls != nil {
		if ifaces, ok := impls.Impls[typeName]; ok && ifaces[ifaceName] {
			return true
		}
	}
	return false
}

// isInterfaceTypeName reports whether the named symbol resolves to an
// interface in the file's scope chain. Used by checkDeriveComponentTypes
// to skip interface-typed field slots — those are existentials whose
// runtime value carries a concrete impl that the static check can't
// verify (and shouldn't try to). Unrecognised names also return false,
// landing the caller in the "concrete type without impl" error path,
// which is correct: a name that resolves to nothing in scope already
// surfaces as an undefined-type error elsewhere.
func isInterfaceTypeName(fa *FileAnalysis, name string) bool {
	if fa == nil || fa.ModuleScope == nil {
		return false
	}
	sym := fa.ModuleScope.Lookup(name)
	if sym == nil {
		return false
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Kind == SymbolInterface
}

// boundedTypeParams mirrors the source type's TypeParams onto a synthesized
// FuncDef, attaching the named interface as a bound on each. Spec §12 *Derive*:
// `@derive Iface struct Box<T>` synthesizes `fn equal(a: Box<T>, b: Box<T>):
// Bool` with the implicit bound `T: Iface`. Without the bound the type
// checker would accept calls with a payload type that has no Iface impl;
// the runtime would then surface "no impl found" with synth-band positions.
//
// User-written bounds on the source type (e.g. `where T: SomeOther`) are NOT
// propagated; only the @derive'd interface is added as a bound, matching
// what spec §12 *Derive* documents. If the user wants tighter bounds they can
// hand-write the impl.
func boundedTypeParams(typeParams []ast.TypeParam, ifaceName string, line, col int) []ast.TypeParam {
	if len(typeParams) == 0 {
		return nil
	}
	out := make([]ast.TypeParam, len(typeParams))
	for i, tp := range typeParams {
		out[i] = ast.TypeParam{
			Name:   tp.Name,
			Bounds: []ast.TypeExpr{&ast.SimpleType{Name: ifaceName, Line: line, Col: col}},
			Line:   line,
			Col:    col,
		}
	}
	return out
}

// ---------------------------------------------------------------------------
// Hashable synthesizer
// ---------------------------------------------------------------------------

// synthesizeDeriveHashable emits a single `impl Hashable for T { fn hash(value: T) -> Int }`
// block whose body is structurally appropriate for the type's shape:
//
//   - Struct: left-fold mix `Hashable.hash(value.f0) * 31 + Hashable.hash(value.f1) * 31 + ...`.
//     0-field struct: body is `0`. 1-field: bare `Hashable.hash(value.f)` (no mix).
//   - Enum: outer `case value` with one branch per variant; branch body mixes
//     the variant's declaration index (as IntLit) with the structural hash of
//     its payload. Bare variant: just the index. Variant index is per
//     spec §12 *Derive* — declaration order determines hash buckets.
//   - Distinct type: zero-sized → 0; tuple inner → unwrap then mix component
//     hashes; primitive / generic / qualified → unwrap then delegate to
//     `Hashable.hash` on the inner value.
//
// Position info on every synthesized node points at the type decl's line/col
// during construction; uniquifyPositions then walks the result and stamps
// unique (line, col) per node so the analyzer's References / Definitions maps
// don't suffer from position aliasing. Mirrors the Equatable synthesizer's
// shape — see synthesizeDeriveEquatable.
func synthesizeDeriveHashable(typeNode ast.Node, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(synthKindHashable)
	col := 1

	body := hashableBody(typeNode, line, col)
	if body == nil {
		return nil
	}

	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       "hash",
		TypeParams: boundedTypeParams(srcParams, "Hashable", line, col),
		Params: []ast.Param{
			{Name: "value", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: &ast.SimpleType{Name: "Int", Line: line, Col: col},
		Body:           &ast.Block{Stmts: body, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// hashableBody returns the statement list for the synthesized hash fn body,
// dispatched on the type decl's shape. Each value-position expression is
// wrapped in *ast.ExprStmt to match what the parser produces for top-level
// block statements.
func hashableBody(typeNode ast.Node, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(hashableStructExpr(t.Fields, "value", line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(hashableEnumExpr(t, line, col), line, col)}
	case *ast.TypeDef:
		return hashableDistinctStmts(t, line, col)
	case *ast.ExternType:
		// Derive-as-assertion (see equatableBody): all values of a
		// trivial-structure host type are equal, so they share one hash
		// bucket — the equals/hash agreement law holds by construction.
		return []ast.Node{exprStmt(intLit(0, line, col), line, col)}
	}
	return nil
}

// hashableStructExpr builds the left-fold mix of `Hashable.hash(<obj>.f)`
// for each field. obj names the receiver ("value" at top level, or a binding
// like a struct-pattern field name from an enum-variant case body). For
// 0-field structs the result is the bare `0` int literal; for 1-field, the
// bare `Hashable.hash(obj.f)` call (no mix).
func hashableStructExpr(fields []ast.StructField, obj string, line, col int) ast.Node {
	if len(fields) == 0 {
		return intLit(0, line, col)
	}
	parts := make([]ast.Node, len(fields))
	for i, f := range fields {
		parts[i] = hashableHashCall(
			fieldAccess(identExpr(obj, line, col), f.Name, line, col),
			line, col,
		)
	}
	return mixHashChain(parts, line, col)
}

// hashableEnumExpr builds the outer `case value { ... }` expression. Each
// variant's branch body is `<index> * 31 + <payload hash>`, or just `<index>`
// for bare variants. Variant declaration order determines the index — same
// as the spec §12 *Derive* description for `@derive Hashable` on enums.
func hashableEnumExpr(e *ast.EnumDef, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants))
	for i, v := range e.Variants {
		branches = append(branches, ast.CaseBranch{
			Pattern: enumVariantPattern(e.Name, v, "_v", line, col),
			Body:    hashableVariantBody(v, i, line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{
		Value:    identExpr("value", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// hashableVariantBody builds the per-variant branch body:
//
//   - bare:                 IntLit(index)
//   - positional arity 1:   index * 31 + Hashable.hash(v0)
//   - positional arity N:   index * 31 + (Hashable.hash(v0) * 31 + Hashable.hash(v1) ...)
//   - struct, 0 fields:     IntLit(index)
//   - struct, N fields:     index * 31 + (Hashable.hash(v_<f>) ... mix)
//   - embedded:             index * 31 + Hashable.hash(v0)
//
// The variant pattern's binding suffix is "_v" (see enumVariantPattern call
// in hashableEnumExpr); `positionalBindName(i, "_v")` yields `v0`, `v1`, ...
// and struct patterns bind each field as `v_<field>` (fieldBindName).
func hashableVariantBody(v ast.EnumVariant, index int, line, col int) ast.Node {
	idx := intLit(int64(index), line, col)
	switch v.Kind {
	case "bare":
		return idx
	case "positional":
		arity := 1
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			arity = len(ft.Params)
		}
		parts := make([]ast.Node, arity)
		for i := 0; i < arity; i++ {
			parts[i] = hashableHashCall(identExpr(positionalBindName(i, "_v"), line, col), line, col)
		}
		return mixHash(idx, mixHashChain(parts, line, col), line, col)
	case "struct":
		if len(v.Fields) == 0 {
			return idx
		}
		parts := make([]ast.Node, len(v.Fields))
		for i, f := range v.Fields {
			parts[i] = hashableHashCall(identExpr(fieldBindName(f.Name, "_v"), line, col), line, col)
		}
		return mixHash(idx, mixHashChain(parts, line, col), line, col)
	case "embedded":
		return mixHash(
			idx,
			hashableHashCall(identExpr(positionalBindName(0, "_v"), line, col), line, col),
			line, col,
		)
	}
	return idx
}

// hashableDistinctStmts handles `type Name InnerType` and zero-sized
// `type Name`. Zero-sized → body is the IntLit `0`. For tuple inner: unwrap
// then mix the component hashes via tuple-element field access on the
// unwrapped binding (`inner.first`, `inner.second`, ...). For non-tuple inner:
// unwrap then delegate to `Hashable.hash(inner)` on the unwrapped value.
func hashableDistinctStmts(t *ast.TypeDef, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(intLit(0, line, col), line, col)}
	}
	stmts := []ast.Node{
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "inner", Line: line, Col: col},
			Value:    identExpr("value", line, col),
			Line:     line,
			Col:      col,
		},
	}
	if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 1 {
		parts := make([]ast.Node, len(ft.Params))
		for i := range ft.Params {
			parts[i] = hashableHashCall(
				fieldAccess(identExpr("inner", line, col), tupleItemName(i), line, col),
				line, col,
			)
		}
		stmts = append(stmts, exprStmt(mixHashChain(parts, line, col), line, col))
		return stmts
	}
	stmts = append(stmts, exprStmt(
		hashableHashCall(identExpr("inner", line, col), line, col),
		line, col,
	))
	return stmts
}

// hashableHashCall wraps an argument expression in `Hashable.hash(<arg>)`.
// Mirrors equatableEqualsCall; the callee is FieldAccess on the `Hashable`
// type-ident so the call routes through the same interface-qualified
// dispatch path as user-written `Hashable.hash(x)`.
func hashableHashCall(arg ast.Node, line, col int) ast.Node {
	callee := &ast.FieldAccess{
		Object: &ast.TypeIdent{Name: "Hashable", Line: line, Col: col},
		Field:  &ast.Ident{Name: "hash", Line: line, Col: col},
		Line:   line,
		Col:    col,
	}
	return &ast.Call{
		Func: callee,
		Args: []ast.Node{arg},
		Line: line,
		Col:  col,
	}
}

// mixHashChain folds a list of int-typed expressions into the canonical
// left-fold mix: `[h0, h1, h2]` → `h0 * 31 + h1 * 31 + h2` (parsed as
// `((h0 * 31) + h1) * 31 + h2` under standard precedence). Empty list
// returns `0`; single element returns itself unchanged.
//
// Note: this matches the FNV-style multiply-then-add convention used by
// Java's String#hashCode and most language-level structural hashes — same
// behaviour the spec §12 *Derive* example assumes for `@derive Hashable`.
func mixHashChain(parts []ast.Node, line, col int) ast.Node {
	if len(parts) == 0 {
		return intLit(0, line, col)
	}
	out := parts[0]
	for _, p := range parts[1:] {
		out = mixHash(out, p, line, col)
	}
	return out
}

// mixHash returns `<left> * 31 + <right>` as a Binary expression tree.
// `*` has higher precedence than `+` in Nomi, so the AST shape is
// `Binary(Op: "+", Left: Binary(Op: "*", Left: <left>, Right: 31),
// Right: <right>)`. 31 is the conventional small prime multiplier.
//
// Collision note: the `*31 + h` mix is fragile for small-int patterns
// the way Java's String#hashCode is — e.g. for primitive Int hashes
// (`Hashable.hash(Int)` returns the value itself), `Hashable.hash(
// Point{x: 0, y: 31}) == Hashable.hash(Point{x: 1, y: 0}) == 31`.
// Acceptable for v1's structural-hash contract (collisions reduce hash
// quality but don't violate the equals/hash agreement); upgrade to a
// proper FNV-1a / SipHash mix if a real workload demands it.
func mixHash(left, right ast.Node, line, col int) ast.Node {
	mul := &ast.Binary{
		Left:     left,
		Op:       "*",
		Right:    intLit(31, line, col),
		Wrapping: true, // hash mixing relies on modular arithmetic, not trapping
		Line:     line,
		Col:      col,
	}
	return &ast.Binary{
		Left:     mul,
		Op:       "+",
		Right:    right,
		Wrapping: true,
		Line:     line,
		Col:      col,
	}
}

// intLit returns `*ast.IntLit{Value: n, ...}` — Lexeme is empty since the
// node has no source representation. The formatter (which round-trips via
// Lexeme when set) would never see this — synthesized nodes don't reach
// the formatter — but uniquifyPositions and the analyzer do.
func intLit(n int64, line, col int) *ast.IntLit {
	return &ast.IntLit{Value: n, Line: line, Col: col}
}

// ---------------------------------------------------------------------------
// Comparable synthesizer
// ---------------------------------------------------------------------------

// synthesizeDeriveComparable emits a single `impl Comparable for T { fn compare(a: T,
// b: T) -> Ordering }` block whose body is structurally appropriate for the
// type's shape:
//
//   - Struct: lexicographic chain of `Comparable.compare(a.f, b.f)` over
//     fields in declaration order. Each link is a `case` on the prior
//     comparison's Ordering result — `Less -> Less`, `Greater -> Greater`,
//     `Equal -> <next-link>`. 0-field struct: body is bare `Equal`.
//   - Enum: outer `case a` with one branch per variant Vi; each branch is a
//     nested `case b` whose branches yield `Greater` for variants j < i,
//     compare payloads when j == i, and a wildcard `_ -> Less` arm catches
//     all variants j > i. Variant declaration order determines the total
//     order — same convention as Hashable's variant index.
//   - Distinct type: zero-sized → `Equal`; tuple inner → unwrap into `av` /
//     `bv` and lexicographic-compare on `.first`, `.second`, ...; primitive / generic
//     / qualified inner → unwrap and delegate to `Comparable.compare`.
//
// Position info on every synthesized node points at the type decl's line/col
// during construction; uniquifyPositions then walks the result and stamps
// unique (line, col) per node so the analyzer's References / Definitions maps
// don't suffer from position aliasing. Mirrors the Equatable + Hashable
// synthesizers' shape — see synthesizeDeriveEquatable.
func synthesizeDeriveComparable(typeNode ast.Node, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(synthKindComparable)
	col := 1

	body := comparableBody(typeNode, line, col)
	if body == nil {
		return nil
	}

	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       "compare",
		TypeParams: boundedTypeParams(srcParams, "Comparable", line, col),
		Params: []ast.Param{
			{Name: "a", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
			{Name: "b", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: &ast.SimpleType{Name: "Ordering", Line: line, Col: col},
		Body:           &ast.Block{Stmts: body, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// comparableBody returns the statement list for the synthesized compare fn
// body, dispatched on the type decl's shape. Each value-position expression
// is wrapped in *ast.ExprStmt to match what the parser produces for top-level
// block statements — the body walker silently skips raw expressions.
func comparableBody(typeNode ast.Node, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(comparableStructExpr(t.Fields, "a", "b", line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(comparableEnumExpr(t, line, col), line, col)}
	case *ast.TypeDef:
		return comparableDistinctStmts(t, line, col)
	case *ast.ExternType:
		// Derive-as-assertion (see equatableBody): with one inhabitant,
		// every comparison is a self-comparison. Same constant body as a
		// zero-sized distinct.
		return []ast.Node{exprStmt(orderingIdent("Equal", line, col), line, col)}
	}
	return nil
}

// comparableStructExpr builds the lexicographic compare chain over the
// named struct's fields in declaration order. obj1 / obj2 name the two
// receivers ("a" / "b" at top level). For 0-field structs the body is the
// bare `Equal` ident (matches the spec's "two empty records are equal —
// hence neither less nor greater" rule).
func comparableStructExpr(fields []ast.StructField, obj1, obj2 string, line, col int) ast.Node {
	if len(fields) == 0 {
		return orderingIdent("Equal", line, col)
	}
	pairs := make([]exprPair, len(fields))
	for i, f := range fields {
		pairs[i] = exprPair{
			left:  fieldAccess(identExpr(obj1, line, col), f.Name, line, col),
			right: fieldAccess(identExpr(obj2, line, col), f.Name, line, col),
		}
	}
	return lexCompare(pairs, line, col)
}

// exprPair pairs a left/right expression for one position in a
// lexicographic-compare chain. lexCompare folds a slice of these into the
// nested `case Comparable.compare(p0.left, p0.right) { Less -> Less |
// Greater -> Greater | Equal -> <next> }` shape.
type exprPair struct {
	left, right ast.Node
}

// lexCompare builds the lexicographic compare chain for a list of (left,
// right) pairs:
//
//	[]                           → Equal
//	[(la, lb)]                   → Comparable.compare(la, lb)
//	[(la, lb), (la', lb'), ...]  → case Comparable.compare(la, lb) {
//	                                 Less -> Less
//	                                 Greater -> Greater
//	                                 Equal -> <recurse on rest>
//	                               }
//
// The Less/Greater arms short-circuit (a non-Equal earlier comparison wins
// outright); Equal recurses into the rest of the chain. Used by struct
// fields, multi-positional variant payloads, struct-payload variants, and
// tuple-distinct components.
func lexCompare(pairs []exprPair, line, col int) ast.Node {
	if len(pairs) == 0 {
		return orderingIdent("Equal", line, col)
	}
	if len(pairs) == 1 {
		return comparableCompareCall(pairs[0].left, pairs[0].right, line, col)
	}
	rest := lexCompare(pairs[1:], line, col)
	return &ast.Case{
		Value: comparableCompareCall(pairs[0].left, pairs[0].right, line, col),
		Branches: []ast.CaseBranch{
			{
				Pattern: orderingPattern("Less", line, col),
				Body:    orderingIdent("Less", line, col),
				Line:    line,
				Col:     col,
			},
			{
				Pattern: orderingPattern("Greater", line, col),
				Body:    orderingIdent("Greater", line, col),
				Line:    line,
				Col:     col,
			},
			{
				Pattern: orderingPattern("Equal", line, col),
				Body:    rest,
				Line:    line,
				Col:     col,
			},
		},
		Line: line,
		Col:  col,
	}
}

// comparableEnumExpr builds the outer `case a { ... }` expression. For each
// variant Vi (declaration order), the branch body is a nested `case b {
// V0 -> Greater | V1 -> Greater | ... | Vi -> <compare payloads> | _ -> Less
// }`, where Vj < i arms yield Greater and the wildcard arm yields Less for
// all Vj > i. Variant declaration order determines the total order.
//
// For the LAST variant (i == N-1) the wildcard arm is omitted because the
// preceding explicit arms already cover every variant — adding `_ -> Less`
// would be unreachable. The exhaustiveness check sees N explicit variant
// arms and accepts the case as complete.
func comparableEnumExpr(e *ast.EnumDef, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants))
	for i, v := range e.Variants {
		branches = append(branches, ast.CaseBranch{
			Pattern: enumVariantPatternForA(e.Name, v, line, col),
			Body:    comparableNestedCaseOnB(e, i, v, line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{
		Value:    identExpr("a", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// comparableNestedCaseOnB builds the inner `case b { ... }` for one
// outer-variant branch where the outer matched variant Vi at index `i`. For
// every Vj with j < i: an explicit `EnumName.Vj(...) -> Greater` arm. For
// j == i: an `EnumName.Vi(...) -> <compare payloads>` arm. For j > i: a
// single trailing wildcard `_ -> Less` arm.
//
// When `i` is the last variant index, no wildcard is emitted because the
// preceding explicit arms cover every variant and a wildcard would be
// unreachable.
func comparableNestedCaseOnB(e *ast.EnumDef, i int, vi ast.EnumVariant, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants)+1)
	for j, vj := range e.Variants {
		switch {
		case j < i:
			// Bind with the b-side suffix so the binding name mirrors
			// what a same-variant branch would use; the body ignores
			// these bindings, but reusing the existing helper keeps
			// pattern construction uniform across variant kinds.
			branches = append(branches, ast.CaseBranch{
				Pattern: enumVariantPatternForB(e.Name, vj, line, col),
				Body:    orderingIdent("Greater", line, col),
				Line:    line,
				Col:     col,
			})
		case j == i:
			branches = append(branches, ast.CaseBranch{
				Pattern: enumVariantPatternForB(e.Name, vj, line, col),
				Body:    comparableVariantPayload(vi, line, col),
				Line:    line,
				Col:     col,
			})
		}
	}
	if i < len(e.Variants)-1 {
		branches = append(branches, ast.CaseBranch{
			Pattern: &ast.WildcardPattern{Line: line, Col: col},
			Body:    orderingIdent("Less", line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{
		Value:    identExpr("b", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// comparableVariantPayload builds the same-variant arm body — the
// lexicographic compare of the matched payload bindings:
//
//   - bare:                 Equal (no payload to compare)
//   - positional arity 1:   Comparable.compare(a0, b0)
//   - positional arity N:   lex chain over (a0, b0), (a1, b1), ...
//   - struct, 0 fields:     Equal
//   - struct, N fields:     lex chain over (a_<f>, b_<f>) for each field
//   - embedded:             Comparable.compare(a0, b0) on the bound value
//
// Binding names match what enumVariantPattern uses with suffixes "_a" and
// "_b" — `positionalBindName(i, "_a")` yields `a0`, `a1`, ... and struct
// patterns bind each field as `a_<field>` / `b_<field>` (fieldBindName).
func comparableVariantPayload(v ast.EnumVariant, line, col int) ast.Node {
	switch v.Kind {
	case "bare":
		return orderingIdent("Equal", line, col)
	case "positional":
		arity := 1
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			arity = len(ft.Params)
		}
		pairs := make([]exprPair, arity)
		for i := 0; i < arity; i++ {
			pairs[i] = exprPair{
				left:  identExpr(positionalBindName(i, "_a"), line, col),
				right: identExpr(positionalBindName(i, "_b"), line, col),
			}
		}
		return lexCompare(pairs, line, col)
	case "struct":
		if len(v.Fields) == 0 {
			return orderingIdent("Equal", line, col)
		}
		pairs := make([]exprPair, len(v.Fields))
		for i, f := range v.Fields {
			pairs[i] = exprPair{
				left:  identExpr(fieldBindName(f.Name, "_a"), line, col),
				right: identExpr(fieldBindName(f.Name, "_b"), line, col),
			}
		}
		return lexCompare(pairs, line, col)
	case "embedded":
		return comparableCompareCall(
			identExpr(positionalBindName(0, "_a"), line, col),
			identExpr(positionalBindName(0, "_b"), line, col),
			line, col,
		)
	}
	return orderingIdent("Equal", line, col)
}

// comparableDistinctStmts handles `type Name InnerType` and zero-sized
// `type Name`. Zero-sized → body is the bare `Equal` ident. For tuple inner:
// unwrap into `av` / `bv`, then lex-compare on `.first`, `.second`, ... For non-tuple
// inner: unwrap then delegate to `Comparable.compare(av, bv)`.
func comparableDistinctStmts(t *ast.TypeDef, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(orderingIdent("Equal", line, col), line, col)}
	}
	stmts := []ast.Node{
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "av", Line: line, Col: col},
			Value:    identExpr("a", line, col),
			Line:     line,
			Col:      col,
		},
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "bv", Line: line, Col: col},
			Value:    identExpr("b", line, col),
			Line:     line,
			Col:      col,
		},
	}
	if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 1 {
		pairs := make([]exprPair, len(ft.Params))
		for i := range ft.Params {
			pairs[i] = exprPair{
				left:  fieldAccess(identExpr("av", line, col), tupleItemName(i), line, col),
				right: fieldAccess(identExpr("bv", line, col), tupleItemName(i), line, col),
			}
		}
		stmts = append(stmts, exprStmt(lexCompare(pairs, line, col), line, col))
		return stmts
	}
	stmts = append(stmts, exprStmt(comparableCompareCall(
		identExpr("av", line, col),
		identExpr("bv", line, col),
		line, col,
	), line, col))
	return stmts
}

// comparableCompareCall wraps two argument expressions in
// `Comparable.compare(<a>, <b>)`. Mirrors equatableEqualsCall; the callee
// is FieldAccess on the `Comparable` type-ident so the call routes through
// the same interface-qualified dispatch path as user-written calls.
func comparableCompareCall(a, b ast.Node, line, col int) ast.Node {
	callee := &ast.FieldAccess{
		Object: &ast.TypeIdent{Name: "Comparable", Line: line, Col: col},
		Field:  &ast.Ident{Name: "compare", Line: line, Col: col},
		Line:   line,
		Col:    col,
	}
	return &ast.Call{
		Func: callee,
		Args: []ast.Node{a, b},
		Line: line,
		Col:  col,
	}
}

// orderingIdent returns a value-position reference to one of the
// `Ordering` variants — `Less`, `Equal`, or `Greater` — written QUALIFIED
// (`Ordering.Less`), the FieldAccess-on-TypeIdent shape the parser emits
// for `Ordering.Less` in expression position. Qualifying through the
// `Ordering` type (which IS prelude-exported) — rather than emitting the
// bare variant and relying on it being in scope — is what lets the
// variants themselves stay OUT of the prelude: synthesized derive code
// resolves them via `Ordering`, not via a bare prelude binding. The
// pattern-position mirror is orderingPattern, qualified for the same
// reason (plus the bare-variant-in-pattern rule).
func orderingIdent(name string, line, col int) ast.Node {
	return fieldAccess(&ast.TypeIdent{Name: "Ordering", Line: line, Col: col}, name, line, col)
}

// orderingPattern returns the pattern matching one of the `Ordering`
// variants in pattern position — `Less`, `Equal`, `Greater`. The variant is
// written QUALIFIED (`Ordering.Less`), matching enumVariantPattern: the
// checker rejects bare variants in pattern position (checker.go's "bare
// variant '%s' in pattern position; use '.%s' (or '%s.%s')") since the
// leading-dot/qualified-variant rules landed, so the bare `SimpleType{Name}`
// shape the parser once produced for `case x { Less -> ... }` is no longer
// legal — and being synthesized code, an unqualified pattern here failed
// only at `nomi run` time, which is how it escaped notice. Ordering's variants are bare
// (no payload to bind).
func orderingPattern(name string, line, col int) ast.Node {
	return &ast.EnumPattern{
		Variant: qualifiedTypeExpr("Ordering", name, line, col),
		Line:    line,
		Col:     col,
	}
}

// ---------------------------------------------------------------------------
// Debug / Display synthesizers (Display follows Debug's shape)
// ---------------------------------------------------------------------------

// synthesizeDeriveDebug emits a single `impl Debug for T { fn to_string(value: T):
// String { ... } }` block whose body produces a structural-shape stringify of
// the value, recursively delegating to `Debug.inspect` on every nested
// payload. See synthesizeDeriveStringify for output formats; Debug recurses
// through `Debug.inspect` on each nested value (strings render quoted).
func synthesizeDeriveDebug(typeNode ast.Node, site synthSite, kind synthKind) []ast.Node {
	return synthesizeDeriveStringify("Debug", typeNode, site, kind)
}

// synthesizeDeriveDisplay emits a single `impl Display for T { fn to_string(value: T):
// String { ... } }` block whose body produces a structural-shape stringify of
// the value, recursively delegating to `Display.to_string` on every nested
// payload. Same output shape as the Debug synthesizer; only the recursive
// dispatch changes (Display vs Debug — strings render unquoted under Display).
func synthesizeDeriveDisplay(typeNode ast.Node, site synthSite) []ast.Node {
	return synthesizeDeriveStringify("Display", typeNode, site, synthKindDisplay)
}

// synthesizeDeriveStringify is the shared body for both Display and Debug
// synthesizers. Output formats by shape (Display and Debug are byte-identical
// except for what the recursive `<iface>.to_string(...)` slot renders for
// each nested value):
//
//   - Struct: `TypeName{f1: <iface(value.f1)>, f2: ...}`. Empty struct →
//     bare static `"TypeName{}"`.
//   - Enum: `case value { ... }` with one branch per variant. Variant names
//     are emitted bare (not `EnumName.Variant`), matching how stringification
//     works in most languages (Java enum.toString, Rust Debug for enums).
//   - bare:                `"VariantName"`
//   - positional arity 1:  `"VariantName(<iface(payload)>)"`
//   - positional arity ≥2: `"VariantName(<iface(p0)>, <iface(p1)>, ...)"`
//     (no extra parens around the tuple — the runtime represents the
//     payload as a tuple, but the output mirrors the construction form).
//   - struct payload:      `"VariantName{f: <iface>, ...}"`
//   - embedded:            `"<iface(inner)>"` — bare delegation; an
//     embedded variant transparently behaves as the embedded type at
//     the value level, so its output is the embedded value's output
//     unwrapped.
//   - Distinct primitive:  `"TypeName(<iface(inner)>)"`
//   - Distinct tuple:      `"TypeName(<iface(inner.first)>, <iface(inner.second)>, ...)"`
//   - Distinct zero-sized: bare static `"TypeName"`
//
// The body uses string-interpolation AST (`*ast.StringInterp` /
// `*ast.StringLit`) so the produced text appears verbatim except for the
// `${<iface>.to_string(...)}` slots, which the runtime evaluates by calling
// the appropriate interface method on each nested value.
//
// Position info follows the same disjoint-band scheme as the other
// synthesizers — see synthesizeDeriveEquatable for the rationale.
func synthesizeDeriveStringify(iface string, typeNode ast.Node, site synthSite, kind synthKind) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(kind)
	col := 1

	body := stringifyBody(iface, typeNode, site.wrapping, line, col)
	if body == nil {
		return nil
	}

	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       stringifyMethod(iface),
		TypeParams: boundedTypeParams(srcParams, iface, line, col),
		Params: []ast.Param{
			{Name: "value", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: &ast.SimpleType{Name: "String", Line: line, Col: col},
		Body:           &ast.Block{Stmts: body, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

// stringifyBody returns the body statements for the synthesized to_string fn,
// dispatched on the type-decl shape. Like the other synthesizers, every
// value-position expression at block-statement scope is wrapped in
// *ast.ExprStmt so the analyzer's body walker descends into it.
func stringifyBody(iface string, typeNode ast.Node, wrapping map[string]bool, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(stringifyStructExpr(iface, t.Name, t.Fields, line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(stringifyEnumExpr(iface, t, wrapping, line, col), line, col)}
	case *ast.TypeDef:
		return stringifyDistinctStmts(iface, t, line, col)
	case *ast.ExternType:
		// Derive-as-assertion (see equatableBody): the declaration carries
		// no payload shape, so the rendering is the bare type name — the
		// same shape a zero-sized distinct stringifies to, and the same
		// body the universal-Debug extern default emits
		// (synthesizeExternNameOnlyDebug).
		return []ast.Node{exprStmt(staticString(t.Name, line, col), line, col)}
	}
	return nil
}

// stringifyStructExpr builds the struct body's interpolation expression. Each
// field renders as `<name>: ${<iface>.to_string(value.<name>)}`. Empty struct
// → static `"TypeName{}"` literal.
func stringifyStructExpr(iface, typeName string, fields []ast.StructField, line, col int) ast.Node {
	if len(fields) == 0 {
		return staticString(typeName+"{}", line, col)
	}
	exprs := make([]fieldDbg, len(fields))
	for i, f := range fields {
		exprs[i] = fieldDbg{
			name: f.Name,
			expr: fieldAccess(identExpr("value", line, col), f.Name, line, col),
		}
	}
	return stringifyStructLikeBody(iface, typeName, exprs, line, col)
}

// stringifyEnumExpr builds the outer `case value { ... }` for an enum. Each
// variant produces one branch whose pattern matches the variant (binding
// payload components) and whose body is the variant's interpolation.
func stringifyEnumExpr(iface string, e *ast.EnumDef, wrapping map[string]bool, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants))
	for _, v := range e.Variants {
		branches = append(branches, ast.CaseBranch{
			Pattern: enumVariantPattern(e.Name, v, "_v", line, col),
			Body:    stringifyVariantBody(iface, v, wrapping, line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{
		Value:    identExpr("value", line, col),
		Branches: branches,
		Line:     line,
		Col:      col,
	}
}

// stringifyVariantBody builds the per-variant body using the bound payload
// names that enumVariantPattern (with suffix "_v") produced:
//
//   - positional bindings: v0, v1, ... (via positionalBindName)
//   - struct bindings:     v_<field>
//
// Variant name in the rendered string is BARE (not enum-qualified) — that
// matches what Debug-style stringification looks like in most languages
// and isn't intended to be re-parseable.
func stringifyVariantBody(iface string, v ast.EnumVariant, wrapping map[string]bool, line, col int) ast.Node {
	switch v.Kind {
	case "bare":
		return staticString(v.Name, line, col)
	case "positional":
		arity := 1
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			arity = len(ft.Params)
		}
		exprs := make([]ast.Node, arity)
		for i := 0; i < arity; i++ {
			exprs[i] = identExpr(positionalBindName(i, "_v"), line, col)
		}
		return stringifyTupleLikeBody(iface, v.Name, exprs, line, col)
	case "struct":
		exprs := make([]fieldDbg, len(v.Fields))
		for i, f := range v.Fields {
			exprs[i] = fieldDbg{
				name: f.Name,
				expr: identExpr(fieldBindName(f.Name, "_v"), line, col),
			}
		}
		return stringifyStructLikeBody(iface, v.Name, exprs, line, col)
	case "embedded":
		// Embedded variants behave as the embedded type at the value
		// level — output is the embedded value's output unwrapped, no
		// `VariantName(...)` wrapping. The pattern binds a wrapping
		// distinct's INNER value (spec §4, *Embedded Types*), so that value is rebuilt into
		// the distinct first: `Shape.Id(5)` renders `Id(5)`, as the `Id`
		// does on its own. Only a same-file distinct is known to wrap here.
		bound := ast.Node(identExpr(positionalBindName(0, "_v"), line, col))
		if st, ok := v.EmbeddedTypeExpr.(*ast.SimpleType); ok && wrapping[st.Name] {
			bound = &ast.Call{
				Func: &ast.TypeIdent{Name: st.Name, Line: line, Col: col},
				Args: []ast.Node{bound},
				Line: line,
				Col:  col,
			}
		}
		return stringifyToStringCall(iface, bound, line, col)
	}
	return staticString(v.Name, line, col)
}

// stringifyDistinctStmts handles `type Name InnerType` and the zero-sized
// `type Name`. Zero-sized → static `"TypeName"`. For tuple inner: unwrap
// into `inner` then render `TypeName(<iface inner.first>, <iface inner.second>, ...)`.
// For non-tuple inner: unwrap then render `TypeName(<iface inner>)`.
func stringifyDistinctStmts(iface string, t *ast.TypeDef, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(staticString(t.Name, line, col), line, col)}
	}
	stmts := []ast.Node{
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "inner", Line: line, Col: col},
			Value:    identExpr("value", line, col),
			Line:     line,
			Col:      col,
		},
	}
	if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 1 {
		exprs := make([]ast.Node, len(ft.Params))
		for i := range ft.Params {
			exprs[i] = fieldAccess(identExpr("inner", line, col), tupleItemName(i), line, col)
		}
		// `Pair(1, "x")`: the call that builds it.
		stmts = append(stmts, exprStmt(stringifyTupleLikeBody(iface, t.Name, exprs, line, col), line, col))
		return stmts
	}
	// Single inner value → `TypeName(<iface inner>)`.
	stmts = append(stmts, exprStmt(stringifyTupleLikeBody(iface, t.Name, []ast.Node{identExpr("inner", line, col)}, line, col), line, col))
	return stmts
}

// fieldDbg pairs a rendered field name with the expression that produces
// its value. Used for both struct decls (expr is `value.<name>`) and
// struct-payload variants (expr is `<name>_v`, the bound pattern name).
type fieldDbg struct {
	name string
	expr ast.Node
}

// stringifyStructLikeBody emits the interpolation for a record-shaped value:
//
//	"TypeName{f1: ${<iface>.to_string(<expr1>)}, f2: ${<iface>.to_string(<expr2>)}, ...}"
//
// 0 fields collapses to the static `"TypeName{}"` (no interpolation slots).
// Reused for top-level structs and enum struct-payload variants.
func stringifyStructLikeBody(iface, typeName string, fields []fieldDbg, line, col int) ast.Node {
	if len(fields) == 0 {
		return staticString(typeName+"{}", line, col)
	}
	parts := make([]ast.StringPart, 0, 2*len(fields)+2)
	// Leading "TypeName{f1: "
	parts = append(parts, ast.StringText{Value: typeName + "{" + fields[0].name + ": "})
	parts = append(parts, ast.StringExpr{Expr: stringifyToStringCall(iface, fields[0].expr, line, col)})
	for i := 1; i < len(fields); i++ {
		parts = append(parts, ast.StringText{Value: ", " + fields[i].name + ": "})
		parts = append(parts, ast.StringExpr{Expr: stringifyToStringCall(iface, fields[i].expr, line, col)})
	}
	parts = append(parts, ast.StringText{Value: "}"})
	return &ast.StringInterp{Parts: parts, Line: line, Col: col}
}

// stringifyTupleLikeBody emits the interpolation for a positional-shaped value:
//
//	"TypeName(${<iface>.to_string(<e0>)}, ${<iface>.to_string(<e1>)}, ...)"
//
// 0 exprs collapses to the static `"TypeName"` (used by zero-sized distinct
// and bare variants — the latter takes the staticString path directly, but
// keeping the empty case here means callers don't need to special-case).
// Reused for distinct primitive (1 expr), distinct tuple (N exprs), and
// multi-positional enum variants (N exprs).
func stringifyTupleLikeBody(iface, typeName string, exprs []ast.Node, line, col int) ast.Node {
	if len(exprs) == 0 {
		return staticString(typeName, line, col)
	}
	parts := make([]ast.StringPart, 0, 2*len(exprs)+2)
	parts = append(parts, ast.StringText{Value: typeName + "("})
	parts = append(parts, ast.StringExpr{Expr: stringifyToStringCall(iface, exprs[0], line, col)})
	for i := 1; i < len(exprs); i++ {
		parts = append(parts, ast.StringText{Value: ", "})
		parts = append(parts, ast.StringExpr{Expr: stringifyToStringCall(iface, exprs[i], line, col)})
	}
	parts = append(parts, ast.StringText{Value: ")"})
	return &ast.StringInterp{Parts: parts, Line: line, Col: col}
}

// stringifyToStringCall wraps an argument expression in
// `<iface>.to_string(<arg>)` — the recursive delegation that drives the
// format's "render every nested value with the chosen interface" rule.
// Mirrors equatableEqualsCall / hashableHashCall / comparableCompareCall.
// stringifyMethod returns the interface's stringify method name: Display →
// "to_string", Debug → "inspect". They deliberately differ so the two most
// prolific interfaces don't collide on one method name (see std/debug.nomi);
// the synthesizer therefore emits the right name per interface for both the
// FuncDef and the recursive `${<iface>.<method>(...)}` delegation slot.
func stringifyMethod(iface string) string {
	if iface == "Debug" {
		return "inspect"
	}
	return "to_string"
}

func stringifyToStringCall(iface string, arg ast.Node, line, col int) ast.Node {
	callee := &ast.FieldAccess{
		Object: &ast.TypeIdent{Name: iface, Line: line, Col: col},
		Field:  &ast.Ident{Name: stringifyMethod(iface), Line: line, Col: col},
		Line:   line,
		Col:    col,
	}
	return &ast.Call{
		Func: callee,
		Args: []ast.Node{arg},
		Line: line,
		Col:  col,
	}
}

// staticString returns a `*ast.StringLit{Value: s}` — the parser's shape
// for a string literal with no interpolation slots. Used for zero-field /
// zero-payload cases where the rendered text is purely static.
func staticString(s string, line, col int) ast.Node {
	return &ast.StringLit{Value: s, Line: line, Col: col}
}

// ---------------------------------------------------------------------------
// JSON derive synthesizers
// ---------------------------------------------------------------------------

func synthesizeDeriveToJson(typeNode ast.Node, opts deriveOptions, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(synthKindToJson)
	col := 1
	body := toJsonBody(typeNode, opts, line, col)
	if body == nil {
		return nil
	}
	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       "to_json",
		TypeParams: boundedTypeParams(srcParams, "ToJson", line, col),
		Params: []ast.Param{
			{Name: "value", TypeAnnotation: receiverTypeExpr(typeName, srcParams, line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: jsonType("Json", line, col),
		Body:           &ast.Block{Stmts: body, Line: line, Col: col},
		Line:           line,
		Col:            col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

func toJsonBody(typeNode ast.Node, opts deriveOptions, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(toJsonStructExpr(t.Fields, opts, line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(toJsonEnumExpr(t, opts, line, col), line, col)}
	case *ast.TypeDef:
		return toJsonDistinctStmts(t, line, col)
	case *ast.ExternType:
		return []ast.Node{exprStmt(jsonString(t.Name, line, col), line, col)}
	}
	return nil
}

func toJsonStructExpr(fields []ast.StructField, opts deriveOptions, line, col int) ast.Node {
	entries := make([]ast.MapEntry, 0, len(fields))
	for _, f := range fields {
		key := jsonFieldName(f.Name, opts)
		entries = append(entries, ast.MapEntry{
			Key:   staticString(key, line, col),
			Value: toJsonFieldCall(fieldAccess(identExpr("value", line, col), f.Name, line, col), line, col),
		})
	}
	return jsonFieldsObj(entries, line, col)
}

// jsonFieldsObj is the object of a struct's fields: entries map each key to
// its field's `ToJson.to_json_field`, and std/json's object_of_fields
// leaves out each key whose answer is None (an `Absent` field).
func jsonFieldsObj(entries []ast.MapEntry, line, col int) ast.Node {
	return jsonCall("object_of_fields", []ast.Node{&ast.MapLit{Entries: entries, Line: line, Col: col}}, line, col)
}

func toJsonEnumExpr(e *ast.EnumDef, opts deriveOptions, line, col int) ast.Node {
	branches := make([]ast.CaseBranch, 0, len(e.Variants))
	for _, v := range e.Variants {
		branches = append(branches, ast.CaseBranch{
			Pattern: enumVariantPattern(e.Name, v, "_v", line, col),
			Body:    toJsonVariantExpr(v, opts, line, col),
			Line:    line,
			Col:     col,
		})
	}
	return &ast.Case{Value: identExpr("value", line, col), Branches: branches, Line: line, Col: col}
}

func toJsonVariantExpr(v ast.EnumVariant, opts deriveOptions, line, col int) ast.Node {
	switch v.Kind {
	case "bare":
		return jsonString(v.Name, line, col)
	case "positional":
		arity := 1
		if ft, isTuple := v.DataTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
			arity = len(ft.Params)
		}
		var payload ast.Node
		if arity == 1 {
			payload = toJsonCall(identExpr(positionalBindName(0, "_v"), line, col), line, col)
		} else {
			items := make([]ast.Node, arity)
			for i := 0; i < arity; i++ {
				items[i] = toJsonCall(identExpr(positionalBindName(i, "_v"), line, col), line, col)
			}
			payload = jsonArr(items, line, col)
		}
		return jsonObj([]ast.MapEntry{{Key: staticString(v.Name, line, col), Value: payload}}, line, col)
	case "struct":
		entries := make([]ast.MapEntry, 0, len(v.Fields))
		for _, f := range v.Fields {
			entries = append(entries, ast.MapEntry{
				Key:   staticString(jsonFieldName(f.Name, opts), line, col),
				Value: toJsonFieldCall(identExpr(fieldBindName(f.Name, "_v"), line, col), line, col),
			})
		}
		return jsonObj([]ast.MapEntry{{Key: staticString(v.Name, line, col), Value: jsonFieldsObj(entries, line, col)}}, line, col)
	case "embedded":
		return jsonObj([]ast.MapEntry{{
			Key:   staticString(v.Name, line, col),
			Value: toJsonCall(identExpr(positionalBindName(0, "_v"), line, col), line, col),
		}}, line, col)
	}
	return jsonNull(line, col)
}

func toJsonDistinctStmts(t *ast.TypeDef, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(jsonString(t.Name, line, col), line, col)}
	}
	stmts := []ast.Node{
		&ast.DistinctDestructure{
			TypeName: t.Name,
			Binding:  &ast.Ident{Name: "inner", Line: line, Col: col},
			Value:    identExpr("value", line, col),
			Line:     line,
			Col:      col,
		},
	}
	if ft, isTuple := t.InnerTypeExpr.(*ast.FuncType); isTuple && ft.Return == nil && len(ft.Params) >= 2 {
		items := make([]ast.Node, len(ft.Params))
		for i := range ft.Params {
			items[i] = toJsonCall(fieldAccess(identExpr("inner", line, col), tupleItemName(i), line, col), line, col)
		}
		stmts = append(stmts, exprStmt(jsonArr(items, line, col), line, col))
		return stmts
	}
	stmts = append(stmts, exprStmt(toJsonCall(identExpr("inner", line, col), line, col), line, col))
	return stmts
}

func synthesizeDeriveFromJson(typeNode ast.Node, opts deriveOptions, site synthSite) []ast.Node {
	typeName, ok := typeDeclName(typeNode)
	if !ok {
		return nil
	}
	line := site.base(synthKindFromJson)
	col := 1
	body := fromJsonBody(typeNode, opts, line, col)
	if body == nil {
		return nil
	}
	srcParams := typeDeclTypeParams(typeNode)
	fn := &ast.FuncDef{
		Name:       "from_json",
		TypeParams: boundedTypeParams(srcParams, "FromJson", line, col),
		Params: []ast.Param{
			{Name: "json", TypeAnnotation: jsonType("Json", line, col), Line: line, Col: col},
		},
		ReturnTypeExpr: &ast.GenericType{
			Name: "Result",
			Params: []ast.TypeExpr{
				receiverTypeExpr(typeName, srcParams, line, col),
				jsonType("Json.ShapeError", line, col),
			},
			Line: line,
			Col:  col,
		},
		Body: &ast.Block{Stmts: body, Line: line, Col: col},
		Line: line,
		Col:  col,
	}
	uniquifyPositions(fn, line)
	return []ast.Node{fn}
}

func fromJsonBody(typeNode ast.Node, opts deriveOptions, line, col int) []ast.Node {
	switch t := typeNode.(type) {
	case *ast.StructDef:
		return []ast.Node{exprStmt(fromJsonStructExpr(t, opts, line, col), line, col)}
	case *ast.TypeDef:
		return fromJsonDistinctStmts(t, opts, line, col)
	case *ast.ExternType:
		return []ast.Node{exprStmt(okCall(&ast.TypeIdent{Name: t.Name, Line: line, Col: col}, line, col), line, col)}
	case *ast.EnumDef:
		return []ast.Node{exprStmt(fromJsonEnumExpr(t, opts, line, col), line, col)}
	}
	return nil
}

// fromJsonEnumExpr decodes the shape derived ToJson writes for an enum: a
// bare variant as the JSON string of its name, and a payload variant as an
// object whose key is its name, holding the payload (an array for a tuple
// payload, an object of its fields for a struct variant).
func fromJsonEnumExpr(e *ast.EnumDef, opts deriveOptions, line, col int) ast.Node {
	json := func() ast.Node { return identExpr("json", line, col) }
	var branches []ast.CaseBranch
	var tagged []ast.EnumVariant
	var bare []ast.CaseBranch
	for _, v := range e.Variants {
		if v.Kind == "bare" {
			bare = append(bare, ast.CaseBranch{
				Pattern: staticString(v.Name, line, col),
				Body:    okCall(fieldAccess(&ast.TypeIdent{Name: e.Name, Line: line, Col: col}, v.Name, line, col), line, col),
				Line:    line,
				Col:     col,
			})
			continue
		}
		tagged = append(tagged, v)
	}
	hasBare := len(bare) > 0
	if hasBare {
		// An unknown name is reported with its text: `got "Purple"`.
		unknown := errCall(&ast.StructLit{
			TypeName: jsonVariant("ShapeError", line, col),
			Fields: []ast.StructFieldVal{
				{Name: "path", Value: &ast.ListLit{Line: line, Col: col}, Line: line, Col: col},
				{Name: "expected", Value: staticString(e.Name, line, col), Line: line, Col: col},
				{Name: "got", Value: &ast.StringInterp{Parts: []ast.StringPart{
					ast.StringText{Value: `"`},
					ast.StringExpr{Expr: identExpr("__tag", line, col)},
					ast.StringText{Value: `"`},
				}, Line: line, Col: col}, Line: line, Col: col},
			},
			Line: line,
			Col:  col,
		}, line, col)
		bare = append(bare, ast.CaseBranch{Pattern: &ast.WildcardPattern{Line: line, Col: col}, Body: unknown, Line: line, Col: col})
		branches = append(branches, ast.CaseBranch{
			Pattern: &ast.EnumPattern{
				Variant: jsonVariant("String", line, col),
				Payload: &ast.IdentPattern{Name: "__tag", Line: line, Col: col},
				Line:    line,
				Col:     col,
			},
			Body: &ast.Case{Value: identExpr("__tag", line, col), Branches: bare, Line: line, Col: col},
			Line: line,
			Col:  col,
		})
	}
	if len(tagged) > 0 {
		// Each payload variant's key is looked up in declaration order; an
		// object holding none of them is the shape error.
		var chain ast.Node = jsonShapeErr(e.Name, json(), line, col)
		for i := len(tagged) - 1; i >= 0; i-- {
			v := tagged[i]
			var decoded ast.Node
			if tupleVariant(v) {
				// Its errors carry the variant's name already.
				decoded = fromJsonVariantPayloadExpr(e, v, opts, line, col)
			} else {
				decoded = &ast.Case{
					Value: fromJsonVariantPayloadExpr(e, v, opts, line, col),
					Branches: []ast.CaseBranch{
						{Pattern: enumBindPattern("Ok", "__variant", line, col), Body: okCall(identExpr("__variant", line, col), line, col), Line: line, Col: col},
						{Pattern: enumBindPattern("Err", "__err", line, col), Body: errCall(jsonShapePrepend(identExpr("__err", line, col), v.Name, line, col), line, col), Line: line, Col: col},
					},
					Line: line,
					Col:  col,
				}
			}
			chain = &ast.Case{
				Value: mapGetCall(identExpr("__tagged", line, col), staticString(v.Name, line, col), line, col),
				Branches: []ast.CaseBranch{
					{Pattern: enumBindPattern("Some", "__payload", line, col), Body: decoded, Line: line, Col: col},
					{Pattern: &ast.EnumPattern{Variant: &ast.SimpleType{Name: "None", Line: line, Col: col}, Line: line, Col: col}, Body: chain, Line: line, Col: col},
				},
				Line: line,
				Col:  col,
			}
		}
		branches = append(branches, ast.CaseBranch{
			Pattern: &ast.EnumPattern{
				Variant: jsonVariant("Obj", line, col),
				Payload: &ast.IdentPattern{Name: "__tagged", Line: line, Col: col},
				Line:    line,
				Col:     col,
			},
			Body: chain,
			Line: line,
			Col:  col,
		})
	}
	branches = append(branches, ast.CaseBranch{
		Pattern: &ast.WildcardPattern{Line: line, Col: col},
		Body:    jsonShapeErr(e.Name, json(), line, col),
		Line:    line,
		Col:     col,
	})
	return &ast.Case{Value: json(), Branches: branches, Line: line, Col: col}
}

// tupleVariant reports a variant whose payload is a tuple, `V (A, B)`.
func tupleVariant(v ast.EnumVariant) bool {
	ft, isTuple := v.DataTypeExpr.(*ast.FuncType)
	return v.Kind == "positional" && isTuple && ft.Return == nil && len(ft.Params) >= 2
}

// fromJsonVariantPayloadExpr decodes `__payload`, the value under a payload
// variant's key, into the variant: `Ok(E.V(...))`, or the payload's error.
// A tuple variant's errors name the variant and the element; the caller
// prepends the variant's name to the others'. (A tuple variant's `case`
// cannot be the subject of that prepending `case`: the checker leaves the
// error binding untyped there.)
func fromJsonVariantPayloadExpr(e *ast.EnumDef, v ast.EnumVariant, opts deriveOptions, line, col int) ast.Node {
	payload := func() ast.Node { return identExpr("__payload", line, col) }
	ctor := func(args ...ast.Node) ast.Node {
		return &ast.Call{
			Func: fieldAccess(&ast.TypeIdent{Name: e.Name, Line: line, Col: col}, v.Name, line, col),
			Args: args,
			Line: line,
			Col:  col,
		}
	}
	// decodeThen is `case T.from_json(subject) { Ok(bind) -> then; Err(e) ->
	// Err(prepend(e, segment)) }`, with no prepend when segment is "".
	decodeThen := func(te ast.TypeExpr, subject ast.Node, bind, segment string, then ast.Node) ast.Node {
		var fail ast.Node = errCall(identExpr("__err", line, col), line, col)
		if segment != "" {
			fail = errCall(jsonShapePrepend(jsonShapePrepend(identExpr("__err", line, col), segment, line, col), v.Name, line, col), line, col)
		}
		return &ast.Case{
			Value: fromJsonCallForType(te, subject, line, col),
			Branches: []ast.CaseBranch{
				{Pattern: enumBindPattern("Ok", bind, line, col), Body: then, Line: line, Col: col},
				{Pattern: enumBindPattern("Err", "__err", line, col), Body: fail, Line: line, Col: col},
			},
			Line: line,
			Col:  col,
		}
	}
	switch v.Kind {
	case "positional":
		ft, isTuple := v.DataTypeExpr.(*ast.FuncType)
		if !isTuple || ft.Return != nil || len(ft.Params) < 2 {
			return decodeThen(v.DataTypeExpr, payload(), "__a0", "", okCall(ctor(identExpr("__a0", line, col)), line, col))
		}
		items := make([]ast.Node, len(ft.Params))
		heads := make([]ast.Node, len(ft.Params))
		for i := range ft.Params {
			items[i] = identExpr(fmt.Sprintf("__a%d", i), line, col)
			heads[i] = &ast.IdentPattern{Name: fmt.Sprintf("__j%d", i), Line: line, Col: col}
		}
		var body ast.Node = okCall(ctor(&ast.TupleLit{Items: items, Line: line, Col: col}), line, col)
		for i := len(ft.Params) - 1; i >= 0; i-- {
			body = decodeThen(ft.Params[i], identExpr(fmt.Sprintf("__j%d", i), line, col), fmt.Sprintf("__a%d", i), fmt.Sprintf("[%d]", i), body)
		}
		return &ast.Case{
			Value: payload(),
			Branches: []ast.CaseBranch{
				{
					Pattern: &ast.EnumPattern{
						Variant: jsonVariant("Arr", line, col),
						Payload: &ast.ListPattern{Heads: heads, Line: line, Col: col},
						Line:    line,
						Col:     col,
					},
					Body: body,
					Line: line,
					Col:  col,
				},
				{
					Pattern: &ast.WildcardPattern{Line: line, Col: col},
					Body: errCall(jsonShapePrepend(
						jsonCall("shape_error_root", []ast.Node{staticString(ft.TypeString(), line, col), payload()}, line, col),
						v.Name, line, col), line, col),
					Line: line,
					Col:  col,
				},
			},
			Line: line,
			Col:  col,
		}
	case "struct":
		litType := func() ast.TypeExpr { return qualifiedTypeExpr(e.Name, v.Name, line, col) }
		return fromJsonObjectExpr(payload(), e.Name+"."+v.Name, v.Fields, litType, len(e.Variants) > 1, opts, line, col)
	case "embedded":
		return decodeThen(v.EmbeddedTypeExpr, payload(), "__a0", "", okCall(identExpr("__a0", line, col), line, col))
	}
	return jsonShapeErr(e.Name, payload(), line, col)
}

func fromJsonStructExpr(t *ast.StructDef, opts deriveOptions, line, col int) ast.Node {
	litType := func() ast.TypeExpr { return &ast.SimpleType{Name: t.Name, Line: line, Col: col} }
	return fromJsonObjectExpr(identExpr("json", line, col), t.Name, t.Fields, litType, false, opts, line, col)
}

// fromJsonObjectExpr decodes subject, a Json, as an object holding fields
// and answers `Ok(litType{...})`, or an Err naming the field that failed.
// A derived struct decodes its whole JSON this way, and an enum's struct
// variant its payload (partial: the enum has other variants, so a pattern
// of this variant needs a wildcard beside it).
func fromJsonObjectExpr(subject ast.Node, typeName string, fields []ast.StructField, litType func() ast.TypeExpr, partial bool, opts deriveOptions, line, col int) ast.Node {
	objPattern := &ast.EnumPattern{
		Variant: jsonVariant("Obj", line, col),
		Payload: &ast.IdentPattern{Name: "fields", Line: line, Col: col},
		Line:    line,
		Col:     col,
	}
	return &ast.Case{
		Value: subject,
		Branches: []ast.CaseBranch{
			{
				Pattern: objPattern,
				Body:    fromJsonStructFieldsExpr(subject, typeName, fields, litType, partial, opts, line, col),
				Line:    line,
				Col:     col,
			},
			{
				Pattern: &ast.WildcardPattern{Line: line, Col: col},
				Body:    jsonShapeErr(typeName, subject, line, col),
				Line:    line,
				Col:     col,
			},
		},
		Line: line,
		Col:  col,
	}
}

// fromJsonStructFieldsExpr decodes `fields`, the object's entries, one field
// at a time and builds the value once at the end, so the body grows by one
// step per field:
//
//	case json$.decode_field<A>(fields, "a", "A")
//	    Ok(__value_a) ->
//	        case json$.decode_defaulted_field<B>(fields, "b")
//	            Ok(__value_b) ->
//	                case T{a: __value_a}
//	                    T{b: __default_b} -> Ok(T{a: __value_a, b: case __value_b { Some(v) -> v; None -> __default_b }})
//	                end
//	            Err(__err) -> Err(__err)
//	        end
//	    Err(__err) -> Err(__err)
//	end
//
// A field with no default reads its key, else `from_missing`, else the error
// naming the key (std/json's decode_field). A defaulted field reads
// Some(value) the same way, and None where its default fills it
// (decode_defaulted_field). The defaults come from a literal of the
// required fields alone, which the struct literal's own default rule
// completes. Placing field.Default in the body would share the
// declaration's node with the synthesized body: uniquifyPositions would
// restamp the declaration's positions into the synthesized band, and would
// refuse any default expression its walker does not list (`[]`, a lambda).
func fromJsonStructFieldsExpr(subject ast.Node, typeName string, fields []ast.StructField, litType func() ast.TypeExpr, partial bool, opts deriveOptions, line, col int) ast.Node {
	value := func(name string) ast.Node { return identExpr("__value_"+name, line, col) }
	var requiredNames []string
	var defaulted []ast.StructFieldVal
	var defaults []ast.StructPatternField
	var decoded []ast.StructField
	for _, field := range fields {
		if field.TypeAnnotation == nil {
			// A field whose type comes from its default is refused at the
			// field (untypedFieldDerive); the body leaves it to its default
			// rather than name a type it does not have.
			continue
		}
		decoded = append(decoded, field)
		if field.Default == nil {
			requiredNames = append(requiredNames, field.Name)
			continue
		}
		defaultName := "__default_" + field.Name
		defaults = append(defaults, ast.StructPatternField{Name: field.Name, Binding: defaultName})
		defaulted = append(defaulted, ast.StructFieldVal{
			Name: field.Name,
			Value: &ast.Case{
				Value: value(field.Name),
				Branches: []ast.CaseBranch{
					{Pattern: enumBindPattern("Some", "__v", line, col), Body: identExpr("__v", line, col), Line: line, Col: col},
					{Pattern: &ast.EnumPattern{Variant: &ast.SimpleType{Name: "None", Line: line, Col: col}, Line: line, Col: col}, Body: identExpr(defaultName, line, col), Line: line, Col: col},
				},
				Line: line,
				Col:  col,
			},
			Line: line,
			Col:  col,
		})
	}
	requiredFields := func() []ast.StructFieldVal {
		out := make([]ast.StructFieldVal, len(requiredNames))
		for i, name := range requiredNames {
			out[i] = ast.StructFieldVal{Name: name, Value: value(name), Line: line, Col: col}
		}
		return out
	}
	var body ast.Node
	if len(defaults) == 0 {
		body = okCall(&ast.StructLit{TypeName: litType(), Fields: requiredFields(), Line: line, Col: col}, line, col)
	} else {
		branches := []ast.CaseBranch{{
			Pattern: &ast.StructPattern{TypeName: litType(), Fields: defaults, Line: line, Col: col},
			Body: okCall(&ast.StructLit{
				TypeName: litType(),
				Fields:   append(requiredFields(), defaulted...),
				Line:     line,
				Col:      col,
			}, line, col),
			Line: line,
			Col:  col,
		}}
		if partial {
			// Never taken: the subject is the variant the pattern names.
			branches = append(branches, ast.CaseBranch{
				Pattern: &ast.WildcardPattern{Line: line, Col: col},
				Body:    jsonShapeErr(typeName, subject, line, col),
				Line:    line,
				Col:     col,
			})
		}
		body = &ast.Case{
			Value:    &ast.StructLit{TypeName: litType(), Fields: requiredFields(), Line: line, Col: col},
			Branches: branches,
			Line:     line,
			Col:      col,
		}
	}
	for i := len(decoded) - 1; i >= 0; i-- {
		field := decoded[i]
		key := jsonFieldName(field.Name, opts)
		ta, ok := cloneTypeExpr(field.TypeAnnotation, line, col)
		if !ok {
			ta = &ast.SimpleType{Name: field.TypeAnnotation.TypeString(), Line: line, Col: col}
		}
		args := []ast.Node{identExpr("fields", line, col), staticString(key, line, col)}
		method := "decode_defaulted_field"
		if field.Default == nil {
			method = "decode_field"
			args = append(args, staticString(field.TypeAnnotation.TypeString(), line, col))
		}
		decode := &ast.Call{
			Func:     fieldAccess(identExpr(jsonModuleAlias, line, col), method, line, col),
			TypeArgs: []ast.TypeExpr{ta},
			Args:     args,
			Line:     line,
			Col:      col,
		}
		body = &ast.Case{
			Value: decode,
			Branches: []ast.CaseBranch{
				{Pattern: enumBindPattern("Ok", "__value_"+field.Name, line, col), Body: body, Line: line, Col: col},
				{Pattern: enumBindPattern("Err", "__err", line, col), Body: errCall(identExpr("__err", line, col), line, col), Line: line, Col: col},
			},
			Line: line,
			Col:  col,
		}
	}
	return body
}

func fromJsonDistinctStmts(t *ast.TypeDef, opts deriveOptions, line, col int) []ast.Node {
	if t.InnerTypeExpr == nil {
		return []ast.Node{exprStmt(okCall(&ast.TypeIdent{Name: t.Name, Line: line, Col: col}, line, col), line, col)}
	}
	innerName := "inner"
	body := &ast.Case{
		Value: fromJsonCallForType(t.InnerTypeExpr, identExpr("json", line, col), line, col),
		Branches: []ast.CaseBranch{
			{
				Pattern: enumBindPattern("Ok", innerName, line, col),
				Body: okCall(&ast.Call{
					Func: &ast.TypeIdent{Name: t.Name, Line: line, Col: col},
					Args: []ast.Node{identExpr(innerName, line, col)},
					Line: line,
					Col:  col,
				}, line, col),
				Line: line,
				Col:  col,
			},
			{
				Pattern: enumBindPattern("Err", "__err", line, col),
				Body:    errCall(identExpr("__err", line, col), line, col),
				Line:    line,
				Col:     col,
			},
		},
		Line: line,
		Col:  col,
	}
	return []ast.Node{exprStmt(body, line, col)}
}

func jsonFieldName(name string, opts deriveOptions) string {
	parts := strings.Split(name, "_")
	switch opts.RenameAll {
	case "Camel":
		return lowerFirst(joinTitle(parts))
	case "Pascal":
		return joinTitle(parts)
	case "Kebab":
		return strings.Join(parts, "-")
	case "ScreamingSnake":
		return strings.ToUpper(name)
	default:
		return name
	}
}

func joinTitle(parts []string) string {
	var b strings.Builder
	for _, p := range parts {
		if p == "" {
			continue
		}
		b.WriteString(strings.ToUpper(p[:1]))
		if len(p) > 1 {
			b.WriteString(p[1:])
		}
	}
	return b.String()
}

func lowerFirst(s string) string {
	if s == "" {
		return s
	}
	return strings.ToLower(s[:1]) + s[1:]
}

func toJsonCall(arg ast.Node, line, col int) ast.Node {
	return qualifiedCall("ToJson", "to_json", []ast.Node{arg}, line, col)
}

func toJsonFieldCall(arg ast.Node, line, col int) ast.Node {
	return qualifiedCall("ToJson", "to_json_field", []ast.Node{arg}, line, col)
}

func fromJsonCallForType(target ast.TypeExpr, arg ast.Node, line, col int) ast.Node {
	return fromJsonHookForType(target, "from_json", []ast.Node{arg}, line, col)
}

// fromJsonHookForType is `FromJson.method<Target>(args)`, a call of
// FromJson's method at the type target, as source writes it. The type
// argument resolves wherever target is declared: a typealias another file
// declares (`counts.Counts`), like a type with arguments or an anonymous
// struct, is no call's owner (`Counts.from_json`), and the checker records
// this call as it records any other.
func fromJsonHookForType(target ast.TypeExpr, method string, args []ast.Node, line, col int) ast.Node {
	ta, ok := cloneTypeExpr(target, line, col)
	if !ok {
		ta = &ast.SimpleType{Name: target.TypeString(), Line: line, Col: col}
	}
	return &ast.Call{
		Func:     fieldAccess(&ast.TypeIdent{Name: "FromJson", Line: line, Col: col}, method, line, col),
		TypeArgs: []ast.TypeExpr{ta},
		Args:     args,
		Line:     line,
		Col:      col,
	}
}

// jsonModuleAlias is the name derived ToJson and FromJson code reaches
// std/json by: the alias of a hidden whole-module import that lowering the
// derive adds (jsonImport). No source can write a `$`, so the derived code
// means std's `Json` whatever the file itself binds that name to.
const jsonModuleAlias = "json$"

// jsonImport is `import std::json as json$`, on the line of the message
// expansions' hidden imports (hiddenImportLine), after their columns.
func jsonImport() *ast.ImportStmt {
	l := hiddenImportLine
	return &ast.ImportStmt{
		ModulePath:   []ast.Node{&ast.Ident{Name: "std", Line: l, Col: 10}, &ast.Ident{Name: "json", Line: l, Col: 11}},
		FileSegments: 2,
		ModuleAlias:  &ast.Ident{Name: jsonModuleAlias, Line: l, Col: 12},
		Line:         l,
		Col:          9,
	}
}

// hasJsonImport reports whether nodes hold jsonImport's import.
func hasJsonImport(nodes []ast.Node) bool {
	for _, n := range nodes {
		if imp, ok := n.(*ast.ImportStmt); ok && imp.Line == hiddenImportLine && imp.ModuleAlias != nil &&
			ast.ImportNodeName(imp.ModuleAlias) == jsonModuleAlias {
			return true
		}
	}
	return false
}

// jsonType is the type std/json declares as name (`Json`,
// `Json.ShapeError`), named through jsonModuleAlias.
func jsonType(name string, line, col int) ast.TypeExpr {
	return &ast.QualifiedType{
		Module:     jsonModuleAlias,
		ModuleLine: line,
		ModuleCol:  col,
		Member:     &ast.SimpleType{Name: name, Line: line, Col: col},
	}
}

// jsonVariant is `json$.Json.<member>` as a literal prefix or a pattern
// writes it: a variant of std's `Json`, or its `ShapeError` struct.
func jsonVariant(member string, line, col int) ast.TypeExpr {
	return qualifiedTypeExpr(jsonModuleAlias+".Json", member, line, col)
}

// jsonOwner is `json$.Json` as the owner of a variant constructor call.
func jsonOwner(line, col int) ast.Node {
	return fieldAccess(identExpr(jsonModuleAlias, line, col), "Json", line, col)
}

// jsonCall is a call of std/json's function method through
// jsonModuleAlias.
func jsonCall(method string, args []ast.Node, line, col int) ast.Node {
	return &ast.Call{
		Func: fieldAccess(identExpr(jsonModuleAlias, line, col), method, line, col),
		Args: args,
		Line: line,
		Col:  col,
	}
}

func mapGetCall(m, key ast.Node, line, col int) ast.Node {
	return qualifiedCall("Map", "get", []ast.Node{m, key}, line, col)
}

func jsonShapePrepend(err ast.Node, segment string, line, col int) ast.Node {
	return jsonCall("shape_error_prepend", []ast.Node{err, staticString(segment, line, col)}, line, col)
}

func jsonShapeErr(expected string, got ast.Node, line, col int) ast.Node {
	return errCall(jsonCall("shape_error_root", []ast.Node{staticString(expected, line, col), got}, line, col), line, col)
}

func qualifiedCall(owner, method string, args []ast.Node, line, col int) ast.Node {
	return &ast.Call{
		Func: fieldAccess(&ast.TypeIdent{Name: owner, Line: line, Col: col}, method, line, col),
		Args: args,
		Line: line,
		Col:  col,
	}
}

func okCall(value ast.Node, line, col int) ast.Node {
	return &ast.Call{Func: &ast.TypeIdent{Name: "Ok", Line: line, Col: col}, Args: []ast.Node{value}, Line: line, Col: col}
}

func errCall(value ast.Node, line, col int) ast.Node {
	return &ast.Call{Func: &ast.TypeIdent{Name: "Err", Line: line, Col: col}, Args: []ast.Node{value}, Line: line, Col: col}
}

func jsonString(value string, line, col int) ast.Node {
	return &ast.Call{
		Func: fieldAccess(jsonOwner(line, col), "String", line, col),
		Args: []ast.Node{staticString(value, line, col)},
		Line: line,
		Col:  col,
	}
}

func jsonObj(entries []ast.MapEntry, line, col int) ast.Node {
	return &ast.MapLit{TypeName: jsonVariant("Obj", line, col), Entries: entries, Line: line, Col: col}
}

func jsonArr(items []ast.Node, line, col int) ast.Node {
	return &ast.ListLit{TypeName: jsonVariant("Arr", line, col), Items: items, Line: line, Col: col}
}

func jsonNull(line, col int) ast.Node {
	return fieldAccess(jsonOwner(line, col), "Null", line, col)
}

func enumBindPattern(variant, bind string, line, col int) ast.Node {
	return &ast.EnumPattern{
		Variant: &ast.SimpleType{Name: variant, Line: line, Col: col},
		Payload: &ast.IdentPattern{Name: bind, Line: line, Col: col},
		Line:    line,
		Col:     col,
	}
}

func cloneTypeExpr(te ast.TypeExpr, line, col int) (ast.TypeExpr, bool) {
	switch t := te.(type) {
	case *ast.AnonStructType:
		fields := make([]ast.StructField, len(t.Fields))
		for i, f := range t.Fields {
			ft, ok := cloneTypeExpr(f.TypeAnnotation, line, col)
			if !ok {
				return nil, false
			}
			fields[i] = ast.StructField{Name: f.Name, TypeAnnotation: ft, Line: line, Col: col}
		}
		return &ast.AnonStructType{Fields: fields, Line: line, Col: col}, true
	case *ast.SimpleType:
		return &ast.SimpleType{Name: t.Name, Line: line, Col: col}, true
	case *ast.GenericType:
		params := make([]ast.TypeExpr, len(t.Params))
		for i, p := range t.Params {
			cloned, ok := cloneTypeExpr(p, line, col)
			if !ok {
				return nil, false
			}
			params[i] = cloned
		}
		return &ast.GenericType{Name: t.Name, Params: params, Line: line, Col: col}, true
	case *ast.QualifiedType:
		member, ok := cloneTypeExpr(t.Member, line, col)
		if !ok {
			return nil, false
		}
		return &ast.QualifiedType{Module: t.Module, ModuleLine: line, ModuleCol: col, Member: member}, true
	case *ast.FuncType:
		params := make([]ast.TypeExpr, len(t.Params))
		for i, p := range t.Params {
			cloned, ok := cloneTypeExpr(p, line, col)
			if !ok {
				return nil, false
			}
			params[i] = cloned
		}
		var ret ast.TypeExpr
		if t.Return != nil {
			cloned, ok := cloneTypeExpr(t.Return, line, col)
			if !ok {
				return nil, false
			}
			ret = cloned
		}
		return &ast.FuncType{Params: params, Return: ret, Line: line, Col: col}, true
	case *ast.ConjunctionType:
		members := make([]ast.TypeExpr, len(t.Members))
		for i, m := range t.Members {
			cloned, ok := cloneTypeExpr(m, line, col)
			if !ok {
				return nil, false
			}
			members[i] = cloned
		}
		return &ast.ConjunctionType{Members: members, Line: line, Col: col}, true
	}
	return nil, false
}

// deriveArgName extracts the PascalCase interface name from a decorator arg.
// The derive lowering produces *ast.SimpleType args, the only shape valid for
// a `derive` decorator. Returns ("", line, col) when the arg shape is wrong
// (caller records the error). Falls back to the decorator's own line/col when the
// arg has no positional info.
func deriveArgName(arg ast.Node, dec *ast.Decorator) (string, int, int) {
	switch a := arg.(type) {
	case *ast.SimpleType:
		return a.Name, a.Line, a.Col
	case *ast.Ident:
		// snake_case arg — wrong shape for @derive, but report at its own
		// position so the squiggle lands on the offending token.
		return "", a.Line, a.Col
	}
	return "", dec.Line, dec.Col
}

// deriveSupportedDescription joins the canonical supported-protocol names
// with commas for use in error messages. Computed once per call (cheap) so
// the canonical list stays the single source of truth.
func deriveSupportedDescription() string {
	switch len(deriveSupportedList) {
	case 0:
		return ""
	case 1:
		return deriveSupportedList[0]
	}
	out := deriveSupportedList[0]
	for _, name := range deriveSupportedList[1:] {
		out += ", " + name
	}
	return out
}

// withoutRepeatedNames answers a struct or enum declaration as synthesis
// should read it: each field and variant once, the first of a repeated name
// kept. A repeated name is CheckRepeatedFields' error at the declaration; the
// code synthesized from the declaration as written would repeat it again, in
// a pattern or literal with no source of its own. A declaration with no
// repeat is answered unchanged.
func withoutRepeatedNames(typeNode ast.Node) ast.Node {
	switch n := typeNode.(type) {
	case *ast.StructDef:
		if fields, ok := firstOfEachField(n.Fields); ok {
			c := *n
			c.Fields = fields
			return &c
		}
	case *ast.EnumDef:
		changed := false
		seen := map[string]bool{}
		var variants []ast.EnumVariant
		for _, v := range n.Variants {
			if seen[v.Name] {
				changed = true
				continue
			}
			seen[v.Name] = true
			if fields, ok := firstOfEachField(v.Fields); ok {
				v.Fields = fields
				changed = true
			}
			variants = append(variants, v)
		}
		if changed {
			c := *n
			c.Variants = variants
			return &c
		}
	}
	return typeNode
}

// firstOfEachField answers fields with each name's first field only, and
// whether that dropped any.
func firstOfEachField(fields []ast.StructField) ([]ast.StructField, bool) {
	seen := map[string]bool{}
	var out []ast.StructField
	for _, f := range fields {
		if seen[f.Name] {
			continue
		}
		seen[f.Name] = true
		out = append(out, f)
	}
	return out, len(out) != len(fields)
}
