package analysis

import (
	"maps"
	"slices"
	"sync/atomic"
	"unicode"

	"github.com/nomi-language/nomi/internal/ast"
)

// FileAnalysis holds the analysis results for a single file, in two parts.
//
// FileDecls is what the file declares: its module scope and the symbols in
// it, its types and signatures, its impl headers and the methods they bring.
// A project build makes it in Sweep A, Sweep B-ann and B-bounds, and then,
// after Sweep B-bodies has walked the bodies, in the type shells and
// BuildTypes' work on declarations. Walking and checking a body never
// changes it.
//
// FileBodies is what walking and checking the file's bodies found: every
// reference and definition inside a body, the type the checker gave every
// expression, the demands for impls the bodies make, the imports nothing
// names, and the diagnostics they draw. It can be thrown away and made again
// against FileDecls and the program's other files (rebuildBodies).
//
// Six fields of FileBodies start with the declarations' share, which the
// bodies then add to: References, Definitions, PunnedFieldLabels,
// ImplManifest (a derive's demands), TypeErrors, and ImportedModules (an
// import at the top of a block records the module it reaches). A project
// build keeps each share (keptDecls) for a rebuild to start from.
type FileAnalysis struct {
	FileDecls
	FileBodies
	// imports is importsOf of the file's nodes for one body part, once a
	// build or a discovery walk found it (importPaths).
	imports *fileImports
	// boot is what the file's bodies tell the boot-only check, for one
	// body part (bootSummaryOf).
	boot *bootSummary
	// onces is what the file's bodies tell the once-cycle check, for one
	// body part (onceSummaryOf).
	onces *onceSummary
}

// scopeNames are the file's ScopeNames that name types, capitalized, or
// those that name values.
func (d *FileDecls) scopeNames(types bool) []string {
	var out []string
	for _, name := range d.ScopeNames {
		if name != "" && unicode.IsUpper([]rune(name)[0]) == types {
			out = append(out, name)
		}
	}
	return out
}

// FileDecls is the declaration part of a file's analysis. See FileAnalysis.
type FileDecls struct {
	ModuleScope *Scope
	// ImportedPaths are the file's path-only imports at its top, in order,
	// for the hints of a path at a use that reaches nothing and of a short
	// name a local shadows.
	ImportedPaths []ImportedPath
	// pathErrors are the positions of the paths at a use the builder
	// reported (walkPath), where the checker reports no unknown type too.
	pathErrors map[Pos]bool
	// unboundImports are the path-only imports that bind nothing, since
	// another import or a declaration holds the name (markUnbound).
	unboundImports map[*ast.ImportStmt]bool
	// ScopeNames are names the file could reach without declaring or
	// importing them, which a "did you mean" hint offers beside the ones
	// in its scope, a capitalized one for a type and any other for a
	// value: a REPL session's names, which the session imports into an
	// input's file only when the input names them
	// (SourceProgram.ScopeNames).
	ScopeNames []string
	// FilePath is the absolute path of the file this analysis describes.
	// Set by BuildProject for every project-loaded file. A user file's
	// symbols carry it as their SourceFile (builder.define). Empty for an
	// entry whose caller gave no path and for standalone single-file
	// analysis (BuildFile). The opaque-types boundary and private
	// declarations read it to tell this file apart from every other
	// (inside).
	FilePath string
	// Session marks a file of a REPL session's program
	// (SourceProgram.Session), whose files read to its user as one file:
	// each is inside every other, for their private declarations and the
	// insides of their opaque types (inside). A session reads no user file
	// but its own, so every path a session file compares is another of
	// them. False in every other program, whose files stay apart.
	Session bool
	// Origin is the nominal-identity key for types this file declares —
	// the build's own module-path key (`std/calendar`, `shapes`,
	// `stringkit/pad`, the entry's own key), or OriginEntry for an entry
	// file the build has no key for. It is
	// build-relative and stable, unlike FilePath, which is absolute and
	// (for stdlib) points into the per-process materialization cache.
	// A nominal type's identity is (Origin, Name); see nominal_identity.go.
	Origin string
	// Package is the key name of the package the file is in: "" for the
	// program's own, "std" for the standard library, or a dependency's
	// (PackageIndex). The program's own package is every file under its
	// project root, the directory of its nomi.toml or, with none, the one
	// project-root discovery finds. The file's symbols carry it
	// (builder.define), and Sees compares the two for an internal
	// declaration.
	Package string
	// reservedNames holds each type name this file declares that the
	// language reserves (checkReservedTypeName): the declaration is refused
	// and the name keeps naming the prelude's type, so an impl the compiler
	// synthesized for that declaration would be an impl for the prelude's
	// type. Every pass skips such a block (synthesizedForRefusedDecl).
	reservedNames map[string]bool
	// DispatchNames tracks function names defined by impl/extend blocks.
	// These are runtime-dispatched and should not be type-checked at call sites.
	DispatchNames map[string]bool
	// Impls tracks which types implement which interfaces, collected from
	// `impl I for T` and `extend T as I` blocks. Map: typeName → interfaceName → true.
	// Used by the type checker to validate interface-typed struct fields.
	Impls map[string]map[string]bool
	// ImplTypeArgSets records every interface type-argument template for
	// each (implementing-type, interface) pair, in the order the file
	// declares them. A pair may hold several, as an operator interface such
	// as Add does, where the interface arguments are part of impl identity.
	// Populated after BuildTypes so the unifier can bind any generic
	// interface's type params from a concrete receiver.
	ImplTypeArgSets map[string]map[string][]*ImplTypeArgs
	// ImplBlocks is the record (ImplTypeArgs) of every interface impl block
	// the file writes, a derive's and the universal Debug's included, by
	// its receiver's base name and then its interface's: the interface's
	// identity, the resolved receiver and, for a generic interface, the
	// type arguments, which ImplTypeArgSets shares. They are
	// the blocks a call of an interface function at a receiver of that name
	// may reach (Callee.Impl, reachedImpl), and what ImplBlockTypeArgs
	// answers.
	ImplBlocks map[string]map[string][]*ImplTypeArgs
	// resourceCalls holds, for each function of the file's `impl Release`
	// and `impl Commit` blocks, the declaration of the function its one
	// call names: the type's usual release or commit, which the inference
	// phase records (resourceSite) and every file's release check reads
	// (resourceKind). Nil for a body that is not one call.
	resourceCalls map[*ast.FuncDef]ast.Node
	// BootErrors are this file's boot errors from the project build: a
	// `fn boot` outside an entry file, or a boot signature or application
	// struct that is not valid. The checker reports them with the file.
	BootErrors []TypeError
	// program is the program this file belongs to; read it with Program().
	// A build sets it once the Program is complete, and never changes it.
	program *Program
	// TypeMethods is the per-file type-qualified method table:
	// receiver-type base name → method name → Symbol. Populated by
	// defineImplBlock for compiler-synthesized type-owned functions and
	// interface (`impl Iface for Type { fn foo }`) blocks. The
	// Symbol carries OwningType = the receiver type. The precise table powers
	// receiver-specific lookup even when a module exposes one flattened name
	// such as `users.inspect(...)` for several receiver types.
	TypeMethods map[string]map[string]*Symbol
	// ImplBlockReceiver records, for each impl-block item FuncDef this file
	// declares, the receiver type base name taken from the BLOCK HEADER (not
	// the first parameter). The orphan rule (detectOrphanImpls) keys
	// interface-impl methods on the receiver; for
	// block forms the first parameter is the concrete receiver type.
	// Bodyless marker impls have no function item at all, so
	// funcDefReceiverBaseName can't recover it — this override map supplies
	// the header receiver when a function item exists. Also lets the
	// inherent collision check group an inherent block's methods by their
	// owning type. Nil for files with no impl blocks. These are the file's
	// own; Program() holds the build's.
	ImplBlockReceiver     map[*ast.FuncDef]string
	ImplBlockInterfaceKey map[*ast.FuncDef]string
	// ImplBlockReceiverModule records, for each item FuncDef of an impl
	// block whose header names its receiver through a module
	// (`impl Html for users.User`), that module's name as the file binds
	// it. ImplBlockReceiver holds the base name alone, which this file's
	// scope may bind to a type of its own (implReceiverOrigin).
	ImplBlockReceiverModule map[*ast.FuncDef]string
	// ImplBlockInterfaceModule is ImplBlockReceiverModule for the header's
	// interface: the module an `impl calendar.DateParts for Q` names it
	// through, which an interface of this file's own with the same name
	// is not (PopulateImplIfaceOrigins).
	ImplBlockInterfaceModule map[*ast.FuncDef]string
	// ImplBlockReceiverExtern and ImplBlockInterfaceKeyExtern are the
	// `host fn` parallel of ImplBlockReceiver and ImplBlockInterfaceKey,
	// which are FuncDef-typed and so exclude the `host fn` items of an
	// `impl Iface for Type` block. Carrying externs lets resolveConcreteImpl
	// resolve an extern interface impl to its concrete source for go-to-def
	// and hover.
	ImplBlockReceiverExtern     map[*ast.ExternFunc]string
	ImplBlockInterfaceKeyExtern map[*ast.ExternFunc]string
	// kept is what a project build kept of the declarations for
	// rebuildBodies; nil for a file built any other way and for a stdlib
	// file. Read it through keptDecls.
	kept *keptDecls
	// keptRest is set on a file read from the stdlib's state, whose kept
	// declarations are read from it when something first asks for them
	// (keptDecls; state_codec.go).
	keptRest *stateRest
	// bootFromFacts is set on a stdlib module built from its interface
	// whose facts are installed (StdFacts.InstallModules): the boot-only
	// check reads its functions' calls from the facts, not its bodies.
	bootFromFacts bool
	// ownNodes is how many of a project build's nodes for the file are the
	// file's own: its declarations as lowered, after the prelude imports the
	// build put before them and before the impls synthesis put after them.
	ownNodes int
}

// Revision counts the times a recheck rewrote the analysis's program in
// place (rebuildEditedBodies): this file's bodies, or another file's and
// the positions this file's facts hold of it. A cache of facts read from an
// analysis holds the analysis and its revision, since the analysis alone
// no longer names one set of facts.
func (fa *FileAnalysis) Revision() int {
	return fa.Program().revision
}

// FileBodies is the body part of a file's analysis. See FileAnalysis.
type FileBodies struct {
	// References maps each identifier's position to the symbol it refers to.
	References map[Pos]*Symbol
	// PunnedFieldLabels maps the position of a punned struct-literal or
	// update field, the `context` of `App{context:}`, `{context:}` or
	// `{..app, context:}`, to the field it labels, and of a punned named
	// argument, the `status` of `f(status:)`, to its argument hint. One name
	// there is both the label and a read of the variable, and References
	// holds the variable. A punned struct-pattern field, the `on` of
	// `Birth{on:} = b`, maps to its field too, and Definitions holds the
	// binding it makes. Find References, rename, hover and go-to-definition
	// read this map for the label. Nil until a punned label is recorded
	// (setPunnedFieldLabel).
	PunnedFieldLabels map[Pos]*Symbol
	// TodoPlaceholders maps each bare `todo` that names no binding in scope to
	// the placeholder it is (spec §2 *Keywords*). The parser reads a bare
	// `todo` as an identifier, since only resolution knows whether a
	// binding named `todo` is in scope; where none is, the builder makes a
	// Todo at the identifier's position, which the checker types and the
	// IR builder lowers in the identifier's place (AsTodo). The parsed
	// tree is never changed, so files that checks share keep one meaning
	// per check. Nil until the first.
	TodoPlaceholders map[*ast.Ident]*ast.Todo
	// Definitions maps each definition's position to its symbol.
	Definitions map[Pos]*Symbol
	// BlockImportScopes maps an `import` at the top of a block to the
	// block scope it binds into. The checker registers the types it binds
	// for the rest of that block, as it registers a file-level import's for
	// the whole file. Nil until a block import is walked.
	BlockImportScopes map[*ast.ImportStmt]*Scope
	// BlockDebug maps each struct, enum and distinct type a body declares
	// to the universal Debug the front end writes for it
	// (synthesizeBlockDebug), since no impl can name such a type. The
	// builder resolves it in the declaration's block as it walks the block,
	// the type builder types its function there and the checker checks it
	// there, so its body carries records as a module-level type's
	// synthesized Debug does. Nil until the first.
	BlockDebug map[ast.Node]*ast.ImplBlock
	// receiverMembers maps each reference the builder recorded for a member
	// named through an imported type (`Settings.tag`, `Color.Red`) to the
	// member it copies (symbolWithCallReceiver). The copy is made when the
	// file is walked, which may be before or after the declaring file's
	// types are built, so CheckTypes gives each its member's type then
	// (refreshReceiverMembers). Nil until the first record.
	receiverMembers map[*Symbol]*Symbol
	// SubtestsRowTypes maps each `subtests` statement the checker accepted
	// to the type of its rows: the element type of what it iterates, which
	// its pattern binds. Nil until the first record.
	SubtestsRowTypes map[*ast.Subtests]Type
	// GroupRowTypes maps each group's `subtests` block to the type of its
	// rows, which its pattern binds. Nil until the first record.
	GroupRowTypes map[*ast.GroupSubtests]Type
	// ExprTypes maps every node the checker checked to the type it gave the
	// node, and ExpectedTypes maps every node checked against an expected
	// type to that expected type: the declared parameter type at an argument,
	// the annotation at a binding's value, the enclosing function's return
	// type at its tail, the subject's type at a case arm. A partial
	// capture's open argument whose position gives it a type
	// (`&Iter.sum(&1)` mapped over a List of Lists) is recorded at that type
	// against the slot it fills, so the view or coercion it takes there is
	// recorded at the `&1` as at a written argument. Both are keyed by
	// node, as PatternTypes is, and hold the checker's types as it left
	// them, so a type variable inside one resolves through TypeVar.Resolved.
	// The editor's completion reads them to know what a value is and what a
	// position wants. Writing them changes nothing the checker decides.
	// Nodes in the derive-synthesis line band are not recorded. Nil until
	// the first record.
	ExprTypes     map[ast.Node]Type
	ExpectedTypes map[ast.Node]Type
	// TypeExprTypes maps each type expression the checker resolved, a
	// nested one included (the `Int` of `Box<Int>`), to the type it
	// resolved to where it is written: inside a generic declaration the
	// type mentions the declaration's parameters (`List<T>`), never an
	// instance. A type expression in a declaration is resolved when the
	// declarations are typed (keptDecls.typeExprs holds that share), and
	// one in a body when the body is checked. One that failed to resolve
	// is recorded with a nil type: the check reported why, or, on a
	// derive-synthesis line, dropped the error. Nil until the first record.
	TypeExprTypes map[ast.TypeExpr]Type
	// RedundantAscriptions holds each `value as Type` whose value has that
	// type without it (ascription.go), which the editor marks as
	// unnecessary. Nil until the first record.
	RedundantAscriptions map[*ast.Ascription]bool
	// RestatedPaths holds each operand in the new value of a field of an
	// update that reads the field's current value by its path,
	// `street: rename(ada.address.street)`, with the field's name
	// (noteRestatedPaths). The editor shows a hint that `..` writes it.
	// Nil until the first record.
	RestatedPaths map[*ast.FieldAccess]string
	// PlainCounterparts holds each call whose Option result the value's
	// subtype answers plainly, `List.first(names)` for a NonEmptyList
	// `names` (notePlainCounterpart). The editor shows a hint naming
	// `NonEmptyList.first`. Nil until the first record.
	PlainCounterparts map[*ast.Call]*PlainCounterpart
	// DollarRefs maps each string literal, a StringLit or a StringInterp,
	// to the `$name`s the lexer recorded in its text (ast.DollarRef) that
	// name a value in scope there, in source order
	// (dollar_interpolation.go). Such a `$name` is text its writer likely
	// meant as `${name}`, which DollarWarnings reports. Nil until the
	// first record.
	DollarRefs map[ast.Node][]ast.DollarRef
	// dollarReads holds each value a string names after a `$`
	// (noteDollarRefs). A binding or parameter among them that nothing
	// reads is reported with the help that `$name` is text
	// (CheckUnusedBindings). Nil until the first record.
	dollarReads map[*Symbol]bool
	// CheckedLiterals holds each typed literal whose tag implements
	// CheckedLiteral (spec §18 *Checked literals*): its type is build's
	// result in every quote style, and its check runs when the program is
	// checked. Nil until the first record.
	CheckedLiterals map[*ast.TaggedString]bool
	// TargetLiterals maps each untagged string literal written where a type
	// with a CheckedLiteral impl is expected to the typed literal it is read
	// as (target_literal.go), and TargetLiteralBuilds maps that twin to the
	// impl's `build`, which the position chose. Nil until the first record.
	TargetLiterals      map[ast.Node]*ast.TaggedString
	TargetLiteralBuilds map[*ast.TaggedString]*ast.FuncDef
	// TypedLiterals maps each typed literal the checker resolved a
	// handler for to what builds it and what its slots take
	// (typed_literal_record.go). The editor's hover reads it. Nil until
	// the first record.
	TypedLiterals map[*ast.TaggedString]*TypedLiteral
	// PatternTypes maps each pattern the checker checked against a known
	// type, a nested one included, to the type of the value it matches:
	// a `case` arm's, a binding's, a parameter's, a lambda parameter's,
	// an `if` or `is` pattern's, a subtests row's, and a distinct
	// destructure statement (`JobId(n) = job`). A pattern whose head names a
	// struct or a distinct type (`Point{x, y}`, `JobId(n)`, `self(n)`) names
	// the type it matches: the checker requires the head to name the value's
	// own type. A head that names a subtype may name another type than the
	// value's (SubtypePatterns). A
	// parameter's pattern is typed when the declarations are typed
	// (keptDecls.patternTypes holds that share), its parts when the body is
	// checked. Inside a generic declaration the type mentions the
	// declaration's parameters. The editor's hover reads it to say what a
	// pattern matches and what a `_` discards, and the IR builder reads it
	// for the kind of the value each pattern takes apart. Nil until the
	// first record.
	PatternTypes map[ast.Node]Type
	// PatternVariants maps the head of each pattern that names a variant
	// (the `Some` of `Some(x)`, `Shape.Circle(r)`, `.Rect{w:, h:}`,
	// `Bag.Items[a, b]`, and of a destructure statement over a one-variant
	// enum) to the variant's declared name in the enum PatternTypes records
	// for the pattern: an alias an import gave the variant is followed. A
	// head is the type expression TypeExprTypes leaves out, and this is
	// what it means. Nil until the first record.
	PatternVariants map[ast.TypeExpr]string
	// IrrefutablePatterns maps each pattern PatternTypes records to whether
	// it matches every value of the type recorded there
	// (patternAlwaysMatches): `(a, _)`, `Point{x:, y:}`, `Unit`, a marker's
	// name, `Port(n)` over a Port, `.L(n) or .R(n)` over a two-variant
	// enum. A binding with no `else` needs true, and an `if` pattern, an
	// `is` pattern and a binding with an `else` need false. The IR builder
	// reads it wherever it would leave a pattern's test out. Nil until the
	// first record.
	IrrefutablePatterns map[ast.Node]bool
	// SubtypePatterns maps each pattern whose head names a subtype
	// (`Even(e)`, `kinds.Port(p)`, `NonEmptyList(xs)`, and a bracket or
	// brace pattern with a subtype's name in front, `Short[a, ..]`) to that
	// subtype at the value's type arguments and to whether the pattern
	// tests the subtype's rules (SubtypePattern). The IR builder reads it
	// to run the test and to match the payload against the value itself.
	// Nil until the first record.
	SubtypePatterns map[ast.Node]SubtypePattern
	// BindingFallbacks maps each binding with an `else` (`Some(n) = m else
	// ...`) to the type of the payload a path of its `else` may fall back
	// to (bindingFallbackPayload), or to nil when every path must leave.
	// Nil until the first record.
	BindingFallbacks map[*ast.PatternBinding]Type
	// HostJSONForms maps each `host fn` at the top of a project's file to
	// why its signature cannot cross as JSON, or to "" when it can: each
	// parameter's type implements ToJson and the result's FromJson
	// (recordHostJSONForm). A host that answers host functions in JSON, a
	// WASI reactor's, can answer only one that crosses. Nil until the first
	// record.
	HostJSONForms map[*ast.ExternFunc]string
	// OperatorImpls maps each binary operator the checker resolved to an
	// impl (`+ - * /` through `Add` and the others, `== !=` through
	// `Equatable`, `< <= > >=` through `Comparable`) to that impl
	// (operator_impls.go). The editor's hover names it and go-to-definition
	// opens its function. Nil until the first record.
	OperatorImpls map[*ast.Binary]*OperatorImpl
	// ImplFuncTypeParams maps each impl block's function that implements
	// an interface function with type parameters of its own to its own type
	// parameter that stands for each of the interface function's, by
	// name: `T` to `U`
	// for `fn within<U>` implementing `fn within<T>`. The impl may rename
	// and reorder them, so they are matched by the signatures
	// (implSigMatcher), and an interface function's type parameter the
	// signature leaves unmatched has no entry. A call dispatched on an
	// interface value at the interface function's type arguments reaches
	// each implementor's function at its own through this record. Nil
	// until the first record.
	ImplFuncTypeParams map[*ast.FuncDef]map[string]string
	// SubtypeLiterals maps each literal the checker typed as a subtype
	// (`p: Port = 8080`, `Port(8080)`, a validated struct's literal with
	// literal fields) to that subtype. The compiler evaluates its rules on
	// the literal when it builds the program (subtype.go). Nil until the
	// first record.
	SubtypeLiterals map[ast.Node]*SubtypeLiteral
	// SubtypeRuleChecks maps each generic subtype the file declares
	// to the call of its `option_from` at witness type arguments, whose
	// instance the compiler checks is pure whether or not a literal of it
	// is checked (recordSubtypeRuleCheck). Nil until the first record.
	SubtypeRuleChecks map[*ast.TypeDef]*SubtypeRuleCheck
	// SubtypeParents records, for each parent check of a generated
	// `option_from` (ast.SubtypeParentCheck), whether the parent is itself a
	// subtype, so the check is the parent's `option_from`, or the base, so
	// it is `Some(value)` (subtype_synthesis.go). Nil until the first
	// record.
	SubtypeParents map[*ast.SubtypeParentCheck]bool
	// TargetStructs maps a brace literal with no type name and no spread
	// (`{street: "1 Main", city: "Bath"}`) to the nominal struct it builds
	// because the position expected that struct (checkTargetTypedStructLit).
	// The IR builder lowers such a literal exactly as the named literal
	// `Address{...}`; a brace literal with no name absent from this map is
	// an anonymous struct. A struct literal the checker typed as a subtype
	// of a struct (`Right{x: 1, y: 2}`, and `Point{x: 1, y: 2}` or `{x: 1,
	// y: 2}` where a Right is expected) is here too, with the struct it
	// builds, which its checked type does not name (checkSubtypeLiteral).
	// Generic structs carry their solved type arguments. Nil until the
	// first record.
	TargetStructs map[*ast.StructLit]*StructType
	// Memberships maps each membership test `x in c` the checker checked to
	// the call it stands for, `Contains.contains?(c, x)` (membershipCall),
	// whose arguments are the test's own operands. The checker checks that
	// call, so it records what a written call records, and the IR builder
	// lowers it with x evaluated first. Nil until the first record.
	Memberships map[*ast.Binary]*ast.Call
	// Calls maps each call to what the checker decided about it
	// (resolved_call.go): what fills each of the callee's parameters and
	// the order its arguments are evaluated in. A `then` or `tap` stage,
	// which calls its function with the piped value, is keyed by the
	// stage. The IR builder places a call's arguments from this record
	// alone. Nil until the first record.
	Calls map[ast.Node]*ResolvedCall
	// CallDefaults maps each call that leaves a defaulted parameter out to
	// the declaration whose defaults fill it and the slots it fills
	// (call_defaults.go). The IR builder fills a call's omitted parameters
	// from this record alone. Nil until the first record.
	CallDefaults map[*ast.Call]*DefaultedCall
	// HoleDisplays maps each interpolation hole's expression to how its
	// value renders by Display (hole_display.go): its own text, the
	// machine's rendering of a scalar or a structural value, its parts
	// each by its record, the impl of its type, the impl an interface
	// value holds, or a type parameter's instance. The IR builder renders
	// a hole from this record. Nil until the first record.
	HoleDisplays map[ast.Node]*DisplayRender
	// UnwrapFailures maps each `must` over a Result to how its error renders
	// by Display when it traps (hole_display.go): the record a hole of the
	// error's type holds. The IR builder renders a failed `must`'s error from
	// this record. Nil until the first record.
	UnwrapFailures map[*ast.Unwrap]*DisplayRender
	// Operators maps each operator that goes through an interface, an
	// *ast.Binary or a prefix `~~~` (*ast.Unary), and each `dbg`
	// (*ast.Dbg, which renders its operand as `Debug.inspect` does), to
	// what it means (operator_uses.go): an impl's call (std's `host fn` or
	// `fn` for a primitive), a comparison or a rendering by shape, a
	// comparison or a rendering of interface values by their run-time
	// types, or, over a type parameter, the bound each instance resolves.
	// Nil until the first record.
	Operators map[ast.Node]*OperatorUse
	// Coercions maps each expression of a concrete type, or of a type
	// parameter bounded by the interface, checked against an interface
	// type to the interface value it becomes: the interface, the value's
	// type and the impl (coercions.go). A call's receiver and a source at
	// an `Iter<T>` position are not coercions. The IR builder makes each
	// interface value from this record. Nil until the first record.
	Coercions map[ast.Node]*Coercion
	// IterViews maps each expression checked against an `Iter<T>` position
	// whose type is not an interface, and each spread in a list, vector or
	// set literal, to the view the callee or the literal receives over it
	// (iter_views.go, SpreadCollected): the source's type, the element it
	// pushes, which built-in walk it is, or the type's own `impl Iter`, or
	// a type parameter each instance resolves. The IR builder builds each
	// view from this record. Nil until the first record.
	IterViews map[ast.Node]*IterView
	// OwnTypeSpreads holds each spread head in a list, vector, set or map
	// literal that builds a `type` over the collection whose value is of
	// that type, `..ids` in `Ids[..ids, 3]`: the spread contributes the
	// elements of the collection the value wraps (ownTypeSpread). The IR
	// builder takes the collection out of the value by this record. Nil
	// until the first record.
	OwnTypeSpreads map[ast.Node]bool
	// Conversions maps each expression checked against a type that is no
	// interface, whose own type converts to it below the top (an
	// `Option<List<Int>>` where an `Option<Display>` is expected), to the
	// conversion: the two types and each part that enters an interface,
	// with its impl (conversions.go). The IR builder boxes each such part
	// by this record. Nil until the first record.
	Conversions map[ast.Node]*Conversion
	// DefaultedRefs maps each declared function named as a value where a
	// function of fewer parameters is expected (defaultFilledFuncValue)
	// to the slots a call of that shorter value fills from the function's
	// defaults. Nil until the first record.
	DefaultedRefs map[ast.Node]*DefaultedCall
	// StandIns holds each position, by line and column, where References
	// holds a name that the text there does not spell: the two columns of a
	// membership test's `in` (`Contains` and its `contains`), and the
	// characters an `Html` literal's expansion places its callees on (the
	// quotes, and each slot's `$` and `{`). A tool that edits, colors or
	// lists a name's occurrences skips them (StandInReference). Nil until
	// the first record.
	StandIns map[Pos]bool
	// FieldAccessors maps a field accessor (`.name`, `.address.city`) the
	// checker accepted to the type it reads from: the parameter type of the
	// function type its position expected. The IR builder lowers the
	// accessor as a one-parameter closure over that type. Nil until the
	// first record.
	FieldAccessors map[*ast.FieldAccessor]Type
	// TupleItems maps each field access that reads a tuple's item by its
	// ordinal name (`pair.first`, a named tuple's `p.second`) to the item's
	// zero-based index. A struct field named `first` is not in it.
	TupleItems map[*ast.FieldAccess]int
	// Placeholders holds each capture parameter `&N` the checker met, by
	// position, with its length in bytes: the semantic tokens color it as a
	// parameter. Nil until the first record.
	Placeholders map[Pos]int
	// ImplManifest records (interfaceName, typeName) pairs the file's
	// call sites statically demand impls for, along with the list of
	// Recording entries that each demanded the pair. Populated by the
	// checker on every successful interface-conformance check; consumed
	// by DetectMissingImpls. Keyed interface→type (not type→interface
	// like Impls): walk interfaces, look up `impl Iface for T` block
	// methods by their receiver type.
	//
	// Each Recording carries the source Pos of the demand site, a
	// RecordingKind that classifies the site (an argument, an
	// interpolation, a typed literal's slot, a where bound, a derive, …),
	// what the site names (Callee, Param, Tag), the impl bound that asked
	// it of a part (Bound), and — when the
	// recording was triggered by `@derive Iface` walking a component
	// type — a DeriveCtx with the @derive decorator's position and the
	// offending field's name+position. The recording list is preserved
	// (not collapsed to a bool) so DetectMissingImpls can
	// surface every demand site individually when a pair has no impl.
	// RecordManifest deduplicates by full Recording equality, so repeated
	// recordings from the same site contribute exactly one entry.
	ImplManifest map[string]map[string][]Recording
	// InferredTypeParamBounds is the interface bound a generic function's own
	// type parameter is USED AT, per declaration node and type-parameter name,
	// deduped and in first-seen order.
	//
	// # Why this exists, and why it is not a `where` clause
	//
	// `Debug` is UNIVERSAL: `SynthesizeUniversalDebug` writes an
	// `impl Debug for T` for every declared type, so `typeImplementsInterface`
	// answers TRUE for it at every concrete type AND at a bare type variable.
	// That is what lets a developer write
	//
	//	fn show<T>(x: T) -> String { Debug.inspect(x) }
	//
	// with no annotation at all — and it is also why nothing ever recorded that
	// `T` is used at a Debug bound. The conformance check cannot reject
	// anything, so there was nothing to enforce and no reason to write it down.
	//
	// A CONSUMER that compiles the body rather than walking it needs it anyway,
	// because a bound is what tells it which dispatch table the body's
	// `Debug.inspect(x)` goes through. So this records the bound the checker
	// INFERS rather than the one it enforces, and the two are deliberately
	// separate fields: an inferred entry must never make a program fail to
	// check, and `ft.WhereBounds` is where a failure would come from.
	//
	// SOUNDNESS, which is the whole justification for inferring at all: every
	// type satisfies `Debug`, so adding it to a type parameter rejects nothing
	// that would otherwise be accepted. That is a property of Debug and not of
	// interfaces, which is why only the universal ones are recorded here —
	// inferring `Display` would turn a legal program into an error.
	//
	// Keyed by the DECLARATION NODE rather than by function name: a nested `fn`
	// beside a module-level one of the same name is a different function, and
	// two impl blocks may declare the same method name.
	InferredTypeParamBounds map[*ast.FuncDef]map[string][]string
	// TypeMethodModules is the set of provider module paths for cross-module
	// type-promoted methods this file's call sites USE (resolved via the
	// project-level Program().ImplIndex.TypeMethods table — e.g. `List.concat` resolves
	// to std/lists). The runtime type-method bridge force-loads
	// these so the inherent method registers even when the file never imported
	// the provider; without it `List.concat` only works when something else
	// happens to load std/lists. Each file records its own call sites'.
	// Keyed by the loadable module path (the filesByKey key); never "" (the
	// entry's own methods need no provider).
	TypeMethodModules map[string]bool
	// AppReads holds each checked application-field read (`MyApp.logger`)
	// and each `with` override's target, keyed by the *ast.FieldAccess, and
	// AppReadsByPos the same keyed by the field name's position.
	AppReads      map[ast.Node]AppRead
	AppReadsByPos map[Pos]AppRead
	// ImportedModules is the module key of every user file this file
	// imports, in the order its imports reach them. A type-qualified call
	// to an imported module's public function resolves through it
	// (LookupVisibleTypeMethod).
	ImportedModules []string
	// ImplImports are this file's imports of whole project files that no
	// name in the file uses. Such an import may still be needed for the
	// impl blocks the file brings into the program, and that is decided
	// over the whole program once every file is type-checked
	// (CheckImplImports). See unused_imports.go. Whether a name is used
	// depends on the bodies, so these are found with the bodies' references.
	ImplImports []*ImplImport
	// TypeErrors holds type-checking errors discovered after analysis.
	TypeErrors []TypeError
	// generation tells this body part from every other one the process
	// made for the same analysis: 0 for a build's, and a number no other
	// body part has for each walkBodiesAgain makes. A cache of what a
	// file's bodies contribute to a program-wide check holds the analysis
	// and its generation (fileReductions).
	generation uint64
}

// bodyGenerations numbers the body parts walkBodiesAgain makes.
var bodyGenerations atomic.Uint64

// keptDecls is what a project build keeps of a file's declarations so its
// bodies can be rebuilt (rebuildBodies): the declarations' share of each
// FileBodies field that mixes the two, taken when the declarations are done
// and before any body is walked (keepDecls), the facts BuildTypes later works
// out from declarations about what the bodies walk defines, and the builder
// and type registry the bodies are walked and typed with.
type keptDecls struct {
	// The declarations' share of the mixed fields, and of the module scope:
	// a file-level statement, an error the checker reports, binds its names
	// there while its bodies are walked.
	references   map[Pos]*Symbol
	definitions  map[Pos]*Symbol
	punned       map[Pos]*Symbol
	manifest     map[string]map[string][]Recording
	imported     []string
	errors       []TypeError
	blockImports map[*ast.ImportStmt]*Scope
	symbols      map[string]*Symbol
	scopes       int
	// builder built the file. builderBlockImports is its table the bodies
	// walk adds to: every block import is noted in blockImports.
	builder             *builder
	builderBlockImports map[*ast.ImportStmt]bool
	// typing is set while BuildTypes works on the declarations, after the
	// bodies are walked: what it writes then is recorded here, so a rebuild
	// can write it again over bodies walked anew.
	typing bool
	// typeRefs are the references BuildTypes records for the fields of an
	// anonymous struct type written in a declaration.
	typeRefs []keptRef
	// typeExprs are the declarations' share of TypeExprTypes: the type
	// expressions resolved before the bodies are walked, and those
	// BuildTypes resolves in declarations. The declaration nodes outlive a
	// rebuild (a recheck grafts new bodies into them), so the records do.
	typeExprs map[ast.TypeExpr]Type
	// patternTypes are the declarations' share of PatternTypes: the type
	// of each parameter's pattern, which BuildTypes works out from its
	// annotation or its head.
	patternTypes map[ast.Node]Type
	// typed are the types BuildTypes gives symbols the bodies walk defines:
	// a function's parameters and type parameters, which are defined again,
	// as new symbols, where the body is walked.
	typed []keptType
	// typeErrors are BuildTypes' errors about declarations, and types the
	// registry it built the file's types with, which types the bodies.
	typeErrors []TypeError
	types      *TypeRegistry
}

// keptRef is one reference BuildTypes recorded.
type keptRef struct {
	pos Pos
	sym *Symbol
}

// keptType is one type BuildTypes gave the symbol at pos with a name and
// kind.
type keptType struct {
	pos  Pos
	name string
	kind SymbolKind
	typ  Type
}

// keepDecls keeps fa's declarations, built by b, for rebuildBodies. A
// project build calls it for each of its own files once Sweep B-bounds is
// done, just before Sweep B-bodies.
func (fa *FileAnalysis) keepDecls(b *builder) {
	fa.kept = &keptDecls{
		references:          maps.Clone(fa.References),
		definitions:         maps.Clone(fa.Definitions),
		punned:              maps.Clone(fa.PunnedFieldLabels),
		manifest:            cloneManifest(fa.ImplManifest),
		imported:            slices.Clone(fa.ImportedModules),
		errors:              slices.Clone(fa.TypeErrors),
		blockImports:        maps.Clone(fa.BlockImportScopes),
		typeExprs:           maps.Clone(fa.TypeExprTypes),
		patternTypes:        maps.Clone(fa.PatternTypes),
		symbols:             maps.Clone(fa.ModuleScope.Symbols),
		scopes:              len(fa.ModuleScope.Children),
		builder:             b,
		builderBlockImports: maps.Clone(b.blockImports),
	}
}

// cloneManifest copies an ImplManifest down to its recording lists.
func cloneManifest(m map[string]map[string][]Recording) map[string]map[string][]Recording {
	if m == nil {
		return nil
	}
	out := make(map[string]map[string][]Recording, len(m))
	for iface, byType := range m {
		inner := make(map[string][]Recording, len(byType))
		for typeName, recs := range byType {
			inner[typeName] = slices.Clone(recs)
		}
		out[iface] = inner
	}
	return out
}

// typingDecls runs typeDecls, BuildTypes' work on fa's declarations, and
// when fa is kept records the references, the type expressions' types and
// the parameter patterns' types it writes. They go in maps of their own,
// which are then laid over fa.References, fa.TypeExprTypes and
// fa.PatternTypes: nothing typeDecls does reads any of them.
func (fa *FileAnalysis) typingDecls(typeDecls func()) {
	k := fa.keptDecls()
	if k == nil || k.typing {
		// A step already under way records what this one does: an alias
		// another file builds at its first lookup (projectAliases) may reach
		// back into a file that is mid-step.
		typeDecls()
		return
	}
	refs, typeExprs, patternTypes := fa.References, fa.TypeExprTypes, fa.PatternTypes
	fa.References, fa.TypeExprTypes, fa.PatternTypes = map[Pos]*Symbol{}, nil, nil
	k.typing = true
	typeDecls()
	k.typing = false
	for pos, sym := range fa.References {
		k.typeRefs = append(k.typeRefs, keptRef{pos, sym})
		refs[pos] = sym
	}
	fa.References = refs
	fa.TypeExprTypes = keepTyped(&k.typeExprs, typeExprs, fa.TypeExprTypes)
	fa.PatternTypes = keepTyped(&k.patternTypes, patternTypes, fa.PatternTypes)
}

// keepTyped lays typed, the records one typingDecls step wrote, over
// onto, the table as it stood before the step, and adds them to kept, the
// declarations' share. It answers the table.
func keepTyped[K comparable](kept *map[K]Type, onto, typed map[K]Type) map[K]Type {
	if len(typed) == 0 {
		return onto
	}
	if *kept == nil {
		*kept = make(map[K]Type, len(typed))
	}
	if onto == nil {
		onto = make(map[K]Type, len(typed))
	}
	for key, t := range typed {
		(*kept)[key] = t
		onto[key] = t
	}
	return onto
}

// attachDeclType gives sym, the symbol at pos in fa.Definitions, the type
// BuildTypes worked out for it from a declaration, and records it when the
// symbol is one the bodies walk defined.
func (fa *FileAnalysis) attachDeclType(pos Pos, sym *Symbol, typ Type) {
	sym.Type = typ
	if k := fa.keptDecls(); k != nil && k.typing && k.definitions[pos] != sym {
		k.typed = append(k.typed, keptType{pos, sym.Name, sym.Kind, typ})
	}
}

// rebuildBodies throws away fa's body part and makes it again from its kept
// declarations and the program's other files as they are: it walks the
// bodies (Sweep B-bodies), runs the unused checks, types what the bodies
// declare (BuildTypes' pass 2b), and type-checks the file, as the build and
// the check did for nodes, the file's nodes. It answers CheckTypes' errors,
// and false when fa was not built by a project build that kept it.
//
// What the program reduces over every file's bodies is not redone:
// CheckAppRoots, CheckImplImports and FinalizeCoherence, and an entry's
// iteration and concurrency checks, read the rebuilt bodies and have to run
// again, and so does MarkTailCalls on nodes.
func (fa *FileAnalysis) rebuildBodies(nodes []ast.Node) ([]TypeError, bool) {
	if !fa.walkBodiesAgain(nodes) {
		return nil, false
	}
	return CheckTypes(fa, nodes), true
}

// CheckDeferredBodies walks and checks the bodies of fa, a stdlib module
// built from its interface (BuildStdDeclarations), once nodes, the
// module's nodes as that build answered them, hold the module's bodies
// again (GraftBodies), with tests, the module's test declarations: what
// Sweep B-bodies, the unused checks and CheckTypes did for the module in a
// build from source. The tests go after the module's own declarations and
// before the impls synthesis appended to them, where a build from source
// has a module's tests when they follow its declarations, as every std
// module's do; the walk makes the module's scopes and the check its
// diagnostics in that order. It answers the nodes it checked, the module's
// own diagnostics, as std.Load gathers them before the checks over every
// module, and false when fa was not built that way.
func (fa *FileAnalysis) CheckDeferredBodies(nodes []ast.Node, tests []*ast.TestDecl) ([]ast.Node, []TypeError, bool) {
	_, end := ownNodeBounds(fa, nodes, false, 0)
	checked := make([]ast.Node, 0, len(nodes)+len(tests))
	checked = append(checked, nodes[:end]...)
	for _, td := range tests {
		checked = append(checked, td)
	}
	checked = append(checked, nodes[end:]...)
	if !fa.walkBodies(checked, false) {
		return nil, nil, false
	}
	errs := slices.Clone(fa.TypeErrors)
	return checked, append(errs, CheckTypes(fa, checked)...), true
}

// walkBodiesAgain is rebuildBodies up to CheckTypes: it throws the body part
// away, walks the bodies, runs the unused checks and types what the bodies
// declare. It answers false when fa was not kept.
func (fa *FileAnalysis) walkBodiesAgain(nodes []ast.Node) bool {
	return fa.walkBodies(nodes, true)
}

// walkBodies is walkBodiesAgain, which starts the module scope's symbols
// again from the declarations' when resetSymbols is set. A stdlib module's
// bodies bind no name in its module scope, which every build in the process
// reads, so its deferred walk leaves the symbols as they are.
func (fa *FileAnalysis) walkBodies(nodes []ast.Node, resetSymbols bool) bool {
	k := fa.keptDecls()
	if k == nil {
		return false
	}
	fa.FileBodies = FileBodies{
		References:        maps.Clone(k.references),
		Definitions:       maps.Clone(k.definitions),
		PunnedFieldLabels: maps.Clone(k.punned),
		ImplManifest:      cloneManifest(k.manifest),
		ImportedModules:   slices.Clone(k.imported),
		TypeErrors:        slices.Clone(k.errors),
		BlockImportScopes: maps.Clone(k.blockImports),
		TypeExprTypes:     maps.Clone(k.typeExprs),
		PatternTypes:      maps.Clone(k.patternTypes),
		generation:        bodyGenerations.Add(1),
	}
	if resetSymbols {
		fa.ModuleScope.Symbols = maps.Clone(k.symbols)
	}
	fa.ModuleScope.Children = fa.ModuleScope.Children[:k.scopes]
	b := k.builder
	b.blockImports = maps.Clone(k.builderBlockImports)
	b.fileScope = fa.ModuleScope
	b.buildModuleBodies(nodes, fa.ModuleScope)
	fa.TypeErrors = append(fa.TypeErrors, checkUnused(fa, nodes)...)
	for _, r := range k.typeRefs {
		fa.References[r.pos] = r.sym
	}
	for _, t := range k.typed {
		if sym := fa.Definitions[t.pos]; sym != nil && sym.Name == t.name && sym.Kind == t.kind {
			sym.Type = t.typ
		}
	}
	fa.TypeErrors = append(fa.TypeErrors, k.typeErrors...)
	fa.TypeErrors = append(fa.TypeErrors, buildBodyTypes(fa, k.types, nodes)...)
	return true
}

// recordPlaceholder records id, a bare `todo` that names no binding, as the
// placeholder (TodoPlaceholders).
func (fb *FileBodies) recordTodoPlaceholder(id *ast.Ident) {
	if fb.TodoPlaceholders == nil {
		fb.TodoPlaceholders = map[*ast.Ident]*ast.Todo{}
	}
	if _, done := fb.TodoPlaceholders[id]; done {
		return
	}
	fb.TodoPlaceholders[id] = &ast.Todo{SpanCarrier: id.SpanCarrier, Line: id.Line, Col: id.Col}
}

// AsTodo is the placeholder n is when n is a bare `todo` that names no
// binding (TodoPlaceholders), and n otherwise. A nil analysis answers n.
func (fa *FileAnalysis) AsTodo(n ast.Node) ast.Node {
	if fa == nil || fa.TodoPlaceholders == nil {
		return n
	}
	if id, ok := n.(*ast.Ident); ok {
		if td := fa.TodoPlaceholders[id]; td != nil {
			return td
		}
	}
	return n
}
