package analysis

import (
	"fmt"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/parser"
	"maps"
	"regexp"
	"slices"
	"sort"
	"strconv"
	"strings"
)

// checker walks function bodies and validates type consistency.
type checker struct {
	// probingLiteral is set while argSolving checks a literal argument
	// once to learn its type (widenedForLiteral), so a literal inside it
	// is not probed again.
	probingLiteral bool
	// displayUses is each value rendered by Display checked so far, an
	// interpolation hole or the error a typed literal's or a `must`'s failure
	// shows, whose rendering recordDisplays records once the file's
	// variables are closed.
	displayUses []displayUse
	// operatorUses is each operator checked so far that may go through an
	// interface (a binary operator, a prefix `~~~`), whose meaning
	// recordOperatorUses records once the file's variables are closed.
	operatorUses []ast.Node
	// helpForValue is set while boundHelp explains a value entering a
	// position of interface type, whose parts need impls of their own
	// (partMeetsInterfaceValue), rather than a bound.
	helpForValue bool
	// resourceKinds caches resourceKindOf by the type's origin and name.
	resourceKinds map[string]*resourceKind
	// unitCallbacks holds each lambda checked as a callback whose result is
	// Unit, which drops the value its body ends in (`Iter.each`).
	unitCallbacks map[*ast.Lambda]bool
	// statelessLoops holds the callback of each stateless `Iter.loop(fn ->
	// …)` (statelessLoopSlot), the one place a lambda of no parameters
	// stands where its function type takes some.
	statelessLoops map[*ast.Lambda]bool
	// positionalReported holds each struct literal whose values without
	// field names have been reported (reportPositionalStructLit).
	positionalReported map[*ast.StructLit]bool
	// patternBound holds each name a pattern binds, by its position, for
	// unwrappedOneShortHint.
	patternBound map[Pos]bool
	// orAlternatives counts the `or` patterns whose alternatives are being
	// checked. A name an alternative binds is the other alternatives' too,
	// so what one alternative proves of it does not hold of it
	// (checkAsPattern).
	orAlternatives int
	// caseLiteral is the checked literal the case being checked matches on,
	// for its patterns' errors (checkCase).
	caseLiteral *ast.TaggedString
	// methodCalls is the call each field access checked as a callee stands
	// for, so a `xs.len()` the checker rejects can name the qualified call
	// and rewrite it (methodCallConfusion).
	methodCalls map[*ast.FieldAccess]*ast.Call
	// memberships is the call each membership test checked so far stands
	// for, with the test (in.go): a mismatch names an argument of one by
	// its place in the test.
	memberships map[*ast.Call]*ast.Binary
	// elselessLinks holds the `if`s of an `else if` chain with no final
	// `else` while the chain's head checks them: each answers its branches'
	// own type, and the head decides the chain's (elseless_if.go).
	elselessLinks map[*ast.If]bool
	// elselessDropped is set while elselessLinks' chain is one whose value
	// a statement drops (elseless_if.go).
	elselessDropped bool
	// statementIf is the `if` a statement before a block's tail is, while
	// checkStmtUnexpected checks it: its value is dropped (elseless_if.go).
	statementIf *ast.If
	// callHoles holds the open arguments (`&1`) of the partial captures
	// checked so far (markCallHoles).
	callHoles map[*ast.Placeholder]bool
	// funcHoles holds the `&N`s of the captures being checked (captures.go),
	// each with the type the function's parameter has there, nil when
	// nothing gave it one.
	funcHoles map[*ast.PlaceholderParam]Type
	// captures is the captures being checked, innermost last; a lambda's
	// body starts with none (captures do not nest).
	captures []*ast.Capture
	// partialHoles is the type each `&N` of the partial capture whose call
	// is partialCall takes from the function type its position expects
	// (checkPartialCapture), or nil.
	partialCall  *ast.Call
	partialHoles map[int]Type
	// fileNodes is the file's top-level nodes, and strays each `&N` among
	// them outside a capture (strayPlaceholders).
	fileNodes []ast.Node
	strays    map[*ast.PlaceholderParam]*strayPlaceholder
	// strayExprs holds each expression an `&N` outside a capture was
	// reported in (strayTyped).
	strayExprs map[ast.Node]bool
	// exprStack is the expressions checkNode and checkNodeExpecting are
	// inside, innermost last, by which a diagnostic finds the call an
	// argument stands in (captures.go).
	exprStack []ast.Node
	// refusals holds the constructions of opaque types refused while their
	// forms are still being checked, innermost last (refused_form.go).
	refusals []refusedForm
	// checkedSlots holds the `Html` literal slot expressions already checked
	// with their types (checkHtmlLiteral), so checking the slot's call
	// does not check its argument a second time.
	checkedSlots map[ast.Node]Type
	// htmlSlotTags holds each `Html` literal slot expression with the tag
	// its literal is written with (checkHtmlLiteral), so a demand its
	// value makes is the template slot's (argSite).
	htmlSlotTags map[ast.Node]string
	// discardsReported holds the `_`s read as values that an error at
	// another `_` of the same call already covers (checkDiscardRead).
	discardsReported map[*ast.Ident]bool
	fa               *FileAnalysis
	reg              *TypeRegistry
	// blockMethodIfaces maps each FuncDef item of a file-local interface-impl
	// block (`impl Iface for T { fn m … }`) to the interface name(s) it
	// impl. Built once up front by indexFileImplBlocks so dispatch
	// resolution (implMethodIfacesFor) recognizes a block method's owning
	// interface in SINGLE-FILE analysis (LSP, BuildFileWithStdlib), where the
	// project-wide Program().ImplIndex index isn't populated for the file's own
	// impls. Block items don't carry the interface on the FuncDef directly,
	// so the checker indexes them here.
	blockMethodIfaces map[*ast.FuncDef][]string
	errors            []TypeError
	pipeLambdaParams  []pipeLambdaParam      // parameters of earlier bare-bodied `then` stages of the pipelines being checked; see pipe_then_stage.go
	litLambdaParams   map[*ast.Lambda][]Type // parameter types a collection literal's other elements give a lambda in it; see lit_lambda_params.go
	returnTy          Type                   // expected return type of current function boundary
	iterBreakTy       Type                   // expected type of `break v` in the current iter-callback lambda
	iterStateless     bool                   // the current iter callback is a stateless `Iter.loop(fn -> …)`: its state, every `break` and its result are Unit
	calleeNode        ast.Node               // the callee checkCallee is checking, which a struct-shaped variant may be; see rejectVariantValue
	qualifierNode     ast.Node               // the object of the field access being checked, which a type name may be; see rejectTypeNameValue
	funcRefNode       ast.Node               // the name checkNodeExpecting is instantiating against an expected function type; see generic_func_ref.go
	fnTypeParams      map[string]*TypeParam_ // outer function's type params, accessible to lambda annotations
	selfTypeName      string                 // receiver type's base name while checking an impl-block body, so bare same-owner calls can resolve to the receiver type's functions. Empty outside an impl block.
	implBlock         *ast.ImplBlock         // the impl block whose items are being checked; nil outside one. checkSelfRecursion reads it for the block's own functions.
	recursion         *fileRecursion         // the file's functions for the unconditional-recursion rule, reported once the file is checked
	currentInterface  string                 // interface whose default body is currently being checked, so bare sibling calls resolve inside defaults.
	// defaultSelf is the interface's `self` while one of its default bodies is
	// checked, and nil otherwise; a conformance the body demands of it must be
	// one the function's `where self` provides (default_self_bound.go).
	defaultSelf   *TypeParam_
	defaultSelfFn string // the default function defaultSelf belongs to
	// selfDemandSubjects are the expressions an interface-qualified call
	// passes, so a `self` demand it raises points at the value.
	selfDemandSubjects []ast.Node
	currentFnName      string // function body currently being checked.
	// currentFnDecl is the DECLARATION NODE of the body currently being
	// checked, or nil outside one. Beside currentFnName rather than derived
	// from it, because a name is not an identity: a nested `fn helper` beside a
	// module-level `fn helper` is a different function, and two impl blocks may
	// declare one method name. Read by the inferred-bound recorder, whose key
	// has to be that identity, and by rejectKeyWithoutEquality, which reports
	// a collection type once per body.
	currentFnDecl *ast.FuncDef
	// unannotatedBinding is the binding with no annotation whose value is
	// being checked, or nil: what an annotation help names
	// (annotation_help.go).
	unannotatedBinding *ast.Binding
	// annotationTrial is set while annotation_help.go checks a value
	// against a type it would suggest, so the trial suggests nothing.
	annotationTrial bool
	// aliases are the type aliases the file can name, and aliasesDone
	// says they were gathered (visibleAliases).
	// modules are the names of the modules it imports whole, in name
	// order, gathered with them.
	aliases     []aliasCandidate
	modules     []string
	aliasesDone bool
	// keyWithoutEqualityReported holds the Set and Map types
	// rejectKeyWithoutEquality has reported, per body, with the error's
	// index in errors (equality_domain.go).
	keyWithoutEqualityReported map[keyWithoutEqualityReport]int
	// boundsCheckedByCall is set while a type-qualified call of a function
	// an impl block writes records its demand (recordTypeQualifiedImplDemand):
	// the block's bounds are the callee's, which the call's own bound check
	// reports, so a demand they make of a type with no equality is not
	// reported a second time (recordConformanceRecording).
	boundsCheckedByCall bool
	// ownTypeOnces is this file's owner-level `once` bindings, private ones
	// included, by receiver base name then binding name. Built on first use
	// by fileTypeOnceSymbol. An owner symbol's Members holds only the public
	// ones, because Members is what other files see.
	ownTypeOnces map[string]map[string]*Symbol
	// instEdges are the instantiations generic bodies and generic type
	// declarations make, checked for polymorphic recursion at the end
	// (instantiation_cycle.go). typeDeclsWalked holds each type
	// declaration whose parts' edges are added, by its first type
	// parameter, and typeInstSteps counts the types those walks visit.
	instEdges       []instEdge
	typeDeclsWalked map[*TypeParam_]bool
	typeInstSteps   int
	// undetermined is the generic calls whose type arguments are checked
	// for being determined once every body is checked, and
	// undeterminedReported the bound values a binding error already called
	// not determined (undetermined.go).
	undetermined         []undeterminedCall
	undeterminedReported []ast.Node
	// unwrapped is each `must` and `try` whose value is checked for a
	// determined type once every body is checked (undetermined.go).
	unwrapped []unwrappedValue
	// calledFuncs is each function type a call made of an open variable
	// (solveCalledTypeVar), with the variables it holds: one of them still
	// open leaves the type argument the function solved undetermined.
	calledFuncs map[*FuncType][]*TypeVar
	// undeterminedPatterns is the pattern bindings whose names are checked
	// for a determined type once every body is checked.
	undeterminedPatterns []undeterminedPattern
	// narrowed is the type each name holds where the checker is: in an arm
	// that matched it against an embedded variant (narrowing.go), or where
	// a check proved a subtype of it (subtype_narrowing.go).
	narrowed map[*Symbol]Type
	// ranges is the range of each numeric expression the checker
	// computed one for, and symRanges what each binding's value proves
	// where the checker is: the range of the value it was bound to, or
	// what a check narrowed it to, or that a collection it was bound to
	// holds something (ranges.go).
	ranges    map[ast.Node]famRange
	symRanges map[*Symbol]famRange
	// callbackElems is each callback a std Iter function calls with its
	// source's elements, with that source (element_ranges.go).
	callbackElems map[ast.Node]callbackElem
	// nestedFuncs are the `fn`s declared inside a body (checkNestedFunc):
	// function values of their scope (classifyCallee).
	nestedFuncs map[*ast.FuncDef]bool
	// recordedCalls are the calls this check recorded (recordCall), which
	// settleCallees classifies.
	recordedCalls []ast.Node
	// selectedImplBlocks are, by the position of a call's method name, the
	// impl blocks recordSelectedImpl chose that inherit the function the
	// call names, which no DispatchImpl records (classifyCallee).
	selectedImplBlocks map[Pos]*ast.ImplBlock
	typeVarID          int // counter for generating fresh type variables
	// vars is every inference variable this checker made, in order, and
	// openBounds each interface bound checked against a type that still
	// held one; closeOpenVariables closes the variables left unsolved
	// against them (closed_vars.go). closing is set while it does.
	vars       []*TypeVar
	openBounds []openBound
	closing    bool
	// ruleWitness is set while recordSubtypeRuleCheck types a generic
	// subtype's `option_from` at its bounds' interfaces, a witness that
	// stands for every implementor and is never run, so the rule for an
	// interface type at a bound (checkExistentialBound) does not hold it.
	ruleWitness       bool
	fileTypeSymbols   map[string]*Symbol   // file-local type definitions (struct/enum/type/typealias/interface) by name; populated by checkVisibilityConsistency for the visibility check, bypassing the variant-shadowed scope
	fileEnumDecls     map[string][]*Symbol // every enum this file declares, block-local ones included, by name; built on first use by enumDeclSymbol
	fileStructDecls   map[string][]*Symbol // every struct this file declares, block-local ones included, by name; built on first use by structDeclSymbol
	attachedTestScope *Scope               // declaration-associated fallback scope while checking an attached test body
	// tryBoundary describes the innermost enclosing fn, lambda or capture
	// for purposes of `try` (and `return`) unwinding. Push/pop in checkFunc,
	// and in enterFunctionBoundary for a lambda or a capture, which is
	// "lambda"; read in checkTryOp when registering
	// the SymbolTryOp hover marker. Empty when not inside any function
	// body (top-level expressions don't legally contain `try`).
	tryBoundary string
	// subtestsRow is the `subtests` statement whose body is being checked,
	// and nil inside any boundary within it (enterBoundaryExits). A failed
	// assertion there ends the row, so it has no boundary of its own to
	// check, and `return`, `break`, `continue` and `try` have nothing to
	// leave (subtests.go).
	subtestsRow *ast.Subtests
	// subtestsRowAsserts is set when an assertion is checked directly in the
	// body of subtestsRow, one whose failure ends the row (checkSubtests).
	subtestsRowAsserts bool
	// setupBoundary is the tryBoundary of the `group` setup being
	// checked, or "", so a statement written directly in it can be told
	// apart from one in a lambda or fn inside it.
	setupBoundary string
	// exitless is the innermost enclosing expression no function encloses (a
	// `once` initializer, a parameter or field default) while one is being
	// checked, and nil inside any boundary within it. An early exit checked
	// while it is set is an error (exitless.go).
	exitless *exitlessSite
	// testBoundaryOverride lets attached tests reuse the ordinary test-checking
	// path while presenting a declaration-oriented boundary in assertion hovers.
	testBoundaryOverride string
	// tryUnwinds accumulates one entry per `try` site within the innermost
	// `try` boundary that INFERS its own result type — a `concurrent` block, a
	// lambda or a capture. Pushed/restored by checkBoundaryBody, appended by
	// unwrapTryResult (and by the two assertion sites, whose failure is a
	// propagating Err of its own), consumed by resolveBoundaryErr to check the
	// boundary's result and bind its error side.
	//
	// It carries the operand's FLAVOR and not only its error type, because
	// spec §11's boundary rule has three clauses and two of them are about the
	// flavor: a `try` on an `Option` contributes no error type at all, so an
	// error-type-only accumulator cannot see an `Option` propagating out of a
	// boundary that produces neither an `Option` nor anything else.
	//
	// nil outside such a boundary, and that is load-bearing rather than
	// incidental: a function's `try` sites are pinned by its DECLARED return
	// type, so they neither accumulate nor need resolving — checkTryBoundary
	// checks them against the declaration instead, and reads exactly this
	// field to tell the two regimes apart. checkFunc therefore drops the
	// pointer for the duration of a body (a nested `fn` inside a lambda must
	// not feed the LAMBDA's accumulator).
	tryUnwinds *[]tryUnwind
	// returnUnwinds collects explicit return values for an inferred boundary.
	// Nested functions and boundaries isolate their exits from this accumulator.
	returnUnwinds *[]boundaryReturn
	// expectedAt / expectedEnum track the in-flight expected type for
	// dot-leading variant resolution (`.Red`, `.Obj{...}`). Set by
	// checkNodeExpecting whenever a non-nil expected is pushed in; defer-
	// restored to nest naturally. expectedAt is the raw expected type;
	// expectedEnum is a cached *EnumType view (nil when expectedAt isn't
	// an enum). The pair lets the dot-leading diagnostics distinguish:
	//   - both nil → "no determinable enum type at this position"
	//   - expectedAt set, expectedEnum nil → "resolves only to enum variants,
	//     but the expected type at this position is <NonEnumType>"
	//   - expectedEnum set → resolve against its variants
	// The fields persist through nested checkNode recursion, which is how
	// propagation through transparent constructs (case/if arms, blocks,
	// generic-fn args with returns unified to the outer expected) works
	// automatically. For the same reason the fields may hold an outer
	// expression's type while an inner one is checked with none, so only
	// dot-leading variant resolution reads them: a literal that takes type
	// arguments from where it stands is handed its own position's type
	// (checkBracketLit, checkMapLitAt, checkStructLit,
	// checkStructLitAgainstStruct, checkTaggedString).
	expectedAt   Type
	expectedEnum *EnumType
	// firstLitElem is the bare variant being checked as an element of a
	// collection literal with no expected type and no typed element before
	// it (checkLitElem), whose error says to qualify it.
	firstLitElem *ast.DotVariant
	// inFirstLitElem is true while the first element of such a literal is
	// checked, and false inside a later one: a bare variant refused in it
	// is the one to qualify, and the hint says so.
	inFirstLitElem bool
	// unresolvedVariants counts the bare variants refused for want of an
	// enum (reportUnresolvedVariant), and quietVariants, while above zero,
	// keeps those refusals from being reported: checkLitElem sets it for
	// the elements after one that had one.
	unresolvedVariants int
	quietVariants      int
	// currentValues is what each bare `..` checked so far stands for,
	// recorded by the update that owns its position (current_value.go).
	currentValues map[*ast.CurrentValue]currentAt
	// wholeAtUpdate is the plain brace literals written at a field or key
	// of an update, whose errors suggest `..` (wholeValueHint).
	wholeAtUpdate map[*ast.StructLit]bool
	// structUpdatePatches is the literal patches of `Struct.update` calls
	// (markStructUpdatePatch).
	structUpdatePatches map[*ast.StructLit]bool
	// updatePaths is the name path of the value each struct update
	// updates, when it has one (`ada`, `ada.address`), and currentPaths
	// the path each bare `..` stands for: the redundant spread check
	// (checkRedundantSpread, current_value.go).
	updatePaths  map[*ast.StructLit]namePath
	currentPaths map[*ast.CurrentValue]namePath
}

// enumsForVariant names every enum in scope that declares the variant, in
// the order enumsDeclaringVariant gives, or the enum of a variant imported
// on its own (`import std::json.Json.{Obj}`) when no enum in scope declares
// it. It feeds the "use 'Shape.Circle'" hints when a bare variant is
// refused, so a hint never depends on map order: two enums that share a
// variant name are both named.
func (c *checker) enumsForVariant(variant string) []string {
	if c.fa == nil || c.fa.ModuleScope == nil {
		return nil
	}
	var names []string
	for _, sym := range enumsDeclaringVariant(c.fa.ModuleScope, variant) {
		names = append(names, sym.Name)
	}
	if len(names) > 0 {
		return names
	}
	// A variant imported on its own: the local binding resolves to the
	// variant, whose type names its enum.
	if local := c.fa.ModuleScope.Lookup(variant); local != nil {
		real := local
		for real.Resolved != nil {
			real = real.Resolved
		}
		if real.Kind == SymbolEnumVariant {
			if name := enumNameFromVariantType(real.Type); name != "" {
				return []string{name}
			}
		}
	}
	return nil
}

// qualifyVariantHint is the tail of a "must be qualified" error for a bare
// variant: "; use 'A.Origin'" when one enum declares it, and "; 'Origin' is
// a variant of both 'A' and 'B', so use 'A.Origin' or 'B.Origin'" when
// several do. spelled follows each qualified name (`{...}` for a struct
// variant). fallback is the enum named when none in scope declares it.
func (c *checker) qualifyVariantHint(variant, spelled, fallback string) string {
	enums := c.enumsForVariant(variant)
	if len(enums) == 0 && fallback != "" {
		enums = []string{fallback}
	}
	// A struct variant's literal is its qualified name: `A.Origin{...}`.
	sigil := ""
	switch len(enums) {
	case 0:
		return ""
	case 1:
		return "; use '" + sigil + enums[0] + "." + variant + spelled + "'"
	}
	owners := make([]string, len(enums))
	uses := make([]string, len(enums))
	for i, e := range enums {
		owners[i] = "'" + e + "'"
		uses[i] = "'" + sigil + e + "." + variant + spelled + "'"
	}

	both := ""
	if len(enums) == 2 {
		both = "both "
	}
	return "; '" + variant + "' is a variant of " + both + joinWords(owners, "and") + ", so use " + joinWords(uses, "or")
}

// joinWords joins items as prose: "a", "a and b", "a, b and c".
func joinWords(items []string, conj string) string {
	switch len(items) {
	case 0:
		return ""
	case 1:
		return items[0]
	}
	return strings.Join(items[:len(items)-1], ", ") + " " + conj + " " + items[len(items)-1]
}

// enumNameFromVariantType pulls the enclosing enum's name out of a
// variant symbol's Type. For data-carrying variants the Type is a
// FuncType returning the EnumType; for bare variants it's the EnumType
// directly. Returns "" if the type doesn't fit either shape (defensive
// — every variant the type-builder produces matches one of the two).
func enumNameFromVariantType(t Type) string {
	switch tt := t.(type) {
	case *EnumType:
		return tt.Name
	case *FuncType:
		if et, ok := tt.Return.(*EnumType); ok {
			return et.Name
		}
	}
	return ""
}

// enumDeclaringVariant returns the first enum enumsDeclaringVariant gives
// (one declared in this file before an imported one), or nil.
func enumDeclaringVariant(scope *Scope, variant string) *Symbol {
	if enums := enumsDeclaringVariant(scope, variant); len(enums) > 0 {
		return enums[0]
	}
	return nil
}

// enumsDeclaringVariant returns every enum in scope whose members include
// variant, each once: the enums this file declares, in declaration order,
// then the imported ones (a binding whose Resolved chain ends at the enum),
// ordered by declaring file and then position. The scope's symbols are a
// map, so the order is imposed here; a caller that picks one, or names
// them all, answers the same on every run.
func enumsDeclaringVariant(scope *Scope, variant string) []*Symbol {
	var local, imported []*Symbol
	seen := map[*Symbol]bool{}
	for _, sym := range scope.Symbols {
		real := sym
		for real.Resolved != nil {
			real = real.Resolved
		}
		if real.Kind != SymbolEnum || real.Members == nil || seen[real] {
			continue
		}
		if _, ok := real.Members[variant]; !ok {
			continue
		}
		seen[real] = true
		if sym.Resolved == nil {
			local = append(local, real)
		} else {
			imported = append(imported, real)
		}
	}
	byDeclaration := func(syms []*Symbol) {
		sort.Slice(syms, func(i, j int) bool {
			a, b := syms[i], syms[j]
			if a.SourceFile != b.SourceFile {
				return a.SourceFile < b.SourceFile
			}
			if a.Pos.File != b.Pos.File {
				return a.Pos.File < b.Pos.File
			}
			if a.Pos.Line != b.Pos.Line {
				return a.Pos.Line < b.Pos.Line
			}
			if a.Pos.Col != b.Pos.Col {
				return a.Pos.Col < b.Pos.Col
			}
			return a.Name < b.Name
		})
	}
	byDeclaration(local)
	byDeclaration(imported)
	return append(local, imported...)
}

// findOwningEnumSymForVariant returns the (resolved) SymbolEnum that
// owns the variant named `variant`, or nil when no enum in scope claims it.
// A name an import binds to a variant (`import a.Json.{Obj}`) is owned by
// the enum whose Members hold that very symbol, found by identity in the
// scope chain: an enum that only shares the variant's name, or only shares
// the owner's name (another file's `Json`, imported as it is or under an
// alias), is a different enum. When the owner is bound nowhere in scope the
// answer is nil, and the callers compute the payload from the variant
// symbol itself. Any other name is owned by the first enum
// enumsDeclaringVariant gives, else, for a variant the file binds without
// an import, by the enum holding it in an outer scope. It returns the real
// `*Symbol`, which resolveVariantPrefix hands to variantPayloadFromSymbol.
func (c *checker) findOwningEnumSymForVariant(variant string) *Symbol {
	if c.fa == nil || c.fa.ModuleScope == nil {
		return nil
	}
	var bound *Symbol
	local := c.fa.ModuleScope.Lookup(variant)
	if local != nil {
		bound = local
		for bound.Resolved != nil {
			bound = bound.Resolved
		}
		if bound.Kind != SymbolEnumVariant {
			bound = nil
		}
	}
	if bound != nil && symbolCameFromImport(local) {
		return enumHoldingVariant(c.fa.ModuleScope, variant, bound)
	}
	if sym := enumDeclaringVariant(c.fa.ModuleScope, variant); sym != nil {
		return sym
	}
	if bound != nil {
		return enumHoldingVariant(c.fa.ModuleScope, variant, bound)
	}
	return nil
}

// enumHoldingVariant returns the enum visible from scope whose member named
// variant is the symbol v, or nil. Membership is by identity, so the answer
// does not depend on the order the scopes' maps yield their symbols.
func enumHoldingVariant(scope *Scope, variant string, v *Symbol) *Symbol {
	for s := scope; s != nil; s = s.Parent {
		for _, sym := range s.Symbols {
			cand := sym
			for cand.Resolved != nil {
				cand = cand.Resolved
			}
			if cand.Kind != SymbolEnum || cand.Members == nil {
				continue
			}
			m := cand.Members[variant]
			for m != nil && m.Resolved != nil {
				m = m.Resolved
			}
			if m == v {
				return cand
			}
		}
	}
	return nil
}

// lookupEnumSymByName resolves a name in the file's scope chain and
// returns the underlying SymbolEnum if any (following Resolved
// indirection). Returns nil for non-enum lookups or absent names.
// Centralizes the lookup-then-chase pattern used by
// findOwningEnumSymForVariant's fast path.
func (c *checker) lookupEnumSymByName(name string) *Symbol {
	sym := c.fa.ModuleScope.Lookup(name)
	if sym == nil {
		return nil
	}
	real := sym
	for real.Resolved != nil {
		real = real.Resolved
	}
	if real.Kind != SymbolEnum {
		return nil
	}
	return real
}

// resolveVariantPrefix takes a TypeExpr written at a literal-attach prefix
// position (e.g. the `Obj` in `Obj{"k" => v}`, the `Arr` in `Arr[1, 2, 3]`)
// and decides whether it names an enum variant. Returns the variant's
// enclosing EnumType, the variant's payload type (after substitution of any
// enum type-args attached to the prefix), and the variant's bare name.
// Returns (nil, nil, "") when the prefix does NOT resolve to a variant —
// callers fall back to their existing distinct-type / nominal-struct routing.
//
// Accepts both the bare (`Obj`) and qualified (`Json.Obj`) spellings:
//
//   - Bare: resolved by findOwningEnumSymForVariant, which walks
//     same-file enums plus imported enums (whose Resolved chains to
//     the real `SymbolEnum`) plus drill-through-imported variants.
//   - Qualified: looks up the enclosing enum directly by its module
//     segment; the variant lives in that enum's Members.
//
// This entry point keeps bare-prefix resolution permissive for ALL three
// sources (same-file, imported-enum, drill-through-imported). It is the
// PATTERN-position resolver — at a pattern site the scrutinee's type
// uniquely identifies the enum, so the bare prefix has no ambiguity
// hazard (callers also verify `pet.Name == scrutinee.Name`). Value-position
// callers (construction sites in checkListLit / checkMapLit) use the
// stricter resolveVariantPrefixInValuePos instead, which rejects bare
// prefixes for same-file and imported-enum variants — requiring
// `EnumName.Variant` qualification so the resolution is unambiguous and
// uniform with the existing call-form rule in checkTypeIdent.
func (c *checker) resolveVariantPrefix(typeExpr ast.TypeExpr) (et *EnumType, payload Type, variantName string) {
	if typeExpr == nil || c.fa == nil || c.fa.ModuleScope == nil {
		return nil, nil, ""
	}
	switch t := typeExpr.(type) {
	case *ast.SimpleType:
		if enumSym := c.findOwningEnumSymForVariant(t.Name); enumSym != nil {
			return variantPayloadFromSymbol(enumSym, t.Name)
		}
		// Drill-through fallback: a name like `Obj` may resolve directly
		// to a SymbolEnumVariant brought in by
		// `import std::json.Json.{Obj}`, where the enclosing enum's
		// *Symbol isn't in scope under any name. Compute the payload
		// straight from the variant symbol.
		if local := c.fa.ModuleScope.Lookup(t.Name); local != nil {
			real := local
			for real.Resolved != nil {
				real = real.Resolved
			}
			if real.Kind == SymbolEnumVariant {
				// The variant's declared name, not the alias an import
				// gave it (`import shapes.Bag.{Items as I}`).
				return payloadFromVariantSymbol(real, real.Name)
			}
		}
		return nil, nil, ""
	case *ast.QualifiedType:
		enumSym := c.fa.ModuleScope.Lookup(t.Module)
		if enumSym == nil {
			// A MODULE-QUALIFIED ENUM HEAD — `shapes.Bag.Items[1, 2]`, where
			// the qualifier is `shapes.Bag`. Module scope binds the module
			// (`shapes`) and the dotted-name imports (`telemetry.Probe.Reading`),
			// but never `module.Enum`, so the lookup above finds nothing. The
			// TYPE REGISTRY does hold it — `fn take(x: shapes.Bag)` resolves
			// through exactly that key — and it is where checkStructLit's
			// qualified-head branch already looks for the brace spelling.
			//
			// STRICTLY ADDITIVE: it runs only where this arm had already
			// returned "not a variant", so no resolution that worked before
			// takes a different route now.
			if et, isEnum := c.reg.Lookup(t.Module).(*EnumType); isEnum && et != nil {
				if sm, ok := t.Member.(*ast.SimpleType); ok {
					if vd := variantDefNamed(et, sm.Name); vd != nil {
						payload := vd.DataType
						if payload != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
							subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
							for j, def := range et.TypeParamDefs {
								subs[def] = et.TypeArgs[j]
							}
							payload = Substitute(payload, subs)
						}
						return et, payload, sm.Name
					}
				}
			}
			return nil, nil, ""
		}
		real := enumSym
		if real.Resolved != nil {
			real = real.Resolved
		}
		if real.Kind != SymbolEnum {
			return nil, nil, ""
		}
		memberName := ""
		if sm, ok := t.Member.(*ast.SimpleType); ok {
			memberName = sm.Name
		}
		if memberName == "" {
			return nil, nil, ""
		}
		return variantPayloadFromSymbol(enumSym, memberName)
	}
	return nil, nil, ""
}

// resolveVariantPrefixOrDot dispatches between the regular
// scope-based variant resolution (resolveVariantPrefix) and the
// dot-leading form which resolves against a known scrutinee enum.
// Used by ListPattern / MapPattern in pattern position, where the
// scrutinee's enum (et) is already known from the case head's type.
// Returns the same triple as resolveVariantPrefix; for DotVariantType,
// the returned EnumType is et (the scrutinee's enum) when the variant
// is found, else nil.
func (c *checker) resolveVariantPrefixOrDot(typeExpr ast.TypeExpr, et *EnumType) (*EnumType, Type, string) {
	if dvt, ok := typeExpr.(*ast.DotVariantType); ok {
		if et == nil {
			return nil, nil, ""
		}
		for i := range et.Variants {
			if et.Variants[i].Name == dvt.Name {
				vd := &et.Variants[i]
				// Stash the resolved enum on the node, mirroring the
				// expression-position path so any downstream consumers
				// (the IR builder, debug printers) see a populated value.
				dvt.ResolvedEnum = et.Name
				c.recordDotVariantReference(dvt.Name, dvt.Line, dvt.Col, et)
				payload := vd.DataType
				if payload != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
					subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
					for j, def := range et.TypeParamDefs {
						subs[def] = et.TypeArgs[j]
					}
					payload = Substitute(payload, subs)
				}
				return et, payload, dvt.Name
			}
		}
		return nil, nil, ""
	}
	return c.resolveVariantPrefix(typeExpr)
}

// resolveVariantPrefixInValuePos is the value-position counterpart to
// resolveVariantPrefix. Used by checkListLit / checkMapLit when the
// literal-attach prefix appears at a CONSTRUCTION site (`obj = Obj{...}`,
// `xs = Arr[...]`), rather than a pattern position.
//
// The rule mirrors checkTypeIdent's existing call-form rule (which
// already rejects bare same-file variant construction with a "must be
// qualified" diagnostic): bare prefixes are accepted ONLY when the
// variant is reachable in module scope directly as a SymbolEnumVariant
// AND that symbol arrived via a drill-through import (its `Resolved`
// chain ends at the real variant in another file). Same-file variants
// and bare prefixes that resolve only through an imported *enum*'s
// Members table (e.g. `import std::json.{Json}` then bare `Obj`)
// are rejected with a clear diagnostic.
//
// Qualified prefixes (`Json.Obj`) defer to resolveVariantPrefix.
//
// Returns (et, payload, name, true) on success. On rejection, emits a
// TypeError and returns (..., false). When the prefix doesn't resolve
// to a variant at all (so the caller's distinct-type fallback should
// fire), returns (nil, nil, "", true) — no error, just "not a variant."
func (c *checker) resolveVariantPrefixInValuePos(typeExpr ast.TypeExpr, line, col int) (et *EnumType, payload Type, variantName string, ok bool) {
	if typeExpr == nil || c.fa == nil || c.fa.ModuleScope == nil {
		return nil, nil, "", true
	}
	switch t := typeExpr.(type) {
	case *ast.SimpleType:
		// Drill-through-imported (and prelude — Some / None / Ok / Err /
		// True / False arrive here): bare lookup returns a Symbol whose
		// Resolved chain ends at a SymbolEnumVariant. ACCEPT.
		if local := c.fa.ModuleScope.Lookup(t.Name); local != nil {
			real := local
			for real.Resolved != nil {
				real = real.Resolved
			}
			if real.Kind == SymbolEnumVariant {
				// If the local lookup *itself* is the same-file variant
				// definition (Resolved == nil, no import chain), it's a
				// bare same-file construction — REJECT, just like
				// checkTypeIdent's call-form rule. The drill-through
				// path requires the chain to have at least one hop.
				if local.Resolved == nil {
					enumName := enumNameFromVariantType(local.Type)
					c.emitBareVariantValuePosError(t.Name, enumName, line, col)
					return nil, nil, "", false
				}
				return drillThroughResultOK(payloadFromVariantSymbol(real, t.Name))
			}
		}
		// Not drill-through-imported. If `findOwningEnumSymForVariant`
		// can match a same-file or imported enum's Members map, the
		// bare prefix is a value-position bare variant reference —
		// REJECT with the same diagnostic. The hint names the enum so
		// the user can grab the right qualified form.
		if enumSym := c.findOwningEnumSymForVariant(t.Name); enumSym != nil {
			enumName := ""
			real := enumSym
			if real.Resolved != nil {
				real = real.Resolved
			}
			enumName = real.Name
			c.emitBareVariantValuePosError(t.Name, enumName, line, col)
			return nil, nil, "", false
		}
		// Not a variant at all — caller's distinct-type fallback fires.
		return nil, nil, "", true
	case *ast.QualifiedType:
		et, payload, vname := c.resolveVariantPrefix(typeExpr)
		return et, payload, vname, true
	case *ast.DotVariantType:
		// Dot-leading literal-attach form (`.Obj{"k" => v}`, `.Arr[1,2,3]`,
		// `.Rect{w: 4.0, h: 3.0}`). Resolves against c.expectedEnum staged
		// by checkNodeExpecting. Diagnostics mirror checkDotVariant's so the
		// user sees the same message whether they wrote a bare `.Variant`
		// or a literal-attach `.Variant{...}`.
		if c.stagedEnum() == nil {
			c.reportUnresolvedVariant(c.dotVariantNoEnumError(t.Name, t.Line, t.Col), t.Name, nil)
			return nil, nil, "", false
		}
		et := c.stagedEnum()
		for i := range et.Variants {
			if et.Variants[i].Name == t.Name {
				vd := &et.Variants[i]
				// Stash the resolved enum on the node so the IR builder can
				// construct the right variant.
				t.ResolvedEnum = et.Name
				c.recordDotVariantReference(t.Name, t.Line, t.Col, et)
				dataType := vd.DataType
				if dataType != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
					subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
					for j, def := range et.TypeParamDefs {
						subs[def] = et.TypeArgs[j]
					}
					dataType = Substitute(dataType, subs)
				}
				return et, dataType, t.Name, true
			}
		}
		c.errors = append(c.errors, TypeError{
			Line:    t.Line,
			Col:     t.Col,
			Message: "no variant '" + t.Name + "' on enum " + et.Name,
		}.WithHint(didYouMean(t.Name, variantNames(et))))
		return nil, nil, "", false
	}
	return nil, nil, "", true
}

// drillThroughResultOK adapts variantPayloadFromSymbol /
// payloadFromVariantSymbol's three-value return into the four-value
// shape of resolveVariantPrefixInValuePos, marking the drill-through
// accepted path as a non-erroring success.
func drillThroughResultOK(et *EnumType, payload Type, vname string) (*EnumType, Type, string, bool) {
	return et, payload, vname, true
}

// isPreludeBareVariant reports whether a bare-prefix variant name is
// one of the prelude exports (Ok/Err/Some/None/True/False) and so
// remains usable as a bare prefix at expression and pattern positions.
// Per the dot-leading variant resolution design doc, these stay bare
// via the prelude's scope export — they aren't resolved by the
// variant-resolution rule and the post-migration bare-prefix
// rejection skips them.
func isPreludeBareVariant(name string) bool {
	switch name {
	case "Ok", "Err", "Some", "None", "True", "False":
		return true
	}
	return false
}

// allowsBareVariantPattern reports whether a SimpleType enum pattern may use
// its bare name. Same-file variants and variants reachable only through an
// imported enum still use `.Variant` / `Enum.Variant`; a drill-through
// selective import (`import std::comparable.Ordering.{Equal}`) creates a real
// local binding, so the bare pattern is explicit and accepted.
func (c *checker) allowsBareVariantPattern(name string, pos Pos) bool {
	return bareVariantPatternAllowed(c.fa, name, pos)
}

func bareVariantPatternAllowed(fa *FileAnalysis, name string, pos Pos) bool {
	if isPreludeBareVariant(name) {
		return true
	}
	if fa == nil {
		return false
	}
	if pos != (Pos{}) {
		if sym := fa.References[pos]; isImportedVariantSymbol(sym) {
			return true
		}
	}
	if fa.ModuleScope != nil {
		if sym := fa.ModuleScope.Lookup(name); isImportedVariantSymbol(sym) {
			return true
		}
	}
	return false
}

// bareVariantPatternMessage is the error for a variant of enumName written
// bare in a pattern where allowsBareVariantPattern refuses it.
func bareVariantPatternMessage(variant, enumName string) string {
	return fmt.Sprintf("bare variant '%s' in pattern position; use '.%s' (or '%s.%s')", variant, variant, enumName, variant)
}

func isImportedVariantSymbol(sym *Symbol) bool {
	if sym == nil || sym.Resolved == nil {
		return false
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Kind == SymbolEnumVariant
}

// recordDotVariantReference makes a dot-leading variant site reachable
// by the LSP's hover, go-to-definition, references and rename — without
// this, `.Red` is a pure expression to the analyzer and the LSP has
// nothing to look up at the position. Mirrors what the symbol-binder does
// for `EnumName.Variant` and `Variant` at parse-derived positions.
//
// The enum is found by the declaration et came from, not by its name in
// this file's scope: a `.Variant` resolves against the expected type, and
// that type's name need not be in scope at all (`Iter.sort(xs,
// .Descending)` never names `Direction`; a block-local enum is not in the
// module scope), or may name a different declaration there.
//
// Position note: `n.Col` is the column of the leading `.`. The variant
// name's first character is one column further; that's where the user's
// cursor lands when they hover the identifier, so the reference is keyed
// there.
func (c *checker) recordDotVariantReference(variantName string, line, col int, et *EnumType) {
	if c.fa == nil || et == nil || c.fa.References == nil {
		return
	}
	enumSym := c.enumDeclSymbol(et)
	if enumSym == nil {
		return
	}
	variantSym, ok := enumSym.Members[variantName]
	if !ok {
		return
	}
	c.fa.References[Pos{Line: line, Col: col + 1}] = variantSym
}

// enumDeclSymbol answers the declaring symbol of et's enum. The candidates
// are the symbol et's name binds in this file's scope, every enum this file
// declares (block-local ones included), and every enum of the reachable
// program (ProjectImplIndex.EnumDecls). The first that declared et wins:
// et is its type, or an instantiation of it, which shares its type
// parameters. Failing that, a single candidate with et's nominal identity
// (declaring file, name) answers.
func (c *checker) enumDeclSymbol(et *EnumType) *Symbol {
	var candidates []*Symbol
	if c.fa.ModuleScope != nil {
		if sym := c.fa.ModuleScope.Lookup(et.Name); sym != nil {
			for sym.Resolved != nil {
				sym = sym.Resolved
			}
			candidates = append(candidates, sym)
		}
	}
	if c.fileEnumDecls == nil {
		c.fileEnumDecls = map[string][]*Symbol{}
		for _, sym := range c.fa.Definitions {
			if sym != nil && sym.Kind == SymbolEnum {
				c.fileEnumDecls[sym.Name] = append(c.fileEnumDecls[sym.Name], sym)
			}
		}
	}
	candidates = append(candidates, c.fileEnumDecls[et.Name]...)
	if c.fa.Program().ImplIndex != nil {
		candidates = append(candidates, c.fa.Program().ImplIndex.EnumDecls[et.Name]...)
	}
	var nominal *Symbol
	ambiguous := false
	for _, sym := range candidates {
		decl, ok := sym.Type.(*EnumType)
		if sym.Kind != SymbolEnum || !ok || decl.Name != et.Name {
			continue
		}
		if decl == et || len(decl.TypeParamDefs) > 0 && len(et.TypeParamDefs) == len(decl.TypeParamDefs) && decl.TypeParamDefs[0] == et.TypeParamDefs[0] {
			return sym
		}
		if decl.Origin == et.Origin && et.Origin != "" {
			ambiguous = ambiguous || nominal != nil && nominal != sym
			nominal = sym
		}
	}
	if ambiguous {
		return nil
	}
	return nominal
}

// structDeclSymbol answers the declaring symbol of st's struct, as
// enumDeclSymbol answers an enum's. The candidates are the symbol st's name
// binds in this file's scope and every struct this file declares,
// block-local ones included. The first that declared st wins: st is its
// type, or an instantiation of it, which shares its type parameters. Two
// blocks may each declare a struct of the same name, so the name alone
// does not say which. Failing that, the symbol the name binds in the
// file's scope answers, or else the one struct of that name the file
// declares.
func (c *checker) structDeclSymbol(st *StructType) *Symbol {
	scoped := lookupSymbolDeep(c.fa.ModuleScope, st.Name)
	for scoped != nil && scoped.Resolved != nil {
		scoped = scoped.Resolved
	}
	if c.fileStructDecls == nil {
		c.fileStructDecls = map[string][]*Symbol{}
		for _, sym := range c.fa.Definitions {
			if sym != nil && sym.Kind == SymbolStruct {
				c.fileStructDecls[sym.Name] = append(c.fileStructDecls[sym.Name], sym)
			}
		}
	}
	declared := c.fileStructDecls[st.Name]
	for _, sym := range append([]*Symbol{scoped}, declared...) {
		if sym == nil {
			continue
		}
		decl, ok := sym.Type.(*StructType)
		if sym.Kind != SymbolStruct || !ok {
			continue
		}
		if decl == st || len(decl.TypeParamDefs) > 0 && len(st.TypeParamDefs) == len(decl.TypeParamDefs) && decl.TypeParamDefs[0] == st.TypeParamDefs[0] {
			return sym
		}
	}
	if scoped != nil {
		return scoped
	}
	if len(declared) == 1 {
		return declared[0]
	}
	return nil
}

// dotVariantNoEnumMessage formats the diagnostic for a `.Variant` that
// can't resolve because no expected enum is determinable at its
// position. Distinguishes between two cases for a more actionable
// message: "no expected type at all" (the binding/site has no anchor)
// vs "expected type isn't an enum" (the analyzer DID determine a type,
// but it's not an enum so dot-leading can't apply).
func dotVariantNoEnumMessage(variantName string, expectedAt Type) string {
	if expectedAt == nil {
		return "." + variantName + " requires a determinable enum type at this position; annotate the binding or qualify the variant"
	}
	return "." + variantName + " resolves only to enum variants, but the expected type at this position is " + expectedAt.String()
}

// stagedEnum is the enum a dot-leading variant resolves against: the one
// checkNodeExpecting staged, or the expected type itself when it is an
// inference variable solved to an enum since (`[[], [Color.Red], [.Green]]`,
// whose element type `[]` left open until `[Color.Red]` solved it). So a
// variant is never refused because its expected type "is" the enum it
// names.
func (c *checker) stagedEnum() *EnumType {
	if c.expectedEnum != nil {
		return c.expectedEnum
	}
	et, _ := resolveTypeVar(c.expectedAt).(*EnumType)
	return et
}

// reportUnresolvedVariant reports e, the refusal of a dot-leading variant
// named name that no enum resolves (dv when it is a `.Variant` expression).
//
// A refusal because nothing at the position determines a type (no expected
// type, or one still open) is counted (unresolvedVariants), and is not
// reported while an earlier element of the literal it is in had one
// (quietVariants): those later ones resolve once the first is qualified. A
// variant refused that way in a literal's first element gets the hint to
// qualify it, since the later elements take the enum it names. A refusal
// against a type that is not an enum is its own error, and always reported.
func (c *checker) reportUnresolvedVariant(e TypeError, name string, dv *ast.DotVariant) {
	if c.expectedAt == nil || c.expectedTypeIsOpen() {
		c.unresolvedVariants++
		if c.quietVariants > 0 {
			return
		}
		switch {
		case dv != nil && c.firstLitElem == dv:
			e = e.WithHint("qualify the first element of the literal, and the bare variants after it take its enum")
		case c.inFirstLitElem && c.expectedAt == nil:
			written := "this variant"
			if enums := c.enumsForVariant(name); len(enums) == 1 {
				written = "`" + enums[0] + "." + name + "`"
			}
			e = e.WithHint("qualify " + written + " in the literal's first element, and the bare variants at its place in the later elements take its enum")
		}
	}
	c.errors = append(c.errors, e)
}

// dotVariantNoEnumError is the error for a `.Variant` at line and col that no
// expected enum resolves. A position whose expected type is still open, a
// type parameter of the function being called that nothing has solved
// (`Option.to_result(.SyntaxError)`, whose E only a later use could fix) or
// an inference variable, determines no enum. The message says so rather
// than naming that parameter, which is not a type the program wrote, and
// the hint names the qualified variant when one enum in scope declares it.
func (c *checker) dotVariantNoEnumError(variantName string, line, col int) TypeError {
	if !c.expectedTypeIsOpen() {
		return TypeError{Line: line, Col: col, Message: dotVariantNoEnumMessage(variantName, c.expectedAt)}
	}
	e := TypeError{Line: line, Col: col,
		Message: "." + variantName + " cannot be resolved here: nothing at this position determines its enum"}
	enums := c.enumsForVariant(variantName)
	if len(enums) == 0 {
		enums = []string{"Enum"}
	}
	uses := make([]string, len(enums))
	for i, e := range enums {
		uses[i] = "`" + e + "." + variantName + "`"
	}
	return e.WithHint("qualify the variant with its enum: " + joinWords(uses, "or"))
}

// expectedTypeIsOpen reports whether the expected type staged for a
// dot-leading variant is a type nothing has determined yet: an unsolved
// inference variable, or a type parameter that is not one of the enclosing
// function's own.
func (c *checker) expectedTypeIsOpen() bool {
	switch t := resolveTypeVar(c.expectedAt).(type) {
	case *TypeVar:
		return true
	case *TypeParam_:
		return c.fnTypeParams[t.Name_] != t
	}
	return false
}

// openElemType reports whether an expected element type has a part nothing
// at this position determines: an inference variable, or a type parameter
// that is not one of the enclosing function's own. The enclosing function's
// `T` is a type like any other inside its body, so `List<Crumb<T>>` there
// pushes `Crumb<T>` into a literal's elements as `List<Crumb<Int>>` would.
func (c *checker) openElemType(ty Type) bool {
	if containsTypeVar(ty) {
		return true
	}
	if !ContainsTypeParam(ty) {
		return false
	}
	own := make(map[*TypeParam_]Type, len(c.fnTypeParams))
	for _, tp := range c.fnTypeParams {
		own[tp] = TypeInt
	}
	return ContainsTypeParam(Substitute(ty, own))
}

func enumHasVariant(et *EnumType, name string) bool {
	for _, v := range et.Variants {
		if v.Name == name {
			return true
		}
	}
	return false
}

// checkDotVariant resolves a dot-leading variant expression (`.Red`,
// `.Circle(1.0)` via Call.Func, or bare `.None`) against the in-flight
// expected enum staged on c.expectedEnum. Three outcomes:
//
//   - c.expectedEnum is nil → "no determinable enum type" diagnostic,
//     covers both "no expected type at all" and "expected type isn't
//     an enum" (checkNodeExpecting only stages when expected is enum).
//   - c.expectedEnum's Variants has the named variant → return either
//     the enum type (no-payload variant) or a FuncType (data-carrying
//     variant) so a wrapping Call site validates args naturally.
//   - c.expectedEnum is set but no such variant → "no variant 'X' on
//     enum E" diagnostic.
//
// Mirrors the resolution path qualified prefixes use (resolveVariantPrefix)
// minus the lookup-by-EnumName step; here the enum identity comes from
// the staged expected, not from the AST.
func (c *checker) checkDotVariant(n *ast.DotVariant) Type {
	if c.stagedEnum() == nil {
		e := c.dotVariantNoEnumError(n.Name, n.Line, n.Col)
		// `f: (Float) -> Shape = .Circle`: a dot-leading variant is never a
		// function value, since only an expected enum resolves it. The
		// qualified name is.
		if ft, isFunc := resolveTypeVar(c.expectedAt).(*FuncType); isFunc {
			if et, isEnum := resolveTypeVar(ft.Return).(*EnumType); isEnum && enumHasVariant(et, n.Name) {
				e = e.WithHint(fmt.Sprintf("a constructor as a function value is written qualified, `%s.%s`", et.Name, n.Name))
			}
		}
		c.reportUnresolvedVariant(e, n.Name, n)
		return nil
	}
	et := c.stagedEnum()
	for i := range et.Variants {
		if et.Variants[i].Name == n.Name {
			vd := &et.Variants[i]
			// Stash the resolved enum on the node so the IR builder can
			// construct the right variant without re-running the
			// expected-type derivation.
			n.ResolvedEnum = et.Name
			c.recordDotVariantReference(n.Name, n.Line, n.Col, et)
			c.refuseOpaqueVariant(n.Line, n.Col, et, n.Name)
			// Substitute generic type parameters into the variant's payload
			// shape if the enum is instantiated (TypeArgs set).
			dataType := vd.DataType
			if dataType != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
				subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
				for j, def := range et.TypeParamDefs {
					subs[def] = et.TypeArgs[j]
				}
				dataType = Substitute(dataType, subs)
			}
			// Data-carrying variant: return a FuncType so an enclosing
			// Call validates its args against the payload. No-payload
			// variant: return the enum type directly (the bare `.None`
			// form).
			if !variantIsValue(vd, dataType) {
				ft := &FuncType{Params: []Type{dataType}, Return: et}
				// A generic enum's constructor records its instantiation at
				// the call site, as the written `Enum.Variant(x)` does after
				// solving it, so hover shows `Full(Int): Slot<Int>`.
				if len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) &&
					!c.containsForeignTypeParam(dataType) && !c.containsForeignTypeParam(et) {
					c.attachCallType(n, ft)
				}
				return ft
			}
			return et
		}
	}
	c.errors = append(c.errors, TypeError{
		Line:    n.Line,
		Col:     n.Col,
		Message: "no variant '" + n.Name + "' on enum " + et.Name,
	}.WithHint(didYouMean(n.Name, variantNames(et))))
	return nil
}

// emitBareVariantValuePosError records the standard "bare variant
// must be qualified" diagnostic for value-position literal-attach
// sites. Mirrors checkTypeIdent's wording so the error reads the
// same whether the user wrote `Obj{...}` (flat) or `Pos(1, 2)`
// (call-form).
func (c *checker) emitBareVariantValuePosError(variant, enumName string, line, col int) {
	hint := c.qualifyVariantHint(variant, "", enumName)
	c.errors = append(c.errors, TypeError{
		Line:    line,
		Col:     col,
		Message: "variant '" + variant + "' must be qualified through its enum" + hint,
	})
}

// variantPayloadFromSymbol pulls a variant's payload type from an enum
// Symbol's Members map. The variant's recorded Type is a FuncType
// `(Payload) -> EnumType` for data-carrying variants; bare-variant symbols
// (no payload) instead carry the EnumType directly as Type — return a nil
// payload in that case so the caller can flag the literal-attach as a shape
// error.
func variantPayloadFromSymbol(enumSym *Symbol, variantName string) (*EnumType, Type, string) {
	real := enumSym
	if real.Resolved != nil {
		real = real.Resolved
	}
	if real.Kind != SymbolEnum || real.Members == nil {
		return nil, nil, ""
	}
	vsym, ok := real.Members[variantName]
	if !ok {
		return nil, nil, ""
	}
	rv := vsym
	if rv.Resolved != nil {
		rv = rv.Resolved
	}
	if rv.Kind != SymbolEnumVariant {
		return nil, nil, ""
	}
	var et *EnumType
	if e, ok := real.Type.(*EnumType); ok {
		et = e
	}
	if ft, ok := rv.Type.(*FuncType); ok && len(ft.Params) == 1 {
		// Substitute the enum's type params with its current type-args so
		// generic variants (e.g. `Some Option<T>`) resolve their payload
		// against the concrete element type when the analyzer knows it.
		payload := ft.Params[0]
		if et != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
			subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
			for i, def := range et.TypeParamDefs {
				subs[def] = et.TypeArgs[i]
			}
			payload = Substitute(payload, subs)
		}
		return et, payload, variantName
	}
	// Bare variant (no payload). Returning a nil payload signals the
	// caller that literal-attach on this variant is a shape error.
	return et, nil, variantName
}

// payloadFromVariantSymbol is the drill-through-fallback companion to
// variantPayloadFromSymbol: it works directly from a SymbolEnumVariant
// (already chased through Resolved) when the enclosing enum's *Symbol
// isn't reachable in scope. This happens for drill-through imports
// such as `import std::json.Json.{Obj}` without `self` — `Obj`
// resolves but the parent `Json` *Symbol does not appear under
// any local name. The variant's recorded Type carries the
// `(Payload) -> EnumType` shape we need; no need to round-trip through
// the parent enum's Members map.
//
// Type-parameter substitution is intentionally skipped — drill-through
// variant imports today don't surface concrete TypeArgs at the import
// site (they share the enum's TypeParamDefs by reference but TypeArgs
// remains empty). Generic variants like `Some Option<T>` reached via
// drill-through fall through here with the payload type unchanged from
// its TypeParam_ form; downstream unification fills it in at the use
// site. If concrete TypeArgs ever land on drill-through variant symbols
// the substitution logic from variantPayloadFromSymbol can be lifted
// here verbatim.
func payloadFromVariantSymbol(vsym *Symbol, variantName string) (*EnumType, Type, string) {
	if vsym == nil || vsym.Kind != SymbolEnumVariant {
		return nil, nil, ""
	}
	switch t := vsym.Type.(type) {
	case *FuncType:
		if len(t.Params) != 1 {
			return nil, nil, ""
		}
		et, _ := t.Return.(*EnumType)
		return et, t.Params[0], variantName
	case *EnumType:
		// Bare variant (no payload). Nil payload signals literal-attach
		// on this variant is a shape error, same as variantPayloadFromSymbol.
		return t, nil, variantName
	}
	return nil, nil, ""
}

func (c *checker) freshTypeVar() *TypeVar {
	c.typeVarID++
	v := &TypeVar{ID: c.typeVarID}
	c.vars = append(c.vars, v)
	return v
}

// implsContext returns the interface-impl tables the unifier should consult:
// the file's own impls, then the program's. The program-level table
// (Program().ImplIndex.Impls, built by buildProjectImplIndex over filesByKey)
// covers every file the program reaches: cache write-through plus the eager
// stdlibFAs fold in buildProjectWithCache ensure every reachable stdlib FA
// lands in filesByKey. Program().unindexedImpls covers the files the index
// does not fold: modules a function body's import loaded after it was built,
// and the user modules a single-file analysis loaded.
//
// Single-file paths (BuildFileWithStdlib — LSP raw-document analysis, many
// analyzer-side tests) leave Program().ImplIndex nil unless a stdlib index is
// attached; cross-file stdlib conformances on those paths are deferred to
// runtime dispatch.
// Every table is paired with the SAME project-wide interface-origin index:
// the file's own impls are a subset of the program's, so the tables are keyed
// in one space and a per-file origins map would be a second name for
// identical contents. A path that leaves Program().ImplIndex nil pairs them
// with a nil index and behaves exactly as it did before interfaces had an
// identity — see interface_identity.go.
func (c *checker) implsContext() []ImplTables {
	return c.fa.implsContext()
}

// implsContext is the file's impl tables in lookup order: the file's own,
// then the project's (the standard library's included).
func (fa *FileAnalysis) implsContext() []ImplTables {
	tables := make([]ImplTables, 0, 3)
	if fa == nil {
		return tables
	}
	p := fa.Program()
	if fa.Impls != nil {
		tables = append(tables, implTablesFor(fa.Impls, p.ImplIndex, p.unindexed()))
	}
	if p.ImplIndex != nil {
		tables = append(tables, implTablesFor(p.ImplIndex.Impls, p.ImplIndex, p.unindexed()))
	}
	if p.unindexedImpls != nil {
		tables = append(tables, implTablesFor(p.unindexedImpls, p.ImplIndex, p.unindexed()))
	}
	return tables
}

// recPos builds a Recording.Pos for the current checker, populating
// File from the file's FilePath when it's known. Used by every
// recording site that converts a (line, col) pair from an AST node
// into a Recording's Pos; centralizing keeps the FilePath broadcast
// out of every call site and makes "unknown file path" (single-file
// BuildFileWithStdlib path) a single nil-check away.
func (c *checker) recPos(line, col int) Pos {
	file := ""
	if c != nil && c.fa != nil {
		file = c.fa.FilePath
	}
	return Pos{File: file, Line: line, Col: col}
}

// site is the demand site of the kind kind at (line, col): the Recording a
// check of an interface at a type is made with, which every demand it
// records starts from. A site that names more (an argument's parameter, a
// typed literal's slot, a call, a typed literal) is argSite's, slotSite's,
// callSiteOf's or literalSite's.
func (c *checker) site(line, col int, kind RecordingKind) Recording {
	return Recording{Pos: c.recPos(line, col), Kind: kind}
}

// argSite is the demand site of arg, at (line, col), an argument of the
// call n that fills the parameter at slot (0-based): that parameter, by its
// name, of the function as the call writes it. The argument of a slot's
// call in an `Html` template's expansion is the template's slot
// (htmlSlotTags), which the reader wrote where the call is std's.
func (c *checker) argSite(n *ast.Call, slot int, arg ast.Node, line, col int) Recording {
	if tag, ok := c.htmlSlotTags[arg]; ok {
		return c.slotSite(tag, line, col)
	}
	rec := c.site(line, col, RecordingKindArgument)
	rec.Callee, rec.Arg = elabCalleeText(ungroupExpr(n.Func)), slot+1
	if params := c.calleeParams(n.Func); slot >= 0 && slot < len(params) {
		rec.Param = params[slot].Name
	}
	return rec
}

// slotSite is the demand site of the value at (line, col) in a slot of a
// typed literal whose tag the literal writes as tag.
func (c *checker) slotSite(tag string, line, col int) Recording {
	rec := c.site(line, col, RecordingKindTypedLiteralSlot)
	rec.Tag = tag
	return rec
}

// callSiteOf is the demand site of the call n at (line, col), which the
// call makes of the value it names its interface at: the function as the
// call writes it (`b.Show.show`, `Option.hash`).
func (c *checker) callSiteOf(n *ast.Call, line, col int) Recording {
	rec := c.site(line, col, RecordingKindCallSite)
	rec.Callee = elabCalleeText(ungroupExpr(n.Func))
	return rec
}

// literalSite is the demand site of a typed literal at (line, col), its
// tag, of the interface whose impl handles it: the literal by its tag as
// written (`Url`).
func (c *checker) literalSite(tag string, line, col int) Recording {
	rec := c.site(line, col, RecordingKindCallSite)
	rec.Tag = tag
	return rec
}

// nodeLineCol returns a best-effort (line, col) for any AST node that
// carries position fields. The Node interface only guarantees
// LineNum(); column extraction is per-node-type. Returns (0, 0) for
// nodes that don't carry positions — downstream diagnostics already
// tolerate the zero value (matches slotPosition's fallback). Used by
// recording-site callers to thread positions through helpers like
// recordInterfaceConformanceFromParam without each caller hand-coding
// a type switch.
func nodeLineCol(n ast.Node) (int, int) {
	if n == nil {
		return 0, 0
	}
	switch v := n.(type) {
	case *ast.Call:
		return v.Line, v.Col
	case *ast.CurrentValue:
		return v.Line, v.Col
	case *ast.Ident:
		return v.Line, v.Col
	case *ast.TypeIdent:
		return v.Line, v.Col
	case *ast.PatternBinding:
		return v.Line, v.Col
	case *ast.With:
		return v.Line, v.Col
	case *ast.Subtests:
		return v.Line, v.Col
	case *ast.IntLit:
		return v.Line, v.Col
	case *ast.FloatLit:
		return v.Line, v.Col
	case *ast.DecimalLit:
		return v.Line, v.Col
	case *ast.PercentLit:
		return v.Line, v.Col
	case *ast.CodepointLit:
		return v.Line, v.Col
	case *ast.StringLit:
		return v.Line, v.Col
	case *ast.Binary:
		return v.Line, v.Col
	case *ast.GroupedExpr:
		return v.Line, v.Col
	case *ast.Capture:
		return v.Line, v.Col
	case *ast.Unary:
		return v.Line, v.Col
	case *ast.Is:
		return v.Line, v.Col
	case *ast.Ascription:
		return v.Line, v.Col
	case *ast.FieldAccess:
		return v.Line, v.Col
	case *ast.StructLit:
		return v.Line, v.Col
	case *ast.ListLit:
		return v.Line, v.Col
	case *ast.MapLit:
		return v.Line, v.Col
	case *ast.TupleLit:
		return v.Line, v.Col
	case *ast.Lambda:
		return v.Line, v.Col
	case *ast.NamedArg:
		return v.Line, v.Col
	case *ast.Placeholder:
		return v.Line, v.Col
	case *ast.StringInterp:
		return v.Line, v.Col
	case *ast.TaggedString:
		return v.Line, v.Col
	case *ast.If:
		return v.Line, v.Col
	case *ast.Case:
		return v.Line, v.Col
	case *ast.Block:
		return v.Line, v.Col
	case *ast.RangeLit:
		return v.Line, v.Col
	case *ast.TryOp:
		return v.Line, v.Col
	case *ast.Unwrap:
		return nodeLineCol(v.Expr)
	case *ast.Dbg:
		return v.Line, v.Col
	case *ast.Then:
		return v.Line, v.Col
	case *ast.Tap:
		return v.Line, v.Col
	case *ast.Todo:
		return v.Line, v.Col
	case *ast.Unreachable:
		return v.Line, v.Col
	}
	return n.LineNum(), 0
}

// implTypeArgsContext returns the interface type-argument template tables the
// unifier should consult, file-local first then project-level
// (c.fa.Program().ImplIndex.ImplTypeArgSets, the union of every reachable
// FA's ImplTypeArgSets). File-local entries come first so a user-defined impl
// with the same type name as a stdlib type resolves to the user's template.
// These templates bind any generic interface's type parameters from a
// concrete receiver, Iter's element type included. Each table holds every
// impl of an interface for a type, so the unifier can choose among several
// (impl_selection.go).
func (c *checker) implTypeArgsContext() []map[string]map[string][]*ImplTypeArgs {
	return c.fa.implTypeArgsContext()
}

func (fa *FileAnalysis) implTypeArgsContext() []map[string]map[string][]*ImplTypeArgs {
	if fa == nil {
		return nil
	}
	tables := make([]map[string]map[string][]*ImplTypeArgs, 0, 2)
	if fa.ImplTypeArgSets != nil {
		tables = append(tables, fa.ImplTypeArgSets)
	}
	if idx := fa.Program().ImplIndex; idx != nil && idx.ImplTypeArgSets != nil {
		tables = append(tables, idx.ImplTypeArgSets)
	}
	return tables
}

func (c *checker) implTypeArgSetsContext() []map[string]map[string][]*ImplTypeArgs {
	return c.fa.implTypeArgsContext()
}

// unify performs a type unification using the checker's impl context. It
// returns the underlying error so callers can decide whether to emit a
// diagnostic or swallow it.
func (c *checker) unify(a, b Type, subs map[*TypeParam_]Type) error {
	return UnifyWithImpls(a, b, subs, c.implsContext(), c.implTypeArgsContext())
}

// unifyInto unifies have, a value's type, into want, the type of the position
// it flows into, admitting a function value whose type is assignable to want
// (UnifyInto). Every position with a direction uses it; unify is for joins.
func (c *checker) unifyInto(want, have Type, subs map[*TypeParam_]Type) error {
	return UnifyInto(want, have, subs, c.implsContext(), c.implTypeArgsContext(), c.fnTypeParams)
}

// newChecker answers a checker for one file: a registry of every type the
// file declares or sees, and its impl-block index.
func newChecker(fa *FileAnalysis, nodes []ast.Node) *checker {
	reg := NewTypeRegistry()
	reg.suggest = fa.scopeNames(true)

	// Register user-defined types so the checker can look them up.
	for _, node := range nodes {
		switch n := node.(type) {
		case *ast.StructDef:
			if sym := fa.ModuleScope.Lookup(n.Name); sym != nil && sym.Type != nil {
				reg.Register(n.Name, sym.Type)
			}
		case *ast.EnumDef:
			if sym := fa.ModuleScope.Lookup(n.Name); sym != nil && sym.Type != nil {
				reg.Register(n.Name, sym.Type)
			}
		case *ast.TypeDef:
			if sym := fa.ModuleScope.Lookup(n.Name); sym != nil && sym.Type != nil {
				reg.Register(n.Name, sym.Type)
			}
		case *ast.TypeAlias:
			if sym := fa.ModuleScope.Lookup(n.Name); sym != nil && sym.Type != nil {
				reg.Register(n.Name, sym.Type)
			}
		case *ast.InterfaceDef:
			if sym := fa.ModuleScope.Lookup(n.Name); sym != nil && sym.Type != nil {
				reg.Register(n.Name, sym.Type)
			}
		}
	}

	// Register imported types and primitives types (walk all visible scopes).
	// A re-exported type is an import of an import, so the chain is followed
	// to the declaration, as BuildTypes does.
	for _, sym := range fa.ModuleScope.AllVisible() {
		real := sym
		for real.Resolved != nil && real.Resolved != real {
			real = real.Resolved
		}
		if real.Type != nil && (real.Kind == SymbolStruct || real.Kind == SymbolEnum || real.Kind == SymbolType || real.Kind == SymbolTypeAlias || real.Kind == SymbolInterface) {
			if reg.Lookup(sym.Name) == nil {
				reg.Register(sym.Name, real.Type)
			}
		}
	}
	// Register module-qualified type names so e.g. `dynamic.Dynamic`
	// resolves through ResolveTypeExpr after a bare `import std::dynamic`.
	// Mirrors the same call in BuildTypes — both passes build their own
	// registry, so both must register the qualified-name keys for type
	// resolution to succeed in both passes. See the helper's doc-comment
	// for the symmetry rationale with destructured-import lookups.
	registerModuleQualifiedTypes(reg, fa.ModuleScope, nil)

	c := &checker{fa: fa, reg: reg, fileNodes: nodes}
	c.indexFileImplBlocks(nodes)
	return c
}

// refreshReceiverMembers gives each reference the builder copied from a
// member of an imported type that member's type. The builder walked this
// file before the declaring file's types were built when both were checked
// afresh, and after when the declaring file's analysis was kept, so the
// copy's own type says only which happened. Every file's types are built
// before any file is checked.
func refreshReceiverMembers(fa *FileAnalysis) {
	for proxy, member := range fa.receiverMembers {
		proxy.Type = member.Type
	}
}

// CheckTypes walks all function bodies and validates type consistency. It
// checks nothing of a file whose build its packages stopped (buildStopped).
func CheckTypes(fa *FileAnalysis, nodes []ast.Node) []TypeError {
	if buildStopped(fa) {
		return nil
	}
	noteBodyCheck(fa)
	// Every unannotated `once` of the program gets its type before the first
	// file is checked (OnceTable).
	fa.Program().Onces.infer()
	refreshReceiverMembers(fa)
	c := newChecker(fa, nodes)
	c.checkIntersections(nodes)
	c.checkBodyTypesOverSubtypes(nodes)

	for _, node := range nodes {
		c.checkAttachedTests(node)
		switch n := node.(type) {
		case *ast.FuncDef:
			if e := phraseExpansionOf(n); e != nil {
				if !c.checkPhrase(n, e) {
					c.checkExpansionBody(n)
				}
				continue
			}
			c.checkFunc(n)
			c.checkMainParams(n)
			c.checkMainReturn(n)
			c.checkExport(n)
		case *ast.ExternFunc:
			c.checkExternFunc(n)
		case *ast.OnceBinding:
			if e := nounExpansionOf(n); e != nil {
				if !c.checkNoun(n, e) {
					c.checkOnce(n)
				}
				continue
			}
			if e := embedExpansionOf(n); e != nil {
				if !c.checkEmbed(n, e) {
					c.checkOnce(n)
				}
				continue
			}
			c.checkOnce(n)
		case *ast.ImportStmt:
			c.checkImportVisibility(n)
		case *ast.ImportBlock:
			for _, entry := range n.Entries {
				c.checkImportVisibility(entry)
			}
		case *ast.ImplBlock:
			if synthesizedForRefusedDecl(c.fa, n) {
				continue
			}
			c.checkImplBlock(n)
		case *ast.ImplConformance:
			if n.Options != nil {
				c.checkNode(n.Options)
			}
		case *ast.TestDecl:
			c.checkTestDecl(n)
		case *ast.With:
			c.addError(n.Line, n.Col, "a `with` statement belongs in a block, such as a function body: it replaces the field until that block ends")
		case *ast.Binding, *ast.PatternDestructure, *ast.PatternBinding,
			*ast.ExprStmt, *ast.Assertion, *ast.Defer, *ast.Return:
			c.fileLevelStatement(n)
		case *ast.StructDef:
			c.checkStructDefFieldDefaults(n)
			c.recordTypeInstantiations(n)
		case *ast.EnumDef:
			c.checkEnumDefFieldDefaults(n)
			c.recordTypeInstantiations(n)
		case *ast.TypeDef:
			c.checkSubtypeParents(n)
			c.recordSubtypeRuleCheck(n)
			c.recordTypeInstantiations(n)
		case *ast.InterfaceDef:
			c.checkInterfaceDefaults(n)
		case *ast.KeywordDecl:
			c.errors = append(c.errors, c.unexpandedKeywordError(n))
		case *ast.EmbedDecl:
			// ExpandDeclarations expands every `embed`; one that reaches the
			// checker is a defect of the path that prepared its file.
			c.addError(n.Line, n.Col, "this `embed` declaration was not expanded, a defect in Nomi")
		}
	}

	c.checkUnreachableCode(nodes)
	c.errors = append(c.errors, c.recursion.report()...)
	c.checkFileCatalogs(nodes)
	c.rejectValueAssertions(nodes)
	c.checkRepeatedKeys(nodes)
	c.checkVisibilityConsistency(nodes)
	c.checkQualifiedTypeVisibility(nodes)
	c.checkNamingConventions(nodes)
	c.checkImportsAtTop(nodes)
	c.checkInstantiationCycles()
	c.checkUndeterminedPatternBindings()
	c.checkUndeterminedTypeArgs()
	c.refuseOpenSubtypeLiterals()
	c.closeOpenVariables()
	c.checkValueNames()
	c.settleCallDefaults()
	// Before the callees settle: a callee's Ref is the reference that
	// carries the interface instance (Symbol.CallInterface).
	// The universal Debug of each type a body declares, checked where its
	// block is (checkBlockDebug), has its calls recorded with the file's.
	bodies := append(slices.Clone(nodes), blockDebugImpls(c.fa, nodes)...)
	c.recordCallInterfaces(bodies)
	c.settleCallees()
	c.refuseProvidedConversionCalls()
	c.recordDisplays()
	c.recordOperatorUses()
	c.recordCoercions(bodies)
	// The application-field roots and the file's boot errors are reported
	// by CheckAppRoots, once the program's files are checked.
	if c.stdFile() {
		c.errors = append(c.errors, stdMissingImpls(c.fa)...)
	}

	c.repointSynthDiagnostics(bodies)
	return slices.DeleteFunc(c.errors, c.atPathError)
}

// fileLevelStatement reports a statement written at file level. A file holds
// declarations, and the only value it binds is a `once` (spec §6 *Bindings*); code runs
// inside a function. The parser accepts statements at file level because the
// REPL reads its inputs as files, so the rule is the checker's.
func (c *checker) fileLevelStatement(n ast.Node) {
	err := errAt(n, "")
	switch t := n.(type) {
	case *ast.Binding:
		err.Message = "a binding cannot be written at file level: a file binds a value only with `once`"
		if t.Name == "_" {
			err.Hints = []string{"move it into a function, such as `fn main`"}
		} else {
			err.Hints = []string{fmt.Sprintf(
				"write `once %s = ...` for a value the file computes once, or move the binding into a function", t.Name)}
		}
	case *ast.ExprStmt:
		err.Message = "an expression cannot be written at file level: a file holds declarations, and code runs inside a function"
		err.Hints = []string{"move it into a function, such as `fn main`"}
	case *ast.Assertion, *ast.Defer, *ast.Return:
		err.Message = "this statement cannot be written at file level: a file holds declarations, and code runs inside a function"
		err.Hints = []string{"move it into a function, such as `fn main`"}
	default:
		err.Message = "a destructuring binding cannot be written at file level: a file binds a value only with `once`"
		err.Hints = []string{"bind each value with its own `once name = ...`, or move the binding into a function"}
	}
	c.report(err)
}

// checkMainParams rejects a top-level `fn main` that declares parameters:
// nothing calls main with arguments. A program's arguments reach it through
// its boot, as `startup.args`.
func (c *checker) checkMainParams(fn *ast.FuncDef) {
	if fn.Name != "main" || len(fn.Params) == 0 {
		return
	}
	first, last := fn.Params[0], fn.Params[len(fn.Params)-1]
	e := TypeError{Line: first.Line, Col: first.Col, Message: "`main` takes no parameters"}
	if end, ok := paramEnd(last); ok {
		e.EndLine, e.EndCol = end.EndLine, end.EndCol
	}
	e.Hints = []string{"a program reads its arguments in `fn boot(startup: Startup)` as `startup.args`, and keeps what `main` needs in the application struct"}
	c.report(e)
}

// paramEnd is the span of a parameter's last part: its default, its type
// annotation, its destructuring pattern, or its name.
func paramEnd(p ast.Param) (ast.Span, bool) {
	var parts []ast.Node
	if p.Default != nil {
		parts = append(parts, p.Default)
	}
	if p.TypeAnnotation != nil {
		parts = append(parts, p.TypeAnnotation)
	}
	if p.Destructure != nil {
		parts = append(parts, p.Destructure)
	}
	for _, n := range parts {
		if sp, ok := spanOf(n); ok {
			return sp, true
		}
	}
	if p.Line > 0 && p.Name != "" {
		return ast.Span{StartLine: p.Line, StartCol: p.Col, EndLine: p.Line, EndCol: p.Col + len(p.Name)}, true
	}
	return ast.Span{}, false
}

// mainReturnMsg rejects a `fn main` whose result a run would drop.
const mainReturnMsg = "`main` must return `Unit` or `Result<Unit, E>`"

// checkMainReturn rejects a top-level `fn main` whose declared result is
// neither Unit nor Result<Unit, E>. A run prints an `Err` and exits 1, and
// prints nothing for any other value, so `Ok("hello")` or a bare value
// returned from main would be dropped without a word.
func (c *checker) checkMainReturn(fn *ast.FuncDef) {
	if fn.Name != "main" || fn.ReturnTypeExpr == nil {
		return
	}
	sym := c.fa.Definitions[Pos{Line: fn.Line, Col: fn.Col}]
	if sym == nil || sym.Node != fn {
		return
	}
	ft, ok := sym.Type.(*FuncType)
	if !ok || ft.Return == nil {
		return
	}
	ret := resolveTypeVar(ft.Return)
	if isUnitLike(ret) {
		return
	}
	if et, ok := ret.(*EnumType); ok && isStdType(et, stdResultType) &&
		len(et.TypeArgs) == 2 && isUnitLike(et.TypeArgs[0]) {
		return
	}
	e := errAt(fn.ReturnTypeExpr, mainReturnMsg)
	e.Hints = []string{"to show a value, print it with `io.print` and return `Ok(Unit)`"}
	c.report(e)
}

// checkVisibilityConsistency walks the top-level declarations and reports
// each type a declaration's signature names that fewer files see than see
// the declaration (spec §14 *Visibility consistency*): a public
// declaration may name no internal or private type, and an internal one
// no private type. A type's level is its declaration's, whether the file
// declares it or reaches it through an import or a file's qualifier
// (writtenType, checkPublicTypeOf).
func (c *checker) checkVisibilityConsistency(nodes []ast.Node) {
	// Pre-build a name→symbol map of file-local type definitions. We
	// can't rely on fa.References for this — embedded enum variants
	// share their name with the type they embed (`embeds Secret`
	// defines a variant named Secret), and variant Define() shadows the
	// type symbol in the scope, which can cause References to point at
	// the variant rather than the type. fa.Definitions is keyed by Pos
	// so every definition survives independently.
	c.fileTypeSymbols = make(map[string]*Symbol)
	for _, sym := range c.fa.Definitions {
		// Only the type-defining symbols themselves count — not enum
		// variants (which share the embedded form's name and would
		// otherwise mask the underlying struct), not type parameters
		// (which carry SymbolType but have nil Node), and not imports
		// (which carry someone else's symbol kind but their own Node).
		// Filter on BOTH: the AST node must be one of the type-defining
		// forms AND the symbol's kind must be the matching type kind.
		var typeKind bool
		switch sym.Kind {
		case SymbolStruct, SymbolEnum, SymbolTypeAlias, SymbolInterface, SymbolType:
			typeKind = true
		}
		if !typeKind {
			continue
		}
		switch sym.Node.(type) {
		case *ast.StructDef, *ast.EnumDef, *ast.TypeDef, *ast.TypeAlias, *ast.InterfaceDef:
			// fall through
		default:
			continue
		}
		existing, exists := c.fileTypeSymbols[sym.Name]
		if !exists || (sym.Visibility == ast.Public && existing.Visibility != ast.Public) {
			c.fileTypeSymbols[sym.Name] = sym
		}
	}
	for _, node := range nodes {
		switch n := node.(type) {
		case *ast.FuncDef, *ast.ExternFunc:
			c.checkFunctionExposure(n, nil)
		case *ast.ImplBlock:
			// An inherent impl's functions and onces carry their own level;
			// an interface impl's take the interface's, whose signature the
			// interface's declaration answers for.
			if n.Interface != nil || IsSynthesizedLine(n.Line) {
				continue
			}
			owner, _, _, _ := c.writtenTypeDecl(n.Receiver)
			for _, item := range n.Items {
				c.checkMemberLevel(item, owner)
				switch it := item.(type) {
				case *ast.FuncDef, *ast.ExternFunc:
					c.checkFunctionExposure(it, owner)
				case *ast.OnceBinding:
					c.checkOnceExposure(it, owner)
				}
			}
		case *ast.StructDef:
			level := n.Visibility
			// Opaque types may have private internals — outside callers
			// can't reach the representation, so private wrapped types
			// don't leak. See §14 *Visibility consistency* relaxation.
			if c.symbolIsOpaque(n.Name) {
				continue
			}
			for _, f := range n.Fields {
				if f.TypeAnnotation == nil {
					if sym := c.fa.Definitions[Pos{Line: f.Line, Col: f.Col}]; sym != nil && sym.Kind == SymbolField {
						c.checkPublicTypeOf(sym.Type, exposure{level: level, what: "struct field"}, f.Line, f.Col)
					}
					continue
				}
				c.checkPublicTypeExpr(f.TypeAnnotation, exposure{level: level, what: "struct field"})
			}
		case *ast.EnumDef:
			level := n.Visibility
			if c.symbolIsOpaque(n.Name) {
				continue
			}
			for _, v := range n.Variants {
				c.checkPublicTypeExpr(v.EmbeddedTypeExpr, exposure{level: level, what: "enum embed"})
				c.checkPublicTypeExpr(v.DataTypeExpr, exposure{level: level, what: "enum variant data"})
				for _, f := range v.Fields {
					if f.TypeAnnotation == nil {
						if sym := c.fa.Definitions[Pos{Line: f.Line, Col: f.Col}]; sym != nil && sym.Kind == SymbolField {
							c.checkPublicTypeOf(sym.Type, exposure{level: level, what: "enum variant field"}, f.Line, f.Col)
						}
						continue
					}
					c.checkPublicTypeExpr(f.TypeAnnotation, exposure{level: level, what: "enum variant field"})
				}
			}
		case *ast.InterfaceDef:
			level := n.Visibility
			for _, m := range n.Methods {
				for _, p := range m.Params {
					c.checkPublicTypeExpr(p.TypeAnnotation, exposure{level: level, what: "interface function parameter"})
				}
				c.checkPublicTypeExpr(m.ReturnTypeExpr, exposure{level: level, what: "interface function return"})
			}
		case *ast.TypeAlias:
			level := n.Visibility
			c.checkPublicTypeExpr(n.TargetTypeExpr, exposure{level: level, what: "type alias"})
		case *ast.TypeDef:
			level := n.Visibility
			if c.symbolIsOpaque(n.Name) {
				continue
			}
			c.checkPublicTypeExpr(n.InnerTypeExpr, exposure{level: level, what: "distinct type inner"})
			for _, parent := range n.MoreParents {
				c.checkPublicTypeExpr(parent, exposure{level: level, what: "subtype parent"})
			}
		case *ast.OnceBinding:
			c.checkOnceExposure(n, nil)
		}
	}
}

// checkFunctionExposure is checkVisibilityConsistency for one function, a
// `fn` or a `host fn`, at the top of a file or in an inherent impl of
// owner: its parameters and its result, at its own level.
func (c *checker) checkFunctionExposure(fn ast.Node, owner *Symbol) {
	switch n := fn.(type) {
	case *ast.FuncDef:
		for _, p := range n.Params {
			c.checkPublicParam(p, exposure{level: n.Visibility, what: "function parameter", bare: true, owner: owner})
		}
		c.checkPublicTypeExpr(n.ReturnTypeExpr, exposure{level: n.Visibility, what: "function return", bare: true, owner: owner})
	case *ast.ExternFunc:
		for _, p := range n.Params {
			c.checkPublicParam(p, exposure{level: n.Visibility, what: "host function parameter", bare: true, owner: owner})
		}
		c.checkPublicTypeExpr(n.ReturnTypeExpr, exposure{level: n.Visibility, what: "host function return", bare: true, owner: owner})
	}
}

// checkOnceExposure is checkVisibilityConsistency for one `once`, at the
// top of a file or in an inherent impl of owner: its type, written or,
// unannotated, its value's, which another file reads as surely as a
// written one.
func (c *checker) checkOnceExposure(n *ast.OnceBinding, owner *Symbol) {
	if n.TypeAnnotation != nil {
		c.checkPublicTypeExpr(n.TypeAnnotation, exposure{level: n.Visibility, what: "once binding", owner: owner})
		return
	}
	c.checkPublicInferredType(n, exposure{level: n.Visibility, what: "once binding", owner: owner})
}

// MemberMoreVisibleThanTypeCode is the code of the error for a function or
// `once` of an inherent impl that more files see than see the type it
// belongs to. Args are the member's name, its level, the type's name and
// the type's level.
const MemberMoreVisibleThanTypeCode = "member-more-visible-than-type"

// checkMemberLevel reports item, a function or `once` of an inherent impl
// of owner, when more files see it than see owner: a public member of an
// internal or private type, an internal member of a private type. The
// member is held to its type's level whatever its signature names, so
// checkVisibilityConsistency does not report owner again where the
// member's signature names it (exposure.owner). The fix gives the member
// its type's level; the message also names the edit to the type.
func (c *checker) checkMemberLevel(item ast.Node, owner *Symbol) {
	if owner == nil {
		return
	}
	var name, keyword string
	var level ast.Visibility
	var line, col int
	switch it := item.(type) {
	case *ast.FuncDef:
		name, keyword, level, line, col = it.Name, "fn", it.Visibility, it.Line, it.Col
	case *ast.ExternFunc:
		name, keyword, level, line, col = it.Name, "host fn", it.Visibility, it.Line, it.Col
	case *ast.OnceBinding:
		name, keyword, level, line, col = it.Name, "once", it.Visibility, it.Line, it.Col
	default:
		return
	}
	if visibilityRank(level) <= visibilityRank(owner.Visibility) {
		return
	}
	decl := typeDeclKeyword(owner.Node) + " " + owner.Name
	member, typeFix := "internal", fmt.Sprintf("drop `private` from `%s`", decl)
	if level == ast.Public {
		member, typeFix = "`pub`", fmt.Sprintf("write `pub %s`", decl)
	}
	memberFix, title, text := "drop `pub`", "Drop `pub`", keyword+" "
	if owner.Visibility == ast.Private {
		written := fmt.Sprintf("private %s %s", keyword, name)
		memberFix, title, text = "write `"+written+"`", "Write `"+written+"`", "private "+keyword+" "
	}
	e := TypeError{Line: line, Col: col, EndLine: line, EndCol: col + len(name),
		Message: fmt.Sprintf("`%s` is %s, but its type `%s` is %s: %s, or %s", name, member, owner.Name, owner.Visibility, memberFix, typeFix)}.
		coded(MemberMoreVisibleThanTypeCode, name, level.String(), owner.Name, owner.Visibility.String())
	// The member's extent starts at its modifier, which stands on the line
	// of its name, so the fix writes the words before the name again.
	if sp, ok := spanOf(item); ok && sp.StartLine == line {
		e.Fix = parser.Replace(title, sp.StartLine, sp.StartCol, line, col, text)
	}
	c.report(e)
}

// typeDeclKeyword is the keyword a type's declaration n is written with,
// `opaque` included: "struct", "opaque enum", "subtype", "host type".
func typeDeclKeyword(n ast.Node) string {
	opaque := func(o bool, kw string) string {
		if o {
			return "opaque " + kw
		}
		return kw
	}
	switch d := n.(type) {
	case *ast.StructDef:
		return opaque(d.Opaque, "struct")
	case *ast.EnumDef:
		return opaque(d.Opaque, "enum")
	case *ast.TypeDef:
		if d.Subtype {
			return "subtype"
		}
		return opaque(d.Opaque, "type")
	case *ast.InterfaceDef:
		return "interface"
	case *ast.TypeAlias:
		return "typealias"
	case *ast.ExternType:
		return "host type"
	}
	return "type"
}

// symbolIsOpaque returns true if the named top-level symbol in the
// current file's module scope is exported as opaque. Used by
// checkVisibilityConsistency to skip the private-type leak check for
// opaque distinct types — outside callers can't reach the
// representation, so a private wrapped type doesn't leak.
func (c *checker) symbolIsOpaque(name string) bool {
	if c.fa == nil || c.fa.ModuleScope == nil {
		return false
	}
	sym := c.fa.ModuleScope.Lookup(name)
	if sym == nil {
		return false
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Opaque
}

// exposure is a declaration whose signature checkVisibilityConsistency
// reads: its level, and what part of it a type stands in ("struct
// field"), which the error names after the level unless bare (a
// function's parameter or return, named without it). owner is the type
// whose inherent impl declares it, which checkMemberLevel holds it to, so
// naming owner exposes nothing.
type exposure struct {
	level ast.Visibility
	what  string
	bare  bool
	owner *Symbol
}

// subject is what the error says exposes the type: "function return",
// "public struct field", "internal once binding".
func (e exposure) subject() string {
	if e.bare {
		return e.what
	}
	return e.level.String() + " " + e.what
}

// ExposesTypeCode is the code of the error for a declaration whose
// signature names a type fewer files see than see the declaration. Args
// are the type's name and its level.
const ExposesTypeCode = "exposes-type"

// exposes reports the type name at line:col, declared by decl, when fewer
// files see it than see the declaration e describes: a public declaration
// exposes an internal or private type, an internal one a private type. A
// private declaration exposes nothing, and a member its own type nothing.
func (c *checker) exposes(e exposure, decl *Symbol, name string, line, col int) {
	if visibilityRank(decl.Visibility) >= visibilityRank(e.level) || e.owner != nil && (decl == e.owner || decl.Node != nil && decl.Node == e.owner.Node) {
		return
	}
	c.report(TypeError{Line: line, Col: col,
		Message: fmt.Sprintf("%s exposes %s type %s", e.subject(), decl.Visibility, name)}.
		coded(ExposesTypeCode, name, decl.Visibility.String()))
}

// visibilityRank orders the levels by how many files see a declaration.
func visibilityRank(v ast.Visibility) int {
	switch v {
	case ast.Public:
		return 2
	case ast.Internal:
		return 1
	}
	return 0
}

// checkPublicParam is checkPublicTypeExpr for a function's parameter, whose
// type is written or comes from its default.
func (c *checker) checkPublicParam(p ast.Param, e exposure) {
	if p.TypeAnnotation != nil || p.Default == nil {
		c.checkPublicTypeExpr(p.TypeAnnotation, e)
		return
	}
	if sym := c.fa.Definitions[Pos{Line: p.Line, Col: p.Col}]; sym != nil && sym.Kind == SymbolParam && sym.Type != nil {
		c.checkPublicTypeOf(sym.Type, e, p.Line, p.Col)
	}
}

// checkPublicInferredType is checkPublicTypeOf for the inferred type of
// the unannotated `once` n, which e describes.
func (c *checker) checkPublicInferredType(n *ast.OnceBinding, e exposure) {
	if e.level == ast.Private {
		return
	}
	sym := c.fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		return
	}
	c.ensureOnceType(sym)
	c.checkPublicTypeOf(sym.Type, e, n.Line, n.Col)
}

// checkPublicTypeOf reports each type t names that the declaration e
// describes exposes (exposes), t being the type it takes at line:col from
// a value rather than from an annotation. A type's level is its
// declaration's, in this file or the one its origin names; a type
// declared inside a body is private, since no other file can name it.
func (c *checker) checkPublicTypeOf(t Type, e exposure, line, col int) {
	if e.level == ast.Private {
		return
	}
	reported := map[string]bool{}
	seen := map[Type]bool{}
	nominal := func(origin, name string) {
		if reported[name] {
			return
		}
		if IsBodyOrigin(origin) {
			reported[name] = true
			c.addError(line, col, fmt.Sprintf("%s exposes private type %s, which is declared inside a body", e.subject(), name))
			return
		}
		home := c.fa
		if origin != c.fa.Origin {
			home = c.fa.fileOfOrigin(origin)
		}
		if home == nil || home.ModuleScope == nil {
			return
		}
		top := home.ModuleScope.LookupLocal(name)
		if top == nil || top.Resolved != nil || !isTypeSymbolKind(top.Kind) {
			return
		}
		reported[name] = true
		c.exposes(e, top, name, line, col)
	}
	// The types t is built from before t itself, so a private type
	// argument is reported before the private type it is an argument of.
	var walk func(t Type)
	walk = func(t Type) {
		t = resolveTypeVar(t)
		if t == nil || seen[t] {
			return
		}
		seen[t] = true
		for _, part := range typeChildren(t) {
			walk(part)
		}
		switch t := t.(type) {
		case *StructType:
			nominal(t.Origin, t.Name)
		case *EnumType:
			nominal(t.Origin, t.Name)
		case *DistinctType:
			nominal(t.Origin, t.Name)
		case *InterfaceType:
			nominal(t.Origin, t.Name)
		}
	}
	walk(t)
}

// isTypeSymbolKind reports whether k is the kind of a symbol that
// declares a type.
func isTypeSymbolKind(k SymbolKind) bool {
	switch k {
	case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
		return true
	}
	return false
}

// checkPublicTypeExpr reports each type te, a type the declaration e
// writes, names that e exposes (exposes): te's own name, and the names in
// every type expression inside it, whatever kind of type expression holds
// them (ast.Children), so a conjunction's members, an anonymous struct's
// fields and a function type's parameters are all read.
func (c *checker) checkPublicTypeExpr(te ast.TypeExpr, e exposure) {
	if ast.IsNilNode(te) || e.level == ast.Private {
		return
	}
	if decl, name, line, col := c.writtenTypeDecl(te); decl != nil {
		c.exposes(e, decl, name, line, col)
	}
	if q, ok := te.(*ast.QualifiedType); ok {
		// A generic member's arguments can name any type; the member's
		// own name is the qualifier's file's, which writtenTypeDecl read.
		if g, ok := q.Member.(*ast.GenericType); ok {
			for _, p := range g.Params {
				c.checkPublicTypeExpr(p, e)
			}
		}
		return
	}
	ast.Children(te, func(child ast.Node) {
		if part, ok := child.(ast.TypeExpr); ok {
			c.checkPublicTypeExpr(part, e)
		}
	})
}

// writtenTypeDecl is the declaration of the type te names by its own name,
// with the name and its position: for a simple or generic type the file's
// own declaration or the one an import binds (writtenType), and for
// `other.Secret` the declaration the file `other` holds. The declaration is
// nil when the name declares no type here (a primitive, a type the prelude
// binds) and when te has no name of its own (a function type, a tuple).
func (c *checker) writtenTypeDecl(te ast.TypeExpr) (decl *Symbol, name string, line, col int) {
	switch t := te.(type) {
	case *ast.SimpleType:
		decl, name, line, col = c.writtenType(t.Name), t.Name, t.Line, t.Col
	case *ast.GenericType:
		decl, name, line, col = c.writtenType(t.Name), t.Name, t.Line, t.Col
	case *ast.QualifiedType:
		switch m := t.Member.(type) {
		case *ast.SimpleType:
			name, line, col = m.Name, m.Line, m.Col
		case *ast.GenericType:
			name, line, col = m.Name, m.Line, m.Col
		}
		if name != "" && !strings.Contains(t.Module, ".") {
			if file := c.fa.ModuleScope.Lookup(t.Module); file != nil {
				for file.Resolved != nil {
					file = file.Resolved
				}
				if file.Kind == SymbolModule && file.ModuleScope != nil {
					decl = file.ModuleScope.LookupLocal(name)
				}
			}
		}
	}
	for decl != nil && decl.Resolved != nil {
		decl = decl.Resolved
	}
	if decl != nil && !isTypeSymbolKind(decl.Kind) {
		decl = nil
	}
	return decl, name, line, col
}

// checkNamingConventions enforces spec §2 *Naming Conventions*: types and enum variants are
// PascalCase; modules, functions, struct fields, parameters, bindings, and
// constants are snake_case; type parameters are PascalCase. Whether a
// function's or a value's name may end in `?` is its type's to decide
// (predicate_names.go). Walks top-level decls. Binding-level names that
// only exist inside function bodies (let-bindings, destructure bindings,
// nested constants) are validated by the body walker, not here.
func (c *checker) checkNamingConventions(nodes []ast.Node) {
	for _, node := range nodes {
		switch n := node.(type) {
		case *ast.FuncDef:
			c.requireSnakeCase(n.Name, n.Line, n.Col, "function name")
			for _, p := range n.Params {
				c.requireSnakeCase(p.Name, p.Line, p.Col, "parameter name")
			}
			// A function's own type parameters are checked with its
			// signature, wherever it is declared (functionTypeParamErrors).
		case *ast.ExternFunc:
			c.requireSnakeCase(n.Name, n.Line, n.Col, "host function name")
			for _, p := range n.Params {
				c.requireSnakeCase(p.Name, p.Line, p.Col, "parameter name")
			}
		case *ast.StructDef:
			c.requirePascalCase(n.Name, n.Line, n.Col, "struct name")
			for _, f := range n.Fields {
				c.requireSnakeCase(f.Name, f.Line, f.Col, "struct field name")
			}
			for _, tp := range n.TypeParams {
				c.requireTypeParamName(tp.Name, tp.Line, tp.Col)
			}
		case *ast.EnumDef:
			c.requirePascalCase(n.Name, n.Line, n.Col, "enum name")
			for _, v := range n.Variants {
				if v.Kind == "embedded" {
					// Variant Name is the embedded type's name — the
					// PascalCase requirement falls on the type itself,
					// which is checked at its own declaration site.
					continue
				}
				c.requirePascalCase(v.Name, v.Line, v.Col, "enum variant name")
				for _, f := range v.Fields {
					c.requireSnakeCase(f.Name, f.Line, f.Col, "enum variant field name")
				}
			}
			for _, tp := range n.TypeParams {
				c.requireTypeParamName(tp.Name, tp.Line, tp.Col)
			}
		case *ast.InterfaceDef:
			c.requirePascalCase(n.Name, n.Line, n.Col, "interface name")
			for _, m := range n.Methods {
				c.requireSnakeCase(m.Name, m.Line, m.Col, "interface function name")
				for _, p := range m.Params {
					c.requireSnakeCase(p.Name, p.Line, p.Col, "interface function parameter name")
				}
			}
			for _, tp := range n.TypeParams {
				c.requireTypeParamName(tp.Name, tp.Line, tp.Col)
			}
		case *ast.TypeAlias:
			c.requirePascalCase(n.Name, n.Line, n.Col, "type alias name")
		case *ast.TypeDef:
			c.requirePascalCase(n.Name, n.Line, n.Col, "distinct type name")
		case *ast.OnceBinding:
			c.requireSnakeCase(n.Name, n.Line, n.Col, "once binding name")
		case *ast.ImportStmt:
			c.checkImportNaming(n)
		case *ast.ImportBlock:
			for _, entry := range n.Entries {
				c.checkImportNaming(entry)
			}
		}
	}
}

// checkImportNaming validates each path segment, imported name, and alias in
// an import statement. Path segments and original imported names follow their
// lexical shape. Aliases follow the thing being named: module/value aliases are
// strict snake_case, while type-ish aliases and variants are PascalCase.
func (c *checker) checkImportNaming(n *ast.ImportStmt) {
	for _, seg := range n.ModulePath {
		c.validateImportNode(seg, "import path segment")
	}
	for _, name := range n.Names {
		c.validateImportNode(name, "imported name")
	}
	for i, alias := range n.Aliases {
		if alias == nil {
			continue
		}
		var original string
		if i < len(n.Names) {
			original = ast.ImportNodeName(n.Names[i])
		}
		c.validateImportAliasNode(alias, c.importAliasTargetKind(n, i, alias), original, "import alias")
	}
	if n.ModuleAlias != nil {
		line, col := nodeLineCol(n.ModuleAlias)
		c.requireBareSnakeCase(ast.ImportNodeName(n.ModuleAlias), line, col, "import alias")
	}
}

// validateImportNode applies the case rule appropriate to the lexer's
// classification of the import-position node: *ast.Ident must be
// snake_case, *ast.TypeIdent must be PascalCase. Other node kinds (or
// nil) are silently ignored — the parser shouldn't produce them here. An
// imported name is a declaration's own, so it may have its `?`; a path
// segment names a module, which has none.
func (c *checker) validateImportNode(n ast.Node, kind string) {
	switch v := n.(type) {
	case *ast.Ident:
		if kind == "imported name" {
			c.requireSnakeCase(v.Name, v.Line, v.Col, kind)
			return
		}
		c.requireBareSnakeCase(v.Name, v.Line, v.Col, kind)
	case *ast.TypeIdent:
		c.requirePascalCase(v.Name, v.Line, v.Col, kind)
	}
}

// validateImportAliasNode checks an alias against what it names: a type's
// alias is PascalCase, and a value's is snake_case and ends in `?` exactly
// when the name it renames, original, does, since the declaration's type
// decided that.
func (c *checker) validateImportAliasNode(n ast.Node, target SymbolKind, original, kind string) {
	name := ast.ImportNodeName(n)
	line, col := nodeLineCol(n)
	if importAliasTargetWantsPascal(target) {
		c.requirePascalCase(name, line, col, kind)
		return
	}
	if IsSynthesizedLine(line) || !strings.HasSuffix(original, "?") {
		c.requireBareSnakeCase(name, line, col, kind)
		return
	}
	if !strings.HasSuffix(name, "?") {
		c.report(missingQuestionMark(name, line, col))
		return
	}
	c.requireSnakeCase(name, line, col, kind)
}

func (c *checker) importAliasTargetKind(stmt *ast.ImportStmt, index int, alias ast.Node) SymbolKind {
	if c.fa == nil {
		return SymbolBinding
	}
	line, col := nodeLineCol(alias)
	if sym := c.fa.Definitions[Pos{Line: line, Col: col}]; sym != nil {
		return resolvedSymbolKind(sym)
	}
	if index < len(stmt.Names) {
		name := ast.ImportNodeName(stmt.Names[index])
		if sym := c.fa.ModuleScope.Lookup(name); sym != nil {
			return resolvedSymbolKind(sym)
		}
	}
	return SymbolBinding
}

func resolvedSymbolKind(sym *Symbol) SymbolKind {
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym == nil {
		return SymbolBinding
	}
	return sym.Kind
}

func importAliasTargetWantsPascal(kind SymbolKind) bool {
	switch kind {
	case SymbolStruct, SymbolEnum, SymbolEnumVariant, SymbolType, SymbolTypeAlias, SymbolInterface:
		return true
	default:
		return false
	}
}

func (c *checker) requirePascalCase(name string, line, col int, kind string) {
	if name == "" {
		return
	}
	if strings.Contains(name, ".") {
		for _, part := range strings.Split(name, ".") {
			if part == "" || !isPascalCase(part) {
				c.addError(line, col, fmt.Sprintf("%s %q must use PascalCase segments", kind, name))
				return
			}
		}
		return
	}
	if isPascalCase(name) {
		return
	}
	c.addError(line, col, fmt.Sprintf("%s %q must be PascalCase", kind, name))
}

func (c *checker) requireTypeParamName(name string, line, col int) {
	if isTypeParamName(name) {
		return
	}
	c.addError(line, col, fmt.Sprintf("type parameter %q must be PascalCase", name))
}

// requireSnakeCase holds a function's or a value's name to snake_case.
// kind says what the name names ("parameter name"). Whether the name may
// end in `?` is its type's to decide (predicate_names.go). An empty name is
// an elided struct-pattern binding (`{x: _}`), whose pattern is checked on
// its own, and a name the compiler wrote (a message expansion's hidden
// import) is no source's to follow the conventions.
func (c *checker) requireSnakeCase(name string, line, col int, kind string) {
	if name == "" || IsSynthesizedLine(line) || isSnakeCase(name) {
		return
	}
	c.addError(line, col, fmt.Sprintf("%s %q must be snake_case", kind, name))
}

// requireBareSnakeCase holds a name that has no type to decide its `?` (a
// module's, or an import alias of a name without one) to snake_case with
// no `try`.
func (c *checker) requireBareSnakeCase(name string, line, col int, kind string) {
	if c.refuseQuestionMark(name, line, col, kind) {
		return
	}
	c.requireSnakeCase(name, line, col, kind)
}

// refuseQuestionMark reports name when it ends in `?`, and says whether it
// did. kind is as requireSnakeCase's.
func (c *checker) refuseQuestionMark(name string, line, col int, kind string) bool {
	if name == "" || IsSynthesizedLine(line) || !strings.HasSuffix(name, "?") {
		return false
	}
	c.report(strayQuestionMark(name, line, col, strayValueMessage(name, namedThing(kind))))
	return true
}

// isPascalCase reports whether s is `[A-Z][A-Za-z0-9]*` — first char
// uppercase, then letters/digits, no underscores.
func isPascalCase(s string) bool {
	if s == "" {
		return false
	}
	if !(s[0] >= 'A' && s[0] <= 'Z') {
		return false
	}
	for _, r := range s {
		if r == '_' {
			return false
		}
		if !((r >= 'A' && r <= 'Z') || (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9')) {
			return false
		}
	}
	return true
}

func isTypeParamName(s string) bool {
	return isPascalCase(s)
}

// isSnakeCase reports whether s consists of lowercase letters, digits, and
// underscores. The lone wildcard `_` is allowed; otherwise s must have at
// least one alphabetic character so digits-only and underscore-only names
// (apart from `_`) are rejected.
func isSnakeCase(s string) bool {
	if s == "" {
		return false
	}
	if s == "_" {
		return true
	}
	// A name that holds a Bool may end in `?` (`empty?`, `near?`). The
	// lexer takes a `?` into a name only at its end, so one stripped here
	// is the name's only one. Whether the name may have it is its type's
	// to say (predicate_names.go).
	s = strings.TrimSuffix(s, "?")
	if s == "" {
		return false // a bare `?` is not a valid name
	}
	hasAlpha := false
	for _, r := range s {
		switch {
		case r >= 'a' && r <= 'z':
			hasAlpha = true
		case r >= '0' && r <= '9':
			// digits are fine, just don't count as alpha
		case r == '_':
			// underscores are fine, don't count as alpha
		default:
			return false
		}
	}
	return hasAlpha
}

// writtenType is the declaration of the type a signature in this file
// names as name: the file's own, through the fileTypeSymbols name map
// rather than fa.References, so an embedded enum variant does not mask the
// type it embeds, or the one an import of the name binds. Nil for a name
// that is neither, such as a primitive or a type the prelude binds.
func (c *checker) writtenType(name string) *Symbol {
	if sym := c.fileTypeSymbols[name]; sym != nil {
		return sym
	}
	return c.fa.ModuleScope.LookupLocal(name)
}

func (c *checker) addError(line, col int, msg string) {
	c.errors = append(c.errors, TypeError{Line: line, Col: col, Message: msg})
}

// addErrorAt reports msg over n's extent.
func (c *checker) addErrorAt(n ast.Node, msg string) {
	c.report(errAt(n, msg))
}

// report records e.
func (c *checker) report(e TypeError) {
	c.errors = append(c.errors, e)
}

// atPathError reports whether e is an unknown type at a path at a use the
// builder already reported in its own words (walkPath).
func (c *checker) atPathError(e TypeError) bool {
	if c.fa == nil || e.Code != UnknownTypeCode {
		return false
	}
	return c.fa.pathErrors[Pos{Line: e.Line, Col: e.Col}]
}

// checkNestedFunc checks a `fn` declared inside a body.
//
// CheckTypes's walk reaches module-level declarations and impl-block
// items. A `fn` written inside a block or a test body is none of
// those, and `checkNode` had no arm for one — so until this existed a nested
// `fn`'s BODY was never type-checked at all:
// `fn bad() -> Int { "nope" }` at file scope is `return type mismatch: expected
// Int, got String`, and the identical declaration nested inside `main` drew
// SILENCE from the analyzer.
//
// The consequence that made this worth finding is not the missing diagnostic
// but a missing FACT. checkGenericCall attaches the instantiated signature to
// the call-site symbol (Symbol.CallType), and that is how a prelude
// constructor learns its type arguments: `Some(1)` in a function returning
// `Option<Int>` records `(Int) -> Option<Int>`. Inside a nested `fn` nothing ran,
// so nothing was recorded, and the IR builder refused `Some(1)` there under
// `generic enum over a type parameter` — a key naming monomorphization for what
// was really an unvisited body. The identical text at file scope lowered.
//
// Position-keyed, and the guard is the point rather than defensiveness.
// checkFunc falls back to `ModuleScope.Lookup(fn.Name)` when a declaration's
// position carries no symbol, which is right for a file-scope `fn` and a
// BARE-NAME COLLAPSE for a nested one: a nested `fn helper` beside a
// module-level `fn helper` is a different function (internal/irbuild/nestedfn.go
// pins the answer 101 rather than 1), so checking the nested body against
// the module signature would report the module's return type at the nested
// body's position. A nested `fn` the resolver did not record is therefore left
// unchecked rather than checked against somebody else's declaration.
func (c *checker) checkNestedFunc(fn *ast.FuncDef) {
	if c.nestedFuncs == nil {
		c.nestedFuncs = map[*ast.FuncDef]bool{}
	}
	c.nestedFuncs[fn] = true
	if c.fa.Definitions[Pos{Line: fn.Line, Col: fn.Col}] == nil {
		return
	}
	c.checkFunc(fn)
}

func (c *checker) checkFunc(fn *ast.FuncDef) {
	// Look up by position first (handles impl/extend methods that share names),
	// then fall back to name lookup for regular functions.
	sym := c.fa.Definitions[Pos{Line: fn.Line, Col: fn.Col}]
	if sym == nil {
		sym = c.fa.ModuleScope.Lookup(fn.Name)
	}
	if sym == nil {
		return
	}
	ft, ok := sym.Type.(*FuncType)
	if !ok {
		return
	}

	// For generic function definitions, check the body with type params as opaque.
	// Operations on type params that require concrete types will correctly error.
	// Return type checking uses TypesEqual which treats TypeParam_ comparisons nominally.

	prev := c.returnTy
	c.returnTy = ft.Return
	defer func() { c.returnTy = prev }()

	prevFnName := c.currentFnName
	c.currentFnName = fn.Name
	defer func() { c.currentFnName = prevFnName }()
	prevFnDecl := c.currentFnDecl
	c.currentFnDecl = fn
	defer func() { c.currentFnDecl = prevFnDecl }()

	// `try` (and `return`) inside this body unwind to the function itself.
	// Push the boundary so checkTryOp can label the SymbolTryOp marker.
	prevBoundary := c.tryBoundary
	c.tryBoundary = "fn " + fn.Name
	defer func() { c.tryBoundary = prevBoundary }()
	defer c.enterBoundaryExits()()

	// A declared return type PINS this body's `try` sites, so they neither
	// accumulate nor need resolving — and a nested `fn` inside a lambda must
	// not contribute its own `try` error types to the LAMBDA's accumulator,
	// which is what happens if the pointer is left live across the boundary.
	// Dropping it is also what makes `c.tryUnwinds == nil` mean exactly "the
	// innermost boundary declares its own result", which checkTryBoundary
	// reads.
	prevTryUnwinds := c.tryUnwinds
	c.tryUnwinds = nil
	defer func() { c.tryUnwinds = prevTryUnwinds }()
	prevReturns := c.returnUnwinds
	c.returnUnwinds = nil
	defer func() { c.returnUnwinds = prevReturns }()

	// Make the function's TypeParam_s visible to lambda annotations inside
	// the body — `fn x: List<T> -> …` should resolve T to the same TypeParam_
	// the outer signature uses — and to a `T.member` qualifier, which needs
	// every name the declaration writes and not only the ones a parameter or
	// the return mentions, and in an interface impl every parameter of the
	// block (ownerTypeParams).
	prevTP := c.fnTypeParams
	c.fnTypeParams = c.ownerTypeParams(fn, ft)
	defer func() { c.fnTypeParams = prevTP }()
	defer c.explainOwnerTypeParams(fn, len(c.errors))

	restoreWhereBounds := c.pushWhereBounds(ft.WhereBounds)
	defer restoreWhereBounds()

	// Destructuring parameters: reuse the slot types buildFuncType already
	// derived (ft.Params is index-aligned with fn.Params, including
	// destructure slots), reject refutable patterns, then run checkPattern to
	// type the bound inner names so the body's references resolve. buildFuncType
	// is the sole reporter of the missing-annotation / generic-head derivation
	// error — checkDestructureParams must not re-derive (that double-reported,
	// see fix I-1). Mirrors the lambda param paths, which never go through
	// buildFuncType and so derive (and report once) inline.
	c.checkDestructureParams(fn.Params, ft)
	c.checkParamDefaults(fn.Params, ft)

	// If the body's trailing expression is a list literal and the declared
	// return type is a list, swap that expression's check to the
	// expected-type variant ahead of checkBlock — otherwise checkListLit
	// runs first and reports a spurious mismatch (locking the element type
	// to the first item) before subtype coercion gets a chance. We do this
	// by checking earlier statements normally, then the last with
	// `checkNodeExpecting`.
	// A trailing lambda gets the declared FuncType here, which infers its
	// unannotated parameters (`fn make_adder(n: Int) -> (Int) -> Int { fn x -> n + x }`).
	bodyTy := c.checkBlockExpectingReturn(fn.Body)

	// Check implicit return: body type must match declared return type.
	// TypesEqual is the fast path. When the body type carries TypeVars
	// (from a nested generic call whose unsolved type params became
	// fresh inference vars), fall back to unify so the TypeVars bind to
	// the declared return — `Some(Err("boom"))` returning
	// `Option<Result<?α, String>>` should accept a declared
	// `Option<Result<Int, String>>` once ?α binds to Int.
	if bodyTy != nil && c.returnTy != nil {
		if !TypeAssignable(c.returnTy, bodyTy) {
			matched := false
			if isBoolVariantVsBool(bodyTy, c.returnTy) {
				matched = true
			}
			if !matched && containsTypeVar(bodyTy) {
				if err := c.unifyInto(c.returnTy, bodyTy, nil); err == nil {
					matched = true
				}
			}
			// The declared result is the tail's expected type, as an
			// annotation is a binding's and as it is a `return`'s value
			// (checkReturn): what `t: (Int, Named) = (1, Pt{x: 5})`
			// accepts, `fn pair() -> (Int, Named) { (1, Pt{x: 5}) }`
			// accepts.
			if !matched && c.unifiesAsResult(c.returnTy, bodyTy, c.fnTypeParams) {
				matched = true
			}
			// Interface subtyping at the return-type boundary: a
			// concrete struct that `impl`s the declared interface type
			// satisfies the declaration, including the interface's type
			// arguments: `fn make() -> Shape { Circle{...} }` with an
			// `impl Shape for Circle` block. This is narrow on purpose — we
			// don't allow arbitrary concrete-where-interface elsewhere,
			// only at function return positions.
			if !matched {
				if c.argMatchesParam(bodyTy, c.returnTy, c.site(fn.Line, fn.Col, RecordingKindInterfaceTypedParam)) {
					matched = true
				}
			}
			if !matched {
				c.report(returnMismatchError(fn, c.typef(
					"return type mismatch: expected %s, got %s", c.returnTy, bodyTy)).WithHint(c.wholeResultHint(c.returnTy, bodyTy, tailExpr(fn.Body))).WithHint(c.typedLiteralHint(c.returnTy, bodyTy, tailExpr(fn.Body))).WithHint(numberLiteralHint(c.returnTy, bodyTy, tailExpr(fn.Body))).WithHint(c.mismatchHint(c.returnTy, bodyTy)))
			}
		}
	}

	var impl *ast.ImplBlock
	if c.implBlock != nil {
		for _, item := range c.implBlock.Items {
			if item == ast.Node(fn) {
				impl = c.implBlock
			}
		}
	}
	c.checkSelfRecursion(fn, impl)
	if !fn.AutoSynth && !IsSynthesizedLine(fn.Line) {
		c.checkReleases(fn.Body, c.returnTy, false, false, impl == nil && c.implBlock == nil && fn.Name == "boot")
	}
}

// checkDestructureParams type-checks every destructuring parameter in a
// function's param list, reusing the slot types buildFuncType already derived
// into ft.Params (index-aligned with params, including destructure slots): for
// each slot it rejects refutable patterns and runs checkPattern so the bound
// inner names are typed. It does NOT re-derive the slot type — buildFuncType is
// the sole reporter of the missing-annotation / generic-head derivation error
// (fix I-1; re-deriving here double-reported it). A nil slot means buildFuncType
// already errored on (and reported) that param's derivation, so we walk the
// pattern with nil to keep inner-binding symbols from dangling and append no
// error. Plain (non-destructure) params are untouched — their types come from
// the builder / type_builder. The lambda param paths derive types inline (they
// never go through buildFuncType) and so don't use this helper.
func (c *checker) checkDestructureParams(params []ast.Param, ft *FuncType) {
	for i, p := range params {
		if p.Destructure == nil {
			continue
		}
		// ft.Params is built one-to-one with params by buildFuncType; guard
		// the index defensively in case a caller ever passes a mismatched ft.
		var ty Type
		if ft != nil && i < len(ft.Params) {
			ty = ft.Params[i]
		}
		if ty == nil {
			// Derivation already failed and was reported in buildFuncType.
			// Walk the pattern with nil so inner-binding symbols don't dangle,
			// but skip refutability (it needs a resolved type) and add no error.
			c.checkPattern(p.Destructure, nil)
			continue
		}
		c.checkParamPatternRefutable(p.Destructure, ty, c.addError)
		c.checkPattern(p.Destructure, ty)
	}
}

// checkAppFieldRead types `MyApp.logger`, an application-field read, and
// records it: AppReads for the IR builder, and a reference at the field name
// for the editor. The type name keeps the builder's reference to the struct;
// the field name refers to the field's declaration, typed as the field.
func (c *checker) checkAppFieldRead(n *ast.FieldAccess, read AppRead) Type {
	if c.fa.AppReads == nil {
		c.fa.AppReads = map[ast.Node]AppRead{}
		c.fa.AppReadsByPos = map[Pos]AppRead{}
	}
	fieldPos := Pos{Line: n.Field.Line, Col: n.Field.Col}
	c.fa.AppReads[n] = read
	c.fa.AppReadsByPos[fieldPos] = read
	ref := Symbol{Name: n.Field.Name, Kind: SymbolField, Pos: fieldPos}
	if _, structSym := appTypeNamedBy(c.fa, n.Object); structSym != nil {
		if member := structSym.Members[n.Field.Name]; member != nil && member.Kind == SymbolField {
			ref = *member
		}
	}
	ref.Type = read.Field.Type
	ref.AppFieldOf = read.App
	c.fa.References[fieldPos] = &ref
	return read.Field.Type
}

// checkWith checks the statement `with MyApp.logger = value`. The target
// must be an application field, and the value is checked against the field's
// declared type, which a `.Variant` value is resolved from. A `with` is a
// statement and has no value.
func (c *checker) checkWith(n *ast.With) Type {
	read, ok := appReadOf(c.fa, n.Target)
	if !ok {
		pos := Pos{Line: n.Line, Col: n.Col}
		if n.Target != nil && n.Target.Field != nil {
			pos = Pos{Line: n.Target.Field.Line, Col: n.Target.Field.Col}
		}
		c.addError(pos.Line, pos.Col, fmt.Sprintf("`with` replaces an application field, such as `MyApp.logger`; %s is not one", withTargetText(n.Target)))
		if n.Value != nil {
			c.checkNode(n.Value)
		}
		return TypeUnit
	}
	ty := c.checkAppFieldRead(n.Target, read)
	if n.Value == nil {
		return TypeUnit
	}
	valTy := c.checkNodeExpecting(n.Value, ty)
	if ty != nil && valTy != nil {
		if !c.argMatchesParam(valTy, ty, c.site(n.Line, n.Col, RecordingKindInterfaceTypedParam)) {
			c.addError(n.Line, n.Col, c.typef("%s replacement expects %s, got %s", withTargetText(n.Target), ty, valTy))
		}
	}
	return TypeUnit
}

// withTargetText spells a `with` target as written, in backticks.
func withTargetText(target *ast.FieldAccess) string {
	if target == nil {
		return "`?`"
	}
	var spell func(ast.Node) string
	spell = func(n ast.Node) string {
		switch v := n.(type) {
		case *ast.TypeIdent:
			return v.Name
		case *ast.Ident:
			return v.Name
		case *ast.FieldAccess:
			if v.Field == nil {
				return spell(v.Object)
			}
			return spell(v.Object) + "." + v.Field.Name
		}
		return "?"
	}
	return "`" + spell(target) + "`"
}

// checkAppTypeMembers rejects an inherent member (a function or a `once`)
// of an application type that has a field's name: `MyApp.logger` always
// names the field, so such a member could never be reached.
func (c *checker) checkAppTypeMembers(typeName string, items []ast.Node) {
	if c.fa.ModuleScope == nil || typeName == "" {
		return
	}
	st := appStructOfSymbol(c.fa, c.fa.ModuleScope.Lookup(typeName))
	if st == nil {
		return
	}
	for _, item := range items {
		var name string
		var line, col int
		switch v := item.(type) {
		case *ast.FuncDef:
			name, line, col = v.Name, v.Line, v.Col
		case *ast.OnceBinding:
			name, line, col = v.Name, v.Line, v.Col
		default:
			continue
		}
		if _, isField := scopedField(st, name); isField {
			c.addError(line, col, fmt.Sprintf(
				"`%s` is an application type, so `%s.%s` reads its field `%s`; rename this member",
				st.Name, st.Name, name, name))
		}
	}
}

// calleeFuncDef resolves a Call.Func node to the *ast.FuncDef it ultimately
// names, or nil if the callee isn't a directly-resolvable function (e.g.
// it's a lambda, a parameter, a builtin, or a non-function symbol). Walks
// through import-proxy Resolved chains.
func (c *checker) calleeFuncDef(node ast.Node) *ast.FuncDef {
	var pos Pos
	switch n := node.(type) {
	case *ast.Ident:
		pos = Pos{Line: n.Line, Col: n.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: n.Line, Col: n.Col}
	default:
		return nil
	}
	sym, ok := c.fa.References[pos]
	if !ok {
		sym, ok = c.fa.Definitions[pos]
	}
	if !ok || sym == nil {
		return nil
	}
	real := sym
	for real.Resolved != nil {
		real = real.Resolved
	}
	if fn, ok := real.Node.(*ast.FuncDef); ok {
		return fn
	}
	return nil
}

// rejectBareNameDispatch reports the call n, a direct call or a pipe stage,
// when its callee is a bare name that resolves to an interface method
// (`speak(dog)` or `dog |> speak()`, where `speak` is an `impl Speech`
// block's function or an interface default), and reports whether it did.
// A same-owner implementation call (sameOwnerBareCall) is not one.
// Interface functions are reached through the interface or the implementing
// type; a bare name resolves only to module functions and locals.
//
// bareNameDispatchInterface returns "", and this reports nothing, when the
// callee does not resolve to an interface method, including where a local
// `fn` or lambda shadows an impl function's name: that call is an ordinary
// call.
func (c *checker) rejectBareNameDispatch(n *ast.Call, sameOwnerBareCall bool) bool {
	ident, ok := n.Func.(*ast.Ident)
	if !ok || !c.fa.DispatchNames[ident.Name] || sameOwnerBareCall {
		return false
	}
	ifaceName := c.bareNameDispatchInterface(ident)
	if ifaceName == "" {
		return false
	}
	// Bare-name dispatch is rejected. Interface-impl methods are called through
	// a qualifier: `Iface.method(x)` or `Type.method(x)`. A bare `method(x)`
	// that resolves to an interface method is an error outside the receiver
	// type's own body — bare names otherwise resolve to ordinary module
	// functions / locals.
	c.addError(ident.Line, ident.Col, fmt.Sprintf(
		"bare-name dispatch is not supported: %q is an interface function (of %s); qualify the call as %s.%s(...) or Type.%s(...)",
		ident.Name, ifaceName, ifaceName, ident.Name, ident.Name))
	return true
}

// reportDirectoryIdent reports n, a directory import's name written as a
// value or as a member access's qualifier: a file in the directory is
// reached with `::` (spec §14 *Directory imports*).
func (c *checker) reportDirectoryIdent(n *ast.Ident, dir *Symbol, qualifier bool) {
	example := n.Name + "::file"
	if dir.Directory != nil && dir.Directory.Listing != nil && len(dir.Directory.Listing.Files) > 0 {
		example = n.Name + "::" + dir.Directory.Listing.Files[0]
	}
	if qualifier {
		c.report(errAt(n, fmt.Sprintf("`%s` is a directory, not a file", n.Name)).
			WithHint(fmt.Sprintf("reach a file in it with `::`, as in `%s.name`", example)))
		return
	}
	c.report(errAt(n, fmt.Sprintf("`%s` is a directory, not a value", n.Name)).
		WithHint(fmt.Sprintf("name a member of a file in it, as in `%s.name`", example)))
}

// isModuleObject reports whether the object of a field access resolves to
// a module symbol — i.e. `X.member` is module-member access rather than
// field access on a value.
func (c *checker) isModuleObject(obj ast.Node) bool {
	var pos Pos
	switch o := obj.(type) {
	case *ast.Ident:
		pos = Pos{Line: o.Line, Col: o.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: o.Line, Col: o.Col}
	case *ast.FilePath:
		pos = Pos{Line: o.Line, Col: o.Col}
	default:
		return false
	}
	sym := c.fa.References[pos]
	return sym != nil && sym.Kind == SymbolModule
}

func (c *checker) checkModuleMemberVisibility(obj ast.Node, member *ast.Ident, sym *Symbol) {
	if c == nil || c.fa == nil || member == nil || sym == nil || !c.isModuleObject(obj) {
		return
	}
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	if real == nil || c.fa.Sees(real) || isHiddenImportAlias(moduleObjectName(obj)) {
		return
	}
	c.report(c.fa.unseen(c.fa.Program().Packages, real, member.Name, member.Line, member.Col))
}

// reportMissingFileMember reports `file.member` when the object is a file API
// object and the file declares no root-level `member`. Returns false, and
// reports nothing, when the object is not a file API object or the member
// exists.
//
// A function or `once` declared in an `impl` block is not a file member: it is
// reached through its owner (`Duration.seconds`, `Int.to_string`), and the
// file's scope never holds it, so `duration.seconds` lands here like any other
// missing name. When the file declares a type that owns the name, the
// diagnostic says so and gives the owner spelling.
func (c *checker) reportMissingFileMember(n *ast.FieldAccess) bool {
	if c == nil || c.fa == nil || n == nil || n.Field == nil {
		return false
	}
	modScope := c.fileObjectScope(n.Object)
	if modScope == nil {
		return false
	}
	// A file's scope also binds module names: its own (the implicit self
	// binding) and the files it imports whole. Neither is a member another
	// file reaches through it, so `io.io.print` names nothing.
	if sym := modScope.LookupLocal(n.Field.Name); sym != nil && sym.Kind != SymbolModule {
		return false
	}
	e := errAt(n.Field, fmt.Sprintf("file '%s' has no member '%s'", moduleObjectName(n.Object), n.Field.Name))
	if hint := c.typeOwnedMemberHint(modScope, n.Field.Name); hint != "" {
		e = e.WithHint(hint)
	} else {
		e = e.WithHint(didYouMean(n.Field.Name, seenNames(c.fa, modScope)))
	}
	c.report(e)
	return true
}

// fileObjectScope returns the member scope of the file API object a field
// access's object names (`duration` in `duration.seconds`), or nil when the
// object is not a file API object.
func (c *checker) fileObjectScope(obj ast.Node) *Scope {
	var pos Pos
	switch o := obj.(type) {
	case *ast.Ident:
		pos = Pos{Line: o.Line, Col: o.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: o.Line, Col: o.Col}
	default:
		return nil
	}
	return moduleScopeOfSym(c.fa.References[pos])
}

// typeOwnedMemberHint names the owner of `name` when a type or interface the
// file declares owns a function or `once` by that name, with the spelling that
// reaches it. Empty when no declared type owns it. Owners are tried in name
// order so the hint is the same on every run.
func (c *checker) typeOwnedMemberHint(modScope *Scope, name string) string {
	owners := make([]string, 0, len(modScope.Symbols))
	for ownerName, sym := range modScope.Symbols {
		if sym == nil || sym.Resolved != nil {
			continue
		}
		switch sym.Kind {
		case SymbolStruct, SymbolEnum, SymbolType, SymbolInterface:
			owners = append(owners, ownerName)
		}
	}
	sort.Strings(owners)
	for _, owner := range owners {
		sym := modScope.Symbols[owner]
		if member := sym.Members[name]; member != nil && member.Kind == SymbolOnce {
			return fmt.Sprintf("it belongs to %s, so read it as %s.%s", owner, owner, name)
		}
		origin, _ := nominalOrigin(sym.Type)
		method, _ := c.resolveTypeMethodSymbol(owner, name, origin)
		for method != nil && method.Resolved != nil {
			method = method.Resolved
		}
		if method == nil || method.OwningType != owner {
			continue
		}
		if method.IsImplMethod && method.ImplInterface != "" {
			return fmt.Sprintf("it implements %s for %s, so call it as %s.%s(...) or %s.%s(...)",
				method.ImplInterface, owner, owner, name, method.ImplInterface, name)
		}
		return fmt.Sprintf("it belongs to %s, so call it as %s.%s(...)", owner, owner, name)
	}
	return ""
}

func moduleObjectName(obj ast.Node) string {
	switch o := obj.(type) {
	case *ast.Ident:
		return o.Name
	case *ast.TypeIdent:
		return o.Name
	}
	return "<module>"
}

// implMethodIfacesFor returns the interface names that claim `fn` as an impl
// method — block-form impls only. It
// consults the file-local impl-block index first (the only index available in
// single-file analysis), then the project impl index — the
// (iface -> method -> []FuncDef) map IndexImplBlockFuncDefs populates from each
// `impl Iface for T { ... }` block's HEADER (cross-file + stdlib). This is the
// dispatch-resolution lookup for every impl method (stdlib, @derive/auto-Debug
// synthesis output, and hand-written blocks alike), whose FuncDef items carry
// no decorator.
func (c *checker) implMethodIfacesFor(fn *ast.FuncDef) []string {
	if fn == nil {
		return nil
	}
	// File-local impl blocks (built up front by indexFileImplBlocks) — the
	// only index available in single-file analysis for the file's own impls.
	if names := c.blockMethodIfaces[fn]; len(names) > 0 {
		out := append([]string(nil), names...)
		sort.Strings(out)
		return out
	}
	// Project-wide index — cross-file block impls (and stdlib) in BuildProject.
	if c.fa == nil || c.fa.Program().ImplIndex == nil {
		return nil
	}
	var out []string
	for iface, byMethod := range c.fa.Program().ImplIndex.IfaceMethodImpls {
		for _, f := range byMethod[fn.Name] {
			if f == fn {
				out = append(out, iface)
				break
			}
		}
	}
	sort.Strings(out) // deterministic order (map iteration is random)
	return out
}

// indexFileImplBlocks builds c.blockMethodIfaces from the file's interface-impl
// blocks, including those nested inside modules, mapping each method FuncDef to
// the interface(s) it impls. This is the per-file analog of the project impl
// index; it lets dispatch resolution recognize a block method's owning
// interface in single-file analysis. A method appearing in multiple
// `impl Iface for T` blocks accumulates all owning interfaces.
func (c *checker) indexFileImplBlocks(nodes []ast.Node) {
	for _, n := range nodes {
		blk, ok := n.(*ast.ImplBlock)
		if !ok || blk.Interface == nil {
			continue
		}
		ifaceName := implInterfaceName(c.fa, blk.Interface)
		if ifaceName == "" {
			continue
		}
		for _, item := range blk.Items {
			fn, ok := item.(*ast.FuncDef)
			if !ok {
				continue
			}
			if c.blockMethodIfaces == nil {
				c.blockMethodIfaces = make(map[*ast.FuncDef][]string)
			}
			c.blockMethodIfaces[fn] = append(c.blockMethodIfaces[fn], ifaceName)
		}
	}
}

// bareNameDispatchInterface resolves the interface name a bare-name
// dispatch callee belongs to. Two callee shapes:
//
//  1. impl-method callee — calleeFuncDef returns the *ast.FuncDef; its
//     owning `impl Iface for T` block names the interface.
//  2. default-method callee — calleeFuncDef returns nil (default methods
//     aren't impl-block items, they live inside the `interface` block).
//     The callee Ident resolves to a SymbolInterfaceMethod; its owning
//     interface is the SymbolInterface in module scope whose Members map
//     contains that exact method symbol.
//
// Returns "" when the callee resolves to a plain local `fn` (a shadowing
// definition) or can't be resolved at all.
func (c *checker) bareNameDispatchInterface(ident *ast.Ident) string {
	// Shape 1: impl-method FuncDef callee. implMethodIfacesFor recognizes the
	// method as a block-form `impl Iface for T { fn … }` item
	// (via the project impl index), so a bare call to a block-impl method is
	// rejected.
	if fn := c.calleeFuncDef(ident); fn != nil {
		if names := c.implMethodIfacesFor(fn); len(names) > 0 {
			return names[0]
		}
		// Resolved to a FuncDef that is not an impl method: a plain local
		// fn shadowing the impl method. Leave it alone.
		return ""
	}

	// Shape 2: default-method callee — resolve the Ident's symbol and,
	// if it's an interface method, find its owning interface. The call
	// site's Ident isn't always in fa.References (default-method
	// symbols are defined directly into module scope by
	// registerImplDefaults, and the builder doesn't always register
	// a back-reference for the bare call); fall back to a module-scope
	// lookup by name. The isDispatch gate already keyed on
	// DispatchNames[ident.Name], so a module-scope hit here is the same
	// symbol that gate consulted.
	pos := Pos{Line: ident.Line, Col: ident.Col}
	sym, ok := c.fa.References[pos]
	if !ok {
		sym, ok = c.fa.Definitions[pos]
	}
	if (!ok || sym == nil) && c.fa.ModuleScope != nil {
		sym = c.fa.ModuleScope.Lookup(ident.Name)
	}
	if sym == nil {
		return ""
	}
	real := sym
	for real.Resolved != nil {
		real = real.Resolved
	}
	if real.Kind != SymbolInterfaceMethod {
		return ""
	}
	if c.fa.ModuleScope == nil {
		return ""
	}
	for _, candidate := range c.fa.ModuleScope.Symbols {
		ic := candidate
		for ic.Resolved != nil {
			ic = ic.Resolved
		}
		if ic.Kind != SymbolInterface {
			continue
		}
		// Pointer identity, not name match: registerImplDefaults in
		// builder.go defines the interface's own *Symbol straight into
		// module scope, so the owning interface is the one whose Members
		// entry IS this exact symbol.
		if ic.Members[real.Name] == real {
			return ic.Name
		}
	}
	return ""
}

func (c *checker) checkImportVisibility(n *ast.ImportStmt) {
	// Only check selective imports (import models.{User, helper})
	if len(n.Names) == 0 {
		return
	}
	for i, nameNode := range n.Names {
		origName := ast.ImportNodeName(nameNode)
		// The binding lives in scope under its alias (if any), so look up by
		// the alias name but report the original name in the error.
		lookupName := origName
		if i < len(n.Aliases) && n.Aliases[i] != nil {
			lookupName = ast.ImportNodeName(n.Aliases[i])
		}
		bindNode := nameNode
		if i < len(n.Aliases) && n.Aliases[i] != nil {
			bindNode = n.Aliases[i]
		}
		line, col := nodeLineCol(bindNode)
		sym := c.fa.Definitions[Pos{Line: line, Col: col}]
		if sym == nil {
			sym = c.fa.ModuleScope.Lookup(lookupName)
		}
		if sym == nil {
			continue
		}
		real := sym
		if real.Resolved != nil {
			real = real.Resolved
		}
		// A name the file does not declare is bound to a placeholder, which
		// the builder already reported as missing; it is not private.
		if sym.Resolved == nil && sym.Kind == SymbolBinding {
			continue
		}
		// Another file's own import of a file is not an item of it: a file
		// publishes declarations and the items it re-exports, never a file.
		if real.Kind == SymbolModule {
			fileSegs := n.ModulePath
			if n.FileSegments > 0 && n.FileSegments <= len(fileSegs) {
				fileSegs = fileSegs[:n.FileSegments]
			}
			parts := make([]string, len(fileSegs))
			for j, seg := range fileSegs {
				parts[j] = ast.ImportNodeName(seg)
			}
			nameLine, nameCol := nodeLineCol(nameNode)
			c.addError(nameLine, nameCol, fmt.Sprintf(
				"`%s` is a file that `%s` imports, not an item it exports; import `%s` directly",
				origName, strings.Join(parts, ast.PathSeparator), origName))
			continue
		}
		if !c.fa.Sees(real) {
			nameLine, nameCol := nodeLineCol(nameNode)
			c.report(c.fa.unseen(c.fa.Program().Packages, real, origName, nameLine, nameCol).Spanning(nameNode))
			continue
		}
		// A re-export publishes the item under this file's name, so the
		// item must be public itself: `pub import` cannot widen an
		// internal or private declaration (spec §14 *Re-exporting
		// imported names*).
		// The help edits the declaration, so it is left off for a fetched
		// module's declaration (PackageIndex.Fetched), as unseen leaves it.
		if n.Pub && real.Visibility != ast.Public {
			e := errAt(nameNode, fmt.Sprintf(
				"`%s` is %s, and `pub import` re-exports public items only", origName, real.Visibility)).
				coded(ReexportNotPublicCode, origName, real.Visibility.String())
			if !c.fa.Program().Packages.Fetched[real.Package] {
				e = e.WithHint("write `pub` on its declaration, or import it without `pub`")
			}
			c.report(e)
		}
	}
}

// ReexportNotPublicCode is the code of the error for a `pub import` of an
// item that is not public. Args are the name and its level.
const ReexportNotPublicCode = "reexport-not-public"

func (c *checker) checkOnce(n *ast.OnceBinding) {
	if n.Value == nil {
		return
	}
	// Position-based lookup handles nested once bindings (not in module scope).
	sym := c.fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = c.fa.ModuleScope.Lookup(n.Name)
	}
	// An annotated binding's symbol carries its declared type from the build
	// phase. The value is checked against it, as a local binding's is, so the
	// annotation supplies the expected type `.Variant` shorthand and empty
	// literals resolve against, and a value of another type is an error here
	// rather than a program the IR builder cannot lower.
	var declared Type
	if n.TypeAnnotation != nil && sym != nil {
		declared = sym.Type
	}
	if typeExprHasNoType(c.fa, n.TypeAnnotation) {
		// The annotation names nothing, which is the error at it: the
		// `once` has no type, as a binding so annotated has none, and its
		// value is checked for its own errors.
		c.checkExitless(onceExitless(n.Name), func() Type { return c.checkNode(n.Value) })
		return
	}
	check := func() Type {
		return c.checkExitless(onceExitless(n.Name), func() Type {
			if declared != nil {
				return c.checkNodeExpecting(n.Value, declared)
			}
			return c.checkNode(n.Value)
		})
	}
	var valTy Type
	if t := c.fa.Program().Onces; t != nil && t.sites[n].fa != nil {
		// The inference phase records what it checks and the cycles it
		// finds; CheckTypes, after it, only reads them.
		if !t.inferred {
			t.checking = append(t.checking, n)
			valTy = check()
			t.checking = t.checking[:len(t.checking)-1]
			t.checked[n] = true
		} else {
			valTy = check()
		}
		if cycle := t.cycles[n]; cycle != nil {
			c.addError(n.Line, n.Col, onceCycleMessage(n.Name, cycle))
			return
		}
	} else {
		valTy = check()
	}
	if valTy == nil {
		return
	}
	if declared != nil {
		if err := c.unifyInto(declared, valTy, map[*TypeParam_]Type{}); err != nil {
			c.report(errAt(n.Value, c.typef(
				"type mismatch: expected %s, got %s", declared, valTy)).WithHint(c.defaultedFuncValueHint(declared, valTy, n.Value)).WithHint(c.typedLiteralHint(declared, valTy, n.Value)).WithHint(numberLiteralHint(declared, valTy, n.Value)).WithHint(c.mismatchHint(declared, valTy)))
		}
		return
	}
	if n.TypeAnnotation == nil {
		if !c.checkLocallyDetermined(n.Name, n.Value, valTy, nil, n.Line, n.Col) {
			// Reported as undetermined, the binding is poison: its symbol
			// keeps no type, so every read of it is quiet. Given the open
			// type, the first file to read it solved the variable for every
			// file after (`slow_job`'s Job<?1> became a Job<Greeting> once a
			// test enqueued a Greeting), and a file checked against
			// interfaces, which reads it open, disagreed with a full check.
			return
		}
		// A `once` is a constant: the narrowest std numeric subtype its
		// value's range proves is its type, for every file that reads it
		// (ranges.go). `once k = 60 * 60` is a PositiveInt.
		valTy = c.onceRangeType(n.Value, valTy)
	}
	if sym != nil && sym.Type == nil {
		sym.Type = valTy
	}
}

func (c *checker) checkBlock(block *ast.Block) Type {
	if block == nil {
		return TypeUnit
	}
	return c.checkBlockStmts(block)
}

func (c *checker) checkBlockStmts(block *ast.Block) Type {
	if block == nil {
		return TypeUnit
	}
	defer c.enterBlock(block)()
	var undo []func()
	defer func() { undoNarrowings(undo) }()
	var last Type = TypeUnit
	for i, stmt := range block.Stmts {
		if i == len(block.Stmts)-1 {
			last = c.checkNode(stmt)
		} else {
			last = c.checkStmtUnexpected(stmt)
			undo = c.blockNarrowings(stmt, undo)
		}
		c.checkNonFinalExprStmt(stmt, last, i == len(block.Stmts)-1)
	}
	return c.blockResult(block, last)
}

// checkBlockDebug checks the universal Debug of each type block declares
// (FileBodies.BlockDebug), under the block's registry, as checkImplBlock
// checks a module-level type's synthesized Debug.
func (c *checker) checkBlockDebug(block *ast.Block) {
	for _, stmt := range block.Stmts {
		if impl := c.fa.BlockDebug[stmt]; impl != nil {
			c.checkImplBlock(impl)
		}
	}
}

// checkStmtUnexpected checks a statement before a block's tail. The type
// the block's position expects is its tail's, so it reaches no statement
// before the tail: `b = .Circle(2.0)` there is a binding that must be
// locally determined (§5 *Locally-determined bindings and turbofish*) whatever the block's position expects, as it is in
// a function body.
func (c *checker) checkStmtUnexpected(stmt ast.Node) Type {
	prevAt, prevEnum, prevIf := c.expectedAt, c.expectedEnum, c.statementIf
	c.expectedAt, c.expectedEnum = nil, nil
	c.statementIf = nil
	if es, ok := stmt.(*ast.ExprStmt); ok {
		c.statementIf, _ = ungroupExpr(es.Expr).(*ast.If)
	}
	defer func() { c.expectedAt, c.expectedEnum, c.statementIf = prevAt, prevEnum, prevIf }()
	return c.checkNode(stmt)
}

// enterBlock checks the rest of block under the registry of the types its
// imports bind and it declares (blockImportRegistry, blockTypeRegistry),
// when it has one, and returns what leaves the block: it checks the
// universal Debug of each type the block declares there (checkBlockDebug),
// then restores the enclosing registry.
func (c *checker) enterBlock(block *ast.Block) func() {
	prev := c.reg
	if reg := c.blockImportRegistry(block); reg != nil {
		c.reg = reg
	}
	if reg := c.blockTypeRegistry(block); reg != nil {
		c.reg = reg
	}
	return func() {
		c.checkBlockDebug(block)
		c.reg = prev
	}
}

// blockTypeRegistry answers the registry a block that declares types is
// checked under: the enclosing one plus each struct, enum, distinct type,
// alias and interface the block declares, at the type the type builder gave
// its symbol. Without it a block-local type was unknown to every annotation
// the checker resolves (`m: Meters = Meters(3)`, a lambda parameter's
// `d: Meters`, a turbofish), though its constructor and its nested fns'
// signatures saw it. It answers nil for a block that declares no type.
func (c *checker) blockTypeRegistry(block *ast.Block) *TypeRegistry {
	if c.fa == nil || block == nil {
		return nil
	}
	var reg *TypeRegistry
	// A later declaration of a name the block declares already binds
	// nothing (buildBlockNestedTypes).
	binds := blockTypeDeclsBinding(block)
	for _, stmt := range block.Stmts {
		if !binds[stmt] {
			continue
		}
		var name string
		var line, col int
		switch n := stmt.(type) {
		case *ast.StructDef:
			name, line, col = n.Name, n.Line, n.Col
		case *ast.EnumDef:
			name, line, col = n.Name, n.Line, n.Col
		case *ast.TypeDef:
			name, line, col = n.Name, n.Line, n.Col
		case *ast.TypeAlias:
			name, line, col = n.Name, n.Line, n.Col
		case *ast.InterfaceDef:
			name, line, col = n.Name, n.Line, n.Col
		default:
			continue
		}
		sym := c.fa.Definitions[Pos{Line: line, Col: col}]
		if sym == nil || sym.Type == nil {
			continue
		}
		if reg == nil {
			reg = NewChildTypeRegistry(c.reg)
		}
		reg.Register(name, sym.Type)
	}
	return reg
}

// blockImportRegistry answers the registry a block with `import` statements
// is checked under: the enclosing one plus every type those imports bind,
// registered as newChecker registers a file-level import's. Without it a
// block-imported type is unknown to type annotations and to the
// type-qualified member check, so `Json.Number(1.5)` passed with no such
// variant. It answers nil for a block that imports nothing.
func (c *checker) blockImportRegistry(block *ast.Block) *TypeRegistry {
	return blockImportTypes(c.fa, c.reg, block)
}

// blockImportTypes is the registry over reg that holds every type the
// imports at the top of block bind, or nil when block imports nothing. The
// type builder resolves a block's own declarations and nested signatures
// under it (buildNestedFuncTypes), and the checker the block's statements,
// so `import b.B` then `struct Local { x: B }` names the imported B in both.
func blockImportTypes(fa *FileAnalysis, parent *TypeRegistry, block *ast.Block) *TypeRegistry {
	if fa == nil || block == nil || len(fa.BlockImportScopes) == 0 {
		return nil
	}
	var reg *TypeRegistry
	for _, stmt := range block.Stmts {
		imp, ok := stmt.(*ast.ImportStmt)
		if !ok {
			continue
		}
		scope := fa.BlockImportScopes[imp]
		if scope == nil {
			continue
		}
		if reg == nil {
			reg = NewChildTypeRegistry(parent)
		}
		// Sorted, so a name two imports bind registers the same declaration
		// on every run.
		names := make([]string, 0, len(scope.Symbols))
		for name, sym := range scope.Symbols {
			if sym.Node == ast.Node(imp) {
				names = append(names, name)
			}
		}
		sort.Strings(names)
		for _, name := range names {
			sym := scope.Symbols[name]
			real := sym
			for real.Resolved != nil {
				real = real.Resolved
			}
			switch real.Kind {
			case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
				if real.Type != nil {
					reg.Register(name, real.Type)
					registerQualifiedTypeMembers(reg, name, real)
				}
			case SymbolModule:
				registerQualifiedTypesFromScope(reg, name, moduleScopeOfSym(sym), nil)
			}
		}
	}
	return reg
}

func (c *checker) checkNonFinalExprStmt(stmt ast.Node, ty Type, isTail bool) {
	if isTail || ty == nil || isUnitLike(ty) || isInfallibleLike(ty) {
		return
	}
	es, ok := stmt.(*ast.ExprStmt)
	if !ok {
		return
	}
	if isIgnorableStatementExpr(es.Expr) {
		return
	}
	line, col := es.Line, es.Col
	if col == 0 {
		line, col = exprStartLineCol(es.Expr)
	}
	msg := fmt.Sprintf(
		"non-final expression has type %s, but only Unit results can be ignored — write `_ = ...` if intentional, use `dbg ...` to inspect it, or move it to the end to return it",
		ty)
	c.report(TypeError{Line: line, Col: col, Message: msg})
}

func isInfallibleLike(t Type) bool {
	return resolveTypeVar(t) == TypeInfallible
}

func isIgnorableStatementExpr(expr ast.Node) bool {
	switch e := expr.(type) {
	case *ast.Dbg:
		return true
	case *ast.Assertion:
		return !e.Check
	case *ast.With:
		return true
	case *ast.Binary:
		if e.Op != "|>" {
			return false
		}
		switch right := ungroupExpr(e.Right).(type) {
		case *ast.Dbg:
			return right.Expr == nil
		case *ast.Assertion:
			return !right.Check
		default:
			return false
		}
	default:
		return false
	}
}

func exprStartLineCol(n ast.Node) (int, int) {
	switch e := n.(type) {
	case *ast.Call:
		return exprStartLineCol(e.Func)
	case *ast.Unwrap:
		return exprStartLineCol(e.Expr)
	case *ast.Binary:
		return exprStartLineCol(e.Left)
	case *ast.Unary:
		return e.Line, e.Col
	case *ast.Is:
		return exprStartLineCol(e.Value)
	case *ast.Ascription:
		return exprStartLineCol(e.Value)
	case *ast.FieldAccess:
		return exprStartLineCol(e.Object)
	default:
		return nodeLineCol(n)
	}
}

// checkConcurrentBlock type-checks `concurrent { body }` — the
// structured-concurrency scope from spec §16. Semantically it's a
// lambda-shaped value: the body is a fresh expression scope whose
// last statement supplies the block's type, and `return`/`try`
// unwind to the block boundary (not the enclosing fn). The runtime
// behavior (task spawning, cancellation cascade, safe-point checks)
// is layered on by the VM and rt; layer 1 only needs the type-check
// path to reach end-to-end.
//
// A block names its scope (`concurrent scope`): one written without a name
// is the ConcurrentNeedsScopeCode error, with a fix that names it `scope`.
// The rules on tasks, that a bound handle is awaited and that a block's
// tasks and scope stay in it, are analysis/task_lifetime.go's, a separate
// pass after CheckTypes.
func (c *checker) checkConcurrentBlock(n *ast.ConcurrentBlock) Type {
	// `try` and `return` inside a concurrent block unwind to the block
	// boundary, not the enclosing fn, the same rule lambdas follow (Nomi
	// has no non-local returns). Push the boundary
	// before walking the body, restore on the way out.
	prevBoundary := c.tryBoundary
	c.tryBoundary = "concurrent"
	defer func() { c.tryBoundary = prevBoundary }()
	defer c.enterBoundaryExits()()

	// Clear `c.returnTy` for the duration of the body. The enclosing fn's
	// return type must not bleed into generic-call inference inside the
	// block: a `concurrent` block's tail expression flows up via its
	// binding's RHS, not via a `return` to the fn. Without this, an inner
	// `Task.await(...)` (whose return type is a generic `T`) gets `T` unified
	// against the fn's return type by checkGenericCall's "fall back to
	// enclosing return" fixup, which is the wrong direction here — the
	// block is a value, the fn return is the consumer of that value.
	prevReturnTy := c.returnTy
	c.returnTy = nil
	defer func() { c.returnTy = prevReturnTy }()

	if n.Scope != nil {
		c.checkBlockScopeName(n.Scope)
	} else {
		at := n.Col + len("concurrent")
		c.report(TypeError{
			Line:    n.Line,
			Col:     n.Col,
			EndLine: n.Line,
			EndCol:  at,
			Message: "a concurrent block names its scope: `concurrent scope`",
			Code:    ConcurrentNeedsScopeCode,
			Fix:     parser.Replace("Name the block's scope `scope`", n.Line, at, n.Line, at, " scope"),
		})
	}
	if n.Body == nil {
		return TypeUnit
	}
	bodyTy := c.checkBoundaryBody(func() Type { return c.checkBlockExpecting(n.Body, nil) }, n.Line, n.Col)
	if bodyTy == nil {
		return TypeUnit
	}
	return bodyTy
}

// ConcurrentNeedsScopeCode tags the error at a `concurrent` block that
// binds no name on its opening line. Its Fix inserts ` scope`.
const ConcurrentNeedsScopeCode = "concurrent-needs-scope"

// checkBlockScopeName types the name a `concurrent` block binds
// (`concurrent scope`): std::tasks' `Scope`, the value that names the
// block's tasks. The builder defined it in the body's scope.
func (c *checker) checkBlockScopeName(id *ast.Ident) {
	c.requireSnakeCase(id.Name, id.Line, id.Col, "binding name")
	ty := c.blockScopeType()
	if ty == nil {
		c.addError(id.Line, id.Col, "the name a `concurrent` block binds is a std::tasks `Scope`, and this program has no std::tasks")
		return
	}
	if sym := c.fa.Definitions[Pos{Line: id.Line, Col: id.Col}]; sym != nil && sym.Type == nil {
		sym.Type = ty
	}
	c.fa.recordExprType(id, ty)
}

// blockScopeType is std::tasks' `Scope`, from the module's own scope when
// this file is std/tasks and from the program's stdlib otherwise, or nil.
// Discovery builds std/tasks for a file with a named block (discovery.go).
func (c *checker) blockScopeType() Type {
	var scope *Scope
	if c.fa.Origin == stdTasksKey {
		scope = c.fa.ModuleScope
	} else if prog := c.fa.Program(); prog != nil {
		scope = prog.StdlibModuleScopes[strings.TrimPrefix(stdTasksKey, "std/")]
	}
	if scope == nil {
		return nil
	}
	sym := resolvedSymbol(scope.LookupLocal("Scope"))
	if sym == nil {
		return nil
	}
	return sym.Type
}

// tryUnwind is one early-exit site's contribution to an INFERRING
// `try` boundary (a `concurrent` block or a lambda), which is the only kind of
// boundary whose result type is not written down anywhere.
//
// Flavor is the operand's prelude enum name — a member of
// TryOperandTypeNames — and Err is the `Result`'s error type, nil for an
// `Option`. Line/Col locate the site so a diagnostic lands on it rather than on
// the block.
//
// Assertion marks the entries that are NOT `try` sites: an `assert` inside a
// `concurrent` block also propagates an `Err`, of `AssertionFailure`, and has
// contributed to this accumulator since it existed. It is flagged because the
// flavor/result check (checkInferredBoundaryFlavor) must speak only about
// `try`: a diagnostic reading "`try` cannot propagate…" pointed at an `assert`
// names a keyword the user did not write.
//
// An assertion inside a `concurrent` block exits the block as
// `Err(AssertionFailure)`, so checkInferredBoundaryFlavor requires the
// block's value to be a `Result`, and resolveBoundaryErr unifies its error
// side with AssertionFailure, as checkAssertionBoundaryAt does for a `fn`.
type tryUnwind struct {
	Flavor    string
	Err       Type
	Assertion bool
	Line, Col int
}

// checkBoundaryBody checks the body of a concurrent block, a lambda or a
// capture, by check, with fresh return and try accumulators. check answers
// the body's type. Explicit returns and fallthrough determine its result;
// try propagation must fit that result. Nested boundaries isolate both kinds
// of exit. line/col anchor the conflict diagnostic.
func (c *checker) checkBoundaryBody(check func() Type, line, col int) Type {
	prev := c.tryUnwinds
	prevReturns := c.returnUnwinds
	acc := []tryUnwind{}
	returns := []boundaryReturn{}
	c.tryUnwinds = &acc
	c.returnUnwinds = &returns
	bodyTy := check()
	c.tryUnwinds = prev
	c.returnUnwinds = prevReturns
	bodyTy = c.resolveBoundaryReturns(bodyTy, returns, line, col)
	// A callback body that produces no value, one that only `continue`s,
	// still has the result its callee declares, so its `try` sites must fit
	// that: a `try` in an `Iter.each` callback ending in `continue` has a
	// Unit result to propagate into, which spec §11 rejects.
	if bodyTy != nil && resolveTypeVar(bodyTy) == Type(TypeInfallible) &&
		c.returnTy != nil && !ContainsTypeParam(c.returnTy) && !containsTypeVar(c.returnTy) {
		c.resolveBoundaryErr(c.returnTy, acc, line, col)
		return bodyTy
	}
	return c.resolveBoundaryErr(bodyTy, acc, line, col)
}

// enterFunctionBoundary makes the function written in place whose body is
// checked next, a lambda or a capture, the boundary of each `try` and
// `return` in it (spec §11 *Propagating with `try`*), and answers the
// undo. A `try` there leaves that function, never the one around it, and
// the body is no exitless site's (enterBoundaryExits).
func (c *checker) enterFunctionBoundary() func() {
	prev := c.tryBoundary
	c.tryBoundary = "lambda"
	restoreExits := c.enterBoundaryExits()
	return func() {
		restoreExits()
		c.tryBoundary = prev
	}
}

// checkFunctionBody checks the body of a function written in place, a
// lambda or a capture, by check, inside its enterFunctionBoundary: result is
// the function's result where the position expecting it gives one, nil
// where nothing does, and each `try` and `return` in the body fits the
// result the body produces (checkBoundaryBody). line/col are the function's.
func (c *checker) checkFunctionBody(result Type, line, col int, check func() Type) Type {
	prev := c.returnTy
	c.returnTy = result
	defer func() { c.returnTy = prev }()
	return c.checkBoundaryBody(check, line, col)
}

// checkLambdaBody checks a lambda's body as a boundary (checkFunctionBody),
// its tail against expected (lambdaTailExpected). The type staged for the
// LAMBDA's own position, a function type, is not the body's: a `.Variant` in
// the body resolves against expected or reports that nothing names its enum,
// never against the callback type around it.
func (c *checker) checkLambdaBody(n *ast.Lambda, result, expected Type) Type {
	prevAt, prevEnum, prevCaptures := c.expectedAt, c.expectedEnum, c.captures
	// A capture in the body is no capture's inside: the lambda is the
	// function around it (captures.go).
	c.expectedAt, c.expectedEnum, c.captures = nil, nil, nil
	defer func() { c.expectedAt, c.expectedEnum, c.captures = prevAt, prevEnum, prevCaptures }()
	return c.checkFunctionBody(result, n.Line, n.Col, func() Type { return c.checkBlockExpecting(n.Body, expected) })
}

// lambdaTailExpected is the type a callback's body tail is checked against:
// the callee's declared result when it is concrete, so `fn a, b -> .Less` passed
// as a `(T, T) -> Ordering` resolves its dot variant as a fn body ending in
// `.Less` does. A result still holding a type parameter or an unsolved
// variable is nil: the body is what solves it, and checkLambdaExpecting
// unifies the body's type against it afterward. A Unit result is nil too: a
// callback for `Iter.each` may end in any expression and discard it.
func lambdaTailExpected(ret Type) Type {
	if ret == nil || ContainsTypeParam(ret) || containsTypeVar(ret) || isUnitLike(ret) {
		return nil
	}
	return ret
}

type boundaryReturn struct {
	ty        Type
	line, col int
	// isBreak marks an iteration callback's `break value`, which is
	// `return value` then stop (spec §13), so it joins the result as a
	// return does.
	isBreak bool
}

// A return statement diverges from its block, but its operand is a result of
// the enclosing boundary. Reconcile those values with the fallthrough result
// before checking the boundary's try propagation.
func (c *checker) resolveBoundaryReturns(bodyTy Type, returns []boundaryReturn, line, col int) Type {
	result := bodyTy
	declared := false
	// A concrete contextual result is the common target, including an interface
	// implemented by different return values. Generic contexts still infer from
	// the values; their unsolved parameters are not a concrete result choice.
	if len(returns) > 0 && c.returnTy != nil && !ContainsTypeParam(c.returnTy) && !containsTypeVar(c.returnTy) {
		result = c.returnTy
		declared = true
		returns = append([]boundaryReturn{{ty: bodyTy, line: line, col: col}}, returns...)
	}
	for _, ret := range returns {
		if ret.ty == nil || isInfallibleLike(ret.ty) {
			continue
		}
		if result == nil || isInfallibleLike(result) {
			result = ret.ty
			continue
		}
		if err := c.unify(result, ret.ty, nil); err != nil && !TypesEqual(result, ret.ty) {
			if declared && c.unifyInto(result, ret.ty, nil) == nil {
				// A value of a subtype returned where its ancestor is the
				// result converts up.
				continue
			}
			if joined := c.subtypeJoin(result, ret.ty); joined != nil && !declared {
				result = joined
				continue
			}
			if ret.isBreak {
				c.addError(ret.line, ret.col, c.typef(
					"break value type mismatch: the callback's result is %s, got %s", result, ret.ty))
			} else {
				c.addError(ret.line, ret.col, c.typef(
					"return type mismatch: boundary returns %s, got %s", result, ret.ty))
			}
		} else if !declared {
			result, _ = embedsJoin(result, ret.ty)
		}
	}
	return result
}

func (c *checker) recordBoundaryReturn(n *ast.Return, ty Type) {
	if c.returnUnwinds != nil {
		*c.returnUnwinds = append(*c.returnUnwinds, boundaryReturn{ty: ty, line: n.Line, col: n.Col})
	}
}

// resolveBoundaryErr applies spec §11's boundary rule to a boundary that
// INFERS its own result, which is the half checkTryBoundary cannot answer: a
// `concurrent` block and a lambda declare no result type, so the rule is
// checked against the result the body produced.
//
// bodyTy is the boundary's body/result type; unwinds are its `try` sites.
//
//   - Clause 1 and 2 (the result must be a `Result`/`Option`, and the flavors
//     must agree) are reported at the offending `try`. Without them a lambda
//     whose result is `Int` could carry a propagating `try` and hand an
//     `Err`/`None` to a caller expecting an `Int` — the same soundness hole
//     checkTryBoundary closes for a `fn`, reached through the boundary that has
//     no declaration to check against.
//   - Clause 3 (the error types) is the ORIGINAL behavior, unchanged: the
//     accumulated error types are unified together, then bound into the
//     result's error side when it is still an unresolved variable, or
//     validated against it when it is already concrete. This direction is why
//     `Ok(f()?)` in a `concurrent` block needs no annotation.
//
// A boundary with no `try` sites, and a nil bodyTy, pass through unchanged.
func (c *checker) resolveBoundaryErr(bodyTy Type, unwinds []tryUnwind, line, col int) Type {
	if len(unwinds) == 0 || bodyTy == nil {
		return bodyTy
	}
	rt, resultIsEnum := resolveTypeVar(bodyTy).(*EnumType)
	if !c.checkInferredBoundaryFlavor(bodyTy, rt, resultIsEnum, unwinds) {
		return bodyTy
	}
	// Only a `Result` boundary has an error side to resolve. An `Option` one
	// accumulated no error types, and a non-enum result reaches here only when
	// every accumulated entry was an ASSERTION (which the flavor check waves
	// through by design), so `rt` may legitimately be nil.
	if !resultIsEnum || !isStdType(rt, stdResultType) || len(rt.TypeArgs) != 2 {
		return bodyTy
	}
	errTypes := make([]Type, 0, len(unwinds))
	for _, u := range unwinds {
		if u.Err != nil {
			errTypes = append(errTypes, u.Err)
		}
	}
	if len(errTypes) == 0 {
		return bodyTy
	}
	// Unify the accumulated `try` error types together; a conflict means the
	// boundary's error type would be ambiguous, which is ill-typed.
	merged := errTypes[0]
	for _, e := range errTypes[1:] {
		if c.unify(merged, e, nil) != nil {
			c.addError(line, col, c.typef(
				"inconsistent error types in `try` expressions: %s vs %s", merged, e))
			return bodyTy
		}
	}
	// Bind the result's error side, or validate it if already concrete.
	errSide := resolveTypeVar(rt.TypeArgs[1])
	if _, isVar := errSide.(*TypeVar); isVar {
		_ = c.unify(errSide, merged, nil)
		// Collapse the bound variable to its concrete type in place, so
		// downstream uses see `Result<T, String>` rather than
		// `Result<T, ?var→String>` — matching what an explicit annotation
		// would have produced. (Some operand checks compare types without
		// following the TypeVar resolve chain.)
		rt.TypeArgs[1] = resolveTypeVar(rt.TypeArgs[1])
	} else if c.unify(errSide, merged, nil) != nil {
		c.addError(line, col, c.typef(
			"inconsistent error types in `try` expressions: %s vs %s", errSide, merged))
	}
	return bodyTy
}

// checkInferredBoundaryFlavor reports whether an inferring boundary's result
// can hold what its `try` sites propagate, emitting a diagnostic at the
// offending site when it cannot. Returns false when the caller must stop.
//
// Deliberately silent on two shapes rather than guessing:
//
//   - a result that is still an unresolved inference variable or a type
//     parameter — nothing has pinned it yet, and reporting here would beat
//     the position that will;
//   - `TypeInfallible`, which is what a body that only ever diverges produces
//     when nothing declares its result. Explicit return and break values have
//     already contributed to the result through resolveBoundaryReturns, and a
//     callback whose callee declares a concrete result is checked against that
//     result instead (checkBoundaryBody).
//
// The Infallible test is POINTER IDENTITY and not TypesEqual, and that is the
// bug this function shipped with for one build: `TypesEqual` implements
// Infallible as a BOTTOM type (types.go: "Infallible is compatible with
// everything"), so `TypesEqual(anything, TypeInfallible)` is true and the
// guard swallowed every boundary it was meant to wave through only the
// divergent ones. Found because it silenced
// TestTryErrInference_ConflictingTryErrTypes_Rejected.
func (c *checker) checkInferredBoundaryFlavor(bodyTy Type, rt *EnumType, resultIsEnum bool, unwinds []tryUnwind) bool {
	resolved := resolveTypeVar(bodyTy)
	switch resolved.(type) {
	case *TypeVar, *TypeParam_:
		return false
	}
	if resolved == Type(TypeInfallible) {
		return false
	}
	// An assertion exits its boundary as `Err(AssertionFailure)`, like a
	// `try`, so a `concurrent` block holding one must produce a `Result`.
	// Its error side is unified with AssertionFailure below.
	if !resultIsEnum || !isStdType(rt, stdResultType) {
		for _, u := range unwinds {
			if u.Assertion {
				c.addError(u.Line, u.Col, fmt.Sprintf(
					"an assertion inside a concurrent block exits the block with Err(AssertionFailure), "+
						"but the block's value is %s: end the block with a Result<_, AssertionFailure> "+
						"(`Ok(...)`), or move the assertion out of the block", bodyTy))
				return false
			}
		}
	}
	// Only `try` sites are policed below.
	tries := make([]tryUnwind, 0, len(unwinds))
	for _, u := range unwinds {
		if !u.Assertion {
			tries = append(tries, u)
		}
	}
	if len(tries) == 0 {
		return true
	}
	kind := "lambda"
	if c.tryBoundary == "concurrent" {
		kind = "concurrent block"
	}
	if !resultIsEnum || !isTryOperandName(rt.Name) {
		u := tries[0]
		c.addError(u.Line, u.Col, fmt.Sprintf(
			"`try` cannot propagate %s %s out of a %s whose result is %s: the %s must produce a Result or an Option",
			ArticleFor(u.Flavor), u.Flavor, kind, bodyTy, kind))
		return false
	}
	for _, u := range tries {
		if u.Flavor == rt.Name {
			continue
		}
		c.addError(u.Line, u.Col, fmt.Sprintf(
			"`try` on %s %s cannot propagate out of a %s whose result is %s: the %s must produce %s %s",
			ArticleFor(u.Flavor), u.Flavor, kind, bodyTy, kind, ArticleFor(u.Flavor), u.Flavor))
		return false
	}
	return true
}

// checkDefer type-checks `defer call(...)` and `defer on error call(...)`.
// The error-only form in a function whose result can carry no failure
// would run only on a trap, so it is refused there.
func (c *checker) checkDefer(n *ast.Defer) Type {
	if n.OnError && strings.HasPrefix(c.tryBoundary, "fn ") && c.returnTy != nil {
		ret := resolveTypeVar(c.returnTy)
		if _, isParam := ret.(*TypeParam_); !isParam && !propagatesInto(ret) {
			c.report(TypeError{Line: n.Line, Col: n.Col, Code: DeferOnErrorNoFailureCode, Message: fmt.Sprintf(
				"`defer on error` runs only when `%s` fails, and it returns %s, which carries no failure; write `defer`",
				c.currentFnName, ret)})
		}
	}
	call, ok := n.Call.(*ast.Call)
	if !ok {
		c.addError(n.Line, n.Col, "`defer` requires a function call")
		if n.Call != nil {
			c.checkNode(n.Call)
		}
		return TypeUnit
	}
	callTy := c.checkCall(call, nil)
	c.fa.recordExprType(call, callTy)
	if callTy != nil && !TypesEqual(resolveTypeVar(callTy), TypeUnit) {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"`defer` call must return Unit, got %s", callTy))
	}
	return TypeUnit
}

func (c *checker) checkAssertion(n *ast.Assertion) Type {
	if n.Expr == nil {
		kw := assertionKeyword(n)
		c.addError(n.Line, n.Col, fmt.Sprintf("`%s` requires an expression", kw))
		return nil
	}
	ty := c.checkNode(n.Expr)
	return c.checkAssertionSubject(n, ty)
}

func (c *checker) checkAssertionSubject(n *ast.Assertion, ty Type) Type {
	kw := assertionKeyword(n)
	successTy, ok := c.assertionSuccessType(ty, n.Refute, n.Line, n.Col)
	if ty != nil && !ok {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"`%s` expects Bool, Result, Option, or Assertable, got %s", kw, ty))
	}
	if n.Check {
		resultTy := c.resultType(successTy, c.assertionFailureType())
		c.registerAssertionHoverAt(n.Line, n.Col, n, kw, ty, successTy, resultTy)
		return resultTy
	}
	c.registerAssertionHoverAt(n.Line, n.Col, n, kw, ty, successTy, successTy)
	if c.subtestsRow != nil {
		// The failure ends the row it is in, which the statement collects.
		c.subtestsRowAsserts = true
		return successTy
	}
	if c.tryUnwinds != nil && c.tryBoundary != "lambda" {
		*c.tryUnwinds = append(*c.tryUnwinds, tryUnwind{
			Flavor: "Result", Err: c.assertionFailureType(), Assertion: true,
			Line: n.Line, Col: n.Col,
		})
	} else {
		c.checkAssertionBoundary(n, kw)
	}
	return successTy
}

func assertionKeyword(n *ast.Assertion) string {
	if n.Check {
		return "check"
	}
	if n.Refute {
		return "refute"
	}
	return "assert"
}

func (c *checker) assertionSuccessType(ty Type, refute bool, line, col int) (Type, bool) {
	if ty == nil {
		return TypeUnit, true
	}
	if TypesEqual(ty, TypeBool) {
		return TypeBool, true
	}
	if et, ok := resolveTypeVar(ty).(*EnumType); ok {
		switch {
		case isStdType(et, stdResultType):
			if len(et.TypeArgs) >= 2 {
				return ty, true
			}
		case isStdType(et, stdOptionType):
			if len(et.TypeArgs) >= 1 {
				return ty, true
			}
		}
	}
	if c.typeImplementsInterface(ty, "Assertable", OriginUnresolved, c.site(line, col, RecordingKindInterfaceTypedParam)) {
		return ty, true
	}
	return TypeUnit, false
}

func (c *checker) registerAssertionHoverAt(line, col int, node ast.Node, kw string, inputTy, successTy, resultTy Type) {
	if line <= 0 || inputTy == nil {
		return
	}
	c.fa.References[Pos{Line: line, Col: col}] = &Symbol{
		Name: kw,
		Kind: SymbolAssertion,
		Pos:  Pos{Line: line, Col: col},
		Node: node,
		Span: len(kw),
		Assertion: &AssertionInfo{
			Keyword:   kw,
			InputTy:   inputTy,
			SuccessTy: successTy,
			ResultTy:  resultTy,
			Boundary:  c.tryBoundary,
		},
	}
}

func (c *checker) checkDbg(n *ast.Dbg) Type {
	if n.Expr == nil {
		c.addError(n.Line, n.Col, "`dbg` requires an expression unless it is used as a pipe stage")
		return nil
	}
	return c.noteDbg(n, c.checkNode(n.Expr))
}

func (c *checker) checkDbgExpecting(n *ast.Dbg, expected Type) Type {
	if n.Expr == nil {
		c.addError(n.Line, n.Col, "`dbg` requires an expression unless it is used as a pipe stage")
		return nil
	}
	return c.noteDbg(n, c.checkNodeExpecting(n.Expr, expected))
}

// noteDbg notes n, a `dbg` that renders a value of type t as
// `Debug.inspect` does (operatorSubject), and answers t: its operator use,
// and the demand of Debug at t that the call makes, so the where bounds of
// a written `impl Debug` it reaches are met.
func (c *checker) noteDbg(n *ast.Dbg, t Type) Type {
	c.operatorUses = append(c.operatorUses, n)
	c.recordBoundConformance(t, "Debug", OriginUnresolved, c.site(n.Line, n.Col, RecordingKindCallSite))
	return t
}

func (c *checker) checkAssertionBoundary(n *ast.Assertion, kw string) {
	c.checkAssertionBoundaryAt(n.Line, n.Col, kw)
}

func (c *checker) checkAssertionBoundaryAt(line, col int, kw string) {
	if c.rejectExitlessExit(kw, line, col) {
		return
	}
	// A lambda is a boundary of its own — `assert` unwinds to it exactly as
	// `return` does — so the failure becomes the lambda's *value*, and
	// whatever invoked the lambda decides what happens to it. For
	// `Iter.each` and friends that decision is to discard it, and since a
	// callback typed `-> Unit` accepts any result, nothing downstream
	// objects either. The assertion then passes no matter what it says,
	// which is worse than not writing it at all.
	//
	// Checked ahead of the return-type rule because a lambda's return type
	// is often inferred as something plausible; the problem is the boundary,
	// not the type.
	if c.tryBoundary == "lambda" {
		c.addError(line, col, fmt.Sprintf(
			"`%s` inside a lambda becomes the lambda's return value instead of failing "+
				"the test, and the caller discards it — move it out of the lambda, or "+
				"have the lambda return what you want to assert about", kw))
		return
	}
	returnTy := c.returnTy
	if returnTy == nil && c.currentFnName != "" {
		returnTy = TypeUnit
	}
	if returnTy == nil {
		return
	}
	errTy := c.assertionFailureType()
	rt, ok := resolveTypeVar(returnTy).(*EnumType)
	if !ok || !isStdType(rt, stdResultType) || len(rt.TypeArgs) != 2 {
		c.addError(line, col, fmt.Sprintf(
			"`%s` can return AssertionFailure, but the enclosing function returns %s", kw, returnTy))
		return
	}
	if c.unify(rt.TypeArgs[1], errTy, nil) != nil {
		c.addError(line, col, fmt.Sprintf(
			"`%s` can return AssertionFailure, but the enclosing function returns Result<_, %s>",
			kw, rt.TypeArgs[1]))
	}
}

func (c *checker) resultType(okTy, errTy Type) Type {
	if c.reg != nil {
		if et, ok := c.reg.Lookup("Result").(*EnumType); ok {
			return &EnumType{
				Origin:           et.Origin,
				Name:             et.Name,
				Variants:         et.Variants,
				TypeParams:       et.TypeParams,
				TypeParamDefs:    et.TypeParamDefs,
				TypeArgs:         []Type{okTy, errTy},
				Opaque:           et.Opaque,
				OwningSourceFile: et.OwningSourceFile,
			}
		}
	}
	if c.fa != nil && c.fa.ModuleScope != nil {
		if sym := c.lookupEnumSymByName("Result"); sym != nil {
			if et, ok := sym.Type.(*EnumType); ok {
				return &EnumType{
					Origin:           et.Origin,
					Name:             et.Name,
					Variants:         et.Variants,
					TypeParams:       et.TypeParams,
					TypeParamDefs:    et.TypeParamDefs,
					TypeArgs:         []Type{okTy, errTy},
					Opaque:           et.Opaque,
					OwningSourceFile: et.OwningSourceFile,
				}
			}
		}
	}
	return stdResultShape(okTy, errTy)
}

// stdResultShape is std's `Result` at okTy and errTy, named by its
// identity (stdResultType) with no declaration loaded: the type a `try`
// operand is expected to have, and a Result the checker makes where
// std/results is not in the build.
func stdResultShape(okTy, errTy Type) *EnumType {
	return &EnumType{Origin: stdResultType.Module, Name: stdResultType.Name, TypeArgs: []Type{okTy, errTy}}
}

// assertionFailureType is the ERROR side of an assertion's Result: what
// `testing.check` returns as `Err`, and what a `try`-propagated `assert`
// carries.
//
// The CANONICAL declaration wins over every scope, and that is the fix rather
// than a preference. std/testing declares
// `check<T>(subject: T): Result<T, AssertionFailure>` and that name is resolved
// in std/testing's scope, which imports std/assertions.AssertionFailure — the
// calling file's scope is not asked at the declaration and must not be asked
// here. Consulting it made a caller's own `struct AssertionFailure` retype
// check's error, so a field read on it type-checked and then died at run time;
// see analysis.TypeAssertionFailure.
//
// The two scope lookups are retained BELOW the canonical one for the builds
// that have no std — unit tests over a hand-built registry, where
// TypeAssertionFailure is still the fallback PrimitiveType and a registry entry
// is the only real answer available.
func (c *checker) assertionFailureType() Type {
	if _, unresolved := TypeAssertionFailure.(*PrimitiveType); !unresolved {
		return TypeAssertionFailure
	}
	if c.reg != nil {
		if ty := c.reg.Lookup("AssertionFailure"); ty != nil {
			return ty
		}
	}
	if c.fa != nil && c.fa.ModuleScope != nil {
		if sym := c.fa.ModuleScope.Lookup("AssertionFailure"); sym != nil && sym.Type != nil {
			return sym.Type
		}
	}
	return TypeAssertionFailure
}

func (c *checker) checkTestDecl(n *ast.TestDecl) Type {
	return c.checkTestDeclWithContext(n, TypeUnit)
}

func (c *checker) checkAttachedTests(n ast.Node) {
	for _, t := range attachedTestsOf(n) {
		if t.Body == nil {
			continue
		}
		prevAttachedTestScope := c.attachedTestScope
		prevBoundaryOverride := c.testBoundaryOverride
		line, col := nodeLineCol(n)
		if c.fa != nil {
			c.attachedTestScope = c.fa.ScopeAt(Pos{Line: line, Col: col})
		}
		c.testBoundaryOverride = "attached test for " + attachedTestBoundaryOwnerName(n)
		name := "//! test"
		c.checkTestDecl(&ast.TestDecl{
			Name: name,
			Body: t.Body,
			Line: t.Line,
			Col:  t.Col,
		})
		c.attachedTestScope = prevAttachedTestScope
		c.testBoundaryOverride = prevBoundaryOverride
	}
}

func attachedTestBoundaryOwnerName(n ast.Node) string {
	switch v := n.(type) {
	case *ast.FuncDef:
		return v.Name
	case *ast.ExternFunc:
		return v.Name
	case *ast.StructDef:
		return v.Name
	case *ast.EnumDef:
		return v.Name
	case *ast.TypeDef:
		return v.Name
	case *ast.ExternType:
		return v.Name
	case *ast.TypeAlias:
		return v.Name
	case *ast.InterfaceDef:
		return v.Name
	case *ast.ImplBlock:
		return "impl"
	case *ast.ImplConformance:
		return "impl"
	case *ast.OnceBinding:
		return v.Name
	default:
		return "declaration"
	}
}

func attachedTestsOf(n ast.Node) []ast.AttachedTest { return ast.AttachedTestsOf(n) }

// checkTestClock type-checks a `clock …` declaration against
// `testing.Clock`.
//
// Staging the expected enum is what lets the `.Virtual` shorthand resolve
// without naming the type, and it is also what makes every other
// spelling behave like ordinary Nomi: `Clock.Virtual` needs std/testing
// imported, a misspelled variant is an unknown-variant error, and a
// non-clock expression is a type mismatch. The alternative considered was
// resolving the variant syntactically in the test runner, which would
// have accepted `Clock.Virtual` with no import at all — a reference that
// only looked like one.
func (c *checker) checkTestClock(n *ast.TestDecl) {
	if n.Clock == nil {
		return
	}
	et, ok := c.lookupClockEnum()
	if !ok {
		// The enum is only in the registry once std/testing is imported.
		// Skipping the check when it is absent would make `clock` the one
		// place in Nomi where a name resolves out of thin air, so require
		// the import instead.
		c.addError(n.ClockLine, n.ClockCol,
			"clock needs the Clock type in scope — add `std/testing.Clock` to your imports")
		return
	}
	ty := c.checkNodeExpecting(n.Clock, et)
	if ty == nil {
		return // the expression already reported its own error
	}
	if got, ok := ty.(*EnumType); !ok || !TypesEqual(got, et) {
		c.addError(n.Clock.LineNum(), n.ClockCol, fmt.Sprintf(
			"clock must be a %s, got %s — write `clock Clock.Virtual` or `clock Clock.System`",
			et.Name, typeString(ty)))
	}
}

func (c *checker) lookupClockEnum() (*EnumType, bool) {
	if et, ok := c.reg.Lookup("Clock").(*EnumType); ok {
		return et, true
	}
	if et, ok := c.reg.Lookup("testing.Clock").(*EnumType); ok {
		return et, true
	}
	return nil, false
}

func (c *checker) checkTestDeclWithContext(n *ast.TestDecl, contextTy Type) Type {
	if n.NameLine > 0 && strings.TrimSpace(n.Name) == "" {
		// A test report names each case, and a group's name prefixes its
		// cases', so a blank name would report nothing a reader can find.
		msg := "a test name must not be empty; name the test for what it checks, such as `test \"parses a date\"`"
		if n.Group {
			msg = "a `group` name must not be empty; name the group for what its tests share, such as `group \"dates\"`"
		}
		c.addError(n.NameLine, n.NameCol, msg)
	}
	if n.Group {
		if n.Subtests != nil {
			c.checkGroupSubtests(n.Subtests)
		}
		c.checkTestClock(n)
		if n.Boot != nil {
			c.checkTestBoot(n)
		}
		var groupContextTy Type = TypeUnit
		if n.Setup != nil {
			// A setup body runs inside each case it serves, so a `try` or an
			// assertion in it ends that case, as one in the case's body does.
			// A `return value` in it ends the setup with that value, as a
			// lambda's does, so its result joins the tail with every return.
			prevBoundary := c.tryBoundary
			prevReturns, prevReturnTy := c.returnUnwinds, c.returnTy
			returns := []boundaryReturn{}
			c.tryBoundary = fmt.Sprintf("setup of group %q", n.Name)
			prevSetup := c.setupBoundary
			c.setupBoundary = c.tryBoundary
			c.returnUnwinds, c.returnTy = &returns, nil
			groupContextTy = c.checkNode(n.Setup)
			c.tryBoundary = prevBoundary
			c.setupBoundary = prevSetup
			c.returnUnwinds, c.returnTy = prevReturns, prevReturnTy
			line, col := n.SetupLine, n.SetupCol
			if line <= 0 {
				line, col = nodeLineCol(n.Setup)
			}
			groupContextTy = c.resolveBoundaryReturns(groupContextTy, returns, line, col)
			if groupContextTy == nil {
				groupContextTy = TypeUnit
			}
			c.registerTestSetupHover(n, TypeUnit, groupContextTy)
		}
		c.registerTestDeclHover(n, TypeUnit, groupContextTy)
		if n.Body != nil {
			for _, stmt := range n.Body.Stmts {
				if child, ok := stmt.(*ast.TestDecl); ok {
					c.checkTestDeclWithContext(child, groupContextTy)
				}
			}
		}
		return TypeUnit
	}
	var testInputTy Type = TypeUnit
	if n.ContextPattern != nil {
		// The pattern binds the group's setup value, which has one shape,
		// so it must match whatever that value is.
		c.checkParamPatternRefutable(n.ContextPattern, contextTy, func(line, col int, _ string) {
			c.addError(line, col, refutableTestPatternMsg)
		})
		c.checkPattern(n.ContextPattern, contextTy)
		testInputTy = contextTy
	}
	if c.testBoundaryOverride == "" {
		c.registerTestDeclHover(n, testInputTy, TypeUnit)
	}
	prevBoundary := c.tryBoundary
	c.tryBoundary = fmt.Sprintf("test %q", n.Name)
	if c.testBoundaryOverride != "" {
		c.tryBoundary = c.testBoundaryOverride
	}
	defer func() { c.tryBoundary = prevBoundary }()
	c.checkBlock(n.Body)
	c.checkReleases(n.Body, nil, true, true, false)
	return TypeUnit
}

// refutableTestPatternMsg rejects a test pattern that may not match its
// group's setup value.
const refutableTestPatternMsg = "a test's pattern must match every setup value; bind it with a name or an irrefutable pattern and match it in the body"

// checkTestBoot checks a group's `boot` line: a call to an entry file's boot.
// The call is checked as an ordinary call against the boot's signature, so
// `boot server.boot()` needs a boot with no parameter or a defaulted one, and
// `boot server.boot(startup)` one whose parameter takes a Startup.
func (c *checker) checkTestBoot(n *ast.TestDecl) {
	call, ok := n.Boot.(*ast.Call)
	if !ok {
		c.addError(n.BootLine, n.BootCol, "`boot` in a `group` calls an entry's boot, such as `boot server.boot(startup)`")
		c.checkNode(n.Boot)
		return
	}
	c.checkNode(call)
	if TestGroupBoot(c.fa, n) == nil {
		c.addError(n.BootLine, n.BootCol, fmt.Sprintf(
			"`boot` in a `group` calls an entry's boot, the `fn boot` of a file that defines `fn main`, such as `boot server.boot(startup)`; %s is not one",
			"`"+calleeText(call.Func)+"`"))
	}
}

// calleeText spells a call's callee as written, for a diagnostic.
func calleeText(n ast.Node) string {
	switch v := n.(type) {
	case *ast.Ident:
		return v.Name
	case *ast.TypeIdent:
		return v.Name
	case *ast.FieldAccess:
		if v.Field == nil {
			return calleeText(v.Object)
		}
		return calleeText(v.Object) + "." + v.Field.Name
	}
	return "?"
}

// spellsUnknown reports whether text, as calleeText spells a node, has a
// part calleeText could not spell. A part is never only a name's `?`.
func spellsUnknown(text string) bool {
	return slices.Contains(strings.Split(text, "."), "?")
}

func (c *checker) registerTestDeclHover(n *ast.TestDecl, inputTy, outputTy Type) {
	if n.Line <= 0 {
		return
	}
	kw := "test"
	if n.Group {
		kw = "group"
	}
	c.fa.References[Pos{Line: n.Line, Col: n.Col}] = &Symbol{
		Name: kw,
		Kind: SymbolTestDecl,
		Pos:  Pos{Line: n.Line, Col: n.Col},
		Span: len(kw),
		TestDecl: &TestDeclInfo{
			Keyword:    kw,
			Name:       n.Name,
			InputTy:    inputTy,
			OutputTy:   outputTy,
			Group:      n.Group,
			HasSetup:   n.Setup != nil,
			HasContext: n.ContextPattern != nil,
		},
	}
}

// TestGroupSetupType is the type the checker gave group t's `setup`: the join
// of its tail value and its `return` values. It is nil when t has no setup or
// the checker recorded none.
func TestGroupSetupType(fa *FileAnalysis, t *ast.TestDecl) Type {
	if fa == nil || t == nil || t.Setup == nil || t.SetupLine <= 0 {
		return nil
	}
	sym := fa.References[Pos{Line: t.SetupLine, Col: t.SetupCol}]
	if sym == nil || sym.TestSetup == nil {
		return nil
	}
	return sym.TestSetup.OutputTy
}

func (c *checker) registerTestSetupHover(n *ast.TestDecl, inputTy, outputTy Type) {
	if n.SetupLine <= 0 {
		return
	}
	c.fa.References[Pos{Line: n.SetupLine, Col: n.SetupCol}] = &Symbol{
		Name: "setup",
		Kind: SymbolTestSetup,
		Pos:  Pos{Line: n.SetupLine, Col: n.SetupCol},
		Span: len("setup"),
		TestSetup: &TestSetupInfo{
			InputTy:  inputTy,
			OutputTy: outputTy,
			Group:    n.Name,
		},
	}
}

// checkBlockExpectingReturn checks a function body block, pushing the
// declared return type (c.returnTy) into the trailing expression so
// expected-type-aware nodes (list literals with `embeds` subtype coercion,
// lambdas needing param inference) see the context. Earlier statements are
// checked normally — they aren't the value the function returns.
func (c *checker) checkBlockExpectingReturn(block *ast.Block) Type {
	if block == nil {
		return TypeUnit
	}
	if c.returnTy == nil || len(block.Stmts) == 0 {
		return c.checkBlock(block)
	}
	defer c.enterBlock(block)()
	var undo []func()
	defer func() { undoNarrowings(undo) }()
	var last Type = TypeUnit
	for i, stmt := range block.Stmts {
		if i == len(block.Stmts)-1 {
			if es, ok := stmt.(*ast.ExprStmt); ok {
				if isUnitLike(c.returnTy) && EndsInDbg(es.Expr) {
					// A Unit body may end in a `dbg` observation: the value
					// dbg passes through is discarded, as it is for a dbg
					// statement before the end. Nothing expects its type,
					// so the operand is checked on its own.
					c.checkNode(es.Expr)
					last = TypeUnit
					continue
				}
				last = c.checkNodeExpecting(es.Expr, c.returnTy)
				continue
			}
		}
		last = c.checkStmtUnexpected(stmt)
		if i < len(block.Stmts)-1 {
			undo = c.blockNarrowings(stmt, undo)
		}
		c.checkNonFinalExprStmt(stmt, last, false)
	}
	return c.blockResult(block, last)
}

// blockResult is the type of block, whose last statement has the type
// last: Infallible when that statement always leaves by `return`, `break`
// or `continue` through an operand it always evaluates (leaves), whatever
// type it has as a statement, since nothing reads the block's value. A
// `defer`, a binding or a call with such an operand is a Unit statement,
// and a body ending in one returns in every path.
func (c *checker) blockResult(block *ast.Block, last Type) Type {
	n := len(block.Stmts)
	if n == 0 || last == nil || isInfallibleLike(last) {
		return last
	}
	if c.fa.leaves(block.Stmts[n-1], false)&(exitReturn|exitBreak|exitContinue) != 0 {
		return TypeInfallible
	}
	return last
}

// EndsInDbg reports whether expr is a `dbg` observation: `dbg x`, or a pipe
// whose last stage is a bare `dbg` (`x |> f() |> dbg`). A Unit body may end
// in one, and its value is discarded.
func EndsInDbg(expr ast.Node) bool {
	switch e := expr.(type) {
	case *ast.Dbg:
		return e.Expr != nil
	case *ast.Binary:
		if e.Op != "|>" {
			return false
		}
		dbg, ok := ungroupExpr(e.Right).(*ast.Dbg)
		return ok && dbg.Expr == nil
	}
	return false
}

// checkBlockExpecting checks a block, pushing `expected` into its trailing
// expression — the mirror of checkBlockExpectingReturn for an arbitrary expected
// type rather than the function return. Used for case/if arm bodies so a generic
// constructor in the tail (`{ ...; Ok(.Guess(n)) }`) sees the expected type and
// can resolve a dot-leading variant.
func (c *checker) checkBlockExpecting(block *ast.Block, expected Type) Type {
	if block == nil {
		return TypeUnit
	}
	if expected == nil || len(block.Stmts) == 0 {
		return c.checkBlock(block)
	}
	defer c.enterBlock(block)()
	var undo []func()
	defer func() { undoNarrowings(undo) }()
	var last Type = TypeUnit
	for i, stmt := range block.Stmts {
		if i == len(block.Stmts)-1 {
			if es, ok := stmt.(*ast.ExprStmt); ok {
				last = c.checkNodeExpecting(es.Expr, expected)
				continue
			}
		}
		last = c.checkStmtUnexpected(stmt)
		if i < len(block.Stmts)-1 {
			undo = c.blockNarrowings(stmt, undo)
		}
		c.checkNonFinalExprStmt(stmt, last, false)
	}
	return c.blockResult(block, last)
}

// checkNodeExpecting checks a node with an expected type pushed down.
// For most nodes this delegates to checkNode; the key case is *ast.Lambda
// where the expected FuncType supplies parameter types for unannotated params.
//
// Dot-leading variant resolution piggy-backs on this hook: when the
// expected type is an *EnumType, we stage it on c.expectedEnum (defer-
// restored) so any `.Variant` / `.Variant{...}` / `.Variant(...)` inside
// the subtree can read it. The field persists through nested checkNode
// recursion, which is how propagation through transparent constructs
// (case/if arms, blocks, generic-fn args with returns unified to the
// outer expected) works automatically — those constructs call checkNode
// on inner expressions without re-pushing an expected type, so the
// outer expectedEnum remains visible at the leaf.
func (c *checker) checkNodeExpecting(node ast.Node, expected Type) Type {
	if td := c.fa.AsTodo(node); td != node {
		// A bare `todo` naming no binding: the placeholder is checked, and
		// the identifier the tree holds gets its records too.
		ty := c.checkNodeExpecting(td, expected)
		if expected != nil {
			c.fa.recordExpectedType(node, expected)
		}
		c.fa.recordExprType(node, ty)
		return ty
	}
	if expected != nil {
		c.fa.recordExpectedType(node, expected)
	}
	c.exprStack = append(c.exprStack, node)
	defer func() { c.exprStack = c.exprStack[:len(c.exprStack)-1] }()
	mark := len(c.errors)
	ty := c.endRefused(node, mark, c.rangeTyped(node, c.rejectKeyWithoutEquality(node, c.strayTyped(node, c.checkNodeExpectingType(node, expected)))))
	c.fa.recordExprType(node, ty)
	// A value whose range proves the subtype expected is one (ranges.go).
	if proven := c.provenSubtype(node, ty, expected); proven != nil {
		ty = proven
		c.fa.recordExprType(node, ty)
	}
	// A callback takes its source's elements as the position passes them
	// where their range proves its parameter's subtype (element_ranges.go).
	if passed := c.callbackAsPassed(node, ty, expected); passed != nil {
		ty = passed
		c.fa.recordExprType(node, ty)
	}
	return ty
}

// checkNodeExpectingType is checkNodeExpecting before the Set and Map key
// check.
func (c *checker) checkNodeExpectingType(node ast.Node, expected Type) Type {
	if node == nil {
		return nil
	}
	if ty, ok := c.takeCheckedSlot(node); ok {
		return ty
	}
	if expected == nil {
		return c.checkNode(node)
	}
	if capture, ok := node.(*ast.Capture); ok {
		return c.checkCapture(capture, expected)
	}
	if ty, ok := c.checkTypeWitnessExpr(node, expected); ok {
		return ty
	}

	// Stage expected type for dot-leading variant resolution. Always push
	// when expected is non-nil (the fast-path above handled nil); the
	// expectedEnum cache is set only when expected is an EnumType, or a
	// subtype of one, whose value is the enum's: `.Circle(r)` where a
	// subtype of Shape is expected is Shape's variant.
	prevAt := c.expectedAt
	prevEnum := c.expectedEnum
	c.expectedAt = expected
	c.expectedEnum, _ = resolveTypeVar(SubtypeBase(expected)).(*EnumType)
	defer func() {
		c.expectedAt = prevAt
		c.expectedEnum = prevEnum
	}()

	// A field accessor `.name` is typed from the expected function type's
	// parameter (field_accessor.go).
	if acc, ok := node.(*ast.FieldAccessor); ok {
		return c.checkFieldAccessor(acc, expected)
	}
	// A string literal where a type with a CheckedLiteral impl is expected
	// is that type's literal (target_literal.go).
	if ty, ok := c.checkTargetTypedLiteral(node, expected); ok {
		return ty
	}
	if rl, ok := node.(*ast.RangeLit); ok {
		return c.checkRangeLit(rl, expected)
	}
	// A literal where a subtype is expected is that subtype, its
	// rules evaluated when the program is compiled (subtype_check.go).
	if dt := subtypeOf(expected); dt != nil && (subtypeLiteral(node) || c.writesBaseLiteral(node, dt)) {
		return c.checkSubtypeLiteral(node, dt)
	}
	// Dot-leading variant at expression position resolves via the
	// staged expected enum. Handled before the generic switch so the
	// resolution sees the freshly-staged c.expectedEnum (which may have
	// just been set above, when expected is *EnumType).
	if dv, ok := node.(*ast.DotVariant); ok {
		ty := c.checkDotVariant(dv)
		return c.rejectVariantValue(dv, ty)
	}
	if pc, ok := node.(*ast.SubtypeParentCheck); ok {
		return c.checkSubtypeParentCheck(pc, expected)
	}
	// A number literal where a Byte, a Float or a Decimal is expected is
	// one (number_literal.go).
	if lt := literalNumberType(expected); lt != nil {
		if _, grouped := node.(*ast.GroupedExpr); !grouped && numericLiteral(node) {
			return c.checkNumberLiteral(node, lt)
		}
	}

	switch n := node.(type) {
	case *ast.Ident, *ast.TypeIdent, *ast.FieldAccess:
		// A generic function or constructor named as a value is
		// instantiated against the expected function type
		// (generic_func_ref.go).
		prevRef := c.funcRefNode
		c.funcRefNode = n
		ty := c.checkNode(n)
		c.funcRefNode = prevRef
		return c.instantiateFuncRef(n, c.defaultFilledFuncValue(n, ty, expected), expected)
	case *ast.GroupedExpr:
		return c.checkNodeExpecting(n.Expr, expected)
	case *ast.With:
		return c.checkWith(n)
	case *ast.Call:
		// Forward the expected type so a generic constructor's argument slots see
		// the concrete payload type (e.g. `.Quit` in `Result.Ok(.Quit)`).
		return c.checkCall(n, expected)
	case *ast.Binary:
		// Forward the expected type so a generic pipe tail (`n |> Result.Ok()`)
		// can pin a return param the piped arg leaves free, and arithmetic of
		// literals alone gives it to its literals (number_literal.go).
		return c.checkBinary(n, expected)
	case *ast.Unary:
		return c.checkUnary(n, expected)
	case *ast.Case:
		// A case in expected position pushes that expectation into each arm body,
		// so `case … { … -> Ok(.Quit) }` resolves the construction per arm.
		return c.checkCase(n, expected)
	case *ast.TryOp:
		return c.checkTryOpExpecting(n, expected)
	case *ast.Block:
		// A block in expected position pushes it into the trailing expression.
		return c.checkBlockExpecting(n, expected)
	case *ast.If:
		// An if in expected position pushes it into each branch.
		return c.checkIf(n, expected)
	case *ast.Dbg:
		return c.checkDbgExpecting(n, expected)
	case *ast.Todo, *ast.Unreachable:
		return TypeInfallible
	case *ast.Lambda:
		expectedFT, ok := expected.(*FuncType)
		if !ok {
			// A type expected here that is not a function's (`f: Int =
			// fn x -> ...`) is the mismatch the position reports; an unknown
			// parameter type is not a second error.
			switch expected.(type) {
			case nil, *TypeVar, *TypeParam_:
				return c.checkLambda(n, true)
			}
			return c.checkLambda(n, false)
		}
		return c.checkLambdaExpecting(n, expectedFT)
	case *ast.NamedArg:
		// Named args wrap the underlying value; push expected through
		// so e.g. `transform(..., f: fn x -> x + 1)` infers x's type from
		// f's declared signature.
		return c.checkNodeExpecting(n.Value, expected)
	case *ast.ListLit:
		return c.checkBracketLit(n, expected)
	case *ast.TupleLit:
		// A tuple literal against a tuple type of its arity pushes each element
		// type into its item, so `(.North, .Cave)` checked against
		// `(Direction, Place)` resolves both variants.
		if tt, ok := resolveTypeVar(expected).(*TupleType); ok && len(tt.Elems) == len(n.Items) {
			return c.checkTupleLitExpecting(n, tt.Elems)
		}
		if ty, ok := c.checkTupleSubtypeLit(n, expected); ok {
			return ty
		}
		return c.checkNode(n)
	case *ast.StructLit:
		// A brace literal for a `Partial<T>` parameter is a patch of T
		// (checkPatchLit).
		if pt, ok := resolveTypeVar(expected).(*PartialType); ok && n.TypeName == nil && n.Spread == nil {
			if ty, ok := c.checkPatchLit(n, pt.Inner); ok {
				return ty
			}
		}
		// A brace literal with no type name and no spread builds the
		// expected nominal struct (checkTargetTypedStructLit).
		if n.TypeName == nil && n.Spread == nil {
			if st, ok := resolveTypeVar(expected).(*StructType); ok {
				return c.checkTargetTypedStructLit(n, st)
			}
		}
		// An anonymous literal against an anonymous struct type pushes
		// each field's type into its value, as a tuple literal does into
		// its items, so `{c: .Green}` checked against `{c: Color}`
		// resolves the variant, and points its labels at that type's
		// fields.
		ty := c.checkStructLit(n, expected)
		if n.TypeName == nil && n.Spread == nil {
			if anon, ok := resolveTypeVar(expected).(*AnonStructType); ok {
				c.recordAnonLitFieldLabels(n, anon)
			}
		}
		return ty
	case *ast.MapLit:
		return c.checkMapLitAt(n, expected)
	case *ast.TaggedString:
		// A checked literal takes the type arguments its handler leaves
		// open from the type expected here (checkedLiteralTypeArgs).
		return c.checkTaggedString(n, expected)
	default:
		return c.checkNode(n)
	}
}

func (c *checker) checkTypeWitnessExpr(node ast.Node, expected Type) (Type, bool) {
	if !isTypeWitnessType(expected) {
		return nil, false
	}
	witnessExpr := typeExprFromWitnessExpr(node)
	if witnessExpr == nil {
		return nil, false
	}
	ty := &ast.GenericType{
		Name:   "Type",
		Params: []ast.TypeExpr{witnessExpr},
	}
	resolved, err := ResolveTypeExpr(ty, c.reg, c.fnTypeParams, c.fa)
	if err != nil {
		return c.scopedTypeWitness(node, expected)
	}
	return resolved, true
}

// scopedTypeWitness is the `Type<T>` witness for a type name the registry
// ResolveTypeExpr reads does not hold: a type declared in a block or an
// attached test (`//! type TraceId String end`). Its symbol says it names a
// type; checkTypeIdent records the reference and gives its type, which is
// nil where the checker does not type the declaration. A name that is not
// a type is not a witness, and the caller checks it as a value.
func (c *checker) scopedTypeWitness(node ast.Node, expected Type) (Type, bool) {
	ti, ok := node.(*ast.TypeIdent)
	if !ok {
		return nil, false
	}
	pos := Pos{Line: ti.Line, Col: ti.Col}
	sym := c.fa.References[pos]
	if sym == nil {
		sym = c.fa.Definitions[pos]
	}
	if sym == nil && c.attachedTestScope != nil {
		sym = c.attachedTestScope.Lookup(ti.Name)
	}
	if sym == nil {
		return nil, false
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	switch sym.Kind {
	case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias:
	default:
		return nil, false
	}
	named := c.checkTypeIdent(ti)
	if named == nil {
		return nil, true
	}
	witness := *expected.(*DistinctType)
	witness.TypeArgs = []Type{named}
	return &witness, true
}

func isTypeWitnessType(ty Type) bool {
	dt, ok := ty.(*DistinctType)
	return ok && dt.Name == "Type" && len(dt.TypeArgs) == 1
}

func typeExprFromWitnessExpr(node ast.Node) ast.TypeExpr {
	switch n := node.(type) {
	case *ast.Ident:
		return &ast.SimpleType{Name: n.Name, Line: n.Line, Col: n.Col}
	case *ast.TypeIdent:
		return &ast.SimpleType{Name: n.Name, Line: n.Line, Col: n.Col}
	case *ast.FieldAccess:
		member := typeExprFromWitnessExpr(n.Field)
		if member == nil {
			return nil
		}
		switch o := n.Object.(type) {
		case *ast.Ident:
			return &ast.QualifiedType{
				Module:     o.Name,
				ModuleLine: o.Line,
				ModuleCol:  o.Col,
				Member:     member,
			}
		case *ast.TypeIdent:
			return &ast.QualifiedType{
				Module:     o.Name,
				ModuleLine: o.Line,
				ModuleCol:  o.Col,
				Member:     member,
			}
		case *ast.FieldAccess:
			prefix := typeWitnessNameFromFieldAccess(o)
			if prefix == "" {
				return nil
			}
			return &ast.QualifiedType{
				Module:     prefix,
				ModuleLine: n.Line,
				ModuleCol:  n.Col,
				Member:     member,
			}
		default:
			return nil
		}
	default:
		return nil
	}
}

func typeWitnessNameFromFieldAccess(n *ast.FieldAccess) string {
	if n == nil || n.Field == nil {
		return ""
	}
	var left string
	switch o := n.Object.(type) {
	case *ast.Ident:
		left = o.Name
	case *ast.TypeIdent:
		left = o.Name
	case *ast.FieldAccess:
		left = typeWitnessNameFromFieldAccess(o)
	default:
		return ""
	}
	if left == "" {
		return ""
	}
	return left + "." + n.Field.Name
}

// checkMapLitExpecting checks each map entry's key against the expected
// key type and value against the expected value type (litOpenElemFits).
// Mirror of checkListLitExpecting for maps; same fallback to checkMapLit
// when the expected types are unresolved (TypeParam or TypeVar).
// checkMapLitAt types a map literal where expected is the type its
// position expects, nil for none. `Map{...}` is an error checked as the
// unnamed literal (reportNamedLit), a literal with a subtype's name in
// front is the unnamed literal where the subtype is expected
// (subtypeHead), and an unnamed one where a distinct type over a map is
// expected builds that type.
func (c *checker) checkMapLitAt(n *ast.MapLit, expected Type) Type {
	return c.checkCollectionSubtypeLit(n, c.checkMapLitAs(n, expected))
}

// checkMapLitAs is checkMapLitAt before a subtype it builds is checked.
func (c *checker) checkMapLitAs(n *ast.MapLit, expected Type) Type {
	if n.TypeName != nil {
		if c.stdShapeHead(n.TypeName) && n.TypeName.TypeString() == "Map" {
			n.ShapeHead = true
			bare := *n
			bare.TypeName = nil
			c.reportNamedLit(n.TypeName, "map", &bare)
		} else if dt := c.subtypeHead(n.TypeName, n.Line, n.Col, isMapType); dt != nil {
			n.ShapeHead = true
			if c.refuseOpaqueBase(dt, n.Line, n.Col) {
				c.checkMapLitExpected(n, nil)
				return nil
			}
			expected = c.freshDistinct(dt, expected)
		} else if target, ok := c.spreadHeadTarget(n.TypeName, n.Line, n.Col, n.Spreads, isMapType, expected); ok {
			// `Kvs{..m, "c" => 3}` is `{..m, "c" => 3}` where a Kvs is
			// expected.
			n.ShapeHead = true
			if target == nil {
				c.checkMapLitExpected(n, nil)
				return nil
			}
			expected = target
		} else {
			c.refuseNamedSpreads(n.TypeName, n.Line, n.Col, n.Spreads, isMapType, "{..base, key => value}")
		}
	}
	return c.checkMapLitExpected(n, expected)
}

// checkMapLitExpected types a map literal whose name, if it has one, is
// decided (n.ShapeHead).
func (c *checker) checkMapLitExpected(n *ast.MapLit, expected Type) Type {
	if n.TypeName != nil && !n.ShapeHead {
		return c.checkNamedMapLit(n, expected)
	}
	// A literal with no name, or one named for the type its position
	// expects (a subtype's, or a type's with spreads), builds the distinct
	// type its position expects over a map; `Map{...}` builds a map.
	if dt, ok := resolveTypeVar(expected).(*DistinctType); ok && (n.TypeName == nil || !c.stdShapeHead(n.TypeName) || c.shapeHeadSubtype(dt) != nil) && c.buildsDistinct(dt) {
		if mt, ok := resolveTypeVar(literalShapeOf(dt)).(*MapType); ok {
			var ty Type
			if len(n.Spreads) > 0 {
				ty = c.checkMapUpdateLit(n, mt, dt)
			} else {
				ty = c.checkMapLitExpected(n, mt)
			}
			if ty == nil {
				return nil
			}
			return c.distinctLiteralType(dt, mt, ty)
		}
	}
	// Annotated map literal — push expected K/V down to each entry so
	// dot-leading variant resolution sees the right expected enum at
	// value positions (`themes: Map<String, Color> = {"a" => .Red}`).
	if len(n.Spreads) > 0 {
		return c.checkMapUpdateLit(n, expected, nil)
	}
	if mt, ok := expected.(*MapType); ok {
		return c.checkMapLitExpecting(n, mt.Key, mt.Val)
	}
	return c.checkMapLit(n)
}

func (c *checker) checkMapLitExpecting(n *ast.MapLit, keyTy, valTy Type) Type {
	if keyTy != nil && valTy != nil && !containsTypeVar(keyTy) && !containsTypeVar(valTy) &&
		subtypeOpenElem(&TupleType{Elems: []Type{keyTy, valTy}}) && len(n.Entries) > 0 {
		// A key or value of a subtype beside a type parameter, as a list's
		// element (checkListLitAgainstOpenFunc): each key and each value
		// is checked against its expected type, and the map is their joins.
		keys := make([]ast.Node, len(n.Entries))
		vals := make([]ast.Node, len(n.Entries))
		for i, entry := range n.Entries {
			keys[i], vals[i] = entry.Key, entry.Value
		}
		k, _ := c.joinItemsAgainstOpen(keys, keyTy, "map key")
		v, _ := c.joinItemsAgainstOpen(vals, valTy, "map value")
		if k == nil || v == nil {
			return nil
		}
		return &MapType{Key: k, Val: v}
	}
	if keyTy == nil || valTy == nil || ContainsTypeParam(keyTy) || ContainsTypeParam(valTy) || containsTypeVar(keyTy) || containsTypeVar(valTy) {
		return c.checkMapLit(n)
	}
	for _, entry := range n.Entries {
		kt := c.checkNodeExpecting(entry.Key, keyTy)
		if kt != nil && !c.litOpenElemFits(keyTy, kt) && !c.litElemFits(keyTy, kt, entry.Key) {
			c.addMismatchAt(entry.Key, keyTy, kt, c.typef("map key type mismatch: expected %s, got %s", keyTy, kt))
		}
		vt := c.checkNodeExpecting(entry.Value, valTy)
		if vt != nil && !c.litOpenElemFits(valTy, vt) && !c.litElemFits(valTy, vt, entry.Value) {
			c.addMismatchAt(entry.Value, valTy, vt, c.typef("map value type mismatch: expected %s, got %s", valTy, vt))
		}
	}
	return &MapType{Key: keyTy, Val: valTy}
}

// checkMapUpdateLit checks a map literal with spreads, `{..base, key =>
// value}` or `{"a" => 1, ..m, ..n}`: the spread maps and the entries
// applied left to right, a later key replacing an earlier one's value. The
// first spread must be a `Map<K, V>`, every other spread one too, and each
// entry's key a K and its value a V, with the coercions a map literal's
// entries get under an expected type (`None` for an `Option`, `[]` for a
// list). The result has the first spread's type; an open one, such as
// `{}`, takes its K and V from the rest. expected, when non-nil, is the
// type the position expects, pushed into each spread. builds is the
// distinct type the literal builds over the map, nil for none, whose
// values its spreads may be (ownTypeSpread).
func (c *checker) checkMapUpdateLit(n *ast.MapLit, expected Type, builds *DistinctType) Type {
	for i, entry := range n.Entries {
		if n.Spreads[0].At <= i {
			c.atUpdateSyntax(entry.Value)
		}
	}
	head, ok := c.checkSpreadHeads(n.Spreads, nil, expected, mapSpreads.building(builds))
	if !ok {
		for _, entry := range n.Entries {
			c.checkNode(entry.Key)
			c.checkNode(entry.Value)
		}
		return nil
	}
	mt := head.(*MapType)
	if len(n.Entries) == 0 && len(n.Spreads) == 1 {
		// A spread that changes no entry is its base value, as a struct
		// or set spread that changes nothing is.
		c.reportEmptySpread(n.Spreads[0], "a map spread with no entries")
		return head
	}
	fits := func(want, got Type) bool {
		if c.litOpenElemFits(want, got) {
			return true
		}
		return containsTypeVar(want) && c.unify(want, got, nil) == nil
	}
	// With no closed map expected, the entries meet the spreads as values:
	// a subtype the spreads gave is no rule for an entry, and a key or
	// value of an ancestor joins with them at it (subtypeJoin), as a
	// list's elements join with its spreads (checkSpreadLitItems).
	join := !shapeExpected(expected, mapSpreads)
	keyTy, valTy := mt.Key, mt.Val
	var keyNodes, valNodes []ast.Node
	var keyTys, valTys []Type
	enters := func(have *Type, node ast.Node, got Type) bool {
		if fits(*have, got) || c.litElemFits(*have, got, node) {
			return true
		}
		if join {
			if joined := c.subtypeJoin(*have, got); joined != nil {
				*have = joined
				return true
			}
		}
		return false
	}
	partWant := func(have Type) Type {
		if join {
			return eraseSubtypes(resolveTypeVar(have), 0)
		}
		return have
	}
	// An entry that does not fit as written may still enter an interface
	// K or V, as a plain map literal's entry does (checkMapLitExpecting):
	// a List entering an `Iter<Int>` value, viewed through the IterView
	// recordCoercions records for it.
	for i, entry := range n.Entries {
		kt := c.checkNodeExpecting(entry.Key, partWant(keyTy))
		if kt != nil {
			keyNodes, keyTys = append(keyNodes, entry.Key), append(keyTys, kt)
		}
		if kt != nil && !enters(&keyTy, entry.Key, kt) {
			line, col := nodeLineCol(entry.Key)
			c.addMismatch(line, col, keyTy, kt, c.typef("map spread key type mismatch: expected %s, got %s", resolveTypeVar(keyTy), kt))
		}
		// An entry after a spread is an update position: the maps
		// before it may lack the key, so a bare `..` there may have no
		// value to start from. An entry before every spread has no value
		// to update.
		if n.Spreads[0].At <= i {
			c.atUpdatePosition(entry.Value, resolveTypeVar(valTy), true)
		}
		vt := c.checkNodeExpecting(entry.Value, partWant(valTy))
		if vt != nil {
			valNodes, valTys = append(valNodes, entry.Value), append(valTys, vt)
		}
		if vt != nil && !enters(&valTy, entry.Value, vt) {
			line, col := nodeLineCol(entry.Value)
			err := TypeError{Line: line, Col: col, Message: c.typef("map spread value type mismatch: expected %s, got %s", resolveTypeVar(valTy), vt)}.
				WithHint(c.mismatchHint(valTy, vt))
			if nested, ok := entry.Value.(*ast.StructLit); ok {
				err = err.WithHint(c.wholeValueHint(nested, resolveTypeVar(valTy)))
			}
			c.report(err)
		}
	}
	if !join || (keyTy == mt.Key && valTy == mt.Val) {
		return mt
	}
	// A literal key or value beside the spreads' std numeric subtype it
	// satisfies is that subtype, as a list's element is.
	head0 := n.Spreads[0].Head
	keyTy = c.narrowLiteralJoin(resolveTypeVar(keyTy), append([]ast.Node{head0}, keyNodes...), append([]Type{resolveTypeVar(mt.Key)}, keyTys...))
	valTy = c.narrowLiteralJoin(resolveTypeVar(valTy), append([]ast.Node{head0}, valNodes...), append([]Type{resolveTypeVar(mt.Val)}, valTys...))
	return &MapType{Key: keyTy, Val: valTy}
}

// shapeExpected reports whether expected is a closed type of shape, which
// a literal of that shape is checked as: its spreads and elements enter it
// rather than meeting one another.
func shapeExpected(expected Type, shape spreadShape) bool {
	e := resolveTypeVar(expected)
	return e != nil && shape.of(e) && !ContainsTypeParam(e) && !containsTypeVar(e)
}

// spreadShape is what a list, vector, set or map literal's spreads must
// be, for checkSpreadHeads.
type spreadShape struct {
	// name is the literal's kind as its errors name it: "map".
	name string
	// of answers whether a spread's type is of the kind.
	of func(Type) bool
	// elemOf is the element type of a type of the kind, and make the type
	// of the kind with an element type, for a kind whose spreads may be any
	// Iter of its elements. Both are nil for a map, whose spreads are maps.
	elemOf func(Type) (Type, bool)
	make   func(c *checker, elem Type) Type
	// spell is the kind's type as an annotation writes it, over an element
	// type's spelling.
	spell func(elem string) string
	// elemMismatch and spreadMismatch are the errors at an element and at a
	// spread not of the literal's element type, formats over that type and
	// the one found.
	elemMismatch, spreadMismatch string
	// builds is the distinct type a literal builds over the kind, nil for
	// none: a spread may be a value of it (ownTypeSpread).
	builds *DistinctType
}

// building is shape in a literal that builds dt over the kind, nil for
// none.
func (s spreadShape) building(dt *DistinctType) spreadShape {
	s.builds = dt
	return s
}

// ownTypeSpread is the collection the spread sp, of type ty, contributes
// to a literal that builds shape.builds, a `type` over the collection,
// when ty is that type or a subtype of it: the collection the value wraps,
// at ty's type arguments, so `Ids[..ids, 3]` and `more: Ids = [..ids, 3]`
// hold the elements of ids and then 3. It records the spread
// (OwnTypeSpreads), whose value the IR builder takes the collection out
// of. nil for any other spread, and in a literal of no such type.
func (c *checker) ownTypeSpread(shape spreadShape, sp ast.Spread, ty Type) Type {
	if shape.builds == nil || shape.builds.Subtype {
		return nil
	}
	dt, ok := resolveTypeVar(SubtypeBase(resolveTypeVar(ty))).(*DistinctType)
	if !ok || !sameDeclaration(dt, shape.builds) {
		return nil
	}
	c.fa.recordOwnTypeSpread(sp.Head)
	return resolveTypeVar(SubtypeBase(DistinctInner(dt)))
}

// ownTypeSpreadHint is the help for a spread of type ty that is refused
// in a literal of another type, when ty is a `type` over a collection
// this file may take apart: the literal of ty takes it, and its
// destructuring gives the collection to spread anywhere else. Empty for
// any other type.
func (c *checker) ownTypeSpreadHint(sp ast.Spread, ty Type) string {
	dt, ok := resolveTypeVar(SubtypeBase(resolveTypeVar(ty))).(*DistinctType)
	if !ok || dt.Subtype {
		return ""
	}
	if name, _ := c.opaqueOutside(dt); name != "" {
		return ""
	}
	in := resolveTypeVar(SubtypeBase(DistinctInner(dt)))
	var lit, part string
	switch {
	case isMapType(in):
		lit, part = "{..%s, key => value}", "map"
	case isVectorType(in):
		lit, part = "[..%s, item]", "vector"
	case isSetType(in):
		lit, part = "[..%s, item]", "set"
	case isListType(in):
		lit, part = "[..%s, item]", "list"
	default:
		return ""
	}
	value := "value"
	if id, ok := sp.Head.(*ast.Ident); ok {
		value = id.Name
	}
	return fmt.Sprintf("%s %s spreads only in a literal of %s, `%s%s`; to spread its %s here, take it out first: `%s(%s) = %s`",
		ArticleFor(dt.Name), dt.Name, dt.Name, dt.Name, fmt.Sprintf(lit, value), part, dt.Name, part, value)
}

var (
	mapSpreads  = spreadShape{name: "map", of: func(t Type) bool { _, ok := t.(*MapType); return ok }}
	listSpreads = spreadShape{name: "list", of: isListType,
		elemOf: func(t Type) (Type, bool) {
			lt, ok := resolveTypeVar(t).(*ListType)
			if !ok {
				return nil, false
			}
			return lt.Elem, true
		},
		make:           func(_ *checker, elem Type) Type { return &ListType{Elem: elem} },
		spell:          listOf,
		elemMismatch:   "list element type mismatch: expected %s, got %s",
		spreadMismatch: "list spread element type mismatch: expected %s, got %s"}
	setSpreads = spreadShape{name: "set", of: func(t Type) bool { _, ok := setElemType(t); return ok },
		elemOf: setElemType, make: func(c *checker, elem Type) Type { return makeSetType(elem, c.reg) },
		spell:          func(s string) string { return "Set<" + s + ">" },
		elemMismatch:   "set element type mismatch: expected %s, got %s",
		spreadMismatch: "set spread element type mismatch: expected %s, got %s"}
	vectorSpreads = spreadShape{name: "vector", of: func(t Type) bool { _, ok := vectorElemType(t); return ok },
		elemOf: vectorElemType, make: func(c *checker, elem Type) Type { return makeVectorType(elem, c.reg) },
		spell:          func(s string) string { return "Vector<" + s + ">" },
		elemMismatch:   "vector element type mismatch: expected %s, got %s",
		spreadMismatch: "vector spread element type mismatch: expected %s, got %s"}
)

// checkSpreadHeads checks the spreads of a list, vector, set or map
// literal, in the order written, and answers the literal's type: the first
// spread's, resolved, which each later spread is checked against, or false
// after an error that leaves the literal with none. A map's spreads are
// maps of one type. A list's, vector's or set's spread may instead be any
// other Iter (spreadElemType), which counts as the collection of its
// elements; there each later spread's elements must be the first one's, a
// subtype beside an ancestor joining as the ancestor (subtypeJoin), and
// one of other elements is the error at it, the literal keeping the first
// spread's type. A spread whose type is still open takes the literal's.
// With no spread of a type of its own, the literal is the expected type
// when that is of shape and closed, else the shape over an open element
// type. expected, when not nil, is the type the position expects, pushed
// into every spread but a bare `..`, which must be of shape. items are the
// literal's elements, which the help for a mismatched spread is checked
// against.
func (c *checker) checkSpreadHeads(spreads []ast.Spread, items []ast.Node, expected Type, shape spreadShape) (Type, bool) {
	var lit Type
	for i, sp := range spreads {
		_, bare := sp.Head.(*ast.CurrentValue)
		want := expected
		if i > 0 && lit != nil && !containsTypeVar(lit) {
			want = lit
		}
		var ty Type
		if want != nil && !bare && !ContainsTypeParam(want) && (i == 0 || !containsTypeVar(want)) {
			ty = c.checkNodeExpecting(sp.Head, want)
		} else {
			ty = c.checkNode(sp.Head)
		}
		// A distinct subtype spreads as its base, which it converts up
		// to: the literal builds a new value of the base, whose rule it
		// need not keep.
		ty = resolveTypeVar(SubtypeBase(resolveTypeVar(ty)))
		if ty == nil {
			return nil, false
		}
		if inner := c.ownTypeSpread(shape, sp, ty); inner != nil {
			ty = inner
		}
		if !shape.of(ty) {
			if bare || shape.make == nil {
				c.report(spreadErr(sp, fmt.Sprintf("%s spread `..` requires a %s, got %s", shape.name, shape.name, formatTypeForError(ty))).
					WithHint(c.ownTypeSpreadHint(sp, ty)))
				return nil, false
			}
			if _, open := ty.(*TypeVar); open {
				continue
			}
			elem, ok := c.iterSpreadElem(shape.name, sp, ty)
			if !ok {
				return nil, false
			}
			ty = shape.make(c, elem)
		}
		if lit == nil {
			lit = ty
			continue
		}
		if shape.elemOf == nil {
			if err := UnifyWithImpls(lit, ty, nil, c.implsContext(), c.implTypeArgsContext()); err == nil {
				continue
			}
			// Maps whose keys or values differ where a subtype meets an
			// ancestor join at it, as a list's elements do: `{..counts,
			// ..sizes}` with a `Map<K, Int>` and a `Map<K, PositiveInt>` is a
			// `Map<K, Int>`.
			if joined := c.subtypeJoin(lit, ty); joined != nil {
				lit = joined
				continue
			}
			c.report(spreadErr(sp, c.typef("%s spread type mismatch: expected %s, got %s", shape.name, resolveTypeVar(lit), ty)))
			return nil, false
		}
		litElem, _ := shape.elemOf(lit)
		elem, _ := shape.elemOf(ty)
		if err := UnifyWithImpls(litElem, elem, nil, c.implsContext(), c.implTypeArgsContext()); err == nil {
			continue
		}
		if joined := c.subtypeJoin(litElem, elem); joined != nil {
			lit = shape.make(c, joined)
			continue
		}
		c.report(c.spreadAnnotationHelp(spreadErr(sp, c.typef(shape.spreadMismatch, resolveTypeVar(litElem), resolveTypeVar(elem))), spreads, items, shape, litElem, elem))
	}
	if lit == nil {
		if shape.make == nil {
			return nil, false
		}
		if e := resolveTypeVar(expected); e != nil && shape.of(e) && !ContainsTypeParam(e) && !containsTypeVar(e) {
			return e, true
		}
		return shape.make(c, c.freshTypeVar()), true
	}
	return resolveTypeVar(lit), true
}

// spreadErr is the error msg about the spread sp of a list, vector, set or
// map literal: at its `..`, where a struct literal's spread and a
// pattern's rest are reported too, and over the spread through the end of
// its head, so an editor marks the whole of `..xs`. Every error about a
// spread is made here, whatever the literal's kind and whether or not its
// position expects a type.
func spreadErr(sp ast.Spread, msg string) TypeError {
	e := TypeError{Line: sp.Line, Col: sp.Col, Message: msg}
	if head, ok := spanOf(sp.Head); ok && (head.EndLine > sp.Line || head.EndLine == sp.Line && head.EndCol > sp.Col) {
		e.EndLine, e.EndCol = head.EndLine, head.EndCol
	}
	return e
}

// reportEmptySpread reports the one spread of a literal with no element:
// the literal is the spread's value, so it is written as that value. what
// names the literal ("a map spread with no entries").
func (c *checker) reportEmptySpread(sp ast.Spread, what string) {
	if _, bare := sp.Head.(*ast.CurrentValue); bare {
		c.report(spreadErr(sp, emptyUpdateMessage))
		return
	}
	base := "the value itself"
	if id, ok := sp.Head.(*ast.Ident); ok {
		base = "`" + id.Name + "`"
	}
	c.report(spreadErr(sp, what+" is its base value; write "+base))
}

func (c *checker) checkNode(node ast.Node) Type {
	if td := c.fa.AsTodo(node); td != node {
		ty := c.checkNode(td)
		c.fa.recordExprType(node, ty)
		return ty
	}
	c.exprStack = append(c.exprStack, node)
	defer func() { c.exprStack = c.exprStack[:len(c.exprStack)-1] }()
	mark := len(c.errors)
	ty := c.endRefused(node, mark, c.rangeTyped(node, c.rejectKeyWithoutEquality(node, c.strayTyped(node, c.checkNodeType(node)))))
	c.fa.recordExprType(node, ty)
	return ty
}

// checkNodeType is checkNode before the Set and Map key check.
func (c *checker) checkNodeType(node ast.Node) Type {
	if node == nil {
		return nil
	}
	if ty, ok := c.takeCheckedSlot(node); ok {
		return ty
	}

	switch n := node.(type) {
	case *ast.IntLit:
		c.registerLiteralHover(n, TypeInt)
		return TypeInt

	case *ast.FloatLit:
		c.registerLiteralHover(n, TypeFloat)
		return TypeFloat

	case *ast.DecimalLit:
		c.registerLiteralHover(n, TypeDecimal)
		return TypeDecimal

	case *ast.PercentLit:
		c.registerLiteralHover(n, TypeDecimal)
		return TypeDecimal

	case *ast.CodepointLit:
		c.registerCodepointHover(n)
		return TypeCodepoint

	case *ast.RangeLit:
		return c.checkRangeLit(n, nil)

	case *ast.StringLit:
		return TypeString

	case *ast.EmbeddedFiles:
		// An `embed`'s files, each its path, handle and size, as std/embed's
		// constructor takes them.
		return &ListType{Elem: &TupleType{Elems: []Type{TypeString, TypeInt, TypeInt}}}

	case *ast.DotVariant:
		// Reached when a `.Variant` lands in a position that didn't push an
		// expected type through checkNodeExpecting (statement position,
		// unannotated binding RHS, etc.). The expected-enum path is handled
		// directly in checkNodeExpecting; this case emits the no-context
		// diagnostic when there's no staged enum to resolve against.
		ty := c.checkDotVariant(n)
		return c.rejectVariantValue(n, ty)

	case *ast.FieldAccessor:
		// Reached where no expected type was pushed: the no-function
		// diagnostic.
		return c.checkFieldAccessor(n, nil)

	case *ast.SelfExpr:
		return c.checkSelfValue(n)

	case *ast.UncheckedSubtype:
		return c.checkUncheckedSubtype(n)
	case *ast.SubtypeRule:
		return c.checkSubtypeRule(n)

	case *ast.SubtypeParentCheck:
		return c.checkSubtypeParentCheck(n, nil)

	case *ast.StringInterp:
		// All interpolation parts are checked, but result is always String.
		// The runtime stringifies each interpolated value via
		// Display.to_string, so record (T, Display) for each part with a
		// concrete static type. Existential parts (interface, type param,
		// type variable) defer to the runtime — same exclusion the other
		// conformance recorders use.
		for _, part := range n.Parts {
			if se, ok := part.(ast.StringExpr); ok {
				partTy := c.checkNode(se.Expr)
				c.displayUses = append(c.displayUses, displayUse{at: se.Expr})
				line, col := slotPosition(se)
				// The demand recurses into type arguments as `io.print`'s
				// `where T: Display` does: `"${[q]}"` renders q through Display.
				restoreSubjects := c.enterSelfDemandSubjects([]ast.Node{se.Expr})
				c.recordBoundConformance(partTy, "Display", OriginUnresolved, c.site(line, col, RecordingKindInterpolation))
				restoreSubjects()
			}
		}
		return TypeString

	case *ast.TaggedString:
		return c.checkTaggedString(n, nil)

	case *ast.FilePath:
		// A path at a use qualifies a member; the builder resolved it
		// (walkPath) and reported a path that reaches no file.
		if node != c.qualifierNode && c.isModuleObject(n) {
			c.report(errAt(n, fmt.Sprintf("`%s` is a file, not a value", n.Spelling())).
				WithHint(fmt.Sprintf("name one of its members, as in `%s.function(x)`", n.Spelling())))
		}
		return nil

	case *ast.Ident:
		if n.Name == "_" {
			return c.checkDiscardRead(n)
		}
		ty := c.checkIdent(n)
		if dir := c.fa.References[Pos{Line: n.Line, Col: n.Col}]; dir != nil && dir.Kind == SymbolDirectory {
			c.reportDirectoryIdent(n, dir, node == c.qualifierNode)
			return nil
		}
		if node != c.qualifierNode && c.isModuleObject(n) {
			// A file qualifier names the functions and types a file
			// declares; on its own (`io`, `x = io`) it has no value.
			c.report(errAt(n, fmt.Sprintf("`%s` is a file, not a value", n.Name)).
				WithHint(fmt.Sprintf("name one of its members, as in `%s.function(x)`", n.Name)))
			return nil
		}
		if node == c.funcRefNode {
			return ty
		}
		return c.rejectUninstantiatedFuncRef(n, ty)

	case *ast.TypeIdent:
		ty := c.checkTypeIdent(n)
		if node == c.calleeNode || node == c.qualifierNode {
			return ty
		}
		if ft, isCtor := c.distinctCtorValue(n); isCtor {
			return ft
		}
		ty = c.rejectTypeNameValue(n, ty)
		if node == c.funcRefNode {
			return ty
		}
		return c.rejectUninstantiatedFuncRef(n, ty)

	case *ast.Binary:
		return c.checkBinary(n, nil)

	case *ast.GroupedExpr:
		return c.checkNode(n.Expr)

	case *ast.Capture:
		return c.checkCapture(n, nil)

	case *ast.PlaceholderParam:
		return c.checkPlaceholderParam(n)

	case *ast.Unary:
		return c.checkUnary(n, nil)

	case *ast.Is:
		return c.checkIs(n)

	case *ast.Ascription:
		return c.checkAscription(n)

	case *ast.Call:
		return c.checkCall(n, nil)

	case *ast.Binding:
		return c.checkBinding(n)

	case *ast.PatternDestructure:
		return c.checkPatternDestructure(n)

	case *ast.PatternBinding:
		return c.checkPatternBinding(n)

	case *ast.Block:
		return c.checkBlock(n)

	case *ast.ConcurrentBlock:
		return c.checkConcurrentBlock(n)

	case *ast.With:
		return c.checkWith(n)

	case *ast.Defer:
		return c.checkDefer(n)

	case *ast.Assertion:
		return c.checkAssertion(n)

	case *ast.Subtests:
		return c.checkSubtests(n)

	case *ast.CurrentValue:
		return c.checkCurrentValue(n)

	case *ast.Placeholder:
		// An open argument of a partial capture's call (`&add(1, &1)`),
		// which the call leaves open; any other `&N` is a PlaceholderParam
		// (captures.go).
		if !c.callHoles[n] {
			c.report(errAt(n, placeholderValueMsg).WithHint(placeholderValueHint))
		}
		return nil

	case *ast.Dbg:
		return c.checkDbg(n)

	case *ast.Todo, *ast.Unreachable:
		// `todo` and `unreachable` never produce a value, so each is the
		// bottom type: it fits whatever its position expects
		// (checkNodeExpecting records that expectation for the IR builder)
		// and leaves a join to its other arms.
		return TypeInfallible

	case *ast.TestDecl:
		return c.checkTestDecl(n)

	case *ast.If:
		return c.checkIf(n, nil)

	case *ast.FieldAccess:
		ty := c.rejectVariantValue(n, c.checkFieldAccess(n))
		if node != c.calleeNode && node != c.qualifierNode {
			if ft, isCtor := c.distinctCtorValue(n); isCtor {
				return ft
			}
			ty = c.rejectTypeNameValue(n, ty)
		}
		if node == c.funcRefNode {
			return ty
		}
		return c.rejectUninstantiatedFuncRef(n, ty)

	case *ast.Return:
		return c.checkReturn(n)

	case *ast.ListLit:
		return c.checkBracketLit(n, nil)

	case *ast.TupleLit:
		return c.checkTupleLit(n)

	case *ast.MapLit:
		return c.checkMapLitAt(n, nil)

	case *ast.Case:
		return c.checkCase(n, nil)

	case *ast.Lambda:
		return c.checkLambda(n, true)

	case *ast.TryOp:
		return c.checkTryOp(n)

	case *ast.Unwrap:
		return c.checkUnwrap(n)

	case *ast.ExprStmt:
		return c.checkNode(n.Expr)

	case *ast.OnceBinding:
		// Nested once binding inside a function body — same as top-level
		// checkOnce: infer the value type and attach to the symbol so hover
		// can show it. Top-level OnceBindings have their name validated by
		// checkNamingConventions; nested ones never reach that walk.
		c.requireSnakeCase(n.Name, n.Line, n.Col, "once binding name")
		c.checkOnce(n)
		return TypeUnit

	case *ast.FuncDef:
		// A `fn` declared inside a body. Beside the OnceBinding arm above and
		// for the same reason: CheckTypes's walk never reaches it, so this is
		// the only place its body can be checked. See checkNestedFunc.
		c.checkNestedFunc(n)
		return TypeUnit

	case *ast.StructDef:
		// A `struct` declared inside a body. Beside the FuncDef arm above and
		// for the same reason: CheckTypes's walk sees only top-level nodes, so
		// a block-local declaration's field defaults and parts reach the
		// rules only here. Without this arm `fn f() { struct Cfg { port: Int
		// = "x" } ... }` is the bypass for the whole check.
		c.checkStructDefFieldDefaults(n)
		c.recordTypeInstantiations(n)
		c.reportLocalTypeFunctions(n)
		return TypeUnit

	case *ast.EnumDef:
		c.checkEnumDefFieldDefaults(n)
		c.recordTypeInstantiations(n)
		c.reportLocalTypeFunctions(n)
		return TypeUnit

	case *ast.TypeDef:
		c.recordTypeInstantiations(n)
		c.reportLocalTypeFunctions(n)
		return TypeUnit

	case *ast.TypeAlias, *ast.InterfaceDef, *ast.ImportStmt:
		// A declaration in a body is a statement, and a statement's value
		// is Unit: a body that ends in one returns Unit, as one ending in
		// a binding or a `defer` does (spec §9 *Statements and the Unit
		// rule*).
		return TypeUnit

	case *ast.StructLit:
		return c.checkStructLit(n, nil)

	case *ast.Break:
		return c.checkBreak(n)

	case *ast.Continue:
		if c.rejectExitlessExit("continue", n.Line, n.Col) {
			if n.Value != nil {
				c.checkNode(n.Value)
			}
			return TypeInfallible
		}
		if n.Value != nil {
			c.checkNode(n.Value)
			c.addError(n.Line, n.Col, continueValueMessage)
		}
		return TypeInfallible

	default:
		return nil
	}
}

// unboundNameError is the error for an identifier bound nowhere in scope.
func (c *checker) unboundNameError(n *ast.Ident, testScope *Scope) TypeError {
	if e, ok := c.pipeLambdaBoundaryError(n); ok {
		return e
	}
	e := undefinedVariableError(n, c.valueNamesAt(n.Line, n.Col, testScope))
	if h := stdModuleImportHint(n.Name); h != "" {
		// `io.print` with no `import std::io`: the module, not a near name.
		e.Hints = []string{h}
		return e
	}
	if len(e.Hints) == 0 {
		if de, ok := c.bareDispatchConfusion(e, n); ok {
			return de
		}
	}
	return e
}

func (c *checker) checkIdent(n *ast.Ident) Type {
	pos := Pos{Line: n.Line, Col: n.Col}

	var ty Type
	// Check references first (identifier usages). An item imported through
	// a facade that re-exports it (`import facade.{make_box}`) is a proxy
	// onto the facade's own proxy, so the chain is followed until it
	// reaches a typed symbol.
	if sym, ok := c.fa.References[pos]; ok {
		real := typedResolvedSymbol(sym)
		c.ensureOnceType(real)
		ty = real.Type
		if narrowed, isNarrowed := c.narrowed[sym]; isNarrowed {
			ty = narrowed
		}
	} else if sym, ok := c.fa.Definitions[pos]; ok {
		ty = typedResolvedSymbol(sym).Type
	} else if c.attachedTestScope != nil {
		if sym := c.attachedTestScope.Lookup(n.Name); sym != nil {
			c.fa.References[pos] = sym
			real := sym
			if real.Resolved != nil {
				real = real.Resolved
			}
			ty = real.Type
		}
		if ty == nil {
			c.report(c.unboundNameError(n, c.attachedTestScope))
		}
	} else {
		c.report(c.unboundNameError(n, nil))
	}

	// Still has unsolved (non-caller-scope) TypeParam_s — instantiate them
	// as fresh inference vars so downstream uses can resolve them. `None`
	// becomes `Option<?α>` rather than `Option<TypeParam_>`, which lets a
	// `case acc { Some(v) -> …; None -> … }` pattern resolve α from the
	// branch types.
	if _, ok := ty.(*EnumType); ok {
		ty = instantiateUnboundCalleeParams(ty, c.fnTypeParams, c)
	}
	if c.currentInterface != "" {
		if tp, ok := ty.(*TypeParam_); ok && tp.Name_ == "self" {
			if iface, ok := c.reg.Lookup(c.currentInterface).(*InterfaceType); ok {
				return interfaceSelfType(iface)
			}
		}
		// A parameter whose declared type holds `self` (`ts: List<self>`,
		// `m: Option<self>`) is read as the default's `self` value type in
		// every position, as the bare `self` above is, so its elements are
		// the implementor and not a type parameter.
		if c.defaultSelf != nil {
			if iface, ok := c.reg.Lookup(c.currentInterface).(*InterfaceType); ok && iface.SelfParam == c.defaultSelf {
				ty = Substitute(ty, map[*TypeParam_]Type{c.defaultSelf: interfaceSelfType(iface)})
			}
		}
	}

	return ty
}

// typedResolvedSymbol is the symbol an import proxy stands for: sym's
// Resolved, then further along the chain while the symbol reached has no
// type, as a re-exported item's proxy has none.
func typedResolvedSymbol(sym *Symbol) *Symbol {
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	for real.Type == nil && real.Resolved != nil {
		real = real.Resolved
	}
	return real
}

// synthPreludeVariants are the bare prelude variants synthesized code
// writes (isPreludeBareVariant), by the std module and enum declaring each.
var synthPreludeVariants = map[string][2]string{
	"Ok": {"results", "Result"}, "Err": {"results", "Result"},
	"Some": {"option", "Option"}, "None": {"option", "Option"},
	"True": {"bool", "Bool"}, "False": {"bool", "Bool"},
}

// synthPreludeVariant is the declaration of the prelude variant n names at a
// synthesized position in a file whose scope does not bind it, a std
// module's (which has no prelude), or nil. Synthesized code resolves the
// names of synthSupportNames through the compiler-known route rather than
// the file's imports; for a variant that route is its enum's member in its
// std module.
func (c *checker) synthPreludeVariant(n *ast.TypeIdent) *Symbol {
	home, known := synthPreludeVariants[n.Name]
	if !known || !IsSynthesizedLine(n.Line) || c.fa == nil {
		return nil
	}
	prog := c.fa.Program()
	if prog == nil || prog.StdlibModuleScopes[home[0]] == nil {
		return nil
	}
	enum := prog.StdlibModuleScopes[home[0]].LookupLocal(home[1])
	for enum != nil && enum.Resolved != nil {
		enum = enum.Resolved
	}
	if enum == nil {
		return nil
	}
	if v := enum.Members[n.Name]; v != nil && v.Kind == SymbolEnumVariant && v.Type != nil {
		return v
	}
	return nil
}

// synthSupportType is the declaration of the protocol interface or the
// `Ordering` enum n names at a synthesized position in a file whose scope
// does not bind it (a std module's derived `Debug.inspect(v)`), from its
// std module, or nil: the compiler-known route of synthSupportNames for a
// type.
func (c *checker) synthSupportType(n *ast.TypeIdent) *Symbol {
	if !IsSynthesizedLine(n.Line) || c.fa == nil {
		return nil
	}
	home := strings.TrimPrefix(deriveProtocolHomeModule[n.Name], "std/")
	if n.Name == "Ordering" {
		home = "comparable"
	}
	prog := c.fa.Program()
	if home == "" || prog == nil || prog.StdlibModuleScopes[home] == nil {
		return nil
	}
	sym := prog.StdlibModuleScopes[home].LookupLocal(n.Name)
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym == nil || sym.Type == nil || (sym.Kind != SymbolInterface && sym.Kind != SymbolEnum) {
		return nil
	}
	return sym
}

func (c *checker) checkTypeIdent(n *ast.TypeIdent) Type {
	pos := Pos{Line: n.Line, Col: n.Col}

	var ty Type
	if sym, ok := c.fa.References[pos]; ok {
		// Reject bare construction of a same-file enum variant. Variants
		// must come through their enum (`Shape.Circle(5.0)`) or via a
		// drill-through import (`import shape.Shape.{Circle}`). The
		// same-file rule prevents silent collisions when two enums share
		// variant names. Locally lifted aliases (`sym.Resolved != nil`)
		// and prelude variants (`sym.Pos` not in this file's
		// `Definitions`) remain valid bare.
		if sym.Resolved == nil && sym.Kind == SymbolEnumVariant {
			if def, hasDef := c.fa.Definitions[sym.Pos]; hasDef && def == sym {
				hint := c.qualifyVariantHint(sym.Name, "", variantSymbolEnumName(sym))
				c.errors = append(c.errors, TypeError{
					Line:    n.Line,
					Col:     n.Col,
					Message: "variant '" + sym.Name + "' must be qualified through its enum" + hint,
				})
			}
		}
		real := sym
		if real.Resolved != nil {
			real = real.Resolved
		}
		// A variant named bare builds a value of its enum
		// (refuseOpaqueVariant).
		if real.Kind == SymbolEnumVariant {
			c.refuseOpaqueVariant(n.Line, n.Col, enumOfVariantSymbol(real), real.Name)
		}
		ty = real.Type
	} else if sym, ok := c.fa.Definitions[pos]; ok {
		real := sym
		if real.Resolved != nil {
			real = real.Resolved
		}
		ty = real.Type
	} else if sym := c.synthPreludeVariant(n); sym != nil {
		// A prelude variant synthesized code names in a file that does not
		// bind it (a std module deriving FromJson writes `Err(e)`): the
		// compiler-known declaration, recorded as the file's own reference
		// would be, so the call site's instantiation is recorded on it.
		c.fa.References[pos] = sym
		ty = sym.Type
	} else if sym := c.synthSupportType(n); sym != nil {
		// A protocol interface or Ordering synthesized code names in a
		// file that does not bind it: recorded as the file's own
		// reference would be, so `Debug.inspect` reaches the method.
		c.fa.References[pos] = sym
		ty = sym.Type
	} else if c.attachedTestScope != nil {
		if sym := c.attachedTestScope.Lookup(n.Name); sym != nil {
			c.fa.References[pos] = sym
			real := sym
			if real.Resolved != nil {
				real = real.Resolved
			}
			ty = real.Type
		}
		if ty == nil {
			if IsSynthesizedLine(n.Line) && synthSupportNames[n.Name] {
				return nil
			}
			c.report(c.undefinedTypeOrVariant(n))
		}
	} else {
		// derive Synthesized code (position in the synth band) referencing
		// a name from the closed compiler-known support set — protocol
		// interfaces, Ordering and its variants, the Bool singletons —
		// resolves through the compiler-known route, not the deriving
		// file's imports: stay silent and let the body check proceed
		// untyped (the checker is nil-lenient). Any OTHER unresolved name
		// at a synthesized position still errors, so a synthesizer bug
		// fails loudly.
		if IsSynthesizedLine(n.Line) && synthSupportNames[n.Name] {
			return nil
		}
		c.report(c.undefinedTypeOrVariant(n))
	}

	if ty == TypeTrue || ty == TypeFalse {
		// std/bool's host type `True` or `False`, imported by its own name
		// (`import std::bool.True`) or named in std/bool, names as a value
		// the Bool variant that embeds it, as `bool.Bool.True` and the
		// prelude's `True` do: Bool is the enum of `True` and `False`
		// (spec §4 *Primitive Types*).
		ty = TypeBool
	}

	// Still has unsolved (non-caller-scope) TypeParam_s — instantiate them
	// as fresh inference vars so downstream uses can resolve them.
	if _, ok := ty.(*EnumType); ok {
		ty = instantiateUnboundCalleeParams(ty, c.fnTypeParams, c)
	}

	return ty
}

// interfaceObjectType returns the interface type referred to by the `Object`
// of a field access, covering both the case where the checked type is
// already an *InterfaceType and the case where it's an imported TypeIdent
// whose proxy sym has Type=nil (requiring a Resolved lookup). An interface
// named through its module (`b.Show` in `b.Show.show(u)`) is the
// declaration the dotted qualifier names (recordDottedQualifier), so the
// call is an interface-qualified call of that interface as a bare one is.
func interfaceObjectType(c *checker, obj ast.Node, objTy Type) (*InterfaceType, bool) {
	if it, ok := objTy.(*InterfaceType); ok {
		return it, true
	}
	var pos Pos
	dotted := false
	switch o := obj.(type) {
	case *ast.Ident:
		pos = Pos{Line: o.Line, Col: o.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: o.Line, Col: o.Col}
	case *ast.FieldAccess:
		if o.Field == nil {
			return nil, false
		}
		pos, dotted = Pos{Line: o.Field.Line, Col: o.Field.Col}, true
	default:
		return nil, false
	}
	sym, ok := c.fa.References[pos]
	if !ok {
		sym, ok = c.fa.Definitions[pos]
	}
	if !ok || sym == nil {
		return nil, false
	}
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	if dotted && real.Kind != SymbolInterface {
		// `cfg.handler`: a field, whatever its type.
		return nil, false
	}
	if it, ok := real.Type.(*InterfaceType); ok {
		return it, true
	}
	return nil, false
}

// specializeInterfaceMethod returns the func type with the interface's own
// type parameters substituted from the argument's InterfaceType's TypeArgs,
// and true, when the callee is an interface method access whose first
// argument is itself typed as that same interface. Any other call gets ft
// and false. firstTy is the first argument's type when it was checked
// already, as a pipe stage's piped value was; nil has firstArg checked here.
// A direct call and a pipe stage share this, so `Iter.to_list(it)` and
// `it |> Iter.to_list()` are the same call at the same type.
func (c *checker) specializeInterfaceMethod(fn ast.Node, ft *FuncType, firstArg ast.Node, firstTy Type) (*FuncType, bool) {
	fa, ok := fn.(*ast.FieldAccess)
	if !ok {
		return ft, false
	}
	iface, ok := interfaceObjectType(c, fa.Object, nil)
	if !ok {
		return ft, false
	}
	if len(iface.TypeParamDefs) == 0 {
		return ft, false
	}
	argTy := firstTy
	if argTy == nil {
		// A collection literal is never typed as the interface itself, so it
		// specializes nothing. Checking it here, before its parameter's expected
		// type is known, would also check it a second time against whatever
		// expected type encloses the call: `.North` inside
		// `Iter.to_map([(.North, .Cave)])` would be reported against the call's
		// `Map<Direction, Place>`.
		switch firstArg.(type) {
		case *ast.ListLit, *ast.MapLit, *ast.TupleLit:
			return ft, false
		}
		// This check only reads the argument's type. checkCall checks every
		// argument again against its parameter, and that check reports; keeping
		// this one's diagnostics would report each error in the argument twice
		// (an undefined name inside `Iter.count(Iter.filter(xs, fn x -> ...))`).
		mark, undeterminedMark := len(c.errors), len(c.undetermined)
		argTy = c.checkNode(firstArg)
		c.errors = c.errors[:mark]
		c.undetermined = c.undetermined[:undeterminedMark]
	}
	argIface, ok := argTy.(*InterfaceType)
	if tp, isParam := argTy.(*TypeParam_); isParam {
		// A value of a type parameter bounded by the interface (`it: I`
		// with `where I: Iter<T>`) is the interface at the bound's
		// arguments.
		for _, b := range tp.Bounds {
			if b != nil && b.Name == iface.Name && len(b.TypeArgs) == len(iface.TypeParamDefs) {
				argIface, ok = b, true
				break
			}
		}
	}
	if !ok || argIface.Name != iface.Name || len(argIface.TypeArgs) != len(iface.TypeParamDefs) {
		return ft, false
	}
	subs := make(map[*TypeParam_]Type, len(iface.TypeParamDefs))
	for i, def := range iface.TypeParamDefs {
		subs[def] = argIface.TypeArgs[i]
	}
	params := make([]Type, len(ft.Params))
	for i, p := range ft.Params {
		params[i] = Substitute(p, subs)
	}
	return &FuncType{Params: params, Return: Substitute(ft.Return, subs), DefaultCount: ft.DefaultCount, WhereBounds: ft.WhereBounds}, true
}

// resolveBodyType resolves a binding's inline annotation — `held: Box = …`.
// That is a declaration position, so a generic must be fully applied here.
func (c *checker) resolveBodyType(te ast.TypeExpr) (Type, error) {
	return ResolveDeclaredType(te, c.reg, c.fnTypeParams, c.fa)
}

func (c *checker) registerImplBlockHover(n *ast.ImplBlock) {
	if n == nil || n.Line <= 0 || n.Col <= 0 {
		return
	}
	if n.Interface == nil && (n.Receiver == nil || IsSynthesizedLine(n.Receiver.LineNum())) {
		return
	}
	if n.Interface != nil && n.Receiver != nil && IsSynthesizedLine(n.Receiver.LineNum()) {
		return
	}

	info := &ImplInfo{
		Receiver:      typeExprHoverString(n.Receiver),
		GenericHeader: typeParamsHoverString(n.Generics),
		WhereClause:   whereClausesHoverString(n.WhereClauses),
		SourceBlock:   n.Interface == nil || (n.Receiver != nil && !IsSynthesizedLine(n.Receiver.LineNum())),
		Inherent:      n.Interface == nil,
	}
	if n.Interface != nil {
		info.Interfaces = []string{typeExprHoverString(n.Interface)}
	}
	c.registerImplKeywordHover(Pos{Line: n.Line, Col: n.Col}, n, info)
}

func (c *checker) registerImplKeywordHover(pos Pos, node ast.Node, info *ImplInfo) {
	if pos.Line <= 0 || pos.Col <= 0 || info == nil {
		return
	}
	if existing := c.fa.References[pos]; existing != nil && existing.Kind == SymbolImplKeyword && existing.Impl != nil {
		existing.Impl.Interfaces = mergeImplHoverInterfaces(existing.Impl.Interfaces, info.Interfaces)
		if existing.Impl.Receiver == "" {
			existing.Impl.Receiver = info.Receiver
		}
		if existing.Impl.GenericHeader == "" {
			existing.Impl.GenericHeader = info.GenericHeader
		}
		existing.Impl.SourceBlock = existing.Impl.SourceBlock || info.SourceBlock
		return
	}

	c.fa.References[pos] = &Symbol{
		Name: "impl",
		Kind: SymbolImplKeyword,
		Pos:  pos,
		Span: 4,
		Node: node,
		Impl: info,
	}
}

func mergeImplHoverInterfaces(existing, next []string) []string {
	seen := map[string]bool{}
	var out []string
	for _, name := range append(existing, next...) {
		if name == "" || seen[name] {
			continue
		}
		seen[name] = true
		out = append(out, name)
	}
	return out
}

func typeExprHoverString(te ast.TypeExpr) string {
	if te == nil {
		return ""
	}
	return te.TypeString()
}

func typeParamsHoverString(params []ast.TypeParam) string {
	if len(params) == 0 {
		return ""
	}
	parts := make([]string, 0, len(params))
	for _, param := range params {
		part := param.Name
		if len(param.Bounds) > 0 {
			bounds := make([]string, 0, len(param.Bounds))
			for _, bound := range param.Bounds {
				bounds = append(bounds, typeExprHoverString(bound))
			}
			part += ": " + strings.Join(bounds, " and ")
		}
		parts = append(parts, part)
	}
	return "<" + strings.Join(parts, ", ") + ">"
}

func whereClausesHoverString(clauses []ast.WhereConstraint) string {
	if len(clauses) == 0 {
		return ""
	}
	parts := make([]string, 0, len(clauses))
	for _, wc := range clauses {
		bounds := make([]string, 0, len(wc.Bounds))
		for _, bound := range wc.Bounds {
			if s := typeExprHoverString(bound); s != "" {
				bounds = append(bounds, s)
			}
		}
		if len(bounds) == 0 {
			continue
		}
		parts = append(parts, wc.Name+": "+strings.Join(bounds, " and "))
	}
	if len(parts) == 0 {
		return ""
	}
	return " where " + strings.Join(parts, ", ")
}

// MissingImplFunctionCode tags the error for an `impl Iface for T` block
// that lacks a function the interface requires. Its one argument is the
// function's name.
const MissingImplFunctionCode = "missing-impl-function"

// MissingFieldCode tags the error for a struct or variant literal that
// leaves out a field with no default. Its one argument is the field's name.
const MissingFieldCode = "missing-field"

// NonExhaustiveCaseCode tags the error for a `case` whose arms do not
// cover its subject. Its arguments are the variants no arm covers, when
// the subject is an enum and the error names them.
const NonExhaustiveCaseCode = "non-exhaustive-case"

// NoTypeMemberCode tags the error for `Type.member` where the type has no
// such member. Its arguments are the type's name and the member's.
const NoTypeMemberCode = "no-type-member"

// NoFieldCode tags the error for `value.field` where the value's struct
// type has no such field. Its arguments are the type and the field's name.
const NoFieldCode = "no-field"

// checkImplReceiverDeclared reports an impl block whose receiver names no
// type, at the name: `impl Greeter for Peon` with no `Peon` declared. Its
// functions were otherwise registered for a type nothing can hold, and a
// same-owner call into them reached the IR builder. A receiver that writes
// type arguments the type does not take (`impl S<Int>` for `struct S`) is
// reported the same way.
func (c *checker) checkImplReceiverDeclared(n *ast.ImplBlock) {
	if n.Receiver == nil {
		return
	}
	blockTP, _ := buildImplBlockTypeParams(c.fa, c.reg, n)
	_, err := ResolveTypeExpr(n.Receiver, c.reg, blockTP, c.fa)
	if IsSynthesizedLine(n.Line) {
		// A synthesized block's receiver is its declaration's, checked
		// there; resolving it here records its type.
		return
	}
	if te, isTypeErr := err.(TypeError); isTypeErr && (te.Code == UnknownTypeCode || te.Code == TypeArgCountCode) {
		c.report(te)
		return
	}
	c.checkImplReceiverArity(n)
}

// checkImplInterfaceArgsResolve reports a type argument of an impl header's
// interface that does not resolve, at the argument: the `Dbys` of
// `impl Add<Dbys, Day> for Day`. checkImplBlock resolves the whole header
// and, when that fails, skips every conformance check, and the builder
// reports only an interface name that is not declared. So the block was
// accepted and its functions registered under an interface instantiation no
// one could name, which a `+` on the receiver then reached. When every
// argument resolves, a header that writes more or fewer than the interface
// takes is reported at the interface's name (checkArity).
func (c *checker) checkImplInterfaceArgsResolve(n *ast.ImplBlock) {
	te := n.Interface
	if q, ok := te.(*ast.QualifiedType); ok {
		te = q.Member
	}
	g, ok := te.(*ast.GenericType)
	if !ok {
		return
	}
	blockTP, _ := buildImplBlockTypeParams(c.fa, c.reg, n)
	argsResolve := true
	for _, arg := range g.Params {
		if _, err := ResolveTypeExpr(arg, c.reg, blockTP, nil); err != nil {
			argsResolve = false
			if typeErr, isTypeErr := err.(TypeError); isTypeErr {
				c.report(typeErr)
			}
		}
	}
	if !argsResolve {
		return
	}
	// The interface takes as many type arguments as the header writes.
	if _, err := ResolveTypeExpr(n.Interface, c.reg, blockTP, nil); err != nil {
		if typeErr, isTypeErr := err.(TypeError); isTypeErr && typeErr.Code == TypeArgCountCode {
			c.report(typeErr)
		}
	}
}

func (c *checker) checkImplBlock(n *ast.ImplBlock) {
	// Every diagnostic this function and its callees produce at a
	// synthesized position is re-pointed off the synth band once the file
	// is checked. See repointSynthDiagnostics.
	c.registerImplBlockHover(n)
	c.checkSubtypeImpl(n)
	if IsSynthesizedLine(n.Line) && n.SynthOriginLine > 0 && n.Receiver != nil {
		// An impl the compiler wrote (a derive, the universal Debug, a
		// subtype's `option_from`) for a type with a part
		// of no type, or with a part whose type holds one
		// (hasPartOfNoType): the declaration's error says why, and the
		// functions read the part at a type it does not have. A derive's
		// other parts are still its demands.
		if hasPartOfNoType(c.reg.Lookup(TypeExprBaseName(n.Receiver))) {
			c.checkDerivedParts(n)
			return
		}
	}
	c.checkImplReceiverDeclared(n)
	if !IsSynthesizedLine(n.Line) {
		if n.Interface != nil {
			c.checkImplInterfaceArgsResolve(n)
			c.checkImplInstantiations(n)
			c.checkOneLiteralHandler(n)
		}
	}

	if n.Interface == nil {
		c.checkAppTypeMembers(TypeExprBaseName(n.Receiver), n.Items)
	}
	// Track the receiver type while checking implementation bodies.
	prevSelf := c.selfTypeName
	c.selfTypeName = TypeExprBaseName(n.Receiver)
	// Check each item's body.
	prevImpl := c.implBlock
	c.implBlock = n
	for _, item := range n.Items {
		c.checkAttachedTests(item)
		switch it := item.(type) {
		case *ast.FuncDef:
			c.checkFunc(it)
		case *ast.ExternFunc:
			c.checkExternFunc(it)
		case *ast.OnceBinding:
			c.checkOnce(it)
		}
	}
	c.selfTypeName = prevSelf
	c.implBlock = prevImpl

	if n.Interface == nil {
		return // inherent block — no interface conformance to assert
	}

	// Resolve the interface and the receiver's structural surface, then assert
	// field conformance (the universal-conformance-assertion semantics of an
	// interface-impl block; structural-only interfaces are satisfied by an
	// empty block).
	// The header's interface type arguments may name the block's own type
	// parameters (`impl Store<String, T> for Cache<T>`), so resolve it with
	// them in scope; resolved without, `T` is undefined and every check below
	// was skipped.
	blockTP, _ := buildImplBlockTypeParams(c.fa, c.reg, n)
	// A bare interface name that is neither a block type parameter nor a
	// registered type ends the check here, as the failed ResolveTypeExpr
	// below would, but without building that error's did-you-mean hint over
	// every registered name, which nothing reads. The name-only Debug impl
	// synthesized for an opaque or host type in a file that does not import
	// Debug is this shape. The header is recorded as naming
	// no type (TypeExprTypes), as the failed resolution would record it.
	if st, ok := n.Interface.(*ast.SimpleType); ok {
		if _, isParam := blockTP[st.Name]; !isParam && c.reg.Lookup(st.Name) == nil {
			c.fa.recordTypeExprType(st, nil)
			return
		}
	}
	ifaceTy, err := ResolveTypeExpr(n.Interface, c.reg, blockTP, c.fa)
	if err != nil || ifaceTy == nil {
		return
	}
	iface, ok := ifaceTy.(*InterfaceType)
	if !ok {
		return // not an interface (builder already errored)
	}
	if c.checkDerivedInterface(n, iface) {
		return
	}
	c.checkDerivedParts(n)
	recvName := TypeExprBaseName(n.Receiver)
	if recvName == "" {
		return
	}

	// Method-signature conformance: every `fn` / `host fn` item must match
	// the interface method's parameter and return types (with `self` → the
	// receiver). The dispatch path never validates it, so without this check
	// a mistyped impl method would slip through. Reuse the same implementation-signature comparator over
	// the items' already-resolved FuncTypes.
	c.validateImplBlockMethodSignatures(n, iface, blockTP)
}

// interfaceReqSubs is the interface's own type-argument substitution, so an
// impl of `Add<Days, Day>` compares against the interface's signatures with
// `Days` and `Day` in place of its parameters. `self` is not in here, because
// the right binding differs per caller: the method validator takes it from the
// impl's own self-position parameter (the applied receiver), and
// requiredImplSignature binds it to the receiver.
func interfaceReqSubs(iface *InterfaceType) map[*TypeParam_]Type {
	subs := make(map[*TypeParam_]Type, len(iface.TypeParamDefs)+1)
	for i, def := range iface.TypeParamDefs {
		if i < len(iface.TypeArgs) {
			subs[def] = iface.TypeArgs[i]
		}
	}
	return subs
}

// interfaceReqSubsWithSelf is interfaceReqSubs plus `self` → the receiver.
func interfaceReqSubsWithSelf(iface *InterfaceType, recvTy Type) map[*TypeParam_]Type {
	subs := interfaceReqSubs(iface)
	if iface.SelfParam != nil && recvTy != nil {
		subs[iface.SelfParam] = recvTy
	}
	return subs
}

// implDiagPos answers where a diagnostic about `n`'s contents should point.
//
// A block SYNTHESIZED for a declaration (`@derive`, or the universal-default
// Debug) carries positions in the synth band, and those name a line no
// programmer can navigate to and no editor can resolve — a real one reached a
// user as `line 1077657600, col 1: impl function 'inspect': return type Bool
// does not match interface 'Debug' return type String`, which is a real
// mis-attribution wearing a fabricated address. The programmer wrote the
// DECLARATION, so that is what the error names.
//
// Hand-written blocks record no origin and keep their own position.
func implDiagPos(n *ast.ImplBlock, fallback Pos) Pos {
	if n != nil && n.SynthOriginLine > 0 && IsSynthesizedLine(fallback.Line) {
		return Pos{Line: n.SynthOriginLine, Col: n.SynthOriginCol}
	}
	return fallback
}

// repointSynthDiagnostics moves every diagnostic of the file's check whose
// position is in the synthesized band onto the declaration the impl holding
// that position was synthesized for (repointSynthBandErrors). bodies are
// the file's nodes with the universal Debug of each type its bodies declare.
//
// implDiagPos above covers the diagnostics checkImplBlock raises ITSELF, one
// call site at a time. It does not cover the ones its callees raise while
// checking a synthesized BODY, nor the ones the passes after the walk raise
// at a synthesized node (checkUndeterminedPatternBindings, which reports a
// name a pattern bound once every body is checked), and those reach users
// too. Two examples, both from `derive FromJson for P` / `derive ToJson for
// P` in a file that does not also name `Json`:
//
//	line 1431977984, col 84: unknown type "Json.ShapeError"
//	line 1431994368, col 7:  undefined type Json.Obj
//
// 1431977984 decodes as synthSlot(synthOriginConformance, 2, synthKindFromJson)
// — a legitimate slot, not an uninitialized field. What is wrong is that it
// escaped into a message, so the fix is a position rewrite rather than a
// position repair. The slot a position is in names the impl, so the rewrite
// runs once, over every error the check found.
//
// THE DIAGNOSTIC IS KEPT, NOT DROPPED. synthSupportNames' rule is that an
// unresolved name in a synthesized body "still errors loudly, keeping the
// synthesizer-bug net intact", and a synthesizer bug the user cannot see is
// worse than one reported at the `derive` line.
//
// ONLY THE TypeError IS TOUCHED. fa.Definitions and fa.References key the
// impl item's resolved signature BY POSITION, and re-pointing a NODE instead
// of the error would make that lookup miss and silently delete every signature
// mismatch on every synthesized impl. This function has no access to either
// map, which is the point.
func (c *checker) repointSynthDiagnostics(bodies []ast.Node) {
	c.errors = repointSynthBandErrors(c.errors, func(each func(path string, nodes []ast.Node)) {
		each("", bodies)
	})
}

// repointSynthErrors moves each error in errs whose position lies in the
// synthesized band onto the declaration the block n was synthesized for.
// Every pass that reports on an impl block (the builder, the type builder,
// the checker) runs its new errors through it, so it is the one place an
// error a synthesized body raised is put in the programmer's terms
// (inUserTerms). A hand-written block records no origin and its errors keep
// their own position.
func repointSynthErrors(n *ast.ImplBlock, errs []TypeError) {
	if n == nil || n.SynthOriginLine <= 0 {
		return
	}
	for i := range errs {
		if !IsSynthesizedLine(errs[i].Line) {
			continue
		}
		errs[i].Line = n.SynthOriginLine
		errs[i].Col = n.SynthOriginCol
		errs[i].EndLine, errs[i].EndCol = 0, 0
		errs[i].Message = inUserTerms(n, errs[i].Message)
		if len(errs[i].Hints) > 0 {
			hints := make([]string, len(errs[i].Hints))
			for j, h := range errs[i].Hints {
				hints[j] = inUserTerms(n, h)
			}
			errs[i].Hints = hints
		}
	}
}

// hiddenQualifier is a qualifier through a hidden import's alias, which
// holds a `$` no source can write (`json$.`, `phrase$.`).
var hiddenQualifier = regexp.MustCompile(`\b[a-z_][a-z0-9_]*\$[0-9]*\.`)

// generatedName is a name a synthesized body binds (`__value_email`,
// `__err`, `__a0`, derive_synthesis.go), quoted or not, which the
// programmer never wrote.
var generatedName = regexp.MustCompile("['`]?\\b__[a-z][A-Za-z0-9_]*['`]?")

// inUserTerms is msg, an error or a hint the synthesized block n's body
// raised, in the terms of the declaration n was written for: the
// qualifiers through hidden imports are taken out, since they name nothing
// the programmer wrote and the name after one is the type as its file
// writes it, and each name the body binds is said as a value of the impl.
func inUserTerms(n *ast.ImplBlock, msg string) string {
	if strings.Contains(msg, "$") {
		msg = hiddenQualifier.ReplaceAllString(msg, "")
	}
	if !strings.Contains(msg, "__") {
		return msg
	}
	impl := fmt.Sprintf("the functions the compiler writes for `%s`", TypeExprBaseName(n.Receiver))
	if n.Interface != nil {
		impl = fmt.Sprintf("the `%s` impl the compiler writes for `%s`", TypeExprBaseName(n.Interface), TypeExprBaseName(n.Receiver))
	}
	return generatedName.ReplaceAllString(msg, "a value "+impl+" binds")
}

// validateImplBlockMethodSignatures checks each item of an interface-impl
// block against the interface's MethodSig: the method must be declared on the
// interface, take the same number of parameters, and match each parameter
// type and the return type after the header's type arguments replace the
// interface's parameters. Covers `fn` and `host fn` items alike (both carry a
// resolved FuncType from buildImplBlockTypes). The comparator is
// implSigMatcher: the block's own type parameters (blockTP) are rigid.
func (c *checker) validateImplBlockMethodSignatures(n *ast.ImplBlock, iface *InterfaceType, blockTP map[string]*TypeParam_) {
	recvName := TypeExprBaseName(n.Receiver)
	matcher := newImplSigMatcher(iface, blockTP)
	recvTy, err := ResolveTypeExpr(n.Receiver, c.reg, blockTP, nil)
	if err != nil {
		recvTy = nil
	}
	for _, item := range n.Items {
		var name string
		var pos Pos
		var params []ast.Param
		var typeParams []ast.TypeParam
		switch it := item.(type) {
		case *ast.FuncDef:
			name, pos, params, typeParams = it.Name, Pos{Line: it.Line, Col: it.Col}, it.Params, it.TypeParams
		case *ast.ExternFunc:
			name, pos, params, typeParams = it.Name, Pos{Line: it.Line, Col: it.Col}, it.Params, it.TypeParams
		default:
			continue
		}
		// pos KEYS the Definitions lookup below and must stay the item's own
		// position; dpos is only where a diagnostic points.
		dpos := implDiagPos(n, pos)
		var sig *MethodSig
		for i := range iface.Methods {
			if iface.Methods[i].Name == name {
				sig = &iface.Methods[i]
				break
			}
		}
		if sig == nil {
			c.addError(dpos.Line, dpos.Col, fmt.Sprintf("impl '%s' for '%s': function '%s' is not part of the interface", iface.Name, recvName, name))
			continue
		}
		// Final-default rule: a non-`open` interface default is final, so an
		// impl may not override it. A host-backed default (`host fn`) is final
		// the same way unless declared `open extern`.
		// A default whose `where self` the receiver does not meet is not
		// the receiver's, so writing the function overrides nothing.
		// So is a default that would open an opaque receiver from outside
		// its file.
		if (sig.HasDefault || sig.Extern) && !sig.Open && !c.defaultWithheld(sig, iface, recvTy, c.recPos(pos.Line, pos.Col)) {
			c.addError(dpos.Line, dpos.Col, fmt.Sprintf("impl function '%s': '%s' is a final default on interface '%s'; mark it `open` on the interface to allow overriding", name, name, iface.Name))
			continue
		}
		sym := c.fa.Definitions[pos]
		if sym == nil {
			continue
		}
		ft, ok := sym.Type.(*FuncType)
		if !ok || ft == nil {
			continue // unresolved signature — buildImplBlockTypes already errored
		}
		required := c.requiredImplSignature(iface, sig, recvTy)
		mismatch := func(msg string) {
			c.report(TypeError{Line: dpos.Line, Col: dpos.Col, Message: msg}.WithHint(required))
		}
		if len(ft.Params) != len(sig.Params) {
			mismatch(fmt.Sprintf("impl function '%s' takes %d parameters, but interface '%s' declares %d", name, len(ft.Params), iface.Name, len(sig.Params)))
			continue
		}
		// `self` substitutes to the impl's OWN resolved self-position parameter
		// — the applied receiver (e.g. `List<T>`), so `self` inside the return
		// type (`Option<(T, self)>`) compares correctly. reg.Lookup(recvName)
		// gives the bare, unapplied generic (`List`), which wouldn't unify with
		// `List<T>`. An interface function whose `self` appears only in other
		// positions (`fn make() -> self`, `FromJson.from_json(json: Json):
		// Result<self, E>`) has no self-position parameter, and there `self` is
		// the receiver as the header resolves it (recvTy, applied, with the
		// block's own type parameters rigid). Left unsubstituted, `self` bound
		// to whatever the impl wrote, so `impl Make for Day { fn make() -> Int }`
		// was accepted.
		subs := interfaceReqSubs(iface)
		if iface.SelfParam != nil {
			for i := range sig.Params {
				if isSelfPositionParam(sig.Params[i], iface) && i < len(ft.Params) && ft.Params[i] != nil {
					subs[iface.SelfParam] = ft.Params[i]
					break
				}
			}
			if _, seeded := subs[iface.SelfParam]; !seeded && recvTy != nil {
				subs[iface.SelfParam] = recvTy
			}
		}
		match := matcher.function(typeParams)
		for i := range ft.Params {
			// Parameter-name conformance (Swift-style, matching the decorator
			// path): a non-self-position parameter's name must match the
			// interface declaration. The self/receiver param name is free, and a
			// destructured parameter, or one written as its type alone, has no
			// user-facing name to compare; an interface parameter written as
			// its type alone names none for the impl to match.
			// The discard form `_style` matches `style`: a call names its
			// arguments by the interface's names, so the prefix only says the
			// body does not read it.
			if i < len(params) && i < len(sig.ParamNames) && sig.ParamNames[i] != "" &&
				!isSelfPositionParam(sig.Params[i], iface) && params[i].Destructure == nil && !params[i].TypeOnly &&
				params[i].Name != sig.ParamNames[i] && params[i].Name != "_"+sig.ParamNames[i] {
				p := params[i]
				pp := implDiagPos(n, Pos{Line: p.Line, Col: p.Col})
				e := TypeError{Line: pp.Line, Col: pp.Col, Message: fmt.Sprintf("impl function '%s': parameter name '%s' does not match interface declaration '%s'", name, p.Name, sig.ParamNames[i])}
				if pp.Line == p.Line {
					e.EndLine, e.EndCol = p.Line, p.Col+len(p.Name)
				}
				if r, ok := c.interfaceFunctionRelated(n, name, "interface function '"+name+"' is declared here"); ok {
					e = e.WithRelated(r)
				}
				c.report(e.WithHint(fmt.Sprintf("rename it '%s'", sig.ParamNames[i])))
			}
			// A self-position parameter is the receiver: `self` stands for it on
			// the interface side, so the impl must write the receiver there.
			// `impl Greeter for Peon { fn greet(p: Person) }` registered a
			// Person function under Peon, which a same-owner call from
			// another Person impl then reached.
			if isSelfPositionParam(sig.Params[i], iface) {
				if recvTy != nil && ft.Params[i] != nil && !typesEqualIn(recvTy, ft.Params[i], eqStrict) {
					mismatch(c.typef("impl function '%s': parameter %d has type %s, but it stands for `self`, which this block implements for %s", name, i+1, ft.Params[i], recvTy))
				}
				continue
			}
			expected := Substitute(sig.Params[i], subs)
			actual := ft.Params[i]
			if expected == nil || actual == nil {
				continue
			}
			if !match.match(expected, actual) {
				mismatch(c.typef("impl function '%s': parameter %d has type %s, but interface '%s' declares %s", name, i+1, actual, iface.Name, expected))
			} else if et, emb, ok := embedsDowncast(actual, expected); ok {
				mismatch(c.typef("impl function '%s': parameter %d has type %s, but interface '%s' declares %s, and %s may hold a variant other than %s", name, i+1, actual, iface.Name, expected, et, emb))
			}
		}
		// A return written on neither side is Unit, so an interface function
		// with no return type requires an impl with none.
		expectedRet := normalizeReturn(sig.Return)
		if sig.Return != nil {
			expectedRet = normalizeReturn(Substitute(sig.Return, subs))
		}
		if actualRet := normalizeReturn(ft.Return); !match.match(expectedRet, actualRet) {
			mismatch(c.typef("impl function '%s': return type %s does not match interface '%s' return type %s", name, actualRet, iface.Name, expectedRet))
		} else if et, emb, ok := embedsDowncast(expectedRet, actualRet); ok {
			mismatch(c.typef("impl function '%s': return type %s does not match interface '%s' return type %s, and %s may hold a variant other than %s", name, actualRet, iface.Name, expectedRet, et, emb))
		}
		match.consistent(true)
		if fd, ok := item.(*ast.FuncDef); ok && ownTypeParams(iface, sig) {
			if c.fa.ImplFuncTypeParams == nil {
				c.fa.ImplFuncTypeParams = map[*ast.FuncDef]map[string]string{}
			}
			c.fa.ImplFuncTypeParams[fd] = match.counterparts()
			c.recordImplInstantiation(iface, fd, c.fa.ImplFuncTypeParams[fd])
		}
		for _, extra := range match.extraWhereBounds(sig, ft) {
			msg := fmt.Sprintf("impl function '%s': `where %s: %s` is not required by interface '%s', and a call through the interface does not check it", name, extra.param, extra.iface, iface.Name)
			if extra.implParam {
				msg += fmt.Sprintf("; put it on the impl block (`impl ... where %s: %s`)", extra.param, extra.iface)
			}
			c.addError(dpos.Line, dpos.Col, msg)
		}
	}

	// Completeness: every interface method without a default body must be
	// supplied by the block. An interface-impl block that omits a required
	// method must error here (otherwise the omission only surfaces as a runtime
	// dispatch miss, or silently never, when the method is never called).
	// Methods with a default body are optional; a marker interface has no
	// methods, so an empty block satisfies it. One block per (Iface, T) is
	// guaranteed by the coherence check, so every required method must live in
	// THIS block. A derive's block that writes no function is answered by
	// its type's shape (derivesByShape), and needs none.
	if derivesByShape(n) {
		return
	}
	if subtypeOf(recvTy) != nil {
		// An impl for a subtype is refused whole at its header
		// (checkSubtypeImpl), so what it would lack is no second error.
		return
	}
	supplied := make(map[string]bool, len(n.Items))
	for _, item := range n.Items {
		switch it := item.(type) {
		case *ast.FuncDef:
			supplied[it.Name] = true
		case *ast.ExternFunc:
			supplied[it.Name] = true
		}
	}
	for i := range iface.Methods {
		m := &iface.Methods[i]
		// HasDefault (Nomi default) and Extern (host-backed default) are both
		// provided to implementors, so neither is required.
		if supplied[m.Name] {
			continue
		}
		if m.HasDefault {
			if missing := c.missingSelfBounds(m, iface, recvTy, c.recPos(n.Line, n.Col)); len(missing) > 0 {
				needs := selfBoundsText(missing)
				e := implHeaderError(n, fmt.Sprintf("`%s` does not implement %s, which `%s.%s`'s default requires (`where self: %s`)", recvName, needs, iface.Name, m.Name, selfBoundsText(substitutedBounds(m.SelfBounds, ifaceArgSubs(iface))))).
					WithHint(selfBoundHint(missing, recvName, recvTy, m.Name))
				if r, ok := c.interfaceFunctionRelated(n, m.Name, "'"+m.Name+"' is declared here"); ok {
					e = e.WithRelated(r)
				}
				c.report(e)
			} else if refusal := c.selfDefaultRefusal(recvName, recvTy, iface, m); refusal != "" {
				e := implHeaderError(n, refusal)
				if r, ok := c.interfaceFunctionRelated(n, m.Name, "'"+m.Name+"' is declared here"); ok {
					e = e.WithRelated(r)
				}
				c.report(e)
			}
			continue
		}
		if m.Extern {
			continue
		}
		// Common slip: the type has an inherent method of the same name. Point
		// at it instead of reporting the method as absent.
		if c.hasUntaggedMethod(recvName, m.Name) {
			c.addError(n.Line, n.Col, fmt.Sprintf("`fn %s` on '%s' is a type function, not an implementation function; move it into an `impl %s for %s` block to satisfy the interface", m.Name, recvName, withTypeParams(iface.Name, strings.Join(iface.TypeParams, ", ")), recvName))
			continue
		}
		e := implHeaderError(n, fmt.Sprintf("impl '%s' for '%s': missing function '%s' required by interface '%s'", iface.Name, recvName, m.Name, iface.Name)).
			coded(MissingImplFunctionCode, m.Name)
		if r, ok := c.interfaceFunctionRelated(n, m.Name, "'"+m.Name+"' is declared here"); ok {
			e = e.WithRelated(r)
		}
		c.report(e)
	}
}

// hasUntaggedMethod reports whether the receiver type has an inherent
// method of the given name. Used to turn a bare "missing method" diagnostic
// into a "put this method in the interface implementation block" hint.
func (c *checker) hasUntaggedMethod(recvName, methodName string) bool {
	if c.fa == nil {
		return false
	}
	sym := c.fa.LookupVisibleTypeMethod(recvName, methodName)
	return sym != nil && !sym.IsImplMethod
}

// typeString renders a Type for error messages, falling back to
// "<unknown>" when the type is nil. Trivial wrapper around .String() so
// the field-validation error path doesn't have to nil-check inline.
func typeString(t Type) string {
	if t == nil {
		return "<unknown>"
	}
	return t.String()
}

// isSelfPositionParam reports whether a parameter type IS the self type-param
// itself (so the impl is free to rename the corresponding param). Composite
// types containing self (like `Option<self>`) are not considered self-position.
func isSelfPositionParam(t Type, iface *InterfaceType) bool {
	if iface.SelfParam == nil {
		return false
	}
	tp, ok := t.(*TypeParam_)
	return ok && tp == iface.SelfParam
}

// requiredImplSignature is the hint on an impl function whose arity,
// parameter types or return type differ from the interface's: the function
// the impl must write, with the header's type arguments in place of the
// interface's parameters and the receiver in place of `self`.
// `impl Add<Days, Day> for Day` requires `fn add(lhs: Day, rhs: Days) -> Day`.
// An interface parameter the header gives no argument for keeps its name.
func (c *checker) requiredImplSignature(iface *InterfaceType, sig *MethodSig, recvTy Type) string {
	subs := interfaceReqSubsWithSelf(iface, recvTy)
	params := make([]string, len(sig.Params))
	for i, p := range sig.Params {
		ty := typeString(Substitute(p, subs))
		if i < len(sig.ParamNames) && sig.ParamNames[i] != "" {
			params[i] = sig.ParamNames[i] + ": " + ty
		} else {
			params[i] = ty
		}
	}
	ret := ""
	if sig.Return != nil && !isUnitLike(sig.Return) {
		ret = " -> " + typeString(Substitute(sig.Return, subs))
	}
	return fmt.Sprintf("interface '%s' requires `fn %s(%s)%s`", iface, sig.Name, strings.Join(params, ", "), ret)
}

// checkInterfaceDefaults type-checks each Nomi-bodied default method in an
// interface. Interface default bodies are not top-level FuncDefs, but they
// should obey the same body/return rules and may call sibling interface
// functions by bare name.
func (c *checker) checkInterfaceDefaults(n *ast.InterfaceDef) {
	it, ok := c.reg.Lookup(n.Name).(*InterfaceType)
	if !ok || it == nil {
		return
	}

	prevIface := c.currentInterface
	c.currentInterface = n.Name
	defer func() { c.currentInterface = prevIface }()

	for i := range n.Methods {
		m := &n.Methods[i]
		if m.Body == nil {
			continue
		}
		ft := interfaceDefaultMethodFuncType(it, m.Name)
		if ft == nil {
			continue
		}

		prevReturn := c.returnTy
		c.returnTy = ft.Return
		prevFn := c.currentFnName
		c.currentFnName = m.Name
		prevBoundary := c.tryBoundary
		c.tryBoundary = "fn " + m.Name
		restoreExits := c.enterBoundaryExits()
		prevTP := c.fnTypeParams
		c.fnTypeParams = collectTypeParamsByName(ft)
		restoreWhereBounds := c.pushWhereBounds(ft.WhereBounds)
		restoreSelf := c.enterDefaultSelf(it, m.Name)
		// A destructuring parameter's names (`self(n)`, `(a, b): (Int,
		// Int)`) are typed from the parameter's type, as in a function.
		c.checkDestructureParams(m.Params, ft)
		c.checkParamDefaults(m.Params, ft)

		var bodyTy Type
		if block, ok := m.Body.(*ast.Block); ok {
			bodyTy = c.checkBlockExpectingReturn(block)
		} else {
			bodyTy = c.checkNode(m.Body)
		}

		restoreSelf()
		restoreWhereBounds()
		c.fnTypeParams = prevTP
		restoreExits()
		c.tryBoundary = prevBoundary
		c.currentFnName = prevFn
		c.returnTy = prevReturn

		if bodyTy != nil && ft.Return != nil && !TypeAssignable(ft.Return, bodyTy) {
			matched := false
			if isBoolVariantVsBool(bodyTy, ft.Return) {
				matched = true
			}
			if !matched && containsTypeVar(bodyTy) {
				if err := c.unifyInto(ft.Return, bodyTy, nil); err == nil {
					matched = true
				}
			}
			if !matched && c.unifiesAsResult(ft.Return, bodyTy, collectTypeParamsByName(ft)) {
				matched = true
			}
			if !matched && c.argMatchesParam(bodyTy, ft.Return, c.site(m.Line, m.Col, RecordingKindInterfaceTypedParam)) {
				matched = true
			}
			if !matched {
				c.addMismatch(m.Line, m.Col, ft.Return, bodyTy, c.typef("return type mismatch: expected %s, got %s", ft.Return, bodyTy))
			}
		}
		c.checkDefaultRecursion(n, it, m)
	}
}

// pushWhereBounds makes the current function's `where` constraints visible
// while checking its body. It feeds the same bound paths used by
// `T.member(...)`, bounded field access, and generic return conformance. The
// mutation is scoped to the current body check and restored immediately
// afterward, so declaration rendering still reflects the
// source syntax.
func (c *checker) pushWhereBounds(bounds []WhereBound) func() {
	if len(bounds) == 0 {
		return func() {}
	}
	originals := map[*TypeParam_][]*InterfaceType{}
	for _, wb := range bounds {
		if wb.Param == nil || len(wb.Bounds) == 0 {
			continue
		}
		if _, ok := originals[wb.Param]; !ok {
			originals[wb.Param] = wb.Param.Bounds
		}
		wb.Param.Bounds = append(wb.Param.Bounds, wb.Bounds...)
	}
	return func() {
		for tp, original := range originals {
			tp.Bounds = original
		}
	}
}

// recordWhereBoundDemands enforces and records function-level `where` bounds
// at a call site. The callee FuncType carries the WhereBounds; for each, the
// constrained type variable's concrete binding is read straight from `subs`
// (the WhereBound.Param pointer is the exact one the receiver/args solving
// bound) and then checked + recorded like any generic interface constraint.
func (c *checker) recordWhereBoundDemands(ft *FuncType, subs map[*TypeParam_]Type, line, col, errCol int) {
	for _, wb := range ft.WhereBounds {
		concrete, ok := subs[wb.Param]
		if !ok {
			continue
		}
		for _, bound := range wb.Bounds {
			if !typeImplementsInterface(c, concrete, bound, c.site(line, col, RecordingKindGenericBoundCheck)) {
				c.callBoundError(c.recPos(line, col), line, errCol, concrete, bound, wb.Param.Name_)
				continue
			}
			if fits, have := c.boundArgsFit(concrete, bound, subs); !fits {
				c.boundArgsError(line, errCol, concrete, bound, wb.Param.Name_, subs, have)
				continue
			}
			if c.boundArgsAmbiguous(line, errCol, concrete, bound, subs) {
				continue
			}
			c.recordBoundConformance(concrete, bound.Name, bound.Origin, c.site(line, col, RecordingKindGenericBoundCheck))
		}
	}
}

// solveFromWhereImpls solves the type parameters a generic `where` bound's
// arguments name from the impl the bound's solved subject has: with `L`
// solved to Day and `impl Add<Days, Day> for Day` the only impl of Add for
// Day whose arguments unify with the bound's `Add<R, Out>` under what subs
// already holds, R and Out are Days and Day. A subtype subject reads
// its base's impls. A bound whose subject is not
// concrete, or that two impls would answer differently, solves nothing. It
// reports whether it solved anything.
func (c *checker) solveFromWhereImpls(ft *FuncType, subs map[*TypeParam_]Type) bool {
	if c.fa == nil {
		return false
	}
	solvedAny := false
	for range ft.WhereBounds {
		progress := false
		for _, wb := range ft.WhereBounds {
			subject, ok := subs[wb.Param]
			if !ok {
				continue
			}
			concrete := resolveTypeVar(subject)
			if ContainsTypeParam(concrete) || containsTypeVar(concrete) {
				continue
			}
			for _, bound := range wb.Bounds {
				if bound == nil || len(bound.TypeArgs) == 0 || !anyTypeArgOpen(bound.TypeArgs, subs) {
					continue
				}
				var answer map[*TypeParam_]Type
				var answerArgs []Type
				ambiguous := false
				// A subtype has its base's impls: with T solved to
				// NonNegativeInt, `T: Averageable<R>` reads Int's impl.
				implsOf := concrete
				for dt := subtypeOf(implsOf); dt != nil && dt.Inner != nil; dt = subtypeOf(implsOf) {
					implsOf = dt.Inner
				}
				for _, args := range c.implArgLists(implsOf, bound.Name) {
					if len(args) != len(bound.TypeArgs) {
						continue
					}
					trial := make(map[*TypeParam_]Type, len(subs))
					for k, v := range subs {
						trial[k] = v
					}
					fits := true
					for i, a := range bound.TypeArgs {
						if c.unify(a, args[i], trial) != nil {
							fits = false
							break
						}
					}
					if !fits {
						continue
					}
					if answer != nil && !sameTypeArgs(answerArgs, args) {
						ambiguous = true
						break
					}
					answer, answerArgs = trial, args
				}
				if answer == nil || ambiguous {
					continue
				}
				for k, v := range answer {
					if _, had := subs[k]; !had {
						subs[k] = v
						progress = true
					}
				}
			}
		}
		if !progress {
			break
		}
		solvedAny = true
	}
	return solvedAny
}

// anyTypeArgOpen reports whether a type parameter in args is not in subs.
func anyTypeArgOpen(args []Type, subs map[*TypeParam_]Type) bool {
	for _, a := range args {
		if ContainsTypeParam(Substitute(a, subs)) {
			return true
		}
	}
	return false
}

// checkPartialParamStructs enforces that every `Partial<T>` parameter of a
// generic callee resolves to a struct once T is solved. `Partial<T>` is a deep
// partial of a struct's *fields*, so a non-struct inner has nothing to patch:
// `Struct.update(5, 5)` solves the `updates: Partial<T>` parameter to
// `Partial<Int>`, which the runtime would reject only at execution time
// ("first argument must be a struct"). Surfacing it here turns that runtime
// trap into a compile-time error — the call-site complement to the type
// resolver's concrete-inner check (which handles a literal `Partial<Int>`
// annotation). A param whose inner is still generic (T unsolved) is skipped;
// only a fully-solved non-struct inner is an error.
func (c *checker) checkPartialParamStructs(ft *FuncType, subs map[*TypeParam_]Type, line, col int) {
	for _, p := range ft.Params {
		pt, ok := p.(*PartialType)
		if !ok {
			continue
		}
		inner := Substitute(pt.Inner, subs)
		if isSolvedParam(inner) && !isStructShaped(inner) {
			c.addError(line, col, fmt.Sprintf(
				"Partial<%s> is invalid: `%s` is not a struct, so it has no fields to patch", inner, inner))
		}
	}
}

// enforceStructConformance rejects an interface-qualified call whose receiver
// solved to a non-struct when the interface is the universal `Struct`. Struct
// conformance is structural and missing-impl-exempt, so this call-site check is
// the sole enforcement that `Struct.method(x)` is handed an actual struct — and
// it produces the principled "X does not implement Struct" message rather than
// the incidental `Partial<self>` one. Returns true when it emitted an error, so
// the caller can suppress the now-redundant checkPartialParamStructs diagnostic
// for the same call. A still-generic self (type param / inference var) is
// skipped — only a fully-solved non-struct is an error.
func (c *checker) enforceStructConformance(ifaceName string, concrete Type, method string, line, col int) bool {
	if ifaceName != "Struct" || concrete == nil {
		return false
	}
	if ContainsTypeParam(concrete) || containsTypeVar(concrete) {
		return false
	}
	if isStructShaped(concrete) {
		return false
	}
	c.addError(line, col, fmt.Sprintf(
		"%s does not implement Struct (required by Struct.%s — only structs, named or anonymous, satisfy Struct)",
		concrete, method))
	return true
}

// interfaceMethodFuncType constructs a FuncType for `iface.method` from the
// interface's stored MethodSig, as declared: `self` is the interface's
// SelfParam, a type parameter a call solves to the type the call is for
// (its receiver, or where its result goes), and a generic interface's own
// parameters are type parameters the call solves from that type's impl
// (solveInterfaceArgs). Returns nil when the method isn't declared on the
// interface.
func interfaceMethodFuncType(iface *InterfaceType, name string) *FuncType {
	if iface == nil {
		return nil
	}
	for _, m := range iface.Methods {
		if m.Name == name {
			params := make([]Type, len(m.Params))
			copy(params, m.Params)
			// A method with no declared return type is Unit (e.g.
			// `each(source: self, f: (T) -> Unit)`); still build a FuncType so
			// its callback args get generic inference rather than dropping it.
			ret := m.Return
			if ret == nil {
				ret = TypeUnit
			}
			return &FuncType{Params: params, Return: ret, DefaultCount: m.DefaultCount, WhereBounds: m.WhereBounds}
		}
	}
	return nil
}

// callFnTypeFromResolved returns the callee's type via the Resolved indirection
// that import proxy symbols carry. Used as a narrow fallback in checkCall when
// the direct symbol lookup returned nil, so that calls to imported variant
// constructors and functions resolve to the real signature without changing
// the broader behavior of checkIdent/checkTypeIdent. Walks the full Resolved
// chain (not just one hop) so multi-hop re-export chains — A re-exports from
// B which re-exports from C — reach C's original symbol whose `.Type` is set.
// Returns nil when the node is not an ident/type-ident, or no Resolved chain
// reaches a typed symbol.
func (c *checker) callFnTypeFromResolved(node ast.Node) Type {
	var pos Pos
	switch n := node.(type) {
	case *ast.Ident:
		pos = Pos{Line: n.Line, Col: n.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: n.Line, Col: n.Col}
	default:
		return nil
	}
	sym, ok := c.fa.References[pos]
	if !ok {
		sym, ok = c.fa.Definitions[pos]
	}
	if !ok || sym == nil {
		return nil
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Type
}

// checkRangeLit checks a `..` / `..=` range literal. Operands must have the
// same Comparable type, or join as a subtype and its ancestor do
// (subtypeJoin). Result type is the stdlib `Range<T>` struct. Where
// a `Range<T>` with T closed is expected, each endpoint is checked against
// T, so it fills what the endpoints leave open: `c: Range<List<Int>> =
// []..[]` (spec §5 *Type arguments from the arguments*).
func (c *checker) checkRangeLit(n *ast.RangeLit, expected Type) Type {
	// A range literal where a subtype of Range is expected builds it, as
	// `[1, 2]` builds a NonEmptyList: checked against the Range at the end
	// of the subtype's chain, its rules run when the program is compiled
	// (checkCollectionSubtypeLit).
	if dt, ok := resolveTypeVar(expected).(*DistinctType); ok && subtypeOf(dt) != nil && c.buildsDistinct(dt) {
		if in := resolveTypeVar(subtypeBaseOf(dt)); isStdRangeType(in) {
			ty := c.checkRangeLit(n, in)
			if ty == nil {
				return nil
			}
			return c.checkCollectionSubtypeLit(n, c.distinctLiteralType(dt, in, ty))
		}
	}
	var endpoint Type
	if st, ok := resolveTypeVar(expected).(*StructType); ok && isStdRangeType(st) && concreteExpected(st.TypeArgs[0]) {
		endpoint = st.TypeArgs[0]
	}
	checkOperand := func(expr ast.Node) Type {
		if expr == nil {
			return nil
		}
		var got Type
		if endpoint != nil {
			got = c.checkNodeExpecting(expr, endpoint)
		} else {
			got = c.checkNode(expr)
		}
		if got == nil {
			return nil
		}
		return got
	}

	startTy := checkOperand(n.Start)
	endTy := checkOperand(n.End)
	elemTy := startTy
	if elemTy == nil {
		elemTy = endTy
	}
	// As for `==` and `<`, unify first so an open part of either endpoint
	// binds to the other's (`[1]..[]`, `(1, [])..(2, [3])`); TypesEqual
	// also accepts embed-subtyping.
	if startTy != nil && endTy != nil && c.unify(startTy, endTy, nil) != nil && !TypesEqual(startTy, endTy) {
		if joined := c.subtypeJoin(startTy, endTy); joined != nil {
			elemTy = joined
		} else {
			c.addError(n.Line, n.Col, c.typef("range endpoints must have the same type, got %s and %s", startTy, endTy))
		}
	}
	if elemTy == nil {
		elemTy = TypeInt
	}
	if endpoint == nil {
		// A range written with no type for it ranges over its endpoints'
		// base: `0..List.length(xs)` and `List.length(a)..List.length(b)`
		// are each a `Range<Int>`. A Range of a subtype is one written:
		// `r: Range<Port> = 80..90`.
		elemTy = eraseSubtypes(elemTy, 0)
	}

	if iface := lookupInterfaceType(c.fa, c.reg, "Comparable"); iface != nil {
		if !typeImplementsInterface(c, elemTy, iface, c.site(n.Line, n.Col, RecordingKindGenericBoundCheck)) {
			c.addError(n.Line, n.Col, fmt.Sprintf("range endpoint type %s does not implement Comparable", elemTy))
		} else {
			c.recordBoundConformance(elemTy, "Comparable", OriginUnresolved, c.site(n.Line, n.Col, RecordingKindGenericBoundCheck))
		}
	}
	return c.instantiateRangeType(elemTy)
}

// isStdRangeType reports whether t is std's Range<T>.
func isStdRangeType(t Type) bool {
	st, ok := t.(*StructType)
	return ok && isStdType(st, stdRangeType) && len(st.TypeArgs) == 1
}

// instantiateRangeType is std's Range<elem>. It reads std's declaration
// (TypeRange), never the file's scope: a std file that does not import
// std/ranges has no `Range` in scope, and reading the name there typed its
// range literals as nothing, which left `1..=3 |> Iter.to_vector()`'s T
// unsolved. Without std there is no Range, and the literal has no type.
func (c *checker) instantiateRangeType(elem Type) Type {
	st, ok := TypeRange.(*StructType)
	if !ok {
		return nil
	}
	return &StructType{
		Origin:           st.Origin,
		Name:             st.Name,
		Fields:           st.Fields,
		TypeParams:       st.TypeParams,
		TypeParamDefs:    st.TypeParamDefs,
		TypeArgs:         []Type{elem},
		Opaque:           st.Opaque,
		OwningSourceFile: st.OwningSourceFile,
	}
}

// rejectAssertionOperand reports an `assert` or `refute` written as the
// operand of op. A `check`, whose value is the point, is not one. An assertion checks its subject and ends the test or function
// when the check fails; its value is the subject it passed, so `not assert x` is
// `False` whenever it gets that far and never the negated check it reads as.
// An assertion stands as its own statement, as a binding's value, or as a pipe
// stage.
func (c *checker) rejectAssertionOperand(a *ast.Assertion, op string) {
	keyword := assertionKeyword(a)
	e := TypeError{
		Line:    a.Line,
		Col:     a.Col,
		Message: fmt.Sprintf("`%s` cannot be an operand of `%s`", keyword, op),
	}
	if op == "not" {
		e = e.WithHint("to check that a condition is false, write `refute condition` or `assert not condition`")
	} else {
		e = e.WithHint("write the assertion as its own statement, or bind its value first: `ok = " + keyword + " condition`")
	}
	c.errors = append(c.errors, e)
}

func (c *checker) checkBinary(n *ast.Binary, expected Type) Type {
	if _, _, operator := operatorIface(n.Op); operator {
		c.operatorUses = append(c.operatorUses, n)
	}
	if n.Op == "in" {
		return c.checkIn(n)
	}
	if stage, ok := n.Right.(*ast.Unwrap); ok && n.Op == "|>" {
		return c.checkUnwrapStage(n, stage)
	}
	if stage, ok := n.Right.(*ast.Unary); ok && n.Op == "|>" && stage.Op == "not" {
		return c.checkNotStage(n, stage)
	}
	if n.Op != "|>" {
		for _, side := range []ast.Node{n.Left, n.Right} {
			if a, isAssert := ungroupExpr(side).(*ast.Assertion); isAssert && !a.Check {
				c.rejectAssertionOperand(a, n.Op)
			}
		}
	}
	// A pipe into a generic call in a position with a known expected type
	// checks its head against the call's first parameter as the expected type
	// solves it, as checkGenericCall does for a written-out first argument:
	// `[(.North, .Cave)] |> Iter.to_map()` expected to be
	// `Map<Direction, Place>` checks the list against
	// `Iter<(Direction, Place)>`. The callee is resolved once, here, and reused
	// below.
	var left Type
	leftChecked := false
	var earlyCallee Type
	earlyCall := false
	// stageSameOwner: a call stage's callee is a bare call of the enclosing
	// receiver's own function (callCallee).
	stageSameOwner := false
	if n.Op == "|>" && needsExpectedType(n.Left) && concreteExpected(expected) {
		if call, ok := n.Right.(*ast.Call); ok {
			earlyCallee, stageSameOwner = c.callCallee(call, true)
			earlyCall = true
			// A struct-shaped variant's head is a record, not the struct
			// its constructor type names: `{r: 6} |> Shape.Circle()`
			// expected to be a `Shape<Int>` must not type `{r: 6}` as a
			// Circle, which checkPipedVariantCtor rejects as already built.
			// A stage that checks its own head (stageChecksHead) is left it
			// unchecked here too, below.
			if c.structShapedVariantCallee(call.Func, earlyCallee) || c.stageChecksHead(call, earlyCallee) {
				// checked below, with no expected type or by the stage
			} else if headTy := c.pipeHeadExpected(n.Left, earlyCallee, expected); headTy != nil {
				left = c.checkNodeExpecting(n.Left, headTy)
				leftChecked = true
			}
		}
	}
	// An `if` or `case` head of a stage whose first parameter is written as
	// an interface (`if up { 1..4 } else { [3, 2, 1] } |> Iter.count()`) is
	// checked against that parameter, as the same `if` as the call's first
	// argument is, so its branches join as that interface
	// (interfaceBranchJoin).
	if n.Op == "|>" && !leftChecked && isConditionalExpr(n.Left) {
		if call, ok := n.Right.(*ast.Call); ok {
			if !earlyCall {
				earlyCallee, stageSameOwner = c.callCallee(call, true)
				earlyCall = true
			}
			if ft, ok := earlyCallee.(*FuncType); ok && len(ft.Params) > 0 && isInterfaceParam(ft.Params[0]) {
				left = c.checkNodeExpecting(n.Left, ft.Params[0])
				leftChecked = true
			}
		}
	}
	// Any other head is checked against the stage's first parameter, as the
	// call's first argument is (spec §8 *Pipes*): `[number, word] |>
	// show()` with `show(fs: List<(Int) -> Display>)` builds that list, as
	// `show([number, word])` does. A parameter that names the callee's type
	// parameters is the expected type as written, as checkGenericCall checks
	// a first argument against it: `parse |> run("1")` with `f: (String) ->
	// T` fills parse's defaults, as `run(parse, "1")` does. checkPipe then
	// solves T from the head's type.
	if n.Op == "|>" && !leftChecked {
		if call, ok := n.Right.(*ast.Call); ok {
			if !earlyCall {
				earlyCallee, stageSameOwner = c.callCallee(call, true)
				earlyCall = true
			}
			if param := c.pipeHeadParam(call, earlyCallee); param != nil {
				if lit := c.pipedLiteralExpected(n.Left, call, earlyCallee); lit != nil {
					param = lit
				}
				left = c.checkNodeExpecting(n.Left, param)
				leftChecked = true
			} else if c.stageChecksHead(call, earlyCallee) {
				// The stage checks the head as the call form's one
				// argument (callFormArg): `[1, 2] |> Pair()` is
				// `Pair([1, 2])`, a literal of Pair.
				leftChecked = true
			}
		} else if then, ok := n.Right.(*ast.Then); ok && then.Capture != nil {
			// `xs |> then &show(&1)` is `show(xs)` too.
			if param := c.thenCaptureHeadParam(then.Capture); param != nil {
				left = c.checkNodeExpecting(n.Left, param)
				leftChecked = true
			}
		}
	}
	var right Type
	comparison := isComparisonOp(n.Op)
	operandsChecked := false
	if comparison {
		left, right = c.checkComparisonOperands(n)
		// The two operands have one type, so a `todo` on one side has the
		// other's.
		c.settleTodo(n.Left, right)
		c.settleTodo(n.Right, left)
	} else if n.Op != "|>" && !leftChecked {
		// A number literal operand takes the other operand's Byte, Float or
		// Decimal, and literals alone take the expected one
		// (number_literal.go), and a collection literal operand of `+` or
		// `-` is built as the other operand's collection
		// (collection_operands.go).
		left, right, operandsChecked = c.checkLiteralOperands(n, expected)
		if !operandsChecked {
			left, right, operandsChecked = c.checkCollectionOperands(n)
		}
		if !operandsChecked {
			left = c.checkNode(n.Left)
		}
	} else if !leftChecked {
		left = c.checkNode(n.Left)
	}
	if n.Op == "|>" {
		defer c.pushPipeLambdaParams(n.Left)()
	}

	// For pipes, collect the function type and explicit args separately.
	// Bare keyword stages (`x |> dbg`, a `try` stage) consume the already-computed
	// left value directly; keyword-with-operand forms on the RHS are rejected so
	// each pipe stage has one obvious input.
	var pipeCall *ast.Call
	pipeDbg := false
	var pipeTry *ast.TryOp
	var pipeAssertion *ast.Assertion
	var pipeIf *ast.If
	var pipeCase *ast.Case
	// pipeLambda is the function a `then` stage applies: a lambda or a
	// capture.
	var pipeLambda ast.Node
	var pipeTap *ast.Tap
	if n.Op == "|>" {
		rhs := n.Right
		if dbg, ok := rhs.(*ast.Dbg); ok && dbg.Expr == nil {
			// The stage is the value piped in, which it renders as
			// `Debug.inspect` does (operatorSubject).
			pipeDbg = true
			right = c.noteDbg(dbg, left)
			c.fa.recordExprType(dbg, left)
		}
		if try, ok := ungroupExpr(rhs).(*ast.TryOp); ok {
			pipeTry = try
			if try.Expr != nil {
				c.addError(try.Line, try.Col, "a `try` inside a stage's parentheses applies before the pipe passes its value: write it in front of the stage, as in `|> try f()`")
			} else {
				c.registerTryOpHover(try, left)
				right = c.unwrapTryResult(left, try, n.Left)
			}
		}
		if pipeTry == nil {
			if assertion, ok := ungroupExpr(rhs).(*ast.Assertion); ok {
				pipeAssertion = assertion
				kw := assertionKeyword(assertion)
				c.registerAssertionHoverAt(assertion.Line, assertion.Col, assertion, kw, left, left, left)
				c.addError(assertion.Line, assertion.Col, fmt.Sprintf(
					"`%s` must be placed at the head of the pipeline", kw))
			}
		}
		if pipeTry == nil && pipeAssertion == nil && !pipeDbg {
			if ifExpr, ok := ungroupExpr(rhs).(*ast.If); ok && ifExpr.Cond == nil {
				pipeIf = ifExpr
				right = c.checkIfWithConditionType(ifExpr, n.Left, left, expected)
				c.fa.recordExprType(ifExpr, right)
			}
		}
		if pipeTry == nil && pipeAssertion == nil && !pipeDbg && pipeIf == nil {
			if caseExpr, ok := ungroupExpr(rhs).(*ast.Case); ok && caseExpr.Value == nil {
				pipeCase = caseExpr
				right = c.checkCaseWithScrutineeType(caseExpr, left, expected)
				c.fa.recordExprType(caseExpr, right)
			}
		}
		if pipeTry == nil && pipeAssertion == nil && !pipeDbg && pipeIf == nil && pipeCase == nil {
			if tap, ok := rhs.(*ast.Tap); ok {
				pipeTap = tap
				right = c.checkTapStage(n, tap, left)
			} else if then, ok := rhs.(*ast.Then); ok {
				pipeLambda = then.Fn()
				if then.Lambda != nil {
					c.checkPipeLambdaArity(then.Lambda, "then")
				}
			} else if lambda, ok := ungroupExpr(rhs).(*ast.Lambda); ok {
				// `x |> fn v -> ...` is not a stage (pipe_stage_call.go). The
				// lambda is still checked against the piped value, so the
				// rest of the pipeline is typed as the `then` it should be.
				pipeLambda = lambda
				c.reportLambdaPipeStage(rhs, lambda)
			} else if capture, ok := ungroupExpr(rhs).(*ast.Capture); ok {
				// `x |> &f(&1)`: as for a lambda, `then` applies it.
				pipeLambda = capture
				c.reportCapturePipeStage(capture)
			}
			if pipeLambda != nil {
				expectedFT := &FuncType{Params: []Type{left}, Return: expected}
				var lamTy Type
				if lam, ok := pipeLambda.(*ast.Lambda); ok {
					lamTy = c.checkLambdaExpecting(lam, expectedFT)
				} else {
					lamTy = c.checkCapture(pipeLambda.(*ast.Capture), expectedFT)
				}
				// Recorded as an argument's lambda is, for the hover on
				// its `fn`.
				c.fa.recordExprType(pipeLambda, lamTy)
				if ft, ok := lamTy.(*FuncType); ok {
					right = ft.Return
					if capture, ok := pipeLambda.(*ast.Capture); ok && len(ft.Params) > 0 {
						c.checkThenCaptureTakes(n, capture, left, ft.Params[0])
					}
				}
			}
			if then, ok := rhs.(*ast.Then); ok {
				c.recordStageCall(then)
				c.registerControlFlowHover(then.Line, then.Col, "then", left, right, left != nil, false)
			}
		}
		if pipeDbg {
			// Already handled: bare `dbg` as a pipe stage is transparent.
		} else if pipeTry != nil {
			// Already handled: bare `try` as a pipe stage unwraps the piped
			// Result/Option.
		} else if pipeAssertion != nil {
			// Already diagnosed: assert/refute own a pipeline from the head.
		} else if pipeIf != nil {
			// Already handled: bare if as a pipe stage branches on the piped Bool.
		} else if pipeCase != nil {
			// Already handled: bare case as a pipe stage matches the piped value.
		} else if pipeLambda != nil {
			// Already handled: a `then` stage calls its lambda with the
			// piped value.
		} else if pipeTap != nil {
			// Already handled: a `tap` stage runs its lambda and passes
			// the piped value on.
		} else if acc, ok := ungroupExpr(rhs).(*ast.FieldAccessor); ok {
			// `user |> .name`: the read is `user.name`.
			c.addError(acc.Line, acc.Col, fieldAccessorPipeStageMessage(acc))
		} else if call, ok := rhs.(*ast.Call); ok {
			pipeCall = call
			c.noteIterCallbacks(call, n.Left)
			if earlyCall {
				right = earlyCallee
			} else {
				right, stageSameOwner = c.callCallee(call, true)
			}
		} else if isPipeKeywordStage(c.fa, rhs) {
			// `x |> todo` and the rejected `x |> (dbg expr)`, both judged
			// below.
			right = c.checkNode(n.Right)
		} else {
			// A stage that is not a call: `x |> f`, `x |> io.print`,
			// `x |> Ok`. A name without parentheses is a function
			// reference, never a call (pipe_stage_call.go). The stage is
			// still checked, as a callee, so an undefined name is reported
			// and hover and go-to-definition see it.
			c.reportBarePipeStage(rhs)
			prevCallee := c.calleeNode
			c.calleeNode = ungroupExpr(rhs)
			c.checkNode(n.Right)
			c.calleeNode = prevCallee
			return nil
		}
	} else if (n.Op == "and" || n.Op == "or") && !operandsChecked {
		// The right operand runs only where the left one is True for
		// `and` and False for `or`, and is checked with what that proves
		// (subtype_narrowing.go): `d != 0 and n / d > 2`.
		c.withCondition(n.Left, n.Op == "and", func() { right = c.checkNode(n.Right) })
	} else if !comparison && !operandsChecked {
		right = c.checkNode(n.Right)
	}
	if n.Op != "|>" && (subtypeOf(left) != nil || subtypeOf(right) != nil) {
		// An operand of a subtype is its base's value: `p + 1.0` is a
		// Float, `port == 80` compares Ints (subtype.go). The value's
		// range types it as a std numeric subtype where it proves one
		// (range_typing.go).
		left, right = SubtypeBase(left), SubtypeBase(right)
	}
	if _, isOp := operatorInterfaceForOp(n.Op); isOp && !comparison && left != nil && right != nil && !TypesIdentical(left, right) &&
		(subtypeInType(left) || subtypeInType(right)) {
		// Operands that differ where a subtype inside them meets an
		// ancestor are values of their join, which the operator takes
		// both as, in either order: `counts + sizes` with a `List<Int>`
		// and a `List<PositiveInt>` adds two `List<Int>`s.
		if joined := c.subtypeJoin(left, right); joined != nil {
			left, right = joined, joined
		}
	}
	if comparison && (subtypeInType(left) || subtypeInType(right)) {
		// A subtype inside a compared value compares as its base, the
		// value it is: `NonZeroInt.option_from(5) == Some(5)`.
		left, right = eraseSubtypes(left, 0), eraseSubtypes(right, 0)
	}

	switch n.Op {
	case "+", "-", "*", "/", "&&&", "|||", "^^^", "<<<", ">>>":
		if left == nil || right == nil {
			return left // best effort
		}
		return c.checkOperatorBinary(n, left, right, expected)

	case "==", "!=":
		// Operands must be the same type. Use unify first so a fresh TypeVar
		// on either side binds (generic code, `x == None`); fall back to
		// TypesEqual, which also accepts embed-subtyping (T ≤ E). Mixed
		// Int/Float and unrelated types (e.g. String vs Int) are rejected
		// rather than silently comparing unequal at runtime.
		if left != nil && right != nil {
			if err := c.unify(left, right, nil); err != nil && !TypesEqual(left, right) && !isBoolVariantPair(left, right) {
				c.addError(n.Line, n.Col, c.typef(
					"equality type mismatch: %s vs %s", left, right))
			} else if e, ok := c.noEqualityError(n, left, right); ok {
				// A function value or an Iter, directly or inside
				// either operand (equality_domain.go).
				c.report(e)
			}
		}
		// Record (T, Equatable) demand so the manifest carries the
		// dispatch entry `==` needs for struct types with a custom
		// `impl Equatable` (e.g. anchored `DateTime`, where `==` is
		// instant-only). The recorder skips interfaces / type-params /
		// type-vars; primitives (Int / Float / Decimal / String / Bool)
		// take the direct comparison path and never dispatch, so
		// their `impl Equatable` bodies (`fn equal(a: Int, b: Int):
		// Bool { a == b }`) can't recurse. The recording is *weak* —
		// see RecordingKindEqualityOperator — so a `==` on a distinct
		// type without an `impl Equatable` (e.g. `pub type Id Int`)
		// doesn't trigger a missing-impl diagnostic; equality
		// falls back to structural `rt.Equal`. The where bounds of the
		// impl it reaches, at the operand and at each type argument the
		// comparison reaches (recordPartDemands), are ordinary demands.
		_, compared := comparedOperand(n, left, right)
		c.recordConformanceRecording(compared, "Equatable",
			Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindEqualityOperator, Op: n.Op})
		c.recordComparisonImpl(n, compared, "Equatable", "equal?")
		return TypeBool

	case "<", ">", "<=", ">=":
		// Operands must be the same type. As for `==`, unify first so an
		// open part of either side binds to the other's (`[] < [2]`,
		// `(1, []) < (1, [2])`); TypesEqual also accepts embed-subtyping.
		if left != nil && right != nil && c.unify(left, right, nil) != nil && !TypesEqual(left, right) {
			c.addError(n.Line, n.Col, c.typef(
				"comparison type mismatch: %s vs %s", left, right))
		} else if kind, unorderable := orderingUnsupportedKind(left); unorderable {
			// An anonymous struct can never carry an `impl Comparable` — there is no
			// declaration to hang the impl on, and they have no nominal
			// name for `recordConformanceRecording` to demand, so the
			// strong-demand route below would silently drop them and the
			// comparison would reach evalComparison's "cannot compare"
			// trap at runtime (documented there as unreachable for a
			// type-checked program). Surface it as the compile-time
			// missing-impl error a named struct already gets.
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"no impl of `Comparable` for `%s` (required via ordering operator `%s`); %s types cannot implement `Comparable`",
				left, n.Op, kind))
		} else {
			// Record (T, Comparable) demand. Unlike Equatable above this
			// recording is *strong* — see RecordingKindOrderingOperator —
			// because ordering has no structural fallback: `<` on a
			// concrete type with no declared `impl Comparable` is a
			// compile-time missing-impl error. When the impl exists,
			// evalComparison routes StructVal comparisons through
			// `impl Comparable fn compare` so `<` / `>` agree with `==`
			// for types like `DateTime` that override equality semantics.
			// The demand reaches the type arguments a container's `impl
			// Comparable` orders by (recordPartDemands): `["a"] < ["b"]`
			// needs (Comparable, String) as well as (Comparable, Vector).
			subject, compared := comparedOperand(n, left, right)
			restoreSubjects := c.enterSelfDemandSubjects([]ast.Node{subject})
			c.recordConformanceRecording(compared, "Comparable",
				Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOrderingOperator, Op: n.Op})
			restoreSubjects()
			c.checkExistentialOrdering(n, compared)
			c.recordComparisonImpl(n, compared, "Comparable", "compare")
		}
		return TypeBool

	case "and", "or":
		c.settleTodo(n.Left, TypeBool)
		c.settleTodo(n.Right, TypeBool)
		if left != nil && !TypesEqual(left, TypeBool) {
			at := operandPos(n.Left, n.Line, n.Col)
			c.addError(at.Line, at.Col, fmt.Sprintf(
				"'%s' operands must be Bool, got %s", n.Op, left))
		}
		if right != nil && !TypesEqual(right, TypeBool) {
			at := operandPos(n.Right, n.Line, n.Col)
			c.errors = append(c.errors, TypeError{Line: at.Line, Col: at.Col, Message: fmt.Sprintf(
				"'%s' operands must be Bool, got %s", n.Op, right)}.WithHint(isOrHint(n)))
		}
		return TypeBool

	case "|>":
		if pipeDbg {
			return left
		}
		if stage, ok := bottomStage(c.fa, n.Right); ok {
			// `x |> todo` or `x |> unreachable "..."`: the piped value is
			// computed and the stage traps, so the pipeline fits whatever its
			// position expects.
			if expected != nil {
				c.fa.recordExpectedType(stage, expected)
			}
			return TypeInfallible
		}
		if pipeTry != nil {
			return right
		}
		if pipeAssertion != nil {
			return nil
		}
		if pipeIf != nil {
			return right
		}
		if pipeCase != nil {
			return right
		}
		if pipeLambda != nil {
			return right
		}
		if pipeTap != nil {
			return right
		}
		if dbg, ok := n.Right.(*ast.Dbg); ok && dbg.Expr != nil {
			c.addError(dbg.Line, dbg.Col, "right side of `|>` must be bare `dbg`, not `dbg expr`")
			return nil
		}
		if dbg, ok := ungroupExpr(n.Right).(*ast.Dbg); ok && dbg.Expr != nil {
			// `x |> (dbg 1)`: the group is `dbg 1`'s value, `1`, which
			// is not a call the pipe can pass x to.
			c.report(errAt(n.Right, "a parenthesized `dbg expr` is not a pipe stage: it is the value of `expr`, and the pipe has nothing to call").
				WithHint("write `|> dbg` to print the piped value and pass it on, or `dbg expr` as its own statement"))
			return nil
		}
		if pipeCall != nil {
			// A stage is checked as the call it means (checkCallExpr), each
			// step by the code the direct call's takes.
			if c.isTestingCheckCall(pipeCall) {
				return c.checkTestingCheckCall(pipeCall, &pipedHead{pipe: n, ty: left})
			}
			mark := len(c.errors)
			if form, ok := c.variantCtorCallee(pipeCall.Func, right); ok {
				return c.callFormBuilt(form.embeddedBuilt(), mark, c.openVariantEnum(c.checkPipedVariantCtor(pipeCall, n.Left, left, form)))
			}
			if dt, ok := right.(*DistinctType); ok && isTypeConstructorCallee(pipeCall.Func) {
				return c.callFormBuilt(c.calleeType(pipeCall.Func), mark, c.checkPipedDistinctCtor(pipeCall, n.Left, left, dt))
			}
			if ty, handled := c.checkPipedTypeNameCall(pipeCall, n.Left, left, right, expected); handled {
				return c.callFormBuilt(c.calleeType(pipeCall.Func), mark, ty)
			}
			// `s |> String.contains?(Regex`x`)`: the stage's impl, chosen
			// from the piped value and the stage's own arguments.
			if sel, handled := c.selectCallImpl(pipeCall, expected, n.Left, left); handled {
				if sel == nil {
					return nil
				}
				right = sel.ft
				defer c.recordSelectedImpl(pipeCall, sel)
			} else if ty, handled := c.checkPipedOperatorInterfaceCall(pipeCall, right, n.Left, left, expected); handled {
				return ty
			}
		}
		ty := c.checkPipe(n, left, right, pipeCall, expected, stageSameOwner)
		if pipeCall != nil {
			c.checkEmbeddedPathCall(pipeCall.Func, append([]ast.Node{n.Left}, pipeCall.Args...))
			c.notePlainCounterpart(pipeCall, n.Left, left, ty, len(pipeCall.Args)+1)
		}
		return ty

	default:
		return nil
	}
}

// operatorInterface is a std interface of one function over two operands,
// whose impl a call selects by both operands' types
// (finishOperatorInterfaceCall). Op is the infix operator that calls it,
// "" for Remainder's, which is called by name alone (`Int.remainder(a,
// b)`).
type operatorInterface struct {
	Op        string
	Interface string
	Method    string
	Verb      string
}

var operatorInterfaces = []operatorInterface{
	{Op: "+", Interface: "Add", Method: "add", Verb: "add"},
	{Op: "-", Interface: "Subtract", Method: "subtract", Verb: "subtract"},
	{Op: "*", Interface: "Multiply", Method: "multiply", Verb: "multiply"},
	{Op: "/", Interface: "Divide", Method: "divide", Verb: "divide"},
	{Interface: "Remainder", Method: "remainder", Verb: "remainder"},
	{Op: "&&&", Interface: "BitwiseAnd", Method: "bitwise_and", Verb: "bitwise and"},
	{Op: "|||", Interface: "BitwiseOr", Method: "bitwise_or", Verb: "bitwise or"},
	{Op: "^^^", Interface: "BitwiseXor", Method: "bitwise_xor", Verb: "bitwise xor"},
	{Op: "<<<", Interface: "ShiftLeft", Method: "shift_left", Verb: "shift left"},
	{Op: ">>>", Interface: "ShiftRight", Method: "shift_right", Verb: "shift right"},
}

// bitwiseOperator reports whether op is one of the binary bitwise operators,
// which no built-in type but Int answers without an impl.
func bitwiseOperator(op string) bool {
	switch op {
	case "&&&", "|||", "^^^", "<<<", ">>>":
		return true
	}
	return false
}

func operatorInterfaceForOp(op string) (operatorInterface, bool) {
	for _, iface := range operatorInterfaces {
		if iface.Op != "" && iface.Op == op {
			return iface, true
		}
	}
	return operatorInterface{}, false
}

func operatorInterfaceByName(name string) (operatorInterface, bool) {
	for _, iface := range operatorInterfaces {
		if iface.Interface == name {
			return iface, true
		}
	}
	return operatorInterface{}, false
}

// Operator diagnostics point at the operator token, which is where the
// parser puts ast.Binary's and ast.Unary's Line and Col: a mismatch between
// the operands, a missing or unmatched operator impl, and an operand type the
// operator is not defined on all belong to the operator. A diagnostic that
// blames one operand of two (`and` given a non-Bool, a right operand an
// impl does not take) points at that operand's first token instead. The
// owner-call form of an operator interface (`Subtract.subtract(a, b)`) has
// no operator token, so its missing impl points at the call's first token
// and its argument mismatch at the argument.
func operandPos(operand ast.Node, opLine, opCol int) Pos {
	if line, col := exprStartLineCol(operand); line > 0 && col > 0 {
		return Pos{Line: line, Col: col}
	}
	return Pos{Line: opLine, Col: opCol}
}

func (c *checker) checkOperatorBinary(n *ast.Binary, left, right, expected Type) Type {
	opIface, ok := operatorInterfaceForOp(n.Op)
	if !ok {
		return left
	}
	if result, ok := c.checkOperatorInterface(n, opIface, left, right, expected); ok {
		return result
	}
	if result, ok := c.checkBuiltinOperator(n, left, right); ok {
		return result
	}
	if kind, unsupported := operatorUnsupportedKind(left); unsupported {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"no impl of `%s` for `%s` (required via %s operator `%s`); %s types cannot implement `%s`",
			opIface.Interface, left, opIface.Verb, opIface.Op, kind, opIface.Interface))
		return left
	}
	if name := concreteTypeName(resolveTypeVar(left)); name != "" {
		c.recordConformanceRecording(left, opIface.Interface,
			Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOperator, Op: n.Op})
		return left
	}
	c.addError(n.Line, n.Col, fmt.Sprintf(
		"binary %s operands must use a left-hand type that implements %s, got %s", n.Op, opIface.Interface, left))
	return left
}

// operatorBound is the bound of tp that names opIface's interface with its
// right-hand and output types, `T: Add<T, T>`, or nil.
func operatorBound(tp *TypeParam_, opIface operatorInterface) *InterfaceType {
	for _, bound := range tp.Bounds {
		if bound != nil && bound.Name == opIface.Interface && len(bound.TypeArgs) == 2 {
			return bound
		}
	}
	return nil
}

func (c *checker) checkOperatorInterface(n *ast.Binary, opIface operatorInterface, left, right, expected Type) (Type, bool) {
	leftResolved := resolveTypeVar(left)
	switch lt := leftResolved.(type) {
	case *TypeParam_:
		for _, bound := range lt.Bounds {
			if bound == nil || bound.Name != opIface.Interface {
				continue
			}
			if len(bound.TypeArgs) != 2 {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"%s bound on %s must specify right-hand and output types", opIface.Interface, lt))
				return left, true
			}
			return c.checkOperatorRhs(n, opIface, left, right, bound.TypeArgs[0], bound.TypeArgs[1])
		}
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"type parameter %s cannot use `%s` without %s %s bound", lt, n.Op, ArticleFor(opIface.Interface), opIface.Interface))
		return left, true
	case *InterfaceType:
		if lt.Name == opIface.Interface && len(lt.TypeArgs) == 2 {
			return c.checkOperatorRhs(n, opIface, left, right, lt.TypeArgs[0], lt.TypeArgs[1])
		}
		if rhs, out, ok := c.defaultSelfOperator(lt, opIface.Interface); ok {
			return c.checkOperatorRhs(n, opIface, left, right, rhs, out)
		}
		return nil, false
	}

	name := interfaceImplName(leftResolved)
	// OriginUnresolved: an operator interface is named by the OPERATOR
	// (`+` → `Add`), not by a resolved type expression, so there is no
	// declaration here to read an Origin off. It needs none — the operator
	// interfaces are prelude-injected and therefore unshadowable
	// (checkReservedTypeName), so the name has exactly one declaration.
	if name == "" || !interfaceImplemented(leftResolved, opIface.Interface, OriginUnresolved, c.implsContext()) {
		return nil, false
	}
	rhsExpected, result, matched, ambiguous, chosen := c.selectOperatorImpl(opIface, leftResolved, right, expected)
	if len(ambiguous) > 0 {
		c.reportAmbiguousOperator(n.Line, n.Col, opIface, left, ambiguous)
		return nil, true
	}
	if !matched {
		if isBuiltinOperatorCandidate(n.Op, leftResolved) {
			return nil, false
		}
		if rhsExpected != nil {
			// One impl for this receiver, so the right operand is what is
			// wrong: name the type that impl takes.
			return c.checkOperatorRhs(n, opIface, left, right, rhsExpected, result)
		}
		c.report(TypeError{Line: n.Line, Col: n.Col, Message: c.typef(
			"no matching %s impl for %s %s %s", opIface.Interface, left, n.Op, right)}.WithHint(c.swappedOperandHint(n, left, right)))
		return left, true
	}
	c.fa.RecordManifest(name, opIface.Interface,
		Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOperator, Op: n.Op})
	c.recordArithmeticImpl(n, opIface, leftResolved, chosen)
	c.recordImplReceiverBoundConformances(leftResolved, opIface.Interface, Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOperator, Op: n.Op})
	return c.checkOperatorRhs(n, opIface, left, right, rhsExpected, result)
}

// selectOperatorImpl selects the operator impl for `left op right` and
// returns its right-hand and output types at left's type arguments, and the impl it chose,
// (`Box<Int>`'s `impl Add<T, Box<T>>` takes Int and gives Box<Int>). It is
// the operator interfaces' share of impl selection (impl_selection.go): the
// impl of opIface for left whose right-hand type
// takes right, and among several that differ only in their output, the one
// whose output fits the expected type. matched is false on a miss, with the
// one impl's types when there is one, so the caller reports the right
// operand. ambiguous is every impl the operands admit when they do not
// choose one; the caller reports them.
func (c *checker) selectOperatorImpl(opIface operatorInterface, left, right, expected Type) (Type, Type, bool, []implCandidate, *implCandidate) {
	if c == nil || c.fa == nil {
		return nil, nil, false, nil, nil
	}
	concrete := resolveTypeVar(left)
	if concreteTypeName(concrete) == "" {
		return nil, nil, false, nil, nil
	}
	var cands []implCandidate
	for _, cand := range c.implCandidates(concrete, opIface.Interface, OriginUnresolved) {
		if len(cand.args) == 2 {
			cands = append(cands, cand)
		}
	}
	var fits []implCandidate
	for _, cand := range cands {
		if c.fitsInto(cand.args[0], right) || TypesEqual(cand.args[0], right) || subtypeOperandFits(cand.args[0], right) {
			// A subtype right operand, `Divide<NonZeroInt, Int>`, is chosen
			// by its base; checkSubtypeOperand holds the operand to it.
			fits = append(fits, cand)
		}
	}
	switch len(fits) {
	case 0:
		if len(cands) == 1 {
			// One impl for this receiver, so the right operand is what is
			// wrong.
			return cands[0].args[0], cands[0].args[1], false, nil, nil
		}
		return nil, nil, false, nil, nil
	case 1:
		return c.bindOperatorRhs(fits[0], right)
	}
	sameRhs := true
	for _, f := range fits[1:] {
		if !TypesEqual(f.args[0], fits[0].args[0]) {
			sameRhs = false
		}
	}
	if sameRhs && expected != nil && !containsTypeVar(expected) {
		var byResult []implCandidate
		for _, f := range fits {
			if c.fitsInto(expected, f.args[1]) {
				byResult = append(byResult, f)
			}
		}
		if len(byResult) == 1 {
			return c.bindOperatorRhs(byResult[0], right)
		}
	}
	return nil, nil, false, fits, nil
}

func (c *checker) bindOperatorRhs(cand implCandidate, right Type) (Type, Type, bool, []implCandidate, *implCandidate) {
	_ = c.unify(cand.args[0], right, nil)
	return cand.args[0], cand.args[1], true, nil, &cand
}

// reportAmbiguousOperator is the error at an operator, or its function's
// call, whose operands and expected type do not choose one impl.
func (c *checker) reportAmbiguousOperator(line, col int, opIface operatorInterface, left Type, fits []implCandidate) {
	sameRhs := true
	for _, f := range fits[1:] {
		if !TypesEqual(f.args[0], fits[0].args[0]) {
			sameRhs = false
		}
	}
	c.addError(line, col, ambiguousImplMessage(implFunctionLabel(opIface.Interface, opIface.Method), resolveTypeVar(left), fits, !sameRhs))
}

func (c *checker) checkOperatorRhs(n *ast.Binary, opIface operatorInterface, left, right, rhsExpected, result Type) (Type, bool) {
	if subtypeOperandFits(rhsExpected, right) {
		// `x / d` where the impl takes a NonZeroInt (operand_subtype.go).
		c.checkSubtypeOperand(n.Right, n.Op, rhsExpected)
		return result, true
	}
	c.settleTodo(n.Right, rhsExpected)
	if err := c.unify(rhsExpected, right, nil); err != nil && !TypesEqual(rhsExpected, right) {
		at := operandPos(n.Right, n.Line, n.Col)
		c.report(TypeError{Line: at.Line, Col: at.Col, Message: c.typef(
			"binary %s right operand mismatch: %s expects %s, got %s", n.Op, opIface.Interface, rhsExpected, right)}.WithHint(c.swappedOperandHint(n, left, right)))
	}
	return result, true
}

// swappedOperandHint is the help for `left op right` that no impl takes
// when op is `+` or `*` and right's type has an impl taking left's:
// `2 * pause` with a Duration, which multiplies by an Int on its right.
// An operator's impl is its left operand's, and Nomi swaps nothing, so the
// help says which order is defined. A number literal on the left counts
// as each type it can take there, so `0.5 * price` is told of `Money *
// Decimal`. "" otherwise.
func (c *checker) swappedOperandHint(n *ast.Binary, left, right Type) string {
	op := n.Op
	opIface, isOp := operatorInterfaceForOp(op)
	if !isOp || (op != "+" && op != "*") || left == nil || right == nil {
		return ""
	}
	left, right = resolveTypeVar(left), resolveTypeVar(right)
	if concreteTypeName(right) == "" {
		return ""
	}
	for _, cand := range c.implCandidates(right, opIface.Interface, OriginUnresolved) {
		if len(cand.args) != 2 {
			continue
		}
		if TypesEqual(cand.args[0], left) || (holdsNumberLiteral(n.Left) && literalInType(cand.args[0]) && literalsTake(n.Left, cand.args[0])) {
			return c.typef("`%s` is defined with the %s on the left, `%s %s %s`: swap the operands", op, right, right, op, cand.args[0])
		}
	}
	return ""
}

// floatLiteralHint is the help for an operand beside a Float or a Decimal
// operand of another type. A literal there takes the other operand's type,
// beside a value or another literal (number_literal.go), so the operand of
// another type is a value: `n * x` with x an Int gets the conversion or an
// annotation for its binding (numberValueHint). A percent literal beside an
// Int or a Byte is never one, and its help says so (percentHint). Otherwise
// "".
func floatLiteralHint(n *ast.Binary, left, right Type) string {
	if hint := percentHint(left, n.Right); hint != "" {
		return hint
	}
	if hint := percentHint(right, n.Left); hint != "" {
		return hint
	}
	if hint := numberValueHint(n.Right, left, right); hint != "" {
		return hint
	}
	return numberValueHint(n.Left, right, left)
}

// numberValueHint is the help for operand, a name of type have, beside an
// operand of type other, a Float or a Decimal: only a literal takes its type
// from the other operand, so the value is converted, or its binding
// annotated so the literal it holds is one. Otherwise "".
func numberValueHint(operand ast.Node, other, have Type) string {
	name := identText(ungroupExpr(operand))
	if name == "" {
		return ""
	}
	var to, conv string
	switch {
	case TypesEqual(other, TypeFloat) && TypesEqual(have, TypeInt):
		to, conv = "Float", "Int.to_float"
	case TypesEqual(other, TypeDecimal) && TypesEqual(have, TypeInt):
		to, conv = "Decimal", "Int.to_decimal"
	case TypesEqual(other, TypeDecimal) && TypesEqual(have, TypeFloat):
		to, conv = "Decimal", "Float.to_decimal"
	default:
		return ""
	}
	return fmt.Sprintf("only a literal takes the other operand's type: annotate the binding of `%s` (`%s: %s = ...`) so the literal it holds is %s %s, or convert it with `%s`", name, name, to, ArticleFor(to), to, conv)
}

// numberLiteralHint is the help for a number literal where a Float or a
// Decimal is expected and it is another type. A literal written where the
// type is expected takes it (number_literal.go), so one that did not was
// typed before the position expected anything: "write `19.99d`" or "write
// `2.0`". A decimal literal where a Float is expected is told to drop its
// `d`, and a percent literal where an Int or a Byte is expected that it is
// never one (percentHint). Otherwise "".
func numberLiteralHint(expected, got Type, expr ast.Node) string {
	if expected == nil || got == nil {
		return ""
	}
	if hint := percentHint(expected, expr); hint != "" {
		return hint
	}
	want := resolveTypeVar(expected)
	if lit, ok := ungroupExpr(expr).(*ast.DecimalLit); ok && TypesEqual(want, TypeFloat) {
		return fmt.Sprintf("a literal with a `d` is always a Decimal: write `%s` for a Float", strings.TrimRight(lit.Lexeme, "dD"))
	}
	text, isInt, ok := numberLiteralText(expr)
	if !ok {
		return ""
	}
	switch {
	case TypesEqual(want, TypeDecimal):
		return fmt.Sprintf("write `%sd`, a Decimal", text)
	case TypesEqual(want, TypeFloat) && isInt:
		return fmt.Sprintf("write `%s.0`, a Float", text)
	}
	return ""
}

// numberLiteralText is how a whole-number or decimal literal is written,
// with its minus sign, and whether it is a whole number. ok is false for
// anything else, and for a literal with an exponent, which no suffix
// turns into a Decimal.
func numberLiteralText(n ast.Node) (text string, isInt, ok bool) {
	sign := ""
	n = ungroupExpr(n)
	if u, isNeg := n.(*ast.Unary); isNeg && u.Op == "-" {
		sign, n = "-", ungroupExpr(u.Right)
	}
	switch lit := n.(type) {
	case *ast.IntLit:
		return sign + intLiteralText(lit), true, true
	case *ast.FloatLit:
		if lit.Lexeme == "" || strings.ContainsAny(lit.Lexeme, "eE") {
			return "", false, false
		}
		return sign + lit.Lexeme, false, true
	}
	return "", false, false
}

func (c *checker) checkBuiltinOperator(n *ast.Binary, left, right Type) (Type, bool) {
	// A bitwise operator is built in on an Int left operand only: `b <<< 1`
	// on a Byte is a missing impl, not a mismatch with the Int.
	if !isBuiltinOperatorCandidate(n.Op, left) && (bitwiseOperator(n.Op) || !isBuiltinOperatorCandidate(n.Op, right)) {
		return nil, false
	}
	mismatch := false
	if err := c.unify(left, right, nil); err != nil {
		if !TypesEqual(left, right) {
			mismatch = true
		}
	}
	if mismatch {
		e := TypeError{Line: n.Line, Col: n.Col, Message: c.typef(
			"`%s` needs two values of one type, and these are %s and %s", n.Op, left, right)}
		if hint := floatLiteralHint(n, left, right); hint != "" {
			e = e.WithHint(hint)
		} else if hint := c.swappedOperandHint(n, left, right); hint != "" {
			e = e.WithHint(hint)
		}
		if (n.Op == "+" || n.Op == "-") && collectionKind(left) != "" && collectionKind(left) == collectionKind(right) {
			// Two collections of one kind whose types both convert to a
			// third join once an annotation says which (annotation_help.go).
			e = c.operandAnnotationHelp(e, []ast.Node{n.Left, n.Right}, []Type{left, right}, left, right, sameSpelling)
		}
		c.report(e)
		return left, true
	}
	// A built-in operator takes its left operand's type on the right.
	c.settleTodo(n.Right, left)
	leftResolved := resolveTypeVar(left)
	if n.Op == "+" && leftResolved == TypeString {
		return TypeString, true
	}
	if n.Op == "+" {
		if _, ok := resolveTypeVar(leftResolved).(*ListType); ok {
			return left, true
		}
		if _, ok := vectorElemType(leftResolved); ok {
			return left, true
		}
	}
	if leftResolved == TypeInt || !bitwiseOperator(n.Op) && (leftResolved == TypeFloat || leftResolved == TypeDecimal) {
		return left, true
	}
	return nil, false
}

func isBuiltinOperatorCandidate(op string, t Type) bool {
	switch rt := resolveTypeVar(t).(type) {
	case *TypeVar:
		return true
	case *ListType:
		return op == "+"
	default:
		if bitwiseOperator(op) {
			return rt == TypeInt
		}
		if op == "+" {
			if _, ok := vectorElemType(rt); ok {
				return true
			}
		}
		if op == "+" && rt == TypeString {
			return true
		}
		return rt == TypeInt || rt == TypeFloat || rt == TypeDecimal
	}
}

func operatorUnsupportedKind(t Type) (string, bool) {
	if t == nil {
		return "", false
	}
	switch resolveTypeVar(t).(type) {
	case *AnonStructType:
		return "anonymous struct", true
	case *TupleType:
		return "tuple", true
	}
	return "", false
}

func ungroupExpr(n ast.Node) ast.Node {
	for {
		grouped, ok := n.(*ast.GroupedExpr)
		if !ok {
			return n
		}
		n = grouped.Expr
	}
}

// callCallee types the callee of the call n, a direct call or a pipe stage
// (piped), and reports whether it is a bare call of the enclosing receiver's
// own function (sameOwnerBareCallType). A callee whose type an inference
// variable stood for until a later argument solved it (a loop's state,
// `Iter.loop(None, fn s: Option<(Int) -> Int> -> ...)`, read back out) is
// called as that type, and one still open is made a function of the call's
// arguments (solveCalledTypeVar). A name that resolves to an import proxy
// symbol with no type of its own (an imported variant constructor or
// function) takes the real symbol's (callFnTypeFromResolved), and
// `T.method` under a bound is typed by the bound's function
// (checkTypeParamQualifiedCall).
func (c *checker) callCallee(n *ast.Call, piped bool) (Type, bool) {
	var fnTy Type
	sameOwner := false
	if ident, ok := n.Func.(*ast.Ident); ok {
		fnTy, sameOwner = c.sameOwnerBareCallType(ident)
		if sameOwner {
			c.fa.recordExprType(ident, fnTy)
		}
	}
	if !sameOwner {
		fnTy = c.solveCalledTypeVar(n, resolveTypeVar(c.checkCallee(n.Func)), piped)
	}
	// Calling an import proxy still needs the real FuncType, though
	// checkIdent keeps such a name's type nil, which places such as
	// interface method dispatch rely on.
	if fnTy == nil {
		fnTy = c.callFnTypeFromResolved(n.Func)
	}
	if ty, handled := c.checkTypeParamQualifiedCall(n); handled {
		fnTy = ty
	}
	return fnTy, sameOwner
}

// concreteExpected reports an expected type that can seed a generic call's
// type parameters: present, with no type parameter and no unsolved inference
// variable in it.
// seedFromPartlyGenericExpected unifies expected, which names the caller's
// type parameters or holds unsolved inference variables, with resultTy in a
// trial, and copies into the seed each of ft's own type parameters subs
// leaves open and the trial solved to a type the position determines: one naming no inference variable
// and no type parameter but the enclosing function's own (openElemType), so
// `Some((x, {a: rest, b: []}))` under `Option<(T, P<T>)>` checks its payload
// against `(T, P<T>)` and the literal builds a `P<T>`. A parameter solved to
// a variable, to a foreign type parameter, or to a type naming ft's own
// parameters (a recursive call, whose T is the caller's T) is left unsolved,
// so the arguments solve it as they would with no expected type.
// The trial may bind the variables it meets; they are restored after it, so
// only the arguments decide them.
func (c *checker) seedFromPartlyGenericExpected(expected, resultTy Type, ft *FuncType, subs map[*TypeParam_]Type, into expectedSeed) {
	trial := make(map[*TypeParam_]Type, len(subs))
	held := []Type{expected, resultTy}
	for k, v := range subs {
		trial[k] = v
		held = append(held, v)
	}
	saved := saveTypeVars(held...)
	err := c.unifyInto(expected, resultTy, trial)
	saved.restore()
	if err != nil {
		return
	}
	for _, tp := range collectOrderedTypeParams(ft) {
		if _, solved := subs[tp]; solved {
			continue
		}
		if v, ok := trial[tp]; ok && !c.openElemType(v) && !namesTypeParamOf(v, ft) {
			into[tp] = v
		}
	}
}

// namesTypeParamOf reports whether t names one of ft's own type parameters,
// as a recursive call's expected type does: seeding the callee's T with a
// type naming that same T would mix the call's scope with the caller's.
func namesTypeParamOf(t Type, ft *FuncType) bool {
	if !ContainsTypeParam(t) {
		return false
	}
	own := map[*TypeParam_]Type{}
	for _, tp := range collectOrderedTypeParams(ft) {
		own[tp] = TypeInt
	}
	return len(own) > 0 && !TypesIdentical(Substitute(t, own), t)
}

// expectsInterfaceArgument reports whether expected holds an interface as a
// generic type's or collection's type argument (`Option<Display>`), at any
// depth.
// Those compare exactly (spec §5 *Assignability*), so a generic call written
// there, `Some(1)` under an `Option<Display>`, takes its type arguments from
// the expected type first and checks each argument against them, where the
// argument becomes an interface value; solved from the arguments alone it
// would be an `Option<Int>`, which is not an `Option<Display>`.
func expectsInterfaceArgument(expected Type) bool {
	var args []Type
	switch t := resolveTypeVar(expected).(type) {
	case *ListType:
		args = []Type{t.Elem}
	case *MapType:
		args = []Type{t.Key, t.Val}
	case *TupleType:
		args = t.Elems
	case *StructType:
		args = t.TypeArgs
	case *EnumType:
		args = t.TypeArgs
	}
	for _, a := range args {
		if iface, ok := resolveTypeVar(a).(*InterfaceType); ok && !isStdIterType(iface) || expectsInterfaceArgument(a) {
			return true
		}
	}
	return false
}

func concreteExpected(expected Type) bool {
	return expected != nil && !ContainsTypeParam(expected) && !containsTypeVar(expected)
}

// pipeHeadExpected is the type a pipe's head is expected to have when the
// stage calls the generic function calleeTy and the whole pipe is expected to
// be `expected`: the first parameter under the substitution that unifying
// the result with `expected` solves. nil when the callee is not generic in
// its result, the result does not unify, or the parameter stays unsolved.
// isConditionalExpr reports an `if` or a `case`, parenthesized or not.
func isConditionalExpr(n ast.Node) bool {
	switch ungroupExpr(n).(type) {
	case *ast.If, *ast.Case:
		return true
	}
	return false
}

// pipeHeadParam is the first parameter of the function a pipe stage calls,
// when the head can be checked against it as the call's first argument is:
// the callee is a function, not a variant's constructor or a type's name,
// and the parameter holds no inference variable. A parameter that names the
// callee's type parameters is returned as written, the type checkGenericCall
// checks a first argument against. nil otherwise.
func (c *checker) pipeHeadParam(call *ast.Call, calleeTy Type) Type {
	ft, ok := resolveTypeVar(calleeTy).(*FuncType)
	if !ok || len(ft.Params) == 0 || ft.Params[0] == nil {
		return nil
	}
	param := ft.Params[0]
	if containsTypeVar(param) {
		return nil
	}
	if _, ok := c.variantCtorCallee(call.Func, calleeTy); ok || calleeIsVariantConstructor(c, call.Func) {
		return nil
	}
	if _, _, ok := c.calleeNamedType(call.Func, calleeTy); ok {
		return nil
	}
	return param
}

// stageChecksHead reports whether the stage call, of callee type calleeTy,
// is the call form of a type that checks its own argument: a subtype or a
// `type` with a rule in its chain (ruleCallForm) or any struct, by its own
// name, or a variant that embeds a type with a rule (variantChecksArg). The
// pipe leaves the head of such a stage unchecked, and the stage checks it as
// the prefix call checks its argument (checkPipedDistinctCtor,
// checkPipedStructCallForm, checkPipedVariantCtor), so a literal piped in
// is the literal the call form takes, and `x |> Point()` is `Point(x)`.
func (c *checker) stageChecksHead(call *ast.Call, calleeTy Type) bool {
	if form, ok := c.variantCtorCallee(call.Func, calleeTy); ok {
		return c.variantChecksArg(form)
	}
	if dt, ok := calleeTy.(*DistinctType); ok {
		return isTypeConstructorCallee(call.Func) && ruleCallForm(dt)
	}
	_, named, ok := c.calleeNamedType(call.Func, calleeTy)
	_, isStruct := named.(*StructType)
	return ok && isStruct
}

// thenCaptureHeadParam is the parameter a `then` stage's partial capture
// passes the piped value to, `fs` in `|> then &show(&1, ",")`, when the
// capture's one hole is `&1`, its callee is a declared function, and the
// parameter names no type parameter. nil otherwise. The callee's type is read
// from its declaration, since the capture is checked after the head.
func (c *checker) thenCaptureHeadParam(capture *ast.Capture) Type {
	call := capture.PartialCall()
	if call == nil || len(capture.Holes()) != 1 {
		return nil
	}
	sym, ok := c.callFuncSym(call.Func)
	if !ok || sym.Kind != SymbolFunction {
		return nil
	}
	switch sym.Node.(type) {
	case *ast.FuncDef, *ast.ExternFunc:
	default:
		return nil
	}
	ft, ok := sym.Type.(*FuncType)
	if !ok {
		return nil
	}
	slot, positional := -1, 0
	for _, a := range call.Args {
		value, name := a, ""
		if na, named := a.(*ast.NamedArg); named {
			value, name = na.Value, na.Name
		}
		if ph, open := value.(*ast.Placeholder); open && ph.N == 1 {
			slot = positional
			if name != "" {
				slot = namedArgSlot(name, c.callDefParams(call.Func))
			}
			break
		}
		if name == "" {
			positional++
		}
	}
	if slot < 0 || slot >= len(ft.Params) || ft.Params[slot] == nil {
		return nil
	}
	param := ft.Params[slot]
	if ContainsTypeParam(param) || containsTypeVar(param) {
		return nil
	}
	return param
}

func (c *checker) pipeHeadExpected(head ast.Node, calleeTy, expected Type) Type {
	ft, ok := calleeTy.(*FuncType)
	if !ok || len(ft.Params) == 0 || !ContainsTypeParam(ft.Return) {
		return nil
	}
	// A head that types itself solves the stage's parameters, as a first
	// argument does (expected_seed.go): `[1, 2] |> Iter.filter(...)`
	// expected to be an Iter<Display> filters Ints.
	if len(c.seedWantedBy(head, ft.Params[0], expected)) == 0 {
		exact := map[*TypeParam_]bool{}
		exactParams(ft.Return, false, exact)
		params := map[*TypeParam_]bool{}
		collectTypeParamPtrs(ft.Params[0], params)
		wanted := false
		for tp := range params {
			if exact[tp] {
				wanted = true
			}
		}
		if !wanted {
			return nil
		}
	}
	subs := map[*TypeParam_]Type{}
	if c.unifyInto(expected, ft.Return, subs) != nil {
		return nil
	}
	headTy := Substitute(ft.Params[0], subs)
	if ContainsTypeParam(headTy) {
		return nil
	}
	return headTy
}

func (c *checker) checkPipe(n *ast.Binary, argTy, fnTy Type, pipeCall *ast.Call, expected Type, sameOwnerBareCall bool) Type {
	if pipeCall == nil {
		return nil
	}
	c.markStructUpdatePatch(pipeCall)
	// A local whose type an inference variable holds, solved to a function
	// type by the time the stage is checked: `b = Result.with_default(Err("no"),
	// fn x: Float -> ...)` then `1.5 |> b()`. A value of a function-wrapping
	// distinct type calls the function it wraps.
	fnTy = calledFunction(resolveTypeVar(fnTy))
	// `1 |> Some(l: 2)`: a positional variant's payload has no name.
	if ty, rejected := c.rejectNamedVariantArgs(pipeCall, fnTy); rejected {
		return ty
	}
	// `dog |> speak()` names an interface function by its bare name, whose
	// symbol may carry no function type.
	isDispatch := c.rejectBareNameDispatch(pipeCall, sameOwnerBareCall)
	ft, ok := fnTy.(*FuncType)
	if !ok {
		// `x |> y()` with `y` an `Int` or a `T`, or `x |> Shape.Dot()`, as the
		// direct call reports it.
		return c.checkCallOfNoFunction(pipeCall, fnTy)
	}
	// `it |> Iter.to_list()` is specialized from the piped value as
	// `Iter.to_list(it)` is from its first argument (checkCall).
	skipReturnInfer := false
	if argTy != nil {
		if specialized, ok := c.specializeInterfaceMethod(pipeCall.Func, ft, n.Left, argTy); ok {
			ft, skipReturnInfer = specialized, true
		}
	}
	// `9 |> Two.Both("nine")`: the flat call of a tuple-payload variant,
	// its head the first element.
	flat := false
	if flatFt := c.flatVariantCallType(pipeCall.Func, ft, pipeCall.Args, 1); flatFt != nil && !isDispatch {
		ft, flat = flatFt, true
	}

	// The piped value fills the first parameter, and the stage's own
	// arguments are placed after it as a direct call's are (placeArgs).
	// Too many arguments, counting the piped value, as the direct call
	// counts them. Too few is checkRequiredSlotsFilled's below for a callee
	// whose parameters have names; a function value's have none, so its
	// count is checked here (`x |> f()` for a two-parameter f). A bare-name
	// dispatch, reported, is counted against no signature, as the direct
	// call's is not (checkPlainCall).
	const argShift = 1
	got, fewest := len(pipeCall.Args)+argShift, len(ft.Params)-ft.DefaultCount
	switch {
	case isDispatch:
	case got > len(ft.Params):
		if ft.DefaultCount > 0 {
			c.report(arityError(pipeCall, pipeCall.Args, len(ft.Params), argShift, fmt.Sprintf(
				"expected %d to %d arguments, got %d (counting the piped value)", len(ft.Params)-ft.DefaultCount, len(ft.Params), got)))
		} else {
			c.report(arityError(pipeCall, pipeCall.Args, len(ft.Params), argShift, fmt.Sprintf(
				"expected %s, got %d (counting the piped value)", argumentCount(len(ft.Params)), got)))
		}
	case ft.DefaultCount > 0 && got < len(ft.Params) && c.calleeIsNamelessValue(pipeCall.Func) && !c.calleeCopiesADeclaration(pipeCall.Func):
		// Defaults belong to a declaration, as in checkCall: a pipe
		// through a function value with none behind it passes every
		// argument.
		c.report(errAt(pipeCall, fmt.Sprintf("expected %s, got %d (counting the piped value)", argumentCount(len(ft.Params)), got)).
			WithHint("a function type's parameters have no defaults; pass every argument"))
	case got < fewest && c.callDefParams(pipeCall.Func) == nil:
		if ft.DefaultCount > 0 {
			c.report(errAt(pipeCall, fmt.Sprintf(
				"expected %d to %d arguments, got %d (counting the piped value)", fewest, len(ft.Params), got)))
		} else {
			c.report(errAt(pipeCall, fmt.Sprintf(
				"expected %s, got %d (counting the piped value)", argumentCount(fewest), got)))
		}
	}
	pipeSlots := positionalSlots(pipeCall.Args, argShift, c.callDefParams(pipeCall.Func), ft.Params)
	c.routeAroundSeed(pipeCall, pipeCall.Args, pipeSlots, len(ft.Params))
	if !isDispatch {
		for _, na := range positionalNamedConflicts(pipeCall.Args, pipeSlots, c.callDefParams(pipeCall.Func), argShift) {
			c.report(errAt(na, fmt.Sprintf("parameter '%s' already has a value", na.Name)))
		}
		c.checkRequiredSlotsFilled(pipeCall, pipeCall.Args, pipeSlots, 0, ft.Params)
	}
	c.recordPlacement(pipeCall, pipeCall.Args, pipeSlots, true, ft.Params)

	// Placed, the stage is the call `f(x, a)`, checked by the direct call's
	// code with the piped value as its first argument.
	return c.checkCallOf(pipeCall, ft, expected, skipReturnInfer, flat, isDispatch, &pipedHead{pipe: n, ty: argTy, slots: pipeSlots})
}

func (c *checker) checkUnary(n *ast.Unary, expected Type) Type {
	if a, isAssert := ungroupExpr(n.Right).(*ast.Assertion); isAssert && !a.Check {
		c.rejectAssertionOperand(a, n.Op)
	}
	var operand Type
	if lt := literalExpected(n, expected); lt != nil {
		// `-(1 + 2)` where a Float is expected negates a Float
		// (number_literal.go).
		operand = c.checkNodeExpecting(n.Right, lt)
	} else {
		operand = c.checkNode(n.Right)
	}
	if operand == nil {
		return nil
	}

	switch n.Op {
	case "-":
		// A subtype's value is its base's: `-n` with n a NonNegativeInt
		// is an Int, and its range types it (range_typing.go).
		base := SubtypeBase(operand)
		if base != TypeInt && base != TypeFloat && base != TypeDecimal {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"unary - operand must be numeric, got %s", operand))
			return operand
		}
		return base

	case "not":
		c.settleTodo(n.Right, TypeBool)
		if !TypesEqual(operand, TypeBool) {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"`not` takes a Bool, got %s", operand))
		}
		return TypeBool

	case "~~~":
		c.operatorUses = append(c.operatorUses, n)
		return c.checkBitwiseNot(n, operand)

	default:
		return nil
	}
}

// checkBitwiseNot is the type of `~~~operand`: the `Out` of the operand
// type's `BitwiseNot<Out>` impl, or of a type parameter's bound.
func (c *checker) checkBitwiseNot(n *ast.Unary, operand Type) Type {
	const iface = "BitwiseNot"
	// An operand of a subtype is its base's value (subtype.go):
	// `~~~Int.pow(2, 70)` is an Int's.
	if subtypeOf(operand) != nil {
		operand = SubtypeBase(operand)
	}
	resolved := resolveTypeVar(operand)
	switch t := resolved.(type) {
	case *TypeVar:
		// Not known yet: `~~~` keeps the operand's type, as Int's does.
		return operand
	case *TypeParam_:
		for _, bound := range t.Bounds {
			if bound != nil && bound.Name == iface && len(bound.TypeArgs) == 1 {
				return bound.TypeArgs[0]
			}
		}
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"type parameter %s cannot use `~~~` without a BitwiseNot bound", t))
		return operand
	case *InterfaceType:
		if t.Name == iface && len(t.TypeArgs) == 1 {
			return t.TypeArgs[0]
		}
	}
	if resolved == TypeInt {
		return TypeInt
	}
	name := interfaceImplName(resolved)
	var cands []implCandidate
	if name != "" && concreteTypeName(resolved) != "" {
		for _, cand := range c.implCandidates(resolved, iface, OriginUnresolved) {
			if len(cand.args) == 1 {
				cands = append(cands, cand)
			}
		}
	}
	switch len(cands) {
	case 1:
		c.fa.RecordManifest(name, iface,
			Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOperator, Op: n.Op})
		c.recordImplReceiverBoundConformances(resolved, iface, Recording{Pos: c.recPos(n.Line, n.Col), Kind: RecordingKindOperator, Op: n.Op})
		return cands[0].args[0]
	case 0:
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"no impl of `BitwiseNot` for `%s` (required via bitwise not operator `~~~`)", operand))
	default:
		c.addError(n.Line, n.Col, ambiguousImplMessage(implFunctionLabel(iface, "bitwise_not"), resolved, cands, false))
	}
	return operand
}

// opaqueOutside answers the name of t and the file it is declared in, as a
// message names it (fileNamed), when t is an opaque struct, enum or
// distinct type this file may not build: one declared in a file this one is
// not inside (FileAnalysis.inside). It answers "" for every other type.
// Every construction form of an opaque type is refused by this answer
// (refuseOpaqueConstruction).
func (c *checker) opaqueOutside(t Type) (name, home string) {
	var file string
	switch t := resolveTypeVar(t).(type) {
	case *DistinctType:
		if t == nil || !t.Opaque {
			return "", ""
		}
		name, file = t.Name, t.OwningSourceFile
	case *StructType:
		if t == nil || !t.Opaque {
			return "", ""
		}
		name, file = t.Name, t.OwningSourceFile
	case *EnumType:
		if t == nil || !t.Opaque {
			return "", ""
		}
		name, file = t.Name, t.OwningSourceFile
	default:
		return "", ""
	}
	if c.fa != nil && c.fa.inside(file) {
		return "", ""
	}
	return name, fileNamed(file)
}

// OpaqueConstructionCode tags the error for building a value of an opaque
// type outside its defining file: its call form, its literal, a variant,
// or the `option_from` the compiler provides for it.
// Its one argument is the type's name.
const OpaqueConstructionCode = "opaque-construction"

// refuseOpaqueConstruction reports, at line and col, a construction of t
// when t is an opaque type this file may not build (opaqueOutside), and
// answers whether it did. member is the function the compiler provides
// for t that the construction calls (`option_from`), "" for the
// type's own forms: its call form, its literal, a variant (spec §4
// *Opaque distinct types*).
//
// The refusal is the one error for the form it refuses (refuseForm): the
// form builds nothing, so it has no type and nothing more is said of it.
func (c *checker) refuseOpaqueConstruction(line, col int, t Type, member string) bool {
	name, home := c.opaqueOutside(t)
	if name == "" {
		return false
	}
	msg := fmt.Sprintf("constructor of opaque type '%s' is private to %s — use an exported constructor function", name, home)
	if member != "" {
		msg = fmt.Sprintf("`%s.%s` constructs the opaque type '%s', whose construction is private to %s — use an exported constructor function", name, member, name, home)
	}
	c.refuseForm(TypeError{Line: line, Col: col, Message: msg}.coded(OpaqueConstructionCode, name))
	return true
}

// refuseOpaqueVariant reports, at line and col, the variant named variant
// of et where naming it builds a value this file may not build, and
// answers whether it did: et is opaque, or the variant embeds an opaque
// type, which the enum's spelling builds as the type's own forms do
// (`Len.Meters(5)` builds a Meters). Every resolution of a variant's name
// outside a pattern asks it, so every spelling is refused: a name in an
// expression, bare, qualified or dot-leading, called, piped into or named
// as a function value (checkTypeIdent, checkFieldAccess, checkDotVariant),
// and a name in front of a literal (checkStructVariantLit, literalHead).
func (c *checker) refuseOpaqueVariant(line, col int, et *EnumType, variant string) bool {
	built := c.opaqueVariantBuilds(et, variant)
	return built != nil && c.refuseOpaqueConstruction(line, col, built, "")
}

// opaqueVariantBuilds answers the type that naming et's variant builds and
// this file may not build (opaqueOutside): et, or the opaque type the
// variant embeds. Nil when the file may build the variant.
func (c *checker) opaqueVariantBuilds(et *EnumType, variant string) Type {
	if et == nil {
		return nil
	}
	if name, _ := c.opaqueOutside(et); name != "" {
		return et
	}
	if vd := variantDefNamed(et, variant); vd != nil && vd.Kind == VariantEmbedded {
		if name, _ := c.opaqueOutside(vd.Embedded); name != "" {
			return vd.Embedded
		}
	}
	return nil
}

// refuseOpaqueVariantPattern reports, at line and col, a pattern that names
// the variant vd of an enum and takes apart what the variant embeds, an
// opaque type outside its file, and answers whether it did. Such a pattern
// reads the inside the type's own pattern may not read there
// (opaqueDestructureMessage), in every spelling: `.Meters(n)`,
// `Len.Meters(n)`, `.Pair(a, b)`, `.Ids[x, ..]` and `.Box{w:}`. takes is
// false for a pattern that reads nothing of the inside, `.Meters(_)` and
// `.Box{}`, which tests the variant alone. Every place a pattern's head
// resolves to a variant asks it, beside recordPatternVariant.
func (c *checker) refuseOpaqueVariantPattern(line, col int, vd *VariantDef, takes bool) bool {
	if vd == nil || vd.Kind != VariantEmbedded || !takes {
		return false
	}
	name, home := c.opaqueOutside(vd.Embedded)
	if name == "" {
		return false
	}
	c.addError(line, col, opaqueDestructureMessage(name, home))
	return true
}

// checkOpaqueConstructor reports the call form of an opaque distinct type
// outside its defining file (refuseOpaqueConstruction). Both unqualified
// (`PositiveInt(5)`, a *ast.TypeIdent) and module-qualified
// (`positive_int.PositiveInt(5)`, a *ast.FieldAccess whose Field carries
// the type name) forms are handled; the callee node only positions the
// error. It answers whether it reported.
func (c *checker) checkOpaqueConstructor(callee ast.Node, dt *DistinctType) bool {
	if dt == nil {
		return false
	}
	var line, col int
	switch fn := callee.(type) {
	case *ast.TypeIdent:
		line, col = fn.Line, fn.Col
	case *ast.FieldAccess:
		if fn.Field != nil {
			line, col = fn.Field.Line, fn.Field.Col
		} else {
			line, col = fn.Line, fn.Col
		}
	default:
		return false
	}
	return c.refuseOpaqueConstruction(line, col, dt, "")
}

// checkTypeParamQualifiedCall resolves a call whose qualifier is a generic
// type parameter — `T.method(x)` where `T: SomeIface`. It is the
// type-parameter analog of an interface-qualified call: at runtime the call
// dispatches on the argument's type, and here we *type* it by the bound interface's method
// signature — the same FuncType an `Iface.method(x)` callee resolves to — so
// arguments and the return are checked identically.
//
// Returns (funcType, true) when the callee is type-parameter-qualified;
// `handled` is true even on error (a diagnostic is emitted and the type is
// nil) so checkCall does not fall back to permissive handling. Returns
// (nil, false) when the callee is not a type-parameter qualifier.
//
// The `T` occurrence keeps its type-parameter symbol — only the dispatch
// interface is derived, never written back — so hover / go-to-def on `T`
// stay truthful (the whole point of resolving here rather than rewriting the
// qualifier to the interface name).
func (c *checker) checkTypeParamQualifiedCall(n *ast.Call) (Type, bool) {
	fa, ok := n.Func.(*ast.FieldAccess)
	if !ok || fa.Field == nil {
		return nil, false
	}
	tp, providers, ok := c.typeParamQualifiedMember(fa)
	if !ok {
		return nil, false
	}
	if len(providers) == 1 {
		ft := typeParamQualifiedMethodFuncType(providers[0], fa.Field.Name, tp)
		if ft != nil {
			// The reference keeps the signature the call is typed by, with
			// self as T: `T.zero(n)` is `(Int) -> T`, which an instance's
			// substitution makes concrete, and which names the instance a
			// call with no receiver operand reaches (`T.zero(n)` at
			// `T = Box<String>`). Under `where C: Make<T>`, the bound's
			// arguments also name which of C's impls an instance calls,
			// when C implements Make at several (impl_selection.go).
			pos := Pos{Line: fa.Field.Line, Col: fa.Field.Col}
			if existing := c.fa.References[pos]; existing != nil {
				ref := *existing
				ref.CallType = ft
				// The bound is the interface instance the call goes
				// through (call_interfaces.go).
				ref.CallInterface = providers[0]
				c.fa.References[pos] = &ref
			}
		}
		return ft, true
	}
	// Zero providers, or more than one, is the same mistake whether the member
	// is called or taken bare, so the diagnostic is checkFieldAccess's — the
	// terminal that sees both positions. checkCall types this callee through
	// checkNode(n.Func) before reaching here, so the error has already been
	// reported at exactly this position; returning handled-with-no-type keeps
	// checkCall off its permissive fallback without reporting twice.
	return nil, true
}

// typeParamQualifiedMember resolves the qualifier of `T.member` to a type
// parameter of the enclosing function and reports which of its interface
// bounds declare `member`. `ok` is false when the qualifier is not a type
// parameter in scope — the member then resolves through the ordinary
// concrete-type and interface paths.
//
// The two positions a qualified member appears in share this: a call callee
// (checkTypeParamQualifiedCall) and a bare value (checkFieldAccess's
// terminal). Only the call path had it, so a bare `T.member` was typed
// permissively nil for ANY member name and the program died at run time on
// `unknown builtin 'T.member'`.
func (c *checker) typeParamQualifiedMember(fa *ast.FieldAccess) (*TypeParam_, []*InterfaceType, bool) {
	if fa == nil || fa.Field == nil {
		return nil, nil, false
	}
	var objName string
	switch o := fa.Object.(type) {
	case *ast.TypeIdent:
		objName = o.Name
	case *ast.Ident:
		objName = o.Name
	default:
		return nil, nil, false
	}
	tp, ok := c.fnTypeParams[objName]
	if !ok {
		return nil, nil, false
	}
	var providers []*InterfaceType
	for _, b := range tp.Bounds {
		if interfaceMethodFuncType(b, fa.Field.Name) != nil {
			providers = append(providers, b)
		}
	}
	return tp, providers, true
}

// reportTypeParamQualifiedMember is the diagnostic for a `T.member` whose
// bounds do not resolve it to exactly one interface. Called from
// checkFieldAccess's terminal for both a call callee and a bare value, so the
// wording is position-neutral.
func (c *checker) reportTypeParamQualifiedMember(fa *ast.FieldAccess, tp *TypeParam_, providers []*InterfaceType) {
	objName, method := tp.Name_, fa.Field.Name
	switch {
	case len(providers) > 1:
		c.addError(fa.Field.Line, fa.Field.Col, fmt.Sprintf(
			"'%s.%s' is ambiguous: bounds %s all declare '%s' — qualify by the interface instead (e.g. `%s.%s(...)`)",
			objName, method, interfaceBoundNames(providers), method, shownInterfaces(boundIdentities(providers))[0], method))
	case len(tp.Bounds) == 0:
		c.addError(fa.Field.Line, fa.Field.Col, fmt.Sprintf(
			"type parameter '%s' has no interface bound, so '%s.%s' has nothing to dispatch through; add a `where %s: SomeInterface` bound whose interface declares '%s'",
			objName, objName, method, objName, method))
	default:
		c.addError(fa.Field.Line, fa.Field.Col, fmt.Sprintf(
			"no interface bound of type parameter '%s' (%s) declares function '%s'",
			objName, interfaceBoundNames(tp.Bounds), method))
	}
}

// qualifiedCallSpellings renders the qualified calls that replace `value.fn`,
// one per owner: "`HasName.name(h)`", or "`A.f(x)` or `B.f(x)`". A receiver
// that is not a plain name or field path is spelled `value`.
func qualifiedCallSpellings(owners []string, fn string, receiver ast.Node) string {
	arg := calleeText(unparen(receiver))
	if spellsUnknown(arg) {
		arg = "value"
	}
	calls := make([]string, len(owners))
	for i, owner := range owners {
		calls[i] = fmt.Sprintf("`%s.%s(%s)`", owner, fn, arg)
	}
	return strings.Join(calls, " or ")
}

// typeParamFunctionNotFieldHint is the help for `x.f` on a value of a type
// parameter. When a bound declares `fn f`, it names the qualified call;
// otherwise it says how to declare one.
func (c *checker) typeParamFunctionNotFieldHint(tp *TypeParam_, field string, receiver ast.Node) string {
	bounds := tp.Bounds
	if declared, ok := c.fnTypeParams[tp.Name_]; ok && len(bounds) == 0 {
		bounds = declared.Bounds
	}
	var declaring []*InterfaceType
	for _, b := range bounds {
		if interfaceMethodFuncType(b, field) != nil {
			declaring = append(declaring, b)
		}
	}
	providers := shownInterfaces(boundIdentities(declaring))
	switch len(providers) {
	case 0:
		return fmt.Sprintf(
			"a type parameter has no fields; declare `fn %s(value: self) -> ...` in its bound and call `%s.%s(value)`",
			field, tp.Name_, field)
	case 1:
		return fmt.Sprintf("`%s` declares `fn %s`; call it as %s",
			providers[0], field, qualifiedCallSpellings([]string{tp.Name_}, field, receiver))
	default:
		return fmt.Sprintf("bounds %s each declare `fn %s`; call it as %s",
			strings.Join(backquoted(providers), " and "), field, qualifiedCallSpellings(providers, field, receiver))
	}
}

// structFunctionNotFieldHint is the help for `p.f` on a struct value with no
// field `f`. When the struct's type has a function `f`, inherent or from an
// impl, it names the qualified call; otherwise it suggests a similar field.
func (c *checker) structFunctionNotFieldHint(st *StructType, field string, receiver ast.Node) string {
	origin, _ := nominalOrigin(st)
	providers := c.interfacesWritingMethod(st.Name, origin, field)
	sym, _ := c.resolveTypeMethodSymbol(st.Name, field, origin)
	if sym == nil && len(providers) == 0 {
		return didYouMean(field, fieldNames(st.Fields))
	}
	var owners []string
	if len(providers) < 2 {
		owners = append(owners, st.Name)
	}
	owners = append(owners, shownInterfaces(providers)...)
	return fmt.Sprintf("`%s` is a function of `%s`, not a field; call it as %s",
		field, st.Name, qualifiedCallSpellings(owners, field, receiver))
}

func backquoted(names []string) []string {
	out := make([]string, len(names))
	for i, n := range names {
		out[i] = "`" + n + "`"
	}
	return out
}

func typeParamQualifiedMethodFuncType(iface *InterfaceType, name string, self Type) *FuncType {
	if iface == nil {
		return nil
	}
	for _, m := range iface.Methods {
		if m.Name != name {
			continue
		}
		params := make([]Type, len(m.Params))
		copy(params, m.Params)
		ret := m.Return
		if ret == nil {
			ret = TypeUnit
		}
		subs := make(map[*TypeParam_]Type, len(iface.TypeParamDefs)+1)
		for i, def := range iface.TypeParamDefs {
			if i < len(iface.TypeArgs) {
				subs[def] = iface.TypeArgs[i]
			}
		}
		if iface.SelfParam != nil && self != nil {
			subs[iface.SelfParam] = self
		}
		if len(subs) > 0 {
			for i, p := range params {
				params[i] = Substitute(p, subs)
			}
			ret = Substitute(ret, subs)
		}
		return &FuncType{Params: params, Return: ret, DefaultCount: m.DefaultCount, WhereBounds: m.WhereBounds}
	}
	return nil
}

// interfaceBoundNames joins interface bound names for diagnostics.
func interfaceBoundNames(bounds []*InterfaceType) string {
	return strings.Join(shownInterfaces(boundIdentities(bounds)), ", ")
}

// shownInterfaceFor is ProjectImplIndex.shownInterfaceFor over the
// program's impl index.
func (c *checker) shownInterfaceFor(recv Type, it *InterfaceType, withArgs bool) string {
	return c.implIndex().shownInterfaceFor(recv, it, withArgs)
}

// shownInterfaceAs is ProjectImplIndex.shownInterfaceAs over the program's
// impl index.
func (c *checker) shownInterfaceAs(recv Type, it *InterfaceType, text string) string {
	return c.implIndex().shownInterfaceAs(recv, it, text)
}

// implIndex is the program's impl index, or nil.
func (c *checker) implIndex() *ProjectImplIndex {
	if p := c.fa.Program(); p != nil {
		return p.ImplIndex
	}
	return nil
}

// arityError is msg, a wrong argument count at call, placed where the
// count goes wrong: over the arguments past the callee's last parameter
// when there are too many, and over the call when there are too few. args
// are the arguments the call writes, params the callee's parameter count,
// and shift the arguments it passes that args does not hold (1 for a pipe
// stage's piped value). Its code is ArgumentCountCode.
func arityError(call *ast.Call, args []ast.Node, params, shift int, msg string) TypeError {
	if first := params - shift; first >= 0 && first < len(args) {
		e := errAt(args[first], msg)
		if sp, ok := spanOf(args[len(args)-1]); ok && e.EndLine > 0 {
			e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
		}
		e.Code = ArgumentCountCode
		return e
	}
	e := errAt(call, msg)
	e.Code = ArgumentCountCode
	return e
}

// ArgumentCountCode tags the error for a call that passes more arguments
// than its callee takes, or fewer than it needs.
const ArgumentCountCode = "argument-count"

func (c *checker) checkCall(n *ast.Call, expected Type) Type {
	mark := len(c.errors)
	ty := c.callFormBuilt(c.calleeType(n.Func), mark, c.checkCallExpr(n, expected))
	c.checkEmbeddedPathCall(n.Func, n.Args)
	if len(n.Args) > 0 {
		c.notePlainCounterpart(n, n.Args[0], c.fa.ExprTypes[n.Args[0]], ty, len(n.Args))
	}
	return ty
}

// callFormBuilt answers ty, the type the checker gave a call form of built,
// or nil when built is a type built through a check (IsSubtype) and
// checking the call reported an error since mark. A call form that refused
// its argument builds nothing, so it has no type, and the position that
// holds it says nothing more about it: `o: One = Few(xs)`, with One a
// subtype of the validated type Few, is Few's one error, with no mismatch
// between Few and One after it, and `One(Few(xs))`, a parameter, a field
// and an element are the same. Every spelling of the call form reads it: a
// prefix call and a piped stage of the type's own name (calleeType), and
// of a variant that embeds the type, `Held.Few(xs)` and `xs |> Held.Few()`
// (embeddedBuilt).
func (c *checker) callFormBuilt(built Type, mark int, ty Type) Type {
	if len(c.errors) > mark && IsSubtype(built) {
		return nil
	}
	return ty
}

// checkCallExpr types the call n.
func (c *checker) checkCallExpr(n *ast.Call, expected Type) Type {
	if _, ok := n.Func.(*ast.SelfExpr); ok {
		return c.checkSelfCall(n)
	}
	c.markStructUpdatePatch(n)
	c.markCallHoles(n)
	c.noteIterCallbacks(n, nil)
	if fa, ok := n.Func.(*ast.FieldAccess); ok {
		if c.methodCalls == nil {
			c.methodCalls = map[*ast.FieldAccess]*ast.Call{}
		}
		c.methodCalls[fa] = n
	}
	fnTy, sameOwnerBareCall := c.callCallee(n, false)
	if c.isTestingCheckCall(n) {
		return c.checkTestingCheckCall(n, nil)
	}
	// When the callee is an interface method (`Interface.method(...)`), pre-
	// specialize the interface's own type parameters from the first argument's
	// type args so the method's return type is pinned to the actual element
	// type. Without this, `Iter.each_while?(x: Iter<T>, …)` returns a FuncType
	// with an unsolved interface-T, which checkGenericCall later tries to
	// solve from the enclosing function's return type — mis-binding it to the
	// outer return's element and producing nonsense scrutinee types.
	skipReturnInfer := false
	if ft, ok := fnTy.(*FuncType); ok && len(n.Args) > 0 {
		if specialized, ok := c.specializeInterfaceMethod(n.Func, ft, n.Args[0], nil); ok {
			fnTy = specialized
			// After interface-method specialization, any remaining TypeParam_s
			// in the return belong to the caller's scope (e.g. the impl's T),
			// not callee unknowns. Don't unify the return against the enclosing
			// function's return type — that would mis-bind the caller's own T
			// to whatever element shape the outer return expects.
			skipReturnInfer = true
		}
	}

	// A struct-shaped or embedded variant takes its shape's construction
	// forms (`Shape.Rect({...})`, `Shape.Id(5)`); see variant_construction.go.
	if form, ok := c.variantCtorCallee(n.Func, fnTy); ok {
		mark := len(c.errors)
		if ty, handled := c.checkVariantCtorCall(n, form); handled {
			return c.callFormBuilt(form.embeddedBuilt(), mark, c.openVariantEnum(ty))
		}
	}

	// A positional variant's payload has no name: `Some(l: 1)` is an error
	// at `l`, not `Some(1)`.
	if ty, rejected := c.rejectNamedVariantArgs(n, fnTy); rejected {
		return ty
	}

	// Distinct type constructor: Id(42) where Id is a DistinctType.
	// Only treat as constructor when called via TypeIdent (e.g. Callback(...)),
	// not when calling a variable of distinct type (e.g. handler(...)).
	if dt, ok := fnTy.(*DistinctType); ok {
		// Opacity check fires for both unqualified (TypeIdent) and
		// module-qualified (FieldAccess) constructor forms — the rule
		// blocks construction from outside the owning module regardless
		// of how the type name was written.
		c.checkOpaqueConstructor(n.Func, dt)
		if isTypeConstructorCallee(n.Func) && dt.Inner != nil && callHasPlaceholder(n.Args) {
			// `&Id(&1)`: the call form with an open argument is the
			// constructor made a function, and the ordinary path below
			// types its open arguments as that function's parameters.
			ctor, ok := c.distinctCtorOfCall(n, dt)
			if !ok {
				c.markCallHoles(n)
				c.checkArgs(n.Args)
				return nil
			}
			fnTy = ctor
		} else if isTypeConstructorCallee(n.Func) {
			inst, failed := c.constructorInstance(n, dt)
			if failed {
				c.checkArgs(n.Args)
				return nil
			}
			dt = c.freshDistinct(inst.(*DistinctType), expected)
			if dt.Inner != nil && c.reportNamedCtorArgs(n.Args, distinctValueNameHint) {
				return dt
			}
			// A type over a tuple of N>=2 elements, or a subtype of one,
			// accepts either a single tuple-typed arg (`Pair((1, "x"))`) or N
			// positional args matching the element types (`Pair(1, "x")`).
			// Other shapes are arity errors. The one argument of a type with
			// a rule in its chain is its call form's, which checks the rule
			// (checkDistinctCtorCall).
			if innerTup, ok := resolveTypeVar(literalShapeOf(dt)).(*TupleType); ok && len(innerTup.Elems) >= 2 && !(len(n.Args) == 1 && IsSubtype(dt)) {
				// `Good(1, "x")` over `type Pair (Int, String)` builds the
				// Pair, as Pair's own forms do.
				if line, col := startOf(n.Func); c.refuseOpaqueBase(dt, line, col) {
					c.checkArgs(n.Args)
					return dt
				}
				c.checkTupleDistinctArgs(n, dt, innerTup)
				return dt
			}
			// The argument is checked against the wrapped type, which is
			// also pushed as its expected type: a lambda literal passed to
			// `Callback(fn s -> ...)` (Callback wraps `(String) -> String`) gets
			// its parameters inferred. See distinct_construction.go.
			return c.checkDistinctCtorCall(n, dt)
		} else {
			fnTy = calledFunction(fnTy)
		}
	}

	// A type name called as a function: a struct's record call form
	// (`Point({x: 1})`); anything else (`Int("4")`, `Int(id)`) is an
	// error (type_name_value.go). fnTy may
	// be nil (no symbol Type attached) or the named type itself (the symbol
	// for `Int` carries PrimitiveType Int, not a FuncType).
	if ref, resolved, ok := c.calleeNamedType(n.Func, fnTy); ok {
		// Nominal struct call-form: Foo(.{a: 1, b: "x"}) and
		// Foo(defaults()) both coerce an anonymous struct into the
		// named struct value. Parallels the literal-attach form
		// Foo{a: 1, b: "x"}. An argument that is not a record is an
		// error — the coercion is keyed on the CALL and nothing
		// wider.
		if st, ok := resolved.(*StructType); ok {
			return c.checkStructCallForm(n, st, expected)
		}
		argTys := make([]Type, len(n.Args))
		for i, arg := range n.Args {
			argTys[i] = c.checkNode(arg)
		}
		return c.checkTypeNameCall(ref, resolved, n.Args, argTys)
	}

	// A function of a generic interface its receiver implements at several
	// type arguments: the call is typed by the impl its arguments choose
	// (impl_selection.go).
	if sel, handled := c.selectCallImpl(n, expected, nil, nil); handled {
		if sel == nil {
			return nil
		}
		fnTy = sel.ft
		defer c.recordSelectedImpl(n, sel)
	}

	// Operator-interface functions (`add`, `divide`, etc.) are selected from
	// their full operand shape. Run that selection before the older bare-name
	// dispatch rejection so `divide(10, nz)` can resolve to
	// `impl Divide<NonZeroInt, Int> for Int`.
	if ty, handled := c.checkOperatorInterfaceCall(n, fnTy, expected); handled {
		return ty
	}

	// Dispatch methods (from impl/extend blocks) are runtime-dispatched,
	// so skip argument type-checking — the checker only sees one impl's
	// signature. Detect this before the `ft == nil` guard and the
	// generic-call fork: a bare-name call to an impl-block method or a
	// default method must be marked with its resolved interface
	// regardless of whether the method's callee type resolved to a
	// FuncType here (interface-method symbols may not carry one) and
	// regardless of whether the method's type contains a TypeParam
	// (default methods and `self`-parametered impl methods are generic
	// and would otherwise return via checkGenericCall before the
	// marking runs).
	isDispatch := c.rejectBareNameDispatch(n, sameOwnerBareCall)
	ft, _ := fnTy.(*FuncType)

	if ft == nil {
		return c.checkCallOfNoFunction(n, fnTy)
	}

	// Defaults belong to a declaration, as names do: a call through a
	// function value with none behind it (a parameter, a field, a pattern's
	// binding, a call's result) passes every argument, even when the value
	// came from a function with defaults. A copy of a lambda or partial bound
	// to a name keeps them (calleeCopiesADeclaration).
	if ft.DefaultCount > 0 && !isDispatch && len(n.Args) < len(ft.Params) && c.calleeIsNamelessValue(n.Func) && !c.calleeCopiesADeclaration(n.Func) {
		c.report(errAt(n, fmt.Sprintf("expected %s, got %d", argumentCount(len(ft.Params)), len(n.Args))).
			WithHint("a function type's parameters have no defaults; pass every argument"))
		for _, arg := range n.Args {
			c.checkNode(arg)
		}
		return ft.Return
	}

	// A flat call of a tuple-payload variant (`Two.Both(1, 2)`) is checked
	// as a call taking the tuple's elements.
	flatVariant := false
	if !isDispatch {
		if flat := c.flatVariantCallType(n.Func, ft, n.Args, 0); flat != nil {
			ft, flatVariant = flat, true
			// A partial (`&Seg.Pair(&1, "c")`) is built over the elements,
			// which the IR builder reads off the call's recorded
			// signature; a generic one records it once solved.
			if callHasPlaceholder(n.Args) && !ContainsTypeParam(ft) {
				c.attachCallType(n.Func, ft)
			}
		}
	}

	return c.checkCallOf(n, ft, expected, skipReturnInfer, flatVariant, isDispatch, nil)
}

// pipedHead is a pipe stage's piped value as the first argument of the
// stage's call: `x |> f(a)` is `f(x, a)` (spec §8 *Pipes*). The value was
// checked before the stage, so it comes with its type, and checkPipe placed
// the stage's own arguments after it (slots, as positionalSlots answers
// them), with the arity errors that count the piped value.
type pipedHead struct {
	pipe  *ast.Binary
	ty    Type
	slots []int
}

// callSite is where a call's diagnostics and demands point, and the
// expressions its `self` demands name: the call's own position and
// arguments, or, for a pipe stage, the pipe's and the piped value with the
// stage's arguments.
type callSite struct {
	line, col int
	// selfCol is where a call that names no implementor is reported
	// (checkExistentialSelfCall).
	selfCol  int
	at       ast.Node
	subjects []ast.Node
}

func (c *checker) siteOf(n *ast.Call, head *pipedHead) callSite {
	if head == nil {
		return callSite{line: n.Line, col: n.Col, selfCol: callCol(n), at: n, subjects: n.Args}
	}
	return callSite{line: head.pipe.Line, col: head.pipe.Col, selfCol: head.pipe.Col, at: head.pipe,
		subjects: append([]ast.Node{head.pipe.Left}, n.Args...)}
}

// checkCallOf checks the call n of the function ft, once its callee is
// known to be a function: a direct call, and a pipe stage with its piped
// value as head. Both forms reach this one path, so a stage is checked as
// the call it means.
func (c *checker) checkCallOf(n *ast.Call, ft *FuncType, expected Type, skipReturnInfer, flatVariant, isDispatch bool, head *pipedHead) Type {
	if c.unnamedImplementorInstance(n, ft) {
		c.checkArgs(n.Args)
		return nil
	}
	if c.callIsGeneric(n, ft) {
		return c.checkGenericCall(n, ft, skipReturnInfer, expected, flatVariant, head)
	}
	// A function with no type parameters takes no type arguments.
	if c.bindTypeArgs(n, ft, nil) {
		c.checkArgs(n.Args)
		return nil
	}
	return c.checkPlainCall(n, ft, isDispatch, head)
}

// checkPlainCall checks a call of ft, a function with no type parameters,
// its arguments against its parameters. head is a pipe stage's piped value,
// or nil.
func (c *checker) checkPlainCall(n *ast.Call, ft *FuncType, isDispatch bool, head *pipedHead) Type {
	posSlots, shift := []int(nil), 0
	if head != nil {
		posSlots, shift = head.slots, 1
		if len(ft.Params) > 0 && head.ty != nil && ft.Params[0] != nil &&
			!c.argMatchesParam(head.ty, ft.Params[0], c.argSite(n, 0, head.pipe.Left, head.pipe.Line, head.pipe.Col)) {
			c.report(c.pipeHeadMismatch(newPipeHead(head.pipe, n, pipeFill{slot: 0}), ft.Params[0], head.ty).WithHint(c.defaultedFuncValueHint(ft.Params[0], head.ty, head.pipe.Left)).WithHint(c.typedLiteralHint(ft.Params[0], head.ty, head.pipe.Left)).WithHint(c.mismatchHint(ft.Params[0], head.ty)))
		}
	} else {
		// Check argument count (skip for dispatch methods). A partial
		// application's `&1` is an argument like any other: `&add(&1, 1,
		// 2)` gives a two-parameter add three, and `add(_)` leaves b with
		// nothing.
		minArgs := len(ft.Params) - ft.DefaultCount
		if !isDispatch && (len(n.Args) < minArgs || len(n.Args) > len(ft.Params)) {
			if ft.DefaultCount > 0 {
				c.report(arityError(n, n.Args, len(ft.Params), 0, fmt.Sprintf(
					"expected %d to %d arguments, got %d%s", minArgs, len(ft.Params), len(n.Args), c.tooFewSuffix(n, minArgs, ft.Params))))
			} else {
				c.report(arityError(n, n.Args, len(ft.Params), 0, fmt.Sprintf(
					"expected %s, got %d%s", argumentCount(len(ft.Params)), len(n.Args), c.tooFewSuffix(n, minArgs, ft.Params))))
			}
		}

		// Pre-compute the positional → param slot mapping. The base
		// mapping is identity (positional i → param i), with the runtime's
		// trailing-lambda routing applied: if the last positional is a
		// lambda and the last param slot would be empty under straight
		// positional fill (and isn't claimed by a named arg), route the
		// lambda to the last slot so its callback type drives lambda
		// inference.
		posSlots = positionalSlots(n.Args, 0, c.callDefParams(n.Func), ft.Params)
		c.recordPlacement(n, n.Args, posSlots, false, ft.Params)
		if !isDispatch {
			for _, na := range positionalNamedConflicts(n.Args, posSlots, c.callDefParams(n.Func), 0) {
				c.report(errAt(na, fmt.Sprintf("parameter '%s' already has a value", na.Name)))
			}
			if len(n.Args) >= minArgs && len(n.Args) <= len(ft.Params) {
				c.checkRequiredSlotsFilled(n, n.Args, posSlots, -1, ft.Params)
			}
		}
	}

	// Resolve each call-site arg to its target param slot, tracking
	// placeholders separately so partial-application can rebuild a
	// FuncType whose params match the placeholder slots in encounter order.
	// remainingDefaults counts how many of those placeholder slots were
	// defaulted in the original fn — the partial inherits those defaults
	// at runtime (callFuncWithSlots fills nil slots from the original's
	// Defaults), so the partial's FuncType reflects them as DefaultCount.
	var remainingParams []Type
	remainingDefaults := 0
	calleeDefaults := c.callDefParamHasDefault(n.Func)
	// A named `&1` that reaches no slot leaves the partial's shape unknown;
	// the call then has no type rather than the callee's result, which
	// would report `String` is not a function at the partial's call.
	unplacedOpen := false
	for i, arg := range n.Args {
		if head != nil && isPlaceholderArg(arg) {
			// A `&1` in a pipe stage stands outside every capture, which
			// checking it reports: the stage is no partial application.
			slot := -1
			if na, named := arg.(*ast.NamedArg); named {
				slot = namedArgSlot(na.Name, c.callDefParams(n.Func))
			} else if i < len(posSlots) {
				slot = posSlots[i]
			}
			var want Type
			if slot >= 0 && slot < len(ft.Params) {
				want = ft.Params[slot]
			}
			c.checkNodeExpecting(argValue(arg), want)
			continue
		}
		switch a := arg.(type) {
		case *ast.NamedArg:
			defParams := c.callDefParams(n.Func)
			slot := namedArgSlot(a.Name, defParams)
			if slot < 0 || slot >= len(ft.Params) {
				if slot < 0 && !isDispatch {
					c.reportUnknownNamedArg(a, defParams, n.Func)
				}
				if _, isPh := a.Value.(*ast.Placeholder); isPh {
					unplacedOpen = true
				}
				c.checkNode(a.Value)
				continue
			}
			if _, isPh := a.Value.(*ast.Placeholder); isPh {
				remainingParams = append(remainingParams, ft.Params[slot])
				if slot < len(calleeDefaults) && calleeDefaults[slot] {
					remainingDefaults++
				}
				c.registerArgSlotHint(a.Value, n.Func, slot, ft.Params[slot])
				continue
			}
			c.registerArgSlotHint(arg, n.Func, slot, ft.Params[slot])
			expectedParamTy := ft.Params[slot]
			argTy := c.checkNodeExpecting(a.Value, expectedParamTy)
			if !isDispatch && expectedParamTy != nil && argTy != nil {
				argLine, argCol := nodeLineCol(a.Value)
				if !c.argMatchesParam(argTy, expectedParamTy, c.argSite(n, slot, a.Value, argLine, argCol)) {
					c.report(c.argMismatch(errAt(a.Value, ""), namedArgLabel(a.Name), expectedParamTy, argTy).WithHint(c.defaultedFuncValueHint(expectedParamTy, argTy, a.Value)).WithHint(c.wholeResultHint(expectedParamTy, argTy, a.Value)).WithHint(c.unwrappedOneShortHint(expectedParamTy, argTy, a.Value)).WithHint(c.typedLiteralHint(expectedParamTy, argTy, a.Value)).WithHint(numberLiteralHint(expectedParamTy, argTy, a.Value)).WithHint(c.mismatchHint(expectedParamTy, argTy)))
				}
			}
		case *ast.Placeholder:
			slot := posSlots[i]
			if slot >= 0 && slot < len(ft.Params) {
				param := ft.Params[slot]
				if ht := c.partialHoleType(n, arg); ht != nil && c.holeProvesSlot(arg, ht, param) {
					// `1..=n |> Iter.map(&half(x, &1))` with half's slot
					// a PositiveInt: the elements' range proves it, so
					// the capture takes the Int the position passes.
					param = ht
				}
				remainingParams = append(remainingParams, param)
				if slot < len(calleeDefaults) && calleeDefaults[slot] {
					remainingDefaults++
				}
				c.registerArgSlotHint(arg, n.Func, slot, ft.Params[slot])
			}
		default:
			slot := posSlots[i]
			if slot >= 0 && slot < len(ft.Params) {
				c.registerArgSlotHint(arg, n.Func, slot, ft.Params[slot])
			}
			var expectedParamTy Type
			if !isDispatch && slot >= 0 && slot < len(ft.Params) {
				expectedParamTy = ft.Params[slot]
			}
			argTy := c.checkNodeExpecting(arg, expectedParamTy)
			if !isDispatch && slot >= 0 && slot < len(ft.Params) && ft.Params[slot] != nil && argTy != nil {
				argLine, argCol := nodeLineCol(arg)
				if !c.argMatchesParam(argTy, ft.Params[slot], c.argSite(n, slot, arg, argLine, argCol)) {
					c.report(c.argMismatch(errAt(arg, ""), c.argLabel(n, i+shift), ft.Params[slot], argTy).WithHint(c.routeCallHint(n, ft.Params[slot], argTy)).WithHint(c.defaultedFuncValueHint(ft.Params[slot], argTy, arg)).WithHint(c.wholeResultHint(ft.Params[slot], argTy, arg)).WithHint(c.unwrappedOneShortHint(ft.Params[slot], argTy, arg)).WithHint(c.typedLiteralHint(ft.Params[slot], argTy, arg)).WithHint(numberLiteralHint(ft.Params[slot], argTy, arg)).WithHint(c.mismatchHint(ft.Params[slot], argTy)))
				}
			}
		}
	}

	if unplacedOpen {
		return nil
	}
	// Partial application: return a function type with remaining params.
	// Defaults from the original fn for the unbound slots are preserved
	// at runtime, so reflect them in the partial's FuncType.
	if len(remainingParams) > 0 {
		return &FuncType{Params: remainingParams, Return: ft.Return, DefaultCount: remainingDefaults}
	}

	return ft.Return
}

// solveCalledTypeVar makes a callee whose type is still an open inference
// variable a function: a callback's parameter typed by a callee type
// parameter nothing has solved yet (`M` in `Actor.new(w, 0, fn s, f ->
// f(s))`) is called, so the variable is a function of one fresh variable per
// argument, which the arguments solve, returning a fresh variable, which the
// call's context solves. A pipe stage's (piped) piped value is its first
// argument. Any other callee type is returned as it is. A call with a named
// argument is left alone: a function value has no parameter names for it to
// bind.
func (c *checker) solveCalledTypeVar(n *ast.Call, fnTy Type, piped bool) Type {
	tv, ok := fnTy.(*TypeVar)
	if !ok || tv.Resolved != nil {
		return fnTy
	}
	for _, arg := range n.Args {
		if _, named := arg.(*ast.NamedArg); named {
			return fnTy
		}
	}
	count := len(n.Args)
	if piped {
		count++
	}
	params := make([]Type, count)
	vars := make([]*TypeVar, 0, count+1)
	for i := range params {
		v := c.freshTypeVar()
		params[i] = v
		vars = append(vars, v)
	}
	ret := c.freshTypeVar()
	ft := &FuncType{Params: params, Return: ret}
	tv.Resolved = ft
	if c.calledFuncs == nil {
		c.calledFuncs = map[*FuncType][]*TypeVar{}
	}
	c.calledFuncs[ft] = append(vars, ret)
	return ft
}

// calledFunction is the function a call of a value of type fnTy runs: the
// function a function-wrapping distinct type wraps (`handler(x)` with `type
// Handler (Int) -> Int`), or fnTy itself.
func calledFunction(fnTy Type) Type {
	if dt, ok := fnTy.(*DistinctType); ok {
		if inner, ok := distinctInnerOf(dt).(*FuncType); ok {
			return inner
		}
	}
	return fnTy
}

// checkCallOfNoFunction checks the call n, a direct call or a pipe stage,
// whose callee's type fnTy is no function. Its arguments are still checked,
// so the calls inside them are. A variant with no payload is a value, and
// calling it is an error typed as its enum. A type-qualified call to a
// missing member is reported at checkFieldAccess's terminal, which sees
// both callees and values, so it is never reported twice.
func (c *checker) checkCallOfNoFunction(n *ast.Call, fnTy Type) Type {
	c.checkArgs(n.Args)
	if label, ok := c.bareVariantCallee(n.Func, fnTy); ok {
		c.report(noDataVariantError(n.Func, label, "parentheses"))
		return c.openVariantEnum(fnTy)
	}
	// A variant constructor's callee can carry its enum's type (an
	// embedded host-type payload, `Wrap.One([1])`); it is a function.
	if notFn := notCallable(fnTy); notFn != nil && !calleeIsVariantConstructor(c, n.Func) {
		c.report(errAt(n.Func, c.typef("`%s` is not a function", notFn)))
	}
	return nil
}

// notCallable is a callee's type when it is a data type no call can apply
// (`1()`, `""()`, a struct value called), or nil. A value of a type
// parameter or an interface type is not callable either: no bound makes a
// function of it. A callee with no type, or one still open, is left to
// whatever reported it.
func notCallable(t Type) Type {
	switch v := resolveTypeVar(t).(type) {
	case *PrimitiveType, *StructType, *EnumType, *TupleType, *ListType, *MapType, *AnonStructType,
		*TypeParam_, *InterfaceType:
		return v
	case *DistinctType:
		if _, isFn := v.Inner.(*FuncType); !isFn {
			return v
		}
	}
	return nil
}

func (c *checker) implMethodFuncType(impl ast.ImplMethodDecl) *FuncType {
	if c == nil || c.fa == nil || impl == nil {
		return nil
	}
	if fn, ok := impl.(*ast.FuncDef); ok && c.fa.Program().ImplIndex != nil {
		if ft, ok := c.fa.Program().ImplIndex.ImplFuncTypes[fn].(*FuncType); ok {
			return ft
		}
	}
	pos := Pos{Line: impl.LineNum(), Col: implColumn(impl)}
	if sym := c.fa.Definitions[pos]; sym != nil {
		if ft, ok := sym.Type.(*FuncType); ok {
			return ft
		}
	}
	if recv := implReceiverForLookup(c.fa, impl); recv != "" && implName(impl) != "" {
		if sym := c.fa.LookupVisibleTypeMethod(recv, implName(impl)); sym != nil {
			if ft, ok := sym.Type.(*FuncType); ok {
				return ft
			}
		}
		if c.fa.Program().ImplIndex != nil {
			if sym := c.fa.Program().ImplIndex.TypeMethods[recv][implName(impl)]; sym != nil {
				if ft, ok := sym.Type.(*FuncType); ok {
					return ft
				}
			}
		}
	}
	return nil
}

func implColumn(impl ast.ImplMethodDecl) int {
	switch v := impl.(type) {
	case *ast.FuncDef:
		return v.Col
	case *ast.ExternFunc:
		return v.Col
	default:
		return 0
	}
}

func implName(impl ast.ImplMethodDecl) string {
	switch v := impl.(type) {
	case *ast.FuncDef:
		return v.Name
	case *ast.ExternFunc:
		return v.Name
	default:
		return ""
	}
}

func implReceiverForLookup(fa *FileAnalysis, impl ast.ImplMethodDecl) string {
	switch v := impl.(type) {
	case *ast.FuncDef:
		if fa != nil && fa.Program().ImplIndex != nil {
			if r := fa.Program().ImplIndex.ReceiverOf(v); r != "" {
				return r
			}
		}
		if fa != nil && fa.Program().ImplBlockReceiver != nil {
			if r := fa.Program().ImplBlockReceiver[v]; r != "" {
				return r
			}
		}
		return funcDefReceiverBaseName(v)
	case *ast.ExternFunc:
		if fa != nil && fa.ImplBlockReceiverExtern != nil {
			return fa.ImplBlockReceiverExtern[v]
		}
		if len(v.Params) > 0 && v.Params[0].TypeAnnotation != nil {
			return TypeExprBaseName(v.Params[0].TypeAnnotation)
		}
	}
	return ""
}

func isTypeConstructorCallee(n ast.Node) bool {
	switch n.(type) {
	case *ast.TypeIdent, *ast.FieldAccess:
		return true
	default:
		return false
	}
}

func (c *checker) checkOperatorInterfaceCall(n *ast.Call, callee, expected Type) (Type, bool) {
	if len(n.Args) != 2 {
		return nil, false
	}
	opIface, ok := c.operatorInterfaceForCall(n.Func)
	if !ok {
		return nil, false
	}
	c.recordPositional(n, false)
	implementor, failed := c.operatorImplementor(n, callee)
	if failed {
		c.checkArgs(n.Args)
		return nil, true
	}
	// A partial (`&Int.add(7, &1)`): each open operand takes the expected
	// function's parameter of its number, and the call is a function of its
	// open operands whose result is the impl's.
	var open [2]*ast.Placeholder
	for i, arg := range n.Args {
		if ph, isOpen := arg.(*ast.Placeholder); isOpen {
			open[i] = ph
		}
	}
	// The operands are the operator's (checkLiteralOperands): a type
	// argument names the left one's type, `Add.add<Float>(1, 2)`, and a
	// right one written with literals alone takes the left one's,
	// `Divide.divide(n, 4)`, or the type argument's when the left one is
	// open, `&Add.add<Float>(&1, 2)`.
	var left Type
	if implementor != nil && open[0] == nil {
		left = c.checkNodeExpecting(n.Args[0], implementor)
	} else {
		left = c.checkNode(n.Args[0])
	}
	leftType := left
	if open[0] != nil {
		leftType = implementor
	}
	right := c.checkOperatorCallRight(opIface.Op, n.Args[1], leftType)
	if open[0] != nil || open[1] != nil {
		expectedFn, _ := resolveTypeVar(expected).(*FuncType)
		expected = nil
		if expectedFn != nil && concreteOperand(expectedFn.Return) != nil {
			expected = expectedFn.Return
		}
		ty, handled := c.checkPartialOperatorCall(n, opIface, open, [2]Type{left, right}, expectedFn, expected, implementor)
		return ty, handled
	}
	if left == nil || right == nil {
		return nil, true
	}
	return c.finishOperatorInterfaceCall(n, opIface, left, right, expected, implementor)
}

// checkOperatorCallRight checks the right operand of an operator
// interface's function called by name, as the operator checks its right
// operand when it is written with literals alone (checkLiteralOperands).
func (c *checker) checkOperatorCallRight(op string, right ast.Node, left Type) Type {
	if literalArithmetic(right) {
		return c.checkOperatorLiteral(op, right, left, true)
	}
	return c.checkNode(right)
}

// operatorImplementor binds the explicit type arguments of a call of an
// operator interface's function (bindTypeArgs; callee is the function the
// call reaches) and is the implementor they name through the interface
// (`Add.add<Float>(a, b)`): the type the left operand must be, as an
// argument in a `self` position must be the implementor any interface
// function's type argument names. It is nil when the call names none.
// failed reports type arguments bindTypeArgs refused, and reported: the
// call then has no type.
func (c *checker) operatorImplementor(n *ast.Call, callee Type) (implementor Type, failed bool) {
	ft, isFn := callee.(*FuncType)
	if !isFn || n.TypeArgs == nil {
		return nil, false
	}
	subs := map[*TypeParam_]Type{}
	if c.bindTypeArgs(n, ft, subs) {
		return nil, true
	}
	if it := c.throughInterface(n); it != nil {
		return subs[it.SelfParam], false
	}
	return nil, false
}

// checkPipedOperatorInterfaceCall types the stage `a |> Divide.divide(b)`
// as checkOperatorInterfaceCall types `Divide.divide(a, b)`: the impl is
// selected from both operands, and its result is the stage's. Without it
// the interface's Out would stay open, since only the impl fixes it.
func (c *checker) checkPipedOperatorInterfaceCall(stage *ast.Call, callee Type, piped ast.Node, left, expected Type) (Type, bool) {
	if len(stage.Args) != 1 || left == nil {
		return nil, false
	}
	switch stage.Args[0].(type) {
	case *ast.Placeholder, *ast.NamedArg:
		return nil, false
	}
	opIface, ok := c.operatorInterfaceForCall(stage.Func)
	if !ok {
		return nil, false
	}
	c.recordPositional(stage, true)
	implementor, failed := c.operatorImplementor(stage, callee)
	if failed {
		c.checkArgs(stage.Args)
		return nil, true
	}
	right := c.checkOperatorCallRight(opIface.Op, stage.Args[0], left)
	if right == nil {
		return nil, true
	}
	full := *stage
	full.Args = []ast.Node{piped, stage.Args[0]}
	return c.finishOperatorInterfaceCall(&full, opIface, left, right, expected, implementor)
}

// concreteOperand is t when it names a type with no open variable or type
// parameter in it, else nil.
func concreteOperand(t Type) Type {
	t = resolveTypeVar(t)
	if t == nil || isUnresolvedVar(t) || containsTypeVar(t) || ContainsTypeParam(t) {
		return nil
	}
	return t
}

// checkPartialOperatorCall types `&Int.add(7, &1)` and its siblings: an
// open operand's type is the expected function's parameter of its number,
// else, for an open right operand, the right operand of the one impl the
// left operand's type has. The result is a function of the open operands,
// in the order of their numbers.
func (c *checker) checkPartialOperatorCall(n *ast.Call, opIface operatorInterface, open [2]*ast.Placeholder, written [2]Type, expectedFn *FuncType, expected, implementor Type) (Type, bool) {
	operand := func(i int) Type {
		if open[i] == nil {
			return written[i]
		}
		if i == 0 && implementor != nil {
			// `&Add.add<Float>(&1, 2.0)`: the type argument names it.
			return implementor
		}
		if expectedFn != nil && open[i].N >= 1 && open[i].N <= len(expectedFn.Params) {
			return concreteOperand(expectedFn.Params[open[i].N-1])
		}
		if i == 0 && expectedFn == nil {
			// `&Int.divide(&1, nz)`: the left operand of a type's operator
			// function is that type.
			if fa, ok := n.Func.(*ast.FieldAccess); ok {
				if ref, ok := typeNameRefOf(fa.Object); ok {
					if what, ty, ok := c.namedType(ref); ok && what == "type" {
						return concreteOperand(ty)
					}
				}
			}
		}
		return nil
	}
	left, right := operand(0), operand(1)
	if left == nil {
		if expectedFn == nil {
			c.reportUninferredOperand(n, opIface, open[0], nil, nil)
		}
		return nil, true
	}
	if right == nil && open[1] != nil {
		var cands []implCandidate
		if concreteTypeName(resolveTypeVar(left)) != "" {
			for _, cand := range c.implCandidates(resolveTypeVar(left), opIface.Interface, OriginUnresolved) {
				if len(cand.args) == 2 {
					cands = append(cands, cand)
				}
			}
		}
		if len(cands) != 1 {
			if expectedFn == nil {
				c.reportUninferredOperand(n, opIface, open[1], left, cands)
			}
			return nil, true
		}
		right = cands[0].args[0]
	}
	if right == nil {
		return nil, true
	}
	result, _ := c.finishOperatorInterfaceCall(n, opIface, left, right, expected, implementor)
	if result == nil {
		return nil, true
	}
	c.recordPartialOperatorCallType(n, &FuncType{Params: []Type{left, right}, Return: result})
	var params []Type
	switch {
	case open[0] != nil && open[1] != nil && open[1].N < open[0].N:
		params = []Type{right, left}
	case open[0] != nil && open[1] != nil:
		params = []Type{left, right}
	case open[0] != nil:
		params = []Type{left}
	default:
		params = []Type{right}
	}
	return &FuncType{Params: params, Return: result}, true
}

// recordPartialOperatorCallType records the signature of the impl a
// partial operator call selected, `(Int, NonZeroInt) -> Int` for
// `&Int.divide(12, &1)` over a NonZeroInt, as the call type of its function
// reference. The reference's own type names one impl's signature, whichever
// the call selected, so without it a partial over a type with several impls
// of the operator could take the parameters of the wrong one.
func (c *checker) recordPartialOperatorCallType(n *ast.Call, ft *FuncType) {
	var pos Pos
	switch f := n.Func.(type) {
	case *ast.FieldAccess:
		if f.Field == nil {
			return
		}
		pos = Pos{Line: f.Field.Line, Col: f.Field.Col}
	case *ast.Ident:
		pos = Pos{Line: f.Line, Col: f.Col}
	default:
		return
	}
	existing := c.fa.References[pos]
	if existing == nil {
		return
	}
	proxy := *existing
	proxy.CallType = ft
	c.fa.References[pos] = &proxy
}

// finishOperatorInterfaceCall selects the impl of an operator function's
// call `Type.add(a, b)` from its operands' types and answers its result.
// implementor is the type the call's type argument names
// (operatorImplementor), or nil: the left operand must be it.
func (c *checker) finishOperatorInterfaceCall(n *ast.Call, opIface operatorInterface, left, right, expected, implementor Type) (Type, bool) {
	// An operand of a subtype is its base's value, as at the operator
	// itself (subtype.go).
	left, right = SubtypeBase(left), SubtypeBase(right)
	if implementor != nil && c.unify(implementor, left, nil) != nil && !TypesEqual(implementor, left) {
		at := operandPos(n.Args[0], n.Line, n.Col)
		c.report(TypeError{Line: at.Line, Col: at.Col, Message: c.typef("argument 1: expected %s, got %s", implementor, left)}.
			WithHint(c.mismatchHint(implementor, left)))
		return nil, true
	}
	rhsExpected, result, matched, ambiguous, _ := c.selectOperatorImpl(opIface, left, right, expected)
	if tp, isParam := resolveTypeVar(left).(*TypeParam_); isParam {
		// A type parameter's impl is the one its bound names, as at the
		// operator itself (checkOperatorInterface).
		bound := operatorBound(tp, opIface)
		if bound == nil {
			at := operandPos(n, n.Line, n.Col)
			c.addError(at.Line, at.Col, fmt.Sprintf(
				"type parameter %s cannot use `%s` without %s %s bound", tp, operatorCallName(n.Func), ArticleFor(opIface.Interface), opIface.Interface))
			return nil, true
		}
		rhsExpected, result, matched = bound.TypeArgs[0], bound.TypeArgs[1], true
	}
	if len(ambiguous) > 0 {
		at := operandPos(n, n.Line, n.Col)
		c.reportAmbiguousOperator(at.Line, at.Col, opIface, left, ambiguous)
		return nil, true
	}
	if !matched {
		if rhsExpected != nil {
			// One impl for this receiver: argument 2 is what is wrong.
			at := operandPos(n.Args[1], n.Line, n.Col)
			c.report(TypeError{Line: at.Line, Col: at.Col, Message: c.typef("argument 2: expected %s, got %s", rhsExpected, right)}.
				WithHint(c.setAddHint(n.Func, rhsExpected, right)).WithHint(c.mismatchHint(rhsExpected, right)))
			return result, true
		}
		at := operandPos(n, n.Line, n.Col)
		joined := opIface.Op
		if joined == "" {
			joined = "and"
		}
		c.addError(at.Line, at.Col, c.typef(
			"no matching %s impl for %s %s %s", opIface.Interface, left, joined, right))
		return nil, true
	}
	if subtypeOperandFits(rhsExpected, right) {
		c.checkSubtypeOperand(n.Args[1], operatorCallName(n.Func), rhsExpected)
	} else if err := c.unify(rhsExpected, right, nil); err != nil && !TypesEqual(rhsExpected, right) {
		at := operandPos(n.Args[1], n.Line, n.Col)
		c.report(TypeError{Line: at.Line, Col: at.Col, Message: c.typef("argument 2: expected %s, got %s", rhsExpected, right)}.
			WithHint(c.setAddHint(n.Func, rhsExpected, right)).WithHint(c.mismatchHint(rhsExpected, right)))
	}
	// Each literal operand says which parameter it fills, as any call's
	// argument does.
	c.registerArgSlotHint(n.Args[0], n.Func, 0, left)
	c.registerArgSlotHint(n.Args[1], n.Func, 1, rhsExpected)
	if name := interfaceImplName(resolveTypeVar(left)); name != "" {
		rec := c.callSiteOf(n, n.Line, n.Col)
		c.fa.RecordManifest(name, opIface.Interface, rec)
		c.recordImplReceiverBoundConformances(left, opIface.Interface, rec)
	}
	if fa, ok := n.Func.(*ast.FieldAccess); ok {
		c.attachDispatchImplForInterfaceKey(fa, opIface.Interface, fmt.Sprintf("%s<%s, %s>", opIface.Interface, rhsExpected, result), left)
	} else if ident, ok := n.Func.(*ast.Ident); ok {
		c.attachBareDispatchImplForInterfaceKey(ident, opIface.Interface, fmt.Sprintf("%s<%s, %s>", opIface.Interface, rhsExpected, result), left)
	}
	// The selected impl's signature at these operands is the call's
	// instance, whether or not a single impl function was named above (a
	// generic impl, `Add<Set<T>, Set<T>> for Set<T>`, is keyed by its
	// written arguments, not the operands').
	if l, r, res := resolveTypeVar(left), resolveTypeVar(rhsExpected), resolveTypeVar(result); l != nil && r != nil && res != nil {
		c.recordPartialOperatorCallType(n, &FuncType{Params: []Type{l, r}, Return: res})
	}
	// The call is for its left operand's type, as the operator is
	// (operatorSubject): its classification answers it as interfaceUse
	// answers the operator (Callee.For, Callee.Form).
	if pos, named := calleeKey(n.Func); named {
		if sym := c.fa.References[pos]; sym != nil && resolveRef(sym).Kind == SymbolInterfaceMethod {
			c.recordCallSelf(pos, resolveTypeVar(left))
		}
	}
	return result, true
}

func (c *checker) operatorInterfaceForCall(fn ast.Node) (operatorInterface, bool) {
	switch f := fn.(type) {
	case *ast.FieldAccess:
		if f.Field == nil {
			return operatorInterface{}, false
		}
		opIface, ok := operatorInterfaceByMethod(f.Field.Name)
		if !ok {
			return operatorInterface{}, false
		}
		if iface, ok := interfaceObjectType(c, f.Object, nil); ok && iface.Name == opIface.Interface {
			return opIface, true
		}
		recvName := c.typeQualifierName(f.Object)
		if recvName == "" {
			return operatorInterface{}, false
		}
		// A user's `Money` with an inherent `add` is not std/money's
		// `impl Add for Money`: the providers are the receiver's own.
		origin := c.receiverOriginForReceiver(f.Object, recvName)
		// An operator's interface is a name the prelude reserves, which no
		// program declares twice, so its name is its identity.
		for _, provider := range c.interfacesDeclaringMethod(recvName, origin, opIface.Method) {
			if provider.Name == opIface.Interface {
				return opIface, true
			}
		}
		return operatorInterface{}, false
	case *ast.Ident:
		opIface, ok := operatorInterfaceByMethod(f.Name)
		if !ok {
			return operatorInterface{}, false
		}
		if iface := c.bareNameDispatchInterface(f); iface != "" {
			if iface == opIface.Interface {
				return opIface, true
			}
			return operatorInterface{}, false
		}
		if c.selfTypeName != "" {
			for _, provider := range c.interfacesDeclaringMethod(c.selfTypeName, OriginUnresolved, f.Name) {
				if provider.Name == opIface.Interface {
					return opIface, true
				}
			}
		}
		return operatorInterface{}, false
	default:
		return operatorInterface{}, false
	}
}

func operatorInterfaceByMethod(method string) (operatorInterface, bool) {
	for _, iface := range operatorInterfaces {
		if iface.Method == method {
			return iface, true
		}
	}
	return operatorInterface{}, false
}

// ArticleFor is "a" or "an" before the type name name, by how the name is
// read aloud: an Email, an Int, a UserId, a Unit, a Uuid, a Euro.
func ArticleFor(name string) string {
	if name == "" {
		return "a"
	}
	// A `U` read as "you", and a `Eu`, take "a": a Unit, a Uuid, a Url, a
	// User, a Utf8, a Euro.
	for _, you := range []string{"Uni", "Uu", "Ur", "Us", "Ut", "Eu"} {
		if strings.HasPrefix(name, you) {
			return "a"
		}
	}
	switch name[0] {
	case 'A', 'E', 'I', 'O', 'U':
		return "an"
	default:
		return "a"
	}
}

func (c *checker) typeQualifierName(n ast.Node) string {
	switch o := n.(type) {
	case *ast.TypeIdent:
		return o.Name
	case *ast.FieldAccess:
		return c.namespaceQualifiedTypeName(o)
	default:
		return ""
	}
}

// StdTestingCheck is std/testing's `check`, whose call is the assertion
// judgment delivered as a value (checkTestingCheckCall).
var StdTestingCheck = StdFunc{Module: "std/testing", Name: "check"}

// isTestingCheckCall reports whether n calls std/testing's `check`, by the
// declaration its callee names (stdFuncNamed), however it is spelled:
// `testing.check(e)`, `t.check(e)` after `import std::testing as t`, and
// `check(e)` or `verify(e)` after `import std::testing.{check}` or
// `{check as verify}`. A project's own module named `testing` is not
// std's, and a local, parameter or pattern binding of that name shadows
// the import, so `testing.check(e)` over either calls that module's
// function or the value's field.
func (c *checker) isTestingCheckCall(n *ast.Call) bool {
	return c.fa.stdFuncNamed(n.Func) == StdTestingCheck
}

// testingCheckSubjectError is the report of a subject std/testing's
// `check` cannot judge, at a call (checkTestingCheckCall) and at a
// reference instantiated at the subject's type (instantiateFuncRef).
func testingCheckSubjectError(ty Type) string {
	return fmt.Sprintf("testing.check expects Bool, Result, Option, or Assertable, got %s", ty)
}

// checkTestingCheckCall checks a call of std/testing's `check`
// (isTestingCheckCall), or the stage `e |> testing.check()` (head), whose
// piped value is its argument.
func (c *checker) checkTestingCheckCall(n *ast.Call, head *pipedHead) Type {
	c.recordPositional(n, head != nil)
	line, col, span := testingCheckKeywordPos(n)
	shift, counting := 0, ""
	if head != nil {
		shift, counting = 1, " (counting the piped value)"
	}
	if len(n.TypeArgs) > 0 {
		// The check takes its subject's type: there is no instance to name.
		written := elabCalleeText(ungroupExpr(n.Func))
		c.report(errAt(n.TypeArgs[0], fmt.Sprintf("`%s` takes no type arguments: write `%s(subject)`", written, written)))
		return c.resultType(TypeUnit, c.assertionFailureType())
	}
	if got := len(n.Args) + shift; got != 1 {
		c.report(arityError(n, n.Args, 1, shift, fmt.Sprintf("testing.check expects 1 argument, got %d%s", got, counting)))
		return c.resultType(TypeUnit, c.assertionFailureType())
	}
	var inputTy Type
	if head != nil {
		inputTy = head.ty
	} else if _, ok := n.Args[0].(*ast.NamedArg); ok {
		c.report(errAt(n.Args[0], "testing.check expects a positional argument"))
		return c.resultType(TypeUnit, c.assertionFailureType())
	} else {
		inputTy = c.checkNode(n.Args[0])
	}
	successTy, ok := c.assertionSuccessType(inputTy, false, line, col)
	if !ok {
		c.addError(n.Line, n.Col, testingCheckSubjectError(inputTy))
	}
	resultTy := c.resultType(successTy, c.assertionFailureType())
	c.registerAssertionHoverAt(line, col, n, "check", inputTy, successTy, resultTy)
	if sym := c.fa.References[Pos{Line: line, Col: col}]; sym != nil {
		// The hover covers the name as written: `verify` after `import
		// std::testing.{check as verify}`.
		sym.Span = span
	}
	return resultTy
}

// testingCheckKeywordPos is where a call of std/testing's `check` names
// it, and the name's length as written: the field of `testing.check`, or
// the name a selective import binds.
func testingCheckKeywordPos(n *ast.Call) (line, col, span int) {
	switch f := ungroupExpr(n.Func).(type) {
	case *ast.FieldAccess:
		if f.Field != nil {
			return f.Field.Line, f.Field.Col, len(f.Field.Name)
		}
	case *ast.Ident:
		return f.Line, f.Col, len(f.Name)
	}
	return n.Line, n.Col, len("check")
}

// callDefParamHasDefault returns a parallel-to-Params bool slice telling
// whether each slot of the function being called has a default value.
// Returns nil for callees we can't resolve to a FuncDef/ExternFunc.
func (c *checker) callDefParamHasDefault(funcNode ast.Node) []bool {
	params := c.calleeParams(funcNode)
	if params == nil {
		return nil
	}
	out := make([]bool, len(params))
	for i, p := range params {
		out[i] = p.Default != nil
	}
	return out
}

// checkRequiredSlotsFilled reports the first parameter without a default that
// a call leaves empty. The argument count alone cannot see it: for
// `fn middle(a: Int, b: Int = 10, c: Int)`, `middle(1, 2)` has as many
// arguments as required parameters, but positional arguments fill slots in
// order, so 2 lands in `b` and `c` gets nothing. slots is the positional
// routing (positionalSlots); pipedSlot is the slot a pipe fills, or -1.
func (c *checker) checkRequiredSlotsFilled(call *ast.Call, args []ast.Node, slots []int, pipedSlot int, params []Type) {
	m, ok := c.firstMissingParam(call, args, slots, pipedSlot, params)
	if !ok {
		return
	}
	msg := "missing argument for parameter '" + m.name + "'"
	if !m.named {
		msg = "missing " + m.what
	}
	if m.skipped != "" {
		msg += fmt.Sprintf("; positional arguments fill parameters in order and cannot skip "+
			"the defaulted '%s', so pass this one by name (%s: ...)", m.skipped, m.name)
	}
	c.report(errAt(call, msg))
}

// missingParam is the first parameter without a default that a call
// leaves empty (firstMissingParam).
type missingParam struct {
	// name is the parameter's name, and named whether it has one to quote.
	name  string
	named bool
	// what names it in a message: 'name', or for a pattern or type-only
	// parameter, which has no name, its position and the signature's text.
	what string
	// skipped is the defaulted parameter before it that a positional
	// argument filled, so the missing one could only have come by name, or
	// "".
	skipped string
}

// firstMissingParam is the first parameter without a default that call
// leaves empty, by the routing slots (positionalSlots) and the slot a pipe
// fills, pipedSlot, or -1. ok is false when every such parameter has a
// value, or when the callee's parameters are not known by name.
func (c *checker) firstMissingParam(call *ast.Call, args []ast.Node, slots []int, pipedSlot int, params []Type) (missingParam, bool) {
	nParams := len(params)
	names := c.callDefParams(call.Func)
	defaults := c.callDefParamHasDefault(call.Func)
	if nParams == 0 || len(names) != nParams || len(defaults) != nParams {
		return missingParam{}, false
	}
	filled, positional := filledSlots(args, slots, pipedSlot, params, names)
	seed := c.statelessLoopSlot(call)
	for j := 0; j < nParams; j++ {
		if filled[j] || defaults[j] || j == seed {
			continue
		}
		decls := c.calleeParams(call.Func)
		if len(decls) != nParams {
			decls = nil
		}
		m := missingParam{name: names[j], named: decls == nil || paramNamed(decls[j])}
		m.what = "'" + m.name + "'"
		if !m.named {
			m.what = fmt.Sprintf("argument %d, `%s`", j+1, paramWritten(decls[j]))
			return m, true
		}
		for k := 0; k < j; k++ {
			if defaults[k] && positional[k] {
				m.skipped = names[k]
				break
			}
		}
		return m, true
	}
	return missingParam{}, false
}

// tooFewSuffix is what an argument-count message adds when call passes
// fewer than minArgs arguments: the first parameter it leaves empty, as
// in "expected 1 to 2 arguments, got 0: missing 'owner'". It is "" when
// the call passes too many, or its callee's parameters are not known by
// name.
func (c *checker) tooFewSuffix(call *ast.Call, minArgs int, params []Type) string {
	if len(call.Args) >= minArgs {
		return ""
	}
	slots := positionalSlots(call.Args, 0, c.callDefParams(call.Func), params)
	if m, ok := c.firstMissingParam(call, call.Args, slots, -1, params); ok {
		return ": missing " + m.what
	}
	return ""
}

// filledSlots is which of a call's parameter slots its arguments fill, and
// which of those a positional argument fills: each named argument's
// parameter, each positional argument's slot (slots, the routing
// positionalSlots made), and pipedSlot, the slot a pipe fills, or -1.
func filledSlots(args []ast.Node, slots []int, pipedSlot int, params []Type, names []string) (filled, positional []bool) {
	nParams := len(params)
	filled = make([]bool, nParams)
	positional = make([]bool, nParams)
	if pipedSlot >= 0 && pipedSlot < nParams {
		filled[pipedSlot] = true
	}
	for i, arg := range args {
		if na, ok := arg.(*ast.NamedArg); ok {
			if j := namedArgSlot(na.Name, names); j >= 0 && j < nParams {
				filled[j] = true
			}
			continue
		}
		if i >= len(slots) {
			continue
		}
		if slot := slots[i]; slot >= 0 && slot < nParams {
			filled[slot] = true
			positional[slot] = true
		}
	}
	return filled, positional
}

// positionalNamedConflicts reports each named argument whose parameter a
// positional argument already fills: `sum(1, a: 2)`, where the 1 was written
// before any named argument and so means slot 0, or an earlier named
// argument already fills: `sum(a: 1, a: 2)`, reported at the second. Such a
// call gives one parameter two values, so it is rejected here.
// slots is the positional routing (positionalSlots, -1 for a named
// argument) and offset the slots filled
// ahead of args, a piped value's.
func positionalNamedConflicts(args []ast.Node, slots []int, paramNames []string, offset int) []*ast.NamedArg {
	filled := map[int]bool{}
	for i := 0; i < offset; i++ {
		filled[i] = true
	}
	for i, arg := range args {
		if _, isNamed := arg.(*ast.NamedArg); isNamed || i >= len(slots) || slots[i] < 0 {
			continue
		}
		filled[slots[i]] = true
	}
	var out []*ast.NamedArg
	for _, arg := range args {
		na, isNamed := arg.(*ast.NamedArg)
		if !isNamed {
			continue
		}
		for j, pn := range paramNames {
			if pn == na.Name {
				if filled[j] {
					out = append(out, na)
				}
				// A second `a:` in one call conflicts with the first.
				filled[j] = true
				break
			}
		}
	}
	return out
}

// routesAsTrailingFunc extends trailing-lambda routing to a function passed
// by name. `Iter.map(xs, fn n -> n * 2)` and `Iter.map(xs, double)` mean the same
// thing, so routing that depends on which one you wrote is a rule about
// syntax where the reader expects a rule about arguments.
//
// A bare name is not self-evidently a function the way `fn n -> ...` is, and
// inferring its type here would be circular for the lambda case. The
// parameter shapes settle it instead: route only when the last parameter
// takes a function and the slot the name would otherwise fill does not.
// Where both take functions, there is a real choice between them, and
// left-to-right order is the one the call already states.
//
// The runtime applies the same rule in resolveArgs. The two must agree —
// when they disagree, the analyzer checks the argument against one
// parameter and the call passes it to another.
func routesAsTrailingFunc(arg ast.Node, params []Type, currentSlot int) bool {
	if _, ok := ungroupedArg(arg).(*ast.Ident); !ok {
		return false
	}
	if len(params) == 0 {
		return false
	}
	if _, ok := params[len(params)-1].(*FuncType); !ok {
		return false
	}
	if currentSlot < 0 || currentSlot >= len(params) {
		return false
	}
	_, currentTakesFunc := params[currentSlot].(*FuncType)
	return !currentTakesFunc
}

// ungroupedArg is a call argument without the parentheses around it.
// Routing goes by what an argument is, so `(double)` and `(fn n -> n * 2)`
// route as `double` and `fn n -> n * 2` do, and `nomi fmt` dropping the
// parentheses does not move the argument to another parameter.
func ungroupedArg(n ast.Node) ast.Node {
	for {
		g, ok := n.(*ast.GroupedExpr)
		if !ok || g.Expr == nil {
			return n
		}
		n = g.Expr
	}
}

// isLambdaArg reports whether a call-site arg is a lambda. A field accessor
// `.name` and a capture (`&(&1 * 2)`, `&String.length(&1)`) are functions
// written in place, and route as a lambda does (`Iter.sort_by(users,
// .name)`). A block is no function: it is a value like any expression, so
// `f({ x })` fills the slot it is written in.
func isLambdaArg(n ast.Node) bool {
	switch ungroupedArg(n).(type) {
	case *ast.Lambda, *ast.FieldAccessor, *ast.Capture:
		return true
	}
	return false
}

// markCallHoles records each open argument (`&1`) of call, positional or
// named (`port: &1`): a partial capture's parameter (`&connect("h", port:
// &1)`). Every path that checks the arguments may then visit the `&1`
// without knowing it is one.
func (c *checker) markCallHoles(call *ast.Call) {
	for _, arg := range call.Args {
		if na, ok := arg.(*ast.NamedArg); ok {
			arg = na.Value
		}
		if ph, ok := arg.(*ast.Placeholder); ok {
			if c.callHoles == nil {
				c.callHoles = map[*ast.Placeholder]bool{}
			}
			c.callHoles[ph] = true
			c.fa.recordPlaceholder(ph.Line, ph.Col, ph.N)
		}
	}
}

// placeholderValueMsg is the error for an open argument no call claimed,
// and placeholderValueHint says where `&N` forms a function.
const (
	placeholderValueMsg  = "this `&N` has no call to leave an argument of"
	placeholderValueHint = "`&N` is the parameter of the capture around it, as in `&Int.max(&1, 0)`"
)

// callHasPlaceholder reports whether any call-site arg is an open `&N`
// argument of a partial capture, either positionally or as a named-arg
// value (`port: &1`).
func callHasPlaceholder(args []ast.Node) bool {
	for _, arg := range args {
		switch a := arg.(type) {
		case *ast.Placeholder:
			return true
		case *ast.NamedArg:
			if _, ok := a.Value.(*ast.Placeholder); ok {
				return true
			}
		}
	}
	return false
}

// callDefParams returns the param-name list of the function being called via
// funcNode, by following the funcNode's reference symbol back to its
// declaration. Returns nil for callees we can't resolve to a known
// param-bearing definition (FuncDef, ExternFunc, or a binding to a Lambda).
func (c *checker) callDefParams(funcNode ast.Node) []string {
	params := c.calleeParams(funcNode)
	if params == nil {
		return nil
	}
	out := make([]string, len(params))
	for i, p := range params {
		out[i] = p.Name
	}
	return out
}

// argMatchesParam reports whether argTy is acceptable where paramTy is expected.
// For interface-typed params it consults the impl registry so concrete
// implementers are accepted (e.g. List<Int> where Iter<Int> is expected).
// site is the demand site a recording an interface-typed param triggers
// is made with (recordBoundConformance): an argument's is argSite's, so
// the manifest keeps the parameter and the function it fills.
func (c *checker) argMatchesParam(argTy, paramTy Type, site Recording) bool {
	if TypeAssignable(paramTy, argTy) {
		return true
	}
	if dt := subtypeOf(argTy); dt != nil && dt.Inner != nil {
		// A subtype's value is its parent's (subtype.go), and a
		// generic one's type arguments convert as its parents' do
		// (`NonEmptyList<Circle>` to `NonEmptyList<Shape>`, below).
		if c.argMatchesParam(DistinctInner(dt), paramTy, site) {
			return true
		}
		if len(dt.TypeArgs) == 0 {
			return false
		}
	}
	// A function value enters a function-typed position when its type is
	// assignable to the position's: contravariant parameters, covariant result
	// (UnifyInto).
	if _, isFunc := resolveTypeVar(paramTy).(*FuncType); isFunc {
		if _, isFunc := resolveTypeVar(argTy).(*FuncType); isFunc {
			return c.unifyInto(paramTy, argTy, nil) == nil
		}
	}
	// Anonymous records admit each field at its declared type, including
	// interface fields whose values are concrete implementations.
	if expected, ok := paramTy.(*AnonStructType); ok {
		actual, ok := argTy.(*AnonStructType)
		if !ok || len(actual.Fields) != len(expected.Fields) {
			return false
		}
		for _, field := range expected.Fields {
			value, found := scopedField(actual, field.Name)
			if !found || !c.argMatchesParam(value.Type, field.Type, site) {
				return false
			}
		}
		return true
	}
	// A tuple admits each element as a parameter of the element's type
	// would: `("/", home)` enters `(Route, (Request) -> ToResponse)`
	// when `home` returns a type that implements ToResponse.
	if expected, ok := resolveTypeVar(paramTy).(*TupleType); ok {
		actual, ok := resolveTypeVar(argTy).(*TupleType)
		if !ok || len(actual.Elems) != len(expected.Elems) {
			return false
		}
		for i, elem := range expected.Elems {
			if !c.argMatchesParam(actual.Elems[i], elem, site) {
				return false
			}
		}
		return true
	}
	// A `Partial<T>` parameter (Struct.update, or a user function taking a
	// patch) accepts a deep partial of T. Struct.update is generic so it flows
	// through checkGenericCall; this branch handles a non-generic function with a
	// `Partial<ConcreteType>` parameter, keeping the built-in coherent wherever
	// it's written.
	if pt, ok := paramTy.(*PartialType); ok {
		return c.partialPatchOK(argTy, pt.Inner, site.Pos.Line, site.Pos.Col)
	}
	if iface, ok := paramTy.(*InterfaceType); ok {
		return c.ifaceParamAdmits(argTy, iface, site)
	}
	if conj, ok := paramTy.(*ConjunctionType); ok {
		// A conjunction admits what every member admits (spec §5
		// *Interface conjunctions*): a type implementing each, or a
		// conjunction holding each.
		if _, isIface := resolveTypeVar(argTy).(*InterfaceType); isIface {
			return false
		}
		for _, member := range conj.Members {
			if !c.ifaceParamAdmits(argTy, member, site) {
				return false
			}
		}
		return true
	}
	switch argTy.(type) {
	case *InterfaceType, *ConjunctionType:
		return c.unifyInto(paramTy, argTy, nil) == nil
	}
	// Bare-variant constructors like `None` start as `Option<T>` and get
	// instantiated to `Option<?α>` by checkIdent. At a monomorphic call site
	// (`option_value(None)` where the param is concrete `Option<Int>`), the
	// fresh TypeVar needs to bind through unification — otherwise TypesEqual
	// rejects the structural mismatch even though the types are compatible.
	// The parameter can hold one too: a partial application of a generic
	// function (`f = Iter.map(xs, _)`, `((Int) -> ?1) -> Iter<?1>`) leaves
	// the hole its argument fills.
	if containsTypeVar(argTy) || containsTypeVar(paramTy) {
		return c.unifyInto(paramTy, argTy, nil) == nil
	}
	// A std collection converts where its type arguments do, as they are
	// (spec §5 *Covariant conversion*): a List<Int> enters a
	// List<Display> parameter.
	if convertibleArgs(resolveTypeVar(paramTy)) {
		return c.unifyInto(paramTy, argTy, nil) == nil
	}
	return false
}

// ifaceParamAdmits reports whether `argTy` is admissible where the interface
// type `iface` is expected, and records the (concrete, iface) conformance when
// it is. This is THE interface-impl admission rule: every position that expects
// an interface and accepts a concrete implementer must come through here, so
// there is one implementation of "does this type satisfy this interface at a
// value position" rather than one per syntactic form.
//
// Two callers today, deliberately:
//
//   - `argMatchesParam` — an interface-typed parameter at a call site, which is
//     also how a struct FIELD is checked in the constructor-call record forms
//     (`checkStructLitAgainstStruct` / `checkAnonStructTypeAgainstStruct`).
//   - `deepPartialMatches` — an interface-typed field inside a `Partial<T>`
//     patch, i.e. `Struct.update(cfg, {clock: FakeClock{...}})`. That position
//     was refused before this helper existed, because the deep-partial walk
//     tested each field with bare `Unify` and interface admission lives here
//     rather than in the unifier. See partial.go's header.
//
// The recording is the part a second copy of this rule would most plausibly
// drop: `recordBoundConformance` is what puts a (Type, Iface) pair in the
// impl manifest, and a reimplementation that
// returned the right verdict and skipped the recording would type check clean
// with a manifest entry missing.
//
// What that costs is NOT established. A mutant of exactly that shape — a
// hand-written `c.unify(iface, arg, nil) == nil` inside `deepPartialMatches`,
// no recording — left the manifest entry out (the guard in
// partial_iface_field_test.go catches it), and no run of
// tests/11-interfaces-and-impls/interface_field_update_test.nomi has
// been shown to fail under it. So the missing entry is unobserved, not shown
// to be harmless. Do not cite this comment as evidence that a dropped recording
// breaks dispatch — cite it as the reason to share the rule rather than to
// re-derive when each caller's manifest obligations are load-bearing.
//
// Callers pass the argument or patch position so the manifest keeps the
// demand site.
func (c *checker) ifaceParamAdmits(argTy Type, iface *InterfaceType, site Recording) bool {
	if c.defaultSelfConforms(argTy, iface) {
		return true
	}
	// Universal struct interface: a `Struct`-typed (existential) parameter
	// accepts any struct — named or anonymous — with no impl-registry entry
	// to unify against. Existential args (interface / type param / type var)
	// defer to true; a concrete non-struct is rejected.
	if iface.Name == "Struct" {
		switch resolveTypeVar(argTy).(type) {
		case *InterfaceType, *TypeParam_, *TypeVar:
			return true
		}
		return isStructShaped(argTy)
	}
	if isStdDistinct(iface) {
		switch resolveTypeVar(argTy).(type) {
		case *InterfaceType, *TypeParam_, *TypeVar:
			return true
		}
		return c.distinctSatisfies(argTy, iface)
	}
	if c.unify(iface, argTy, nil) != nil {
		if c.boundsMissOf(argTy, iface) == missByAnotherBound {
			// `show(m)` for a `Measure<Bare>` whose `impl Display` says
			// `where P: Unit2`: the demand names Bare's missing Unit2. An
			// `Option<Foo>` whose Foo has no Display is the argument's own
			// error, which names the whole value.
			c.recordBoundConformance(argTy, iface.Name, iface.Origin, site)
			return true
		}
		// A type with a part of no type is admitted, as a type of no type
		// is: the part's error is the one error (hasPartOfNoType).
		return hasPartOfNoType(argTy)
	}
	// Record (concrete, iface) when a concrete arg flows into an
	// interface param. Existential args (interface, type param, type
	// var) are skipped — concrete type isn't statically known.
	c.recordBoundConformance(argTy, iface.Name, iface.Origin, site)
	return true
}

// containsTypeVar walks a Type and reports whether any *TypeVar appears
// (after following Resolved chains). Used to decide when argMatchesParam
// should attempt unification rather than relying on TypesEqual.
func containsTypeVar(t Type) bool {
	return typeHolds(t, func(p Type) bool {
		switch tt := p.(type) {
		case *TypeVar:
			return tt.Resolved == nil
		case *DistinctType:
			// Beside its type arguments, a distinct type holds the type
			// it wraps.
			return containsTypeVar(tt.Inner)
		}
		return false
	})
}

// isSolvedParam reports whether a parameter type, after substituting the
// type params solved by earlier arguments, has become fully concrete (no
// unsolved type param and no inference var).
func isSolvedParam(substituted Type) bool {
	return substituted != nil && !ContainsTypeParam(substituted) && !containsTypeVar(substituted)
}

// argSatisfiesConcreteParam reports whether argTy is an acceptable argument for
// `concreteParam`, a parameter whose type var was solved by an earlier argument.
// It admits exactly the relations the runtime honors:
//   - structural / embeds / bool-variant / interface-impl compatibility (unify);
//   - a deep-partial patch against a `Partial<T>` parameter (Struct.update).
//
// Anything else — `g(1, "two")`, `Map.get(Map<Int, _>, "wrong")` — is rejected.
// `line`/`col` position any diagnostic the `Partial<T>` opacity gate emits;
// arg is the argument, which a dropped `Result`'s error spans.
func (c *checker) argSatisfiesConcreteParam(argTy, concreteParam Type, arg ast.Node, line, col int) bool {
	if TypeAssignable(concreteParam, argTy) {
		return true
	}
	if pt, ok := concreteParam.(*PartialType); ok {
		return c.partialPatchOK(argTy, pt.Inner, line, col)
	}
	// A callback parameter declared to return Unit — e.g. Iter.each's
	// `(T) -> ()` — discards the callback's return value, so a function
	// returning any type but a Result is acceptable (a side-effect
	// callback; dropsResult). Match the parameters but ignore the return
	// by unifying against a Unit-returning rewrite. A Result's error would
	// be lost, so that drop is the argument's error (droppedResultError).
	if pf, ok := concreteParam.(*FuncType); ok && isUnitLike(pf.Return) {
		if af, ok := argTy.(*FuncType); ok {
			rewritten := &FuncType{Params: af.Params, Return: TypeUnit, DefaultCount: af.DefaultCount}
			if c.unifyInto(concreteParam, rewritten, nil) != nil {
				return false
			}
			if droppedResultRefused(af.Return) {
				c.report(c.droppedResultError(af.Return, arg, line, col))
			}
			return true
		}
	}
	if _, _, down := embedsDowncast(concreteParam, argTy); down {
		return false
	}
	// A function value joins the function type an earlier argument solved
	// only when the two are the same, so it meets it as a join does. Any
	// other value flows into the parameter, where an interface never
	// narrows to a concrete type.
	if _, isFunc := resolveTypeVar(argTy).(*FuncType); isFunc {
		return c.unify(concreteParam, argTy, nil) == nil
	}
	return c.unifyInto(concreteParam, argTy, nil) == nil
}

// reportGenericArgMismatch applies the shared generic-call argument-check policy
// after a failed unify of `argTy` against `param` (the original, unsubstituted
// parameter) with bindings `subs`. When an earlier argument has solved param's
// type var (so the substituted param is concrete), it enforces this argument
// against that concrete type; otherwise it falls back to the permissive
// shape-only check. `argIndex` is 0-based. Shared by the direct-call
// (checkGenericCall) and pipe (checkPipe) paths so both reject the same
// multi-occurrence conflicts. callee is the called function as written,
// for a diagnostic that names it. pipe is the stage slot when arg is the
// value a pipe passes, nil otherwise: the error is then the stage's, placed
// on it. site is the argument's demand site (argSite).
func (c *checker) reportGenericArgMismatch(callee ast.Node, param, argTy Type, subs map[*TypeParam_]Type, arg ast.Node, label string, line, col int, pipe *pipeHead, site Recording) {
	expectedGot := func(want Type) TypeError {
		if pipe != nil {
			return c.pipeHeadMismatch(pipe, want, argTy)
		}
		return c.argMismatch(TypeError{Line: line, Col: col}, label, want, argTy).Spanning(arg)
	}
	if te, ok := c.callbackDowncast(callee, arg, Substitute(param, subs), argTy, label, line, col); ok {
		c.report(te)
		// The function's result still solves the callee's type arguments
		// (map's U), so the call's result is typed and the error is the only
		// one, not followed by "not determined" at a binding of it.
		if pf, isFunc := resolveTypeVar(param).(*FuncType); isFunc {
			if hf, isFunc := resolveTypeVar(argTy).(*FuncType); isFunc {
				_ = c.unifyInto(pf.Return, hf.Return, subs)
			}
		}
		return
	}
	if iface, ok := param.(*InterfaceType); ok {
		if !c.typeImplementsInterface(argTy, iface.Name, iface.Origin, site) {
			if c.boundsMissOf(argTy, iface) == missByAnotherBound {
				// `List<P>` has Contains only where P is Equatable: the
				// argument's demand, recorded with the call's, reaches P,
				// and the missing-impl report names P with its own help.
				// Saying List<P> lacks Contains too would be a second,
				// vaguer error for the one missing impl.
				return
			}
			if pipe != nil {
				c.report(c.pipeHeadNotImplemented(pipe, c.shownInterfaceFor(argTy, iface, false), argTy))
				return
			}
			// The help is a plain call's for the same argument (argMismatch's
			// callers): what the type, or the part its impl asks the
			// interface of, lacks.
			c.report(TypeError{Line: line, Col: col, Message: fmt.Sprintf(
				"%s: %s does not implement %s", label, argTy, c.shownInterfaceFor(argTy, iface, false))}.WithHint(c.mismatchHint(iface, argTy)))
			return
		}
	}
	substituted := Substitute(param, subs)
	// A parameter the earlier arguments made concrete, or that holds only
	// the enclosing function's own type parameters (rigid here), admits the
	// relations argSatisfiesConcreteParam names beyond unification: an
	// interface impl, a patch for a Partial<T>, any function for a
	// Unit-result callback (`Iter.each(xs, fn _x -> 5)` in a generic body).
	if substituted != nil && !c.containsForeignTypeParam(substituted) && !containsTypeVar(substituted) {
		if !c.argSatisfiesConcreteParam(argTy, substituted, arg, line, col) {
			hint := c.defaultedFuncValueHint(substituted, argTy, arg)
			if hint == "" {
				hint = c.functionJoinHint(param, substituted, argTy)
			}
			c.report(expectedGot(substituted).WithHint(hint).WithHint(c.routeCalleeHint(callee, substituted, argTy)).WithHint(c.wholeResultHint(substituted, argTy, arg)).WithHint(c.typedLiteralHint(substituted, argTy, arg)).WithHint(numberLiteralHint(substituted, argTy, arg)).WithHint(c.mismatchHint(substituted, argTy)))
		}
		return
	}
	// A patch for a Partial<T> whose T no argument has solved yet
	// (`Struct.update(updates: p, original: u)`, the patch named first) is
	// not judged here: what it may hold depends on the struct T becomes.
	if pt, ok := resolveTypeVar(substituted).(*PartialType); ok && (ContainsTypeParam(pt.Inner) || containsTypeVar(pt.Inner)) {
		return
	}
	// Every other failed unification is the argument's error: the parameter
	// still holds a type parameter, and no solution of it makes the argument
	// fit (`(Float, T)` given `(Int, String)`, `Set<T>` given Unit,
	// `Option<T>` given a function), so the call could never be lowered.
	c.report(expectedGot(substituted).WithHint(c.routeCalleeHint(callee, substituted, argTy)).WithHint(c.defaultedFuncValueHint(substituted, argTy, arg)).WithHint(c.typedLiteralHint(substituted, argTy, arg)).WithHint(numberLiteralHint(substituted, argTy, arg)).WithHint(c.mismatchHint(substituted, argTy)))
}

// functionJoinHint explains a rejected argument whose function type would be
// assignable to the one an earlier argument bound the type parameter to:
// `pick(c, float_str, shown)` with `fn pick<T>(c: Bool, a: T, b: T) -> T`. A type
// parameter holds one function type, and a second function joins it only when
// their types are the same.
func (c *checker) functionJoinHint(param, solved, argTy Type) string {
	tp, isParam := param.(*TypeParam_)
	if !isParam {
		return ""
	}
	if _, isFunc := resolveTypeVar(solved).(*FuncType); !isFunc {
		return ""
	}
	if _, isFunc := resolveTypeVar(argTy).(*FuncType); !isFunc || c.unifyInto(solved, argTy, nil) != nil {
		return ""
	}
	return c.typef("%s is already %s from an earlier argument, and a type parameter joins two function types only when they are the same; pass a lambda of that type instead", tp.Name_, solved)
}

// positionalArgLabel names the argument at 0-based call position i in a
// mismatch message; namedArgLabel names a named argument by its parameter.

func positionalArgLabel(i int) string { return fmt.Sprintf("argument %d", i+1) }

// ArgumentMismatchCode tags the error for a call's argument whose type its
// parameter does not take. Its arguments are the parameter's type and the
// argument's, as the message writes them.
const ArgumentMismatchCode = "argument-type-mismatch"

// argMismatch is e as the error that the argument label names has type got
// where its parameter takes a want.
func (c *checker) argMismatch(e TypeError, label string, want, got Type) TypeError {
	wantS, gotS := c.typePair(want, got)
	e.Message = fmt.Sprintf("%s: expected %s, got %s", label, wantS, gotS)
	return e.coded(ArgumentMismatchCode, wantS, gotS)
}

func namedArgLabel(name string) string { return "argument '" + name + "'" }

// reportUnknownNamedArg reports a named argument whose name is none of the
// callee's parameters. paramNames nil means the callee's names are not known.
// A function value with no declaration behind it (calleeIsNamelessValue) has
// none to know, so any name is reported; any other callee whose names are
// unknown reports nothing.
func (c *checker) reportUnknownNamedArg(na *ast.NamedArg, paramNames []string, funcNode ast.Node) {
	if paramNames == nil {
		if c.calleeIsNamelessValue(funcNode) {
			c.report(TypeError{Line: na.Line, Col: na.Col, Message: "no parameter named '" + na.Name + "'"}.
				WithHint("a function type's parameters have no names; pass the arguments by position"))
		}
		return
	}
	c.report(TypeError{Line: na.Line, Col: na.Col, Message: "no parameter named '" + na.Name + "'"}.WithHint(didYouMean(na.Name, paramNames)))
}

// calleeIsNamelessValue reports whether a call's callee is a function value
// whose type is a function type with no declaration behind it: a parameter,
// a struct field, a binding that holds neither a lambda nor a partial
// application (an alias `g = f` included), a `once` (whose value is computed
// in its own initializer, so a caller has no default suppliers for it), or
// any callee that is not a name, such as a call's result, a parenthesized
// name, or an `if` or `case` that picks a function. Such a value has no
// parameter names, so a named
// argument through it names nothing. A declared function, a lambda binding
// and a partial binding have names (calleeParams).
func (c *checker) calleeIsNamelessValue(funcNode ast.Node) bool {
	if c.calleeParams(funcNode) != nil {
		return false
	}
	switch fn := funcNode.(type) {
	case *ast.Ident, *ast.FieldAccess:
		sym, ok := c.callFuncSym(fn)
		if !ok {
			return false
		}
		switch sym.Kind {
		case SymbolParam, SymbolField, SymbolBinding, SymbolOnce:
			return true
		}
		return false
	case *ast.GroupedExpr:
		// `(fn x, y = 2 -> x + y)(1)` calls the literal, whose parameters are
		// in hand; any other parenthesized callee, a name included, is a
		// value (`(parse)("12")`).
		inner := fn.Expr
		for {
			g, ok := inner.(*ast.GroupedExpr)
			if !ok {
				break
			}
			inner = g.Expr
		}
		_, literal := inner.(*ast.Lambda)
		return !literal
	case *ast.Call, *ast.If, *ast.Case, *ast.Block, *ast.TryOp, *ast.Dbg, *ast.Unwrap:
		return true
	}
	return false
}

// namedArgSlot is the parameter slot a named argument names, or -1.
func namedArgSlot(name string, paramNames []string) int {
	for j, pn := range paramNames {
		if pn == name {
			return j
		}
	}
	return -1
}

// callArgsNeedExpectedType reports whether any argument has a part whose type
// only the call's expected type can supply: a dot-leading variant (`.Quit`,
// `.Guess(x)`), which resolves against the expected enum, or an empty list,
// vector, set or map literal, whose element type nothing in it fixes. Either
// may sit directly in the argument or inside a list, vector, set, tuple or map
// literal or a nested call's arguments (`[(.North, .Cave)]`, `Some(.North)`),
// or be the value of an `if` or `case` branch there.
// Those arguments cannot be checked against an un-instantiated type param, so
// the expected type has to be seeded into the substitution first. NamedArg
// wrappers are unwrapped. Lambda bodies and blocks are not searched: what
// they hold is typed by the lambda's own return or a binding.
func callArgsNeedExpectedType(args []ast.Node) bool {
	for _, a := range args {
		if needsExpectedType(a) {
			return true
		}
	}
	return false
}

// unitSeedsOnlyLambdas reports whether the expected type is Unit and the
// only arguments that want it are lambdas. A statement's Unit, or a Unit
// function's last expression, says nothing about a lambda's parameter types,
// which the other arguments fix: in a Unit function ending in
// `Iter.loop(5, fn n -> ...)`, the state is 5's Int, not Unit.
func unitSeedsOnlyLambdas(args []ast.Node, expected Type) bool {
	if !isUnitLike(expected) {
		return false
	}
	for _, a := range args {
		if !needsExpectedType(a) {
			continue
		}
		if _, lam := unwrapNamedArg(a).(*ast.Lambda); !lam {
			return false
		}
	}
	return true
}

func needsExpectedType(node ast.Node) bool {
	switch v := node.(type) {
	case *ast.DotVariant:
		return true
	case *ast.TypeIdent:
		// A constructor named as a value (`Ok`, `Err`): a type parameter
		// its argument does not fix is fixed only by the call's result,
		// `E` in `rs: List<Result<Int, String>> = Iter.map(xs, Ok) |> ...`.
		return true
	case *ast.FieldAccess:
		// `Result.Ok`, `Tree.Node`: the qualified spelling of the same.
		_, typeOwner := v.Object.(*ast.TypeIdent)
		return typeOwner && v.Field != nil && v.Field.Name != "" && v.Field.Name[0] >= 'A' && v.Field.Name[0] <= 'Z'
	case *ast.NamedArg:
		return needsExpectedType(v.Value)
	case *ast.GroupedExpr:
		return needsExpectedType(v.Expr)
	case *ast.Capture:
		// `&(&1 > 2)` takes its parameters' types from the function type
		// its position expects, as a lambda without annotations does; a
		// partial capture's callee may be generic.
		return true
	case *ast.Lambda:
		// A parameter with no annotation or default takes its type from
		// the function type the lambda is checked against; where only the
		// call's result fixes that type (`f: (Int) -> Int = ident(fn x -> x + 1)`),
		// the lambda has none without the seed.
		for _, p := range v.Params {
			if p.Destructure == nil && p.TypeAnnotation == nil && p.Default == nil {
				return true
			}
		}
		return false
	case *ast.Call:
		if _, ok := v.Func.(*ast.DotVariant); ok {
			return true
		}
		return callArgsNeedExpectedType(v.Args)
	case *ast.ListLit:
		// An unnamed bracket literal is the List, Vector or Set its
		// position expects, so it always needs that type. One naming a
		// std collection needs it for its elements only.
		if v.TypeName == nil {
			return true
		}
		return stdShapeHeadName(v.TypeName) && (len(v.Items) == 0 || callArgsNeedExpectedType(v.Items))
	case *ast.TupleLit:
		return callArgsNeedExpectedType(v.Items)
	case *ast.StructLit:
		// A brace literal builds the nominal struct its slot expects
		// (`Some({street: …, city: …})` under `Option<Address>`), and only
		// the call's expected type can say which. So does a dot-leading
		// struct variant (`Ok(.Square{side:})` under `Result<Shape, E>`),
		// as the call form `.Tagged(1)` does.
		if _, dot := v.TypeName.(*ast.DotVariantType); dot {
			return true
		}
		return v.TypeName == nil && v.Spread == nil
	case *ast.If:
		// An `if` or a `case` is its branches' value, so a branch's result
		// that needs the expected type needs it through the conditional
		// (`Some(if up { .Red } else { .Blue })`).
		return blockTailNeedsExpectedType(v.Then) || (v.Else != nil && needsExpectedType(v.Else))
	case *ast.Block:
		return blockTailNeedsExpectedType(v)
	case *ast.Case:
		for _, b := range v.Branches {
			if b.Body != nil && needsExpectedType(b.Body) {
				return true
			}
		}
	case *ast.MapLit:
		if v.TypeName != nil {
			return false
		}
		if len(v.Entries) == 0 {
			return true
		}
		for _, sp := range v.Spreads {
			if needsExpectedType(sp.Head) {
				return true
			}
		}
		for _, e := range v.Entries {
			if needsExpectedType(e.Key) || needsExpectedType(e.Value) {
				return true
			}
		}
	}
	return false
}

// blockTailNeedsExpectedType reports whether the value a block ends with,
// an `if` branch's, needs its expected type.
func blockTailNeedsExpectedType(b *ast.Block) bool {
	if b == nil || len(b.Stmts) == 0 {
		return false
	}
	es, ok := b.Stmts[len(b.Stmts)-1].(*ast.ExprStmt)
	return ok && needsExpectedType(es.Expr)
}

// argsTakeExpectedType reports whether an argument is one more shape whose
// type its slot's expected type decides, beyond needsExpectedType's: a
// function named as a value, which a generic one needs to be instantiated
// (§7, `Some(Display.to_string)` under an Option<(Int) -> String>), and a
// collection literal of several items, each of which widens to the expected
// element type on its own (`Some([1, "a"])` under an Option<List<Display>>), a map literal of
// several entries among them.
// A lambda takes its parameter types from the same seed. The caller does not
// seed these from a Unit expectation (a Unit function's tail): a callback
// slot whose result is Unit takes a function of another result, so `run(make)`
// seeded with `() -> Unit` would leave make's own parameter unsolved and
// unreported.
func (c *checker) argsTakeExpectedType(args []ast.Node) bool {
	for _, a := range args {
		if c.argTakesExpectedType(a) {
			return true
		}
	}
	return false
}

func (c *checker) argTakesExpectedType(node ast.Node) bool {
	switch v := node.(type) {
	case *ast.NamedArg:
		return c.argTakesExpectedType(v.Value)
	case *ast.GroupedExpr:
		return c.argTakesExpectedType(v.Expr)
	case *ast.Ident:
		return c.namesFunction(Pos{Line: v.Line, Col: v.Col})
	case *ast.FieldAccess:
		return v.Field != nil && c.namesFunction(Pos{Line: v.Field.Line, Col: v.Field.Col})
	case *ast.ListLit:
		return (v.TypeName == nil || stdShapeHeadName(v.TypeName)) && (len(v.Items) > 1 || c.argsTakeExpectedType(v.Items))
	case *ast.MapLit:
		// `Some({[1] => 7, 1 => 8})` under an Option<Map<Show, Int>>: each
		// key and value widens to the expected one, as a list's items do.
		return v.TypeName == nil && len(v.Spreads) == 0 && len(v.Entries) > 1
	case *ast.TupleLit:
		return c.argsTakeExpectedType(v.Items)
	case *ast.Call:
		// `Some(Gives.gives(t))` where `Option<Int>` is expected: a call
		// whose receiver may implement the function's interface at several
		// type arguments that only its result names is chosen by the type
		// its result is expected to have (impl_selection.go).
		return c.selectsByResult(v)
	}
	// A call's arguments take their types from its own parameters, not
	// from this call's expected type.
	return false
}

// namesFunction reports whether the name at pos refers to a function or an
// interface function.
func (c *checker) namesFunction(pos Pos) bool {
	sym := c.fa.References[pos]
	if sym == nil {
		return false
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Kind == SymbolFunction || sym.Kind == SymbolInterfaceMethod
}

// checkGenericCall handles calls to generic functions by inferring type params.
// When skipReturnInfer is true, the post-argument unification of the return
// type against the enclosing function's return type is skipped — used for
// interface-method calls that have already been specialized from argument
// type args, so any remaining TypeParam_s belong to the caller's scope and
// should stay nominal.
func (c *checker) checkGenericCall(n *ast.Call, ft *FuncType, skipReturnInfer bool, expected Type, flatVariant bool, head *pipedHead) Type {
	errMark := len(c.errors)
	site := c.siteOf(n, head)

	// Check argument count. A stateless `Iter.loop` leaves `from` out
	// (statelessLoopSlot). A pipe stage's count, which counts the piped
	// value, was checkPipe's.
	minArgs := len(ft.Params) - ft.DefaultCount
	if head == nil && c.statelessLoopSlot(n) >= 0 {
		minArgs--
		cb, _ := loopCallArgs(n, nil)
		if c.statelessLoops == nil {
			c.statelessLoops = map[*ast.Lambda]bool{}
		}
		c.statelessLoops[cb.(*ast.Lambda)] = true
	}
	if head == nil && (len(n.Args) < minArgs || len(n.Args) > len(ft.Params)) {
		if ft.DefaultCount > 0 {
			c.report(arityError(n, n.Args, len(ft.Params), 0, fmt.Sprintf(
				"expected %d to %d arguments, got %d%s", minArgs, len(ft.Params), len(n.Args), c.tooFewSuffix(n, minArgs, ft.Params))))
		} else {
			c.report(arityError(n, n.Args, len(ft.Params), 0, fmt.Sprintf(
				"expected %s, got %d%s", argumentCount(len(ft.Params)), len(n.Args), c.tooFewSuffix(n, minArgs, ft.Params))))
		}
	}

	// Turbofish: the explicit type arguments bind the callee's type
	// parameters before the arguments solve the rest (bindTypeArgs).
	subs := map[*TypeParam_]Type{}
	typeArgsFailed := c.bindTypeArgs(n, ft, subs)

	// Bidirectional seed: when the result type is generic and the call sits in a
	// position with a known concrete expected type (return tail, annotated
	// binding, or an argument slot — supplied via `expected`, nil otherwise),
	// solve the result params from it NOW, before checking arguments, so a
	// dot-leading-variant argument sees the concrete payload type rather than a
	// bare type param. `Result.Ok(.Quit)` expected to be `Result<Input, String>`
	// then sees `.Quit`'s expected type as `Input`, and `Iter.to_map([(.North,
	// .Cave)])` expected to be `Map<Direction, Place>` checks its list against
	// `Iter<(Direction, Place)>`.
	//
	// Scoped deliberately tight:
	//   - `expected`, not c.returnTy — c.returnTy is the ambient enclosing return,
	//     which for a statement-position call would unify params against an
	//     unrelated type (e.g. `Unit`) and corrupt inference; `expected` is non-nil
	//     only where the result genuinely flows to a known type.
	//   - concrete `expected` only (`!ContainsTypeParam`) — seeding from an
	//     expected type that itself holds caller-scope params (a generic body
	//     returning `Option<U>`) mixes param scopes and mis-infers.
	//   - only when an argument holds a dot variant or an empty literal
	//     (callArgsNeedExpectedType) — the argument shapes that cannot be checked
	//     against an un-instantiated param and truly need the seed. An empty
	//     literal left to post-hoc unification types the call with inference
	//     variables, so no instantiation is recorded for the IR builder and the
	//     program BLOCKs. Ordinary arguments unify post-hoc, so seeding them would
	//     only perturb error reporting (surfacing an element mismatch before the
	//     binding-level one) without fixing anything. Direct-call free params
	//     (e.g. E in `Result.Ok(n)`) are still solved by the post-argument
	//     back-stop below.
	//   - `!skipReturnInfer` — shared with that back-stop (interface-method
	//     specialization leaves caller-scope params in the return).
	//   - tentative — the seed is unified into a copy and kept only when the
	//     whole result type unifies with `expected`. An expected type the result
	//     does not match (an interface slot, a mismatch the caller reports)
	//     leaves the substitution as the arguments alone would build it. An
	//     expected type holding an unsolved inference variable takes the
	//     partial route below, which seeds only what the variables do not
	//     touch.
	//   - a flat variant call (`t: Two<Int, Int> = Two.Both(1, "x")`,
	//     flatVariant) is seeded whatever its arguments, so each element
	//     is checked against its own expected type and a mismatch is
	//     reported at the element that caused it.
	//   - a partial application's result is a function of its open slots,
	//     so that function, not the callee's result, meets `expected`:
	//     `f: (Int) -> Int = pick(True, _, 4)` seeded T as `(Int) -> Int`
	//     and then rejected the 4.
	// A pipe stage's `&1` stands outside every capture, which checking it
	// reports: the stage is no partial application.
	partial := head == nil && callHasPlaceholder(n.Args)
	resultTy := ft.Return
	if partial {
		resultTy = c.partialCallShape(n, ft)
	}
	argSolved := make(map[*TypeParam_]bool, len(subs))
	for tp := range subs {
		argSolved[tp] = true
	}

	// instArgs pairs each parameter type with its argument's type, for the
	// polymorphic-recursion check (recordInstantiation).
	var instArgs [][2]Type
	slotArgs := map[int]ast.Node{}
	// slotTypes is the type of each slot's written argument.
	slotTypes := map[int]Type{}
	defParams := c.callDefParams(n.Func)
	var posSlots []int
	var solving *argSolving
	shift := 0

	// A pipe stage's piped value is its first argument, already checked,
	// and its own arguments were placed by checkPipe, after it. The head
	// solves what it can before the expected type seeds the rest, as the
	// arguments before a literal do.
	if head != nil {
		posSlots, shift = head.slots, 1
		solving = c.newArgSolving(n.Func, ft, n.Args, posSlots, defParams)
	}
	if head != nil && head.ty != nil && len(ft.Params) > 0 {
		slotArgs[0], slotTypes[0] = head.pipe.Left, head.ty
		instArgs = append(instArgs, [2]Type{ft.Params[0], head.ty})
		before := len(c.errors)
		if err := solving.solve(ft.Params[0], head.ty, subs, head.pipe.Left); err != nil {
			c.reportGenericArgMismatch(n.Func, ft.Params[0], head.ty, subs, head.pipe.Left, positionalArgLabel(0), head.pipe.Line, head.pipe.Col, newPipeHead(head.pipe, n, pipeFill{slot: 0}), c.argSite(n, 0, head.pipe.Left, head.pipe.Line, head.pipe.Col))
		}
		if len(c.errors) == before {
			// A value the stage refused is its one error, not also a demand.
			c.recordInterfaceConformanceFromParam(head.ty, ft.Params[0], c.argSite(n, 0, head.pipe.Left, head.pipe.Line, head.pipe.Col))
		}
	}

	// seed is what the arguments may take of the expected type's solutions,
	// and proofSeed what an argument's value may prove of them
	// (provenSeededSlot): the same solutions, which an expected type with a
	// subtype in it gives whatever the arguments are.
	var seed, proofSeed expectedSeed
	argsTakeSeed := flatVariant || callArgsNeedExpectedType(n.Args) && !unitSeedsOnlyLambdas(n.Args, expected) || numberLiteralsTakeExpected(n.Args, expected) || c.subtypeLiteralsTakeExpected(n.Args, expected) || !isUnitLike(expected) && c.argsTakeExpectedType(n.Args) || expectsInterfaceArgument(expected)
	if concreteExpected(expected) && !skipReturnInfer &&
		ContainsTypeParam(resultTy) && (argsTakeSeed || subtypeInType(expected)) {
		trial := make(map[*TypeParam_]Type, len(subs))
		for k, v := range subs {
			trial[k] = v
		}
		if c.unifyInto(expected, resultTy, trial) == nil {
			proofSeed = seedFromTrial(trial, subs)
			if argsTakeSeed {
				seed = proofSeed
			}
		}
	} else if expected != nil && !skipReturnInfer &&
		ContainsTypeParam(resultTy) && callArgsNeedExpectedType(n.Args) && !unitSeedsOnlyLambdas(n.Args, expected) {
		// An expected type that holds the caller's own type parameters
		// (`Result<T, E>` in `fn write<T>`) seeds the callee's parameters it
		// solves to a type naming only those and concrete types: `Err(.Full)`
		// takes E from it, and `Some((x, {...}))` under `Option<(T, P<T>)>`
		// takes its payload as `(T, P<T>)`. One it would solve to a type
		// naming the callee's own parameters is left to the arguments
		// (seedFromPartlyGenericExpected). An expected type still open
		// in an inference variable seeds the same way: in `[Ok([Color.Red]),
		// Ok([.Blue])]` the second element is expected to be the first's
		// `Result<List<Color>, ?E>`, so T is `List<Color>` and E is left to
		// the arguments.
		seed = expectedSeed{}
		c.seedFromPartlyGenericExpected(expected, resultTy, ft, subs, seed)
	}
	// The seed is held back: the arguments solve the type parameters first,
	// and each argument takes from the seed only what it cannot type itself
	// (expected_seed.go). A parameter named only where no conversion reaches
	// takes it now, and a flat variant call takes all of it.
	if flatVariant {
		seed.fillAll(subs)
	} else {
		seed.fillExact(resultTy, subs)
	}

	// Process arguments left to right. After each argument, apply partial
	// substitution so solved type params flow into subsequent arguments
	// (enabling lambda parameter inference from earlier args).
	//
	// Arg → param-slot mapping goes through positionalSlots, the
	// same routing the non-generic path uses, so trailing-lambda routing
	// applies to generic callees too (a final lambda skips a defaulted
	// middle param into the last slot: `Iter.sort_by(users, fn u -> u.name)`).
	// NamedArg entries come back as -1 and route by name to the parameter
	// they name, as in the non-generic path and the pipe path: checking one
	// against the parameter at its written position rejected
	// `spread(1, twice: True)` as "argument 2: expected List<Int>, got Bool".
	if head == nil {
		posSlots = positionalSlots(n.Args, 0, defParams, ft.Params)
		c.routeAroundSeed(n, n.Args, posSlots, len(ft.Params))
		c.recordPlacement(n, n.Args, posSlots, false, ft.Params)
		for _, na := range positionalNamedConflicts(n.Args, posSlots, c.callDefParams(n.Func), 0) {
			c.report(errAt(na, fmt.Sprintf("parameter '%s' already has a value", na.Name)))
		}
		if len(n.Args) >= minArgs && len(n.Args) <= len(ft.Params) {
			c.checkRequiredSlotsFilled(n, n.Args, posSlots, -1, ft.Params)
		}
		solving = c.newArgSolving(n.Func, ft, n.Args, posSlots, defParams)
	}
	var openSlots []int
	// openArgs is each open slot's `&1`, for its hover.
	var openArgs []ast.Node
	// holeTypes is the type each open slot takes from its partial
	// capture's position (partialHoleType).
	holeTypes := map[int]Type{}
	for _, i := range c.deferCheckedLiterals(c.argCheckOrder(n.Args), n.Args, posSlots, defParams, ft.Params) {
		arg := n.Args[i]
		slot := i + shift
		label := c.argLabel(n, i+shift)
		errLine, errCol := nodeLineCol(arg)
		if errLine == 0 {
			errLine, errCol = n.Line, 1
		}
		if na, ok := arg.(*ast.NamedArg); ok {
			slot = namedArgSlot(na.Name, defParams)
			label = namedArgLabel(na.Name)
			errLine, errCol = nodeLineCol(na.Value)
			if slot < 0 {
				c.reportUnknownNamedArg(na, defParams, n.Func)
				c.checkNode(na.Value)
				continue
			}
		} else if i < len(posSlots) && posSlots[i] >= 0 {
			slot = posSlots[i]
		}
		if slot >= len(ft.Params) {
			c.checkNode(arg)
			continue
		}

		// A `&1`, positional or named, leaves the slot open: the call is a
		// partial application, typed below once the written arguments have
		// solved what they can.
		if partial && isPlaceholderArg(arg) {
			openSlots = append(openSlots, slot)
			openArgs = append(openArgs, arg)
			// A partial capture whose position expects a function of known
			// parameters is called with arguments of those types, as the
			// lambda it stands for is (`&Iter.flatten(&1)` where a
			// `(List<List<String>>) -> U` is expected): the parameter
			// enters the slot as a written argument of its type would,
			// whether the slot takes it by conversion (a List into an
			// Iter, at any depth) or exactly. A slot met exactly is solved
			// here too, so a later argument meets the parameter as it
			// meets the lambda's: in `&Int.max(&1, Int.abs(-3))` where an
			// `(Int) -> U` is expected, `self` is the Int the position
			// passes and the NonNegativeInt after it widens to it (spec
			// §4 *Chains and conversion*), where solving `self` from the
			// written argument alone made the function `(NonNegativeInt)
			// -> NonNegativeInt`. A type the slot does not take leaves
			// the slot the callee's, and the capture's mismatch with its
			// position is the error.
			if ht := c.partialHoleType(n, arg); ht != nil {
				trial := make(map[*TypeParam_]Type, len(subs))
				for k, v := range subs {
					trial[k] = v
				}
				if c.unifyInto(ft.Params[slot], ht, trial) == nil {
					subs = trial
					instArgs = append(instArgs, [2]Type{ft.Params[slot], ht})
					holeTypes[slot] = ht
				} else if c.holeProvesSlot(arg, ht, ft.Params[slot]) {
					// `1..=n |> Iter.map(&half(x, &1))` with half's slot a
					// PositiveInt: the elements' range proves it, so the
					// capture takes the Int the position passes.
					holeTypes[slot] = ht
				}
			}
			continue
		}

		// The expected type's seed, for what this argument cannot type
		// itself and the earlier arguments left open.
		if len(seed) > 0 {
			seed.fill(c.seedWantedBy(arg, ft.Params[slot], expected), subs)
		}

		// Substitute already-solved params into the expected type.
		expectedParamTy := solving.expected(ft.Params[slot], subs, arg)

		c.registerArgSlotHint(arg, n.Func, slot, expectedParamTy)

		argTy := c.checkNodeExpecting(arg, expectedParamTy)
		if argTy == nil {
			continue
		}
		// A value whose range proves the subtype the call's expected type
		// gives its slot is that subtype, as it is where the subtype is
		// expected with no call between: `Some(n)` where an Option<Port>
		// is expected, with n checked to be 1 to 65535.
		if proven := c.provenSeededSlot(arg, argTy, ft.Params[slot], subs, proofSeed); proven != nil {
			argTy = proven
		}
		slotArgs[slot] = arg
		slotTypes[slot] = argTy

		instArgs = append(instArgs, [2]Type{ft.Params[slot], argTy})

		// Unify argument type against the (original) parameter type to solve more params.
		// When the parameter shape constrains the argument (e.g. Iter<(K, V)>
		// vs a List of non-tuple values), surface the mismatch as a type error.
		before := len(c.errors)
		if err := solving.solve(ft.Params[slot], argTy, subs, arg); err != nil {
			c.reportGenericArgMismatch(n.Func, ft.Params[slot], argTy, subs, arg, label, errLine, errCol, nil, c.argSite(n, slot, arg, errLine, errCol))
		}

		// Conformance recording for concrete-arg-into-interface-param. The
		// non-generic argMatchesParam path records this in ifaceParamAdmits
		// when paramTy is *InterfaceType; the generic path bypasses
		// argMatchesParam and goes straight to unify, so the recording has
		// to happen here too. Without it, calls like `Iter.reduce(s: String,
		// ...)` where reduce's first param is `Iter<T>` leave (Iter, String)
		// out of the manifest, and DetectMissingImpls never checks the pair.
		// An argument the call refused is its one error, not also a demand,
		// as in ifaceParamAdmits.
		if len(c.errors) == before {
			argLine, argCol := nodeLineCol(arg)
			c.recordInterfaceConformanceFromParam(argTy, ft.Params[slot], c.argSite(n, slot, arg, argLine, argCol))
		}
	}

	// A parameter the arguments solved to a subtype, under a bound whose
	// impl would make a value of it, is called at the subtype's base
	// (subtype_impls.go): `Iter.sum(ports)` is an Int.
	subs = c.widenPastMadeSelf(ft, subs, argSolved, solving.iface, instArgs)

	// Interface-method dispatch (`Iface.method(arg, ...)`): record
	// (concrete, iface) only for the interface's `self` TypeParam_ — the
	// receiver-position binding is the actual conformance fact A2's other
	// recorders miss for this call shape. Other TypeParamDefs (e.g. T in
	// `Pusher<T> { fn push(c: self, v: T) -> self }`) are unrelated to
	// conformance: T binding to Int says nothing about Int implementing
	// Pusher. Existential self bindings (interface, type param, type var)
	// are skipped.
	//
	// recordBoundConformance's demand reaches the type arguments, which
	// picks up nested concrete types. A `@derive
	// Debug pub type Kvs Map<String, Int>` synth body calls
	// `Debug.inspect(inner)` where inner: Map<String, Int>; the Map's
	// own Debug body iterates and calls `Debug.inspect` on each key
	// and value, so (Debug, String) and (Debug, Int) need manifest
	// entries. Without the recursion the bridge force-loads std/maps but
	// leaves dispatch for the nested types unset, and the runtime
	// fails with "Debug.inspect: no implementation for type 'String'".
	structConformanceErrored := false
	// returnOnlySelf is the interface whose `self` no argument solved: a
	// method that declares self only in its RETURN (`FromJson.from_json(json:
	// Json): Result<self, Json.ShapeError>`) called without a type argument.
	// Its self is solved from the result below, and recorded there.
	var returnOnlySelf *InterfaceType
	if fa, ok := n.Func.(*ast.FieldAccess); ok {
		if iface, ok := interfaceObjectType(c, fa.Object, nil); ok && iface.SelfParam != nil {
			// A self the expected type seeded above, ahead of the
			// arguments, is still a return-only self: no argument names
			// it, so the call's dispatch must be recorded as one
			// (attachReturnSelf), or the IR builder selects no impl from
			// the result (`none: Option<Note> =
			// FromJson.from_json(Json.Null)?` called Note's).
			concrete, ok := subs[iface.SelfParam]
			if ok && !argSolved[iface.SelfParam] && !paramsMention(ft.Params, iface.SelfParam) {
				ok = false
			}
			if ok {
				structConformanceErrored = c.recordInterfaceSelf(n, fa, iface, concrete, site)
			} else {
				returnOnlySelf = iface
			}
		} else {
			// The TYPE-qualified spelling of the same call
			// (`Vector.compare(...)` for `Comparable.compare(...)`)
			// resolves through the type-method symbol, where there is
			// no SelfParam to read, and recorded nothing at all. See
			// impl_call_demand.go.
			c.solveSelfFromTypeQualifier(fa, ft, subs)
			c.recordTypeQualifiedImplDemand(n, fa, ft, subs)
		}
	}

	if len(openSlots) == 0 && !skipReturnInfer {
		subs = c.widenSubsToExpected(ft, subs, instArgs, expected)
	}

	retTy := Substitute(ft.Return, subs)

	// Nullary calls to a generic function (e.g. `{}`) have no args
	// to drive type-param solving. Instantiate any callee TypeParam_s left
	// in retTy as fresh inference vars so downstream uses can resolve them
	// — `{}` ends up as `Map<?α, ?β>` instead of `Map<K, V>`.
	// Caller-scope TypeParam_s (c.fnTypeParams) are preserved.
	//
	// Run this BEFORE the c.returnTy fallback below: that fallback would
	// otherwise resolve callee TypeParam_s against the enclosing function's
	// return type, making them look like caller-scope params we'd want to
	// preserve. For nullary calls we'd rather get fresh holes the body's
	// usage can resolve directly.
	if len(n.Args) == 0 && head == nil {
		retTy = instantiateUnboundCalleeParams(retTy, c.fnTypeParams, c)
	}

	// A return-only self is solved by where the result GOES: the expected
	// type at this position (an annotated binding, `try` under one, an
	// argument slot) when there is one. The enclosing function's return type
	// below is the ambient fallback and says nothing about a call that is not
	// in tail position: `notes: List<Note> = try FromJson.from_json(json)`
	// inside a function returning `Result<Int, E>` solved self as Int. A
	// partial application's result is a function of its open slots, not the
	// callee's result: `&Gets.got(&1)` where a `(Gets<String>) -> String` is
	// expected solved T as that whole function type.
	if returnOnlySelf != nil && len(openSlots) == 0 && expected != nil && !ContainsTypeParam(expected) {
		trial := make(map[*TypeParam_]Type, len(subs))
		for k, v := range subs {
			trial[k] = v
		}
		if c.unifyInto(expected, ft.Return, trial) == nil {
			c.solveInterfaceArgs(solving.iface, trial)
			subs = trial
			retTy = Substitute(ft.Return, subs)
		}
	}

	// A type parameter named only in a `where` bound's arguments and the
	// result (`Out` in `fn plus<L, R, Out>(lhs: L, rhs: R) -> Out where L:
	// Add<R, Out>`) is the one the solved subject's impl of the bound
	// gives, as `lhs + rhs` itself is typed by that impl. Solved before the
	// fallback below, which would otherwise read it off the enclosing
	// function's return type wherever the call sits. One the result does
	// not name either (`T` of `fn saw_any<T, I>(it: I) -> Bool where I:
	// Iter<T>`) is solved too: the call is instantiated at it, and the
	// IR builder reads it from the substitution recorded below
	// (Symbol.CallTypeArgs).
	if c.solveFromWhereImpls(ft, subs) {
		retTy = Substitute(ft.Return, subs)
	}

	// A type parameter no argument solves and the result names
	// (`fn first<T>() -> Option<T>`) is solved by where the result goes, as a
	// return-only self is above: `c: Option<Coin> = first()` calls first at
	// Coin. Solved here, the parameter's bounds are checked below and the
	// call's instantiation is recorded, as an argument-solved one's is.
	// Only parameters still open are taken: what the arguments solved
	// stands. The expected type may hold an inference variable, as
	// `n: Int = try Row.get(row, "id")` expects `Result<Int, ?E>`: the trial
	// unify may bind it, so its variables are restored afterward, and only
	// a parameter solved to a type with no variable in it is taken.
	if len(openSlots) == 0 && !skipReturnInfer && expected != nil && !ContainsTypeParam(expected) && c.containsForeignTypeParam(Substitute(ft.Return, subs)) {
		trial := make(map[*TypeParam_]Type, len(subs))
		for k, v := range subs {
			trial[k] = v
		}
		saved := saveTypeVars(expected, ft.Return)
		err := c.unifyInto(expected, ft.Return, trial)
		saved.restore()
		if err == nil {
			for tp, t := range trial {
				if _, solved := subs[tp]; !solved && !ContainsTypeParam(t) && !containsTypeVar(t) {
					subs[tp] = t
				}
			}
			retTy = Substitute(ft.Return, subs)
		}
	}

	// The return-only self, now solved, gets the records an argument-solved
	// self gets above: its conformance demand and the dispatch it selects,
	// which is what tells the IR builder which impl the call names.
	if returnOnlySelf != nil {
		if concrete, ok := subs[returnOnlySelf.SelfParam]; ok && !ContainsTypeParam(concrete) {
			if fa, ok := n.Func.(*ast.FieldAccess); ok {
				structConformanceErrored = c.recordInterfaceSelf(n, fa, returnOnlySelf, concrete, site)
				c.attachReturnSelf(fa, concrete)
			}
		}
	}
	if fa, ok := n.Func.(*ast.FieldAccess); ok && !typeArgsFailed {
		// A type argument that names no type, or too many or too few, was
		// the error: the call tried to name its implementor.
		if iface, ok := interfaceObjectType(c, fa.Object, nil); ok {
			c.checkExistentialSelfCall(fa, iface, subs, site.subjects, site.line, site.selfCol)
		}
	}

	// Any remaining callee-scope TypeParam_s — leftovers from args that
	// didn't constrain them and a return-type fallback that didn't bind —
	// become fresh TypeVars. This lets a nested generic call's result
	// (`Ok(99)` returning `Result<Int, E>`) flow into an outer monomorphic
	// param check (`unwrap_or(Some(Ok(99)))` expects
	// `Option<Result<Int, String>>`): the surviving E gets a TypeVar that
	// argMatchesParam's unify can bind to String. Caller-scope TypeParam_s
	// (c.fnTypeParams) are preserved as nominal so a generic body's own
	// params don't get accidentally fresh-vared.
	opened := map[*TypeParam_]Type{}
	if ContainsTypeParam(retTy) {
		retTy = c.openCalleeParams(retTy, opened)
	}

	// Interface-bound enforcement: each TypeParam_ carries zero or more
	// Bounds. For each `T → Concrete` in subs, verify Concrete implements
	// every interface in T.Bounds. Bounds are conjunctive (AND); a
	// missing impl for any one fails the call (with that interface named
	// in the error so the user knows which interface they're missing).
	restoreSubjects := c.enterSelfDemandSubjects(site.subjects)
	for tp, concrete := range subs {
		for _, bound := range tp.Bounds {
			if !typeImplementsInterface(c, concrete, bound, c.site(site.line, site.col, RecordingKindGenericBoundCheck)) {
				c.callBoundError(c.recPos(site.line, site.col), site.line, callCol(n), concrete, bound, tp.Name_, n.Func)
				continue
			}
			c.recordBoundConformance(concrete, bound.Name, bound.Origin, c.site(site.line, site.col, RecordingKindGenericBoundCheck))
		}
	}

	// Method-level `where`-clause enforcement (constrained interface functions).
	c.recordWhereBoundDemands(ft, subs, site.line, site.col, callCol(n))
	restoreSubjects()

	// A solved `Partial<T>` parameter must resolve to a struct (Struct.update).
	// Skipped when a `Struct.method` conformance error already fired for this
	// call — the conformance message subsumes the redundant Partial<self> one.
	if !structConformanceErrored {
		c.checkPartialParamStructs(ft, subs, site.line, 1)
	}

	// Store instantiated function type on the call-site reference symbol,
	// but only when all type params were fully resolved. Partial resolution
	// (e.g. from a type-mismatched argument) produces misleading hover info.
	//
	// "Fully resolved" excludes a CALLER-SCOPE type parameter, which is an
	// answer and not a hole. Thirty-nine lines above, this function has
	// already drawn exactly that line for the other consumer of the same
	// distinction: callee-scope leftovers become fresh TypeVars while
	// "caller-scope TypeParam_s (c.fnTypeParams) are preserved as nominal so
	// a generic body's own params don't get accidentally fresh-vared". A bare
	// ContainsTypeParam cannot see that difference, so `Ok(x)` inside
	// `fn ok<T>(x: T) -> Result<T, String>` — whose instantiation IS determined,
	// as `Result<T, String>` with the enclosing declaration's own T — recorded
	// nothing, while the identical call in a non-generic twin recorded
	// `(Int) -> Result<Int, String>`.
	//
	// MEASURED consequence of the gap, which is why this is a correctness fix
	// and not hover polish. With no CallType, irbuild's preludeArgs falls back to
	// the CONSTRUCTOR'S OWN DECLARED return — `Some: (T) -> Option<T>`,
	// `Ok: (T) -> Result<T, E>` — and looks those names up in the IR builder's
	// substitution frame BY SPELLING. That is an unrelated declaration's type
	// parameters resolved against the enclosing function's frame:
	// `fn wrap<T>(x: T) -> Option<T>` lowered only because both spell it `T`, and
	// `fn wrap<A>(x: A) -> Option<A>` refused. Recording the instantiation here
	// removes the fallback's reason to exist for this population, and what it
	// records carries the ENCLOSING function's parameters, which the frame is
	// keyed on.
	//
	// The original guard's population is untouched: an UNSOLVED inference
	// variable and a CALLEE-scope parameter both still block the record, so a
	// type-mismatched argument produces no misleading hover exactly as before.
	//
	// A call to the enclosing declaration itself (`walk(rest)` inside
	// `fn walk<T>`) solves nothing: the callee's T is the caller's own, so
	// unifying `List<T>` against `List<T>` binds no variable and subs stays
	// empty. Its instantiation is still determined, at the caller's own
	// parameters, so it is recorded here too, when every argument passes
	// each parameter at itself (selfCallAtOwnParams). A self call at a
	// larger type is polymorphic recursion, which instantiation_cycle.go
	// rejects, and records nothing here.
	c.openLeakedParams(collectOrderedTypeParams(ft), subs, instArgs, opened)
	attached := false
	if len(subs) > 0 || c.selfCallAtOwnParams(ft, instArgs) {
		instParams := make([]Type, len(ft.Params))
		for i, p := range ft.Params {
			instParams[i] = Substitute(p, subs)
		}
		instFT := &FuncType{Params: instParams, Return: retTy}
		fullyResolved := !c.containsForeignTypeParam(retTy)
		for _, p := range instParams {
			if c.containsForeignTypeParam(p) {
				fullyResolved = false
				break
			}
		}
		if fullyResolved {
			c.attachCallTypeArgs(n.Func, instFT, subs)
			attached = true
		}
	}
	// A call with no parameters solves nothing here unless its result has an
	// expected type: `[1] + List.empty_sum()` and `List.empty_sum() == [1]`
	// are operands, which have none, so retTy holds the fresh variables
	// instantiateUnboundCalleeParams made. The operator solves them, and the
	// call is recorded at those variables, which the IR builder reads once
	// they are solved, as it reads a partial application's below. A call
	// whose parameters name none of the parameters its result names is the
	// same case: `1 + try Row.get(row, "id")` solves `get`'s T only through
	// the operator.
	if !attached && len(openSlots) == 0 && containsTypeVar(retTy) && !c.containsForeignTypeParam(retTy) {
		instParams := make([]Type, len(ft.Params))
		concrete := true
		for i, p := range ft.Params {
			instParams[i] = Substitute(p, subs)
			if ContainsTypeParam(instParams[i]) {
				concrete = false
			}
		}
		if concrete {
			c.attachCallTypeArgs(n.Func, &FuncType{Params: instParams, Return: retTy}, subs)
			attached = true
		}
	}
	for _, arg := range n.Args {
		c.resolveDotVariantTypes(arg, subs)
	}
	c.recordInstantiation(n, subs, instArgs)

	// Partial application: a function of the open slots, in the order the
	// placeholders are written, at the types the written arguments solved,
	// as checkCall's non-generic path builds it. Returning the callee's result
	// here typed `Console.write_line(c, _)` as Unit.
	if len(openSlots) > 0 {
		// The callee's whole signature, with each parameter nothing solved
		// opened to a variable: `Iter.map(xs, _)` is called at
		// `(Iter<Int>, (Int) -> ?1) -> Iter<?1>`.
		whole := &FuncType{Params: make([]Type, len(ft.Params)), Return: Substitute(ft.Return, subs)}
		for i, p := range ft.Params {
			whole.Params[i] = Substitute(p, subs)
		}
		whole = c.openCalleeParams(whole, opened).(*FuncType)
		// The partial is a function of its open slots, so a later use solves
		// those variables: `f = Box.pad(_, 7)` then `f("a")`, or a binding's
		// annotation. The call is recorded at the variables, which the IR
		// builder reads once they are solved, as it reads a whole call's.
		// The substitution recorded holds each opened parameter at its
		// variable too: a callee whose declared signature the reference
		// does not carry (an inherited interface default named through the
		// type, `&Box.second(b, &1)`) has its type arguments read from the
		// substitution alone (CallTypeArgs).
		if !attached {
			withOpened := make(map[*TypeParam_]Type, len(subs)+len(opened))
			for p, t := range opened {
				withOpened[p] = t
			}
			for p, t := range subs {
				withOpened[p] = t
			}
			c.attachCallTypeArgs(n.Func, whole, withOpened)
		}
		calleeDefaults := c.callDefParamHasDefault(n.Func)
		params := make([]Type, len(openSlots))
		defaults := 0
		for i, slot := range openSlots {
			params[i] = whole.Params[slot]
			if ht := holeTypes[slot]; ht != nil {
				params[i] = ht
				// The open argument is the value the position passes,
				// checked against the slot as a written argument of its type
				// is: `&Iter.sum(&1)` over a List of Lists passes each List
				// into an Iter<Int> slot, which views it (IterViews).
				hole := openArgs[i]
				if na, named := hole.(*ast.NamedArg); named {
					hole = na.Value
				}
				c.fa.recordExprType(hole, ht)
				c.fa.recordExpectedType(hole, whole.Params[slot])
			}
			if slot < len(calleeDefaults) && calleeDefaults[slot] {
				defaults++
			}
			// The `&1` hovers as the parameter it leaves open, as one in a
			// call to a function with no type parameters does.
			c.registerArgSlotHint(openArgs[i], n.Func, slot, params[i])
		}
		// The open slots and the result share those variables.
		return &FuncType{Params: params, Return: whole.Return, DefaultCount: defaults}
	}

	if typeArgsFailed {
		return nil
	}
	c.noteUndeterminedCall(n.Func, site.at, ft, subs, slotArgs, errMark)
	return retTy
}

// argSolving solves a generic call's type parameters one argument at a
// time where a subtype meets an ancestor of it (spec §4 *Chains and
// conversion*), for checkGenericCall and a pipe's call alike:
//
//   - a literal argument is checked against a subtype an earlier
//     argument solved a parameter to as against its base, as a later
//     branch of an `if` is (earlierArmsExpected):
//     `Option.with_default(found, -1)` with found an `Option<NonNegativeInt>`
//     is an Int, unless the literal satisfies a std numeric subtype at or
//     above the subtype, which it is checked as:
//     `Option.with_default(found, 0)` is a NonNegativeInt;
//   - a parameter widened from a subtype to an ancestor
//     (widenToSubtypeAncestor) or from an embedded type to its enum
//     (widenToEnum) where an earlier argument takes it the other way, as
//     a function's parameter, is undone, and the argument that widened it
//     is the mismatch;
//   - a collection literal argument whose elements are an ancestor of
//     what earlier arguments solved, or its enum, is checked against the
//     widened type under the same rule (widenedForLiteral):
//     `List.concat([n], [i])` is a `List<Int>`;
//   - a parameter a lambda argument's result gives too, as Iter.reduce's
//     accumulator, takes a subtype from a value argument as its base,
//     since the lambda's body computes its next value: `Iter.reduce(xs,
//     List.length(xs), fn acc, x -> acc - x)` is an Int.
type argSolving struct {
	c  *checker
	ft *FuncType
	// fromArgs is each parameter an argument solved or widened, as against
	// one the expected type or a type argument fixed.
	fromArgs map[*TypeParam_]bool
	// earlier pairs each solved argument's parameter with its type.
	earlier [][2]Type
	// lambdaResults is each parameter a lambda argument's result names.
	lambdaResults map[*TypeParam_]bool
	// iface is the generic interface whose function is called, whose own
	// parameters each solved `self` solves (solveInterfaceArgs), or nil.
	iface *InterfaceType
}

// newArgSolving starts solving ft's parameters from args, routed to their
// slots by posSlots (-1 for a named argument) and paramNames.
func (c *checker) newArgSolving(callee ast.Node, ft *FuncType, args []ast.Node, posSlots []int, paramNames []string) *argSolving {
	st := &argSolving{c: c, ft: ft, fromArgs: map[*TypeParam_]bool{}, lambdaResults: map[*TypeParam_]bool{}, iface: c.calleeInterface(callee)}
	for i, arg := range args {
		slot := -1
		if na, ok := arg.(*ast.NamedArg); ok {
			slot = namedArgSlot(na.Name, paramNames)
		} else if i < len(posSlots) {
			slot = posSlots[i]
		}
		if slot < 0 || slot >= len(ft.Params) || !isLambdaArg(valueOfArg(arg)) {
			continue
		}
		if fn, ok := resolveTypeVar(ft.Params[slot]).(*FuncType); ok {
			for _, tp := range typeParamsOf(fn.Return) {
				st.lambdaResults[tp] = true
			}
		}
	}
	return st
}

// typeParamsOf is each type parameter t names.
func typeParamsOf(t Type) []*TypeParam_ {
	var out []*TypeParam_
	walkType(t, func(p Type) bool {
		if tp, ok := p.(*TypeParam_); ok && !slices.Contains(out, tp) {
			out = append(out, tp)
		}
		return true
	})
	return out
}

// expected is the type arg is checked against at param under subs.
func (st *argSolving) expected(param Type, subs map[*TypeParam_]Type, arg ast.Node) Type {
	if len(st.fromArgs) > 0 && st.c.holdsSubtypeLiteral(arg) {
		if tp, ok := resolveTypeVar(param).(*TypeParam_); ok && st.fromArgs[tp] && subtypeOf(Substitute(param, subs)) != nil {
			// A literal that satisfies the std numeric subtype the other
			// arguments solved, or the nearest ancestor of it that is one,
			// is that subtype: `Option.with_default(count, 1)` is a
			// NonNegativeInt (narrowLiteralJoin).
			solved := Substitute(param, subs)
			for _, t := range append([]Type{solved}, SubtypeAncestors(solved)...) {
				if literalFitsNumericSubtype(valueOfArg(arg), t) {
					return t
				}
			}
		}
		erased := maps.Clone(subs)
		for tp := range st.fromArgs {
			if t, ok := erased[tp]; ok {
				erased[tp] = eraseSubtypes(t, 0)
			}
		}
		return Substitute(param, erased)
	}
	if widened := st.widenedForLiteral(param, subs, arg); widened != nil {
		return widened
	}
	return Substitute(param, subs)
}

// widenedForLiteral is the type a collection literal argument is checked
// against when its elements are an ancestor of what earlier arguments
// solved a parameter it names to, or the enum embedding it:
// `List.concat([n], [i])` with n a NonNegativeInt and i an Int checks
// `[i]` against `List<Int>`, as `List.concat(ns, xs)` widens T from
// NonNegativeInt to Int. The literal is checked once with those
// parameters open, its diagnostics dropped, to learn its own type; the
// parameters widen to meet it only where every earlier argument still
// fits (widenedPast), so `apply_all(area, [shape])` with area a `(Circle)
// -> Int` still checks `[shape]` against `List<Circle>`. It is nil when
// nothing widens, and for a literal holding a lambda or anything that
// declares, which a second check would declare twice.
func (st *argSolving) widenedForLiteral(param Type, subs map[*TypeParam_]Type, arg ast.Node) Type {
	c := st.c
	if c.probingLiteral || len(st.fromArgs) == 0 || !probeableLiteral(valueOfArg(arg), 0) {
		return nil
	}
	open := maps.Clone(subs)
	opened := false
	for _, tp := range typeParamsOf(param) {
		if _, solved := subs[tp]; solved && st.fromArgs[tp] {
			delete(open, tp)
			opened = true
		}
	}
	if !opened {
		return nil
	}
	mark, undeterminedMark := len(c.errors), len(c.undetermined)
	c.probingLiteral = true
	probe := c.checkNodeExpecting(valueOfArg(arg), Substitute(param, open))
	c.probingLiteral = false
	c.errors = c.errors[:mark]
	c.undetermined = c.undetermined[:undeterminedMark]
	if probe == nil || containsTypeVar(probe) || ContainsTypeParam(probe) {
		return nil
	}
	trial := maps.Clone(subs)
	if c.unifyInto(param, probe, trial) != nil || st.widenedPast(subs, trial) {
		return nil
	}
	for tp, was := range subs {
		if now := trial[tp]; now != was && !TypesIdentical(was, now) {
			return Substitute(param, trial)
		}
	}
	return nil
}

// probeableLiteral reports whether n is a collection or tuple literal
// whose parts are values a second check types again without declaring
// anything: names, literals, field accesses, calls of them, struct
// literals and nested collections.
func probeableLiteral(n ast.Node, depth int) bool {
	switch v := ungroupExpr(n).(type) {
	case *ast.ListLit, *ast.MapLit, *ast.TupleLit:
		return probeableValue(v, depth)
	}
	return false
}

// probeableValue reports whether n is a value probeableLiteral admits.
func probeableValue(n ast.Node, depth int) bool {
	if depth > 8 {
		return false
	}
	switch v := ungroupExpr(n).(type) {
	case *ast.Ident, *ast.IntLit, *ast.FloatLit, *ast.DecimalLit, *ast.PercentLit, *ast.StringLit, *ast.CodepointLit, *ast.TypeIdent, *ast.DotVariant:
		return true
	case *ast.Unary:
		return probeableValue(v.Right, depth+1)
	case *ast.FieldAccess:
		return probeableValue(v.Object, depth+1)
	case *ast.ListLit:
		if len(v.Spreads) > 0 {
			return false
		}
		for _, item := range v.Items {
			if !probeableValue(item, depth+1) {
				return false
			}
		}
		return true
	case *ast.TupleLit:
		for _, item := range v.Items {
			if !probeableValue(item, depth+1) {
				return false
			}
		}
		return true
	case *ast.MapLit:
		if len(v.Spreads) > 0 {
			return false
		}
		for _, e := range v.Entries {
			if !probeableValue(e.Key, depth+1) || !probeableValue(e.Value, depth+1) {
				return false
			}
		}
		return true
	case *ast.Call:
		if !probeableValue(v.Func, depth+1) {
			return false
		}
		for _, a := range v.Args {
			if !probeableValue(valueOfArg(a), depth+1) {
				return false
			}
		}
		return true
	case *ast.StructLit:
		for _, f := range v.Fields {
			if !probeableValue(f.Value, depth+1) {
				return false
			}
		}
		return true
	}
	return false
}

// solve unifies argTy, arg's type, into param, solving subs, and answers
// the error to report at arg, if any.
func (st *argSolving) solve(param, argTy Type, subs map[*TypeParam_]Type, arg ast.Node) error {
	c := st.c
	bound := maps.Clone(subs)
	err := c.unifyInto(param, argTy, subs)
	if err == nil && st.widenedPast(bound, subs) {
		clear(subs)
		maps.Copy(subs, bound)
		err = typeErrorf("cannot unify %s with %s", param, argTy)
	}
	if err == nil {
		c.solveInterfaceArgs(st.iface, subs)
	}
	st.earlier = append(st.earlier, [2]Type{param, argTy})
	for tp, t := range subs {
		if was, ok := bound[tp]; ok && was == t {
			continue
		}
		st.fromArgs[tp] = true
		if err == nil && st.lambdaResults[tp] && subtypeInType(t) && !isLambdaArg(valueOfArg(arg)) {
			trial := maps.Clone(subs)
			trial[tp] = eraseSubtypes(t, 0)
			if c.unifyInto(Substitute(param, trial), argTy, nil) == nil {
				subs[tp] = trial[tp]
			}
		}
	}
	return err
}

// widenedPast reports whether solving one more argument widened a
// parameter bound before it (bound, the substitution then), from a
// subtype to an ancestor or from an embedded type to its enum, and an
// earlier argument no longer fits its parameter at the widened solution:
// `apply(f, i)` with f a `(NonNegativeInt) -> Int`, i an Int and `fn
// apply<T>(f: (T) -> Int, x: T)`, or `apply(area, shape)` with area a
// `(Circle) -> Int` and shape a Shape. A function's parameter takes
// values, so the function would be called with a value it was not written
// for; a value argument (`pick(c, circle, shape)`) still fits.
func (st *argSolving) widenedPast(bound, subs map[*TypeParam_]Type) bool {
	widened := false
	for tp, was := range bound {
		if now, ok := subs[tp]; ok && now != was && !TypesIdentical(was, now) {
			widened = true
			break
		}
	}
	if !widened {
		return false
	}
	for _, pa := range st.earlier {
		if st.c.unifyInto(Substitute(pa[0], subs), pa[1], nil) != nil {
			return true
		}
	}
	return false
}

// valueOfArg is a call argument's value: a named argument's, or the
// argument itself.
func valueOfArg(arg ast.Node) ast.Node {
	if na, ok := arg.(*ast.NamedArg); ok {
		return na.Value
	}
	return arg
}

// widenSubsToExpected re-solves a generic call's type parameters from the
// type its result is expected to have, when the arguments solved them at an
// embedded type and the result is expected at the enum that embeds it:
// `b: Box<Shape> = Box.Full(c)` for `c: Circle` solves T as Circle, and the
// binding admits a Box<Circle> as a Box<Shape>. The call is then recorded at
// Box<Shape>, the instance the program holds, and each argument enters its
// parameter as a direct call's does (a Circle where a Shape is expected).
func (c *checker) widenSubsToExpected(ft *FuncType, subs map[*TypeParam_]Type, instArgs [][2]Type, expected Type) map[*TypeParam_]Type {
	if !concreteExpected(expected) || len(subs) == 0 || !ContainsTypeParam(ft.Return) {
		return subs
	}
	target := make(map[*TypeParam_]Type, len(subs))
	if c.unifyInto(expected, ft.Return, target) != nil {
		return subs
	}
	return embedsWidenedSubs(subs, target, instArgs)
}

// embedsWidenedSubs is subs with each parameter target solves at an enum
// that embeds subs' solution replaced by that enum, when that is the only
// difference: every other parameter target solves must agree with subs
// exactly, and every (declared, actual) pair in values must stay assignable
// under the result, so no interface or other conversion is introduced. It
// is subs unchanged when nothing widens or anything disagrees.
func embedsWidenedSubs(subs, target map[*TypeParam_]Type, values [][2]Type) map[*TypeParam_]Type {
	trial := make(map[*TypeParam_]Type, len(subs))
	widened := false
	for tp, t := range subs {
		trial[tp] = t
		want, ok := target[tp]
		if !ok || want == nil {
			continue
		}
		if ContainsTypeParam(want) || containsTypeVar(want) || ContainsTypeParam(t) || containsTypeVar(t) {
			return subs
		}
		if typesEqualIn(want, t, eqStrict) {
			continue
		}
		if !TypeAssignable(want, t) {
			return subs
		}
		trial[tp] = want
		widened = true
	}
	if !widened {
		return subs
	}
	for _, pa := range values {
		want := Substitute(pa[0], trial)
		if ContainsTypeParam(want) || !TypeAssignable(want, pa[1]) {
			return subs
		}
	}
	return trial
}

// partialCallShape is the function type a partial application of generic
// ft builds before any argument is checked: the parameters at its `&1` slots,
// in the order they are written, returning ft's result. checkGenericCall
// types the partial the same way once its arguments have solved what they
// can.
func (c *checker) partialCallShape(n *ast.Call, ft *FuncType) Type {
	defParams := c.callDefParams(n.Func)
	posSlots := positionalSlots(n.Args, 0, defParams, ft.Params)
	var params []Type
	for i, arg := range n.Args {
		if !isPlaceholderArg(arg) {
			continue
		}
		slot := i
		if na, ok := arg.(*ast.NamedArg); ok {
			slot = namedArgSlot(na.Name, defParams)
		} else if i < len(posSlots) && posSlots[i] >= 0 {
			slot = posSlots[i]
		}
		if slot < 0 || slot >= len(ft.Params) {
			return ft.Return
		}
		params = append(params, ft.Params[slot])
	}
	return &FuncType{Params: params, Return: ft.Return}
}

// partialHoleType is the type the open argument arg of call n takes from the
// function type its partial capture's position expects, or nil.
func (c *checker) partialHoleType(n *ast.Call, arg ast.Node) Type {
	if c.partialHoles == nil || c.partialCall != n || arg == nil {
		return nil
	}
	if na, ok := arg.(*ast.NamedArg); ok {
		arg = na.Value
	}
	ph, ok := arg.(*ast.Placeholder)
	if !ok {
		return nil
	}
	return c.partialHoles[ph.N]
}

// isPlaceholderArg reports a `&1` argument, positional or named (`port: &1`).
func isPlaceholderArg(arg ast.Node) bool {
	if na, ok := arg.(*ast.NamedArg); ok {
		arg = na.Value
	}
	_, ok := arg.(*ast.Placeholder)
	return ok
}

// recordInterfaceSelf records what an interface-qualified call's solved `self`
// implies: the struct-conformance check, the (concrete, interface)
// conformance demand, the bound it places on a type parameter, and the impl
// the call dispatches to. It reports whether struct conformance errored.
//
// The demand is the call's, at the call, save in a body a derive wrote,
// whose calls at the type's parts demand what the derive demands of each
// part (derivedBodyCall, checkDerivedParts). A membership test's `self` is its
// collection, which the test checks as an operand: a collection with no
// impl of Contains is the test's error at the collection
// (reportCollectionWithoutImpl), and the demand of one with an impl names
// the `in` there, so a bound its impl places on the element (`impl
// Contains for List<T> where T: Equatable`) is reported as the test's.
func (c *checker) recordInterfaceSelf(n *ast.Call, fa *ast.FieldAccess, iface *InterfaceType, concrete Type, site callSite) bool {
	errored := c.enforceStructConformance(iface.Name, concrete, fa.Field.Name, site.line, 1)
	rec := c.callSiteOf(n, site.line, site.col)
	rec.IfaceOrigin = iface.Origin
	if _, member := c.memberships[n]; member {
		if c.reportCollectionWithoutImpl(n, iface, concrete) {
			return true
		}
		line, col := nodeLineCol(n.Args[0])
		rec = Recording{Pos: c.recPos(line, col), Kind: RecordingKindOperator, Op: "in", IfaceOrigin: iface.Origin}
	} else if sub := c.subtypeMissing(concrete, iface); sub != nil && !IsSynthesizedLine(n.Line) {
		// `Parse.parse<Port>(text)`: Port has no impl of Parse
		// (subtype_impls.go).
		c.report(subtypeMakesBaseError(n.Line, n.Col, sub, iface, fmt.Sprintf("`%s.%s`", iface.Name, fa.Field.Name)))
		return true
	} else if c.reportSelfUnmet(n, concrete, iface, c.shownInterfaceFor(concrete, iface, false)+"."+fa.Field.Name) {
		return true
	}
	if !c.derivedBodyCall(n) {
		restoreSubjects := c.enterSelfDemandSubjects(site.subjects)
		c.recordConformanceRecording(concrete, iface.Name, rec)
		restoreSubjects()
	}
	c.recordInferredBoundOnTypeParam(concrete, iface.Name)
	c.attachDispatchImpl(fa, iface, concrete)
	return errored
}

// reportSelfUnmet reports, at the call n, that concrete, the self an
// interface's function is called at, has no impl of iface
// (interfaceSelfUnmet), and whether it did: `Hashable.hash(Some(inc))`,
// and `Option.hash(Some(inc))` at a derived block, which writes no
// function whose bounds would check it (recordTypeQualifiedImplDemand).
// by is the call's function as written. A derived body's calls are the
// derive's, which reports such a part at its field (checkDerivedParts,
// jsonFieldGap).
func (c *checker) reportSelfUnmet(n *ast.Call, concrete Type, iface *InterfaceType, by string) bool {
	if IsSynthesizedLine(n.Line) || !c.interfaceSelfUnmet(concrete, iface) {
		return false
	}
	shown := c.shownInterfaceFor(concrete, iface, false)
	c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
		"%s does not implement %s (required by `%s`)", concrete, shown, by)}.WithHint(
		c.boundHelp(concrete, iface)))
	return true
}

// interfaceSelfUnmet reports whether an interface-qualified call's solved
// self can have no impl of iface, which the conformance demand the call
// records would not report: a tuple or function where only an anonymous
// struct or a declared type can implement it (`ToJson.to_json((1, 2))`),
// or a type whose impls of iface are all for other type arguments
// (`ToJson.to_json({1 => 2})`, where std implements it for Map<String, V>
// alone). A named type with no impl at all is left to the demand, which
// DetectMissingImpls reports, and so is an impl whose bounds a type
// argument misses: the bound's demand names that argument.
func (c *checker) interfaceSelfUnmet(concrete Type, iface *InterfaceType) bool {
	concrete = resolveTypeVar(concrete)
	if concrete == nil || iface == nil || ContainsTypeParam(concrete) || containsTypeVar(concrete) {
		return false
	}
	switch concrete.(type) {
	case *InterfaceType, *TypeParam_, *TypeVar:
		return false
	}
	if iface.Name == "Debug" || iface.Name == "Struct" || isStdDistinct(iface) {
		return false
	}
	if isStdInterfaceNamed(iface, "Equatable") || isStdInterfaceNamed(iface, "Hashable") {
		// Std's Equatable and Hashable need equality, which a value
		// holding a function, an Iter or a handle to running state lacks,
		// as `==` says (noEqualityPartWith): `Hashable.hash([inc])` meets
		// List's impl by its receiver, and only its `T: Hashable` bound,
		// which the demand below does not carry to a function, rules it
		// out. A declared type's fields are not searched: the demand
		// reaches that type and reports its missing impl by name.
		if c.holdsNoEqualityOutsideDeclaredTypes(concrete) {
			return true
		}
	}
	if implements, decided := structuralConformance(concrete, iface, func(Type, *InterfaceType) bool { return true }); decided {
		return !implements
	}
	name := interfaceImplName(concrete)
	if name == "" || !c.hasOwnImpl(concrete, iface.Origin, iface.Name) {
		return false
	}
	infos := lookupImplTypeArgSets(name, iface.Name, c.implTypeArgsContext())
	if len(infos) == 0 {
		return false
	}
	for _, info := range infos {
		if info == nil || isReceiverOf(info, concrete, c.implsContext(), c.implTypeArgsContext()) {
			return false
		}
	}
	return true
}

// solveSelfFromTypeQualifier solves the `self` of an interface function a
// type's qualifier reaches (an inherited default, `Pot.zero()` with `fn
// zero() -> self`) at that type, where no argument solved it: the function
// called through a type is the function at that type.
func (c *checker) solveSelfFromTypeQualifier(fa *ast.FieldAccess, ft *FuncType, subs map[*TypeParam_]Type) {
	self := collectTypeParamsByName(ft)["self"]
	if self == nil || subs[self] != nil {
		return
	}
	if q := c.fa.qualifierType(fa); q != nil {
		subs[self] = q
	}
}

// recordCallSelf records self as the `self` type argument
// (Symbol.CallTypeArgs) of the call of an interface function whose callee's
// reference is at pos, where no unification of the arguments solves it:
// the type the call is for (Callee.For), which an instance of the body
// substitutes (CalleeAt). That is, in an interface default, the default's
// own `self` for a bare call of its interface's function
// (sameInterfaceDefaultBareCallType), and an operator interface's
// function called by name, `Add.add(a, b)`, which its operands type
// (finishOperatorInterfaceCall). attachCallTypeArgs keeps it.
func (c *checker) recordCallSelf(pos Pos, self Type) {
	sym := c.fa.References[pos]
	if self == nil || sym == nil || sym.CallTypeArgs["self"] != nil {
		return
	}
	ref := *sym
	ref.CallTypeArgs = make(map[string]Type, len(sym.CallTypeArgs)+1)
	for name, t := range sym.CallTypeArgs {
		ref.CallTypeArgs[name] = t
	}
	ref.CallTypeArgs["self"] = self
	c.fa.References[pos] = &ref
}

// unnamedSelfOf is the interface whose function the call n names through
// that interface (`Unit.symbol<Meters>()`), when the function's signature
// ft names no `self`. The call is generic in that `self` all the same: a
// type argument names the implementor, or inside one of the interface's
// defaults the default's own `self` is, and with neither the call says no
// implementor (checkExistentialSelfCall). Nil for any other call.
func (c *checker) unnamedSelfOf(n *ast.Call, ft *FuncType) *InterfaceType {
	iface := c.throughInterface(n)
	if iface == nil || ft == nil {
		return nil
	}
	// The function as the interface declares it: the call's own ft may be
	// an impl's, chosen by the arguments or the expected type
	// (selectCallImpl), whose `-> Num` stands for `-> self`.
	if declared := interfaceMethodFuncType(iface, n.Func.(*ast.FieldAccess).Field.Name); declared != nil {
		ft = declared
	}
	if typeMentionsParam(ft, iface.SelfParam) {
		return nil
	}
	return iface
}

// throughInterface is the interface the call n is written through
// (`Display.to_string(x)`, `Unit.symbol<Meters>()`) when it names one of
// that interface's functions; nil for any other call, one written through
// an implementor or a type parameter included.
func (c *checker) throughInterface(n *ast.Call) *InterfaceType {
	if n == nil {
		return nil
	}
	fa, ok := n.Func.(*ast.FieldAccess)
	if !ok || c.calleeInterface(n.Func) == nil {
		return nil
	}
	iface, ok := interfaceObjectType(c, fa.Object, nil)
	if !ok || iface == nil || iface.SelfParam == nil {
		return nil
	}
	return iface
}

// callIsGeneric reports whether a call of ft solves type parameters: its
// signature names one, or the call names an interface's function through
// the interface, which is generic in `self` even where its signature names
// none (unnamedSelfOf). n is nil for a pipe stage that is no call.
func (c *checker) callIsGeneric(n *ast.Call, ft *FuncType) bool {
	if ContainsTypeParam(ft.Return) || slices.ContainsFunc(ft.Params, ContainsTypeParam) {
		return true
	}
	return n != nil && c.unnamedSelfOf(n, ft) != nil
}

// callTypeParams is the type parameters the explicit type arguments of the
// call n bind, in the order the call writes them (spec §5
// *Locally-determined bindings and turbofish*, §8 *Calls and
// qualification*), and whether they are a type's own, which take their
// declared defaults (§4 *Default type arguments*). callee is the function
// the call reaches or, for a construction, the type it builds.
//
//   - A constructor takes its type's own parameters in declaration order: a
//     distinct type's (`Tagged<String>(("n", "x"))`), a struct's call form
//     (`Box<Int>({v: 1})`), and a variant's, which are its enum's
//     (`Err<Int, String>("x")`, `Holder.Rec<Int>({value: 1})`).
//   - A call through an interface (throughInterface) takes the implementor
//     first, its `self` whether or not the signature names it, then the
//     function's own type parameters (`Conv.conv<Money, Int>(5)` for `fn
//     conv<U>(u: U)`). A generic interface's own parameters are not among
//     them: the type `self` names determines them
//     (`Parse.parse<Int>(text)`).
//   - Any other declared function takes its own type parameters in
//     first-appearance order across the signature (params then return),
//     which equals declaration order for all but exotic out-of-order
//     signatures (`fn f<B, A>(x: A) -> B`).
//   - A function value (a parameter, a field, a binding, a lambda or a
//     partial bound to a name, an expression) takes none: a value is never
//     generic, so the type parameters its type names are the enclosing
//     declaration's, which a call cannot rebind.
func (c *checker) callTypeParams(n *ast.Call, callee Type) (tps []*TypeParam_, ofType bool) {
	if defs, ok := typeParamDefsOf(callee); ok {
		return defs, true
	}
	ft, _ := callee.(*FuncType)
	if ft == nil {
		return nil, false
	}
	if c.calleeIsPositionalVariant(n.Func, ft) {
		if et, ok := ft.Return.(*EnumType); ok {
			return et.TypeParamDefs, true
		}
	}
	if c.calleeIsNamelessValue(n.Func) {
		return nil, false
	}
	if ci := c.calleeOf(n.Func); ci.params != nil && !ci.declared {
		return nil, false
	}
	tps = collectOrderedTypeParams(ft)
	if iface := c.calleeInterface(n.Func); iface != nil {
		tps = slices.DeleteFunc(tps, func(tp *TypeParam_) bool {
			return slices.Contains(iface.TypeParamDefs, tp)
		})
	}
	if it := c.throughInterface(n); it != nil {
		own := slices.DeleteFunc(tps, func(tp *TypeParam_) bool { return tp == it.SelfParam })
		tps = append([]*TypeParam_{it.SelfParam}, own...)
	}
	return tps, false
}

// typeParamDefsOf is the type parameters of a struct, distinct type or enum,
// the types a construction builds, and false for any other type.
func typeParamDefsOf(t Type) ([]*TypeParam_, bool) {
	switch t := t.(type) {
	case *StructType:
		if t != nil {
			return t.TypeParamDefs, true
		}
	case *DistinctType:
		if t != nil {
			return t.TypeParamDefs, true
		}
	case *EnumType:
		if t != nil {
			return t.TypeParamDefs, true
		}
	}
	return nil, false
}

// bindTypeArgs binds in subs the type parameters the explicit type
// arguments of the call n name (callTypeParams), then a generic
// interface's own parameters from the `self` they name
// (solveInterfaceArgs), and reports whether they failed. callee is the
// function the call reaches or the type a construction builds. A call
// writes one type argument per type parameter; a call through an interface
// may write the implementor alone and leave the function's own to its
// arguments (`Conv.conv<Money>(5)`), and a construction may leave out the
// type's parameters that declare a default, which then take it, as a
// written type does. Any other count is the error that says what the
// callee takes, and a function with no type parameters, a function value
// among them, and a type with none take none. A type argument that names
// no type is the error an annotation naming it gives (`unknown type
// "Nope"`). Each is reported once, here, and on either the call has no
// type, as a binding annotated with an unknown name has none, so nothing
// that reads its result reports again. Every form of call reaches this one
// function: a generic call, a pipe stage, a call of a function with no
// type parameters, and every construction (constructorInstance).
func (c *checker) bindTypeArgs(n *ast.Call, callee Type, subs map[*TypeParam_]Type) (failed bool) {
	if n == nil || n.TypeArgs == nil || callee == nil {
		return false
	}
	if ft, isFn := callee.(*FuncType); isFn && ft == nil {
		return false
	}
	tps, ofType := c.callTypeParams(n, callee)
	through := c.throughInterface(n)
	fewest := len(tps)
	if ofType {
		fewest = slices.IndexFunc(tps, func(tp *TypeParam_) bool { return tp.Default != nil })
		if fewest < 0 {
			fewest = len(tps)
		}
	}
	counted := fewest <= len(n.TypeArgs) && len(n.TypeArgs) <= len(tps) || through != nil && len(n.TypeArgs) == 1 && len(tps) > 1
	if !counted {
		msg := fmt.Sprintf("expected %d type argument(s), got %d", len(tps), len(n.TypeArgs))
		if through != nil && len(tps) > 1 {
			msg = fmt.Sprintf("expected 1 or %d type argument(s), got %d", len(tps), len(n.TypeArgs))
		} else if fewest < len(tps) {
			msg = fmt.Sprintf("expected %d to %d type argument(s), got %d", fewest, len(tps), len(n.TypeArgs))
		}
		c.report(errAt(n, msg))
		failed = true
	}
	for i, ta := range n.TypeArgs {
		resolved, err := ResolveTypeExpr(ta, c.reg, c.fnTypeParams, c.fa)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				c.report(te)
			}
			failed = true
			continue
		}
		if resolved != nil && counted && subs != nil {
			subs[tps[i]] = resolved
		}
	}
	if subs == nil {
		return failed
	}
	if ofType && counted {
		for _, tp := range tps[len(n.TypeArgs):] {
			subs[tp] = tp.Default
		}
	}
	c.solveInterfaceArgs(c.calleeInterface(n.Func), subs)
	return failed
}

// constructorInstance is the instance of decl, the struct, distinct type or
// enum a construction n builds, at the construction's explicit type
// arguments (bindTypeArgs): `Tagged<String>(("n", "x"))` builds a
// `Tagged<String>`, which the argument is then checked against. With no
// type arguments it is decl. failed reports type arguments bindTypeArgs
// refused, and reported: the construction then has no type.
func (c *checker) constructorInstance(n *ast.Call, decl Type) (inst Type, failed bool) {
	if n == nil || n.TypeArgs == nil {
		return decl, false
	}
	subs := map[*TypeParam_]Type{}
	if c.bindTypeArgs(n, decl, subs) {
		return nil, true
	}
	defs, _ := typeParamDefsOf(decl)
	if len(defs) == 0 {
		return decl, false
	}
	args := make([]Type, len(defs))
	for i, d := range defs {
		args[i] = subs[d]
	}
	return instantiateNominal(decl, args), false
}

// paramsMention reports whether p occurs in any of params.
func paramsMention(params []Type, p *TypeParam_) bool {
	for _, t := range params {
		if typeMentionsParam(t, p) {
			return true
		}
	}
	return false
}

// attachReturnSelf records a return-only self's solved type on a per-site copy
// of the method reference. See Symbol.ReturnSelf.
func (c *checker) attachReturnSelf(fa *ast.FieldAccess, concrete Type) {
	if fa.Field == nil {
		return
	}
	pos := Pos{Line: fa.Field.Line, Col: fa.Field.Col}
	existing := c.fa.References[pos]
	if existing == nil {
		return
	}
	ref := *existing
	ref.ReturnSelf = concrete
	c.fa.References[pos] = &ref
}

// containsForeignTypeParam is ContainsTypeParam with the ONE type parameter that
// is an answer rather than a hole excluded: the enclosing declaration's own.
//
// The two are the same question asked from two positions. ContainsTypeParam is
// a pure function of a type and cannot know which declaration is being checked,
// so it is right for every caller that has no scope. This one has `c`, and
// `c.fnTypeParams` is the map checkFunc built from the signature currently being
// checked — the same map `instantiateUnboundCalleeParams` is handed to decide
// which surviving parameters must NOT be turned into fresh inference variables.
// So the two uses agree on scope by construction rather than by a second copy of
// the rule.
//
// IDENTITY, NOT SPELLING. The membership test is pointer equality against the
// entry under the same name, which is `recordInferredBoundOnTypeParam`'s own
// rule one function below ("the identity check is pointer equality against
// c.fnTypeParams"). A name test would readmit exactly the confusion this fixes:
// a callee's `T` and an enclosing `T` are two declarations' parameters and share
// nothing but a letter.
func (c *checker) containsForeignTypeParam(t Type) bool {
	return containsTypeParamExcept(t, c.fnTypeParams)
}

// containsTypeParamExcept is ContainsTypeParam with an exemption set: it
// reports whether t is written with a type parameter that is not own's
// entry under its name.
func containsTypeParamExcept(t Type, own map[string]*TypeParam_) bool {
	return typeHoldsOutsideVars(t, func(p Type) bool {
		tp, ok := p.(*TypeParam_)
		return ok && own[tp.Name_] != tp
	})
}

// recordInferredBoundOnTypeParam notes that the ENCLOSING generic function's own
// type parameter was used at `ifaceName`'s bound, for a consumer that compiles
// the body rather than walking it.
//
// # `Debug` only, and the restriction is the soundness argument
//
// Inferring a bound nobody wrote is sound exactly when it can reject nothing
// that would otherwise be accepted. `Debug` has that property and no other
// interface here does: every type implements it, with a block or by its
// shape, and `typeImplementsInterface` above answers TRUE for
// `Debug` at every concrete type and every bare type variable, so a `Debug`
// bound constrains nothing. Inferring `Display` from `Display.to_string(x)`
// would be the opposite: it would turn `fn f<T>(x: T)` called at a type with no
// `impl Display` from a call-site error into a DECLARATION error, moving a
// diagnostic a programmer can act on.
//
// `Struct` is deliberately excluded even though it is also predicate-decided:
// it is satisfied by every struct and by NOTHING ELSE, so a `Struct` bound does
// reject things and inferring one would change what checks.
//
// # It records rather than enforces, and those are separate fields
//
// Nothing here touches `ft.WhereBounds`, which is where a bound failure would
// come from, and nothing in this package reads what this writes. So an entry
// cannot make a program fail to check — which is the property that lets this run
// on every body rather than behind a flag.
//
// The type parameter must be the ENCLOSING function's own. `subs[SelfParam]` is
// whatever `self` SOLVED to, and inside a generic body that may be a callee's
// parameter as easily as this function's; keying a callee's `T` to this
// declaration node would attribute a bound to the wrong function. The identity
// check is pointer equality against `c.fnTypeParams`, which is exactly the map
// `checkFunc` built from this body's own signature.
func (c *checker) recordInferredBoundOnTypeParam(concrete Type, ifaceName string) {
	if ifaceName != "Debug" || c.currentFnDecl == nil || len(c.currentFnDecl.TypeParams) == 0 {
		return
	}
	tp, isParam := concrete.(*TypeParam_)
	if !isParam || tp.Name_ == "" || tp.Name_ == "self" {
		return
	}
	if c.fnTypeParams[tp.Name_] != tp {
		return
	}
	c.fa.RecordInferredTypeParamBound(c.currentFnDecl, tp.Name_, ifaceName)
}

// typeImplementsInterface reports whether `concrete` has an `impl iface for X`
// declaration recorded in any of the impls tables the checker consults
// (file-local + stdlib). Skips the check when concrete still has TypeParams
// or TypeVars — leftover inference bits get a free pass and downstream
// checks surface the real mismatch.
func typeImplementsInterface(c *checker, concrete Type, iface *InterfaceType, site Recording) bool {
	if iface == nil {
		return true
	}
	// Universal Debug: every type implements it, with a block of it or by
	// its shape (noImplUse). Treat the interface-bound / conformance check as
	// always satisfied — for concrete types AND bare type variables —
	// without recording a manifest demand (the eager registration covers
	// Debug independent of the demanded set; see RegisterImplsFromManifest).
	// Every other interface stays demand-driven and enforced.
	if iface.Name == "Debug" {
		return true
	}
	if dt := subtypeOf(concrete); dt != nil && dt.Inner != nil {
		// A subtype has its parent's impls, save one that makes a
		// value of its type (subtype_impls.go).
		if subtypeLacksImpl(dt, iface) {
			return false
		}
		return typeImplementsInterface(c, DistinctInner(dt), iface, site)
	}
	if c != nil && !c.closing && containsTypeVar(concrete) {
		c.openBounds = append(c.openBounds, openBound{t: concrete, meets: func(closed Type) bool {
			return typeImplementsInterface(c, closed, iface, site)
		}})
	}
	if ContainsTypeParam(concrete) {
		return true
	}
	// Universal struct interface: `Struct` is satisfied structurally by every
	// struct — named or anonymous — and by nothing else. Like Debug, conformance
	// is decided by a predicate rather than a registered impl, so no manifest
	// demand is recorded (the host-backed `update` default covers every struct
	// receiver at runtime via dispatchShim's default fallback). A non-struct
	// here yields the bound's "X does not implement Struct" error.
	if iface.Name == "Struct" {
		return isStructShaped(concrete)
	}
	// Universal distinct interface: `Distinct<T>` is satisfied by every
	// distinct type wrapping exactly T, decided the same way (distinct_self.go).
	// Inside a default bounded by `where self: Distinct<T>`, `self` has it.
	if isStdDistinct(iface) {
		if c != nil && c.isDefaultSelfValue(concrete) && c.distinctSelfBound() != nil {
			return true
		}
		return c.distinctSatisfies(concrete, iface)
	}
	if iface.Name == "Display" {
		implements, decided := structuralDisplay(concrete, func(p Type) bool {
			return typeImplementsInterface(c, p, iface, site)
		})
		if decided {
			return implements
		}
	}
	if iface.Name == "Comparable" {
		implements, decided := structuralComparable(concrete, func(p Type) bool {
			return typeImplementsInterface(c, p, iface, site)
		})
		if decided {
			return implements
		}
	}
	// A function, an Iter or a handle to running state has no equality, and
	// so no order, nor does a value with no impl of its own that holds one
	// (equality_domain.go). Equatable and Hashable are decided by the same
	// rule below (structuralEqualityConformance).
	if iface.Name == "Comparable" {
		if _, none := c.noEqualityPart(concrete, map[Type]bool{}); none {
			return false
		}
	}
	// A tuple, an anonymous struct or a function has no impls of its own
	// (structural_bounds.go).
	if implements, decided := structuralConformance(concrete, iface, func(p Type, need *InterfaceType) bool {
		return typeImplementsInterface(c, p, need, site)
	}); decided {
		return implements
	}
	// A declared type with equality and no Equatable or Hashable of its
	// own meets either bound structurally (structural_bounds.go).
	if implements, decided := structuralEqualityConformance(concrete, iface, c.ownEquality, func(p Type) bool {
		return typeImplementsInterface(c, p, iface, site)
	}); decided {
		return implements
	}
	concreteName := interfaceImplName(concrete)
	if concreteName == "" {
		return true
	}
	if c.implementsOnlyByConstruction(concrete, iface.Name, iface.Origin) {
		// An opaque type's provided `OptionFrom` outside its file
		// (opaque_bounds.go).
		return false
	}
	for _, table := range c.implsContext() {
		names, ok := table.Impls[concreteName]
		if !ok || !names[iface.Name] {
			continue
		}
		// The recorded impl must name the SAME interface declaration the
		// bound does; a same-named interface from another file is another
		// interface. See interface_identity.go.
		if !table.namesInterface(concreteName, iface.Name, iface.Origin) {
			continue
		}
		if c != nil && !c.implReceiverMatches(concrete, iface.Name) {
			return false
		}
		if c != nil && c.fa != nil {
			c.fa.RecordManifest(concreteName, iface.Name, site.demand("", iface.Origin))
		}
		return true
	}
	return false
}

// implReceiverMatches reports whether concrete's own impl of ifaceName
// (implOfReceiver) matches it, bounds included.
func (c *checker) implReceiverMatches(concrete Type, ifaceName string) bool {
	if c == nil {
		return true
	}
	info := implOfReceiver(concrete, ifaceName, c.implsContext(), c.implTypeArgsContext())
	if info == nil {
		return true
	}
	return implReceiverMatches(info, concrete, c.implsContext(), c.implTypeArgsContext())
}

// registerArgSlotHint registers a synthetic Symbol at an argument's
// position so hover reveals which call parameter it's filling. Used for
// literals and placeholders — anything that wouldn't otherwise produce
// useful hover info. Identifiers and complex expressions are skipped
// (their own hover is more relevant).
//
// The Span field is set to the literal's source-text length so hover
// fires across the whole token (e.g. all three columns of `100`), not
// just the first character matching the synthetic symbol's Name.
func (c *checker) registerArgSlotHint(arg ast.Node, funcNode ast.Node, paramIdx int, paramTy Type) {
	// NamedArg key: register a Reference at the `name:` token's position
	// using the param's declared type looked up by name (not by paramIdx,
	// since named args may be out of positional order). Then recurse into
	// the inner Value to handle a literal or placeholder there too.
	if na, ok := arg.(*ast.NamedArg); ok {
		keyIdx := c.callParamIndex(funcNode, na.Name)
		keyTy := paramTy
		if keyIdx >= 0 {
			if sym, ok := c.callFuncSym(funcNode); ok {
				if ft, ok := sym.Type.(*FuncType); ok && keyIdx < len(ft.Params) {
					keyTy = ft.Params[keyIdx]
				}
			}
		}
		if keyTy != nil && na.Line > 0 {
			hint := &Symbol{
				Name: na.Name,
				Kind: SymbolArgHint,
				Pos:  Pos{Line: na.Line, Col: na.Col},
				Type: keyTy,
				Span: len(na.Name),
			}
			// A punned argument, `status:`, is one name that is both the
			// label and a read of the variable: References keeps the read,
			// and the label goes beside it in PunnedFieldLabels, as a
			// punned struct field's does.
			if id, ok := na.Value.(*ast.Ident); ok && id.Line == na.Line && id.Col == na.Col {
				c.fa.setPunnedFieldLabel(hint.Pos, hint)
			} else {
				c.fa.References[hint.Pos] = hint
			}
		}
		// Recurse into the value with the looked-up slot so a literal
		// (e.g. `10` in `timeout: 10`) hovers as the named param, not
		// the positional slot the named arg happens to occupy.
		innerIdx := keyIdx
		if innerIdx < 0 {
			innerIdx = paramIdx
		}
		c.registerArgSlotHint(na.Value, funcNode, innerIdx, keyTy)
		return
	}
	if paramTy == nil {
		return
	}
	var line, col, span int
	switch a := arg.(type) {
	case *ast.Placeholder:
		line, col, span = a.Line, a.Col, 1
	case *ast.IntLit:
		line, col, span = a.Line, a.Col, len(a.Decimal())
		if a.Lexeme != "" {
			span = len(a.Lexeme)
		}
	case *ast.FloatLit:
		line, col, span = a.Line, a.Col, len(fmt.Sprintf("%g", a.Value))
	case *ast.DecimalLit:
		line, col, span = a.Line, a.Col, len(a.Lexeme)
	case *ast.PercentLit:
		line, col, span = a.Line, a.Col, len(a.Lexeme)
	case *ast.CodepointLit:
		line, col, span = a.Line, a.Col, len(a.Lexeme)+2 // include quotes
	case *ast.StringLit:
		line, col, span = a.Line, a.Col, len(a.Value)+2 // include quotes
	default:
		return
	}
	if prev := c.fa.References[Pos{Line: line, Col: col}]; prev != nil && prev.Kind != SymbolArgHint && prev.Kind != SymbolLiteral {
		// The hint replaces the literal's own hover (registerLiteralHover),
		// which a call that hints after checking its operands made first.
		// A literal the checker wrote at the position of a name it also
		// wrote (an Html template slot's attribute name, at its call's
		// callee): the hint is for hover only and never replaces the
		// name's reference, which the call's callee is classified from.
		return
	}
	c.fa.References[Pos{Line: line, Col: col}] = &Symbol{
		Name: c.callParamName(funcNode, paramIdx),
		Kind: SymbolArgHint,
		Pos:  Pos{Line: line, Col: col},
		Type: paramTy,
		Span: span,
	}
}

// callFuncSym returns the Reference symbol for a call's function node.
func (c *checker) callFuncSym(funcNode ast.Node) (*Symbol, bool) {
	var pos Pos
	switch fn := funcNode.(type) {
	case *ast.Ident:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.FieldAccess:
		if fn.Field != nil {
			pos = Pos{Line: fn.Field.Line, Col: fn.Field.Col}
		}
	default:
		return nil, false
	}
	sym, ok := c.fa.References[pos]
	if !ok {
		return nil, false
	}
	if sym.Resolved != nil {
		return sym.Resolved, true
	}
	return sym, true
}

// callParamIndex returns the slot index of the parameter named `name` in
// the function being called via funcNode. Returns -1 when not found.
func (c *checker) callParamIndex(funcNode ast.Node, name string) int {
	for i, p := range c.calleeParams(funcNode) {
		if p.Name == name {
			return i
		}
	}
	return -1
}

// callParamName returns the parameter name at slot `paramIdx` for the
// function being called via `funcNode` (an Ident, TypeIdent, or FieldAccess).
// Returns "_" when no name is available.
func (c *checker) callParamName(funcNode ast.Node, paramIdx int) string {
	params := c.calleeParams(funcNode)
	if paramIdx >= 0 && paramIdx < len(params) {
		return params[paramIdx].Name
	}
	return "_"
}

// checkTupleDistinctArgs checks the call by name of dt, a type over the
// tuple inner or a subtype of it: one value, a tuple whose type unifies
// with inner, `Pair((1, "x"))`, or the tuple's elements, `Pair(1, "x")`.
// The one argument of a type with a rule in its chain is its call form's,
// which the caller checks (checkDistinctCtorCall).
func (c *checker) checkTupleDistinctArgs(n *ast.Call, dt *DistinctType, inner *TupleType) {
	c.recordPositional(n, false)
	// Call-form: exactly one arg whose type matches the inner tuple type.
	if len(n.Args) == 1 {
		argTy := c.checkNodeExpecting(n.Args[0], inner)
		argLine, argCol := nodeLineCol(n.Args[0])
		if argTy != nil && c.argMatchesParam(argTy, inner, c.site(argLine, argCol, RecordingKindCallSite)) {
			return
		}
		// If the user passed a tuple-typed arg, they're in call-form: surface
		// the unify error so the diagnostic points at the actual element-type
		// mismatch rather than misleadingly blaming arity (the user did pass
		// exactly one argument).
		if _, isTuple := resolveTypeVar(argTy).(*TupleType); isTuple {
			if err := c.unify(inner, argTy, nil); err != nil {
				c.report(errAt(n.Args[0], err.Error()))
			}
			return
		}
		// Single non-tuple arg.
		if argTy != nil {
			is, over := declaredOver(dt, inner)
			c.addMismatch(argLine, argCol, inner, argTy, c.typef("%s "+is+" %s, got %s", dt.Name, over, argTy))
		}
		return
	}

	// Several arguments: the tuple's elements, `Pair(1, "x")`, one per
	// element and each checked against its element type. For a type with a
	// rule in its chain they are the parts of a literal of it, checked when
	// the program is compiled as `Asc((1, 2))` is (checkLiteralRule).
	if len(n.Args) == len(inner.Elems) {
		fits := true
		for i, arg := range n.Args {
			want := inner.Elems[i]
			argTy := c.checkNodeExpecting(arg, want)
			line, col := nodeLineCol(arg)
			if argTy == nil {
				fits = false
			} else if !c.argMatchesParam(argTy, want, c.site(line, col, RecordingKindCallSite)) {
				fits = false
				c.addMismatch(line, col, want, argTy, c.typef("element %d of %s: expected %s, got %s", i+1, dt.Name, want, argTy))
			}
		}
		if fits && IsSubtype(dt) {
			c.checkLiteralRule(n, dt, c.firstNonLiteralPart(n.Args), nil)
		}
		return
	}
	for _, arg := range n.Args {
		c.checkNode(arg)
	}
	is, over := declaredOver(dt, inner)
	c.report(arityError(n, n.Args, len(inner.Elems), 0, fmt.Sprintf(
		"%s %s %s, a tuple of %d elements; got %d", dt.Name, is, over, len(inner.Elems), len(n.Args))).WithHint(fmt.Sprintf(
		"build it from the elements, `%s(a, b)`, or from a tuple, `%s((a, b))`", dt.Name, dt.Name)))
}

// checkStructCallForm validates a call to a nominal struct constructor
// (`Foo({a: 1, b: "x"})`), the parallel to the literal-attach form
// `Foo{a: 1, b: "x"}`. The single argument is either an anonymous struct
// LITERAL or an expression whose inferred type is an anonymous struct —
// `Foo(defaults())`, `Foo(m)` — and either way its fields must shape-match
// the nominal struct: every field name must exist on the struct, every
// supplied type must match the declared field type, and every required
// (non-defaulted) field must be supplied. Anything else — wrong arg count,
// an argument that is not a record at all, unknown field, missing required
// field, mismatched field type — is a type error.
//
// This is the only place anon-struct -> nominal-struct coercion happens,
// and it is keyed on the CALL. `let f: Foo = {a: 1, b: "x"}` does NOT
// auto-coerce; an annotation is not a construction and the broader form
// stays out of scope.
//
// For generic structs (`type Box<T> { v: T }`), type parameters are
// inferred by unifying declared field types against the supplied values'
// types, mirroring how `Box{v: 1}` (literal-attach) infers `Box<Int>`.
// The returned StructType carries the inferred TypeArgs.
func (c *checker) checkStructCallForm(n *ast.Call, st *StructType, expected Type) Type {
	c.recordPositional(n, false)
	c.checkOpaqueStructCall(n, st)
	if c.reportNamedCtorArgs(n.Args, fmt.Sprintf(structCallFormNameHint, st.Name, st.Name)) {
		return st
	}
	st, built, ok := c.structCallTarget(n, st)
	if !ok {
		c.checkArgs(n.Args)
		return nil
	}
	if len(n.Args) != 1 {
		// Still walk args so nested expressions get checked.
		for _, arg := range n.Args {
			c.checkNode(arg)
		}
		c.report(arityError(n, n.Args, 1, 0, fmt.Sprintf(
			"%s takes 1 argument, got %d; expected %s({...}) with the struct's fields",
			st.Name, len(n.Args), st.Name)))
		return built
	}
	return c.structCallFormArg(n, n.Args[0], st, built, expected, "(...)")
}

// structCallTarget is what the call form n of the struct st checks its
// record against, fields, and builds, built: st, or, where n names type
// arguments (`Box<Int>({v: 1})`), the instance's fields
// (structInstanceView) and the instance. ok is false when the type
// arguments are refused, which constructorInstance reports.
func (c *checker) structCallTarget(n *ast.Call, st *StructType) (fields, built *StructType, ok bool) {
	inst, failed := c.constructorInstance(n, st)
	if failed {
		return nil, nil, false
	}
	if view := structInstanceView(inst.(*StructType)); view != nil && n.TypeArgs != nil {
		return view, inst.(*StructType), true
	}
	return st, st, true
}

// structCallFormArg checks arg, the one argument of the call form n of the
// struct st, which builds built (st, or the instance n's type arguments
// name): the argument of the prefix call, `Span({...})`, and for a validated
// struct the value piped into the stage, `{...} |> Span()`, which is that
// argument (spec §8 *Pipes*). call is what follows the name as the program
// wrote it, `(...)` or, piped, `()`. It checks arg itself, so its caller has
// not.
//
// The argument is a struct literal, or a value whose type is an anonymous
// struct. Only an anonymous-struct literal (a StructLit with no TypeName)
// gives the per-field source positions the diagnostics want.
func (c *checker) structCallFormArg(n *ast.Call, arg ast.Node, st, built *StructType, expected Type, call string) Type {
	lit, isLit := arg.(*ast.StructLit)
	if isLit && lit.TypeName == nil {
		ty := c.checkStructLitAgainstStruct(lit, st, st.Name, false, expected)
		if built != st {
			ty = built
		}
		c.fa.recordExprType(lit, ty)
		return ty
	}
	// Non-literal argument — accepted when its inferred type is an
	// AnonStructType whose shape matches, which is what makes
	// `MyApp(defaults())` work alongside `MyApp({...})`. Construction
	// reads the argument's fields by name, fills declared defaults and
	// brands the result with the module-qualified name, so field ORDER is
	// irrelevant and the nominal identity is the declared type's.
	//
	// What it gives up is per-field source positions: an `*AnonStructType`
	// carries field names and types but no `Pos`, so every diagnostic
	// below points at the ARGUMENT rather than at the offending field.
	// The field NAME stays in every message, which is the part a reader
	// acts on; the column is the part that degrades.
	argTy := c.checkNode(arg)
	if argTy == nil {
		// The argument has an error of its own (`Span(nope)`), and no type
		// to say anything more about.
		return built
	}
	// The argument's shape is tested first: a value that is no record is
	// refused as no record, `Span(5)` as `Point(5)` and `Amount.Span(5)`
	// are, whatever rule the struct has.
	anon, isRecord := resolveTypeVar(argTy).(*AnonStructType)
	if st.Rule != "" && !IsSynthesizedLine(n.Line) {
		if sameNominal(resolveTypeVar(argTy), st) {
			// `Span(s)` with s a Span: the value is one already, and no
			// record for `Span.option_from` to check.
			c.report(callFormNotNeeded(arg, argTy, callSpelling{label: st.Name, call: call}, ""))
			return st
		}
		if isRecord {
			// A subtype's rule is checked on a literal only
			// (subtype_check.go).
			c.report(validatedStructNeedsLiteral(arg, st, st.Name))
			return st
		}
	} else if isRecord {
		if ty := c.checkAnonStructTypeAgainstStruct(arg, anon, st); built == st {
			return ty
		}
		return built
	}
	c.addErrorAt(arg, fmt.Sprintf(
		"%s expects an anonymous struct literal {...} matching its fields, got %s",
		st.Name, formatTypeForError(argTy)))
	return built
}

// checkOpaqueStructCall rejects the call form of an opaque struct
// (`Foo({...})`, `{...} |> Foo()`) outside its file: construction there
// would expose the field representation, so the type's file provides a
// constructor function instead. Mirrors the StructLit branch in
// checkStructLit and checkOpaqueConstructor for distinct types.
func (c *checker) checkOpaqueStructCall(n *ast.Call, st *StructType) {
	line, col := n.Line, 1
	if ti, ok := n.Func.(*ast.TypeIdent); ok {
		line, col = ti.Line, ti.Col
	}
	c.refuseOpaqueConstruction(line, col, st, "")
}

// checkPipedStructCallForm is checkStructCallForm for a pipe stage,
// `{x: 1} |> Point()`: the piped value is the record, and the call takes no
// argument of its own. The pipe left the value unchecked (stageChecksHead),
// and structCallFormArg checks it as the prefix call's argument, so `x |>
// Point()` answers as `Point(x)` does: a literal piped in is checked against
// the struct's fields and its rule, and a computed record is matched by its
// type or refused. A path that does not reach that check checks the value as
// itself.
func (c *checker) checkPipedStructCallForm(call *ast.Call, piped ast.Node, st *StructType, expected Type) Type {
	c.recordPositional(call, true)
	c.checkOpaqueStructCall(call, st)
	if len(call.Args) != 0 {
		c.checkNode(piped)
		for _, arg := range call.Args {
			c.checkNode(arg)
		}
		at := operandPos(call.Args[0], call.Line, call.Col)
		c.addError(at.Line, at.Col, fmt.Sprintf(
			"%s takes the piped record as its only argument, got %d more",
			st.Name, len(call.Args)))
		return nil
	}
	st, built, ok := c.structCallTarget(call, st)
	if !ok {
		c.checkNode(piped)
		return nil
	}
	return c.structCallFormArg(call, piped, st, built, expected, "()")
}

// checkAnonStructTypeAgainstStruct validates a NON-LITERAL argument whose
// inferred type is an anonymous struct against the target nominal struct's
// field shape. It is checkStructLitAgainstStruct's twin, and the rules
// it applies are deliberately the same ones: every supplied field must
// exist on the struct, every supplied type must satisfy the declared type,
// and every field the argument omits must carry a declared default.
//
// The differences from the literal twin are exactly two, and both follow
// from having a TYPE rather than syntax:
//
//   - No positions. `*AnonStructType` has field names and field types and
//     no `Pos`, so every diagnostic stands on `at`'s extent, the whole
//     argument expression. Field names are still named.
//   - No expected-type push and no hover symbols. There is no field VALUE
//     node here to check against the declared type or to register, because
//     the fields were checked wherever the value was built. Lambda field
//     params are inferred at that site, not this one.
//
// Generic inference mirrors the twin: declared field types unify against
// the supplied field types and the returned StructType carries the solved
// TypeArgs, so `Box(recordOfInt)` is `Box<Int>` the way `Box({v: 1})` is.
func (c *checker) checkAnonStructTypeAgainstStruct(at ast.Node, anon *AnonStructType, st *StructType) Type {
	subs := map[*TypeParam_]Type{}
	canInferArgs := len(st.TypeParamDefs) > 0 && len(st.TypeArgs) == 0

	line, col := startOf(at)

	provided := make(map[string]bool, len(anon.Fields))
	for _, f := range anon.Fields {
		declared, found := findFieldType(st.Fields, f.Name)
		if !found {
			c.addErrorAt(at, fmt.Sprintf(
				"%s has no field '%s'", st.Name, f.Name))
			continue
		}
		provided[f.Name] = true
		if f.Type == nil || declared == nil {
			continue
		}
		if canInferArgs {
			_ = c.unifyInto(declared, f.Type, subs)
			continue
		}
		if !c.argMatchesParam(f.Type, declared, c.site(line, col, RecordingKindInterfaceTypedParam)) {
			c.report(errAt(at, c.typef("field '%s' of %s: expected %s, got %s", f.Name, st.Name, declared, f.Type)).WithHint(c.mismatchHint(declared, f.Type)))
		}
	}

	for _, sf := range st.Fields {
		if provided[sf.Name] || sf.HasDefault {
			continue
		}
		c.report(errAt(at, fmt.Sprintf(
			"missing field '%s' of %s", sf.Name, st.Name)).coded(MissingFieldCode, sf.Name))
	}

	if canInferArgs && len(subs) > 0 {
		args := make([]Type, len(st.TypeParamDefs))
		for i, def := range st.TypeParamDefs {
			if t, ok := subs[def]; ok {
				args[i] = t
			} else {
				args[i] = def
			}
		}
		return &StructType{
			Origin:        st.Origin,
			Name:          st.Name,
			TypeArgs:      args,
			Fields:        st.Fields,
			TypeParams:    st.TypeParams,
			TypeParamDefs: st.TypeParamDefs,
		}
	}
	return st
}

// checkStructLitAgainstStruct IS THE VALIDATOR for a struct literal checked
// against a nominal struct, for both spellings that reach one: the
// literal-attach form `Cfg{port: 80}` and the constructor-call record form
// `Cfg({port: 80})`. It validates the field NAMES, checks each field VALUE
// through `argMatchesParam`, requires every field that carries no default,
// infers the struct's type arguments when the site supplies none, and returns
// the struct instantiated with whatever it solved.
//
// Routing both spellings through one validator is what keeps them in
// agreement. Without it, the literal-attach form would accept
// `Point{x: "s", y: 1}` where `x: Int`, an unknown field, or a missing field,
// while the constructor-call form refused all of them.
//
// `argMatchesParam` is why this stays lenient: it is the same rule struct
// updates, constructor calls and field defaults use, reaching
// `ifaceParamAdmits` for an interface-typed field. It admits a `Debug` or
// `Display` field holding an Int, an `Iter<Int>` field holding a list, a
// universal `Struct` field, an untyped empty list at `List<Int>`, a lambda at
// a function-typed field, `None` at `Option<Int>`, an anonymous-struct field,
// and a generic `T` field. A bare `TypesEqual` would reject most of them.
// It refuses `f: Float` given an Int (`expected Float, got Int`), as every
// other position in the language does.
//
// expected is the type the literal's own position expects, nil for none
// and for a patch, which steers the check of a field the values have not
// solved (expectedStructArgs). owner is the type the messages name: st's
// name, or the `type` over st the literal builds (`Admin{...}` with `type
// Admin User`, checkDistinctStructLit).
func (c *checker) checkStructLitAgainstStruct(lit *ast.StructLit, st *StructType, owner string, patch bool, expected Type) Type {
	if st.Rule != "" {
		defer c.checkStructSubtypeLit(lit, st, patch)
	}
	if len(lit.Positional) > 0 {
		var result Type
		if len(st.TypeParamDefs) == 0 || len(st.TypeArgs) > 0 {
			result = st
		}
		return c.checkPositionalStructLit(lit, canonicalStructForFieldAccess(c, st).Fields, result)
	}
	// Mirror checkStructLit's generic inference machinery: when the struct
	// declares type parameters and the call site doesn't supply explicit
	// TypeArgs (it never does in call-form), unify declared field types
	// against value types to solve the type-param substitution.
	subs := map[*TypeParam_]Type{}
	canInferArgs := len(st.TypeParamDefs) > 0 && len(st.TypeArgs) == 0
	// The type the literal is expected to have, when it is this struct with
	// its arguments (`f: Box<(Int) -> Int> = Box{v: fn x -> x + 1}`), says what
	// a field whose type the values have not yet solved should be checked
	// against, so a lambda there gets its parameter types. It only steers
	// the field's check: the values still decide the arguments, and the
	// caller compares the result with what it expected.
	hints := expectedStructArgs(st, expected)
	var fieldVals [][2]Type

	provided := make(map[string]bool, len(lit.Fields))
	for _, f := range lit.Fields {
		declared, found := findFieldType(st.Fields, f.Name)
		if declared == nil {
			// Still check the value to surface nested errors, but flag the
			// unknown field. A field of no type is reported at its type.
			c.checkNode(f.Value)
			provided[f.Name] = found
			if found {
				continue
			}
			line, col := f.Line, f.Col
			if line == 0 {
				line, col = lit.Line, lit.Col
			}
			c.addError(line, col, fmt.Sprintf(
				"%s has no field '%s'", owner, f.Name))
			continue
		}
		provided[f.Name] = true
		// A FIELD OF A PATCH IS AN UPDATE POSITION. A literal there with a
		// bare `..` (`address: {.., city: "NYC"}`) updates the field's
		// current value, and is checked as the update it is, with the `..`
		// standing for the field (atUpdatePosition, current_value.go). Any
		// other value, a brace literal without `..` included, is a whole
		// new value of the field's type, checked below as in `Cfg{...}`.
		if patch && c.holesAllowed(lit) {
			c.atUpdatePosition(f.Value, declared, c.updateMissing(lit))
			c.checkRedundantSpread(lit, f)
		} else if patch {
			// A patch passed as a value: a brace without `..` is still a
			// whole value, and its errors still suggest `..`.
			if nested, ok := f.Value.(*ast.StructLit); ok && nested.TypeName == nil && nested.Spread == nil && len(nested.Fields) > 0 {
				if c.wholeAtUpdate == nil {
					c.wholeAtUpdate = map[*ast.StructLit]bool{}
				}
				c.wholeAtUpdate[nested] = true
			}
		}
		// Push the (possibly partially-substituted) declared type as the
		// expected type so e.g. lambda field params get inferred.
		expected := declared
		if canInferArgs {
			expected = Substitute(Substitute(declared, subs), hints)
		}
		valTy := c.checkNodeExpecting(f.Value, expected)
		if valTy == nil {
			continue
		}
		if canInferArgs {
			_ = c.unifyInto(declared, valTy, subs)
			fieldVals = append(fieldVals, [2]Type{declared, valTy})
		} else {
			valLine, valCol := nodeLineCol(f.Value)
			if valLine == 0 {
				valLine, valCol = lit.Line, lit.Col
			}
			if !c.argMatchesParam(valTy, declared, c.site(valLine, valCol, RecordingKindInterfaceTypedParam)) {
				err := TypeError{Line: valLine, Col: valCol, Message: c.typef("field '%s' of %s: expected %s, got %s", f.Name, owner, declared, valTy)}.
					Spanning(f.Value).WithHint(c.typedLiteralHint(declared, valTy, f.Value)).WithHint(numberLiteralHint(declared, valTy, f.Value)).WithHint(c.mismatchHint(declared, valTy))
				if nested, ok := f.Value.(*ast.StructLit); ok {
					err = err.WithHint(c.wholeValueHint(nested, declared))
				}
				c.report(err)
			}
		}
	}

	// Every required (non-defaulted) field must be supplied — UNLESS this
	// literal is a PATCH. `{..base, x: 9}` supplies every field from
	// `base`, and `Fields` holds only the overrides, so a field absent
	// here is not absent from the value. The same is true one level down:
	// `{..o, inner: {a: 9}}` takes `inner.b` from `o.inner`. See the note
	// on checkStructUpdateLit.
	//
	// Keyed on the PATCH parameter and not on `lit.Spread`, because the
	// nested patch has no spread of its own and needs the same leniency.
	// One concept rather than two: the only caller that passes true is
	// checkStructUpdateLit and its own recursion.
	if !patch {
		hint := c.wholeValueHint(lit, st)
		for _, sf := range st.Fields {
			if provided[sf.Name] || sf.HasDefault {
				continue
			}
			c.report(TypeError{Line: lit.Line, Col: lit.Col, Message: fmt.Sprintf(
				"missing field '%s' of %s", sf.Name, owner)}.coded(MissingFieldCode, sf.Name).WithHint(hint))
			hint = ""
		}
	}

	// THE FIELD LABEL'S HOVER, once the substitution exists. This has to run
	// after the loop, not inside it, because the loop is what solves `subs` —
	// a symbol minted at field 1 of `Pair{first: 1, second: "hi"}` would carry
	// an unsolved parameter. That is the defect the literal-attach form fixed
	// for itself and the call form did not: it registered `Type: declared`
	// inline, so `Box({v: 1})` hovered `v: T` where `Box{v: 1}` hovered
	// `v: Int`. One call site now, so they agree.
	// A value of an embedded type where the expected type has the enum that
	// embeds it (`h: Holder<Shape> = Holder{value: c}` for `c: Circle`)
	// builds the expected instance, as a generic call does
	// (embedsWidenedSubs).
	if canInferArgs && len(hints) > 0 {
		subs = embedsWidenedSubs(subs, hints, fieldVals)
	}
	// A parameter no field solved that unification wrote into a value's
	// variable (`B{v: None}` with `v: Option<List<T>>`) becomes the
	// variable the literal's type holds for it, as a call's does.
	if canInferArgs {
		c.openLeakedParams(st.TypeParamDefs, subs, fieldVals, map[*TypeParam_]Type{})
	}

	for _, f := range lit.Fields {
		c.resolveDotVariantTypes(f.Value, subs)
	}
	c.recordLitFieldLabelTypes(lit, st.Fields, subs, c.structDeclSymbol(st))

	// For generic structs, return the substituted instance carrying the
	// inferred TypeArgs (e.g. `Box<Int>` instead of bare `Box`). Mirrors
	// the shape checkStructLit returns for the literal-attach form.
	// A parameter no field solved (`Tag{n: 3}` for `struct Tag<T>`) is a
	// fresh inference variable, as a struct variant's is
	// (instantiateVariantLit), so a later use solves it.
	if canInferArgs {
		args := make([]Type, len(st.TypeParamDefs))
		for i, def := range st.TypeParamDefs {
			if t, ok := subs[def]; ok {
				args[i] = t
			} else {
				args[i] = c.freshTypeVar()
			}
		}
		return &StructType{
			Origin:        st.Origin,
			Name:          st.Name,
			TypeArgs:      args,
			Fields:        st.Fields,
			TypeParams:    st.TypeParams,
			TypeParamDefs: st.TypeParamDefs,
		}
	}
	return st
}

// expectedStructArgs maps st's type parameters to the arguments of expected,
// the type the literal's own position expects (nil for none), when that is
// st's own declaration instantiated, as in `f: Box<(Int) -> Int> = Box{...}`.
// It is nil otherwise, and leaves out an argument that is itself unsolved.
func expectedStructArgs(st *StructType, expected Type) map[*TypeParam_]Type {
	if len(st.TypeParamDefs) == 0 || len(st.TypeArgs) != 0 {
		return nil
	}
	want, ok := resolveTypeVar(expected).(*StructType)
	if !ok || want.Name != st.Name || want.Origin != st.Origin ||
		len(want.TypeArgs) != len(st.TypeParamDefs) || len(want.TypeParamDefs) != len(st.TypeParamDefs) {
		return nil
	}
	var hints map[*TypeParam_]Type
	for i, def := range st.TypeParamDefs {
		if want.TypeParamDefs[i] != def {
			return nil
		}
		arg := resolveTypeVar(want.TypeArgs[i])
		if arg == nil {
			continue
		}
		if _, open := arg.(*TypeVar); open {
			continue
		}
		if hints == nil {
			hints = map[*TypeParam_]Type{}
		}
		hints[def] = arg
	}
	return hints
}

// checkTargetTypedStructLit checks a brace literal with no type name and no
// spread at a position that expects the nominal struct `want`:
//
//	a: Address = .{street: "1 Main", city: "Bath"}
//	Person{name: "Ada", address: .{street: "1 Main", city: "Bath"}}
//
// The literal builds `want`, exactly as `Address{...}` would: the same
// validator (checkStructLitAgainstStruct, not as a patch, so a field it omits
// without a default is missing), the same opacity guard as checkStructLit's
// named head, and the IR builder lowers it as the named literal through
// FileAnalysis.TargetStructs. Only a *StructType reaches here: an interface,
// a type parameter, an enum or an anonymous struct type keeps the literal
// anonymous, because none of them names one struct to build.
//
// A generic `want` whose arguments are all known (`b: Box<Int> = {item: 3}`)
// checks the fields against the substituted declaration and returns `want`.
// One whose arguments still hold a type parameter or an unsolved variable
// (a generic callee's `Box<T>`) infers them from the fields, as `Box{...}`
// does, and the caller unifies the result.
func (c *checker) checkTargetTypedStructLit(lit *ast.StructLit, want *StructType) Type {
	canon := canonicalStructForFieldAccess(c, want)
	if canon == nil || len(canon.Fields) == 0 {
		return c.checkNode(lit)
	}
	return c.checkStructLitBuilding(lit, want, canon, canon.Name)
}

// checkStructLitBuilding checks lit as a literal of the struct want, whose
// declaration is canon (canonicalStructForFieldAccess), and records want,
// or the instance the fields solve, as the struct lit builds
// (FileAnalysis.TargetStructs). owner is the type its messages name
// (checkStructLitAgainstStruct).
func (c *checker) checkStructLitBuilding(lit *ast.StructLit, want, canon *StructType, owner string) Type {
	c.refuseOpaqueConstruction(lit.Line, lit.Col, canon, "")
	var result Type
	if len(canon.TypeArgs) == 0 {
		result = c.checkStructLitAgainstStruct(lit, canon, owner, false, want)
	} else if typeArgsKnown(canon.TypeArgs) && len(canon.TypeParamDefs) == len(canon.TypeArgs) {
		c.checkStructLitAgainstStruct(lit, structInstanceView(canon), owner, false, want)
		result = want
	} else {
		decl := *canon
		decl.TypeArgs = nil
		result = c.checkStructLitAgainstStruct(lit, &decl, owner, false, want)
	}
	if st, ok := result.(*StructType); ok {
		c.recordTargetStruct(lit, st)
	}
	return result
}

// recordTargetStruct records st as the struct the brace literal lit builds
// (FileAnalysis.TargetStructs).
func (c *checker) recordTargetStruct(lit *ast.StructLit, st *StructType) {
	if c.fa == nil {
		return
	}
	if c.fa.TargetStructs == nil {
		c.fa.TargetStructs = map[*ast.StructLit]*StructType{}
	}
	c.fa.TargetStructs[lit] = st
}

// structInstanceView is a generic struct's instance (`Box<Int>`, or
// `Box<T>` in a generic body) as a struct of its own with each field's type
// substituted, which a literal's fields are checked against as a
// non-generic struct's are; nil for a struct that is no instance. A
// generic struct has no rule (a validated struct takes no type
// parameters), so the view has none either.
func structInstanceView(st *StructType) *StructType {
	if len(st.TypeArgs) == 0 || len(st.TypeParamDefs) != len(st.TypeArgs) {
		return nil
	}
	subs := make(map[*TypeParam_]Type, len(st.TypeArgs))
	for i, tp := range st.TypeParamDefs {
		subs[tp] = st.TypeArgs[i]
	}
	fields := make([]FieldDef, len(st.Fields))
	for i, f := range st.Fields {
		fields[i] = f
		fields[i].Type = Substitute(f.Type, subs)
	}
	return &StructType{
		Origin:           st.Origin,
		Name:             st.Name,
		Fields:           fields,
		Opaque:           st.Opaque,
		OwningSourceFile: st.OwningSourceFile,
	}
}

// typeArgsKnown reports whether no type argument holds a type parameter or an
// unsolved type variable.
func typeArgsKnown(args []Type) bool {
	for _, a := range args {
		if ContainsTypeParam(a) || containsTypeVar(a) {
			return false
		}
	}
	return true
}

// checkStructUpdateLit checks `{..base, field: value}`, struct update by
// spread.
//
// IT ADDS NO VALIDATOR. The head is checked as an ordinary expression, and
// the remaining fields go through `checkStructLitAgainstStruct`, which is
// already the one place a struct literal's field names are validated and its
// field values admitted (through `argMatchesParam`, so an interface-typed or
// type-parameter field stays exactly as lenient here as in `Cfg{...}`).
// Two rules differ and both live inside that validator, keyed on its
// `patch` parameter: a field the literal omits is not missing, and each
// field is an update position, where a literal with a bare `..` updates the
// field's current value (current_value.go).
//
// # A NESTED UPDATE IS WRITTEN WITH `..`
//
// A brace without `..` at a struct-typed field is a whole value of the
// field's type. A literal with a bare `..` is an update of the field, so
//
//	Struct.update(user, .{address: .{.., city: "NYC"}})
//	.{..user, address: .{.., city: "NYC"}}
//
// are the same operation. `Struct.update` remains the form that takes a
// COMPUTED patch — a variable holding one — and the form reachable by name.
// Spelling the field's value as a path, `.{..user, address:
// .{..user.address, city: …}}`, is an error that asks for the `..`
// (checkRedundantSpread, redundant_spread.go).
//
// A literal `Partial<self>` patch is checked by this same validator
// (checkPatchLit), so a spread and `Struct.update` admit the same shapes
// and name the nested type in their diagnostics. A computed patch is
// checked by type alone (`deepPartialMatches`), which admits whole values
// only. TestSpreadDeep_AgreesWithStructUpdate pins the two spellings to
// one verdict.
//
// THE RESULT TYPE IS THE HEAD'S TYPE, which is also what
// `Struct.update(original, updates) -> self` returns. Nominal in,
// nominal out; anonymous in, anonymous out.
//
// An ANONYMOUS head reaches the same validator through a StructType built
// from the head's own field shape. That is an adapter, not a second
// implementation: the field-name rule, the `argMatchesParam` admission and
// the field-label hover are all the validator's, and the type handed back is
// the head's `AnonStructType` rather than the adapter.
func (c *checker) checkStructUpdateLit(n *ast.StructLit) Type {
	// A spread that changes no field is its base value. Values are immutable
	// and have no identity, so there is nothing a copy could do that the
	// value itself does not; the form only gives a reader something to work
	// out.
	for _, f := range n.Fields {
		c.atUpdateSyntax(f.Value)
	}
	// An operand of a subtype is its base's value (spec §4 *Subtypes*):
	// the update of a subtype of a struct is the struct, since nothing has
	// checked the result against the subtype's rule.
	head := resolveTypeVar(SubtypeBase(c.checkNode(n.Spread)))
	c.recordUpdatePath(n, n.Spread)
	// The update of a `type` over a struct, `{..admin, name: "x"}` with
	// `type Admin User`, is the update of the struct it wraps, wrapped
	// again: `Admin({..user, name: "x"})`. Its type is the head's, result.
	result := head
	if dt, ok := head.(*DistinctType); ok {
		if st := DistinctStructOf(dt); st != nil {
			if c.refuseDistinctUpdate(n, dt) {
				return dt
			}
			head = st
		}
	}
	_, mapBase := head.(*MapType)
	_, bare := n.Spread.(*ast.CurrentValue)
	if len(n.Fields) == 0 && bare {
		// `{..}` at a field or key: an update that changes nothing.
		if isStructShaped(head) {
			c.addError(n.SpreadLine, n.SpreadCol, emptyUpdateMessage)
		}
	} else if len(n.Fields) == 0 && isStructShaped(head) {
		line, col := n.SpreadLine, n.SpreadCol
		if line == 0 {
			line, col = n.Line, n.Col
		}
		base := "the value itself"
		if id, ok := n.Spread.(*ast.Ident); ok {
			base = "`" + id.Name + "`"
		}
		c.addError(line, col, "a struct spread with no fields is its base value; write "+base)
	}
	if head == nil {
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		return nil
	}
	switch h := head.(type) {
	case *StructType:
		st := h
		if st.Rule != "" && len(n.Fields) > 0 {
			c.checkStructSubtypeLit(n, st, true)
		}
		// THE HEAD'S TYPE ARGUMENTS ARE ALREADY SOLVED, and the field
		// shape has to be read through them. `bx: Box<Int>` gives a
		// StructType with TypeArgs [Int] but Fields still declared as
		// `item: T`, and the validator's own inference is off precisely
		// because the arguments are present — so without this,
		// `{..bx, item: 4}` reported `field 'item' of Box: expected T,
		// got Int`. `partialTargetFields` is the substitution
		// `Struct.update`'s patch walk already uses, and it also resolves
		// a thin name-only reference through the registry.
		if shape := partialTargetFields(st, c.reg); shape != nil {
			st = &StructType{
				Origin:           st.Origin,
				Name:             st.Name,
				Fields:           shape,
				Opaque:           st.Opaque,
				OwningSourceFile: st.OwningSourceFile,
			}
		}
		// NAMING A PRIVATE FIELD IS THE EXPOSURE, wherever the name
		// appears. `{..c, value: 9}` on an opaque struct outside its
		// defining file is refused with the same wording as
		// `Struct.update(c, {value: -999})`. `{..c}` alone names no field
		// and stays legal, exactly as whole-value replacement does.
		//
		// One implementation, because a nested update reaches an opaque
		// struct one level down too — `{..box, inner: {.., value: -999}}`
		// where `Box.inner: Counter` — and the `..` literal is checked
		// here, with the opaque Counter as its head.
		if c.opaqueUpdateBlocked(st, n, n.Line, n.Col) {
			return result
		}
		owner := st.Name
		if dt, ok := result.(*DistinctType); ok {
			owner = dt.Name
		}
		c.checkStructLitAgainstStruct(n, st, owner, true, nil)
		if c.updateMissing(n) {
			c.checkUpdateBuildable(n, h)
		}
		c.recordUpdateFieldDecls(n, h)
		return result
	case *AnonStructType:
		c.checkStructLitAgainstStruct(n, &StructType{Name: h.String(), Fields: h.Fields}, h.String(), true, nil)
		if c.updateMissing(n) {
			c.checkUpdateBuildable(n, h)
		}
		// The update's value is of its base's type, so each label it writes
		// is a reference to the base's field: go-to-definition on
		// `updated.count` and on the `count:` here reach the same label.
		c.recordAnonLitFieldLabels(n, h)
		return h
	default:
		line, col := n.SpreadLine, n.SpreadCol
		if line == 0 {
			line, col = n.Line, n.Col
		}
		if mapBase && len(n.Fields) == 0 && len(n.Positional) == 0 {
			// `{..m}` with a map: a brace of one spread reads as a struct
			// update, and as a map it is its base value.
			c.reportEmptySpread(ast.Spread{Head: n.Spread, Line: line, Col: col}, "a map spread with no entries")
			return head
		}
		err := TypeError{Line: line, Col: col, Message: fmt.Sprintf(
			"struct spread `..` requires a struct, got %s", formatTypeForError(head))}
		if mapBase {
			err = err.WithHint("a map update is written `{..base, key => value}`")
		}
		if isStdType(head, stdOptionType) && bare {
			err = err.WithHint("a bare `..` cannot reach inside an Option, which may hold no value; write a whole value")
		}
		c.report(err)
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		return nil
	}
}

// patchTargetStruct returns the struct a patch would apply to, or nil
// when the position takes a VALUE and not a patch.
//
// It answers for exactly the positions `deepPartialMatches` recurses into: a
// named struct and an anonymous record. Its field shape comes from
// `partialTargetFields`, which is `Struct.update`'s own resolution — generic
// arguments substituted in, and a thin name-only `StructType` resolved through
// the registry — so the two forms cannot disagree about what fields the nested
// target has.
//
// NIL FOR AN INTERFACE-TYPED FIELD, and that is the rule rather than an
// omission: a `Partial<T>` stops at an interface for the same reason, because
// an interface does not name its fields and there is nothing to patch through.
// The field still takes a value, admitted by `argMatchesParam` reaching
// `ifaceParamAdmits`, so `{..stage, who: Quiet{n: 2}}` is unaffected.
//
// Nil for a type parameter as well, which is the same answer read off a
// different absence: an UNSOLVED `T` is not struct-shaped. A SOLVED one is
// already substituted by `partialTargetFields` before it gets here, so
// `{..bx, item: {a: 9}}` at `Box<Inner>` patches and `Box<T>` does not.
func (c *checker) patchTargetStruct(declared Type) *StructType {
	switch t := resolveTypeVar(declared).(type) {
	case *AnonStructType:
		if len(t.Fields) == 0 {
			return nil
		}
		return &StructType{Name: t.String(), Fields: t.Fields}
	case *StructType:
		fields := partialTargetFields(t, c.reg)
		if len(fields) == 0 {
			return nil
		}
		return &StructType{
			Origin:           t.Origin,
			Name:             t.Name,
			Fields:           fields,
			Opaque:           t.Opaque,
			OwningSourceFile: t.OwningSourceFile,
		}
	}
	return nil
}

// opaqueUpdateBlocked reports, and returns true, when `lit` patches a field of
// an opaque struct declared outside the file being checked.
//
// Two callers: the spread's head (`{..c, value: 9}`) and a nested patch one or
// more levels down (`{..box, inner: {value: 9}}`). They were two copies of
// this check for as long as there was one of them; the nested arm is what made
// the second copy a fork waiting to happen.
//
// `fbLine`/`fbCol` position the diagnostic when the offending field carries no
// position of its own. Returns false for a field-less `{..c}`, which names
// nothing and is as legal as whole-value replacement is in `opaquePatchField`.
//
// The values are still checked when it blocks, so a second error inside the
// patch is not swallowed by the first.
func (c *checker) opaqueUpdateBlocked(st *StructType, lit *ast.StructLit, fbLine, fbCol int) bool {
	if len(lit.Fields) == 0 {
		return false
	}
	canon := canonicalStructForFieldAccess(c, st)
	if canon == nil {
		return false
	}
	name, home := c.opaqueOutside(canon)
	if name == "" {
		return false
	}
	line, col := lit.Fields[0].Line, lit.Fields[0].Col
	if line == 0 {
		line, col = fbLine, fbCol
	}
	c.addError(line, col, opaqueUpdateMessage(lit.Fields[0].Name, name, home))
	for _, f := range lit.Fields {
		c.checkNode(f.Value)
	}
	return true
}

// formatTypeForError returns a human-readable type string, falling back to
// "<unknown>" when t is nil so error messages remain readable.
func formatTypeForError(t Type) string {
	if t == nil {
		return "<unknown>"
	}
	return renderType(t, "")
}

// flatVariantCallType is the function type a flat call of a tuple-payload
// variant is checked against: `Shape.Segment(1, 2)` for a variant over
// `(Int, Int)` is a call form of its one tuple (spec §4 *Enums (Algebraic Data Types)*), so the call is
// checked as one to `(Int, Int) -> Shape`, each element an argument. The
// generic constructor's flattened type keeps its type parameters, so
// `Two.Both(1, "x")` solves them from the elements by the same inference a
// tupled `Two.Both((1, "x"))` gets, and a mismatch is reported at the
// element. nil when the call is not that shape: the callee is not a variant
// constructor, its payload is not a tuple of two or more elements, or the
// call does not supply one argument per element. `piped` counts a pipe's
// head that fills a slot of its own (`9 |> Two.Both("nine")`). A `&1` is an
// element left open: `Seg.Pair(_, "c")` is a function of the first element.
func (c *checker) flatVariantCallType(funcNode ast.Node, ft *FuncType, args []ast.Node, piped int) *FuncType {
	if ft == nil || len(ft.Params) != 1 {
		return nil
	}
	tup, ok := ft.Params[0].(*TupleType)
	if !ok || len(tup.Elems) < 2 || len(args)+piped != len(tup.Elems) {
		return nil
	}
	for _, arg := range args {
		if _, named := arg.(*ast.NamedArg); named {
			return nil
		}
	}
	if !calleeIsVariantConstructor(c, funcNode) {
		return nil
	}
	return &FuncType{Params: tup.Elems, Return: ft.Return}
}

// calleeIsVariantConstructor reports whether the call's func node ultimately
// resolves to a Symbol of kind SymbolEnumVariant.
func calleeIsVariantConstructor(c *checker, funcNode ast.Node) bool {
	var pos Pos
	switch fn := funcNode.(type) {
	case *ast.Ident:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.FieldAccess:
		if fn.Field != nil {
			pos = Pos{Line: fn.Field.Line, Col: fn.Field.Col}
		}
	case *ast.DotVariant:
		// Keyed past the dot, as recordDotVariantReference keys it.
		pos = Pos{Line: fn.Line, Col: fn.Col + 1}
	default:
		return false
	}
	sym, ok := c.fa.References[pos]
	if !ok || sym == nil {
		return false
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Kind == SymbolEnumVariant
}

// attachCallType sets CallType on the reference symbol for a call's function node.
func (c *checker) attachCallType(funcNode ast.Node, ct Type) {
	c.attachCallTypeArgs(funcNode, ct, nil)
}

// attachCallTypeArgs is attachCallType that also records subs, the
// substitution the checker solved the callee's type parameters at, by
// name (Symbol.CallTypeArgs): CallTypeArgs reads a type argument the
// signature does not show from it.
func (c *checker) attachCallTypeArgs(funcNode ast.Node, ct Type, subs map[*TypeParam_]Type) {
	var pos Pos
	switch fn := funcNode.(type) {
	case *ast.Ident:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.TypeIdent:
		pos = Pos{Line: fn.Line, Col: fn.Col}
	case *ast.FieldAccess:
		if fn.Field != nil {
			pos = Pos{Line: fn.Field.Line, Col: fn.Field.Col}
		}
	case *ast.DotVariant:
		// Keyed past the dot, as recordDotVariantReference keys it.
		pos = Pos{Line: fn.Line, Col: fn.Col + 1}
	default:
		return
	}
	if sym, ok := c.fa.References[pos]; ok {
		// Create a per-call-site copy so that each generic call site
		// gets its own CallType without overwriting other sites that
		// share the same definition symbol.
		ref := *sym
		ref.CallType = ct
		ref.CallTypeArgs = nil
		if len(subs) > 0 {
			ref.CallTypeArgs = make(map[string]Type, len(subs))
			for p, t := range subs {
				if p != nil && t != nil {
					ref.CallTypeArgs[p.Name_] = t
				}
			}
		}
		// A `self` no argument solves, recorded where the receiver was
		// found (recordCallSelf).
		if self := sym.CallTypeArgs["self"]; self != nil && ref.CallTypeArgs["self"] == nil {
			if ref.CallTypeArgs == nil {
				ref.CallTypeArgs = map[string]Type{}
			}
			ref.CallTypeArgs["self"] = self
		}
		if fa, ok := funcNode.(*ast.FieldAccess); ok {
			if owner, ok := fa.Object.(*ast.TypeIdent); ok {
				ref.CallReceiver = owner.Name
			}
		}
		c.fa.References[pos] = &ref
	}
}

// checkLocallyDetermined enforces that a value binding's type is readable
// from its own line. It rejects a binding whose type carries *no* concrete
// information — a "wholly unresolved" type: a bare inference var, or a
// generic whose every direct type argument is an unbound var (e.g.
// `ch = Channel.buffered(4)` → Channel<?>, `m = {}` →
// Map<?, ?>, `xs = []` → List<?>, `x = None` → Option<?>). The fix is an LHS
// annotation or an RHS turbofish.
//
// A generic with any concrete argument is considered locally readable and is
// exempt — notably the idiomatic variant constructions where a *secondary*
// type param is harmlessly open (`x = Ok(42)` → Result<Int, ?>,
// `Some(Ok(42))` → Option<Result<Int, ?>>): the value content is determined,
// only the absent variant's type is free.
//
// Annotated bindings (declared != nil) are exempt: the annotation is the
// local determination. Type parameters in scope (a function's own <T>) are
// not inference vars, so generic-function-local bindings are unaffected.
// A value that holds an expression an `&N` outside a capture was reported
// in is exempt too: what that expression left unsolved follows from its
// error (holdsStray).
// It answers false when it reports the binding.
func (c *checker) checkLocallyDetermined(name string, value ast.Node, valTy, declared Type, line, col int) bool {
	if declared != nil || valTy == nil {
		return true
	}
	if isWhollyUnresolved(valTy) && !c.holdsStray(value) {
		c.markUndeterminedReported(value)
		c.addError(line, col, fmt.Sprintf(
			"binding '%s' type is not locally determined: it has unsolved type "+
				"parameter(s) — add an annotation (`%s: T = …`) or a type argument (`f<T>(…)`)",
			name, name))
		return false
	}
	return true
}

// patternSite is one name a pattern or destructure binds, at the position
// the builder defined its symbol.
type patternSite struct {
	name string
	pos  Pos
}

// patternSites is every name pattern binds, in source order, mirroring
// builder.definePatternOwned.
func patternSites(pattern ast.Node) []patternSite {
	var out []patternSite
	var walk func(ast.Node)
	walk = func(node ast.Node) {
		switch n := node.(type) {
		case *ast.IdentPattern:
			out = append(out, patternSite{n.Name, Pos{Line: n.Line, Col: n.Col}})
		case *ast.AsPattern:
			walk(n.Pattern)
			out = append(out, patternSite{n.Name, Pos{Line: n.NameLine, Col: n.NameCol}})
		case *ast.OrPattern:
			// Every alternative binds the same names, as one symbol each
			// (builder.bindPatternName); the first alternative's sites
			// stand for them.
			if len(n.Alternatives) > 0 {
				walk(n.Alternatives[0])
			}
		case *ast.Binary:
			walk(n.Left)
			walk(n.Right)
		case *ast.EnumPattern:
			if n.Payload != nil {
				walk(n.Payload)
			} else if n.Binding != "" {
				out = append(out, patternSite{n.Binding, Pos{Line: n.Line, Col: n.BindingCol}})
			}
		case *ast.StructPattern:
			for _, f := range n.Fields {
				if f.Pattern != nil {
					walk(f.Pattern)
				} else if f.Binding != "" {
					out = append(out, patternSite{f.Binding, Pos{Line: structPatternFieldBindingLine(f, n.Line), Col: f.BindingCol}})
				}
			}
		case *ast.TuplePattern:
			for _, p := range n.Patterns {
				walk(p)
			}
		case *ast.ListPattern:
			for _, h := range n.Heads {
				walk(h)
			}
			if n.TailSpread != nil {
				walk(n.TailSpread)
			}
			for _, t := range n.Tails {
				walk(t)
			}
		case *ast.MapPattern:
			for _, e := range n.Entries {
				walk(e.Pattern)
			}
		}
	}
	walk(pattern)
	return out
}

// notePatternBindings queues the names a pattern binds for
// checkUndeterminedPatternBindings. value is the matched expression.
func (c *checker) notePatternBindings(sites []patternSite, value ast.Node) {
	if len(sites) > 0 {
		c.undeterminedPatterns = append(c.undeterminedPatterns, undeterminedPattern{sites: sites, value: value})
	}
}

// noteDestructureBindings queues the names a destructuring binding statement
// binds (`(a, b) = v`, `Point{x:} = v`, `Some(x) = v else { ... }`,
// `assert Ok(x) = v`), which are held to the rule a `name = value`
// binding is.
func (c *checker) noteDestructureBindings(sites []patternSite, value ast.Node) {
	if len(sites) > 0 {
		c.undeterminedPatterns = append(c.undeterminedPatterns, undeterminedPattern{sites: sites, value: value, destructure: true})
	}
}

// undeterminedPattern is one pattern or destructure whose bound names are
// checked at the end of the file.
type undeterminedPattern struct {
	sites []patternSite
	value ast.Node
	// destructure marks a destructuring binding statement: a name it binds
	// is refused when its type is wholly unresolved, as `name = value`'s is.
	destructure bool
}

// checkUndeterminedPatternBindings reports each name a pattern bound whose
// type is still an unsolved variable once every body in the file is checked.
// `Ok(z) = Option.to_result(None, "none") else { ... }` binds z to the T of
// `Option<T>`, which nothing fixes, so z is a value of no type and no use of
// it can be compiled. In a `case` arm or an `if` pattern, a name whose
// type only holds an unsolved variable (an Option<T> that can only be None)
// is a value like any other and is not reported.
//
// A destructuring binding statement is held to checkLocallyDetermined's
// rule too: a name whose type is wholly unresolved (isWhollyUnresolved) is
// refused, as `box = read()` is. `(box, _) = read()`, where only `read`'s
// result names its `T`, would otherwise bind `box` as a `Box<?>` the
// builder cannot lower; `(a, b) = (None, 1)` is refused as `a = None` is.
//
// A pattern's names are checked at the end, not where they are bound as
// `name = value` is (checkLocallyDetermined), because the matched value is
// often a lambda parameter that later lines of the body determine
// (`fn state = ([], []), item -> { (ts, fs) = state ... }` in std/iter). A
// matched value whose call is reported here is not reported again by
// checkUndeterminedTypeArgs.
func (c *checker) checkUndeterminedPatternBindings() {
	for _, u := range c.undeterminedPatterns {
		for _, s := range u.sites {
			if ast.IsDiscardName(s.name) {
				continue
			}
			sym := c.fa.Definitions[s.pos]
			if sym == nil || sym.Type == nil {
				continue
			}
			if !isUnresolvedVar(sym.Type) {
				if u.destructure && isWhollyUnresolved(sym.Type) {
					c.markUndeterminedReported(u.value)
					c.addError(s.pos.Line, s.pos.Col, fmt.Sprintf(
						"binding '%s' type is not locally determined: it has unsolved type "+
							"parameter(s) — give the call a type argument (`f<T>(…)`) or "+
							"annotate the matched value (`v: T = …`)",
						s.name))
				}
				continue
			}
			c.markUndeterminedReported(u.value)
			c.addError(s.pos.Line, s.pos.Col, fmt.Sprintf(
				"the type of '%s' is not determined: nothing fixes the type the pattern binds it to — "+
					"annotate the matched value (`v: T = …`) or give a call a type argument (`f<T>(…)`)",
				s.name))
		}
	}
}

// isUnresolvedVar reports whether t resolves to an unbound inference var.
func isUnresolvedVar(t Type) bool {
	_, ok := resolveTypeVar(t).(*TypeVar)
	return ok
}

// allUnresolvedVars reports whether args is non-empty and every element is an
// unbound inference var.
func allUnresolvedVars(args []Type) bool {
	if len(args) == 0 {
		return false
	}
	for _, a := range args {
		if !isUnresolvedVar(a) {
			return false
		}
	}
	return true
}

// isWhollyUnresolved reports whether a binding type carries no concrete
// information: a bare unbound var, or a generic whose direct type arguments
// are all unbound vars. A generic with any concrete argument (Result<Int, ?>,
// Option<Result<…>>) is locally readable and not wholly unresolved.
func isWhollyUnresolved(t Type) bool {
	switch tt := resolveTypeVar(t).(type) {
	case *TypeVar:
		return true
	case *ListType:
		return isUnresolvedVar(tt.Elem)
	case *MapType:
		return isUnresolvedVar(tt.Key) && isUnresolvedVar(tt.Val)
	case *TupleType:
		return allUnresolvedVars(tt.Elems)
	case *EnumType:
		return allUnresolvedVars(tt.TypeArgs)
	case *StructType:
		return allUnresolvedVars(tt.TypeArgs)
	case *InterfaceType:
		return allUnresolvedVars(tt.TypeArgs)
	case *DistinctType:
		return allUnresolvedVars(tt.TypeArgs)
	}
	return false
}

func (c *checker) checkBinding(n *ast.Binding) Type {
	c.requireSnakeCase(n.Name, n.Line, n.Col, "binding name")
	// Resolve an inline annotation, if present. The enclosing fn's type-param
	// map is in scope so e.g. `acc: List<T> = …` inside `fn foo<T>(...)` binds
	// the same TypeParam_ used in the outer signature. Resolution failures
	// surface as type errors and the annotation is treated as absent for
	// inference. We resolve before the unannotated-param guard so a function-
	// typed annotation can suppress the guard (it will drive each param's
	// type via bidirectional inference into checkLambdaExpecting).
	var declared Type
	if n.TypeAnnotation != nil {
		resolved, err := c.resolveBodyType(n.TypeAnnotation)
		if err != nil {
			if te, ok := err.(TypeError); ok {
				c.errors = append(c.errors, te)
			} else {
				c.addError(n.Line, n.Col, err.Error())
			}
			// The binding has the type its annotation names, which is
			// none: its symbol keeps no type, so every read is quiet, as a
			// parameter's is. The value is still checked for its own
			// errors.
			c.checkNode(n.Value)
			return TypeUnit
		}
		declared = resolved
	}

	// A lambda bound to a local name with no annotation has no function type
	// to take its parameters' types from; checkNode reports each one it
	// cannot infer (checkLambda). For a non-function
	// annotation (`f: Int = fn x -> ...`) the unify check below reports the
	// mismatch, with no per-parameter errors beside it.

	var valTy Type
	if declared != nil {
		// Push the declared type into the RHS so polymorphic returns
		// (e.g. `{} -> Map<K, V>`) can resolve to a concrete type
		// instead of leaving fresh TypeVars unbound.
		valTy = c.checkNodeExpecting(n.Value, declared)
		// Validate: the RHS type must unify with the declared type. The
		// unify binds any TypeVars on the RHS side to the concrete pieces
		// of `declared`; the local subs map captures TypeParam_ bindings
		// (e.g. `Ok(42)` returns `Result<Int, E>` where the variant
		// constructor's free `E` only resolves once the annotation is
		// known) so we can substitute them out of valTy.
		if valTy != nil {
			subs := map[*TypeParam_]Type{}
			if err := c.unifyInto(declared, valTy, subs); err != nil {
				c.report(errAt(n.Value, c.typef(
					"type mismatch: expected %s, got %s", declared, valTy)).WithHint(c.defaultedFuncValueHint(declared, valTy, n.Value)).WithHint(c.typedLiteralHint(declared, valTy, n.Value)).WithHint(numberLiteralHint(declared, valTy, n.Value)).WithHint(c.mismatchHint(declared, valTy)))
			} else if len(subs) > 0 {
				valTy = Substitute(valTy, subs)
			}
		}
	} else {
		prevBinding := c.unannotatedBinding
		c.unannotatedBinding = n
		valTy = c.checkNode(n.Value)
		c.unannotatedBinding = prevBinding
		if kw := bottomValueKeyword(c.fa, n.Value); kw != "" && !ast.IsDiscardName(n.Name) {
			// `todo` and `unreachable` take the type their position expects,
			// and an unannotated binding expects none, so nothing says what
			// the name holds.
			example := kw
			if kw == "unreachable" {
				example = `unreachable "..."`
			}
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"cannot infer a type for '%s' from `%s`: annotate the binding (`%s: T = %s`)",
				n.Name, kw, n.Name, example))
			return TypeUnit
		}
	}

	if !ast.IsDiscardName(n.Name) {
		c.checkLocallyDetermined(n.Name, n.Value, valTy, declared, n.Line, n.Col)
	}

	// Attach the type to the binding's symbol. When an annotation was
	// supplied, prefer it over the inferred RHS type so hover renders what
	// the user wrote (`Map<String, Int>`) rather than the equivalent
	// inferred shape with resolved TypeVars. They unify, so this is
	// presentation, not soundness.
	pos := Pos{Line: n.Line, Col: n.Col}
	if sym, ok := c.fa.Definitions[pos]; ok && sym.Type != nil && declared == nil && valTy != nil {
		// The binding is checked a second time (specializeInterfaceMethod
		// reads the type of `Iter.count({ q = f(_, x); q(y) })`'s block
		// before checkCall checks it against its parameter). Its reads
		// still see the symbol's first type, so the inference variables
		// this check made for the value are solved through it; otherwise
		// what they record (a partial's instantiated signature) stays
		// open.
		_ = c.unify(sym.Type, valTy, nil)
	}
	if sym, ok := c.fa.Definitions[pos]; ok && sym.Type == nil {
		switch {
		case declared != nil:
			sym.Type = declared
		case valTy != nil:
			sym.Type = valTy
		}
		// Surface the original param names so hover renders
		// `(x: Int) -> Int` instead of the nameless `(Int) -> Int`. Two
		// shapes apply here: a direct lambda (`f = fn x, y -> ...`) and a
		// partial application (`g = f(_, 2)`).
		switch v := n.Value.(type) {
		case *ast.Lambda:
			names := make([]string, len(v.Params))
			for i, p := range v.Params {
				names[i] = p.Name
			}
			sym.ParamNames = names
		case *ast.Call:
			if names := c.partialAppParamNames(v); len(names) > 0 {
				sym.ParamNames = names
			}
		}
	}
	// The binding holds its value's range wherever it is read; an
	// annotated one holds what its type states, as a parameter does
	// (ranges.go).
	if sym, ok := c.fa.Definitions[pos]; ok && sym.Type != nil && valTy != nil && declared == nil {
		c.bindRange(sym, n.Value)
	}

	return TypeUnit
}

// partialAppParamNames returns the original parameter names of the unbound
// slots in a partial-application call (one with `&1` placeholders), parallel
// to the FuncType returned by checkCall. Empty entries mark slots whose name
// couldn't be resolved (callee not a FuncDef/ExternFunc, or arg index past
// the param list). Returns nil when the call has no placeholders or when no
// names are recoverable.
func (c *checker) partialAppParamNames(call *ast.Call) []string {
	var names []string
	any := false
	posIdx := 0
	for _, arg := range call.Args {
		switch a := arg.(type) {
		case *ast.NamedArg:
			if _, isPh := a.Value.(*ast.Placeholder); !isPh {
				continue
			}
			if a.Name == "" || a.Name == "_" {
				names = append(names, "")
			} else {
				names = append(names, a.Name)
				any = true
			}
		case *ast.Placeholder:
			name := c.callParamName(call.Func, posIdx)
			if name == "" || name == "_" {
				names = append(names, "")
			} else {
				names = append(names, name)
				any = true
			}
			posIdx++
		default:
			posIdx++
		}
	}
	if !any {
		return nil
	}
	return names
}

// checkTuplePattern checks a tuple pattern of n parts written at (line,
// col) against expectedTy, each part by part: against the tuple's element
// type, or nil when the value is no tuple of n elements.
func (c *checker) checkTuplePattern(line, col, n int, expectedTy Type, part func(i int, ty Type)) {
	each := func(elems []Type) {
		for i := 0; i < n; i++ {
			var ty Type
			if elems != nil {
				ty = elems[i]
			}
			part(i, ty)
		}
	}
	if expectedTy == nil {
		each(nil)
		return
	}
	tt, ok := expectedTy.(*TupleType)
	if !ok {
		c.addError(line, col, c.typef("tuple pattern requires a tuple type, got %s", expectedTy))
		each(nil)
		return
	}
	if n != len(tt.Elems) {
		c.addError(line, col, fmt.Sprintf("tuple pattern has %d elements but expected %d", n, len(tt.Elems)))
		each(nil)
		return
	}
	each(tt.Elems)
}

// checkPatternName checks the name a pattern binds at (line, col) to a value
// of type ty.
func (c *checker) checkPatternName(name string, line, col int, ty Type) {
	c.requireSnakeCase(name, line, col, "binding name")
	if ty == nil {
		return
	}
	if sym := c.fa.Definitions[Pos{Line: line, Col: col}]; sym != nil {
		sym.Type = ty
	}
}

// checkMapPatternEntries type-checks one map pattern's entries: the KEY as an
// ordinary expression, then the value PATTERN against the map's V.
//
// # The key was never checked at all, and the map LITERAL path is the control
//
// Every one of the six places that walked `[]ast.MapPatternEntry` — this
// function's caller and five arms of checkPattern's *ast.MapPattern case —
// visited `entry.Pattern` and skipped `entry.Key`. The builder DOES walk the
// key (builder.go, the MapPattern arm) so names inside it resolve and
// unused-binding analysis sees it, which is why the omission never presented as
// an unknown-identifier bug and stayed invisible for the checker's whole life.
//
// MEASURED, as a paired positive/negative rather than an absence:
// `{Int.to_string(1, 2, 3) => "x"}` — a map LITERAL — is a front-end error
// ("expected 1 argument, got 3"), because checkMapLit calls
// checkNodeExpecting on its keys. The SAME expression as a map PATTERN key,
// `case m { {Int.to_string(1, 2, 3) => v} -> v }`, was ACCEPTED. One expression,
// two answers, and the literal path is the one that is right. So this is a
// known-present check that was simply not wired to a second position, not a
// check nobody had written.
//
// # Why NO expected type, which is the whole design and is forced by the corpus
//
// The obvious spelling is checkNodeExpecting(entry.Key, mt.Key), matching the
// literal path exactly. It is WRONG here, and 08-pattern-matching/
// map_patterns_test.nomi:108-121 is the counterexample: it writes
// `{Color.Blue => v}` against a `Map<Bool, String>` and asserts the arm does
// NOT match, falling through to `_` with the value "fallthrough". A map
// pattern's key is an EXPRESSION evaluated against the map and then looked up,
// so a key of an unrelated type is not a type error — it is a guaranteed miss,
// and Nomi's structurally-keyed Map makes that meaningful rather than
// accidental. Imposing mt.Key would turn that passing program into a front-end
// error.
//
// So the key is checked the way a standalone expression is checked: for its own
// internal consistency, and to record the types the checker solves inside it.
// It is an ordinary expression position at run time too: the key expression
// is evaluated, and its own faults propagate, before the lookup, so a key can
// legally have any type and can still trap on its own terms.
//
// # The consequence that motivated finding it
//
// A prelude constructor in key position — `{Some(2) => v}` — records no
// instantiated signature when nothing checks it, so `Symbol.CallType` is nil
// and internal/irbuild's preludeArgs refuses it under `generic enum over a type
// parameter | Option.Some at Option<T>`. That reads as a missing SOURCE of type
// arguments and is not: `2` determines `Option<Int>` with no expected type, no
// substitution frame and no dictionary, exactly as `x = Some(2)` already does.
// It is one unvisited position, and it is the same shape as the divergence
// inferred.go's TypeParam_ arm was added for — one type resolved concretely
// through one door and abstractly through another.
func (c *checker) checkMapPatternEntries(entries []ast.MapPatternEntry, valTy Type) {
	for _, entry := range entries {
		if entry.Key != nil {
			c.checkNode(entry.Key)
		}
		c.checkPattern(entry.Pattern, valTy)
	}
}

func (c *checker) checkPatternDestructure(n *ast.PatternDestructure) Type {
	valTy := c.checkNode(n.Value)
	c.checkPattern(n.Pattern, valTy)
	c.noteDestructureBindings(patternSites(n.Pattern), n.Value)
	c.registerAssertionHoverAt(n.AssertLine, n.AssertCol, n, "assert", valTy, TypeUnit, TypeUnit)
	if c.subtestsRow != nil {
		// The failure ends the row it is in, which the statement collects.
		c.subtestsRowAsserts = true
		return TypeUnit
	}
	if c.tryUnwinds != nil && c.tryBoundary != "lambda" {
		*c.tryUnwinds = append(*c.tryUnwinds, tryUnwind{
			Flavor: "Result", Err: c.assertionFailureType(), Assertion: true,
			Line: n.AssertLine, Col: n.AssertCol,
		})
	} else {
		c.checkAssertionBoundaryAt(n.Line, n.Col, "assert")
	}
	return TypeUnit
}

// refutableBindingMessage is the error for a binding whose pattern can fail
// to match a value of type t and that has no `else`.
func refutableBindingMessage(t Type) string {
	return fmt.Sprintf("this pattern can fail to match a value of type %s; "+
		"add `else` to handle a value it does not match, or match it with `case` or `if Pattern = expr`", t)
}

// mapBindingHint is the help on a map pattern bound with no `else`: whether
// a key is present is data, so the pattern can fail (spec §11, *Traps, `Option`
// and `Result`).
const mapBindingHint = "a map pattern does not match a map that lacks one of its keys. " +
	"Handle a missing key with `else`, or read one key with `Map.get`, which returns an `Option`"

// setBindingHint is the help on a set pattern bound with no `else`: a set
// pattern tests whether the set holds its elements, which is data.
const setBindingHint = "a set pattern does not match a set that lacks one of its elements. " +
	"Handle that with `else`, or test one element with `Set.contains?`"

// tryUnwrapHint is the help on a refutable binding `Ok(x) = r` or
// `Some(x) = m`, whose author usually wants `try`: it unwraps the value and
// returns early on `Err` or `None`. binding is the name the payload binds.
// It is empty for any other variant or enum. A pipe gets the a `try` stage stage.
func tryUnwrapHint(et *EnumType, variant, binding string, value ast.Node) string {
	var missed, other string
	switch {
	case isStdType(et, stdResultType) && variant == "Ok":
		missed, other = "an `Err`", "`Err`"
	case isStdType(et, stdOptionType) && variant == "Some":
		missed, other = "`None`", "`None`"
	default:
		return ""
	}
	fix := fmt.Sprintf("write `%s = try ...`", binding)
	if b, ok := ungroupExpr(value).(*ast.Binary); ok && b.Op == "|>" {
		fix = fmt.Sprintf("write `%s = ...` and put `try` in front of the pipe's last stage", binding)
	}
	return fmt.Sprintf("`%s(%s)` does not match %s. To unwrap the `%s` and return early on %s, %s",
		variant, binding, missed, et.Name, other, fix)
}

// noFallbackPayloadMessage is the error for an `else` path that produces a
// value when the binding's pattern has no payload the value could stand in for.
const noFallbackPayloadMessage = "this pattern has no single payload a fallback could stand in for; " +
	"every path through `else` must return, break or continue"

// checkPatternBinding checks `Pattern = value [else { ... }]`.
//
// Without `else` the pattern must always match. With one it must be able to
// fail, and every path through the else either leaves (its type is
// Infallible: return, break, continue, or a branch whose paths all do) or
// produces a fallback. A fallback is allowed only when the pattern is one
// variant with a payload whose own pattern always matches (`Some(email)`,
// `Ok((w, h))`, `.Valid{addr:, score:}`): the fallback stands in for that
// payload, and the inner pattern binds from it as it would on a match. In
// the arms form the arms match the value that failed, and the binding's
// pattern plus the arms must be exhaustive by case's rules.
func (c *checker) checkPatternBinding(n *ast.PatternBinding) Type {
	valTy := c.checkNode(n.Value)
	irrefutable, judged := c.patternVerdict(n.Pattern, valTy)
	// Checked once the else is: a fallback (`Some(z) = None else { 0 }`)
	// is part of the binding and determines the payload's type.
	defer c.noteDestructureBindings(patternSites(n.Pattern), n.Value)
	if n.Else == nil {
		if judged && !irrefutable {
			e := TypeError{Line: n.Line, Col: n.Col, Message: refutableBindingMessage(valTy)}
			if p, ok := n.Pattern.(*ast.EnumPattern); ok && p.Binding != "" {
				if et, ok := valTy.(*EnumType); ok {
					if hint := tryUnwrapHint(et, c.variantNameOfPattern(p), p.Binding, n.Value); hint != "" {
						e.Hints = []string{hint}
					}
				}
			}
			switch ast.WithoutAs(n.Pattern).(type) {
			case *ast.MapPattern:
				e.Hints = []string{mapBindingHint}
			case *ast.ListPattern:
				if p := ast.WithoutAs(n.Pattern).(*ast.ListPattern); p.Kind == ast.SeqSet {
					e.Hints = []string{setBindingHint}
				}
			}
			c.report(e)
		}
		return TypeUnit
	}
	if judged && irrefutable {
		c.addError(n.Else.Line, n.Else.Col, "this pattern always matches; remove the else")
	}
	payloadTy, variant, canFallback := c.bindingFallbackPayload(n.Pattern, valTy)
	c.fa.recordBindingFallback(n, payloadTy)
	var expected Type
	if canFallback {
		expected = payloadTy
	}
	// checkElsePath checks one path's type: Infallible leaves; anything
	// else is a fallback for the pattern's payload.
	checkElsePath := func(ty Type, line, col int) {
		if ty == nil || isInfallibleLike(ty) {
			return
		}
		if !canFallback {
			c.addError(line, col, noFallbackPayloadMessage)
			return
		}
		_, _, down := embedsDowncast(payloadTy, ty)
		if err := c.unify(payloadTy, ty, nil); down || (err != nil && !TypesEqual(payloadTy, ty)) {
			c.addMismatch(line, col, payloadTy, ty, c.typef(
				"the fallback stands in for %s's payload of type %s, got %s", variant, payloadTy, ty))
		}
	}
	// The `else` runs where the pattern did not match, which narrows what
	// that proves of a value that is a binding (patternFacts), and each of
	// its arms is checked as a `case` arm is (checkArm), with the binding's
	// pattern an earlier arm that did not match.
	earlier := c.patternFacts(c.narrowableBinding(n.Value), n.Pattern, false)
	if block := n.Else.Block; block != nil {
		restore := c.narrowSubtypes(earlier)
		ty := c.checkBlockExpecting(block, expected)
		restore()
		line, col := block.Line, block.Col
		if len(block.Stmts) > 0 {
			last := block.Stmts[len(block.Stmts)-1]
			if es, ok := last.(*ast.ExprStmt); ok {
				line, col = exprStartLineCol(es.Expr)
			} else {
				line, col = nodeLineCol(last)
			}
		}
		checkElsePath(ty, line, col)
		return TypeUnit
	}
	patterns := []ast.Node{n.Pattern}
	for _, arm := range n.Else.Arms {
		if arm.Guard == nil && arm.Pattern != nil {
			patterns = append(patterns, arm.Pattern)
		}
	}
	c.checkPatternCoverage(n.Else.Line, n.Else.Col, nil, "`else`", patterns, valTy)
	for _, arm := range n.Else.Arms {
		ty := c.checkArm(n.Value, valTy, arm, &earlier, expected)
		line, col := arm.Line, arm.Col
		if arm.Body != nil {
			line, col = exprStartLineCol(arm.Body)
		}
		checkElsePath(ty, line, col)
	}
	return TypeUnit
}

// bindingFallbackPayload reports the type a binding's `else` may fall back
// to: the payload of the one variant the pattern names, when the pattern's
// own payload pattern always matches. variant is that variant's name.
//
// `Some(email)` over Option<String> answers String; `Ok((w, h))` answers the
// tuple; `.Valid{addr:, score:}` and `.Valid(v)` over a struct variant answer
// the anonymous struct of its fields. A pattern with no single payload to
// stand in for (`[first, ..rest]`, `Ok(Some(x))`, a literal) answers false.
func (c *checker) bindingFallbackPayload(pattern ast.Node, t Type) (Type, string, bool) {
	// A value of a subtype of an enum is matched as the enum's.
	et, ok := resolveTypeVar(SubtypeBase(t)).(*EnumType)
	if !ok {
		return nil, "", false
	}
	var name string
	var inner ast.Node
	// An `as` around the whole pattern (`Some(n) as m`) binds the whole
	// value, which a fallback for the payload cannot supply, so it takes the
	// default arm: no fallback.
	switch p := pattern.(type) {
	case *ast.EnumPattern:
		if p.Payload == nil && p.Binding == "" {
			return nil, "", false
		}
		name, inner = c.patternHeadVariant(p.Variant), payloadOfVariantPattern(p)
	case *ast.StructPattern:
		if p.TypeName == nil {
			return nil, "", false
		}
		fields := *p
		fields.TypeName = nil
		name, inner = c.patternHeadVariant(p.TypeName), &fields
	default:
		return nil, "", false
	}
	v := findVariant(et, name)
	if v == nil {
		return nil, "", false
	}
	subs := enumTypeArgSubs(et)
	var payload Type
	switch {
	case v.DataType != nil:
		payload = v.DataType
		if subs != nil {
			payload = Substitute(payload, subs)
		}
	case len(v.Fields) > 0:
		payload = variantFieldsRecord(v, subs)
	default:
		return nil, "", false
	}
	if !c.patternAlwaysMatches(inner, payload) {
		return nil, "", false
	}
	return payload, name, true
}

func (c *checker) checkIf(n *ast.If, expected Type) Type {
	if n.Cond == nil {
		c.addError(n.Line, n.Col, "`if` as a pipe stage requires a piped Bool condition")
		return TypeUnit
	}
	condTy := c.checkNode(n.Cond)
	if n.CondPattern != nil {
		irrefutable, judged := c.patternVerdict(n.CondPattern, condTy)
		c.notePatternBindings(patternSites(n.CondPattern), n.Cond)
		if judged && irrefutable {
			c.reportIrrefutableIfPattern(n, condTy)
		}
		narrowSym, narrowTy := c.narrowingFor(n.Cond, condTy, n.CondPattern)
		return c.checkIfBranches(n, condTy, expected, true, narrowSym, narrowTy)
	}
	c.settleTodo(n.Cond, TypeBool)
	return c.checkIfWithConditionType(n, n.Cond, condTy, expected)
}

// reportIrrefutableIfPattern rejects `if Pattern = value` whose pattern
// matches every value of the value's type: the `if` tests nothing, its first
// branch always runs and an `else` never does. A bare name is the common
// case, and is usually `if x = 0` written for `if x == 0`; when a binding of
// that name and the value's type is already in scope, the hint says so.
func (c *checker) reportIrrefutableIfPattern(n *ast.If, condTy Type) {
	line, col := nodePos(n.CondPattern)
	if col == 0 {
		line, col = n.Line, n.Col
	}
	e := TypeError{Line: line, Col: col, Message: fmt.Sprintf(
		"this pattern always matches a value of type %s, so the `if` has nothing to test; bind it on its own line with `pattern = value`",
		condTy)}
	if p, ok := n.CondPattern.(*ast.IdentPattern); ok {
		if outer := c.outerValueNamed(n, p); outer != nil && outer.Type != nil && TypesEqual(outer.Type, condTy) {
			e.Hints = []string{fmt.Sprintf(
				"`if %s = ...` binds a new `%s`; to compare the existing `%s` with the value, write `if %s == ...`",
				p.Name, p.Name, p.Name, p.Name)}
		}
	}
	c.report(e)
}

// outerValueNamed is the parameter, binding or `once` that p's name refers
// to at n, other than the one p itself binds, or nil.
func (c *checker) outerValueNamed(n *ast.If, p *ast.IdentPattern) *Symbol {
	own := Pos{Line: p.Line, Col: p.Col}
	for scope := c.fa.ScopeAt(Pos{Line: n.Line, Col: n.Col}); scope != nil; scope = scope.Parent {
		sym := scope.LookupLocal(p.Name)
		if sym == nil || sym.Pos == own {
			continue
		}
		before := sym.Pos.Line < n.Line || (sym.Pos.Line == n.Line && sym.Pos.Col < n.Col)
		switch sym.Kind {
		case SymbolParam, SymbolBinding:
			if before {
				return sym
			}
		case SymbolOnce:
			return sym
		}
		return nil
	}
	return nil
}

// checkIfWithConditionType checks n with a condition of type condTy, which
// cond computes: n.Cond, or a pipe's piped value for a bare `if` stage,
// which has none of its own. A wrong condition type is reported at cond.
func (c *checker) checkIfWithConditionType(n *ast.If, cond ast.Node, condTy Type, expected Type) Type {
	if condTy != nil && !TypesEqual(condTy, TypeBool) {
		c.addErrorAt(cond, fmt.Sprintf(
			"if condition must be Bool, got %s", condTy))
	}
	return c.checkIfBranches(n, condTy, expected, false, nil, nil)
}

// narrowSym and narrowTy are the name the first branch narrows and its type
// there (narrowing.go), or nil.
func (c *checker) checkIfBranches(n *ast.If, condTy Type, expected Type, patternInput bool, narrowSym *Symbol, narrowTy Type) Type {
	if !c.elselessLinks[n] && ifChainLacksElse(n) {
		return c.checkElselessIf(n, condTy, expected, patternInput, narrowSym, narrowTy)
	}
	// The test, a condition or a pattern, narrows the bindings it proves a
	// std subtype of in each branch (ifProves).
	checkThen := func(want Type) (ty Type) {
		c.withNarrowing(narrowSym, narrowTy, func() {
			defer c.narrowSubtypes(c.ifProves(n, true))()
			ty = c.checkBlockExpecting(n.Then, want)
		})
		if c.elselessLinks[n] && endsInStatement(n.Then) {
			// A branch of an `if` with no `else` that ends in an `assert`
			// or a `dbg` is a statement, as a Unit branch is.
			ty = TypeUnit
		}
		return ty
	}
	if n.Else == nil {
		// The last `if` of a chain with no final `else`: its branch's own
		// type, which checkElselessIf takes as the chain's.
		return checkThen(expected)
	}

	// Push `expected` into each branch so a generic constructor in a branch tail
	// (`if … { Ok(.Quit) } else { … }`) resolves its dot-leading variant.
	thenTy := checkThen(expected)

	// With nothing expected, the `else` is checked against the first
	// branch's type when it names an enum (earlierArmsExpected).
	elseWant := expected
	if thenTy != TypeInfallible {
		elseWant = earlierArmsExpected(expected, thenTy, n.Else)
	}
	var elseTy Type
	restore := c.narrowSubtypes(c.ifProves(n, false))
	switch e := n.Else.(type) {
	case *ast.Block:
		elseTy = c.checkBlockExpecting(e, elseWant)
	case *ast.If:
		elseTy = c.checkIf(e, elseWant)
	default:
		elseTy = c.checkNodeExpecting(n.Else, elseWant)
	}
	restore()

	// If one branch diverges (Infallible), use the other branch's type.
	if thenTy == TypeInfallible {
		c.settleTodo(n.Then, elseTy)
		return elseTy
	}
	if elseTy == TypeInfallible {
		c.settleTodo(n.Else, thenTy)
		return thenTy
	}

	if thenTy != nil && elseTy != nil {
		// Try unify first so fresh TypeVars in either branch (e.g. `None`
		// widening to `Option<?α>`) bind to the concrete type from the
		// other branch. Fall back to TypesEqual's leniency around
		// unparameterized struct/enum names to avoid regressing
		// pre-existing stdlib shapes.
		if err := c.unify(thenTy, elseTy, nil); err != nil {
			if joined := c.branchesJoin(expected, thenTy, elseTy); joined != nil {
				// A literal branch beside a std numeric subtype it
				// satisfies is that subtype (narrowLiteralJoin).
				thenTy = c.narrowLiteralJoin(joined, []ast.Node{n.Then, n.Else}, []Type{thenTy, elseTy})
			} else if c.elselessLinks[n] {
				// Two branches of a chain with no final `else` that do not
				// join: at least one has a value the chain cannot have.
				c.reportElselessValue(ifChainLinks(n), nil, c.elselessDropped)
				thenTy = nil
			} else if !TypesEqual(thenTy, elseTy) {
				e := errAt(valueExpr(n.Else), c.typef(
					"if/else branch type mismatch: then is %s, else is %s", thenTy, elseTy)).WithHint(c.branchJoinHint(thenTy, elseTy))
				if expected == nil && len(e.Hints) == 0 {
					e = c.valueAnnotationHelp(e, n, thenTy, elseTy, sameSpelling)
				}
				c.report(e)
			}
		} else {
			thenTy = branchJoin(thenTy, elseTy)
		}
	}
	c.registerControlFlowHover(n.Line, n.Col, "if", condTy, thenTy, true, patternInput)
	return thenTy
}

// interfaceBranchJoin is the type of an `if` or `case` whose branches so far
// have type have and whose next branch has type next, two types that do not
// unify, when the position's expected type is written as an interface (an
// annotation, a parameter, a return type) that both implement: the
// expression is that interface, and each branch's value enters it as any
// value entering an interface position does (two Iters, a Range and a List,
// join as `Iter<T>`; a Circle and a Square as a `Shape`). With no such
// expected type it is nil, and the branches' mismatch stands: two types join
// as an interface only where the program says the value is one.
func isInterfaceParam(t Type) bool {
	_, ok := resolveTypeVar(t).(*InterfaceType)
	return ok
}

// branchesJoin is the type of an `if` or `case` whose branches so far
// have type have and whose next branch has type next, two types that do
// not unify: the interface or collection written as the expected type that
// both convert to (interfaceBranchJoin), or where they differ only where a
// subtype meets an ancestor of it, their nearest shared ancestor there
// (subtypeJoin). With no expected type, or one still open in a type
// variable, the subtype join comes first, so the branches decide the
// type and nothing binds the variable to one branch's type. Nil when
// neither joins them.
func (c *checker) branchesJoin(expected, have, next Type) Type {
	if expected == nil || containsTypeVar(expected) {
		if joined := c.subtypeJoin(have, next); joined != nil {
			return joined
		}
	}
	if joined := c.interfaceBranchJoin(expected, have, next); joined != nil {
		return joined
	}
	return c.subtypeJoin(have, next)
}

func (c *checker) interfaceBranchJoin(expected, have, next Type) Type {
	if expected == nil {
		return nil
	}
	// A std collection joins the same way where each branch converts to it
	// (spec §5 *Covariant conversion*): `List<Display>` over a
	// List<Int> and a List<String>.
	// A branch of a subtype joins as the type written too, which it
	// converts up to (subtype.go).
	if InterfaceMembers(resolveTypeVar(expected)) == nil && !convertibleArgs(resolveTypeVar(expected)) &&
		!subtypeInType(have) && !subtypeInType(next) {
		return nil
	}
	subs := map[*TypeParam_]Type{}
	if c.unifyInto(expected, have, subs) != nil || c.unifyInto(expected, next, subs) != nil {
		return nil
	}
	return Substitute(expected, subs)
}

// branchJoinHint is the help for two branch types that do not unify but are
// both an `Iter` of one element: annotate the value's type as that Iter,
// where interfaceBranchJoin joins them. Failing that, it is programJoinHint's.
// Otherwise it is empty.
func (c *checker) branchJoinHint(have, next Type) string {
	for _, t := range []Type{have, next} {
		if InterfaceMembers(resolveTypeVar(t)) != nil {
			return ""
		}
	}
	if h := c.iterElemJoinHint(have, next); h != "" {
		return h
	}
	return c.programJoinHint(have, next)
}

// programJoinHint names the interface two branch types that do not unify
// could join as, when there is one obvious candidate: the only interface
// declared outside std that both implement, and one with no type
// parameters, so its name is the whole annotation. std's interfaces are
// left out, since Display, Debug, Equatable and Hashable are shared by
// nearly every pair of types and naming one would be a guess.
func (c *checker) programJoinHint(have, next Type) string {
	haveName, nextName := interfaceImplName(resolveTypeVar(have)), interfaceImplName(resolveTypeVar(next))
	if haveName == "" || nextName == "" || c.fa == nil {
		return ""
	}
	// The candidates are the interfaces the first type has an impl of that
	// the file names bare; the check that both implement one is the
	// assignment's own.
	seen := map[string]bool{}
	var found []*InterfaceType
	for _, table := range c.implsContext() {
		for name := range table.Impls[haveName] {
			if seen[name] {
				continue
			}
			seen[name] = true
			sym := c.fa.ModuleScope.Lookup(name)
			if sym == nil || sym.Kind != SymbolInterface {
				continue
			}
			iface, ok := sym.Type.(*InterfaceType)
			if !ok || iface.Origin == OriginUnresolved || strings.HasPrefix(iface.Origin, "std/") {
				continue
			}
			if len(iface.TypeParams) == 0 && c.unifyInto(iface, have, nil) == nil && c.unifyInto(iface, next, nil) == nil {
				found = append(found, iface)
			} else if len(iface.TypeParams) != 0 && interfaceImplemented(resolveTypeVar(next), iface.Name, iface.Origin, c.implsContext()) {
				// A generic interface both implement is a candidate too,
				// and one whose arguments the hint would have to guess.
				return ""
			}
		}
	}
	if len(found) != 1 {
		return ""
	}
	iface := found[0]
	return c.typef("both implement %s, and two types join as an interface only where the value's type is written as one: annotate it `: %s`, or declare the function's result as `%s`", iface, iface, iface)
}

// iterElemJoinHint is branchJoinHint's Iter case: both types are an Iter of
// one element.
func (c *checker) iterElemJoinHint(have, next Type) string {
	elem := c.freshTypeVar()
	it := &InterfaceType{Name: "Iter", Origin: "std/iter", TypeArgs: []Type{elem}}
	if c.unifyInto(it, have, nil) != nil || c.unifyInto(it, next, nil) != nil {
		return ""
	}
	e := resolveTypeVar(elem)
	if e == nil || containsTypeVar(e) {
		return ""
	}
	return c.typef("both are an Iter<%s>, and two kinds of Iter join only where the value's type is written as one: annotate it `: Iter<%s>`, or declare the function's result as `Iter<%s>`", e, e, e)
}

// branchJoin answers the type of an `if` or `case` whose branches so far have
// type have and whose next branch has type next, the two having unified. When
// one is an interface the other implements (a `List<Int>` branch beside an
// `Iter<Int>` one, as a generic call does when its expected type is the
// interface), the expression's type is the interface: the concrete branch's
// value enters it, and the interface branch's value cannot become the
// concrete type. The same holds for an enum beside a type it embeds: the
// expression's type is the enum (embedsJoin).
func branchJoin(have, next Type) Type {
	_, haveIface := resolveTypeVar(have).(*InterfaceType)
	_, nextIface := resolveTypeVar(next).(*InterfaceType)
	if nextIface && !haveIface {
		return next
	}
	joined, _ := embedsJoin(have, next)
	return joined
}

// registerCodepointHover records the hover marker for a codepoint literal,
// `'a': Codepoint`, unless an argument-slot hint already holds the position.
func (c *checker) registerCodepointHover(n *ast.CodepointLit) {
	pos := Pos{Line: n.Line, Col: n.Col}
	if _, taken := c.fa.References[pos]; taken {
		return
	}
	c.fa.References[pos] = &Symbol{
		Name: "'" + n.Lexeme + "'",
		Kind: SymbolLiteral,
		Pos:  pos,
		Type: TypeCodepoint,
		Span: len(n.Lexeme) + 2,
	}
}

func (c *checker) registerControlFlowHover(line, col int, keyword string, inputTy, outputTy Type, hasInput bool, patternInput bool) {
	if line <= 0 {
		return
	}
	c.fa.References[Pos{Line: line, Col: col}] = &Symbol{
		Name: keyword,
		Kind: SymbolControlFlow,
		Pos:  Pos{Line: line, Col: col},
		Span: len(keyword),
		ControlFlow: &ControlFlowInfo{
			Keyword:      keyword,
			InputTy:      inputTy,
			OutputTy:     outputTy,
			HasInput:     hasInput,
			PatternInput: patternInput,
		},
	}
}

func (c *checker) checkFieldAccess(n *ast.FieldAccess) Type {
	fieldPos := Pos{Line: n.Field.Line, Col: n.Field.Col}

	if se, ok := n.Object.(*ast.SelfExpr); ok {
		c.addError(se.Line, se.Col, "`self` is an interface type placeholder, not an expression qualifier; use a bare same-owner call or qualify with the concrete type")
		return nil
	}

	// `MyApp.logger`: a field of an application type is an application-field
	// read, never an owner-qualified member (checkAppTypeMembers).
	if read, ok := appReadOf(c.fa, n); ok {
		return c.checkAppFieldRead(n, read)
	}

	// A dotted type name is one name in expression position too. The
	// qualifier in `Probe.Reading.Steady` is the whole `Probe.Reading`, so
	// resolve it as a name before treating it as a traversal — otherwise the
	// leading segment gets looked up on its own, and an importer that bound
	// `Probe.Reading` never bound `Probe`.
	dottedOwner, dottedSym := c.dottedTypeQualifier(n.Object)

	// Members of a dotted owner — its variants, and the functions it
	// declares — reach the checker through the References table, which the
	// builder fills for the qualifiers it saw declared. A name that arrived
	// by import has no entry, and neither does a variant of a dotted enum in
	// any file. Record it here so Step 2 below resolves both the same way it
	// resolves `Option.Some`.
	if dottedSym != nil {
		if member := dottedTypeMember(dottedSym, n.Field.Name); member != nil {
			if _, seen := c.fa.References[fieldPos]; !seen {
				c.fa.References[fieldPos] = member
			}
		}
	}

	var objTy Type
	if dottedOwner != "" && c.qualifierNeedsWholeName(n.Object) {
		// Checking the object would walk into segments that are spelling
		// rather than structure. The name is already resolved; record it so
		// hover and go-to-def see the declaration from either half.
		c.recordDottedQualifier(n.Object, dottedSym)
	} else {
		prevQualifier := c.qualifierNode
		c.qualifierNode = n.Object
		objTy = c.checkNode(n.Object)
		c.qualifierNode = prevQualifier
	}

	// A qualifier synthesized code resolved through the compiler-known
	// route (synthSupportType) has no member reference from the builder,
	// which saw no such name in the file's scope. Record the member, as
	// the builder records `Debug.inspect` in a file that binds `Debug`.
	if o, ok := n.Object.(*ast.TypeIdent); ok && IsSynthesizedLine(o.Line) {
		if _, seen := c.fa.References[fieldPos]; !seen {
			if member := dottedTypeMember(c.fa.References[Pos{Line: o.Line, Col: o.Col}], n.Field.Name); member != nil {
				c.fa.References[fieldPos] = member
			}
		}
	}

	// A variant of an enum named through a whole-file import
	// (`tree.Tree.Leaf`). The qualifier is not one name in this file's scope,
	// so the block above left the variant unrecorded, and the registry
	// fallback below would type it as the declaration itself, its type
	// parameters uninstantiated. Record the variant so Step 2 types it as it
	// types `Tree.Leaf`.
	if owner, isFA := n.Object.(*ast.FieldAccess); isFA && dottedSym == nil && owner.Field != nil {
		if _, seen := c.fa.References[fieldPos]; !seen && c.namespaceQualifiedTypeName(owner) != "" {
			ownerSym := c.fa.References[Pos{Line: owner.Field.Line, Col: owner.Field.Col}]
			if member := dottedTypeMember(ownerSym, n.Field.Name); member != nil && member.Kind == SymbolEnumVariant {
				c.fa.References[fieldPos] = member
			}
		}
	}

	// Step 1: type-qualified method access (`Type.method`).
	// When the object NAMES a type and the field is one of that type's
	// impl-block methods (inherent or
	// interface-impl), resolve to the impl method's symbol and RECORD the
	// reference at the method-name position (powers hover + go-to-def).
	//
	// This runs BEFORE the value-field resolution below: for an OPAQUE type,
	// fieldTypeFromObject would otherwise reject a method name as an
	// inaccessible field (`Set.insert` on the opaque `Set`). Enum-variant
	// access (`Option.Some`, `Direction.North`) is not a type method, so it
	// falls through to Step 2's References-table dispatch.
	var tqTypeName string
	switch o := n.Object.(type) {
	case *ast.TypeIdent:
		// A variant spelled bare (`None`, `Some`, an imported variant) is a
		// value of its enum, not a type qualifier: `None.foo` is a field
		// access on an `Option` and fails as one below.
		if !c.typeIdentNamesVariant(o) {
			tqTypeName = o.Name
		}
	case *ast.FieldAccess:
		tqTypeName = c.namespaceQualifiedTypeName(o)
		if tqTypeName == "" {
			tqTypeName = dottedOwner
		}
	}
	// A file-qualified owner (`calendar.Date`) names WHICH declaration,
	// but the member tables — type-once bindings, type methods, the
	// interface-provider index — are keyed by base name. Try the
	// qualified spelling first so a shadowed type still resolves to the
	// right declaration, then the base name for the tables that only
	// ever knew it by that.
	tqBaseName := tqTypeName
	if i := strings.LastIndex(tqBaseName, "."); i >= 0 {
		tqBaseName = tqBaseName[i+1:]
	}
	if alias := c.qualifierAlias(n.Object); tqTypeName != "" && alias != nil && IsSynthesizedLine(n.Field.Line) {
		// A generated `option_from`'s call of its parent's, a parent the
		// declaration names through an alias (`type Bit Tiny`,
		// `typealias Tiny Small`): the call is the target's.
		if owner := concreteTypeName(alias.Type); owner != "" {
			tqTypeName, tqBaseName = owner, owner
		}
	} else if tqTypeName != "" && c.aliasMemberError(n, tqTypeName) {
		return nil
	}
	// `calendar.DateParts.year`: a function an interface named through its
	// module declares. The tables below are keyed by the base name, which a
	// type this file declares (`struct DateParts`) would answer, so the
	// function is resolved below, from the declaration the qualifier names.
	// A bare owner this file binds to no type (`Box.inspect` where no `Box`
	// is declared or imported) names nothing, so no other file's same-named
	// type or its impls answer it: that would read a type the file cannot
	// see. The access stays untyped, as with no such type in the program.
	// A type parameter is no such name: checking it reports nothing, so
	// the owner counts as unbound only when checking it reported so. An
	// import that brought in nothing (`users.{Admin}` with no module
	// `users`) binds the name to no type either.
	if ident, bare := n.Object.(*ast.TypeIdent); bare && tqTypeName != "" && (c.reportedUndefinedOwner(ident) || c.importedNothing(ident.Name)) {
		tqTypeName = ""
	}
	if tqTypeName != "" && !c.dottedInterfaceFunction(n) {
		// Selective import aliases name the same nominal receiver. Restrict
		// this fallback to an imported type symbol: generated module qualifiers
		// also use TypeIdent nodes and must retain their module spelling.
		if ident, ok := n.Object.(*ast.TypeIdent); ok {
			if alias := c.fa.ModuleScope.Lookup(ident.Name); alias != nil && alias.Resolved != nil {
				real := alias
				for real.Resolved != nil {
					real = real.Resolved
				}
				switch real.Kind {
				case SymbolStruct, SymbolType, SymbolEnum:
					if canonical := concreteTypeName(real.Type); canonical != "" {
						tqBaseName = canonical
					}
				}
			}
		}
		sym := c.lookupTypeOnceSymbol(tqTypeName, n.Field.Name)
		if sym == nil && tqBaseName != tqTypeName {
			sym = c.lookupTypeOnceSymbol(tqBaseName, n.Field.Name)
		}
		if sym == nil {
			sym = c.ownerOnceSymbol(n.Object, n.Field.Name)
		}
		if sym != nil {
			c.fa.References[fieldPos] = sym
			c.ensureOnceType(sym)
			if sym.Type != nil {
				return sym.Type
			}
		}
		// Spec §12, *Function Name Collisions*: a method name a type implements under two interfaces can't be
		// disambiguated by the type qualifier — interface-qualification is
		// required. (The type's own impl methods collapse into one TypeMethods
		// slot, so the count must come from the interface set, not the slot.)
		// One origin for both spellings: the qualified form and the base form
		// name the SAME declaration (`calendar.Error` and, under a selective
		// import, `Error`), and only the registry resolves both.
		// Each provider is an interface's identity, so impls of two
		// interfaces of one name from two files (`a.Show`, `b.Show`) are
		// two providers, named through their files.
		recvOrigin := c.receiverOriginForReceiver(n.Object, tqTypeName, tqBaseName)
		providers := c.interfacesWritingMethod(tqBaseName, recvOrigin, n.Field.Name)
		if len(providers) >= 2 {
			shown := shownInterfaces(providers)
			c.addError(fieldPos.Line, fieldPos.Col, fmt.Sprintf(
				"type '%s' impl %s, which each declare '%s' — type-qualified '%s.%s(...)' is ambiguous; qualify by interface, e.g. '%s.%s(...)'",
				tqTypeName, quoteNames(shown), n.Field.Name,
				tqTypeName, n.Field.Name, shown[0], n.Field.Name))
			if it := c.implementedInterface(tqBaseName, providers[0]); it != nil {
				if ft := interfaceMethodFuncType(it, n.Field.Name); ft != nil {
					return ft
				}
			}
			return nil
		}
		sym = c.lookupTypeMethodSymbol(tqTypeName, n.Field.Name, recvOrigin)
		if sym == nil && tqBaseName != tqTypeName {
			sym = c.lookupTypeMethodSymbol(tqBaseName, n.Field.Name, recvOrigin)
		}
		if sym != nil {
			c.fa.References[fieldPos] = sym
			if c.calleeNode != ast.Node(n) {
				// `f = Codepoint.option_from`: a function value. A call's
				// function is known once its impl is chosen
				// (refuseProvidedConversionCalls).
				c.refuseProvidedConversion(fieldPos, resolveRef(sym).Node, nil, sym.Type)
			}
			if sym.Type != nil {
				return sym.Type
			}
		}
		// Spec §12, default implementations: a method the type doesn't write itself but inherits as a
		// default from the single interface that declares it is reachable
		// type-qualified, typed from that interface's signature. The
		// reference names the interface's method, as `Pairs.second` does,
		// so a generic default's call records its instantiation there.
		// The interface need not be in this file's scope: the default is
		// the type's member as a function the impl writes is, so it is read
		// from the interface's own declaration when this file names none.
		// Debug's functions are every type's so, with a block of Debug or
		// none (universalDebugFor).
		if len(providers) == 1 {
			if it := c.implementedInterface(tqBaseName, providers[0]); it != nil {
				if ft := interfaceMethodFuncType(it, n.Field.Name); ft != nil {
					if _, recorded := c.fa.References[fieldPos]; !recorded {
						if msym := c.fa.interfaceMemberAt(it, n.Field.Name); msym != nil {
							c.fa.References[fieldPos] = msym
						}
					}
					if self := c.fa.qualifierType(n); self != nil && !genericWithoutArgs(self) && it.SelfParam != nil && c.calleeNode != ast.Node(n) {
						// `f = Square.describe`: a function value, for the
						// type that qualifies it, where a call's arguments
						// would say which. A generic type's arguments are
						// the expected function type's to say.
						vt := typeParamQualifiedMethodFuncType(it, n.Field.Name, self)
						c.attachCallTypeArgs(n, vt, map[*TypeParam_]Type{it.SelfParam: self})
						return vt
					}
					return ft
				}
			}
		}
	}

	// Step 1.5: field-based resolution against the object's type. Wins for
	// struct/enum field access. When the object is a module or enum reference
	// (no value-type, no fields), this is a no-op and Step 2 dispatches via
	// the References table.
	if objTy != nil && tqTypeName == "" {
		if ty, ok := fieldTypeFromObject(c, objTy, n.Field.Name, fieldPos); ok {
			if ty != nil {
				c.recordTupleItem(n, objTy)
			}
			return ty
		}
	}

	// When the object is an interface type, prefer the interface's declared
	// method signature over any single impl's concrete type. Picking one
	// impl's signature mis-binds the call's scrutinee/return types (e.g.
	// `Iter.each_while?(x, y)` must take `y: (T) -> Bool`, not whichever impl
	// the builder happened to register), and blowing up to a proper dispatch
	// mechanism isn't needed here — the interface's own MethodSig is enough
	// to type the call.
	//
	// Only an interface NAME qualifies a function (`Display.to_string`,
	// tqTypeName set). A VALUE of interface type (a parameter, binding or
	// field) has no members besides fields, and an interface has no fields:
	// `h.name` falls through to the terminal's "no field" error, whose hint
	// names the qualified call.
	if ifaceTy, ok := interfaceObjectType(c, n.Object, objTy); ok && tqTypeName != "" {
		if ft := interfaceMethodFuncType(ifaceTy, n.Field.Name); ft != nil {
			// `display.Display.to_string`: an interface named through its
			// module has no reference at the function's name, which the
			// bare `Display.to_string` gets from the builder. Record the
			// interface's function there, so a value or a call of it is
			// typed and instantiated as the bare spelling's is.
			if owner, isFA := n.Object.(*ast.FieldAccess); isFA && owner.Field != nil {
				if _, recorded := c.fa.References[fieldPos]; !recorded {
					ownerSym := c.fa.References[Pos{Line: owner.Field.Line, Col: owner.Field.Col}]
					if member := dottedTypeMember(ownerSym, n.Field.Name); member != nil && member.Kind == SymbolInterfaceMethod {
						c.fa.References[fieldPos] = member
					}
				}
			}
			return ft
		}
		// Interface exists but method isn't found on it — fall through to
		// Step 2's References-table dispatch, which at worst returns nil
		// and lets checkCall validate arguments permissively.
	}

	// Step 2: dispatch qualified-name access via the References table.
	// This is the primary path for module-qualified calls (`io.print`,
	// `Map.get`) and enum-qualified variant access (`Option.None`,
	// `Direction.North`) — the builder pre-populates References[fieldPos]
	// with the resolved member symbol whenever `n.Object` is a known
	// module or enum. Under the collision-error rule, an identifier
	// can't be both a local value-binding and an imported module, so
	// this path is unambiguous: if Step 1's field access didn't apply,
	// the object is a module/enum reference and References gives the
	// answer.
	//
	// A struct field named through its type (`Settings.tag`) is no member
	// of the type: it is an application-field read, resolved above, or the
	// error below. The builder records the field there for the editor, with
	// the field's type, which does not make `Settings.tag` a value.
	typeQualifiedField := false
	if sym, ok := c.fa.References[fieldPos]; ok {
		real := sym
		for real.Resolved != nil {
			real = real.Resolved
		}
		c.ensureOnceType(real)
		typeQualifiedField = tqTypeName != "" && real.Kind == SymbolField
	}
	if sym, ok := c.fa.References[fieldPos]; ok && sym.Type != nil && !typeQualifiedField {
		c.checkModuleMemberVisibility(n.Object, n.Field, sym)
		// Nullary variant qualified access (`Option.None`, `Color.Red`)
		// carries the enum's original TypeParam_ pointers in its Type. At
		// each use site, instantiate those callee-scope params as fresh
		// TypeVars so unrelated `case` branches that share the same
		// nullary variant don't conflict (`Some(v) -> Option.Some(v) | None
		// -> Option.None` would otherwise read as Option<U> | Option<T>).
		// Data-carrying variants (FuncType) are left raw — checkCall
		// routes them through checkGenericCall, which handles per-call
		// substitution itself; instantiating here would strip the
		// TypeParam_ markers checkGenericCall keys on. checkTypeIdent
		// applies the same EnumType-only rule on the bare-name path.
		real := sym
		if real.Resolved != nil {
			real = real.Resolved
		}
		if real.Kind == SymbolEnumVariant {
			// A variant named through its enum builds a value of the enum
			// (refuseOpaqueVariant).
			c.refuseOpaqueVariant(fieldPos.Line, fieldPos.Col, enumOfVariantSymbol(real), real.Name)
			if _, isEnum := sym.Type.(*EnumType); isEnum {
				inst := instantiateUnboundCalleeParams(sym.Type, c.fnTypeParams, c)
				if et, isInst := inst.(*EnumType); isInst && len(et.TypeArgs) > 0 {
					// Record this site's instantiation, so the IR builder
					// can build the value where no expected type names
					// the instance (a list element, a call argument).
					ref := *sym
					ref.VariantType = inst
					c.fa.References[fieldPos] = &ref
				}
				return inst
			}
		}
		return sym.Type
	}

	// A file API object names the file's root-level declarations and nothing
	// else. The builder records `file.member` against the imported file's
	// scope, so no reference means the file declares no such member: report it
	// here rather than fall through to the permissive `return nil`, which let
	// `io.bogus(1)` check clean and left the IR builder to decline the call.
	if tqTypeName == "" && c.reportMissingFileMember(n) {
		return nil
	}

	if tqTypeName != "" {
		if et, ok := c.reg.Lookup(tqTypeName).(*EnumType); ok && et != nil {
			if ty := qualifiedEnumVariantAccessType(et, n.Field.Name); ty != nil {
				return ty
			}
		}
	}

	// Fail-loud field-access guard. Reaching here means the field resolved to
	// no field (step 1.5), no method (step 1.6), and no module/enum member
	// (step 2). For a *resolved, concrete* receiver the field genuinely does
	// not exist — report it at compile time instead of returning a permissive
	// nil that traps at runtime ("struct '' has no field 'x'"). The guard is
	// structural: an unresolved inference var (`*TypeVar`), a bare type param
	// (`*TypeParam_`), or a nil object matches no case below and falls through
	// to `return nil` with NO error — "I can't resolve this field yet, but
	// that isn't a mistake" (keeps inferred-lambda field access working; bare
	// type-param field access is a separate increment).
	//
	// Type-qualified access (`Type.member`, tqTypeName set) that
	// resolved no type method (Step 1), interface method (Step 1.6), or member /
	// enum variant (Step 2) means the member does not exist on the type. Report
	// it — covering both a call callee (`List.empty()`) and a bare value access
	// (`Option.Bogus`). Scoped to a qualifier naming a real type, since an
	// undefined type already errored.
	//
	// A TYPE-PARAMETER qualifier is resolved here too, ahead of that scope. It
	// is not in the registry, and checkTypeParamQualifiedCall covers only a
	// CALL: that function runs from checkCall alone. Without this, a bare
	// `T.member` would fall through to `return nil` for ANY member name,
	// including one no type in the program declares, and the program would die
	// at run time on `unknown builtin 'T.member'`. It is resolved here for the
	// same reason as the concrete guard above: this terminal is the one point
	// that sees a call callee and a bare value, so one rule covers both and
	// neither double-reports. The member's reference is the bound's function,
	// read in the bound interface's own file, so `T.show` under `where T:
	// b.Show` names b's Show however this file binds the name `Show`, and
	// its callee is that interface's function (Callee.Owner).
	if tp, providers, ok := c.typeParamQualifiedMember(n); ok {
		if len(providers) == 1 {
			if msym := c.fa.interfaceMemberAt(providers[0], n.Field.Name); msym != nil {
				c.fa.References[fieldPos] = msym
			}
			return typeParamQualifiedMethodFuncType(providers[0], n.Field.Name, tp)
		}
		c.reportTypeParamQualifiedMember(n, tp, providers)
		return nil
	}
	if c.undeterminedOwnerQualifier(n) {
		return nil
	}
	if tqTypeName != "" {
		if c.reg.Lookup(tqTypeName) != nil || c.reg.Lookup(tqBaseName) != nil {
			if st, isStruct := c.reg.Lookup(tqTypeName).(*StructType); isStruct {
				if _, isField := scopedField(st, n.Field.Name); isField {
					// `Settings.tag` names a field: it is an application
					// read once some entry boot returns Settings, and none
					// in this project does.
					c.addError(fieldPos.Line, fieldPos.Col, fmt.Sprintf(
						"`%s.%s` reads an application field only when an entry boot returns `%s`, and no `fn boot` in this project does; check the entry file that boots it",
						tqTypeName, n.Field.Name, tqTypeName))
					return nil
				}
			}
			if hidden := c.fa.unseenTypeMethod(tqTypeName, n.Field.Name); hidden != nil {
				c.report(c.fa.unseen(c.fa.Program().Packages, hidden, tqTypeName+"."+n.Field.Name, fieldPos.Line, fieldPos.Col))
				return nil
			}
			hint := emptyCollectionLiteralHint(c.reg.Lookup(tqTypeName), n.Field.Name)
			if hint == "" {
				hint = membershipHint(stdCollectionName(c.reg.Lookup(tqTypeName)), n.Field.Name)
			}
			alias := ""
			if hint == "" {
				hint, alias = c.aliasMemberHint(tqTypeName, n.Field.Name)
			}
			if hint == "" {
				hint = c.iterMemberHint(c.reg.Lookup(tqTypeName), n.Field.Name)
			}
			if hint == "" {
				hint = didYouMean(n.Field.Name, c.typeMemberNames(tqTypeName))
			}
			e := TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
				"type '%s' has no member '%s'", tqTypeName, n.Field.Name)}.coded(NoTypeMemberCode, tqTypeName, n.Field.Name).WithHint(hint)
			if alias != "" {
				// `List.head` is `List.first`: the fix writes the name.
				e = e.withFix(nameFix("Write `"+tqTypeName+"."+alias+"`", n.Field, alias))
			}
			c.report(e)
		}
		return nil
	}
	if tqTypeName == "" {
		// `views.record(...)` where a local named `views` shadows the file
		// `db::views`: the hint says how to reach the file.
		if obj, isIdent := n.Object.(*ast.Ident); isIdent && objTy != nil {
			if hint := c.fa.shadowedFileHint(obj.Name, n.Field.Name, c.fa.References[Pos{Line: obj.Line, Col: obj.Col}]); hint != "" {
				c.report(TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
					"%s has no field '%s'", resolveTypeVar(objTy), n.Field.Name)}.WithHint(hint))
				return nil
			}
		}
		// A value of interface type (an existential) has no fields: an
		// interface declares functions only.
		if it, ok := interfaceObjectType(c, n.Object, objTy); ok {
			hint := fmt.Sprintf(
				"an interface declares functions only; declare `fn %s(value: self) -> ...` in '%s' and call `%s.%s(value)`",
				n.Field.Name, it.Name, it.Name, n.Field.Name)
			if interfaceMethodFuncType(it, n.Field.Name) != nil {
				hint = fmt.Sprintf("`%s` declares `fn %s`; call it as %s",
					it.Name, n.Field.Name, qualifiedCallSpellings([]string{it.Name}, n.Field.Name, n.Object))
			}
			c.report(TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
				"interface '%s' has no field '%s'", it.Name, n.Field.Name)}.WithHint(hint))
			return nil
		}
		// A value of a subtype is read as its base's (fieldTypeFromObject).
		switch rt := resolveTypeVar(SubtypeBase(objTy)).(type) {
		case *StructType:
			e := TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
				"struct '%s' has no field '%s'", rt.Name, n.Field.Name)}.coded(NoFieldCode, rt.Name, n.Field.Name)
			if te, ok := fieldTryOnRead(e, n, rt.Fields); ok {
				c.report(te)
				break
			}
			if call := c.methodCalls[n]; call != nil {
				if ce, ok := c.methodCallConfusion(e, call, n, objTy); ok {
					c.report(ce)
					break
				}
			}
			c.report(e.WithHint(c.structFunctionNotFieldHint(rt, n.Field.Name, n.Object)))
		case *EnumType:
			c.report(c.methodCallError(n, objTy, fmt.Sprintf(
				"enum '%s' has no field '%s' (match on its variants instead)", rt.Name, n.Field.Name)))
		case *DistinctType:
			c.report(c.methodCallError(n, objTy, fmt.Sprintf(
				"'%s' has no field '%s'", rt.Name, n.Field.Name)))
		case *TypeParam_:
			// A type parameter has no fields, bounded or not: its bounds
			// declare functions only.
			c.report(TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
				"type parameter `%s` has no field '%s'", rt.Name_, n.Field.Name)}.WithHint(c.typeParamFunctionNotFieldHint(rt, n.Field.Name, n.Object)))
		case *AnonStructType, *TupleType, *PrimitiveType, *ListType, *MapType, *FuncType:
			if anon, ok := rt.(*AnonStructType); ok {
				e := TypeError{Line: fieldPos.Line, Col: fieldPos.Col, Message: fmt.Sprintf(
					"%s has no field '%s'", rt, n.Field.Name)}.coded(NoFieldCode, rt.String(), n.Field.Name)
				if te, ok := fieldTryOnRead(e, n, anon.Fields); ok {
					c.report(te)
					break
				}
			}
			hint := membershipHint(stdCollectionName(rt), n.Field.Name)
			if hint == "" && c.methodCalls[n] == nil {
				hint = c.functionNotFieldHint(objTy, n)
			}
			c.report(c.methodCallError(n, objTy, fmt.Sprintf(
				"%s has no field '%s'", rt, n.Field.Name)).WithHint(hint))
		}
	}
	return nil
}

// typeIdentNamesVariant reports whether a capitalized name in expression
// position denotes an enum variant and no type of that name exists, so that
// `X.y` reads a field of the variant's value rather than a member of a type.
func (c *checker) typeIdentNamesVariant(id *ast.TypeIdent) bool {
	sym, ok := c.fa.References[Pos{Line: id.Line, Col: id.Col}]
	if !ok {
		return false
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	return sym.Kind == SymbolEnumVariant && c.reg.Lookup(id.Name) == nil
}

// dottedTypeQualifier resolves an expression's object as a dotted type name —
// `Probe.Reading` in `Probe.Reading.Steady` — and returns that name with the
// symbol it denotes.
//
// The lookup is by the whole name, because that is the only name there is: a
// dotted declaration puts one symbol in scope and the dot in it is spelling.
// Anything that isn't a type resolves to "" and leaves the ordinary
// value-traversal path alone, so `config.server.port` is untouched.
func (c *checker) dottedTypeQualifier(obj ast.Node) (string, *Symbol) {
	fa, ok := obj.(*ast.FieldAccess)
	if !ok || c.fa == nil || c.fa.ModuleScope == nil {
		return "", nil
	}
	path := fieldAccessPath(fa)
	if len(path) < 2 {
		return "", nil
	}
	name := strings.Join(path, ".")
	sym := c.fa.ModuleScope.Lookup(name)
	if sym == nil {
		return "", nil
	}
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	switch real.Kind {
	case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
		// The binding, not what it resolves to: naming the qualifier is a use
		// of the import that bound it, and that is judged by symbol identity.
		return name, sym
	}
	return "", nil
}

// qualifierNeedsWholeName reports whether checking the object as an expression
// would walk into a segment that is not a name on its own. True exactly when
// the References table doesn't already identify the qualifier — where it does,
// the existing path resolved the name and its halves already have their
// references recorded.
func (c *checker) qualifierNeedsWholeName(obj ast.Node) bool {
	fa, ok := obj.(*ast.FieldAccess)
	if !ok {
		return false
	}
	return c.namespaceQualifiedTypeName(fa) == ""
}

// qualifiedEnumVariantAccessType types a variant reached through a
// file-qualified enum path (`calendar.Error.InvalidFormat`). The qualifier only
// selects which declaration `et` is; the resulting type is that
// declaration, unrenamed. Identity lives in (Origin, Name), so a copy
// whose Name carried the qualifier would be a *different* type from the
// one the enum's own signatures name — `expected Error, got
// calendar.Error`.
func qualifiedEnumVariantAccessType(et *EnumType, variantName string) Type {
	if et == nil || variantName == "" {
		return nil
	}
	for _, variant := range et.Variants {
		if variant.Name != variantName {
			continue
		}
		if variant.DataType == nil {
			return et
		}
		return &FuncType{Params: []Type{variant.DataType}, Return: et}
	}
	return nil
}

// dottedInterfaceFunction reports whether n names a function the interface
// its dotted qualifier names declares (`calendar.DateParts.year`), by that
// interface's declaration.
func (c *checker) dottedInterfaceFunction(n *ast.FieldAccess) bool {
	owner, ok := n.Object.(*ast.FieldAccess)
	if !ok || owner.Field == nil || n.Field == nil {
		return false
	}
	sym := c.fa.References[Pos{Line: owner.Field.Line, Col: owner.Field.Col}]
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym == nil || sym.Kind != SymbolInterface {
		return false
	}
	member := dottedTypeMember(sym, n.Field.Name)
	return member != nil && member.Kind == SymbolInterfaceMethod
}

// dottedTypeMember finds a member of a dotted owner by name — a variant of a
// dotted enum, or a function the declaration carries.
func dottedTypeMember(owner *Symbol, name string) *Symbol {
	if owner == nil {
		return nil
	}
	// An imported binding carries no members of its own; the declaration it
	// resolves to is where they live.
	real := owner
	if real.Resolved != nil {
		real = real.Resolved
	}
	if real.Members == nil {
		return nil
	}
	member, ok := real.Members[name]
	if !ok || member == nil {
		return nil
	}
	return member
}

// recordDottedQualifier points both halves of a dotted qualifier at the
// declaration, so hovering either one describes the name they spell together
// — the same answer the type position gives.
func (c *checker) recordDottedQualifier(obj ast.Node, sym *Symbol) {
	fa, ok := obj.(*ast.FieldAccess)
	if !ok || sym == nil || c.fa == nil {
		return
	}
	if fa.Field != nil {
		c.fa.References[Pos{Line: fa.Field.Line, Col: fa.Field.Col}] = sym
	}
	switch base := fa.Object.(type) {
	case *ast.TypeIdent:
		c.fa.References[Pos{Line: base.Line, Col: base.Col}] = sym
	case *ast.Ident:
		c.fa.References[Pos{Line: base.Line, Col: base.Col}] = sym
	}
}

func (c *checker) namespaceQualifiedTypeName(n *ast.FieldAccess) string {
	if c == nil || c.fa == nil || n == nil || n.Field == nil {
		return ""
	}
	pos := Pos{Line: n.Field.Line, Col: n.Field.Col}
	sym := c.fa.References[pos]
	if sym == nil {
		return ""
	}
	real := sym
	if real.Resolved != nil {
		real = real.Resolved
	}
	switch real.Kind {
	case SymbolStruct, SymbolEnum, SymbolType, SymbolTypeAlias, SymbolInterface:
		// A file-qualified path (`calendar.Date`) selects WHICH
		// declaration, which matters when a local type shadows the base
		// name. Return the dotted form when the registry knows it so
		// that selection survives; callers that key member tables by
		// base name fall back via typeMemberLookupNames.
		if strings.Contains(sym.Name, ".") {
			return sym.Name
		}
		if path := fieldAccessPath(n); len(path) >= 2 {
			qualified := strings.Join(path, ".")
			if c.reg != nil && c.reg.Lookup(qualified) != nil {
				return qualified
			}
		}
		return real.Name
	default:
		return ""
	}
}

func fieldAccessPath(n *ast.FieldAccess) []string {
	if n == nil || n.Field == nil {
		return nil
	}
	var prefix []string
	switch o := n.Object.(type) {
	case *ast.Ident:
		prefix = []string{o.Name}
	case *ast.TypeIdent:
		prefix = []string{o.Name}
	case *ast.FieldAccess:
		prefix = fieldAccessPath(o)
	default:
		return nil
	}
	if len(prefix) == 0 {
		return nil
	}
	return append(prefix, n.Field.Name)
}

// structSubs returns the TypeParam_ → TypeArg substitution map for a
// generic struct instantiation (e.g. Pair<Int, String> with TypeParamDefs
// [A, B] yields {A: Int, B: String}). Returns nil when the struct isn't
// generic or has no TypeArgs at this site.
func structSubs(st *StructType) map[*TypeParam_]Type {
	if len(st.TypeParamDefs) == 0 || len(st.TypeArgs) == 0 {
		return nil
	}
	subs := make(map[*TypeParam_]Type, len(st.TypeParamDefs))
	for i, def := range st.TypeParamDefs {
		if i < len(st.TypeArgs) {
			subs[def] = st.TypeArgs[i]
		}
	}
	return subs
}

// fieldTypeFromObject resolves X.Y as a direct field access on X's type, and
// (on success) also updates References[fieldPos] so hover/go-to-def land on
// the field symbol rather than any module export the builder may have
// optimistically recorded. Returns (nil, false) when the object type is not
// struct-like or has no matching field. A value of a subtype is read as its
// base's (spec §4 *Subtypes*): `r.x` with `r` a subtype of a struct reads
// the struct's field.
func fieldTypeFromObject(c *checker, objTy Type, fieldName string, fieldPos Pos) (Type, bool) {
	// A solved inference variable is its solution: `v.first` where v came back
	// from a generic call whose argument fixed it.
	switch ty := resolveTypeVar(SubtypeBase(objTy)).(type) {
	case *StructType:
		ty = canonicalStructForFieldAccess(c, ty)
		// Opaque-types: field access on an opaque struct (inline-body
		// opaque) from outside its file exposes the field
		// representation. Block it; field access in its file is the
		// owner's right. Mirrors the destructuring boundary check.
		if name, home := c.opaqueOutside(ty); name != "" {
			c.addError(fieldPos.Line, fieldPos.Col, fmt.Sprintf(
				"cannot access field '%s' of opaque type '%s' outside %s — use an exported accessor",
				fieldName, name, home))
			return nil, true
		}
		// For generic structs (e.g. Pair<Int, String>), substitute the
		// instantiated TypeArgs into the declared field type so hover and
		// downstream checks see `Int` rather than the raw `A`.
		subs := structSubs(ty)
		for _, f := range ty.Fields {
			if f.Name == fieldName {
				resolvedTy := f.Type
				if subs != nil {
					resolvedTy = Substitute(resolvedTy, subs)
				}
				// The struct's defining Symbol: the declaration ty is, which
				// may be one of several block-local structs of its name.
				structSym := c.structDeclSymbol(ty)
				if structSym != nil {
					real := structSym
					if real.Resolved != nil {
						real = real.Resolved
					}
					if fieldSym, ok := real.Members[f.Name]; ok {
						// Don't mutate the shared declared-symbol's Type
						// (that's the source of truth for the raw decl).
						// Stash the instantiated type on a fresh proxy so
						// hover at this Pos reads the concrete type.
						proxy := *fieldSym
						proxy.Type = resolvedTy
						c.fa.References[fieldPos] = &proxy
					}
				}
				if c.fa != nil {
					if _, ok := c.fa.References[fieldPos]; !ok {
						c.fa.References[fieldPos] = &Symbol{
							Name: f.Name,
							Kind: SymbolField,
							Pos:  fieldPos,
							Type: resolvedTy,
						}
					}
				}
				return resolvedTy, true
			}
		}
	case *AnonStructType:
		for _, f := range ty.Fields {
			if f.Name == fieldName {
				// The field the anonymous type's annotation or literal
				// declares; with none, a field Symbol at the access
				// position, so hover still renders `x: Int`.
				c.fa.References[fieldPos] = c.anonFieldRef(f, fieldPos)
				return f.Type, true
			}
		}
	case *EnumType:
		for i, v := range ty.Variants {
			for _, f := range v.Fields {
				if f.Name == fieldName {
					if variantSym := c.fa.ModuleScope.Lookup(v.Name); variantSym != nil {
						if variantSym.Resolved != nil {
							variantSym = variantSym.Resolved
						}
						if fieldSym, ok := variantSym.Members[f.Name]; ok {
							c.fa.References[fieldPos] = fieldSym
						}
					}
					return c.enumFieldAgreed(ty, i, f.Type, fieldName, fieldPos), true
				}
			}
			if v.DataType != nil {
				if st, ok := v.DataType.(*StructType); ok {
					for _, f := range st.Fields {
						if f.Name == fieldName {
							if structSym := c.structDeclSymbol(st); structSym != nil {
								if fieldSym, ok := structSym.Members[f.Name]; ok {
									c.fa.References[fieldPos] = fieldSym
								}
							}
							return c.enumFieldAgreed(ty, i, f.Type, fieldName, fieldPos), true
						}
					}
				}
			}
		}
	case *TupleType:
		return c.tupleItemType(ty, fieldName, fieldPos)
	case *DistinctType:
		// A named tuple reads its items as the tuple it wraps does:
		// `Pair(1, "x").first`.
		if tup, isTuple := distinctInnerOf(ty).(*TupleType); isTuple {
			if name, home := c.opaqueOutside(ty); name != "" {
				if _, ordinal := ast.TupleOrdinalIndex(fieldName); ordinal {
					c.addError(fieldPos.Line, fieldPos.Col, fmt.Sprintf(
						"cannot read item '%s' of opaque type '%s' outside %s — use an exported accessor",
						fieldName, name, home))
					return nil, true
				}
			}
			return c.tupleItemType(tup, fieldName, fieldPos)
		}
	}
	return nil, false
}

// recordTupleItem records n, a field access the checker accepted over a
// value of type objTy, in FileAnalysis.TupleItems when it reads an item of
// a tuple or a named tuple, so the IR builder reads the item's slot rather
// than a field of that name.
func (c *checker) recordTupleItem(n *ast.FieldAccess, objTy Type) {
	if c.fa == nil {
		return
	}
	i, ordinal := ast.TupleOrdinalIndex(n.Field.Name)
	if !ordinal {
		return
	}
	switch ty := resolveTypeVar(SubtypeBase(objTy)).(type) {
	case *TupleType:
	case *DistinctType:
		if _, isTuple := distinctInnerOf(ty).(*TupleType); !isTuple {
			return
		}
	default:
		return
	}
	if c.fa.TupleItems == nil {
		c.fa.TupleItems = map[*ast.FieldAccess]int{}
	}
	c.fa.TupleItems[n] = i
}

// tupleItemType is the type of the tuple item an ordinal name reads
// (`pair.first`, spec §4 *Tuples*), recorded at the name for hover. A
// tuple has no other fields, and an ordinal past its last item is an error
// that says how many it has.
func (c *checker) tupleItemType(ty *TupleType, fieldName string, fieldPos Pos) (Type, bool) {
	i, ordinal := ast.TupleOrdinalIndex(fieldName)
	if !ordinal {
		return nil, false
	}
	if i >= len(ty.Elems) {
		last, _ := ast.TupleOrdinal(len(ty.Elems) - 1)
		c.addError(fieldPos.Line, fieldPos.Col, c.typef(
			"%s has %d items, so it has no `%s`; its last is `%s`", ty, len(ty.Elems), fieldName, last))
		return nil, true
	}
	if c.fa != nil {
		c.fa.References[fieldPos] = &Symbol{
			Name: fieldName,
			Kind: SymbolField,
			Pos:  fieldPos,
			Type: ty.Elems[i],
		}
	}
	return ty.Elems[i], true
}

func canonicalStructForFieldAccess(c *checker, ty *StructType) *StructType {
	if c == nil || ty == nil || len(ty.Fields) > 0 {
		return ty
	}
	withTypeArgs := func(st *StructType) *StructType {
		if st == nil || len(st.Fields) == 0 {
			return ty
		}
		if len(ty.TypeArgs) == 0 {
			return st
		}
		copy := *st
		copy.TypeArgs = ty.TypeArgs
		return &copy
	}
	if c.reg != nil {
		if st, ok := c.reg.Lookup(ty.Name).(*StructType); ok {
			if resolved := withTypeArgs(st); len(resolved.Fields) > 0 {
				return resolved
			}
		}
	}
	if c.fa != nil && c.fa.ModuleScope != nil {
		if sym := lookupSymbolDeep(c.fa.ModuleScope, ty.Name); sym != nil {
			real := sym
			if real.Resolved != nil {
				real = real.Resolved
			}
			if st, ok := real.Type.(*StructType); ok {
				return withTypeArgs(st)
			}
		}
	}
	return ty
}

func (c *checker) checkTryOp(n *ast.TryOp) Type {
	if n.Expr == nil {
		c.addError(n.Line, n.Col, "`try` goes in front of the expression whose Err or None it propagates")
		return nil
	}
	inputTy := c.checkNode(n.Expr)
	c.registerTryOpHover(n, inputTy)
	return c.unwrapTryResult(inputTy, n, n.Expr)
}

func (c *checker) checkTryOpExpecting(n *ast.TryOp, expected Type) Type {
	if n.Expr == nil || expected == nil {
		return c.checkTryOp(n)
	}
	inputTy := c.checkNodeExpecting(n.Expr, stdResultShape(expected, c.freshTypeVar()))
	c.registerTryOpHover(n, inputTy)
	return c.unwrapTryResult(inputTy, n, n.Expr)
}

// registerTryOpHover stores a SymbolTryOp marker at the `try`'s
// position. n.Line / n.Col come from the `try` token in the parser, so the
// marker covers exactly the `try`. The renderer uses InputTy
// to derive the success and Err / None branches and Boundary to label where
// the `try` unwinds to. Skipped when the input type wasn't resolved (the
// checker would already have reported the failure).
//
// Called from checkTryOp for `try r` and from the pipe branch in checkBinary for
// a `try` stage (`x |> try r()`): both paths must register, otherwise hover misses
// on one of the two.
func (c *checker) registerTryOpHover(n *ast.TryOp, inputTy Type) {
	if n.Line <= 0 || inputTy == nil {
		return
	}
	c.fa.References[Pos{Line: n.Line, Col: n.Col}] = &Symbol{
		Name: "try",
		Kind: SymbolTryOp,
		Pos:  Pos{Line: n.Line, Col: n.Col},
		Span: len("try"),
		TryOp: &TryOpInfo{
			InputTy:  inputTy,
			Boundary: c.tryBoundary,
		},
	}
}

// TryOperandTypeNames is the closed set of enum names `?` accepts as an
// operand.
//
// Named rather than left inline in unwrapTryResult's condition because
// internal/irbuild carries the SAME fact on its own side — a `try` operand is a
// prelude enum whose spec sets `tryOperand` — and two encodings of one fact is
// this project's signature bug class. internal/irbuild's
// TestTryOperandSetsAgreeWithTheChecker holds the two sets equal in both
// directions, so a third admitted operand here fails loudly instead of being
// silently refused by the IR builder, and a builder flag set by mistake fails
// instead of lowering something this checker never sanctioned.
//
// It is the builder side that cannot be derived: `Fragment<T>` is also a
// two-variant prelude enum whose first variant carries one payload, so the
// builder's shape test stopped being able to tell a `try` operand from a
// non-operand the moment std/literals.Fragment got a representation.
var TryOperandTypeNames = []string{"Option", "Result"}

// isTryOperandName reports whether an enum name may be a `?` operand.
func isTryOperandName(name string) bool {
	for _, n := range TryOperandTypeNames {
		if n == name {
			return true
		}
	}
	return false
}

// unwrapTryResult applies one layer of `try` to ty: strips Result<T, E> or
// Option<T> to T. Used by checkTryOp and by the pipe-stage form
// (`x |> try f(a)`). Reports a diagnostic on `at` if ty is not
// Result/Option.
//
// operand is the expression `try` applies to, for the hint on a typed literal
// without slots, whose type is already the handler's success type.
func (c *checker) unwrapTryResult(ty Type, at, operand ast.Node) Type {
	if ty == nil {
		return nil
	}
	et, ok := ty.(*EnumType)
	if !ok || !isTryOperandName(et.Name) {
		line, col := nodeLineCol(at)
		e := TypeError{Line: line, Col: col, Message: c.typef("`try` requires a Result or Option, got %s", ty)}
		if lit, isLit := ungroupExpr(operand).(*ast.TaggedString); isLit && c.fa.CheckedLiterals[lit] {
			e.Hints = []string{fmt.Sprintf("a `%s` literal is checked when the program is checked, so this one is already a %s: remove the `try`", lit.Tag, ty)}
		} else if isLit && lit.Fixed() {
			e.Hints = []string{fmt.Sprintf("a typed literal without slots is checked at compile time, so this one is already a %s: remove the `try`", ty)}
		}
		c.report(e)
		return nil
	}
	if len(et.TypeArgs) == 0 {
		return nil
	}
	if line, col := nodeLineCol(at); c.rejectExitlessExit("try", line, col) {
		return et.TypeArgs[0]
	}
	c.noteUnwrapped(at, "try", et.TypeArgs[0])
	// A `try` contributes an early exit to the enclosing `try` boundary. Record
	// it so an INFERRING boundary (concurrent block, lambda) can check its
	// result against what the site propagates and resolve its error side. The
	// FLAVOR is recorded for every operand — a `try` on an Option carries no
	// error type but still constrains the boundary — and the error type only
	// for a Result.
	if c.tryUnwinds != nil {
		line, col := nodeLineCol(at)
		u := tryUnwind{Flavor: et.Name, Line: line, Col: col}
		if isStdType(et, stdResultType) && len(et.TypeArgs) >= 2 {
			u.Err = et.TypeArgs[1]
		}
		*c.tryUnwinds = append(*c.tryUnwinds, u)
	}
	c.checkTryBoundary(et, at)
	return et.TypeArgs[0]
}

// checkTryBoundary enforces spec §11's boundary rule at a `try` site whose
// boundary is a `fn` with a DECLARED result type: the propagated value must
// inhabit that declaration. Three ways it can fail, all reported here and all
// naming both sides:
//
//  1. the boundary is not a `Result` or an `Option` at all (`fn f() -> Int`, or a
//     `fn` with no declared return type, whose result is Unit);
//  2. the flavors disagree — `try` on an `Option` inside a `Result`-returning
//     function, or the reverse;
//  3. both are `Result`s and the ERROR TYPES differ.
//
// (1) and (2) are spec §11's stated rule ("the nearest function boundary's
// return type must match"); (3) is the soundness rule. Without it,
// `try Json.decode(s)` inside `fn f(s: String) -> Result<Int, String>` would be
// accepted, and the Err path would carry a `Json.DecodeError` out of a
// function promising `String`: `try` propagates the operand's variant value
// unchanged, so nothing would notice until a caller rendered it and died in
// `Display.to_string`.
//
// The error types agree when the propagated one inhabits the declared one
// (tryErrTypesAgree, whose last rung is `argMatchesParam`, so an
// INTERFACE-typed declared error side accepts an implementer). When they do
// not, the boundary's error type's `From` impl at the propagated one converts
// it (applyOptionFrom, option_from.go), and only with neither is it an error, whose
// message names both fixes: the impl, when the orphan rule could admit it
// here, and `Result.map_err` at the site.
//
// Boundaries this deliberately does not police:
//
//   - an INFERRING boundary (`concurrent` block, lambda), signaled by a live
//     `c.tryUnwinds` accumulator. resolveBoundaryErr owns those and applies
//     the SAME three clauses from the other direction — against the result the
//     body produced, because there is no declaration to check against.
//   - a TEST BODY, which declares no result at all — a propagating `try` there
//     ends the case with `test returned early` and is not a type error.
//     checkAttachedTests runs at declaration-list level, so an attached test's
//     body sees the ambient (top-level) `returnTy`/`currentFnName` and is
//     exempt by the same condition, not by a special case.
//
// The fn-boundary test is `c.returnTy` plus `c.currentFnName`, exactly as
// checkAssertionBoundaryAt spells it for `assert` — the same question about the
// same boundary, so it must not grow a second encoding.
func (c *checker) checkTryBoundary(operand *EnumType, at ast.Node) {
	if c.tryUnwinds != nil {
		return
	}
	boundary := c.returnTy
	if boundary == nil && c.currentFnName != "" {
		// A function that declares a return type the resolver could not
		// build (`-> Result<Unit, LoadError>` with LoadError not imported)
		// has an error at that type and no boundary to check against: it
		// does not return Unit.
		if fn := c.currentFnDecl; fn != nil && fn.ReturnTypeExpr != nil && c.tryBoundary == "fn "+fn.Name {
			return
		}
		boundary = TypeUnit
	}
	if boundary == nil {
		return
	}
	line, col := nodeLineCol(at)
	bt, ok := resolveTypeVar(boundary).(*EnumType)
	if !ok || !isTryOperandName(bt.Name) {
		c.addError(line, col, fmt.Sprintf(
			"`try` cannot propagate %s %s out of a function returning %s: the enclosing function must return a Result or an Option",
			ArticleFor(operand.Name), operand.Name, boundary))
		return
	}
	if bt.Name != operand.Name {
		c.addError(line, col, fmt.Sprintf(
			"`try` on %s %s cannot propagate out of a function returning %s: the enclosing function must return %s %s",
			ArticleFor(operand.Name), operand.Name, boundary, ArticleFor(operand.Name), operand.Name))
		return
	}
	if !isStdType(operand, stdResultType) || len(operand.TypeArgs) < 2 || len(bt.TypeArgs) < 2 {
		return
	}
	got := resolveTypeVar(operand.TypeArgs[1])
	want := resolveTypeVar(bt.TypeArgs[1])
	if got == nil || want == nil || c.tryErrTypesAgree(want, got, line, col) {
		return
	}
	if c.applyOptionFrom(want, got, line, col) {
		return
	}
	// The message is read beside the errors want converts from already:
	// with `impl From<a.Error> for F`, a `b.Error` is named by its file.
	var converts []Type
	for _, cand := range c.implCandidates(want, "From", fromInterfaceOrigin) {
		converts = append(converts, cand.args...)
	}
	msg := c.typefBeside(converts, "`try` error type mismatch: expected %s, got %s (the enclosing function returns %s); convert the error before the `try`, for example with Result.map_err", want, got, boundary)
	if _, _, down := embedsDowncast(want, got); !down && fromImplAdmissible(want, got) {
		msg = c.typefBeside(converts, "`try` error type mismatch: expected %s, got %s (the enclosing function returns %s); write `impl From<%s> for %s` and the `try` converts the error, or convert it before the `try` with Result.map_err", want, got, boundary, got, want)
	}
	c.report(TypeError{Line: line, Col: col, Message: msg}.WithHint(c.tryConversionHint(want, got)).WithHint(c.mismatchHint(want, got)))
}

// tryConversionHint writes the `Result.map_err` stage that converts a `try`
// operand's error got to the boundary's error want, when one is plain: a
// variant of want whose one payload takes got (`Result.map_err(AppError.Io)`),
// or, for a String boundary, the error written by its Display impl
// (`Result.map_err(&"...: ${&1}")`). Otherwise it is "".
func (c *checker) tryConversionHint(want, got Type) string {
	if et, ok := want.(*EnumType); ok && len(et.TypeArgs) == 0 {
		var found []string
		for _, v := range et.Variants {
			if v.Kind == VariantPositional && v.DataType != nil && TypeAssignable(resolveTypeVar(v.DataType), got) {
				found = append(found, v.Name)
			}
		}
		if len(found) == 1 {
			return c.typef("wrap the error in `%s.%s`: `|> try Result.map_err(%s.%s)`", want, found[0], want, found[0])
		}
		return ""
	}
	if TypesEqual(want, TypeString) && c.hasImpl(got, "Display") {
		return "write the error as a String that says what failed: `|> try Result.map_err(&\"...: ${&1}\")`"
	}
	return ""
}

// tryErrTypesAgree reports whether a `try` operand's error type `got` inhabits
// the boundary's declared error type `want`.
//
// The ladder is TypeAssignable, then unify, then argMatchesParam, and each
// rung exists for a shape the previous one cannot answer. An enum where one
// of its embedded types is wanted is refused before any of them
// (embedsDowncast).
//
//   - TypeAssignable is the whole rule for the concrete case and the fast path.
//   - unify admits a side still carrying an unresolved inference variable, and
//     a generic boundary whose error side is the function's own type parameter
//     (`fn f<E>(…) -> Result<T, E>` propagating a `Result<_, E>`). A PROTECTED
//     type parameter is not unified away — mirroring checkReturn — so a
//     generic boundary is not silently satisfied by a concrete error type.
//   - argMatchesParam is the interface rung: an INTERFACE-typed declared error
//     side accepts a concrete implementer, consulting the impl registry the
//     same way a parameter position does.
func (c *checker) tryErrTypesAgree(want, got Type, line, col int) bool {
	if TypeAssignable(want, got) {
		return true
	}
	if _, _, down := embedsDowncast(want, got); down {
		return false
	}
	if !containsProtectedTypeParam(want, c.fnTypeParams) {
		if c.unify(want, got, map[*TypeParam_]Type{}) == nil {
			return true
		}
	}
	return c.argMatchesParam(got, want, c.site(line, col, RecordingKindInterfaceTypedParam))
}

// unifiesAsResult reports whether a function's result of type got fits its
// declared result type, by the unification an annotated binding's value
// gets: a tuple, list or generic argument widens to an interface or an
// enum its element implements or embeds. The function's own type
// parameters stay rigid: unification treats a type parameter as a hole, so
// each is replaced on both sides by a type that equals only itself, and
// `fn wrap<T>(x: T) -> List<T> { x }` stays a mismatch.
func (c *checker) unifiesAsResult(declared, got Type, own map[string]*TypeParam_) bool {
	var rigid map[*TypeParam_]Type
	for _, tp := range own {
		if rigid == nil {
			rigid = map[*TypeParam_]Type{}
		}
		rigid[tp] = &StructType{Origin: "\x00rigid type parameter", Name: tp.Name_}
	}
	declared, got = Substitute(declared, rigid), Substitute(got, rigid)
	return c.unifyInto(declared, got, map[*TypeParam_]Type{}) == nil
}

func (c *checker) checkReturn(n *ast.Return) Type {
	if c.rejectExitlessExit("return", n.Line, n.Col) {
		if n.Value != nil {
			c.checkNode(n.Value)
		}
		return TypeInfallible
	}
	if n.Value == nil {
		c.recordBoundaryReturn(n, TypeUnit)
		if c.returnTy != nil && !TypesEqual(c.returnTy, TypeUnit) {
			subs := map[*TypeParam_]Type{}
			if containsProtectedTypeParam(c.returnTy, c.fnTypeParams) || c.unify(c.returnTy, TypeUnit, subs) != nil {
				c.addErrorAt(n, fmt.Sprintf(
					"return type mismatch: expected %s, got Unit", c.returnTy))
			}
		}
		return TypeInfallible
	}

	// Check the returned value against the declared return type, so bidirectional
	// inference flows in — same as the block's trailing expression. This lets a
	// generic constructor in a `return` resolve a dot-leading variant
	// (`return Ok(.Quit)`) the way the tail-expression form already does.
	valTy := c.checkNodeExpecting(n.Value, c.returnTy)
	c.recordBoundaryReturn(n, valTy)
	if valTy != nil && c.returnTy != nil && !TypeAssignable(c.returnTy, valTy) {
		if c.unifiesAsResult(c.returnTy, valTy, c.fnTypeParams) {
			return TypeInfallible
		}
		if !c.argMatchesParam(valTy, c.returnTy, c.site(n.Line, n.Col, RecordingKindInterfaceTypedParam)) {
			c.report(errAt(n.Value, c.typef(
				"return type mismatch: expected %s, got %s", c.returnTy, valTy)).WithHint(c.wholeResultHint(c.returnTy, valTy, n.Value)).WithHint(c.typedLiteralHint(c.returnTy, valTy, n.Value)).WithHint(numberLiteralHint(c.returnTy, valTy, n.Value)).WithHint(c.mismatchHint(c.returnTy, valTy)))
		}
	}
	return TypeInfallible
}

// statelessLoopHint is the help on a value a stateless `Iter.loop` cannot
// carry: the loop needs a state to carry it.
const statelessLoopHint = "to end with a value, give the loop a state, as in `Iter.loop(0, fn n -> …)` with `break n`; or write `break` alone"

func (c *checker) checkBreak(n *ast.Break) Type {
	if c.rejectExitlessExit("break", n.Line, n.Col) {
		if n.Value != nil {
			c.checkNode(n.Value)
		}
		return TypeInfallible
	}
	if n.Value != nil && c.iterStateless {
		// A stateless loop's state is Unit, and a `break` answers the
		// state type, so its value must be Unit too.
		if vTy := c.checkNode(n.Value); vTy != nil && !isUnitLike(vTy) && !isInfallibleLike(vTy) {
			c.report(errAt(n.Value, c.typef(
				"a stateless `Iter.loop` returns Unit, so `break` cannot give it %s", vTy)).WithHint(statelessLoopHint))
		}
		return TypeInfallible
	}
	if n.Value != nil {
		vTy := c.checkNode(n.Value)
		if vTy != nil && c.iterBreakTy != nil {
			// Unify against the enclosing iter-callback's declared return
			// type. For `loop(5, fn n -> …)` the expected type is S, already
			// substituted to Int (from the starting state), so `break "hello"`
			// surfaces as Int vs String.
			subs := map[*TypeParam_]Type{}
			if err := c.unifyInto(c.iterBreakTy, vTy, subs); err != nil {
				c.addMismatch(n.Line, n.Col, c.iterBreakTy, vTy, c.typef("break value type mismatch: expected %s, got %s", c.iterBreakTy, vTy))
			} else if c.returnUnwinds != nil {
				// `break value` is `return value` then stop (spec §13), so
				// the value joins the callback's result with its tail and
				// returns: a `break []` before `break [x]` in an `Iter.map`
				// callback is a `List<Int>`, and a `break "s"` in one whose
				// tail is an Int is a mismatch, as the same `return` is.
				*c.returnUnwinds = append(*c.returnUnwinds, boundaryReturn{ty: vTy, line: n.Line, col: n.Col, isBreak: true})
			}
		}
	}
	return TypeInfallible
}

// checkNamedListLit types a list literal named for a type (`Arr[1, 2, 3]`):
// it builds the variant whose payload is a list, or the type over a list,
// that its name resolves to (literalHead). expected is the type its
// position expects, nil for none, whose instance a generic type's literal
// builds (distinctTarget).
func (c *checker) checkNamedListLit(n *ast.ListLit, expected Type) Type {
	typeName := n.TypeName.TypeString()
	// Each error below is this literal's one error about its name; the
	// items are still walked, so that nested errors surface.
	items := func() {
		for _, item := range n.Items {
			c.checkNode(item)
		}
	}
	et, payload, named, ok := c.literalHead(n.TypeName, n.Line, n.Col)
	if !ok {
		items()
		return nil
	}
	if et != nil {
		lt, ok := payload.(*ListType)
		if !ok {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"variant %s does not take a list payload; type-prefixed list literal requires a variant whose payload is `List<T>`",
				typeName))
			items()
			return et
		}
		t := c.variantTarget(typeName, et, payload)
		for _, item := range n.Items {
			c.checkVariantPayloadValue(item, lt.Elem, t.subs, t.canInfer, typeName+" element type")
		}
		return c.shapeTargetResult(t)
	}
	dt, ok := named.(*DistinctType)
	if !ok || dt.Inner == nil {
		c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
			"%s is not a type over a list, vector or set; `%s[...]` requires `type %s List<T>`, `Vector<T>` or `Set<T>`",
			typeName, typeName, typeName)})
		items()
		return nil
	}
	if _, isList := subtypeBaseOf(dt).(*ListType); !isList {
		msg := fmt.Sprintf("%s wraps %s, not a list; type-prefixed list literal requires `type %s List<T>`",
			typeName, dt.Inner, typeName)
		if dt.Subtype {
			msg = fmt.Sprintf("%s is a subtype of %s, which is no list, vector or set; `%s[...]` requires a subtype of one",
				typeName, subtypeParentsText(dt), typeName)
		}
		c.addError(n.Line, n.Col, msg)
		items()
		return c.freshDistinct(dt, nil)
	}
	t, ok := c.distinctTarget(typeName, dt, n.Line, n.Col, expected)
	if !ok {
		items()
		return nil
	}
	lt := t.inner.(*ListType)
	for _, item := range n.Items {
		ty := c.checkNodeExpecting(item, lt.Elem)
		if ty == nil {
			continue
		}
		itemLine, itemCol := nodeLineCol(item)
		if !c.argMatchesParam(ty, lt.Elem, c.site(itemLine, itemCol, RecordingKindCallSite)) {
			c.addMismatchAt(item, lt.Elem, ty, c.typef("%s element type: expected %s, got %s", typeName, lt.Elem, ty))
		}
	}
	return t.distinct
}

func (c *checker) checkListLit(n *ast.ListLit) Type {
	// A literal headed by a std collection's name (n.ShapeHead) is checked
	// as the unnamed one.
	if n.TypeName != nil && !n.ShapeHead {
		return c.checkNamedListLit(n, nil)
	}

	if len(n.Items) == 0 {
		// Empty literal — element type is a fresh inference variable so
		// downstream unification can fill it in (e.g. `acc = []` later
		// used as `[item, ..acc]` resolves the element type to `T`).
		return &ListType{Elem: c.freshTypeVar()}
	}

	var elemTy Type
	var pos litPosition
	itemTys := make([]Type, 0, len(n.Items))
	itemNodes := make([]ast.Node, 0, len(n.Items))
	seeds := c.seedLitLambdas(litLambdaRoot{items: n.Items})
	defer seeds.done()
	for _, item := range n.Items {
		ty := c.checkLitElem(&pos, item, elemTy)
		if ty == nil {
			continue
		}
		itemTys = append(itemTys, ty)
		itemNodes = append(itemNodes, item)
		joined, ok := c.joinLitElem(elemTy, ty)
		if !ok {
			e := errAt(item, c.typef("list element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.typedLiteralHint(elemTy, ty, item)).WithHint(numberLiteralHint(elemTy, ty, item)).WithHint(c.mismatchHint(elemTy, ty))
			if len(e.Hints) == 0 {
				e = c.valueAnnotationHelp(e, n, elemTy, ty, listOf)
			}
			c.report(e)
		}
		elemTy = joined
		seeds.learn("", elemTy)
	}

	// A bare variant no enum resolved leaves the literal's type undecided,
	// and that variant's error is the one to report (checkLitElem): a type
	// with a hole in it would be refused again where it is used.
	if pos.unresolved {
		return nil
	}
	if elemTy == nil {
		// Every element has an error, reported where it is: the literal's
		// type is unknown, not a collection of an open element type, which draws
		// "not locally determined" over the binding it is given to.
		return nil
	}
	if len(n.Spreads) == 0 {
		// A literal element beside a std numeric subtype it satisfies is
		// that subtype: `[n, 0]` and `[0, n]` with n a NonNegativeInt are
		// List<NonNegativeInt>s.
		elemTy = c.narrowLiteralJoin(elemTy, itemNodes, itemTys)
	}
	markEmbedsWidening(n, elemTy, itemTys)
	return &ListType{Elem: elemTy}
}

// markEmbedsWidening records on a list literal the enum its embedded elements
// widen into, for the IR builder (ast.ListLit.EmbedsEnum).
func markEmbedsWidening(n *ast.ListLit, elemTy Type, itemTys []Type) {
	et, ok := resolveTypeVar(elemTy).(*EnumType)
	if !ok {
		return
	}
	for _, ty := range itemTys {
		if isEmbeddedTypeOf(resolveTypeVar(ty), et) {
			n.EmbedsEnum = et.Name
			return
		}
	}
}

// checkListLitExpecting checks each list item against the expected element
// type. Used when context provides one (e.g. `xs: List<Shape> = [c, r, p]`),
// so heterogeneous embedded values widen to the enum at element granularity
// rather than each element having to match the first. Falls back to the
// unannotated `checkListLit` when the expected element type is itself an
// unbound type parameter or contains TypeVars — those cases are better
// handled by the call-site's own unification, which already knows how to
// bind generic params to concrete element types.
func (c *checker) checkListLitExpecting(n *ast.ListLit, elemTy Type) Type {
	// A type-prefixed literal (`Arr[1, 2]`, `.Arr[1, 2]`) constructs the
	// variant or list-distinct type it names, whatever list is expected.
	// Typing it as a plain list here left an unknown prefix unreported.
	if n.TypeName != nil && !n.ShapeHead || elemTy == nil {
		return c.checkListLit(n)
	}
	if c.openElemType(elemTy) {
		if !containsTypeVar(elemTy) && (funcShapedElem(elemTy) || subtypeInType(elemTy) || literalInType(elemTy)) {
			return c.checkListLitAgainstOpenFunc(n, elemTy)
		}
		return c.checkListLit(n)
	}
	itemTys := make([]Type, 0, len(n.Items))
	for _, item := range n.Items {
		ty := c.checkNodeExpecting(item, elemTy)
		if ty == nil {
			continue
		}
		itemTys = append(itemTys, ty)
		if !c.litElemFits(elemTy, ty, item) {
			c.report(errAt(item, c.typef("list element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.typedLiteralHint(elemTy, ty, item)).WithHint(numberLiteralHint(elemTy, ty, item)).WithHint(c.mismatchHint(elemTy, ty)))
		}
	}
	markEmbedsWidening(n, elemTy, itemTys)
	return &ListType{Elem: elemTy}
}

// funcShapedElem reports an element type that is a function type, or a
// tuple with one among its elements: the shapes whose items a call's open
// element type still tells something, the number of parameters a function
// value takes.
func funcShapedElem(ty Type) bool {
	switch t := ty.(type) {
	case *FuncType:
		return true
	case *TupleType:
		for _, e := range t.Elems {
			if funcShapedElem(e) {
				return true
			}
		}
	}
	return false
}

// subtypeOpenElem reports whether ty, an expected element, key or value
// type naming a type parameter, has a part its literals must be checked
// against (joinItemsAgainstOpen): a subtype, as in `(NonNegativeFloat, T)`,
// or a number type a literal takes from its position (literalInType), as
// in `(Float, T)`, where `(1, "a")` is a `(Float, String)`. An inference
// variable in it keeps the unexpected path.
func subtypeOpenElem(ty Type) bool {
	return ty != nil && !containsTypeVar(ty) && ContainsTypeParam(ty) && (subtypeInType(ty) || literalInType(ty))
}

// joinItemsAgainstOpen checks each of items against elemTy, an expected
// type that names unsolved type parameters, and joins what they are, as a
// literal with no expected type joins its items; what names the part in
// a mismatch ("list element", "map key"). It answers the join, nil when
// every item has an error, and each item's type.
func (c *checker) joinItemsAgainstOpen(items []ast.Node, elemTy Type, what string) (Type, []Type) {
	var joined Type
	itemTys := make([]Type, 0, len(items))
	for _, item := range items {
		ty := c.checkNodeExpecting(item, elemTy)
		if ty == nil {
			continue
		}
		itemTys = append(itemTys, ty)
		next, ok := c.joinLitElem(joined, ty)
		if !ok {
			c.report(errAt(item, c.typef(what+" type mismatch: expected %s, got %s", joined, ty)).WithHint(c.mismatchHint(joined, ty)))
		}
		joined = next
	}
	return joined, itemTys
}

// checkListLitAgainstOpenFunc checks each item of a list literal against
// elemTy, an element type that names a generic callee's unsolved type
// parameters and holds a function type, as the call checks an argument
// against such a parameter: `run_all([parse, parse_hex], "1")` with `fs:
// List<(String) -> T>` checks `parse` against `(String) -> T`, so its
// defaults fill (defaultFilledFuncValue) and it joins `parse_hex`'s
// `(String) -> Option<Int>`. An element type with a subtype in it is
// checked the same way, so a literal takes the subtype its slot names:
// `Generator.weighted([(1.0, "a")])` with `NonEmptyList<(NonNegativeFloat,
// T)>` types `(1.0, "a")` as `(NonNegativeFloat, String)`, where with no
// expected type it was a `(Float, String)` the parameter rejects, and so
// is one with a number type a literal takes: `(1, "a")` where a `(Float,
// T)` is expected is a `(Float, String)`. The
// list's element type is the items' join, as with no expected type, and
// the call solves its parameters from it.
func (c *checker) checkListLitAgainstOpenFunc(n *ast.ListLit, elemTy Type) Type {
	if len(n.Items) == 0 {
		return c.checkListLit(n)
	}
	joined, itemTys := c.joinItemsAgainstOpen(n.Items, elemTy, "list element")
	if joined == nil {
		return nil
	}
	markEmbedsWidening(n, joined, itemTys)
	return &ListType{Elem: joined}
}

// iterElemType is T when ty is std's `Iter<T>`.
func iterElemType(ty Type) (Type, bool) {
	it, ok := resolveTypeVar(ty).(*InterfaceType)
	if !ok || !isStdIterType(it) || len(it.TypeArgs) != 1 {
		return nil, false
	}
	return it.TypeArgs[0], true
}

func vectorElemType(ty Type) (Type, bool) {
	dt, ok := resolveTypeVar(ty).(*DistinctType)
	if !ok || !isStdType(dt, stdVectorType) || len(dt.TypeArgs) != 1 {
		return nil, false
	}
	return dt.TypeArgs[0], true
}

func makeVectorType(elem Type, reg *TypeRegistry) Type {
	if elem == nil {
		elem = TypeAny
	}
	// The name as the file binds it, else std's declaration (a std module
	// that does not import it).
	dt := stdVectorDecl
	if reg != nil {
		if local, bound := reg.Lookup("Vector").(*DistinctType); bound {
			dt = local
		}
	}
	if dt == nil {
		return &DistinctType{Name: "Vector", Opaque: true, TypeArgs: []Type{elem}}
	}
	return &DistinctType{
		Origin:           dt.Origin,
		Name:             dt.Name,
		Inner:            dt.Inner,
		Opaque:           dt.Opaque,
		OwningSourceFile: dt.OwningSourceFile,
		TypeParams:       dt.TypeParams,
		TypeParamDefs:    dt.TypeParamDefs,
		TypeArgs:         []Type{elem},
	}
}

func setElemType(ty Type) (Type, bool) {
	st, ok := resolveTypeVar(ty).(*StructType)
	if !ok || !isStdSetType(st) || len(st.TypeArgs) != 1 {
		return nil, false
	}
	return st.TypeArgs[0], true
}

func makeSetType(elem Type, reg *TypeRegistry) Type {
	if elem == nil {
		elem = TypeAny
	}
	// The name as the file binds it, else std's declaration (a std module
	// that does not import it).
	st := stdSetDecl
	if reg != nil {
		if local, bound := reg.Lookup("Set").(*StructType); bound {
			st = local
		}
	}
	if st == nil {
		return &StructType{Name: "Set", Opaque: true, TypeArgs: []Type{elem}}
	}
	return &StructType{
		Origin:           st.Origin,
		Name:             st.Name,
		Fields:           st.Fields,
		Opaque:           st.Opaque,
		OwningSourceFile: st.OwningSourceFile,
		TypeParams:       st.TypeParams,
		TypeParamDefs:    st.TypeParamDefs,
		TypeArgs:         []Type{elem},
	}
}

// joinLitElem folds ty, the type of one more element of a collection literal
// written with no expected type (a list, vector or set item, a map key or
// value), into have, the element type of the elements before it, or nil
// before the first. An element still open in a type variable takes the
// other's type, whichever came first (`None` beside `Some(1)`, `[]` beside
// `[1]`). Elements mixing an enum with values of a type it embeds take the
// enum, at the top or nested (`[c, Shape.Dot]` is a `List<Shape>`,
// `[(1, c), (2, Shape.Dot)]` a `List<(Int, Shape)>`; embedsJoin). ok is false
// when the two do not join; the caller reports the mismatch and keeps have.
func (c *checker) joinLitElem(have, ty Type) (Type, bool) {
	if have == nil {
		return ty, true
	}
	open := containsTypeVar(have) || containsTypeVar(ty)
	if !TypesEqual(have, ty) {
		if open && c.unify(have, ty, nil) == nil {
			return have, true
		}
		// A subtype beside an ancestor of it joins at the nearest
		// ancestor the two share (subtypeJoin): `[List.length(xs), -1]`
		// is a `List<Int>`.
		if joined := c.subtypeJoin(have, ty); joined != nil {
			return joined, true
		}
		return have, false
	}
	// TypesEqual lets Infallible stand for any type, a type variable
	// included, so `[r, Ok(4)]` with r a `Result<Int, Infallible>` is
	// equal and solves nothing. Unifying binds the variable (Ok(4)'s error
	// type to Infallible), or the item is left open.
	if open {
		_ = c.unify(have, ty, nil)
	}
	return embedsJoin(have, ty)
}

// checkLitElem checks item, one more element of a collection literal
// written with no expected type (a list, vector or set item, a map key or
// value), after elements whose joined type is have (nil before the first).
// When have has an enum in it (enumInType), item is checked against have as
// against an expected type, so a bare variant in it resolves against the
// enum the earlier elements fixed: `[Color.Red, .Green]`,
// `{N.A => 0, .C => 1}`, `[{N.A => 0}, {.C => 1}]`. When have has a named
// struct in it and item holds an anonymous struct literal
// (holdsAnonStructLit), the literal takes the struct they fixed, as it would
// under an annotation: `[Key{a: 1}, {a: 2}]`, `[(Key{a: 1}, "x"),
// (.{a: 2}, "y")]`. Any other item after a struct is checked on its own, so
// `[Circle{r: 1}, shape]` still joins to the enum that embeds Circle
// (embedsJoin). Resolution runs left to right, so a bare variant before every qualified one resolves against
// nothing (`[.Red, Color.Green]` is refused at `.Red`).
//
// pos is the literal's state at this position. Once an element has a bare
// variant no enum resolves, the elements after it report none: the fix is
// to qualify that one (`[(.Small, ...), (.Large, ...)]` is one error, at
// `.Small`), and the later ones would resolve once it is.
func (c *checker) checkLitElem(pos *litPosition, item ast.Node, have Type) Type {
	first := !pos.started
	pos.started = true
	if pos.unresolved {
		c.quietVariants++
		defer func() { c.quietVariants-- }()
	}
	prevFirst := c.inFirstLitElem
	c.inFirstLitElem = first && have == nil
	defer func() { c.inFirstLitElem = prevFirst }()
	before := c.unresolvedVariants
	defer func() { pos.unresolved = pos.unresolved || c.unresolvedVariants > before }()
	if have != nil && (enumInType(have) || (structInType(have) && holdsAnonStructLit(item)) ||
		(literalInType(have) && holdsNumberLiteral(item)) || (seqInType(have) && holdsUnnamedCollectionLit(item))) {
		return c.checkNodeExpecting(item, eraseSubtypes(have, 0))
	}
	if dv := bareVariantOf(item); dv != nil && have == nil {
		prev := c.firstLitElem
		c.firstLitElem = dv
		defer func() { c.firstLitElem = prev }()
	}
	return c.checkNode(item)
}

// earlierArmsExpected is the type a `case` arm's or an `if` branch's body
// is checked against: the conditional's expected type, or with none, the
// type the arms before it joined to (have, nil before the first), under the
// rule an element of a collection literal follows (checkLitElem): when have
// has an enum in it, or a named struct and the body holds an anonymous
// struct literal. So the first arm that names the enum sets it for the bare
// variants after it, `case c { .Less -> Format.Portrait  .Equal -> .Square }`
// as `[Format.Portrait, .Square]`.
func earlierArmsExpected(expected, have Type, body ast.Node) Type {
	if have != nil && !isInfallibleLike(have) && unsolvedExpected(expected) &&
		literalInType(have) && holdsNumberLiteral(valueExpr(body)) {
		// A literal arm after a Byte, Float or Decimal one is one too
		// (number_literal.go), also where the conditional's own expected
		// type is still open. A subtype the earlier arms gave is no rule
		// for it, as below: `if x > 1 then x else 0` is a Float.
		return eraseSubtypes(have, 0)
	}
	if expected != nil || have == nil || isInfallibleLike(have) {
		return expected
	}
	if enumInType(have) || (structInType(have) && holdsAnonStructLit(valueExpr(body))) ||
		(seqInType(have) && holdsUnnamedCollectionLit(valueExpr(body))) {
		// A subtype the earlier arms gave is no rule for this one: a
		// literal here is its base's, and the arms join at the nearest
		// ancestor they share (subtypeJoin).
		return eraseSubtypes(have, 0)
	}
	return nil
}

// seqInType reports whether ty holds a collection an unnamed literal takes
// only from its expected type: a vector, a set, or a distinct type over a
// collection, at any depth.
func seqInType(ty Type) bool {
	return typeHolds(ty, func(t Type) bool {
		if isVectorType(t) || isSetType(t) {
			return true
		}
		if d, ok := t.(*DistinctType); ok {
			in := resolveTypeVar(distinctInnerOf(d))
			return isListType(in) || isMapType(in) || isVectorType(in) || isSetType(in)
		}
		return false
	})
}

// holdsUnnamedCollectionLit reports whether item holds a bracket or brace
// literal with no name outside a lambda, which takes its collection from
// the type its position expects.
func holdsUnnamedCollectionLit(item ast.Node) bool {
	found := false
	ast.Inspect(item, func(n ast.Node) bool {
		if found {
			return false
		}
		switch v := n.(type) {
		case *ast.Lambda:
			return false
		case *ast.ListLit:
			if v.TypeName == nil {
				found = true
				return false
			}
		case *ast.MapLit:
			if v.TypeName == nil {
				found = true
				return false
			}
		}
		return true
	})
	return found
}

// litPosition is what checkLitElem keeps about one position of a collection
// literal (its items, or a map's keys or values) across its elements.
type litPosition struct {
	started bool
	// unresolved is true once an element had a bare variant no enum
	// resolves.
	unresolved bool
}

// bareVariantOf is the dot-leading variant item is, written bare (`.Red`) or
// applied (`.Circle(1.0)`), or nil.
func bareVariantOf(item ast.Node) *ast.DotVariant {
	switch n := item.(type) {
	case *ast.DotVariant:
		return n
	case *ast.Call:
		dv, _ := n.Func.(*ast.DotVariant)
		return dv
	}
	return nil
}

// enumInType reports whether ty is an enum or holds one at any depth: an
// element, a key or value, a field of an anonymous struct, a parameter or
// result of a function type, a type argument.
func enumInType(ty Type) bool {
	return typeHolds(ty, func(t Type) bool {
		_, ok := t.(*EnumType)
		return ok
	})
}

// structInType reports whether ty is a named struct or holds one at any
// depth, as enumInType looks for an enum.
func structInType(ty Type) bool {
	return typeHolds(ty, func(t Type) bool {
		_, ok := t.(*StructType)
		return ok
	})
}

// holdsAnonStructLit reports whether item is an anonymous struct literal
// (`{a: 1}`) or holds one in a literal around it, not inside a lambda.
func holdsAnonStructLit(item ast.Node) bool {
	found := false
	ast.Inspect(item, func(n ast.Node) bool {
		if found {
			return false
		}
		switch v := n.(type) {
		case *ast.Lambda:
			return false
		case *ast.StructLit:
			if v.TypeName == nil {
				found = true
				return false
			}
		}
		return true
	})
	return found
}

// litElemFits reports whether an element of type ty, written at item, fits a
// collection literal whose expected element type is want: assignable to it,
// conforming to it when it is an interface (`List<Display>` admits any
// Display impl), or open in a type variable that unifies with it (`None`
// where an `Option<Int>` is expected; argMatchesParam).
func (c *checker) litElemFits(want, ty Type, item ast.Node) bool {
	line, col := nodeLineCol(item)
	return TypeAssignable(want, ty) || c.argMatchesParam(ty, want, c.site(line, col, RecordingKindCallSite))
}

// litOpenElemFits reports whether a map key or value of type ty fits the
// expected key or value type want: assignable to it, or open in a type
// variable that unifies with it (`None` where an `Option<Int>` is expected).
// Unlike litElemFits it admits no interface conformance; a map literal under
// an expected type asks litElemFits as well, so a key or value enters an
// interface-typed position as a list element does.
func (c *checker) litOpenElemFits(want, ty Type) bool {
	return TypeAssignable(want, ty) || (containsTypeVar(ty) && c.unifyInto(want, ty, nil) == nil)
}

func (c *checker) checkVectorLit(n *ast.ListLit) Type {
	if len(n.Spreads) > 0 {
		return c.checkSpreadLit(n, vectorSpreads, nil)
	}
	if len(n.Items) == 0 {
		return makeVectorType(c.freshTypeVar(), c.reg)
	}

	var elemTy Type
	var pos litPosition
	seeds := c.seedLitLambdas(litLambdaRoot{items: n.Items})
	defer seeds.done()
	var itemNodes []ast.Node
	var itemTys []Type
	for _, item := range n.Items {
		ty := c.checkLitElem(&pos, item, elemTy)
		if ty == nil {
			continue
		}
		itemNodes, itemTys = append(itemNodes, item), append(itemTys, ty)
		joined, ok := c.joinLitElem(elemTy, ty)
		if !ok {
			c.report(errAt(item, c.typef("vector element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.mismatchHint(elemTy, ty)))
		}
		elemTy = joined
		seeds.learn("", elemTy)
	}
	if pos.unresolved {
		return nil
	}
	if elemTy == nil {
		// Every element has an error, reported where it is: the literal's
		// type is unknown, not a collection of an open element type, which draws
		// "not locally determined" over the binding it is given to.
		return nil
	}
	elemTy = c.narrowLiteralJoin(elemTy, itemNodes, itemTys)
	return makeVectorType(elemTy, c.reg)
}

func (c *checker) checkVectorLitExpecting(n *ast.ListLit, elemTy Type) Type {
	if len(n.Spreads) > 0 {
		return c.checkSpreadLit(n, vectorSpreads, elemTy)
	}
	if subtypeOpenElem(elemTy) && len(n.Items) > 0 {
		// A subtype slot beside a type parameter, as a list's
		// (checkListLitAgainstOpenFunc).
		if joined, _ := c.joinItemsAgainstOpen(n.Items, elemTy, "vector element"); joined != nil {
			return makeVectorType(joined, c.reg)
		}
		return nil
	}
	if elemTy == nil || ContainsTypeParam(elemTy) || containsTypeVar(elemTy) {
		return c.checkVectorLit(n)
	}
	for _, item := range n.Items {
		ty := c.checkNodeExpecting(item, elemTy)
		if ty != nil && !c.litElemFits(elemTy, ty, item) {
			c.report(errAt(item, c.typef("vector element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.mismatchHint(elemTy, ty)))
		}
	}
	return makeVectorType(elemTy, c.reg)
}

func (c *checker) checkSetLit(n *ast.ListLit) Type {
	if len(n.Spreads) > 0 {
		return c.checkSpreadLit(n, setSpreads, nil)
	}
	if len(n.Items) == 0 {
		return makeSetType(c.freshTypeVar(), c.reg)
	}

	var elemTy Type
	var pos litPosition
	seeds := c.seedLitLambdas(litLambdaRoot{items: n.Items})
	defer seeds.done()
	var itemNodes []ast.Node
	var itemTys []Type
	for _, item := range n.Items {
		ty := c.checkLitElem(&pos, item, elemTy)
		if ty == nil {
			continue
		}
		itemNodes, itemTys = append(itemNodes, item), append(itemTys, ty)
		joined, ok := c.joinLitElem(elemTy, ty)
		if !ok {
			c.report(errAt(item, c.typef("set element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.mismatchHint(elemTy, ty)))
		}
		elemTy = joined
		seeds.learn("", elemTy)
	}
	if pos.unresolved {
		return nil
	}
	if elemTy == nil {
		// Every element has an error, reported where it is: the literal's
		// type is unknown, not a collection of an open element type, which draws
		// "not locally determined" over the binding it is given to.
		return nil
	}
	elemTy = c.narrowLiteralJoin(elemTy, itemNodes, itemTys)
	return makeSetType(elemTy, c.reg)
}

func (c *checker) checkSetLitExpecting(n *ast.ListLit, elemTy Type) Type {
	if subtypeOpenElem(elemTy) && len(n.Items) > 0 {
		// A subtype slot beside a type parameter, as a list's
		// (checkListLitAgainstOpenFunc).
		if joined, _ := c.joinItemsAgainstOpen(n.Items, elemTy, "set element"); joined != nil {
			return makeSetType(joined, c.reg)
		}
		return nil
	}
	if elemTy == nil || ContainsTypeParam(elemTy) || containsTypeVar(elemTy) {
		return c.checkSetLit(n)
	}
	for _, item := range n.Items {
		ty := c.checkNodeExpecting(item, elemTy)
		if ty != nil && !c.litElemFits(elemTy, ty, item) {
			c.report(errAt(item, c.typef("set element type mismatch: expected %s, got %s", elemTy, ty)).WithHint(c.mismatchHint(elemTy, ty)))
		}
	}
	return makeSetType(elemTy, c.reg)
}

// spreadLitExpects reports whether a list, vector or set literal with
// spreads is checked against the element type elemTy its position expects
// (checkSpreadLitExpecting). A bare `..` or an element type with open
// parts (openElemType) keeps the path with no expected type, which reports
// what it finds.
func (c *checker) spreadLitExpects(n *ast.ListLit, elemTy Type) bool {
	return ast.UpdateHole(n) == nil && elemTy != nil && !c.openElemType(elemTy)
}

// checkSpreadLitExpecting types a list, vector or set literal with
// spreads, `[h1, h2, ..., ..tail]` or `[..xs, h, ..ys]`, where its
// collection of elemTy is expected (spreadLitExpects): each element is
// checked against elemTy, each spread against the collection of elemTy and
// then held to being an Iter of elemTy (spreadElemType), and the literal is
// that collection, whatever its spreads are: `[..vs, "a"]` with `vs` a
// `Vector<Int>` is a `Vector<Display>` where one is expected.
func (c *checker) checkSpreadLitExpecting(n *ast.ListLit, shape spreadShape, elemTy Type) Type {
	c.checkSpreadLitItems(n, shape, elemTy, false)
	want := shape.make(c, elemTy)
	for _, sp := range n.Spreads {
		tailTy := resolveTypeVar(c.checkNodeExpecting(sp.Head, want))
		if tailTy == nil {
			continue
		}
		if _, open := tailTy.(*TypeVar); open {
			_ = UnifyWithImpls(want, tailTy, nil, c.implsContext(), c.implTypeArgsContext())
			continue
		}
		if inner := c.ownTypeSpread(shape, sp, tailTy); inner != nil {
			tailTy = inner
		}
		spreadElem, ok := c.iterSpreadElem(shape.name, sp, tailTy)
		if !ok {
			return nil
		}
		if err := UnifyWithImpls(elemTy, spreadElem, nil, c.implsContext(), c.implTypeArgsContext()); err != nil && !c.convertsUpTo(elemTy, spreadElem) {
			e := spreadErr(sp, c.typef(shape.spreadMismatch, elemTy, resolveTypeVar(spreadElem)))
			// The literal's type is fixed, so the spread's binding takes it.
			c.report(c.operandAnnotationHelpWith(e, []ast.Node{sp.Head}, []Type{tailTy}, elemTy, spreadElem, shape.spell, func(t Type) bool {
				e, ok := shape.elemOf(t)
				return ok && TypesIdentical(e, elemTy)
			}))
		}
	}
	return want
}

// spreadElemType is the element type of a spread of type ty in a list,
// vector or set literal: T when ty is a `List<T>`, a `Vector<T>`, a
// `Set<T>`, std's `Iter<T>` or any other type that is an Iter of T (an
// Option, a Range, a Map's pairs, a String's graphemes, a type with an `impl
// Iter`). It is false for a type that is no Iter and for an open type
// variable.
func (c *checker) spreadElemType(ty Type) (Type, bool) {
	ty = resolveTypeVar(ty)
	if ty == nil {
		return nil, false
	}
	switch t := ty.(type) {
	case *TypeVar:
		return nil, false
	case *ListType:
		return t.Elem, true
	}
	if e, ok := vectorElemType(ty); ok {
		return e, true
	}
	if e, ok := setElemType(ty); ok {
		return e, true
	}
	if e, ok := iterElemType(ty); ok {
		return e, true
	}
	elem := c.freshTypeVar()
	it := &InterfaceType{Name: "Iter", Origin: "std/iter", TypeArgs: []Type{elem}}
	if c.unifyInto(it, ty, nil) != nil {
		return nil, false
	}
	return resolveTypeVar(elem), true
}

// iterSpreadElem is the element type of the spread sp, of type ty, in a
// list, vector or set literal of the kind named ("list"): spreadElemType's
// answer, and for a type that is no Iter the literal's one error for it.
// Every path that checks such a literal asks it, with an expected element
// type or with none, so the error has one text and one place (spreadErr).
func (c *checker) iterSpreadElem(kind string, sp ast.Spread, ty Type) (Type, bool) {
	elem, ok := c.spreadElemType(ty)
	if !ok {
		c.report(spreadErr(sp, fmt.Sprintf("%s spread `..` requires an Iter of the %s's elements, got %s", kind, kind, formatTypeForError(ty))).
			WithHint(c.ownTypeSpreadHint(sp, ty)))
		return elem, false
	}
	// The spread is walked as an Iter of its elements, as a source at an
	// `Iter<T>` position is, and the view is recorded where it is written
	// (IterViews, SpreadCollected).
	c.recordIterView(sp.Head, &InterfaceType{Name: "Iter", Origin: "std/iter", TypeArgs: []Type{elem}}, ty)
	return elem, ok
}

// checkSeqSpreadLit types a list, vector or set literal with spreads, of
// shape, where elemTy is the element type its position expects, nil for
// none: checkSpreadLitExpecting when the literal is checked against it
// (spreadLitExpects), else checkSpreadLit.
func (c *checker) checkSeqSpreadLit(n *ast.ListLit, shape spreadShape, elemTy Type) Type {
	if c.spreadLitExpects(n, elemTy) {
		return c.checkSpreadLitExpecting(n, shape, elemTy)
	}
	return c.checkSpreadLit(n, shape, elemTy)
}

// checkSpreadLit types a list, vector or set literal with spreads, of
// shape, whose position gives its elements no type, or one with open parts
// (elemTy, nil for none): `[..xs, h]`, `[h, ..xs, ..ys]`, or with a bare
// `..` (`[.., x]`) the collection at a field or key of an update. The
// spreads decide the element type, wherever they are written: the first
// spread's element type is the literal's (checkSpreadHeads), and each
// element is checked against it as against an expected element type
// (checkSpreadLitItems), so `["s", ..xs]` with `xs` a `List<Int>` is the
// error at `"s"`, and `[(Route`GET /`, home), ..routes]` builds its element
// as the routes' element type. An element of an ancestor of that type
// joins with it as the ancestor (subtypeJoin): `[..ps, n]` with `ps` a
// `List<PositiveInt>` and `n` an Int is a `List<Int>`.
func (c *checker) checkSpreadLit(n *ast.ListLit, shape spreadShape, elemTy Type) Type {
	var expected Type
	if elemTy != nil && !ContainsTypeParam(elemTy) && !containsTypeVar(elemTy) {
		expected = shape.make(c, elemTy)
	}
	lit, ok := c.checkSpreadHeads(n.Spreads, n.Items, expected, shape)
	if !ok {
		for _, item := range n.Items {
			c.checkNode(item)
		}
		return nil
	}
	if len(n.Items) == 0 {
		return lit
	}
	litElem, _ := shape.elemOf(lit)
	return shape.make(c, c.checkSpreadLitItems(n, shape, litElem, true))
}

// checkSpreadLitItems checks the elements of a list, vector or set literal
// with spreads, of shape, against elemTy, the literal's element type: each
// is checked where elemTy is expected, and one that does not fit is the
// error at it. With join, elemTy is what the spreads decided rather than a
// type the position expects: an element then binds what elemTy leaves open,
// and one of an ancestor of elemTy, or of a subtype sharing one, widens it
// to the ancestor they share (subtypeJoin). It answers the element type
// after the elements.
func (c *checker) checkSpreadLitItems(n *ast.ListLit, shape spreadShape, elemTy Type, join bool) Type {
	spreadElem := elemTy
	var itemNodes []ast.Node
	var itemTys []Type
	for _, h := range n.Items {
		var ty Type
		want := resolveTypeVar(elemTy)
		if join {
			// A subtype the spreads gave is no rule for an element, as
			// for an element after earlier ones (checkLitElem): a literal is
			// its base's until the values have joined (narrowLiteralJoin).
			want = eraseSubtypes(want, 0)
		}
		if _, open := want.(*TypeVar); open {
			ty = c.checkNode(h)
		} else {
			ty = c.checkNodeExpecting(h, want)
		}
		if ty == nil {
			continue
		}
		itemNodes, itemTys = append(itemNodes, h), append(itemTys, ty)
		if join {
			if containsTypeVar(elemTy) && c.unify(elemTy, ty, nil) == nil {
				continue
			}
			if c.litElemFits(elemTy, ty, h) {
				continue
			}
			if joined := c.subtypeJoin(elemTy, ty); joined != nil {
				elemTy = joined
				continue
			}
		} else if c.litElemFits(elemTy, ty, h) {
			continue
		}
		want = resolveTypeVar(elemTy)
		c.report(errAt(h, c.typef(shape.elemMismatch, want, ty)).WithHint(c.typedLiteralHint(want, ty, h)).WithHint(numberLiteralHint(want, ty, h)).WithHint(c.mismatchHint(want, ty)))
	}
	if join && len(n.Spreads) > 0 && len(itemNodes) > 0 {
		// A literal element beside the spreads' std numeric subtype it
		// satisfies is that subtype, wherever it is written: `[..ps, 1]`
		// with ps a `List<PositiveInt>` is a `List<PositiveInt>`, and
		// `[..ps, 0]` and `[0, ..ps]` are `List<NonNegativeInt>`s. The spreads
		// stand as one value of their element type.
		elemTy = c.narrowLiteralJoin(resolveTypeVar(elemTy),
			append([]ast.Node{n.Spreads[0].Head}, itemNodes...),
			append([]Type{resolveTypeVar(spreadElem)}, itemTys...))
	}
	return resolveTypeVar(elemTy)
}

func (c *checker) checkTupleLit(n *ast.TupleLit) Type {
	return c.checkTupleLitExpecting(n, nil)
}

// checkTupleSubtypeLit types a tuple literal where a subtype of a tuple of
// its arity is expected: it builds the subtype, as `[1, 2]` builds a
// NonEmptyList, checked against the tuple at the end of the subtype's
// chain, its rules run when the program is compiled
// (checkCollectionSubtypeLit). A literal that is no such tuple keeps its
// own type, which its position reports. ok is false where expected is no
// subtype of a tuple of the literal's arity.
func (c *checker) checkTupleSubtypeLit(n *ast.TupleLit, expected Type) (Type, bool) {
	dt := subtypeOf(expected)
	if dt == nil {
		return nil, false
	}
	in, ok := resolveTypeVar(subtypeBaseOf(dt)).(*TupleType)
	if !ok || len(in.Elems) != len(n.Items) {
		return nil, false
	}
	ty := c.checkTupleLitExpecting(n, in.Elems)
	if ty == nil {
		return nil, true
	}
	if containsTypeVar(in) || ContainsTypeParam(in) {
		if c.unify(in, ty, map[*TypeParam_]Type{}) != nil {
			return ty, true
		}
	} else if line, col := startOf(n); !c.argMatchesParam(ty, in, c.site(line, col, RecordingKindCallSite)) {
		return ty, true
	}
	return c.checkCollectionSubtypeLit(n, c.distinctLiteralType(dt, in, ty)), true
}

// checkTupleLitExpecting checks each item against its expected element type,
// when expected (one per item) is non-nil.
func (c *checker) checkTupleLitExpecting(n *ast.TupleLit, expected []Type) Type {
	elems := make([]Type, len(n.Items))
	unknown := false
	for i, item := range n.Items {
		var ty Type
		if expected != nil {
			ty = c.checkNodeExpecting(item, expected[i])
		} else {
			ty = c.checkNode(item)
		}
		if ty == nil {
			// An element with no type has an error, here or where its type
			// was lost (a call of a lambda whose parameter could not be
			// inferred), and the tuple has no type either: a Unit in its
			// place draws a follow-on mismatch.
			unknown = true
			ty = TypeUnit
		}
		elems[i] = ty
	}
	if unknown {
		return nil
	}
	return &TupleType{Elems: elems}
}

// checkNamedMapLit types a map literal named for a type (`Kvs{"a" => 1}`,
// `Obj{"k" => v}`): it builds the type over a map, or the variant whose
// payload is a map, that its name resolves to (literalHead). Anything
// else, a struct or a type over another shape, is a type error. expected
// is the type its position expects, nil for none, whose instance a generic
// type's literal builds (distinctTarget). A named literal holds no spread:
// the parser refuses one.
func (c *checker) checkNamedMapLit(n *ast.MapLit, expected Type) Type {
	typeName := n.TypeName.TypeString()
	// Each error below is this literal's one error about its name; the
	// entries are still walked, so that nested errors surface.
	entries := func() {
		for _, entry := range n.Entries {
			c.checkNode(entry.Key)
			c.checkNode(entry.Value)
		}
	}
	et, payload, named, ok := c.literalHead(n.TypeName, n.Line, n.Col)
	if !ok {
		entries()
		return nil
	}
	if et != nil {
		mt, ok := payload.(*MapType)
		if !ok {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"variant %s does not take a map payload; type-prefixed map literal requires a variant whose payload is `Map<K, V>`",
				typeName))
			entries()
			return et
		}
		t := c.variantTarget(typeName, et, payload)
		for _, entry := range n.Entries {
			c.checkVariantPayloadValue(entry.Key, mt.Key, t.subs, t.canInfer, typeName+" key type")
			c.checkVariantPayloadValue(entry.Value, mt.Val, t.subs, t.canInfer, typeName+" value type")
		}
		return c.shapeTargetResult(t)
	}
	dt, ok := named.(*DistinctType)
	if !ok {
		c.addError(n.Line, n.Col, fmt.Sprintf(
			"%s is not a map-distinct type; type-prefixed map literal requires `type %s Map<K, V>`",
			typeName, typeName))
		entries()
		return nil
	}
	if _, isMap := subtypeBaseOf(dt).(*MapType); !isMap {
		msg := fmt.Sprintf("%s wraps %s, not a map; type-prefixed map literal requires `type %s Map<K, V>`",
			typeName, dt.Inner, typeName)
		if dt.Subtype {
			msg = fmt.Sprintf("%s is a subtype of %s, which is no map; `%s{...}` requires a subtype of one",
				typeName, subtypeParentsText(dt), typeName)
		}
		c.addError(n.Line, n.Col, msg)
		entries()
		return c.freshDistinct(dt, nil)
	}
	t, ok := c.distinctTarget(typeName, dt, n.Line, n.Col, expected)
	if !ok {
		entries()
		return nil
	}
	mt := t.inner.(*MapType)
	// Check each entry's key against mt.Key and value against mt.Val.
	for _, entry := range n.Entries {
		kt := c.checkNodeExpecting(entry.Key, mt.Key)
		keyLine, keyCol := nodeLineCol(entry.Key)
		if kt != nil && !c.argMatchesParam(kt, mt.Key, c.site(keyLine, keyCol, RecordingKindCallSite)) {
			c.addMismatchAt(entry.Key, mt.Key, kt, c.typef("%s key type: expected %s, got %s", typeName, mt.Key, kt))
		}
		vt := c.checkNodeExpecting(entry.Value, mt.Val)
		valLine, valCol := nodeLineCol(entry.Value)
		if vt != nil && !c.argMatchesParam(vt, mt.Val, c.site(valLine, valCol, RecordingKindCallSite)) {
			c.addMismatchAt(entry.Value, mt.Val, vt, c.typef("%s value type: expected %s, got %s", typeName, mt.Val, vt))
		}
	}
	return t.distinct
}

func (c *checker) checkMapLit(n *ast.MapLit) Type {
	// `Map{...}` is checked as the unnamed literal (n.ShapeHead).
	if n.TypeName != nil && !n.ShapeHead {
		return c.checkNamedMapLit(n, nil)
	}
	if len(n.Spreads) > 0 {
		return c.checkMapUpdateLit(n, nil, nil)
	}

	var keyTy, valTy Type
	var keyPos, valPos litPosition
	keys := make([]ast.Node, len(n.Entries))
	vals := make([]ast.Node, len(n.Entries))
	for i, entry := range n.Entries {
		keys[i], vals[i] = entry.Key, entry.Value
	}
	seeds := c.seedLitLambdas(litLambdaRoot{root: "k", items: keys}, litLambdaRoot{root: "v", items: vals})
	defer seeds.done()
	var keyNodes, valNodes []ast.Node
	var keyTys, valTys []Type
	for _, entry := range n.Entries {
		kt := c.checkLitElem(&keyPos, entry.Key, keyTy)
		vt := c.checkLitElem(&valPos, entry.Value, valTy)
		if kt != nil {
			keyNodes, keyTys = append(keyNodes, entry.Key), append(keyTys, kt)
		}
		if vt != nil {
			valNodes, valTys = append(valNodes, entry.Value), append(valTys, vt)
		}
		if kt != nil {
			joined, ok := c.joinLitElem(keyTy, kt)
			if !ok {
				c.addMismatchAt(entry.Key, keyTy, kt, c.typef("map key type mismatch: expected %s, got %s", keyTy, kt))
			}
			keyTy = joined
		}
		if vt != nil {
			joined, ok := c.joinLitElem(valTy, vt)
			if !ok {
				c.addMismatchAt(entry.Value, valTy, vt, c.typef("map value type mismatch: expected %s, got %s", valTy, vt))
			}
			valTy = joined
		}
		seeds.learn("k", keyTy)
		seeds.learn("v", valTy)
	}
	if keyPos.unresolved || valPos.unresolved {
		return nil
	}
	if len(n.Spreads) == 0 {
		keyTy = c.narrowLiteralJoin(keyTy, keyNodes, keyTys)
		valTy = c.narrowLiteralJoin(valTy, valNodes, valTys)
	}
	if keyTy == nil {
		keyTy = c.freshTypeVar()
	}
	if valTy == nil {
		valTy = c.freshTypeVar()
	}
	return &MapType{Key: keyTy, Val: valTy}
}

// checkPatternQualifier checks the qualifier of a qualified variant pattern
// (`Color` in `Color.Blue`, `ticket.Status` in `ticket.Status.Open`)
// against the scrutinee's type, and reports false after an error. The
// variant is looked up by its member name alone, so without this a
// misspelled `C6lor.Blue`, or another enum's `Mood.Blue`, matched
// `Color.Blue`, and the IR builder, which does read the qualifier, declined
// the `case`.
//
// A qualifier names something when the registry holds it (a module-level or
// block-local type, or a module-qualified one) or the builder resolved it
// to a symbol (an import, an alias, a module); anything else is an unknown
// type. Against an enum, a qualifier that names any other type (another
// enum, a struct, a distinct, an interface, a built-in such as `String`) is
// an error too: enums do not embed enums, so only the enum itself owns its
// variants.
func (c *checker) checkPatternQualifier(qt *ast.QualifiedType, expectedTy Type) bool {
	if qt.Module == "" || IsSynthesizedLine(qt.ModuleLine) {
		return true
	}
	named := c.reg.Lookup(qt.Module)
	if named == nil {
		// The builder records at the qualifier whatever name is in scope
		// under that spelling, a type or not: `Of.Square` over a Shape
		// finds the variant `Of` of another enum, `shapes.Dot` the module
		// `shapes`. The variant is then looked up by `Square` alone, so
		// the qualifier must be checked to be a type here.
		if sym := c.fa.References[Pos{Line: qt.ModuleLine, Col: qt.ModuleCol}]; sym != nil {
			return c.patternQualifierSymbolIsType(qt, sym, expectedTy)
		}
		c.report(unknownTypeError(c.reg, qt.ModuleLine, qt.ModuleCol, qt.Module))
		return false
	}
	et, isEnum := resolveTypeVar(expectedTy).(*EnumType)
	if !isEnum {
		return true
	}
	other := ""
	switch q := named.(type) {
	case *EnumType:
		if sameNominalIdentity(q.Origin, q.Name, et.Origin, et.Name) {
			return true
		}
		other = "enum " + q.Name
	case *StructType:
		other = "struct " + q.Name
	case *DistinctType:
		other = "type " + q.Name
	case *InterfaceType:
		other = "interface " + q.Name
	default:
		// A built-in (`String.Cat`), a `typealias` of a non-enum, a bound
		// alias: none of them is the enum.
		other = "type " + qt.Module
	}
	e := TypeError{Line: qt.ModuleLine, Col: qt.ModuleCol, EndLine: qt.ModuleLine, EndCol: qt.ModuleCol + len(qt.Module),
		Message: fmt.Sprintf("pattern `%s` is qualified by %s, but the value matched is %s %s",
			qt.TypeString(), other, ArticleFor(et.Name), et.Name)}
	member := TypeExprBaseName(qt.Member)
	for _, v := range et.Variants {
		if v.Name == member {
			e = e.WithHint(fmt.Sprintf("write `%s.%s`, or `.%s`", et.Name, member, member))
			break
		}
	}
	c.report(e)
	return false
}

// patternQualifierSymbolIsType reports whether sym, the symbol the builder
// recorded at a pattern qualifier the registry does not hold, names a type
// or a module, and reports an error at the qualifier when it does not.
func (c *checker) patternQualifierSymbolIsType(qt *ast.QualifiedType, sym *Symbol, expectedTy Type) bool {
	real := sym
	for real.Resolved != nil {
		real = real.Resolved
	}
	switch real.Kind {
	case SymbolEnum, SymbolTypeAlias, SymbolType, SymbolStruct, SymbolInterface:
		return true
	}
	e := TypeError{Line: qt.ModuleLine, Col: qt.ModuleCol, EndLine: qt.ModuleLine, EndCol: qt.ModuleCol + len(qt.Module)}
	switch real.Kind {
	case SymbolEnumVariant:
		owner := variantSymbolEnumName(real)
		if owner == "" {
			owner = joinWords(c.enumsForVariant(real.Name), "or")
		}
		if owner != "" {
			e.Message = fmt.Sprintf("`%s` is a variant of %s, not a type", qt.Module, owner)
		} else {
			e.Message = fmt.Sprintf("`%s` is a variant, not a type", qt.Module)
		}
	case SymbolFunction:
		e.Message = fmt.Sprintf("`%s` is a function, not a type", qt.Module)
	case SymbolModule:
		// `kinds.Pt(p)` over a distinct type names that type through its
		// module, as `kinds.Items[a, b]` does; the distinct arm checks the
		// name.
		if _, isDistinct := resolveTypeVar(expectedTy).(*DistinctType); isDistinct {
			return true
		}
		// `shapes.Dot` names no type: a variant is reached through its
		// enum, `shapes.Shape.Dot`.
		e.Message = fmt.Sprintf("`%s` is a module, not a type", qt.Module)
	default:
		c.report(unknownTypeError(c.reg, qt.ModuleLine, qt.ModuleCol, qt.Module))
		return false
	}
	if et, ok := resolveTypeVar(expectedTy).(*EnumType); ok {
		member := TypeExprBaseName(qt.Member)
		for _, v := range et.Variants {
			if v.Name == member {
				e = e.WithHint(fmt.Sprintf("write `%s.%s`, or `.%s`", et.Name, member, member))
				break
			}
		}
	}
	c.report(e)
	return false
}

// variantSymbolEnumName is the name of the enum a variant symbol's type
// constructs: the enum itself for a variant with no payload, the
// constructor's result for one with a payload. It is empty when the
// symbol's type is not known.
func variantSymbolEnumName(sym *Symbol) string {
	switch t := sym.Type.(type) {
	case *EnumType:
		return t.Name
	case *FuncType:
		if et, ok := t.Return.(*EnumType); ok {
			return et.Name
		}
	}
	return ""
}

// checkAsPattern checks `P as name`: P against the value, and name bound to
// the whole value, with the type of the position the pattern sits in. P
// narrows the name to no variant: `.Circle{r:} as s` over a Shape binds s
// as a Shape. The name is a binding of the value P matched, so it has what
// P proves of that value as a check (patternFacts, bindFacts): `[_, ..] as
// all` over a List binds a NonEmptyList, at any depth and wherever a
// pattern stands. An alternative of an `or` pattern is the exception: the
// name is one binding whichever alternative matched.
//
// An `as` whose pattern is itself a name or `_` binds nothing a plain name
// would not, so it is an error: `y as x` binds one value twice, and `_ as x`
// is the pattern `x`.
func (c *checker) checkAsPattern(n *ast.AsPattern, expectedTy Type) {
	c.requireSnakeCase(n.Name, n.NameLine, n.NameCol, "binding name")
	switch inner := n.Pattern.(type) {
	case *ast.IdentPattern:
		c.report(TypeError{Line: n.NameLine, Col: n.NameCol, EndLine: n.NameLine, EndCol: n.NameCol + len(n.Name),
			Message: fmt.Sprintf("`%s as %s` binds the same value twice; use one name", inner.Name, n.Name)})
	case *ast.AsPattern:
		c.report(TypeError{Line: n.NameLine, Col: n.NameCol, EndLine: n.NameLine, EndCol: n.NameCol + len(n.Name),
			Message: fmt.Sprintf("`as %s as %s` binds the same value twice; use one name", inner.Name, n.Name)})
	case *ast.WildcardPattern:
		c.report(TypeError{Line: n.NameLine, Col: n.NameCol, EndLine: n.NameLine, EndCol: n.NameCol + len(n.Name),
			Message: fmt.Sprintf("`_ as %s` matches every value, as `%s` does; write `%s`", n.Name, n.Name, n.Name)})
	}
	c.checkPattern(n.Pattern, expectedTy)
	if expectedTy != nil {
		if sym := c.fa.Definitions[Pos{Line: n.NameLine, Col: n.NameCol}]; sym != nil {
			sym.Type = expectedTy
			if c.orAlternatives == 0 {
				c.bindFacts(sym, c.patternFacts(sym, n.Pattern, true))
			}
		}
	}
}

// checkDistinctPayload checks what n, a pattern whose head names the
// distinct type dt, writes after the head, against inner, the type of the
// value the head exposes: a payload pattern, a flat one that takes a tuple
// apart with it, or a name.
func (c *checker) checkDistinctPayload(n *ast.EnumPattern, dt *DistinctType, inner Type) {
	if tp, flat := n.Payload.(*ast.TuplePattern); flat && tp.Flat {
		// `Pair(a, b)` takes the distinct apart and its tuple with
		// it, as `Pair((a, b))` does.
		tuple, isTuple := resolveTypeVar(SubtypeBase(inner)).(*TupleType)
		if !isTuple {
			is, over := declaredOver(dt, dt.Inner)
			c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
				"%s %s %s, which is not a tuple; match it as one value: `%s(x)`", dt.Name, is, over, n.Variant.TypeString())})
			c.checkPattern(n.Payload, nil)
			return
		}
		c.checkPattern(n.Payload, tuple)
		return
	}
	if n.Payload != nil {
		c.checkPattern(n.Payload, inner)
	} else if n.Binding != "" {
		sym := c.fa.Definitions[Pos{Line: n.Line, Col: n.BindingCol}]
		if sym != nil && inner != nil {
			sym.Type = inner
		}
	}
}

// checkPattern checks a pattern against expectedTy, the type of the value it
// matches, records that type for it (PatternTypes) and types the names it
// binds. It handles Wildcard, Ident, Tuple, Enum, Struct, List, and Map
// patterns.
func (c *checker) checkPattern(pattern ast.Node, expectedTy Type) {
	// A payload type reached through a generic call can be a TypeVar bound
	// to the concrete type (`pick<T>(...)` returning `Opt<T>`, T bound to a
	// tuple). Every arm below type-switches on the expected type, so follow
	// the binding once here rather than in each arm.
	expectedTy = resolveTypeVar(expectedTy)
	c.fa.recordPatternType(pattern, expectedTy)
	// Once the pattern and its parts are checked: their heads' variants
	// are recorded then (PatternVariants).
	defer c.recordPatternIrrefutable(pattern, expectedTy)
	if c.patternBound == nil {
		c.patternBound = map[Pos]bool{}
	}
	for _, site := range patternSites(pattern) {
		c.patternBound[site.pos] = true
	}
	// A name, `_`, `as` and `or` take the value as it is, and a pattern
	// whose head names a subtype meets the value's type with it
	// (checkSubtypePattern): valueTy. Every other pattern takes the value
	// apart, and a value of a subtype is its base's (spec §4 *Subtypes*):
	// expectedTy, the type the arms below take apart.
	valueTy := expectedTy
	expectedTy = resolveTypeVar(SubtypeBase(expectedTy))
	switch n := pattern.(type) {
	case *ast.WildcardPattern:
		// Wildcard binds nothing, but the position has a known type from
		// the case scrutinee / destructure source. Register a synthetic
		// Symbol so hover renders e.g. `_: Int` instead of nothing.
		if valueTy != nil {
			c.fa.References[Pos{Line: n.Line, Col: n.Col}] = &Symbol{
				Name: "_",
				Kind: SymbolBinding,
				Pos:  Pos{Line: n.Line, Col: n.Col},
				Type: valueTy,
			}
		}
	case *ast.IdentPattern:
		c.checkPatternName(n.Name, n.Line, n.Col, valueTy)
	case *ast.AsPattern:
		c.checkAsPattern(n, valueTy)
	case *ast.OrPattern:
		c.checkOrPattern(n, valueTy)
	case *ast.CodepointLit:
		c.registerCodepointHover(n)
		c.checkLiteralPattern("'"+n.Lexeme+"'", n.Line, n.Col, TypeCodepoint, expectedTy, "")
	case *ast.IntLit:
		c.checkNumberPattern(n, TypeInt, expectedTy)
	case *ast.FloatLit:
		c.checkNumberPattern(n, TypeFloat, expectedTy)
	case *ast.DecimalLit:
		c.checkNumberPattern(n, TypeDecimal, expectedTy)
	case *ast.PercentLit:
		c.checkNumberPattern(n, TypeDecimal, expectedTy)
	case *ast.StringLit:
		c.checkLiteralPattern(stringPatternText(n), n.Line, n.Col, TypeString, expectedTy, "")
	case *ast.Binary:
		if n.Op != "+" {
			c.addError(n.Line, n.Col, fmt.Sprintf("unsupported binary pattern operator %s", n.Op))
			return
		}
		if _, ok := n.Left.(*ast.StringLit); !ok {
			c.addError(n.Line, n.Col, "string prefix pattern must start with a string literal")
			return
		}
		binding, ok := n.Right.(*ast.IdentPattern)
		if !ok {
			c.addError(n.Line, n.Col, "string prefix pattern must bind the remaining string to a name")
			return
		}
		if expectedTy != nil && !TypesEqual(resolveTypeVar(expectedTy), TypeString) {
			c.addError(n.Line, n.Col, c.typef("string prefix pattern requires a String scrutinee, got %s", expectedTy))
		}
		c.checkPattern(binding, TypeString)
	case *ast.TuplePattern:
		c.checkTuplePattern(n.Line, n.Col, len(n.Patterns), expectedTy, func(i int, ty Type) {
			c.checkPattern(n.Patterns[i], ty)
		})

	case *ast.EnumPattern:
		// The name of `V(name)` is a binding, as an IdentPattern payload is.
		c.requireSnakeCase(n.Binding, n.Line, n.BindingCol, "binding name")
		if _, isSelf := n.Variant.(*ast.SelfType); isSelf {
			c.checkSelfPattern(n, expectedTy)
			return
		}
		if st, ok := n.Variant.(*ast.SimpleType); ok && st.Name == "Unit" && !IsUnitPattern(n) {
			c.addError(n.Line, n.Col, "the pattern `Unit` takes no payload; write `Unit` or `_`")
			return
		}
		if IsUnitPattern(n) {
			// `Unit` is a constant pattern, as it is a constant expression
			// (spec §10 *Literal patterns*): it matches the one Unit value.
			c.checkLiteralPattern("Unit", n.Line, n.Col, TypeUnit, expectedTy, "")
			return
		}
		if expectedTy == nil {
			return
		}
		if sp, ok := c.subtypePatternOf(n.Variant, valueTy); ok {
			// `Even(e)` over an Int, an Even or another subtype of Int.
			c.checkSubtypePattern(n, sp, valueTy)
			return
		}
		// Extract variant/type name from the TypeExpr.
		variantName := ""
		var variantPos Pos
		switch v := n.Variant.(type) {
		case *ast.SimpleType:
			variantName = v.Name
			variantPos = Pos{Line: v.Line, Col: v.Col}
		case *ast.QualifiedType:
			if !c.checkPatternQualifier(v, expectedTy) {
				return
			}
			variantName = v.Member.TypeString()
			if sm, ok := v.Member.(*ast.SimpleType); ok {
				variantPos = Pos{Line: sm.Line, Col: sm.Col}
			}
		case *ast.DotVariantType:
			// Dot-leading variant pattern (`case x { .Obj{...} -> ... }`).
			// The scrutinee's type IS the type-determined context here, so
			// the lookup proceeds without c.expectedEnum — the expectedTy
			// parameter already carries the scrutinee's enum. Record a
			// reference at the identifier position (one past the leading
			// dot) so hover and go-to-def work; the variantPos below uses
			// the same key for downstream alias/CallType-proxy lookups.
			variantName = v.Name
			variantPos = Pos{Line: v.Line, Col: v.Col + 1}
			if et, ok := expectedTy.(*EnumType); ok {
				v.ResolvedEnum = et.Name
				c.recordDotVariantReference(v.Name, v.Line, v.Col, et)
			}
		default:
			variantName = n.Variant.TypeString()
		}
		// If the name is an aliased import (e.g. `Some as Just`), follow
		// Resolved to recover the real variant name used in the enum definition.
		if variantPos != (Pos{}) {
			if sym, ok := c.fa.References[variantPos]; ok && sym.Resolved != nil && sym.Resolved.Name != "" {
				variantName = sym.Resolved.Name
			}
		}
		// Handle distinct types matched with TypeName(binding) or bare TypeName.
		if dt, ok := expectedTy.(*DistinctType); ok {
			if !c.patternNamesDistinct(n.Variant, dt, n.Line, n.Col) {
				return
			}
			// Opaque-types: destructuring an opaque distinct type from
			// outside its file exposes the wrapped value. Block it.
			// Destructuring in its file is fine.
			if name, home := c.opaqueOutside(dt); name != "" {
				c.addError(n.Line, n.Col, opaqueDestructureMessage(name, home))
				return
			}
			c.checkDistinctPayload(n, dt, distinctInnerOf(dt))
			return
		}
		et, ok := expectedTy.(*EnumType)
		if !ok {
			if named, err := c.patternPrefixType(n.Variant); err == nil {
				if _, isDistinct := resolveTypeVar(named).(*DistinctType); isDistinct {
					// `Meters(n)` over an Int: the head names a distinct
					// type, which the value is not.
					c.addError(n.Line, n.Col, c.typef("pattern names %s, but the value is %s", named, withArticle(c.typef("%s", expectedTy))))
					return
				}
			}
			e := TypeError{Line: n.Line, Col: n.Col, Message: c.typef("enum pattern requires an enum type, got %s", expectedTy)}
			if lit := c.caseLiteral; lit != nil {
				e.Hints = []string{fmt.Sprintf("a `%s` literal is a %s, not a Result: it is checked when the program is checked", lit.Tag, expectedTy)}
			}
			c.report(e)
			return
		}
		// Opaque-types: destructuring an opaque enum (inline-body opaque)
		// from outside its file exposes the variant shape and payloads.
		// Block it; destructuring in its file is the owner's right.
		// Mirrors the DistinctType branch above.
		if name, home := c.opaqueOutside(et); name != "" {
			c.addError(n.Line, n.Col, opaqueDestructureMessage(name, home))
			return
		}
		// Look up variant by name.
		var found *VariantDef
		for i := range et.Variants {
			if et.Variants[i].Name == variantName {
				found = &et.Variants[i]
				break
			}
		}
		if found == nil {
			c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf("variant %s not found in enum %s", variantName, et.Name)}.WithHint(didYouMean(variantName, variantNames(et))))
			return
		}
		c.fa.recordPatternVariant(n.Variant, found.Name)
		// An embedded distinct type's payload is its inside, so a payload
		// that binds or tests it takes the type apart. An embedded
		// struct's payload is the struct, which its own pattern guards.
		if _, wraps := resolveTypeVar(found.Embedded).(*DistinctType); wraps {
			_, discards := n.Payload.(*ast.WildcardPattern)
			takes := !discards && (n.Payload != nil || n.Binding != "" && !ast.IsDiscardName(n.Binding))
			if c.refuseOpaqueVariantPattern(n.Line, n.Col, found, takes) {
				return
			}
		}
		// Bare-prefix variant patterns are accepted only when the bare
		// name is an actual variant binding in scope: prelude variants or
		// drill-through selective imports such as
		// `import std::comparable.Ordering.{Equal}`. Same-file variants and
		// variants reachable only through an imported enum still use the
		// type-directed `.Variant` form or the qualified `Enum.Variant`
		// spelling.
		if st, ok := n.Variant.(*ast.SimpleType); ok && !c.allowsBareVariantPattern(st.Name, variantPos) {
			c.addError(st.Line, st.Col, bareVariantPatternMessage(st.Name, et.Name))
		}
		// Determine data type, substituting generics if needed.
		dataType := found.DataType
		if dataType != nil && len(et.TypeParamDefs) > 0 && len(et.TypeArgs) == len(et.TypeParamDefs) {
			subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
			for i, def := range et.TypeParamDefs {
				subs[def] = et.TypeArgs[i]
			}
			dataType = Substitute(dataType, subs)
		}
		c.checkVariantPatternPayload(n, found, dataType)
		// The inverse: a variant with no data (`None`, a plain bare variant)
		// admits no payload or binding — `Plain(x)` would bind a value that
		// doesn't exist. Zero-sized embeds variants are NOT data-less (their
		// payload is the zero-sized distinct itself, spec §4 *Embedded Types*, so
		// `Switch.Off(x)` binds x: Off) and stay accepted; the IR builder
		// relies on this rejection to know a binding-with-no-payload-value
		// match can only be a zero-sized embeds variant. A positional variant
		// with no data type is one whose payload type failed to resolve, an
		// error already reported at the declaration.
		if dataType == nil && len(found.Fields) == 0 && found.Kind != VariantEmbedded &&
			found.Kind != VariantPositional &&
			(n.Payload != nil || (n.Binding != "" && !ast.IsDiscardName(n.Binding))) {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"variant %s carries no data; use the bare pattern %s",
				variantName, variantName))
		}
		// Mirror the call-site CallType machinery so hover at this pattern
		// position shows `variant Ok(Int): Result<Int, String>` rather than
		// the raw `type Result<T, E>` definition. Per-position copy avoids
		// clobbering across pattern sites that share the same variant Symbol.
		if dataType != nil && variantPos.Line > 0 {
			callTy := &FuncType{Params: []Type{dataType}, Return: et}
			if refSym, ok := c.fa.References[variantPos]; ok && refSym != nil {
				proxy := *refSym
				proxy.CallType = callTy
				c.fa.References[variantPos] = &proxy
			}
		}
		if dataType == nil && found.Kind == VariantStruct && len(found.Fields) > 0 {
			// `.Rect(r)` and `.Rect({w:, h:})`: the payload is the record of
			// the variant's fields, as a binding's `else` fallback types it
			// (bindingFallbackPayload).
			dataType = variantFieldsRecord(found, enumTypeArgSubs(et))
		}
		// Bind the inner value if present.
		if n.Payload != nil {
			// A flat payload, `.Pos(a, b)`, is the tuple pattern of a
			// tuple payload; the tuple check below gives its arity and
			// element diagnostics.
			c.checkPattern(n.Payload, dataType)
		} else if n.Binding != "" {
			sym := c.fa.Definitions[Pos{Line: n.Line, Col: n.BindingCol}]
			if sym != nil && dataType != nil {
				sym.Type = dataType
			}
		}

	case *ast.StructPattern:
		// `Right{x:, y:}`: the pattern over the value as a Right.
		c.checkSubtypeHead(n, n.TypeName, valueTy)
		c.checkStructPattern(n, c.patternShapeName(n, n.TypeName), expectedTy)

	case *ast.ListPattern:
		// `Short[a, b]`: the pattern over the value as a Short.
		c.checkSubtypeHead(n, n.TypeName, valueTy)
		typeName := c.patternShapeName(n, n.TypeName)
		// A bracket pattern takes apart the collection its subject is.
		n.Kind = c.listPatternKind(n, expectedTy)
		switch n.Kind {
		case ast.SeqVector:
			c.checkVectorPattern(n, expectedTy)
			return
		case ast.SeqSet:
			c.checkSetPattern(n, expectedTy)
			return
		}
		// Variant literal-attach destructure: `Arr[a, b, ..rest]` against
		// an EnumType. Resolve the prefix to the matching variant and
		// destructure the variant's List payload.
		if et, ok := expectedTy.(*EnumType); ok && typeName != nil {
			pet, payload, vname := c.resolveVariantPrefixOrDot(typeName, et)
			if pet == nil || vname == "" {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"list pattern with type prefix %s requires a list-payload variant or list-distinct scrutinee, got %s",
					typeName.TypeString(), expectedTy))
				for _, head := range n.Heads {
					c.checkPattern(head, nil)
				}
				if n.TailSpread != nil {
					c.checkPattern(n.TailSpread, nil)
				}
				for _, tail := range n.Tails {
					c.checkPattern(tail, nil)
				}
				return
			}
			// Bare-prefix list-variant pattern (`Arr[a, b]` against an
			// enum): the same rule as the EnumPattern and StructPattern
			// paths above, so a drill-through import
			// (`import shapes.Bag.{Items}`) is accepted and a same-file
			// variant is not.
			if st, ok := typeName.(*ast.SimpleType); ok && !c.allowsBareVariantPattern(st.Name, Pos{Line: st.Line, Col: st.Col}) {
				c.addError(st.Line, st.Col, bareVariantPatternMessage(st.Name, et.Name))
			}
			if pet.Name != et.Name {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"variant %s belongs to %s, not scrutinee type %s",
					vname, pet.Name, et.Name))
			}
			c.fa.recordPatternVariant(typeName, vname)
			if c.refuseOpaqueVariantPattern(n.Line, n.Col, findVariant(et, vname), true) {
				return
			}
			payload = substituteScrutineeArgs(payload, et)
			lt, ok := payload.(*ListType)
			if !ok {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"variant %s does not take a list payload; type-prefixed list pattern requires a variant whose payload is `List<T>`",
					vname))
				for _, head := range n.Heads {
					c.checkPattern(head, nil)
				}
				if n.TailSpread != nil {
					c.checkPattern(n.TailSpread, nil)
				}
				for _, tail := range n.Tails {
					c.checkPattern(tail, nil)
				}
				return
			}
			for _, head := range n.Heads {
				c.checkPattern(head, lt.Elem)
			}
			if n.TailSpread != nil {
				c.checkPattern(n.TailSpread, lt)
			}
			for _, tail := range n.Tails {
				c.checkPattern(tail, lt.Elem)
			}
			return
		}
		if expectedTy == nil {
			for _, head := range n.Heads {
				c.checkPattern(head, nil)
			}
			if n.TailSpread != nil {
				c.checkPattern(n.TailSpread, nil)
			}
			for _, tail := range n.Tails {
				c.checkPattern(tail, nil)
			}
			return
		}
		// Unwrap a distinct type over a list to the list its literal is
		// written as (subtypeBaseOf), so the pattern can match it.
		// Type-prefixed list patterns (`Items[a, b]`) additionally verify
		// the prefix agrees with the scrutinee's distinct type.
		actualTy := expectedTy
		if dt, ok := expectedTy.(*DistinctType); ok {
			if inner := resolveTypeVar(subtypeBaseOf(dt)); isListType(inner) {
				if typeName != nil {
					c.patternNamesDistinct(typeName, dt, n.Line, n.Col)
				}
				actualTy = inner
			}
		} else if typeName != nil {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"list pattern with type prefix %s requires a list-distinct scrutinee, got %s",
				typeName.TypeString(), expectedTy))
		}
		lt, ok := actualTy.(*ListType)
		if !ok {
			c.addError(n.Line, n.Col, c.typef("list pattern requires a list, vector or set, got %s", expectedTy))
			for _, head := range n.Heads {
				c.checkPattern(head, nil)
			}
			if n.TailSpread != nil {
				c.checkPattern(n.TailSpread, nil)
			}
			for _, tail := range n.Tails {
				c.checkPattern(tail, nil)
			}
			return
		}
		for _, head := range n.Heads {
			c.checkPattern(head, lt.Elem)
		}
		if n.TailSpread != nil {
			c.checkPattern(n.TailSpread, actualTy)
		}
		for _, tail := range n.Tails {
			c.checkPattern(tail, lt.Elem)
		}

	case *ast.MapPattern:
		// `Scores{"a" => v}`: the pattern over the value as a Scores.
		c.checkSubtypeHead(n, n.TypeName, valueTy)
		typeName := c.patternShapeName(n, n.TypeName)
		// Unwrap a distinct type over a map to the map its literal is
		// written as (subtypeBaseOf), so the pattern can match it.
		// Type-prefixed map patterns (`Kvs{"a" => v}`) additionally verify
		// the prefix name agrees with the scrutinee's distinct type.
		actualTy := expectedTy
		// Variant literal-attach destructure: `Obj{"k" => v}` against an
		// EnumType. Resolve the prefix to the matching variant and
		// destructure the variant's Map payload — the variant must agree
		// with the scrutinee's enum.
		if et, ok := expectedTy.(*EnumType); ok && typeName != nil {
			pet, payload, vname := c.resolveVariantPrefixOrDot(typeName, et)
			if pet == nil || vname == "" {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"map pattern with type prefix %s requires a map-payload variant or map-distinct scrutinee, got %s",
					typeName.TypeString(), expectedTy))
				c.checkMapPatternEntries(n.Entries, nil)
				return
			}
			// Bare-prefix map-variant pattern (`Obj{"k" => v}` against an
			// enum): the same rule as the other pattern-position paths.
			if st, ok := typeName.(*ast.SimpleType); ok && !c.allowsBareVariantPattern(st.Name, Pos{Line: st.Line, Col: st.Col}) {
				c.addError(st.Line, st.Col, bareVariantPatternMessage(st.Name, et.Name))
			}
			if pet.Name != et.Name {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"variant %s belongs to %s, not scrutinee type %s",
					vname, pet.Name, et.Name))
			}
			c.fa.recordPatternVariant(typeName, vname)
			if c.refuseOpaqueVariantPattern(n.Line, n.Col, findVariant(et, vname), true) {
				return
			}
			payload = substituteScrutineeArgs(payload, et)
			mt, ok := payload.(*MapType)
			if !ok {
				c.addError(n.Line, n.Col, fmt.Sprintf(
					"variant %s does not take a map payload; type-prefixed map pattern requires a variant whose payload is `Map<K, V>`",
					vname))
				c.checkMapPatternEntries(n.Entries, nil)
				return
			}
			c.checkMapPatternEntries(n.Entries, mt.Val)
			return
		}
		if dt, ok := expectedTy.(*DistinctType); ok {
			if inner := resolveTypeVar(subtypeBaseOf(dt)); isMapType(inner) {
				if typeName != nil {
					c.patternNamesDistinct(typeName, dt, n.Line, n.Col)
				}
				actualTy = inner
			}
		} else if typeName != nil {
			c.addError(n.Line, n.Col, fmt.Sprintf(
				"map pattern with type prefix %s requires a map-distinct scrutinee, got %s",
				typeName.TypeString(), expectedTy))
		}
		if actualTy == nil {
			c.checkMapPatternEntries(n.Entries, nil)
			return
		}
		mt, ok := actualTy.(*MapType)
		if !ok {
			c.addError(n.Line, n.Col, c.typef("map pattern requires a map type, got %s", expectedTy))
			c.checkMapPatternEntries(n.Entries, nil)
			return
		}
		c.checkMapPatternEntries(n.Entries, mt.Val)
	}
}

// checkStructPattern checks the struct pattern n against expectedTy: a
// struct, an anonymous struct, or an enum whose struct variant n names.
// typeName is the name in front of the braces when it names what the
// pattern takes apart, nil for none and for a subtype's
// (patternShapeName). checkPattern, its one caller, records n itself.
func (c *checker) checkStructPattern(n *ast.StructPattern, typeName ast.TypeExpr, expectedTy Type) {
	// A field with no pattern (`{x:}`, `{x: a}`) binds a name, as an
	// IdentPattern does.
	for _, f := range n.Fields {
		if f.Pattern == nil {
			c.requireSnakeCase(f.Binding, structPatternFieldBindingLine(f, n.Line), f.BindingCol, "binding name")
		}
	}
	if expectedTy == nil {
		c.checkPatternFieldsUntyped(n)
		return
	}
	if _, isEnum := expectedTy.(*EnumType); isEnum && typeName == nil {
		// `{w:}` names no variant, so no value of an enum is one it takes
		// apart.
		c.addError(n.Line, n.Col, c.typef("struct pattern requires a struct type, got %s", expectedTy))
		c.checkPatternFieldsUntyped(n)
		return
	}
	if dt, ok := expectedTy.(*DistinctType); ok {
		if st := DistinctStructOf(dt); st != nil {
			// `Admin{name:, ..}` over an Admin, with `type Admin User`, is
			// `Admin(User{name:, ..})`: the pattern over the struct inside.
			if typeName != nil && !c.patternNamesDistinct(typeName, dt, n.Line, n.Col) {
				c.checkPatternFieldsUntyped(n)
				return
			}
			if name, home := c.opaqueOutside(dt); name != "" {
				c.addError(n.Line, n.Col, opaqueDestructureMessage(name, home))
				c.checkPatternFieldsUntyped(n)
				return
			}
			expectedTy, typeName = st, nil
		}
	}
	var fields []FieldDef
	var structName string
	var subs map[*TypeParam_]Type
	// declared is the struct whose declaration names the fields, for a
	// key's reference to its field.
	var declared *StructType
	// variant is the variant a variant pattern names.
	var variant *VariantDef
	switch st := expectedTy.(type) {
	case *StructType:
		// Opaque-types: destructuring an opaque struct (inline-body
		// opaque) from outside its file exposes the field
		// representation. Block it; destructuring in its file is the
		// owner's right.
		if name, home := c.opaqueOutside(st); name != "" {
			c.addError(n.Line, n.Col, opaqueDestructureMessage(name, home))
			return
		}
		if typeName != nil && !c.structPatternNames(n, st) {
			c.checkPatternFieldsUntyped(n)
			return
		}
		fields = st.Fields
		structName = st.Name
		declared = st
		if len(st.TypeParamDefs) > 0 && len(st.TypeArgs) == len(st.TypeParamDefs) {
			subs = make(map[*TypeParam_]Type, len(st.TypeParamDefs))
			for i, def := range st.TypeParamDefs {
				subs[def] = st.TypeArgs[i]
			}
		}
	case *AnonStructType:
		if typeName != nil {
			// `Person{name:} = {name: "Ada"}`: an anonymous struct is no
			// declared struct's value (no width or nominal subtyping),
			// so the named pattern never describes it.
			if c.structPatternTypeKnown(n) {
				c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf(
					"struct pattern names %s, but the value is the anonymous struct %s",
					n.TypeName.TypeString(), st)}.WithHint(
					"drop the type name to destructure an anonymous struct"))
			}
			c.checkPatternFieldsUntyped(n)
			return
		}
		fields = st.Fields
		structName = st.String()
	case *EnumType:
		// Struct variant pattern: Error.HttpError{status, message}
		// Look up the variant from the pattern's TypeName.
		variantName := ""
		if typeName != nil {
			switch v := typeName.(type) {
			case *ast.QualifiedType:
				if !c.checkPatternQualifier(v, st) {
					c.checkPatternFieldsUntyped(n)
					return
				}
				variantName = v.Member.TypeString()
			case *ast.SimpleType:
				variantName = v.Name
				// An aliased drill-through import (`Of as O`) names
				// the variant by its alias; follow it to the real name,
				// as the EnumPattern path does.
				if sym, ok := c.fa.References[Pos{Line: v.Line, Col: v.Col}]; ok && sym.Resolved != nil && sym.Resolved.Name != "" {
					variantName = sym.Resolved.Name
				}
			case *ast.DotVariantType:
				// Dot-leading struct-variant pattern (`.Rect{w:, h:}`).
				// The scrutinee's type pins the enum; record a hover/
				// go-to-def reference at the identifier position so the
				// LSP can resolve the variant the way it does for the
				// qualified form.
				variantName = v.Name
				v.ResolvedEnum = st.Name
				c.recordDotVariantReference(v.Name, v.Line, v.Col, st)
			}
		}
		vd := findVariant(st, variantName)
		if vd == nil {
			c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf("variant %s not found in enum %s", variantName, st.Name)}.WithHint(didYouMean(variantName, variantNames(st))))
			c.checkPatternFieldsUntyped(n)
			return
		}
		c.fa.recordPatternVariant(typeName, vd.Name)
		if c.refuseOpaqueVariantPattern(n.Line, n.Col, vd, len(n.Fields) > 0) {
			c.checkPatternFieldsUntyped(n)
			return
		}
		variant = vd
		// Bare-prefix struct-variant pattern (`Rect{w:, h:}` against an
		// enum scrutinee): the same rule as EnumPattern's above, so a
		// drill-through import (`import shapes.Holder.{Of}`) is
		// accepted and a same-file variant is not.
		if sst, ok := typeName.(*ast.SimpleType); ok && !c.allowsBareVariantPattern(sst.Name, Pos{Line: sst.Line, Col: sst.Col}) {
			c.addError(sst.Line, sst.Col, bareVariantPatternMessage(sst.Name, st.Name))
		}
		fields = vd.Fields
		structName = vd.Name
		// Embed variants carry their fields on the underlying struct's
		// DataType, not on `vd.Fields` (which is empty). Mirror what
		// `fieldTypeFromObject` does for `*EnumType` field access so
		// `case s { Shape.Rectangle{width:, height:} -> ... }` can
		// destructure through to the embedded struct.
		if len(fields) == 0 && vd.DataType != nil {
			if est, ok := vd.DataType.(*StructType); ok {
				fields = est.Fields
				if structName == "" {
					structName = est.Name
				}
			}
		}
		if len(st.TypeParamDefs) > 0 && len(st.TypeArgs) == len(st.TypeParamDefs) {
			subs = make(map[*TypeParam_]Type, len(st.TypeParamDefs))
			for i, def := range st.TypeParamDefs {
				subs[def] = st.TypeArgs[i]
			}
		}
	default:
		c.addError(n.Line, n.Col, c.typef("struct pattern requires a struct type, got %s", expectedTy))
		c.checkPatternFieldsUntyped(n)
		return
	}
	_, anon := expectedTy.(*AnonStructType)
	// A pattern that names a field its struct lacks is reported for that
	// field alone, not also for the fields it leaves out.
	unknown := false
	for _, f := range n.Fields {
		var fieldType Type
		var field FieldDef
		found := false
		for _, sf := range fields {
			if sf.Name == f.Name {
				fieldType = sf.Type
				field = sf
				found = true
				break
			}
		}
		if !found {
			unknown = true
			c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf("field %s not found in type %s", f.Name, structName)}.WithHint(didYouMean(f.Name, fieldNames(fields))))
			if f.Pattern != nil {
				c.checkPattern(f.Pattern, nil)
			}
			continue
		}
		if fieldType != nil && subs != nil {
			fieldType = Substitute(fieldType, subs)
		}
		if f.Pattern != nil {
			c.checkPattern(f.Pattern, fieldType)
		} else if f.Binding != "" {
			line := structPatternFieldBindingLine(f, n.Line)
			sym := c.fa.Definitions[Pos{Line: line, Col: f.BindingCol}]
			if sym != nil {
				sym.Type = fieldType
			}
		}
		// The field-name key (`x` in `case p { {x: a} -> ...}`) refers
		// to the field: its declaration when the struct's is known, or
		// for an anonymous struct the label or field that declares it
		// (anonFieldDeclared), so hover, references and rename reach it,
		// else a symbol at the key for hover. A punned key (`{x:}`, `Name == Binding` at the
		// same position) is the binding's definition too: its field
		// goes beside it in PunnedFieldLabels, as a punned literal
		// label's does.
		bindingLine := structPatternFieldBindingLine(f, n.Line)
		punning := f.Binding == f.Name && f.NameLine == bindingLine && f.NameCol == f.BindingCol
		if f.NameLine > 0 && fieldType != nil && !IsSynthesizedLine(f.NameLine) {
			keyPos := Pos{Line: f.NameLine, Col: f.NameCol}
			var ref *Symbol
			if declared != nil {
				if structSym := c.structDeclSymbol(declared); structSym != nil {
					real := structSym
					if real.Resolved != nil {
						real = real.Resolved
					}
					if fieldSym, ok := real.Members[f.Name]; ok && fieldSym.Kind == SymbolField {
						proxy := *fieldSym
						proxy.Type = fieldType
						ref = &proxy
					}
				}
			}
			if anon {
				ref = c.anonFieldDeclared(field)
			}
			switch {
			case punning && ref != nil:
				c.fa.setPunnedFieldLabel(keyPos, ref)
			case punning:
			case ref != nil:
				c.fa.References[keyPos] = ref
			default:
				c.fa.References[keyPos] = &Symbol{
					Name: f.Name,
					Kind: SymbolField,
					Pos:  keyPos,
					Type: fieldType,
				}
			}
		}
	}
	if !unknown {
		c.checkStructPatternNamesAll(n, fields, variant)
	}
}

// checkLiteralPattern requires a literal pattern's type to be the type of
// the value at its position. Literals are monomorphic (`3` is an Int, `"a"` a
// String, `'a'` a Codepoint), so the value's type must equal the literal's:
// `case n { "a" -> ... }` over an Int can never match and is an error. An
// unsolved inference variable at the position is solved to the literal's
// type. text is the literal as the message shows it.
func (c *checker) checkLiteralPattern(text string, line, col int, litTy, expectedTy Type, hint string) {
	if expectedTy == nil {
		return
	}
	actual := resolveTypeVar(expectedTy)
	if tv, ok := actual.(*TypeVar); ok {
		tv.Resolved = litTy
		return
	}
	if TypesEqual(actual, litTy) {
		return
	}
	c.report(TypeError{Line: line, Col: col, Message: c.typef("pattern %s is %s %s, but the value is %s %s",
		text, ArticleFor(litTy.String()), litTy, ArticleFor(actual.String()), actual)}.WithHint(hint))
}

// stringPatternText renders a string literal pattern for a diagnostic.
func stringPatternText(n *ast.StringLit) string {
	if n.Raw {
		return "`" + n.Value + "`"
	}
	return strconv.Quote(n.Value)
}

// checkCaseExhaustiveness verifies that a `case x { ... }` covers every value
// of its scrutinee's type, by the constructor-matrix rules in exhaustive.go:
//
//   - Wildcard (`_`) and bare-identifier patterns cover everything.
//   - An enum is covered when every variant is, and a variant when the
//     payload patterns of the arms naming it cover its payload type, so
//     `Some(Ok(_))` + `Some(Err(_))` + `None` covers `Option<Result<T, E>>`.
//   - A tuple, struct or distinct value is covered component by component:
//     `(Some(_), _)` + `(None, Some(_))` + `(None, None)` covers
//     `(Option<A>, Option<B>)`.
//   - A list is covered by length: `[]` + `[h, ..t]` covers every list.
//   - A literal, string prefix or map pattern never covers
//     its type (Int, String, Codepoint, Map, ...); a catch-all must.
//   - Branches with a `when` guard never count toward coverage.
//
// A subject-less case is checked by checkCaseHasCatchAll.
func (c *checker) checkCaseExhaustiveness(n *ast.Case, scrutineeTy Type) {
	if n == nil {
		return
	}
	var patterns []ast.Node
	for _, branch := range n.Branches {
		if branch.Guard != nil || branch.Pattern == nil {
			continue
		}
		patterns = append(patterns, branch.Pattern)
	}
	c.checkPatternCoverage(n.Line, n.Col, n.Value, "case", patterns, scrutineeTy)
}

// checkPatternCoverage reports a pattern set that does not cover every value
// of t, by checkCaseExhaustiveness's rules. what names the construct in the
// message: "case", or "`else`" for a binding's else arms, whose set is the
// binding's own pattern plus the arms'. Guarded arms are left out of patterns
// by the caller: a guard never counts toward coverage.
func (c *checker) checkPatternCoverage(line, col int, subject ast.Node, what string, patterns []ast.Node, t Type) {
	if t == nil {
		return
	}
	// An `or` pattern covers what its alternatives cover together.
	patterns = expandOrPatterns(patterns)
	// The error spans the construct's head through its subject, `case c`,
	// when the subject ends on the line the construct starts.
	at := func(msg string) TypeError {
		e := TypeError{Line: line, Col: col, Message: msg}
		if what == "case" {
			e.Code = NonExhaustiveCaseCode
		}
		if sp, ok := spanOf(subject); ok && sp.EndLine == line && col > 0 {
			e.EndLine, e.EndCol = sp.EndLine, sp.EndCol
		}
		return e
	}
	if isScalarPrimitive(t) {
		for _, p := range patterns {
			if isUnconstrainedPattern(p) {
				return
			}
		}
		c.report(at(fmt.Sprintf("non-exhaustive %s: add a `_` arm", what)))
		return
	}
	if TypesEqual(t, TypeCodepoint) {
		// Codepoint literal arms cover 128 of its 1,112,064 values, so a
		// set that tests one needs a catch-all as an Int's does.
		literal := false
		for _, p := range patterns {
			if isUnconstrainedPattern(p) {
				return
			}
			if _, ok := ast.WithoutAs(p).(*ast.CodepointLit); ok {
				literal = true
			}
		}
		if literal {
			c.report(at(fmt.Sprintf("non-exhaustive %s: add a `_` arm", what)))
		}
		return
	}
	t = resolveTypeVar(t)
	enumTy, ok := t.(*EnumType)
	if !ok || len(enumTy.Variants) == 0 {
		w, missing := c.uncoveredValue([]Type{t}, patternRows(patterns))
		if !missing {
			return
		}
		if w[0] == "_" {
			c.report(at(fmt.Sprintf("non-exhaustive %s: add a `_` arm", what)))
			return
		}
		c.report(at(fmt.Sprintf(
			"non-exhaustive %s on %s: missing %s",
			what, t, w[0])).WithHint("add an arm for the missing value, or a `_` arm"))
		return
	}
	if c.patternsExhaustiveOver(enumTy, patterns) {
		return
	}
	subs := enumTypeArgSubs(enumTy)
	var missing []string
	for _, v := range enumTy.Variants {
		if !c.variantCovered(v, subs, patterns) {
			missing = append(missing, v.Name)
		}
	}
	if len(missing) == 0 {
		return
	}
	e := at(fmt.Sprintf(
		"non-exhaustive %s on %s: missing %s",
		what, enumTy.Name, strings.Join(missing, ", ")))
	if e.Code != "" {
		e.Args = missing
	}
	c.report(e.WithHint("add an arm for each missing variant, or a `_` arm"))
}

// patternRows makes a one-column pattern matrix, one row per pattern.
func patternRows(patterns []ast.Node) [][]ast.Node {
	rows := make([][]ast.Node, len(patterns))
	for i, p := range patterns {
		rows[i] = []ast.Node{p}
	}
	return rows
}

// checkCaseHasCatchAll requires an unguarded catch-all arm where the checker
// cannot enumerate the cases: a subject-less `case` (its conditions are
// arbitrary Bools) and a `case` over a scalar primitive (Int, String, ...),
// whose literal and prefix patterns never cover the type. A binding pattern
// (`n -> ...`) covers everything as `_` does.
func (c *checker) checkCaseHasCatchAll(n *ast.Case, adHoc bool) {
	for _, branch := range n.Branches {
		if branch.Guard != nil {
			continue
		}
		if adHoc {
			if isAdHocCatchAll(branch.Pattern) {
				return
			}
			continue
		}
		if branch.Pattern != nil && isUnconstrainedPattern(branch.Pattern) {
			return
		}
	}
	c.report(TypeError{Line: n.Line, Col: n.Col, Message: "non-exhaustive case: add a `_` arm"}.coded(NonExhaustiveCaseCode))
}

// isAdHocCatchAll reports whether a subject-less case arm's condition is the
// `_` catch-all.
func isAdHocCatchAll(p ast.Node) bool {
	switch v := p.(type) {
	case *ast.WildcardPattern, *ast.Placeholder:
		return true
	case *ast.Ident:
		return v.Name == "_"
	}
	return false
}

// isScalarPrimitive reports whether t is a primitive whose values no finite
// set of literal patterns covers.
func isScalarPrimitive(t Type) bool {
	switch t {
	case TypeInt, TypeFloat, TypeDecimal, TypeString, TypeByte:
		return true
	}
	return false
}

// patternsExhaustiveOver reports whether the given pattern set covers every
// possible value of type t (see checkCaseExhaustiveness for the rules).
func (c *checker) patternsExhaustiveOver(t Type, patterns []ast.Node) bool {
	_, missing := c.uncoveredValue([]Type{t}, patternRows(patterns))
	return !missing
}

// patternAlwaysMatches reports whether pattern matches every value of type
// t: the coverage rules a `case` applies (uncoveredValue), over the one
// arm. It is the checker's one answer to whether a pattern can fail.
// checkPattern records it for every pattern it checks against a known
// type (FileAnalysis.IrrefutablePatterns), and the rules that ask read
// that record: a binding with no `else` must always match, and one with
// an `else`, an `if` pattern and an `is` pattern must be able to fail.
// bindingFallbackPayload asks it of a payload pattern it takes out of the
// pattern written.
func (c *checker) patternAlwaysMatches(pattern ast.Node, t Type) bool {
	return c.patternsExhaustiveOver(t, []ast.Node{pattern})
}

// recordPattern records what the checker knows of pattern, checked against
// t, where checkPattern does not check it: the type of the value it
// matches (PatternTypes) and whether it matches every value of t
// (IrrefutablePatterns). Nothing is recorded against an unknown type.
func (c *checker) recordPattern(pattern ast.Node, t Type) {
	c.fa.recordPatternType(pattern, t)
	c.recordPatternIrrefutable(pattern, t)
}

// recordPatternIrrefutable records whether pattern, checked, matches every
// value of t (patternAlwaysMatches, IrrefutablePatterns).
func (c *checker) recordPatternIrrefutable(pattern ast.Node, t Type) {
	if t == nil {
		return
	}
	c.fa.recordPatternIrrefutable(pattern, c.patternAlwaysMatches(pattern, t))
}

// patternIrrefutable reads the record checkPattern wrote for pattern
// (patternAlwaysMatches); false for a pattern checked against no known
// type.
func (c *checker) patternIrrefutable(pattern ast.Node) bool {
	always, _ := c.fa.PatternIrrefutable(pattern)
	return always
}

// patternVerdict checks pattern against a value of type t (checkPattern)
// and answers whether it matches every such value, and whether there is
// such a verdict to act on. A pattern with an error of its own has none,
// and neither has one checked against no known type: what it matches is
// not settled until the error is fixed, so the positions that require a
// pattern that can fail (a pattern `if`, a binding with `else`, an `is`
// test) or one that cannot (a binding with no `else`) say nothing more.
func (c *checker) patternVerdict(pattern ast.Node, t Type) (irrefutable, judged bool) {
	mark := len(c.errors)
	c.checkPattern(pattern, t)
	if t == nil || len(c.errors) > mark {
		return false, false
	}
	return c.patternIrrefutable(pattern), true
}

// enumTypeArgSubs builds a TypeParam_ → TypeArg substitution for the enum so
// each variant's DataType is concretized to the use-site instantiation
// (Option<Result<Int, String>>'s Some.DataType = T → Result<Int, String>).
// variantFieldsRecord is a struct-shaped variant's payload: the anonymous
// struct of its fields, with the enum's type arguments substituted (subs,
// from enumTypeArgSubs). `.Rect(r)` binds r to it and `.Rect({w:, h:})`
// matches it, in a `case` arm as in a binding's `else` fallback.
func variantFieldsRecord(v *VariantDef, subs map[*TypeParam_]Type) Type {
	fields := make([]FieldDef, len(v.Fields))
	for i, f := range v.Fields {
		fields[i] = f
		if subs != nil && f.Type != nil {
			fields[i].Type = Substitute(f.Type, subs)
		}
	}
	return &AnonStructType{Fields: fields}
}

func enumTypeArgSubs(enumTy *EnumType) map[*TypeParam_]Type {
	if len(enumTy.TypeParamDefs) == 0 || len(enumTy.TypeArgs) != len(enumTy.TypeParamDefs) {
		return nil
	}
	subs := make(map[*TypeParam_]Type, len(enumTy.TypeParamDefs))
	for i, def := range enumTy.TypeParamDefs {
		subs[def] = enumTy.TypeArgs[i]
	}
	return subs
}

// variantCovered reports whether the patterns naming variant v cover every
// value of it: some pattern names it, and their payload patterns are
// exhaustive over its payload. A struct variant's payload is its fields,
// covered by a pattern that constrains none of them.
func (c *checker) variantCovered(v VariantDef, subs map[*TypeParam_]Type, patterns []ast.Node) bool {
	var sub []ast.Node
	for _, p := range patterns {
		if payload, ok := c.variantPatternPayload(p, v.Name); ok {
			sub = append(sub, payload)
		}
	}
	if len(sub) == 0 {
		return false
	}
	if v.DataType == nil {
		if len(v.Fields) == 0 {
			// Bare variants (no payload type) — any match suffices.
			return true
		}
		for _, p := range sub {
			if isUnconstrainedPattern(p) {
				return true
			}
		}
		return false
	}
	dataType := v.DataType
	if subs != nil {
		dataType = Substitute(dataType, subs)
	}
	return c.patternsExhaustiveOver(dataType, sub)
}

// structPatternNames reports whether the struct pattern n's type name, when
// it writes one, names st, the struct its value has: by the declared name
// (`Point{x:, y:}`, `geo.Point{x:, y:}`, `Box{v:}` over a `Box<Int>`), or through
// the type the name resolves to (an alias). Otherwise it reports the
// mismatch, or the unknown name, at the pattern. A name nothing declares
// (`Invalissert{name:, age:}`) was accepted, and the IR builder declined the
// binding.
func (c *checker) structPatternNames(n *ast.StructPattern, st *StructType) bool {
	if n.TypeName == nil {
		return true
	}
	base := structPatternBaseName(n.TypeName)
	if base == "" || base == st.Name {
		return true
	}
	resolved, ok := c.structPatternType(n)
	if !ok {
		return false
	}
	if rs, isStruct := resolveTypeVar(resolved).(*StructType); isStruct && sameNominalIdentity(rs.Origin, rs.Name, st.Origin, st.Name) {
		return true
	}
	c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf("struct pattern names %s, but the value is a %s", n.TypeName.TypeString(), st)})
	return false
}

// structPatternTypeKnown reports whether the struct pattern n's type name
// resolves, reporting it at the pattern when it does not.
func (c *checker) structPatternTypeKnown(n *ast.StructPattern) bool {
	_, ok := c.structPatternType(n)
	return ok
}

// structPatternType is the type the struct pattern n's type name resolves
// to. A name that does not resolve is reported at the pattern.
func (c *checker) structPatternType(n *ast.StructPattern) (Type, bool) {
	resolved, err := ResolveTypeExpr(n.TypeName, c.reg, c.fnTypeParams, c.fa)
	if err == nil {
		return resolved, true
	}
	if te, isType := err.(TypeError); isType {
		c.report(te)
	} else {
		c.report(TypeError{Line: n.Line, Col: n.Col, Message: fmt.Sprintf("unknown type %q", n.TypeName.TypeString())}.coded(UnknownTypeCode, n.TypeName.TypeString()))
	}
	return nil, false
}

// structPatternBaseName is the declared name a struct pattern's type name
// writes, without a module qualifier or type arguments.
func structPatternBaseName(te ast.TypeExpr) string {
	switch t := te.(type) {
	case *ast.SimpleType:
		return t.Name
	case *ast.GenericType:
		return t.Name
	case *ast.QualifiedType:
		if t.Member != nil {
			return structPatternBaseName(t.Member)
		}
	}
	return ""
}

// checkPatternFieldsUntyped checks the field sub-patterns of a struct
// pattern whose type did not check, so the names they bind are still typed
// (as unknown) and reported once.
func (c *checker) checkPatternFieldsUntyped(n *ast.StructPattern) {
	for _, f := range n.Fields {
		if f.Pattern != nil {
			c.checkPattern(f.Pattern, nil)
		}
	}
}

// variantPatternPayload returns the pattern p matches variant `variant`'s
// payload against, when p names that variant: `.V(x)`'s payload pattern, or a
// struct-variant pattern `.V{a:, b:}`'s fields as an anonymous struct pattern.
func (c *checker) variantPatternPayload(p ast.Node, variant string) (ast.Node, bool) {
	switch v := ast.WithoutAs(p).(type) {
	case *ast.EnumPattern:
		if c.patternHeadVariant(v.Variant) != variant {
			return nil, false
		}
		return payloadOfVariantPattern(v), true
	case *ast.StructPattern:
		if v.TypeName == nil || c.patternHeadVariant(v.TypeName) != variant {
			return nil, false
		}
		fields := *v
		fields.TypeName = nil
		return &fields, true
	case *ast.ListPattern:
		// `.Items[h, ..t]` matches a list-payload variant's list.
		if v.TypeName == nil || c.patternHeadVariant(v.TypeName) != variant {
			return nil, false
		}
		list := *v
		list.TypeName = nil
		return &list, true
	case *ast.MapPattern:
		if v.TypeName == nil || c.patternHeadVariant(v.TypeName) != variant {
			return nil, false
		}
		entries := *v
		entries.TypeName = nil
		return &entries, true
	}
	return nil, false
}

// patternHeadVariant is the declared name of the variant a pattern's head
// names, following an alias an import gave the variant (`import
// shapes.Holder.{Of as O}` makes `O{value:}` name Of): the record
// checkPattern wrote for the head (PatternVariants), and before the
// pattern is checked, as a `case`'s coverage is, the head's reference
// (variantNameOfHead).
func (c *checker) patternHeadVariant(head ast.TypeExpr) string {
	if v, ok := c.fa.PatternVariants[head]; ok {
		return v
	}
	return c.variantNameOfHead(head)
}

// variantNameOfPattern returns the canonical (post-alias) variant name for
// an EnumPattern. Resolves through the file's References map and walks the
// `Resolved` chain so that a `Some as Just` import still classifies a `Just(n)`
// pattern as covering the `Some` variant on `Option`. Falls back to the bare
// AST name when no resolution is recorded.
func (c *checker) variantNameOfPattern(p *ast.EnumPattern) string {
	return c.variantNameOfHead(p.Variant)
}

// variantNameOfHead is variantNameOfPattern for any pattern's head: a
// variant pattern's, or a struct, list or map pattern's type name.
func (c *checker) variantNameOfHead(head ast.TypeExpr) string {
	var pos Pos
	switch v := head.(type) {
	case *ast.SimpleType:
		pos = Pos{Line: v.Line, Col: v.Col}
	case *ast.QualifiedType:
		if inner, ok := v.Member.(*ast.SimpleType); ok {
			pos = Pos{Line: inner.Line, Col: inner.Col}
		}
	}
	if pos.Line > 0 && c.fa != nil {
		if sym, ok := c.fa.References[pos]; ok && sym != nil {
			for sym.Resolved != nil {
				sym = sym.Resolved
			}
			if sym.Kind == SymbolEnumVariant {
				return sym.Name
			}
		}
	}
	return variantNameOf(head)
}

// payloadOfVariantPattern returns the pattern matched against the variant's
// payload value. Bare variants and binding-only payloads are conceptually
// unconstrained — they're modeled as a wildcard so they recurse cleanly.
func payloadOfVariantPattern(p *ast.EnumPattern) ast.Node {
	if p.Binding != "" || p.Payload == nil {
		return &ast.WildcardPattern{Line: p.Line, Col: p.Col}
	}
	return p.Payload
}

// variantNameOf extracts the variant name from a pattern's variant TypeExpr.
// `Some` → "Some"; `Option.Some` / `Shape.Circle` → "Some" / "Circle".
func variantNameOf(te ast.TypeExpr) string {
	switch v := te.(type) {
	case *ast.SimpleType:
		return v.Name
	case *ast.QualifiedType:
		if inner, ok := v.Member.(*ast.SimpleType); ok {
			return inner.Name
		}
	case *ast.DotVariantType:
		return v.Name
	}
	return ""
}

// isUnconstrainedPattern reports whether a pattern node imposes no
// constraint on the value being matched — i.e. whether it would also
// match any other value of the same type. Used recursively to decide
// whether a destructuring payload covers its outer variant.
func isUnconstrainedPattern(p ast.Node) bool {
	switch v := ast.WithoutAs(p).(type) {
	case nil:
		return true
	case *ast.WildcardPattern, *ast.IdentPattern:
		return true
	case *ast.OrPattern:
		for _, alt := range v.Alternatives {
			if isUnconstrainedPattern(alt) {
				return true
			}
		}
		return false
	case *ast.TuplePattern:
		for _, elem := range v.Patterns {
			if !isUnconstrainedPattern(elem) {
				return false
			}
		}
		return true
	case *ast.StructPattern:
		// Anonymous struct destructuring with no per-field literal
		// constraints — typed-shape struct patterns also fall through
		// here; the only thing that constrains is a sub-pattern.
		for _, f := range v.Fields {
			if f.Pattern != nil && !isUnconstrainedPattern(f.Pattern) {
				return false
			}
		}
		return true
	}
	// EnumPattern, literal nodes, ListPattern, VectorPattern, SetPattern,
	// MapPattern — all constrained.
	return false
}

func (c *checker) checkCase(n *ast.Case, expected Type) Type {
	// A checked literal's case reads as a Result's out of habit; its
	// patterns' errors say it is not one.
	prevLit := c.caseLiteral
	c.caseLiteral = nil
	defer func() { c.caseLiteral = prevLit }()
	var scrutineeTy Type
	if n.Value != nil {
		scrutineeTy = c.checkNode(n.Value)
		if lit, isLit := ungroupExpr(n.Value).(*ast.TaggedString); isLit && c.fa.CheckedLiterals[lit] {
			c.caseLiteral = lit
		}
	} else {
		// A subject-less case written as a value, not the right side of a
		// pipe (which checkPipe checks with the piped type): its arms are
		// conditions.
		c.checkCaseHasCatchAll(n, true)
		for _, branch := range n.Branches {
			if branch.Pattern != nil && !isAdHocCatchAll(branch.Pattern) {
				c.checkCondition(branch.Pattern, "case condition")
			}
		}
	}
	return c.checkCaseWithScrutineeType(n, scrutineeTy, expected)
}

// checkCondition checks cond, a subject-less case arm's condition or a
// `when` guard, as a Bool. what names it in the message.
func (c *checker) checkCondition(cond ast.Node, what string) {
	ty := c.checkNodeExpecting(cond, TypeBool)
	if ty != nil && !TypesEqual(ty, TypeBool) && !isInfallibleLike(ty) {
		c.addErrorAt(cond, c.typef("%s must be Bool, got %s", what, ty))
	}
}

func (c *checker) checkCaseWithScrutineeType(n *ast.Case, scrutineeTy Type, expected Type) Type {
	c.checkCaseExhaustiveness(n, scrutineeTy)

	var resultTy Type
	// The arms' values and types, for narrowLiteralJoin once a join
	// widened them.
	var armNodes []ast.Node
	var armTys []Type
	widened := false
	// An arm runs where its pattern matched, or in a case with no subject
	// its condition is true, and no earlier arm's did, which narrows what
	// they prove (armFacts).
	var earlier []subtypeFact
	for _, branch := range n.Branches {
		bodyTy := c.checkArm(n.Value, scrutineeTy, branch, &earlier, earlierArmsExpected(expected, resultTy, branch.Body))
		if bodyTy == nil {
			continue
		}
		armNodes, armTys = append(armNodes, branch.Body), append(armTys, bodyTy)
		if resultTy == nil || isInfallibleLike(resultTy) {
			// A diverging arm (`return`, `todo`) says nothing about the
			// case's type, so the first arm that produces a value does.
			resultTy = bodyTy
			continue
		}
		if isInfallibleLike(bodyTy) {
			continue
		}
		// A branch whose body type is a bare TypeParam_ (e.g. binding from a
		// pattern against an underconstrained scrutinee type) is compatible
		// with any concrete type the other branches produce — pick the more
		// informative result.
		if _, ok := resultTy.(*TypeParam_); ok {
			resultTy = bodyTy
			continue
		}
		if _, ok := bodyTy.(*TypeParam_); ok {
			continue
		}
		// Try unify first so fresh TypeVars bind across sibling branches
		// (e.g. `Some(v) -> Some(v)` typed as `Option<?α>` resolves α from a
		// sibling's `Option<Int>`). Fall back to TypesEqual's leniency around
		// unparameterized struct/enum names.
		if err := c.unify(resultTy, bodyTy, nil); err != nil {
			if joined := c.branchesJoin(expected, resultTy, bodyTy); joined != nil {
				resultTy = joined
				widened = true
				continue
			}
			if !TypesEqual(resultTy, bodyTy) {
				// An earlier arm's `Ok(v)` leaves the error type open
				// (`Result<Tx, ?4>`); the case's expected type closes it, so
				// the message names the type the author declared.
				if expected != nil && containsTypeVar(resultTy) {
					_ = c.unify(expected, resultTy, nil)
				}
				e := errAt(valueExpr(branch.Body), c.typef(
					"case branch type mismatch: expected %s, got %s", resultTy, bodyTy)).WithHint(c.wholeResultHint(resultTy, bodyTy, valueExpr(branch.Body))).WithHint(c.typedLiteralHint(resultTy, bodyTy, valueExpr(branch.Body))).WithHint(numberLiteralHint(resultTy, bodyTy, valueExpr(branch.Body))).WithHint(c.mismatchHint(resultTy, bodyTy)).WithHint(c.branchJoinHint(resultTy, bodyTy))
				if expected == nil && len(e.Hints) == 0 {
					e = c.valueAnnotationHelp(e, n, resultTy, bodyTy, sameSpelling)
				}
				c.report(e)
			}
			continue
		}
		resultTy = branchJoin(resultTy, bodyTy)
	}
	if widened {
		// A literal arm beside a std numeric subtype it satisfies is that
		// subtype, whichever arm comes first.
		resultTy = c.narrowLiteralJoin(resultTy, armNodes, armTys)
	}
	if resultTy != nil && !isInfallibleLike(resultTy) {
		for _, branch := range n.Branches {
			c.settleTodo(branch.Body, resultTy)
		}
	}
	if len(n.Branches) == 0 {
		// `case e {}` over a type with no values: no arm runs and no value
		// is produced, so it is the bottom type, as `todo` is.
		resultTy = TypeInfallible
	}
	c.registerControlFlowHover(n.Line, n.Col, "case", scrutineeTy, resultTy, scrutineeTy != nil, false)
	return resultTy
}

// checkArm checks arm, an arm of a `case` over subject or of the `else` of
// a binding of subject, whose value has the type subjectTy, and answers its
// body's type, checked against expected. The arm's pattern is checked
// against subjectTy; its guard and body run where the pattern matched and
// no earlier unguarded arm's did, which narrows what that proves
// (armFacts) and, for a pattern that matches one `embeds` variant, the
// subject's name to the embedded type (narrowingFor); and the body runs
// where the guard is true as well.
func (c *checker) checkArm(subject ast.Node, subjectTy Type, arm ast.CaseBranch, earlier *[]subtypeFact, expected Type) (bodyTy Type) {
	if arm.Pattern != nil && subjectTy != nil {
		c.checkPattern(arm.Pattern, subjectTy)
		c.notePatternBindings(patternSites(arm.Pattern), subject)
	}
	facts := c.armFacts(subject, subjectTy, arm, earlier)
	narrowSym, narrowTy := c.narrowingFor(subject, subjectTy, arm.Pattern)
	c.withNarrowing(narrowSym, narrowTy, func() {
		restore := c.narrowSubtypes(facts)
		defer restore()
		if arm.Guard != nil {
			c.checkCondition(arm.Guard, "`when` guard")
		}
		c.withCondition(arm.Guard, true, func() {
			bodyTy = c.checkNodeExpecting(arm.Body, expected)
		})
	})
	return bodyTy
}

// armFacts answers what holds of bindings in branch, an arm of a `case`
// over subject or of the `else` of a binding of subject, where its guard
// and body run: what the arm proves where its pattern matched (armProves),
// with what the arms before it prove by not having (earlier). It then adds
// to earlier what this arm proves where it did not match, unless it has a
// guard: a guard that fails lets a later arm run where this one's pattern
// matched or its condition was true, so a guarded arm proves nothing there.
// A name `as` binds for the arm's whole pattern is the subject's value, so
// it takes what the earlier arms prove of the subject, with what its own
// pattern does (checkAsPattern).
func (c *checker) armFacts(subject ast.Node, scrutineeTy Type, branch ast.CaseBranch, earlier *[]subtypeFact) []subtypeFact {
	if as, ok := branch.Pattern.(*ast.AsPattern); ok && subject != nil {
		c.bindFacts(c.fa.Definitions[Pos{Line: as.NameLine, Col: as.NameCol}], *earlier)
	}
	facts := mergeSubtypeFacts(*earlier, c.armProves(subject, scrutineeTy, branch.Pattern, true))
	if branch.Guard == nil {
		*earlier = mergeSubtypeFacts(*earlier, c.armProves(subject, scrutineeTy, branch.Pattern, false))
	}
	return facts
}

// armProves answers what an arm proves of bindings where its pattern
// matched or its condition was true (truth), and where not: in a case with
// no subject, what its condition does (condFacts); in an arm over a
// subject that is a parameter or local binding read by name, what its
// pattern does of that binding (patternFacts). A subject of any other
// form, a piped one among them, is narrowed by nothing.
func (c *checker) armProves(subject ast.Node, scrutineeTy Type, pattern ast.Node, truth bool) []subtypeFact {
	switch {
	case pattern == nil:
	case subject != nil:
		return c.patternFacts(c.narrowableBinding(subject), pattern, truth)
	case scrutineeTy == nil:
		return c.condFacts(pattern, truth)
	}
	return nil
}

// settleTodo records ty as the type expected of a `todo`, or of any other
// expression of type Infallible (a call to a function that never returns),
// that is the value of body, once the position decided that type after
// checking body: an arm of an `if` or `case` whose type its other arms
// decided, or an operand whose type the operator decided (`!todo` and `todo
// and x` are Bool, `x == todo` is x's type, `1 + todo` is the type the `+`
// takes on its right, `if todo` is Bool). body was checked with nothing to
// fit, so it is Infallible; the IR builder reads this record to give the
// value the position's kind. An expression already checked against a type
// keeps it.
func (c *checker) settleTodo(body ast.Node, ty Type) {
	if ty == nil || isInfallibleLike(ty) {
		return
	}
	switch n := c.fa.AsTodo(body).(type) {
	case *ast.Todo, *ast.Unreachable:
		if _, known := c.fa.ExpectedTypes[n]; !known {
			c.fa.recordExpectedType(n, ty)
			if body != n {
				// The bare `todo` the tree holds (checkNodeExpecting).
				c.fa.recordExpectedType(body, ty)
			}
		}
	case *ast.Call:
		if _, known := c.fa.ExpectedTypes[n]; !known && isInfallibleLike(c.fa.ExprTypes[n]) {
			c.fa.recordExpectedType(n, ty)
		}
	case *ast.GroupedExpr:
		c.settleRegion(n, ty)
		c.settleTodo(n.Expr, ty)
	case *ast.ExprStmt:
		c.settleTodo(n.Expr, ty)
	case *ast.Block:
		c.settleRegion(n, ty)
		if len(n.Stmts) > 0 {
			c.settleTodo(n.Stmts[len(n.Stmts)-1], ty)
		}
	case *ast.If:
		c.settleRegion(n, ty)
		c.settleTodo(n.Then, ty)
		if n.Else != nil {
			c.settleTodo(n.Else, ty)
		}
	case *ast.Case:
		c.settleRegion(n, ty)
		for _, branch := range n.Branches {
			c.settleTodo(branch.Body, ty)
		}
	}
}

// settleRegion records ty as the type expected of n, a block, group, `if`
// or `case` whose value settleTodo settles, when n is of type Infallible
// (every branch leaves) and nothing recorded an expected type for it: the
// region's value is used at ty, as its branches' are.
func (c *checker) settleRegion(n ast.Node, ty Type) {
	if _, known := c.fa.ExpectedTypes[n]; !known && isInfallibleLike(c.fa.ExprTypes[n]) {
		c.fa.recordExpectedType(n, ty)
	}
}

// instantiateUnboundCalleeParams replaces each type parameter in t that is
// not one of `keep` (the caller's own type params, matched by declaration,
// not by name) with a fresh TypeVar, one per parameter: `Pair<T, T>` becomes
// `Pair<?1, ?1>`. Used at generic-call sites: callee TypeParam_s left unbound
// after argument-driven unification become holes that downstream context can
// resolve. A callee's `T` and the caller's own `T` are different parameters,
// so only the caller's survives.
func instantiateUnboundCalleeParams(t Type, keep map[string]*TypeParam_, c *checker) Type {
	if t == nil {
		return nil
	}
	fresh := map[*TypeParam_]Type{}
	for _, tp := range collectOrderedTypeParams(&FuncType{Return: t}) {
		if existing, ok := keep[tp.Name_]; ok && existing == tp {
			continue
		}
		fresh[tp] = c.freshTypeVar()
	}
	return Substitute(t, fresh)
}

// openCalleeParams is instantiateUnboundCalleeParams recording the variable
// it opens each callee parameter to in opened, and reusing one already there,
// so the call's parameters and result can name the same variable.
func (c *checker) openCalleeParams(t Type, opened map[*TypeParam_]Type) Type {
	if t == nil {
		return nil
	}
	for _, tp := range collectOrderedTypeParams(&FuncType{Return: t}) {
		if existing, ok := c.fnTypeParams[tp.Name_]; ok && existing == tp {
			continue
		}
		if _, ok := opened[tp]; !ok {
			opened[tp] = c.freshTypeVar()
		}
	}
	return Substitute(t, opened)
}

// openLeakedParams opens a type parameter of a generic construction, a
// called function's or a struct literal's, that nothing solved and that
// unification wrote into a value's own inference variable. values pairs
// each parameter or field type with the type of the value given for it.
// `Option.flatten(None)` checks None, an `Option<?a>`, against
// `Option<Option<T>>`: unify binds ?a to `Option<T>` and T to nothing, so the
// argument's type holds the callee's T, a type parameter of another
// declaration, and the call's instantiation names it and is not recorded.
// `B{v: None}` for `struct B<T>` with `v: Option<List<T>>` binds None's ?a to
// `List<T>` the same way, whatever type the literal is expected to have.
// Each such parameter becomes a variable (the one the result was opened to,
// when it was), entered in subs and written in place of the parameter
// inside the values' variables. The call is then recorded at that
// variable, as `Option.none?(None)` is at its unsolved T, and
// checkUndeterminedTypeArgs judges it as any unsolved type argument; the
// literal's type holds the variable, which the type it is expected to have
// solves.
func (c *checker) openLeakedParams(params []*TypeParam_, subs map[*TypeParam_]Type, values [][2]Type, opened map[*TypeParam_]Type) {
	leaked := map[*TypeParam_]Type{}
	for _, tp := range params {
		if _, solved := subs[tp]; solved {
			continue
		}
		if existing, ok := c.fnTypeParams[tp.Name_]; ok && existing == tp {
			continue
		}
		for _, pa := range values {
			if varsHoldTypeParam(pa[1], tp) {
				v, ok := opened[tp]
				if !ok {
					v = c.freshTypeVar()
					opened[tp] = v
				}
				leaked[tp] = v
				break
			}
		}
	}
	if len(leaked) == 0 {
		return
	}
	for tp, v := range leaked {
		subs[tp] = v
	}
	seen := map[*TypeVar]bool{}
	for _, pa := range values {
		rewriteLeakedParams(pa[1], leaked, seen)
	}
}

// varsHoldTypeParam reports whether tp is reachable in t through a solved
// inference variable.
func varsHoldTypeParam(t Type, tp *TypeParam_) bool {
	return typeHolds(t, func(p Type) bool {
		v, ok := p.(*TypeVar)
		return ok && v.Resolved != nil && mentionsTypeParamDeep(v.Resolved, tp)
	})
}

// mentionsTypeParamDeep is mentionsTypeParam following solved variables.
func mentionsTypeParamDeep(t Type, tp *TypeParam_) bool {
	return typeHolds(t, func(p Type) bool { return p == Type(tp) })
}

// rewriteLeakedParams substitutes leaked into the solution of every solved
// inference variable reachable in t.
func rewriteLeakedParams(t Type, leaked map[*TypeParam_]Type, seen map[*TypeVar]bool) {
	walkType(t, func(p Type) bool {
		if v, ok := p.(*TypeVar); ok {
			if v.Resolved == nil || seen[v] {
				return false
			}
			seen[v] = true
			v.Resolved = Substitute(v.Resolved, leaked)
		}
		return true
	})
}

// openUnsolvedCalleeParams replaces each unbounded type parameter in t that
// is not the enclosing function's own with an inference variable, reusing the
// one open already holds for it.
func (c *checker) openUnsolvedCalleeParams(t Type, open map[*TypeParam_]Type) Type {
	if t == nil || !c.containsForeignTypeParam(t) {
		return t
	}
	for _, tp := range collectOrderedTypeParams(&FuncType{Return: t}) {
		if _, ok := open[tp]; ok || len(tp.Bounds) > 0 {
			continue
		}
		if existing, ok := c.fnTypeParams[tp.Name_]; ok && existing == tp {
			continue
		}
		open[tp] = c.freshTypeVar()
	}
	return Substitute(t, open)
}

func containsProtectedTypeParam(t Type, protected map[string]*TypeParam_) bool {
	if len(protected) == 0 {
		return false
	}
	return typeHoldsOutsideVars(t, func(p Type) bool {
		switch tt := p.(type) {
		case *TypeParam_:
			return protected[tt.Name_] == tt
		case *DistinctType:
			// A distinct type with no parameters of its own may wrap a
			// type written with the function's.
			return len(tt.TypeParamDefs) == 0 && containsProtectedTypeParam(tt.Inner, protected)
		}
		return false
	})
}

// collectTypeParamsByName walks a FuncType and returns a name → TypeParam_
// map of every TypeParam_ the signature declares — used to make those
// TypeParam_s available when resolving annotations inside the function body
// (e.g. on lambda params) and to resolve a `T.member` qualifier.
//
// The params and the return are the usual sources. The WHERE BOUNDS are a
// third, and omitting them was a soundness hole rather than a nicety: a
// parameter mentioned in neither a param nor the return is still declared and
// still dispatchable, so `fn f<T>() -> String where T: Machine { T.nope() }`
// found no `T` to resolve against, both validators returned "not a type
// parameter", `nomi check` said ok and the program died on
// `unknown builtin 'T.nope'`, while the same function with
// `T` in a parameter position was rejected at compile time. The bound's
// `Param` pointer is the same declaration the rest of the map carries.
func collectTypeParamsByName(ft *FuncType) map[string]*TypeParam_ {
	out := map[string]*TypeParam_{}
	var visit func(Type) bool
	visit = func(t Type) bool {
		switch tt := t.(type) {
		case *TypeVar:
			// The signature as it is written: a solved variable is not
			// looked through.
			return false
		case *TypeParam_:
			if _, exists := out[tt.Name_]; !exists {
				out[tt.Name_] = tt
			}
		case *DistinctType:
			// A generic distinct type's Inner is written in its own
			// parameters, which its TypeArgs bind (`Labeled<String>`
			// holds `(Int, L)`): they are not the signature's.
			if len(tt.TypeParamDefs) == 0 || len(tt.TypeArgs) == 0 {
				walkType(tt.Inner, visit)
			}
		}
		return true
	}
	for _, p := range ft.Params {
		walkType(p, visit)
	}
	walkType(ft.Return, visit)
	for _, wb := range ft.WhereBounds {
		if wb.Param != nil {
			walkType(wb.Param, visit)
		}
		// A parameter only a bound's arguments name (`T` of `where I:
		// Iter<T>`) is the signature's too, the same pointer the bound
		// holds.
		for _, b := range wb.Bounds {
			if b != nil {
				walkType(b, visit)
			}
		}
	}
	if len(out) == 0 {
		return nil
	}
	return out
}

// declaredTypeParamsByName is collectTypeParamsByName plus the names the
// DECLARATION writes that the signature never mentions — `fn f<T>() -> String`,
// where `T` appears in no parameter, no return and no `where` clause, so
// nothing ever minted a TypeParam_ for it.
//
// Such a parameter is unusable except through a turbofish, and it was the
// third shape of one soundness hole: `fn f<T>() -> String { T.nope() }` passed
// `nomi check` and died on `unknown builtin 'T.nope'`, because
// both `T.member` validators start by asking whether the qualifier is a type
// parameter in scope and the answer was no. The minted parameter is
// unbounded, which is exactly what the declaration says, and the qualifier
// then gets the has-no-interface-bound diagnostic the referenced shapes get.
func declaredTypeParamsByName(ft *FuncType, declared []ast.TypeParam) map[string]*TypeParam_ {
	out := collectTypeParamsByName(ft)
	for _, tp := range declared {
		if tp.Name == "" {
			continue
		}
		if _, exists := out[tp.Name]; exists {
			continue
		}
		if out == nil {
			out = map[string]*TypeParam_{}
		}
		out[tp.Name] = &TypeParam_{Name_: tp.Name}
	}
	return out
}

// collectOrderedTypeParams returns the function's type parameters in
// first-appearance order across the signature (each parameter type left to
// right, then the return type). This equals declaration order for every
// signature whose params appear in the same order they're declared — the
// common case, including return-only params like `new<T>(): Channel<T>`. The
// only divergence is exotic out-of-order declarations (`fn f<B, A>(x: A) -> B`),
// which turbofish would bind by appearance rather than declaration. Used to map
// turbofish type args onto the callee's type params.
func collectOrderedTypeParams(ft *FuncType) []*TypeParam_ {
	var out []*TypeParam_
	var visit func(Type) bool
	visit = func(t Type) bool {
		switch tt := t.(type) {
		case *TypeVar:
			// The signature as it is written: a solved variable is not
			// looked through.
			return false
		case *TypeParam_:
			if !slices.Contains(out, tt) {
				out = append(out, tt)
			}
		case *DistinctType:
			// A generic distinct type's Inner is written in its own
			// parameters, which its TypeArgs bind.
			if len(tt.TypeParamDefs) == 0 {
				walkType(tt.Inner, visit)
			}
		}
		return true
	}
	for _, p := range ft.Params {
		walkType(p, visit)
	}
	walkType(ft.Return, visit)
	return out
}

// widenForDefault widens narrow singleton primitives to their enclosing enum
// when used as a default value seeding a type parameter. Specifically,
// `True`/`False` widen to `Bool` — a default of `False` for an accumulator
// means "starts at False," not "must always be False," so the body is
// allowed to assign True via `break True` or the fall-through path.
func widenForDefault(t Type) Type {
	if t == TypeTrue || t == TypeFalse {
		return TypeBool
	}
	return t
}

// canPinFromDefault reports whether the default's inferred type is
// "concrete enough" to pin a caller's TypeParam_. Concrete here means no
// `Unit` placeholder and no foreign `TypeParam_` lurking inside — both
// signal that the default is shape-only (`[]` → `List<Unit>`, `None` →
// `Option<T>`) and the body's references will determine the real type. The
// enclosing function's own parameters are answers, not holes: `fn acc = t, _ ->`
// with `t: Box<T>` inside `fn wrap<T>` pins the accumulator at `Box<T>`.
//
// Examples:
//   - `5` → Int — concrete, pin.
//   - `(0, 1)` → (Int, Int) — concrete, pin (loop tuple state).
//   - `t` → Box<T>, T the enclosing function's — pin.
//   - `[]` → List<Unit> — Unit placeholder, don't pin.
//   - `None` → Option<T>, T Option's own — foreign TypeParam_ inside, don't pin.
//   - `(0, [])` → (Int, List<Unit>) — Unit inside, don't pin.
func (c *checker) canPinFromDefault(t Type) bool {
	if t == nil {
		return false
	}
	if c.containsForeignTypeParam(t) {
		return false
	}
	return !containsUnit(t)
}

// containsUnit walks t looking for `Unit` as a leaf — which the checker uses
// as a placeholder when an element type is unknown (empty list, empty map).
func containsUnit(t Type) bool {
	return typeHoldsOutsideVars(t, func(p Type) bool { return p == Type(TypeUnit) })
}

// checkLambda checks a lambda no function type is expected for. With
// undetermined set, an unannotated parameter with no default is an error:
// nothing gives it a type.
func (c *checker) checkLambda(n *ast.Lambda, undeterminedErr bool) Type {
	undetermined := false
	// `try` and `return` inside a lambda unwind to the lambda boundary,
	// not the enclosing fn. Nomi has no non-local returns.
	defer c.enterFunctionBoundary()()

	params := make([]Type, len(n.Params))
	for i, p := range n.Params {
		if p.Destructure != nil {
			// Destructuring lambda param with no contextual type: derive from
			// the annotation or self-typing head, reject refutable patterns,
			// then type the inner bindings. (When the lambda's type IS driven
			// by context, checkLambdaExpecting handles it instead.)
			ty, err := paramPatternType(p, c.reg, c.fnTypeParams, c.fa)
			if err != nil {
				if te, ok := err.(TypeError); ok {
					c.errors = append(c.errors, te)
				}
				c.checkPattern(p.Destructure, nil)
				continue
			}
			params[i] = ty
			c.checkParamPatternRefutable(p.Destructure, ty, c.addError)
			c.checkPattern(p.Destructure, ty)
			c.checkParamDefault(p, ty, nil)
			continue
		}
		if p.TypeAnnotation != nil {
			resolved, err := resolveParamType(p, c.fa, c.reg, c.fnTypeParams, false)
			if err == nil {
				params[i] = resolved
				// Attach type to param symbol.
				attachParamType(c.fa, p.Name, p.Line, p.Col, resolved)
				c.checkParamDefault(p, resolved, nil)
			} else if te, ok := err.(TypeError); ok {
				// An annotation naming no type is an error, not a
				// parameter of unknown type that takes any argument.
				c.errors = append(c.errors, te)
			}
		} else if p.Default != nil {
			// No annotation — infer the param's type from the default value,
			// but only when the default's shape is "concrete enough" — see
			// canPinFromDefault. Defaults like `[]` and `None` carry placeholder
			// types (List<Unit>, Option<TypeParam_>) and would over-narrow the
			// param; defaults like `5`, `(0, 1)`, `False` are fine.
			if defTy := c.checkParamDefaultValue(p); c.canPinFromDefault(defTy) {
				defTy = widenForDefault(defTy)
				params[i] = defTy
				attachParamType(c.fa, p.Name, p.Line, p.Col, defTy)
			}
		} else if seeded := c.litLambdaParam(n, i); seeded != nil {
			// Another element of the collection literal this lambda is in
			// types the parameter at this place (lit_lambda_params.go).
			params[i] = seeded
			attachParamType(c.fa, p.Name, p.Line, p.Col, seeded)
		} else if undeterminedErr {
			// No annotation, no default, and no function type expected
			// here: nothing determines the parameter's type, so neither its
			// uses nor the lambda's own type can be checked. A later use of
			// the lambda (`case Some(fn x -> ...) { Some(h) -> f(h) }`) does
			// not fix it; the checker has no variable for it to solve.
			hint := fmt.Sprintf("annotate the parameter with its type, as in `fn %s: T -> ...`; a later use of the lambda does not give it one", p.Name)
			if _, inLit := c.litLambdaParams[n]; inLit {
				// In a collection literal, one element's annotation types
				// the parameter at the same place in every other element.
				hint = fmt.Sprintf("annotate the parameter with its type, as in `fn %s: T -> ...`, in this element or another one: the parameter at the same place in every element takes it", p.Name)
			}
			c.report(TypeError{Line: p.Line, Col: p.Col,
				Message: fmt.Sprintf("cannot infer type for parameter %s", p.Name)}.WithHint(hint))
			undetermined = true
		}
	}

	errsBefore := len(c.errors)
	bodyTy := c.checkLambdaBody(n, nil, nil)
	if bodyTy == nil {
		if len(c.errors) > errsBefore {
			// The body has no type because it has an error: the lambda's
			// type is unknown too, not a Unit-returning function, which
			// would draw a second, follow-on mismatch.
			return nil
		}
		bodyTy = TypeUnit
	}

	if undetermined {
		// Reported at the parameter. The result, computed from a parameter
		// of no type, is unknown too, so a use of the lambda draws no
		// follow-on mismatch over it.
		bodyTy = nil
		if _, inLit := c.litLambdaParams[n]; inLit {
			// In a collection literal the lambda itself is unknown, so the
			// element joins with no `(?) -> Unit` against its typed siblings.
			return nil
		}
	}
	return &FuncType{Params: params, Return: bodyTy, DefaultCount: lambdaDefaultCount(n.Params)}
}

// checkParamDefault checks a parameter's default value against the
// parameter's type, which an annotation or the expected callback type fixed
// before the default was looked at. Checking it is what records the
// default's references (`c: Count = Count.zero` names an owner-level `once`),
// and what rejects a default of the wrong type, which would otherwise reach
// the body as a value of a type its parameter does not have.
// checkExternFunc checks a `host fn`, which has no body:
// each parameter's default is checked against the parameter's type, as a
// `fn`'s is, and a project's records whether its signature crosses as JSON
// (recordHostJSONForm).
func (c *checker) checkExternFunc(n *ast.ExternFunc) {
	sym := c.fa.Definitions[Pos{Line: n.Line, Col: n.Col}]
	if sym == nil {
		sym = c.fa.ModuleScope.Lookup(n.Name)
	}
	if sym == nil {
		return
	}
	ft, ok := sym.Type.(*FuncType)
	if !ok || len(ft.Params) != len(n.Params) {
		return
	}
	prevTP := c.fnTypeParams
	c.fnTypeParams = declaredTypeParamsByName(ft, n.TypeParams)
	defer func() { c.fnTypeParams = prevTP }()
	for i, p := range n.Params {
		c.checkParamDefault(p, ft.Params[i], func(t Type) {
			ft.Params[i] = t
			attachParamType(c.fa, p.Name, p.Line, p.Col, t)
		})
	}
	c.recordHostJSONForm(n, ft)
}

// checkParamDefaults checks the defaults of a function's parameters, whose
// types are ft.Params, index-aligned with params: a `fn`'s and an interface
// default's alike. The front end binds the parameters so that each default
// sees the parameters before it.
func (c *checker) checkParamDefaults(params []ast.Param, ft *FuncType) {
	if len(ft.Params) != len(params) {
		return
	}
	for i, p := range params {
		c.checkParamDefault(p, ft.Params[i], func(t Type) {
			ft.Params[i] = t
			attachParamType(c.fa, p.Name, p.Line, p.Col, t)
		})
	}
}

// checkParamDefaultValue checks a parameter's default with no expected type.
func (c *checker) checkParamDefaultValue(p ast.Param) Type {
	return c.checkExitless(paramDefaultExitless(p), func() Type {
		return c.checkNode(p.Default)
	})
}

// A parameter written with no type takes its default's (default_type.go):
// its default is checked with no expected type, and set gives a nested
// function's parameter, which the inference phase does not see, its type.
func (c *checker) checkParamDefault(p ast.Param, declared Type, set func(Type)) {
	if p.Default == nil || declared == nil {
		return
	}
	if p.TypeAnnotation == nil && p.Destructure == nil && !p.TypeOnly && set != nil {
		c.checkInferredDefault(paramDefaultExitless(p), "parameter", p.Name, p.Default, declared, p.Line, p.Col, set)
		return
	}
	defTy := c.checkExitless(paramDefaultExitless(p), func() Type {
		return c.checkNodeExpecting(p.Default, declared)
	})
	if defTy == nil || c.argMatchesParam(defTy, declared, c.site(p.Line, p.Col, RecordingKindInterfaceTypedParam)) {
		return
	}
	c.addError(p.Line, p.Col, c.typef(
		"default value for %s is %s, expected %s", paramLabel(p), defTy, declared))
}

// lambdaDefaultCount returns the total number of params with a default
// value across `params`. Lambdas, like fns, can carry defaults on any
// param (spec §7 *Default Arguments*) — the count drives the call-site
// arg-count check.
func lambdaDefaultCount(params []ast.Param) int {
	n := 0
	for _, p := range params {
		if p.Default != nil {
			n++
		}
	}
	return n
}

// lambdaTakesNoParamsError is the error on a lambda of no parameters where
// expected takes some: `fn -> r` as a `(Request) -> Response`. Its help
// writes the lambda with a `_` for each parameter.
func (c *checker) lambdaTakesNoParamsError(n *ast.Lambda, expected *FuncType) TypeError {
	count := len(expected.Params)
	noun := "parameters"
	if count == 1 {
		noun = "parameter"
	}
	e := errAt(n, c.typef("this lambda takes no parameters, but a %s takes %d %s", expected, count, noun))
	e.Hints = []string{fmt.Sprintf("take the %s and ignore %s: `fn %s -> ...`",
		noun, map[bool]string{true: "it", false: "them"}[count == 1], strings.TrimSuffix(strings.Repeat("_, ", count), ", "))}
	return e
}

// checkLambdaExpecting checks a lambda against an expected FuncType,
// inferring parameter types for unannotated params from the expected type.
func (c *checker) checkLambdaExpecting(n *ast.Lambda, expected *FuncType) Type {
	// Same boundary push as checkLambda — `try` inside the body unwinds
	// to this lambda, not the enclosing fn.
	defer c.enterFunctionBoundary()()
	if expected.Return != nil && isUnitLike(resolveTypeVar(expected.Return)) {
		if c.unitCallbacks == nil {
			c.unitCallbacks = map[*ast.Lambda]bool{}
		}
		c.unitCallbacks[n] = true
	}

	// A lambda of no parameters where the expected function type takes some.
	// The one place that fits is a stateless `Iter.loop(fn -> …)`, whose
	// state is Unit, so every `break` and the body's result are Unit
	// (§13 *`loop`*). Anywhere else a function type's parameters pair
	// with the function's (§5 *Assignability*), so the lambda is refused at
	// its `fn`, with help to write a `_` for each parameter it ignores. The
	// body is still checked against expected.Return, for its own errors.
	if len(n.Params) == 0 && len(expected.Params) > 0 {
		subs := map[*TypeParam_]Type{}
		var stateVars []*TypeVar
		_, stateIsParam := expected.Params[0].(*TypeParam_)
		stateless := c.statelessLoops[n] && len(expected.Params) == 1 && stateIsParam && expected.Params[0] == expected.Return
		if !stateless {
			c.report(c.lambdaTakesNoParamsError(n, expected))
		}
		for _, p := range expected.Params {
			tp, ok := p.(*TypeParam_)
			if !ok {
				continue
			}
			if stateless {
				subs[tp] = TypeUnit
				continue
			}
			v := c.freshTypeVar()
			subs[tp] = v
			stateVars = append(stateVars, v)
		}
		expectedReturn := Substitute(expected.Return, subs)
		if expected.Return != nil {
			prev, prevStateless := c.iterBreakTy, c.iterStateless
			c.iterBreakTy, c.iterStateless = expectedReturn, stateless
			defer func() { c.iterBreakTy, c.iterStateless = prev, prevStateless }()
		}
		errsBefore := len(c.errors)
		bodyTy := c.checkLambdaBody(n, expectedReturn, lambdaTailExpected(expectedReturn))
		if bodyTy == nil {
			if len(c.errors) > errsBefore {
				return nil // unknown, as checkLambda answers
			}
			bodyTy = TypeUnit
		}
		if stateless && !isUnitLike(bodyTy) && !isInfallibleLike(bodyTy) {
			// The body's result is the next state, which is Unit. Reported
			// here, at the tail, rather than as the call's argument mismatch.
			c.report(errAt(valueExpr(n.Body), c.typef(
				"a stateless `Iter.loop` has state Unit, so its callback cannot end in %s", bodyTy)).WithHint(statelessLoopHint))
			bodyTy = TypeUnit
		}
		// A state var nothing pinned defaults to Unit.
		for _, v := range stateVars {
			if resolveTypeVar(v) == v {
				v.Resolved = TypeUnit
			}
		}
		params := make([]Type, len(expected.Params))
		for i, p := range expected.Params {
			tp, isTP := p.(*TypeParam_)
			if !isTP {
				params[i] = p
				continue
			}
			params[i] = resolveTypeVar(subs[tp])
		}
		closeLambdaResultVars(expectedReturn, bodyTy)
		if !stateless {
			return nil // refused above: unknown, so the call reports nothing more
		}
		return &FuncType{Params: params, Return: bodyTy, DefaultCount: lambdaDefaultCount(n.Params)}
	}

	// Determine effective param count: exclude trailing default params
	// that exceed the expected arity (e.g. { n = 5 -> ... } matching () -> Unit).
	effectiveCount := len(n.Params)
	if len(n.Params) > len(expected.Params) {
		for i := len(n.Params) - 1; i >= len(expected.Params); i-- {
			if n.Params[i].Default != nil {
				effectiveCount--
			} else {
				break
			}
		}
	}

	params := make([]Type, effectiveCount)
	// open holds the inference variable standing for each unsolved callee
	// type parameter, one per parameter for the whole lambda, so `fn a, b ->`
	// against `(U, U) -> U` gives both parameters and the result one variable.
	open := map[*TypeParam_]Type{}
	for i := 0; i < effectiveCount; i++ {
		p := n.Params[i]
		// defaultChecked is set where the default was already checked to pin
		// a type parameter, so it is not checked (and reported) twice.
		defaultChecked := false
		if p.TypeAnnotation != nil {
			// Explicit annotation — resolve with the enclosing function's
			// type-param map so references like `T` inside lambda annotations
			// (e.g. `fn state: (Int, List<T>) = (0, []), … ->` inside
			// `fn drop<T>(...)`)  resolve to the same TypeParam_ used in the
			// outer signature.
			resolved, err := resolveParamType(p, c.fa, c.reg, c.fnTypeParams, false)
			if err == nil {
				params[i] = resolved
				if i < len(expected.Params) && expected.Params[i] != nil && containsTypeVar(expected.Params[i]) {
					// The annotation solves what an earlier argument left
					// open: `Iter.loop(None, fn s: Option<Shape> -> ...)`
					// makes the state `Option<Shape>`, so the body's
					// `Some(.Circle(2.0))` resolves against it.
					_ = c.unify(expected.Params[i], resolved, map[*TypeParam_]Type{})
				}
				if p.Destructure != nil {
					c.checkParamPatternRefutable(p.Destructure, resolved, c.addError)
					c.checkPattern(p.Destructure, resolved)
				} else {
					attachParamType(c.fa, p.Name, p.Line, p.Col, resolved)
				}
			} else if te, ok := err.(TypeError); ok {
				c.errors = append(c.errors, te)
			}
		} else if i < len(expected.Params) && expected.Params[i] != nil {
			paramTy := expected.Params[i]
			// When expected param is an unsolved type param and we have a
			// default value, use the default's type for a concrete binding.
			if _, isTP := paramTy.(*TypeParam_); isTP && p.Default != nil {
				// Only pin the caller's TypeParam_ from defaults whose type
				// is concrete enough (see canPinFromDefault). Defaults like
				// `[]` or `None` carry placeholder shapes (`List<Unit>`,
				// `Option<TypeParam_>`) that would over-narrow the param;
				// defaults like `5`, `(0, 1)`, `False` are fine.
				defTy := c.checkParamDefaultValue(p)
				defaultChecked = true
				if c.canPinFromDefault(defTy) {
					paramTy = widenForDefault(defTy)
				}
			}
			// A callee type parameter nothing has solved yet (reduce's
			// accumulator `U` in `Iter.reduce(xs, fn a, b -> a + b)`) is a hole
			// this call fills, not a rigid parameter of the lambda: the
			// lambda's body solves it. Typed as the callee's own `U`, `a + b`
			// was rejected as "type parameter U cannot use `+`" and the call
			// came out as `U`. The enclosing function's own parameters and a
			// bounded parameter (whose bound the body may lean on) stay.
			if p.Default == nil {
				paramTy = c.openUnsolvedCalleeParams(paramTy, open)
			}
			params[i] = paramTy
			if p.Destructure != nil {
				// Destructuring param: push the expected type into the pattern
				// so each bound identifier gets the right element type. Without
				// this, bindings like `k` in `{ (k, _) -> ... }` end up with a
				// nil Type and the body's Ident lookup defaults to Unit.
				c.checkParamPatternRefutable(p.Destructure, paramTy, c.addError)
				c.checkPattern(p.Destructure, paramTy)
			} else {
				attachParamType(c.fa, p.Name, p.Line, p.Col, paramTy)
			}
		}
		if !defaultChecked && params[i] != nil {
			c.checkParamDefault(p, params[i], nil)
		}
	}

	// Check default value expressions for extra params and infer their types.
	for i := effectiveCount; i < len(n.Params); i++ {
		p := n.Params[i]
		if p.Default != nil {
			defTy := c.checkParamDefaultValue(p)
			if defTy == nil {
				continue
			}
			if p.Destructure != nil {
				// `fn a, (b, c) = (1, 2) -> ...`: each name the pattern
				// binds takes its part of the default's type.
				c.checkParamPatternRefutable(p.Destructure, defTy, c.addError)
				c.checkPattern(p.Destructure, defTy)
			} else {
				attachParamType(c.fa, p.Name, p.Line, p.Col, defTy)
			}
		}
	}

	c.seedLambdaElems(n, params, expected.Params)

	// Compute the `break v` expected type for this callback — expected.Return
	// with any TypeParam_s that were concretized via param defaults/annotations
	// substituted in. `loop(5, fn n -> …)` sees iterBreakTy = Int (S bound from
	// the default); a bare `fn x -> …` without a default leaves iterBreakTy as S.
	expectedReturn := expected.Return
	if expected.Return != nil {
		subs := map[*TypeParam_]Type{}
		for i := 0; i < len(params) && i < len(expected.Params); i++ {
			if params[i] == nil || expected.Params[i] == nil {
				continue
			}
			if tp, ok := expected.Params[i].(*TypeParam_); ok {
				subs[tp] = params[i]
			}
		}
		expectedReturn = Substitute(Substitute(expected.Return, subs), open)
		prev, prevStateless := c.iterBreakTy, c.iterStateless
		c.iterBreakTy, c.iterStateless = expectedReturn, false
		defer func() { c.iterBreakTy, c.iterStateless = prev, prevStateless }()
	}

	errsBefore := len(c.errors)
	bodyTy := c.checkLambdaBody(n, expectedReturn, lambdaTailExpected(expectedReturn))
	if bodyTy == nil {
		if len(c.errors) > errsBefore {
			return nil // unknown, as checkLambda answers
		}
		bodyTy = TypeUnit
	}

	// If the body type has unsolved type params (e.g. Ok returns Result<String, E>)
	// and we have an expected return type, unify to solve them. We skip when
	// bodyTy is itself a bare TypeParam_ — that means the body was a single
	// reference to a type-parameterized binding (e.g. a lambda body that
	// returns `k` whose type is the caller's outer type param), and unifying
	// it against the callee's expected TypeParam_ would clobber the caller's
	// name with the callee's.
	if _, bodyIsTP := bodyTy.(*TypeParam_); expected.Return != nil && !bodyIsTP && ContainsTypeParam(bodyTy) {
		subs := map[*TypeParam_]Type{}
		_ = c.unifyInto(expected.Return, bodyTy, subs)
		if len(subs) > 0 {
			bodyTy = Substitute(bodyTy, subs)
		}
	}
	closeLambdaResultVars(expectedReturn, bodyTy)

	return &FuncType{Params: params, Return: bodyTy, DefaultCount: lambdaDefaultCount(n.Params)}
}

// checkStructLit checks a brace literal where expected is the type its
// position expects, nil for none, as checkBracketLit checks a bracket
// literal. The type is the literal's own position's: the type staged for
// dot-leading variants (expectedAt) stays through an expression checked
// with none, so it may be an outer expression's, `x: Kvs<String, Int> =
// case (Kvs{}, 1) ...`. An anonymous literal with no spread checks each
// field's value against the type of the field of that name in expected,
// when expected is an anonymous struct type that has one.
func (c *checker) checkStructLit(n *ast.StructLit, expected Type) Type {
	if ty, ok := c.checkEmptyNamedMap(n, expected); ok {
		return ty
	}
	if len(n.Positional) > 0 {
		// A literal whose type names no struct reaches neither
		// checkStructLitAgainstStruct nor checkStructVariantLit, and its
		// values without names are still an error.
		defer func() {
			if !c.positionalReported[n] {
				c.reportPositionalStructLit(n, nil)
				for _, f := range n.Positional {
					c.checkNode(f.Value)
				}
			}
		}()
	}
	// Dot-leading struct-variant literal (`.Rect{w: 4.0, h: 3.0}`).
	// The TypeName carries a *ast.DotVariantType; resolution proceeds
	// against c.expectedEnum staged by checkNodeExpecting. Same diagnostics
	// as the call-form / list-form dot-leading paths.
	if dvt, ok := n.TypeName.(*ast.DotVariantType); ok {
		if c.stagedEnum() == nil {
			c.reportUnresolvedVariant(c.dotVariantNoEnumError(dvt.Name, dvt.Line, dvt.Col), dvt.Name, nil)
			for _, f := range n.Fields {
				c.checkNode(f.Value)
			}
			return nil
		}
		et := c.stagedEnum()
		var vd *VariantDef
		for i := range et.Variants {
			if et.Variants[i].Name == dvt.Name {
				vd = &et.Variants[i]
				break
			}
		}
		if vd == nil {
			c.errors = append(c.errors, TypeError{
				Line:    dvt.Line,
				Col:     dvt.Col,
				Message: "no variant '" + dvt.Name + "' on enum " + et.Name,
			}.WithHint(didYouMean(dvt.Name, variantNames(et))))
			for _, f := range n.Fields {
				c.checkNode(f.Value)
			}
			return nil
		}
		// Stash the resolved enum so the IR builder can construct the right
		// struct variant.
		dvt.ResolvedEnum = et.Name
		c.recordDotVariantReference(dvt.Name, dvt.Line, dvt.Col, et)
		// Struct-variant field validation, generic inference and the field
		// labels' hover all live in checkStructVariantLit, shared with the
		// qualified spellings. This branch used to carry its own copy of the
		// field walk, which is how it came to validate names and types while
		// never inferring an argument.
		return c.checkStructVariantLit(n, et, dvt.Name, dvt.Line, dvt.Col)
	}

	// Struct update by spread — `{..base, field: value}`. The head carries
	// the result type, so this cannot infer a shape the way the plain
	// anonymous literal below does.
	if n.TypeName == nil && n.Spread != nil {
		return c.checkStructUpdateLit(n)
	}

	// Anonymous struct literal — infer field types.
	if n.TypeName == nil {
		expected, _ := resolveTypeVar(expected).(*AnonStructType)
		fields := make([]FieldDef, 0, len(n.Fields))
		seen := make(map[string]bool, len(n.Fields))
		unknown := false
		for _, f := range n.Fields {
			// Spec §2 *Naming Conventions*: struct fields are snake_case, with no
			// nominal/anonymous distinction. checkNamingConventions walks
			// top-level decls only, and an anon struct's fields live in an
			// expression, so they are checked here.
			c.requireSnakeCase(f.Name, f.Line, f.Col, "anon struct field name")
			var ty Type
			if want, ok := anonFieldType(expected, f.Name); ok {
				ty = c.checkNodeExpecting(f.Value, want)
			} else {
				ty = c.checkNode(f.Value)
			}
			if ty == nil {
				// A field with no type has an error, here or where its type
				// was lost, and so has the record: as for a tuple item, a Unit
				// in its place would draw a follow-on mismatch.
				unknown = true
				ty = TypeUnit
			} else if e, bad := valueNameError(f.Name, f.Line, f.Col, "anon struct field name", ty); bad {
				c.report(e)
			}
			if seen[f.Name] {
				// CheckRepeatedFields reports it; the shape keeps the first.
				continue
			}
			seen[f.Name] = true
			fields = append(fields, c.literalFieldDef(f, ty))
			// Register a SymbolField at the field name's position so hover
			// shows `x: Int`. The literal declares the field: the Symbol
			// owns its own Pos and Type, and a field access on the value
			// refers here (anonFieldRef).
			// A punned label (`{x:}`) is also the read of `x`, which is
			// what References keeps there.
			if f.Line > 0 {
				sym := &Symbol{
					Name: f.Name,
					Kind: SymbolField,
					Pos:  Pos{Line: f.Line, Col: f.Col},
					Type: ty,
				}
				if IsPunnedField(f) {
					c.fa.setPunnedFieldLabel(sym.Pos, sym)
				} else {
					c.fa.References[sym.Pos] = sym
				}
			}
		}
		if unknown {
			return nil
		}
		return &AnonStructType{Fields: fields}
	}
	resolved, err := ResolveTypeExpr(n.TypeName, c.reg, nil, c.fa)
	if err != nil {
		// Enum-qualified struct variant: `Error.HttpError{...}`, and with the
		// parser's module-qualified chain, `random.Error.OsEntropy{...}` — the
		// head is the enum's whole dotted name either way, so one lookup
		// serves both. This is the branch that validated nothing; it now goes
		// through the same validator as every other spelling.
		if qt, ok := n.TypeName.(*ast.QualifiedType); ok {
			if enumTy, isEnum := c.reg.Lookup(qt.Module).(*EnumType); isEnum && enumTy != nil {
				name, line, col := "", n.Line, n.Col
				if sm, ok := qt.Member.(*ast.SimpleType); ok {
					name, line, col = sm.Name, sm.Line, sm.Col
				}
				return c.checkStructVariantLit(n, enumTy, name, line, col)
			}
			// A qualified head that resolves to something other than an enum
			// keeps the old shape: walk the values and hand back whatever it
			// resolved to, rather than inventing a diagnostic here.
			if other := c.reg.Lookup(qt.Module); other != nil {
				for _, f := range n.Fields {
					c.checkNode(f.Value)
				}
				return other
			}
		}
		// Nested struct types live in block-scoped registries that c.reg
		// (module-level) can't see. The builder already attached a reference
		// at the TypeName's position; consult it before giving up.
		if qt, ok := n.TypeName.(*ast.QualifiedType); ok {
			if st, ok := qt.Member.(*ast.SimpleType); ok {
				pos := Pos{Line: st.Line, Col: st.Col}
				if sym, ok := c.fa.References[pos]; ok {
					real := sym
					if real.Resolved != nil {
						real = real.Resolved
					}
					if real.Type == nil {
						return nil
					}
					if real.Kind == SymbolEnumVariant {
						// Same validator; the enum comes off the
						// constructor's return type rather than the registry.
						if et := enumOfVariantSymbol(real); et != nil {
							return c.checkStructVariantLit(n, et, real.Name, st.Line, st.Col)
						}
						for _, f := range n.Fields {
							c.checkNode(f.Value)
						}
						if ft, ok := real.Type.(*FuncType); ok && ft.Return != nil {
							return ft.Return
						}
						return real.Type
					}
					resolved = real.Type
					err = nil
				}
			}
		}
		if st, ok := n.TypeName.(*ast.SimpleType); ok {
			pos := Pos{Line: st.Line, Col: st.Col}
			if sym, ok := c.fa.References[pos]; ok {
				real := sym
				if real.Resolved != nil {
					real = real.Resolved
				}
				if real.Type == nil {
					return nil
				}
				// Reject bare struct-variant construction in the same file:
				// `enum Error { HttpError {status: Int, ...} ... }` requires
				// `Error.HttpError{...}`, never bare `HttpError{...}`. This
				// mirrors checkTypeIdent's rule for positional/nullary forms;
				// without it the user got a confusing function-type mismatch
				// instead of the qualified-form hint. Imported variants
				// (Resolved != nil) and prelude variants (Pos not in this
				// file's Definitions) stay valid.
				if sym.Resolved == nil && sym.Kind == SymbolEnumVariant {
					if def, hasDef := c.fa.Definitions[sym.Pos]; hasDef && def == sym {
						hint := c.qualifyVariantHint(sym.Name, "{...}", variantSymbolEnumName(sym))
						c.errors = append(c.errors, TypeError{
							Line:    st.Line,
							Col:     st.Col,
							Message: "variant '" + sym.Name + "' must be qualified through its enum" + hint,
						})
						// Best-effort: still walk fields so downstream checks
						// see the value types; return the variant's enclosing
						// enum so the binding/return type-check can proceed
						// cleanly past this error.
						for _, f := range n.Fields {
							c.checkNode(f.Value)
						}
						if ft, ok := sym.Type.(*FuncType); ok && ft.Return != nil {
							return ft.Return
						}
						return nil
					}
				}
				if real.Kind == SymbolEnumVariant {
					// An imported variant spelled bare
					// (`import std::supervisors.Backoff.Exponential`, then
					// `Exponential{}`): the literal builds the variant, as
					// the qualified spelling does, not its constructor.
					if et := enumOfVariantSymbol(real); et != nil {
						return c.checkStructVariantLit(n, et, real.Name, st.Line, st.Col)
					}
				}
				resolved = real.Type
				err = nil
			}
		}
		if err != nil {
			// An unresolvable struct-literal type name must be reported
			// here. If the checker gave up silently, `Bogus{a: 1}` would
			// type-check clean, and so would a bare
			// `Counter{value: -999, increments: 1}` naming an opaque struct
			// in a module-imported sibling, while execution resolved the
			// bare name and built a real `Counter`. Reporting the
			// resolution failure is what makes the opacity guard below
			// reachable.
			if te, ok := err.(TypeError); ok {
				c.errors = append(c.errors, te)
			} else {
				c.addError(n.Line, n.Col, err.Error())
			}
			for _, f := range n.Fields {
				c.checkNode(f.Value)
			}
			return nil
		}
	}

	st, isStruct := resolved.(*StructType)
	if dt := subtypeOf(resolved); dt != nil && n.Spread == nil {
		if _, ofStruct := resolveTypeVar(SubtypeBase(dt)).(*StructType); ofStruct {
			// `Right{x: 1, y: 2}`, with Right a subtype of a struct, is
			// `{x: 1, y: 2}` where a Right is expected: the struct's literal,
			// checked against Right's rules. A subtype adds no type to build.
			return c.checkSubtypeLiteralAs(n, c.freshDistinct(dt, expected), func(base Type) Type {
				if want, ok := resolveTypeVar(base).(*StructType); ok {
					return c.checkTargetTypedStructLit(n, want)
				}
				return nil
			})
		}
	}
	if dt, ok := resolved.(*DistinctType); ok && n.Spread == nil {
		if _, ofStruct := resolveTypeVar(literalShapeOf(dt)).(*StructType); ofStruct {
			// `Admin{name: "Ada"}`, with `type Admin User`, is
			// `Admin(User{name: "Ada"})`.
			return c.checkDistinctStructLit(n, dt, expected)
		}
	}
	if !isStruct {
		// The head resolved to something that is not a struct: a host type
		// (`Context{}`), an enum, a distinct type, an interface, or an alias
		// onto one. No literal builds it, so it is an error at the head. An
		// unbuilt type (nil) reported its own error. Walk the values for
		// their own errors either way.
		if resolved != nil && !c.declaresStructNamed(n.TypeName) {
			line, col := n.Line, n.Col
			if simp, ok := n.TypeName.(*ast.SimpleType); ok {
				line, col = simp.Line, simp.Col
			}
			c.errors = append(c.errors, c.nonStructLiteralError(resolved, line, col))
		}
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		return resolved
	}

	// An opaque struct's literal outside its defining file
	// (refuseOpaqueConstruction), at the literal's head, which the
	// constructor-call form spells differently and guards at its own call
	// site (checkStructCallForm).
	line, col := structLitHeadAt(n)
	c.refuseOpaqueConstruction(line, col, st, "")

	return c.checkStructLitAgainstStruct(n, st, st.Name, false, expected)
}

// structLitHeadAt is the position of the name in front of the struct
// literal n, its member's for a qualified name, else the literal's.
func structLitHeadAt(n *ast.StructLit) (line, col int) {
	line, col = n.Line, n.Col
	if simp, ok := n.TypeName.(*ast.SimpleType); ok {
		line, col = simp.Line, simp.Col
	} else if qt, ok := n.TypeName.(*ast.QualifiedType); ok {
		if sm, ok := qt.Member.(*ast.SimpleType); ok {
			line, col = sm.Line, sm.Col
		}
	}
	return line, col
}

// declaresStructNamed reports whether this file declares a struct under the
// literal head te's name that lost the name to another declaration (a
// reserved name such as `Debug`), which is reported at the struct already.
func (c *checker) declaresStructNamed(te ast.TypeExpr) bool {
	simp, ok := te.(*ast.SimpleType)
	if !ok {
		return false
	}
	for _, node := range c.fileNodes {
		if sd, isStruct := node.(*ast.StructDef); isStruct && sd.Name == simp.Name {
			return true
		}
	}
	return false
}

// nonStructLiteralError is the error for a struct literal whose head names t,
// a type that is not a struct, with a hint at how a value of t is made in
// this file (opaqueBuildHelp).
func (c *checker) nonStructLiteralError(t Type, line, col int) TypeError {
	what, hint := "not a struct", ""
	switch ty := t.(type) {
	case *PrimitiveType:
		what = "a host type"
		hint = fmt.Sprintf("`%s` has no fields to fill in; its values come from its own functions or literals", ty)
	case *EnumType:
		what = "an enum"
		hint = fmt.Sprintf("build one of its variants, as `%s.Variant{...}` or `%s.Variant(...)`", ty.Name, ty.Name)
	case *DistinctType:
		what = "a distinct type"
		hint = fmt.Sprintf("build one with `%s(...)`", ty.Name)
		if distinctInnerOf(ty) == nil {
			hint = fmt.Sprintf("a zero-sized type's one value is its name: write `%s`", ty.Name)
		}
		if ty.Subtype {
			// A subtype of a struct takes the struct's literal
			// (checkStructLit); this one narrows another type.
			base := formatTypeForError(SubtypeBase(ty))
			what = "a subtype of " + base
			hint = fmt.Sprintf("its literal is %s %s's: write `%s(...)` on one, or check a value with `%s.option_from(...)`", ArticleFor(base), base, ty.Name, ty.Name)
		}
	case *InterfaceType:
		what = "an interface"
	}
	if help, ok := c.opaqueBuildHelp(t); ok {
		hint = help
	}
	return TypeError{Line: line, Col: col,
		Message: fmt.Sprintf("`%s` is %s, not a struct, so a struct literal cannot build it", t, what)}.WithHint(hint)
}

// findFieldType returns the declared type of the named field and whether
// there is one. A field whose written type names nothing is a field of no
// type: found, with a nil type.
func findFieldType(fields []FieldDef, name string) (Type, bool) {
	for i := range fields {
		if fields[i].Name == name {
			return fields[i].Type, true
		}
	}
	return nil, false
}

// variantStructFields returns the field list a struct-variant literal is
// checked against. An `embeds` variant carries its shape as a *StructType in
// DataType rather than in Fields, and both spellings construct with braces.
func variantStructFields(vd *VariantDef) []FieldDef {
	if len(vd.Fields) > 0 {
		return vd.Fields
	}
	if st, ok := vd.DataType.(*StructType); ok {
		return st.Fields
	}
	return nil
}

// variantDefNamed returns the named variant of an enum, or nil.
func variantDefNamed(et *EnumType, name string) *VariantDef {
	for i := range et.Variants {
		if et.Variants[i].Name == name {
			return &et.Variants[i]
		}
	}
	return nil
}

// checkStructVariantLit IS THE VALIDATOR for a struct-variant literal, for
// every spelling that reaches one: `Enum.Variant{...}`, `mod.Enum.Variant{...}`,
// the dot-leading `.Variant{...}`, and the block-scoped fallback that resolves
// the head through a SymbolEnumVariant reference. It validates the field
// names, checks each field VALUE against its declared type, infers the enum's
// type arguments when the site does not supply them, and returns the enum
// instantiated with whatever it solved.
//
// IT EXISTS BECAUSE THERE WAS NO SHARED VALIDATOR AND THE PATHS HAD DIVERGED.
// The dot-leading branch validated field names and field
// types but never inferred an argument, so it was correct only under an
// annotation that supplied one. The `Enum.Variant{...}` branch did NONE of the
// three — it walked each value with a bare checkNode and returned the enum's
// declared type — so it accepted anything at all. The rows that size that:
//
//	Shape.Wrap{inner: "x"}   where `inner: Int`, NON-GENERIC
//	  -> zero diagnostics, AND IT RAN, printing `Wrap{inner: "x"}`
//	Shape.Wrap{bogus: 3}
//	  -> zero diagnostics; caught only at run time, as a trap
//	take(x: Shape<String>) fed Shape.Wrap{inner: 3}
//	  -> zero diagnostics, where `Box`'s literal path reports
//	     `expected Box<String>, got Box<Int>`
//
// So this was never a generics defect and never a hover cosmetic. Generic
// inference is one of three things the branch omitted, and the non-generic
// field-type hole is the one that let a String live in a field declared Int.
//
// THE SEED ARM IS NOT THE INFERENCE ARM, and conflating them is what made the
// annotated form report a useless message. When the site already knows the
// arguments — a dot-leading literal under `s: Shape<String>`, or an expected
// type naming this same enum — those arguments WIN and the fields are checked
// against them, so `s: Shape<String> = Shape.Wrap{inner: 3}` now faults
// `inner`. At the twin it reported `type mismatch: expected Shape<String>, got
// Shape`: an error, but only from comparing the annotation against the BARE
// enum, naming neither `inner` nor `Int`, and identical for every wrong value.
// Inference runs only when nothing seeded it, which is why both directions are
// now reported in their own terms.
//
// MISSING FIELDS ARE NOW REPORTED, which reverses what this header said. The
// stated reason was that adding the rule here alone would put a third
// convention beside two existing ones. The count was wrong: the two
// constructor-call record forms already reported missing fields with the
// phrasing `missing required field 'v' in Box construction`. So there was one convention with
// two holes in it — this path and the struct literal-attach path — and both
// are closed now, in the same words.
func (c *checker) checkStructVariantLit(n *ast.StructLit, et *EnumType, variantName string, nameLine, nameCol int) Type {
	vd := variantDefNamed(et, variantName)
	if vd == nil {
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		c.report(TypeError{Line: nameLine, Col: nameCol, Message: "no variant '" + variantName + "' on enum " + et.Name}.WithHint(didYouMean(variantName, variantNames(et))))
		return nil
	}
	// A literal with the variant's name in front is where the name is
	// resolved. The record of the call form `Enum.V({...})` has none: its
	// callee is the name, refused where it was checked.
	if n.TypeName != nil {
		c.refuseOpaqueVariant(nameLine, nameCol, et, variantName)
	}
	if !structShapedVariant(vd) {
		for _, f := range n.Fields {
			c.checkNode(f.Value)
		}
		c.report(notStructShapedLitError(n, variantLitLabel(n.TypeName, et, variantName), vd))
		return nil
	}
	fields := variantStructFields(vd)
	if len(n.Positional) > 0 {
		var result Type
		if len(et.TypeParamDefs) == 0 || len(et.TypeArgs) > 0 {
			result = et
		}
		return c.checkPositionalStructLit(n, fields, result)
	}

	subs, canInferArgs := c.seedVariantTypeArgs(et)

	provided := make(map[string]bool, len(n.Fields))
	for _, f := range n.Fields {
		declared, found := findFieldType(fields, f.Name)
		if declared == nil {
			c.checkNode(f.Value)
			provided[f.Name] = found
			if found {
				continue
			}
			c.addError(f.Line, f.Col, fmt.Sprintf(
				"no field '%s' on variant %s of enum %s", f.Name, variantName, et.Name))
			continue
		}
		provided[f.Name] = true
		// Push the declared type with everything solved so far, exactly as
		// the struct path does: a lambda field gets its parameters from the
		// field's signature, and a field mentioning an already-solved
		// parameter is checked against the solution rather than against `T`.
		want := Substitute(declared, subs)
		valTy := c.checkNodeExpecting(f.Value, want)
		if valTy == nil {
			continue
		}
		// THE FIELD VALUE IS CHECKED, and this is the arm that closes the
		// soundness hole rather than the hover. `unify` is the mechanism
		// checkBinding uses for the same question, so interface-typed and
		// type-parameter fields stay lenient for the same reasons they do
		// there; a bare TypesEqual would reject both.
		//
		// When nothing seeded the substitution, unify against the RAW
		// declared type so `inner: T` BINDS T from the value. When the site
		// supplied the arguments, unify against the SUBSTITUTED type so
		// `inner: T` with T already String rejects an Int. Two operands, one
		// call: the seeded map makes `want` concrete and the unbound map
		// leaves it a parameter.
		operand := declared
		if !canInferArgs {
			operand = want
		}
		if err := c.unifyInto(operand, valTy, subs); err != nil {
			c.addMismatch(f.Line, f.Col, want, valTy, c.typef("field '%s' type mismatch: expected %s, got %s", f.Name, want, valTy))
		}
	}

	// EVERY NON-DEFAULTED FIELD MUST BE SUPPLIED — the same rule the struct
	// path applies, in the same words, with the variant as the construction
	// subject. This function's header used to decline it on the ground that
	// adding it here alone would put a third convention beside two existing
	// ones. That reading was wrong about the count: the two constructor-call
	// record forms already required it, with this exact phrasing. The path
	// that had no rule was the struct literal, and it
	// has one now, so this is the fourth site of one rule rather than a third
	// convention.
	for _, vf := range fields {
		if provided[vf.Name] || vf.HasDefault {
			continue
		}
		c.report(TypeError{Line: nameLine, Col: nameCol, Message: fmt.Sprintf(
			"missing field '%s' of %s.%s", vf.Name, et.Name, variantName)}.coded(MissingFieldCode, vf.Name))
	}

	for _, f := range n.Fields {
		c.resolveDotVariantTypes(f.Value, subs)
	}

	// The field LABEL's hover, once the substitution exists — the same
	// re-recording the struct path needs, for the same reason, through the
	// same function. At the twin `Shape.Wrap{inner: 3}` hovered `inner: _`
	// while `Box{value: 1}` hovered `value: Int`.
	c.recordLitFieldLabelTypes(n, fields, subs, nil)

	if st, ok := vd.Embedded.(*StructType); ok && vd.Kind == VariantEmbedded && st.Rule != "" {
		// `Held.Span{...}` and `Held.Span({...})` build the embedded
		// struct, a validated one: the literal is checked against its rule
		// as the struct's own literal is.
		c.checkStructSubtypeLit(n, st, false)
	}
	return c.instantiateVariantLit(et, subs)
}

// seedVariantTypeArgs is the start of a variant construction's inference,
// for the struct-variant literal and the list- and map-payload
// literal-attach forms (`Bag.Items[1, 2]`, `Named{"a" => 4}`). It seeds
// the substitution from arguments the site already supplies: the resolved
// enum's own TypeArgs first, then an expected type naming THIS enum. The
// name guard is what keeps `s: Option<Int> = Shape.Wrap{inner: 3}` from
// seeding Shape's parameter out of Option's argument list. canInfer reports
// that the enum is generic and nothing seeded it, so the payload's values
// bind its parameters.
func (c *checker) seedVariantTypeArgs(et *EnumType) (subs map[*TypeParam_]Type, canInfer bool) {
	subs = map[*TypeParam_]Type{}
	if len(et.TypeParamDefs) == 0 {
		return subs, false
	}
	args := et.TypeArgs
	if len(args) != len(et.TypeParamDefs) {
		if exp := c.expectedEnum; exp != nil && exp.Name == et.Name && len(exp.TypeArgs) == len(et.TypeParamDefs) {
			args = exp.TypeArgs
		}
	}
	if len(args) != len(et.TypeParamDefs) {
		return subs, true
	}
	for i, def := range et.TypeParamDefs {
		if c.containsForeignTypeParam(args[i]) {
			// An expected argument that is a generic callee's own
			// parameter (`left(Either2.R{b: "s"})` for
			// `fn left<A, B>(e: Either2<A, B>)`) is the call's to solve,
			// not an answer: the payload's values bind it, or it stays a
			// fresh variable (instantiateVariantLit).
			canInfer = true
			continue
		}
		subs[def] = args[i]
	}
	return subs, canInfer
}

// instantiateVariantEnum is the end of a variant construction's inference:
// et applied to what subs solved, a parameter nothing solved standing for
// itself. With nothing solved it is et as declared.
func instantiateVariantEnum(et *EnumType, subs map[*TypeParam_]Type) Type {
	if len(et.TypeParamDefs) == 0 || len(subs) == 0 {
		return et
	}
	args := make([]Type, len(et.TypeParamDefs))
	for i, def := range et.TypeParamDefs {
		if t, ok := subs[def]; ok {
			args[i] = t
		} else {
			args[i] = def
		}
	}
	return &EnumType{
		Origin:           et.Origin,
		Name:             et.Name,
		Variants:         et.Variants,
		TypeParams:       et.TypeParams,
		TypeParamDefs:    et.TypeParamDefs,
		TypeArgs:         args,
		Opaque:           et.Opaque,
		OwningSourceFile: et.OwningSourceFile,
	}
}

// substituteScrutineeArgs applies a generic scrutinee's type arguments to
// a variant payload a pattern prefix resolved. A qualified or bare prefix
// (`shapes.Bag.Items[x]`, `Items[x]`) resolves the payload from the enum's
// declaration, as `List<T>`; matched against a `Bag<Int>` its elements
// are `Int`. A payload already substituted is unchanged.
func substituteScrutineeArgs(payload Type, et *EnumType) Type {
	if payload == nil || len(et.TypeParamDefs) == 0 || len(et.TypeArgs) != len(et.TypeParamDefs) {
		return payload
	}
	subs := make(map[*TypeParam_]Type, len(et.TypeParamDefs))
	for i, def := range et.TypeParamDefs {
		subs[def] = et.TypeArgs[i]
	}
	return Substitute(payload, subs)
}

// checkVariantPayloadValue checks one value written in a list- or
// map-payload variant's literal-attach form (an element of `Bag.Items[1,
// 2]`, a key or value of `Named{"a" => 4}`) against declared, its slot's
// type as the enum declares it. It is the field check of
// checkStructVariantLit: the value is checked against what is solved so
// far, and while the site supplied no arguments, a slot that mentions an
// unsolved parameter binds it from the value, so the first element of
// `Items[1, 2]` solves `T` and the second is checked against `Int`. A
// slot with nothing left to solve is checked as an argument is, which
// keeps an interface- or embeds-typed element's coercion.
func (c *checker) checkVariantPayloadValue(item ast.Node, declared Type, subs map[*TypeParam_]Type, canInfer bool, what string) {
	want := Substitute(declared, subs)
	ty := c.checkNodeExpecting(item, want)
	if ty == nil {
		return
	}
	line, col := nodeLineCol(item)
	if canInfer && ContainsTypeParam(want) {
		if err := c.unifyInto(declared, ty, subs); err != nil {
			c.addMismatch(line, col, want, ty, c.typef("%s: expected %s, got %s", what, want, ty))
		}
		return
	}
	if !c.argMatchesParam(ty, want, c.site(line, col, RecordingKindCallSite)) {
		c.addMismatch(line, col, want, ty, c.typef("%s: expected %s, got %s", what, want, ty))
	}
}

// instantiateVariantLit is instantiateVariantEnum for a list- or
// map-payload literal-attach form. An empty literal (`Bag.Items[]`) with
// no expected type solves nothing, and a parameter it leaves open is a
// fresh inference variable, as the element type of a bare `[]` is, so a
// later use solves it.
func (c *checker) instantiateVariantLit(et *EnumType, subs map[*TypeParam_]Type) Type {
	for _, def := range et.TypeParamDefs {
		if _, ok := subs[def]; !ok {
			subs[def] = c.freshTypeVar()
		}
	}
	return instantiateVariantEnum(et, subs)
}

// enumOfVariantSymbol returns the enum a SymbolEnumVariant constructs. A
// struct variant's symbol carries the constructor's FuncType, whose Return is
// the enum; a bare variant carries the enum directly.
//
// A generic enum's constructor returns the enum applied to its own
// parameters (`Holder<T>`). Those are not arguments the site supplied, so
// the enum is returned as its declaration, with no TypeArgs, which is what
// the registry hands the qualified spelling (`Holder.Of{...}`).
// checkStructVariantLit then seeds from the expected type or infers from
// the fields, as it does for that spelling.
func enumOfVariantSymbol(sym *Symbol) *EnumType {
	if sym == nil {
		return nil
	}
	if ft, ok := sym.Type.(*FuncType); ok {
		if et, ok := ft.Return.(*EnumType); ok {
			return enumAsDeclared(et)
		}
		return nil
	}
	et, _ := sym.Type.(*EnumType)
	return enumAsDeclared(et)
}

// enumAsDeclared returns et without TypeArgs when its arguments are exactly
// its own type parameters, and et unchanged otherwise.
func enumAsDeclared(et *EnumType) *EnumType {
	if et == nil || len(et.TypeArgs) == 0 || len(et.TypeArgs) != len(et.TypeParamDefs) {
		return et
	}
	for i, arg := range et.TypeArgs {
		if tp, ok := arg.(*TypeParam_); !ok || tp != et.TypeParamDefs[i] {
			return et
		}
	}
	decl := *et
	decl.TypeArgs = nil
	return &decl
}

// recordStructLitFieldTypes re-records the reference at each of a struct
// literal's field LABELS with the field's INSTANTIATED type, so hovering the
// label inside `Box{value: 1}` reads `value: Int` rather than `value: _`.
//
// WHY NOT THE BUILDER. `registerStructLitFieldRefs` (builder.go) is what
// creates these references, and it points each label at the struct's own
// field declaration symbol. For a generic struct that symbol's Type is the
// unbound type parameter, so every generic struct literal in the repo
// hovered `_`: `Box{value: 1}` gave `value: _`, `Pair{left: 1, right: "x"}`
// gave `left: _` and `right: _`, `App{config: load()}` gave `config: _`, and
// a field declared `inner: Box<T>` gave `inner: Box<_>`. A non-generic
// `Point{x: 1}` was already right, which is what localizes the fault to
// substitution rather than to the reference. The builder cannot do better:
// the literal names no type arguments, so the field's instantiated type comes
// from unifying each VALUE's inferred type against the declared field type,
// and that is type inference — it runs in the checker, after the builder.
//
// NO EXPLICIT-ARGUMENT ARM, deliberately. A first draft also derived `subs`
// from `st.TypeArgs` when the resolved struct already carried a full argument
// list. That branch is unreachable and was removed rather than shipped
// untested: `parseStructLit` is only ever handed a `*ast.SimpleType`,
// `*ast.QualifiedType` or `*ast.DotVariantType` (parser.go:2301, 2342, 2386,
// 2405), so `Box<Int>{...}` has no spelling — it parses as a comparison — and
// both synthesized literals (`derive_synthesis.go:3415,3471`) use
// `*ast.SimpleType` too. A `typealias IntBox Box<Int>` does resolve to an
// instantiated struct, but `registerStructLitFieldRefs` records nothing for
// `IntBox{value: 1}` — the alias symbol is not `SymbolStruct` — so there is
// no reference for this function to re-record and its label hovers nothing at
// all, measured identical at the base twin. Flipping the arm to `if false`
// changed no test, which is what identified it as dead.
//
// A COPY, NOT A MUTATION, for the reason recordAppFieldReference states: the
// References map is keyed per SITE and this symbol is not, so writing an
// instantiated type into the declaration symbol mints a symbol that claims to
// be the declaration while carrying a type the declaration does not have. The
// copy keeps Name and Pos, which is what routes go-to-definition —
// definition.go:624 matches `parent.Members[name].Pos` BY VALUE — so the jump
// still lands on the field declaration.
//
// Fields whose substitution is the identity are left alone rather than copied:
// Substitute returns its argument unchanged when no type parameter occurs in
// it, so `tag: String` beside `value: T` keeps the shared declaration symbol
// and the non-generic case stays byte-identical.
//
// IT TAKES A FIELD LIST, NOT A *StructType, because an ENUM's struct-variant
// literal needs exactly this and needed it for exactly this reason:
// `Shape.Wrap{inner: 3}` hovered `inner: _` while
// `Box{value: 1}` hovered `value: Int`. The fix for the struct half
// declined the enum half on the ground that the checker concluded bare `Shape`
// for the literal, so writing `inner: Int` would have reported a type nothing
// had derived. checkStructVariantLit now derives it, which is what makes the
// same recording correct here — one implementation, two callers.
//
// A label the builder left unresolved gets its field here.
// `registerStructLitFieldRefs` resolves a label by the struct its head names,
// so it skips the constructor-call record form `Cfg({port: 80})`, which has
// no head, and a literal headed by a name that is not the struct's: a subtype
// of a struct (`Right{x: 1}`) or a `type` over one (`Admin{name: "Ada"}`).
// The checker knows the struct those build, and holder is its declaring
// symbol: the label gets a copy of the declared field, carrying the
// instantiated type, as a struct pattern's key does (checkStructPattern).
// With no holder (a struct variant's literal, whose labels the builder
// resolves) a label still unresolved gets a symbol of its own.
//
// Presence decides which branch runs, rather than a flag, because presence is
// the actual difference: a label the builder pointed at a declaration must
// keep that Pos for go-to-definition.
func (c *checker) recordLitFieldLabelTypes(n *ast.StructLit, fields []FieldDef, subs map[*TypeParam_]Type, holder *Symbol) {
	if c.fa == nil || c.fa.References == nil || len(fields) == 0 {
		return
	}
	for holder != nil && holder.Resolved != nil {
		holder = holder.Resolved
	}
	for _, f := range n.Fields {
		if f.Line == 0 {
			continue
		}
		declared, _ := findFieldType(fields, f.Name)
		if declared == nil {
			continue
		}
		instantiated := Substitute(declared, subs)
		pos := Pos{Line: f.Line, Col: f.Col}
		// A punned label's field lives in PunnedFieldLabels; References
		// there holds the variable and is left alone.
		labels := c.fa.References
		if IsPunnedField(f) {
			if c.fa.PunnedFieldLabels == nil {
				c.fa.PunnedFieldLabels = map[Pos]*Symbol{}
			}
			labels = c.fa.PunnedFieldLabels
		}
		declSym, ok := labels[pos]
		if !ok || declSym == nil {
			if holder != nil {
				if field, ok := holder.Members[f.Name]; ok && field.Kind == SymbolField {
					site := *field
					site.Type = instantiated
					labels[pos] = &site
					continue
				}
			}
			labels[pos] = &Symbol{
				Name: f.Name,
				Kind: SymbolField,
				Pos:  pos,
				Type: instantiated,
			}
			continue
		}
		// Fields whose substitution is the identity keep the shared
		// declaration symbol, so the non-generic case stays byte-identical.
		if instantiated == declared {
			continue
		}
		site := *declSym
		site.Type = instantiated
		labels[pos] = &site
	}
}

// recordAnonLitFieldLabels points each label of an anonymous struct literal
// checked against an expected anonymous struct TYPE at that type's field, so
// `logger:` in `{logger: "x", context:}` returned from a function declared
// `: {logger: String, context: Context}` is a reference to the `logger` the
// return type names: Find References lists it and rename renames it.
// checkStructLit has already given each label a symbol of its own, since a
// literal with no expected type declares its fields itself; this replaces it
// where a declaration exists.
//
// The expected field's declaration is its Line/Col (FieldDef), where
// resolveTypeExpr or checkStructLit recorded a SymbolField in the declaring
// file's References. A field that names its file (FieldDef.File: a user
// file's type expression or literal) is linked from any file
// (anonFieldDeclared); one that names none (a stdlib type's) only within
// the file that holds it (anonFieldDecl), since its position alone does not
// say which file declared it. A struct update's labels are linked the same
// way, to the fields of its base (checkStructUpdateLit).
//
// A nested anonymous literal whose field is declared with an anonymous type
// is linked the same way. The literal's type checking is unchanged: this
// only records references.
func (c *checker) recordAnonLitFieldLabels(n *ast.StructLit, expected *AnonStructType) {
	if c.fa == nil || c.fa.References == nil {
		return
	}
	for _, f := range n.Fields {
		if f.Line == 0 || IsSynthesizedLine(f.Line) {
			continue
		}
		var decl *FieldDef
		for i := range expected.Fields {
			if expected.Fields[i].Name == f.Name {
				decl = &expected.Fields[i]
				break
			}
		}
		if decl == nil {
			continue
		}
		if inner, ok := resolveTypeVar(decl.Type).(*AnonStructType); ok {
			if lit := anonStructLitOf(f.Value); lit != nil {
				c.recordAnonLitFieldLabels(lit, inner)
			}
		}
		sym := c.anonFieldDeclared(*decl)
		if sym == nil {
			continue
		}
		pos := Pos{Line: f.Line, Col: f.Col}
		if IsPunnedField(f) {
			c.fa.setPunnedFieldLabel(pos, sym)
		} else {
			c.fa.References[pos] = sym
		}
	}
}

// anonFieldDecl returns the symbol recorded where an anonymous struct type
// or literal written in this file declares field f, or nil when f has no
// such declaration here (an inferred field, or one declared in another
// file). Its Type is f's type at this use, which differs from the declared
// one only under generic substitution; the copy keeps Name and Pos, which is
// what references and go-to-definition match on.
func (c *checker) anonFieldDecl(f FieldDef) *Symbol {
	if f.Line == 0 || c.fa == nil || f.File != "" && f.File != c.fa.FilePath {
		return nil
	}
	sym := c.fa.References[Pos{Line: f.Line, Col: f.Col}]
	if sym == nil || sym.Kind != SymbolField || sym.Name != f.Name || sym.Pos != (Pos{Line: f.Line, Col: f.Col}) {
		return nil
	}
	if f.Type != nil && sym.Type != f.Type {
		cp := *sym
		cp.Type = f.Type
		return &cp
	}
	return sym
}

// anonFieldRef is the symbol a use of field f of an anonymous struct, at
// pos, refers to: the field's declaration when this file holds it
// (anonFieldDecl), and when a type expression or literal in another user
// file declares it, a symbol standing for that field name or label, which names the file as its source as an
// imported declaration's symbol does. So go-to-definition on
// `routes.public.home` opens routes.nomi at `home:`, and references and
// rename match the label's own symbol there by name, file and position.
// With no declaration it is a field symbol at the use, which hover reads
// and which marks the use as one with no declaration (Undeclared).
func (c *checker) anonFieldRef(f FieldDef, pos Pos) *Symbol {
	if decl := c.anonFieldDeclared(f); decl != nil {
		return decl
	}
	return &Symbol{Name: f.Name, Kind: SymbolField, Pos: pos, Type: f.Type, Undeclared: true}
}

// anonFieldDeclared is anonFieldRef's symbol for a field with a known
// declaration, and nil for one without.
func (c *checker) anonFieldDeclared(f FieldDef) *Symbol {
	if decl := c.anonFieldDecl(f); decl != nil {
		return decl
	}
	if f.Line > 0 && f.File != "" && c.fa != nil && f.File != c.fa.FilePath {
		return &Symbol{
			Name:       f.Name,
			Kind:       SymbolField,
			Pos:        Pos{Line: f.Line, Col: f.Col},
			SourceFile: f.File,
			Type:       f.Type,
		}
	}
	return nil
}

// literalFieldDef is the field an anonymous literal's label f declares, of
// type ty. Its position is the label's, and its File this file's path when
// this is a user file with one: a use in another file finds the label by
// them. A label in the stdlib or the synthesized band declares no position.
func (c *checker) literalFieldDef(f ast.StructFieldVal, ty Type) FieldDef {
	def := FieldDef{Name: f.Name, Type: ty}
	if f.Line <= 0 || IsSynthesizedLine(f.Line) || c.fa == nil || IsStdlibKey(c.fa.Origin) {
		return def
	}
	def.Line, def.Col, def.File = f.Line, f.Col, c.fa.FilePath
	return def
}

// anonStructLitOf returns node as a plain anonymous struct literal (no type
// name, no spread), looking through parentheses, or nil.
// anonFieldType is the type of the field name of t, when t is non-nil and
// has one.
func anonFieldType(t *AnonStructType, name string) (Type, bool) {
	if t == nil {
		return nil, false
	}
	f, ok := scopedField(t, name)
	return f.Type, ok && f.Type != nil
}

func anonStructLitOf(node ast.Node) *ast.StructLit {
	for {
		g, ok := node.(*ast.GroupedExpr)
		if !ok {
			break
		}
		node = g.Expr
	}
	lit, ok := node.(*ast.StructLit)
	if !ok || lit.TypeName != nil || lit.Spread != nil {
		return nil
	}
	return lit
}

// typeImplementsInterface reports whether the given value type implements
// the named interface. Returns true if:
//   - the value type is itself the interface (or a type parameter / variable
//     / unknown — these are deferred to runtime),
//   - the value type's concrete name is registered as implementing the
//     interface in this file's local Impls or the project-wide union
//     (c.fa.Program().ImplIndex.Impls, built by buildProjectImplIndex over
//     filesByKey — covers stdlib + every reachable sibling).
func (c *checker) typeImplementsInterface(valTy Type, ifaceName, ifaceOrigin string, site Recording) bool {
	valTy = resolveTypeVar(valTy)
	if valTy == nil {
		return true
	}
	if dt := subtypeOf(valTy); dt != nil && dt.Inner != nil {
		// A subtype has its parent's impls, save one that makes a
		// value of its type (subtype_impls.go).
		if c.fa.subtypeLacksImplNamed(dt, ifaceName, ifaceOrigin) {
			return false
		}
		return c.typeImplementsInterface(DistinctInner(dt), ifaceName, ifaceOrigin, site)
	}
	// Universal default Debug — satisfied by every type (see the free
	// function typeImplementsInterface above and the design doc). No
	// manifest demand recorded; Debug registers eagerly/universally.
	if ifaceName == "Debug" {
		return true
	}
	if !c.closing && containsTypeVar(valTy) {
		c.openBounds = append(c.openBounds, openBound{t: valTy, meets: func(closed Type) bool {
			return c.typeImplementsInterface(closed, ifaceName, ifaceOrigin, site)
		}})
	}
	// Interface-typed values, type parameters, and type variables are
	// existentially typed — treat as "implements anything" (runtime resolves).
	switch t := valTy.(type) {
	case *InterfaceType, *TypeParam_, *TypeVar:
		return true
	case *PrimitiveType:
		if t == TypeAny || t == TypeInfallible {
			return true
		}
	}
	// Universal struct interface — satisfied structurally by every struct
	// (named or anonymous) and nothing else (see the free-function
	// typeImplementsInterface above). Checked before the concreteTypeName==""
	// rejection so anonymous structs, which have no nominal name, still qualify.
	if ifaceName == "Struct" {
		return isStructShaped(valTy)
	}
	// `Distinct` by name alone carries no type argument: any distinct type
	// that wraps a value.
	if ifaceName == "Distinct" {
		if dt, ok := valTy.(*DistinctType); ok {
			return distinctInnerOf(dt) != nil
		}
		return false
	}
	// A tuple, an anonymous struct or a function has no impls of its own
	// (structural_bounds.go).
	if implements, decided := structuralConformance(valTy, &InterfaceType{Name: ifaceName, Origin: ifaceOrigin}, func(p Type, need *InterfaceType) bool {
		return c.typeImplementsInterface(p, need.Name, need.Origin, site)
	}); decided {
		return implements
	}
	if implements, decided := structuralEqualityConformance(valTy, &InterfaceType{Name: ifaceName}, c.ownEquality, func(p Type) bool {
		return c.typeImplementsInterface(p, ifaceName, ifaceOrigin, site)
	}); decided {
		return implements
	}
	name := concreteTypeName(valTy)
	if name == "" {
		// No nominal name, so no impl to find.
		return false
	}
	// Both arms below stamp the receiver's nominal identity onto the
	// recording, for recordConformanceRecording's reason: ImplManifest is
	// keyed by bare name and the supply side has to be able to tell which
	// declaration the demand was for. See missing_impl_identity.go.
	recOrigin := OriginUnresolved
	if origin, ok := nominalOrigin(valTy); ok {
		recOrigin = origin
	}
	if !c.hasOwnImpl(valTy, ifaceOrigin, ifaceName) || !c.implReceiverMatches(valTy, ifaceName) {
		return false
	}
	c.fa.RecordManifest(name, ifaceName, site.demand(recOrigin, ifaceOrigin))
	c.recordImplReceiverBoundConformances(valTy, ifaceName, site.demand("", ""))
	return true
}

// recordConformanceRecording records the demand rec makes that t implement
// the interface ifaceName, declared at rec.IfaceOrigin (OriginUnresolved
// where the site knows only the name): an entry in the file's
// ImplManifest for a concrete type, which DetectMissingImpls reads, or a
// check of a type parameter's or an interface value's own bounds. It is
// the one recorder of a demand, which every site that demands an
// interface of a type calls: the demand at t itself (recordDemandAt),
// then what a use of t's impl asks of t's type arguments
// (recordPartDemands). Operator sites set Recording.Op so the
// missing-impl diagnostic can name the operator token.
func (c *checker) recordConformanceRecording(t Type, ifaceName string, rec Recording) {
	if c == nil || c.fa == nil || ifaceName == "" {
		return
	}
	resolved := resolveTypeVar(t)
	if v, open := resolved.(*TypeVar); open && !c.closing {
		// A variable left open here (`Display.to_string(Err("x"))`'s T)
		// is closed at a type that meets the demand (closed_vars.go): the
		// impl the demand reaches dispatches on it.
		c.openBounds = append(c.openBounds, openBound{t: v, meets: func(closed Type) bool {
			return c.typeImplementsInterface(closed, ifaceName, rec.IfaceOrigin, rec)
		}})
	}
	c.recordDemandAt(resolved, ifaceName, rec)
	c.recordPartDemands(resolved, ifaceName, rec)
}

// recordDemandAt records the demand rec makes of resolved itself
// (recordConformanceRecording): a subtype's is its base's, a tuple's
// and an anonymous struct's its parts', and a concrete type's is its
// manifest entry with the where bounds of the impl it reaches
// (recordImplReceiverBoundConformances).
func (c *checker) recordDemandAt(resolved Type, ifaceName string, rec Recording) {
	if dt := subtypeOf(resolved); dt != nil && dt.Inner != nil {
		// A subtype's demand is its base's (subtype.go), save one
		// of an interface whose impl makes a value of its type, which the
		// subtype has none of (subtype_impls.go).
		if iface := c.fa.interfaceNamed(ifaceName, rec.IfaceOrigin); subtypeLacksImpl(dt, iface) {
			if c.subtypeMissing(dt, iface) != nil {
				c.report(subtypeMakesBaseError(rec.Pos.Line, rec.Pos.Col, dt, iface, ""))
				return
			}
			// The base has no impl either: its demand names the base.
		}
		c.recordConformanceRecording(DistinctInner(dt), ifaceName, rec)
		return
	}
	if c.demandWithoutEquality(resolved, ifaceName, rec) {
		iface := &InterfaceType{Name: ifaceName}
		msg := fmt.Sprintf("no impl of `%s` for `%s` (%s)", ifaceName, resolved, requiredClause(rec))
		c.reportOnce(rec.Pos.Line, rec.Pos.Col, msg, withDeriveFix(c.boundHelp(resolved, iface), rec, ifaceName))
		return
	}
	switch r := resolved.(type) {
	case *TypeParam_:
		c.checkDefaultSelfDemand(r, ifaceName, rec)
		c.checkTypeParamDemand(r, ifaceName, rec)
		return
	case *InterfaceType:
		if r.DefaultSelf {
			c.checkDefaultSelfDemand(r, ifaceName, rec)
		} else {
			c.checkExistentialDemand(r, ifaceName, rec)
		}
		return
	case *ConjunctionType:
		c.checkExistentialDemand(r, ifaceName, rec)
		return
	case *TypeVar:
		return
	}
	// A tuple or anonymous struct implements std's interfaces through its
	// parts, so the demand is the parts' (structural_bounds.go).
	if demands, meets, decided := structuralDemands(resolved, &InterfaceType{Name: ifaceName, Origin: rec.IfaceOrigin}); decided && meets {
		for _, d := range demands {
			part := rec
			part.IfaceOrigin = d.iface.Origin
			c.recordConformanceRecording(d.t, d.iface.Name, part)
		}
		return
	}
	if _, fn := resolved.(*FuncType); fn && ifaceName == "Display" {
		// A function value has no Display (display_structural.go).
		c.reportOnce(rec.Pos.Line, rec.Pos.Col, functionNotDisplay(resolved)+deriveVia(rec), withDeriveFix("", rec, ifaceName))
		return
	}
	if ifaceName == "Equatable" || ifaceName == "Hashable" {
		// A declared type with equality and no impl of its own meets the
		// interface structurally: there is no impl to demand.
		if implements, decided := structuralEqualityConformance(resolved, &InterfaceType{Name: ifaceName}, c.ownEquality, func(Type) bool { return true }); decided && implements {
			return
		}
	}
	if kind, unorderable := orderingUnsupportedKind(resolved); unorderable && ifaceName == "Comparable" {
		// A tuple or anonymous struct has no declaration to hang an `impl
		// Comparable` on and no nominal name for the manifest, so a demand
		// for one (`List.compare` over a List of tuples, `Iter.sort` of
		// them, `Comparable.compare` on two) would be dropped here and
		// found missing only when the program ran. The ordering operator
		// reports its own operand; this reports every other route.
		msg := fmt.Sprintf("no impl of `Comparable` for `%s`%s; %s types cannot implement `Comparable`", resolved, deriveVia(rec), kind)
		c.reportOnce(rec.Pos.Line, rec.Pos.Col, msg, withDeriveFix("", rec, ifaceName))
		return
	}
	if name := concreteTypeName(resolved); name != "" {
		if c.implementsOnlyByConstruction(resolved, ifaceName, rec.IfaceOrigin) {
			// Only an opaque type's provided `OptionFrom` would meet the
			// demand, and it counts only in the type's file
			// (opaque_bounds.go).
			c.constructionDemandError(resolved, ifaceName, rec)
			return
		}
		// The demand's nominal identity. ImplManifest is keyed by bare name,
		// so without this a demand for calendar.Error is indistinguishable
		// from one for random.Error and DetectMissingImpls lets the first
		// borrow the second's conformance. See missing_impl_identity.go.
		if origin, ok := nominalOrigin(resolved); ok {
			rec.TypeOrigin = origin
		}
		c.fa.RecordManifest(name, ifaceName, rec)
		c.recordImplReceiverBoundConformances(resolved, ifaceName, rec)
	}
}

// demandWithoutEquality reports whether the demand rec makes that t
// implement Equatable or Hashable is an error recordConformanceRecording
// reports at the demand: t is or holds a function, an Iter or a handle
// outside the fields of a declared type (noEqualityPartWith), so no impl
// meets it. The manifest judges a demand by the type's name, which finds
// std's `impl Equatable for List<T>` for a List<(Int) -> Int>, and keeps
// none for a function: `[inc] in [[inc]]` meets List's `T: Equatable` at
// no List<(Int) -> Int>. A declared type's fields are not searched: the
// manifest reports a declared type with no impl by name, with its own
// help. `==` reports its own operand (noEqualityMessage), and a call
// reports a bound of its callee itself (boundsCheckedByCall).
func (c *checker) demandWithoutEquality(t Type, ifaceName string, rec Recording) bool {
	if ifaceName != "Equatable" && ifaceName != "Hashable" || rec.Kind == RecordingKindEqualityOperator || c.boundsCheckedByCall {
		return false
	}
	return c.holdsNoEqualityOutsideDeclaredTypes(t)
}

// recordImplReceiverBoundConformances records, for each bound of the impl of
// ifaceName that concrete matches, the demand at the type argument it binds,
// at rec's site and with rec's operator and provenance. `==` and a key
// ask no impl of the type they compare (RecordingKindEqualityOperator), and
// an impl that answers by the type's shape (ImplAsksParts) asks the same of
// the parts its bounds of the interface itself name, the bound a derive
// implies. Any other bound is a where bound's ordinary demand: an impl that
// writes a body asks it as any use of it does, so `a == a` over a
// `Measure<Bare>` whose `impl Equatable` says `where P: Unit2` reports
// Bare's missing Unit2, and so does `h == h` over a `Hold<Bare>` whose
// derive says `where T: Unit2`.
func (c *checker) recordImplReceiverBoundConformances(concrete Type, ifaceName string, rec Recording) {
	if c == nil || concrete == nil || ifaceName == "" {
		return
	}
	info := implOfReceiver(concrete, ifaceName, c.implsContext(), c.implTypeArgsContext())
	if info == nil || info.Receiver == nil {
		return
	}
	subs := map[*TypeParam_]Type{}
	if unifyFull(info.Receiver, concrete, subs, c.implsContext(), c.implTypeArgsContext()) != nil {
		return
	}
	byShape := ImplAsksParts(info.Block)
	for tp, boundConcrete := range subs {
		for _, b := range tp.Bounds {
			c.checkExistentialBound(boundConcrete, b, rec)
			bound := rec
			bound.TypeOrigin, bound.IfaceOrigin = OriginUnresolved, b.Origin
			if b.Name != ifaceName {
				// A bound of another interface than the demand's is the
				// step a report of its miss names (implBoundNote): the
				// demand of Display at a Measure<Bare> asks Unit2 of Bare.
				bound.Bound = ImplBound{Receiver: info.Receiver.String(), Iface: ifaceName, Param: tp.Name_, Bound: b.String()}
			}
			if bound.Kind == RecordingKindEqualityOperator && (!byShape || b.Name != ifaceName) {
				bound.Kind, bound.Op = RecordingKindGenericBoundCheck, ""
			}
			c.recordConformanceRecording(boundConcrete, b.Name, bound)
		}
	}
}

// recordInterfaceConformanceFromParam walks `paramTy` looking for any
// *InterfaceType node. For each interface position, if the corresponding
// position in `argTy` is a concrete type, records (concrete, iface) in
// the file's ImplManifest. This is the generic-call counterpart to the
// concrete-arg-into-interface-param recording argMatchesParam performs
// for monomorphic calls — needed because checkGenericCall bypasses
// argMatchesParam and unifies directly, leaving the manifest entry
// unrecorded for the most common shape (`Iter.reduce(s: String, ...)`
// where reduce's first param is the bare interface `Iter<T>`).
//
// Top-level shape only (paramTy is *InterfaceType): record (argTy,
// iface). Container shapes (`List<Iter<T>>` etc.) aren't on any
// stdlib API today; if they arise, extend this helper to descend into
// matching positions of paramTy / argTy in lockstep.
func (c *checker) recordInterfaceConformanceFromParam(argTy, paramTy Type, site Recording) {
	if c == nil || c.fa == nil || paramTy == nil || argTy == nil {
		return
	}
	if iface, ok := paramTy.(*InterfaceType); ok {
		c.recordBoundConformance(argTy, iface.Name, iface.Origin, site)
	}
}

// recordBoundConformance is recordConformanceRecording for a demand of the
// interface ifaceOrigin declares, made by site.
func (c *checker) recordBoundConformance(t Type, ifaceName, ifaceOrigin string, site Recording) {
	c.recordConformanceRecording(t, ifaceName, site.demand("", ifaceOrigin))
}

// recordPartDemands records, for a demand of Debug, Display, Equatable,
// Hashable or Comparable at resolved, the demand of the same interface at
// each of its type arguments where a use of resolved's impl asks it of
// them (ImplAsksParts): a type with no impl, a derive that writes no
// function, and std's containers, whose impls compare, hash, order and
// render every element. A block that writes a body asks only its where
// bounds, which recordDemandAt recorded at the arguments they bind. A
// demand of the whole that is already its one error (demandWithoutEquality)
// asks nothing more.
//
// The *DistinctType arm covers a generic `host type` / `opaque type`, which
// is how `Vector<T>` and `Set<T>` are declared: `["a"] < ["b"]` and
// `Iter.sort([["a"], ["b"]])` reach Comparable at String through it. Only
// TypeArgs are walked, not Inner: a newtype's impl delegating to its
// representation is a different rule, and widening the demand set is how a
// recorded pair with no impl becomes a false DetectMissingImpls report.
func (c *checker) recordPartDemands(resolved Type, ifaceName string, rec Recording) {
	if !boundConformanceRecurses(ifaceName) || c.demandWithoutEquality(resolved, ifaceName, rec) || !c.implAsksPartsAt(resolved, ifaceName, rec.IfaceOrigin) {
		return
	}
	var parts []Type
	switch ty := resolved.(type) {
	case *ListType:
		parts = []Type{ty.Elem}
	case *MapType:
		parts = []Type{ty.Key, ty.Val}
	case *EnumType:
		parts = ty.TypeArgs
	case *StructType:
		parts = ty.TypeArgs
	case *DistinctType:
		if isRegexType(ty) {
			// `Regex<C>`'s C is phantom: no impl of Regex reads a C
			// (regex_literal.go).
			return
		}
		if _, route := isRouteType(ty); route {
			// So is `Route<P>`'s P: a route holds its text, and only the
			// functions bounded by ParseFields read P.
			return
		}
		parts = ty.TypeArgs
	}
	for _, p := range parts {
		c.recordConformanceRecording(p, ifaceName, rec)
	}
}

func boundConformanceRecurses(ifaceName string) bool {
	switch ifaceName {
	case "Debug", "Display", "Equatable", "Hashable", "Comparable":
		return true
	default:
		return false
	}
}

// interfacesDeclaringMethod returns the interfaces `typeName` impl, this
// file's registry binds and whose contract declares a method `method`:
// required methods and defaults (open or final) count; inherent ops do not
// (they aren't contract methods, so they're absent from
// InterfaceType.Methods). Backs type-qualified resolution of inherited
// defaults (spec §12) and the *Function Name Collisions* ambiguity check
// when two implemented interfaces declare the same method name.
//
// Each interface is its identity (interfacesImplementedBy), and it counts
// here only where this file's binding of its name is that declaration
// (visibleInterface): a file's own `Show` is not `a.Show`, which
// interfacesWritingMethod reads from its own file.
//
// origin is the receiver's declaring origin. An interface counts only when
// the receiver supplies it by its own declaration (suppliesOrigin): a
// program's `enum Weekday` gets no `option_from` from another file's
// `impl OptionFrom<Int> for Weekday`. OriginUnresolved keeps the bare-name
// answer.
func (c *checker) interfacesDeclaringMethod(typeName, origin, method string) []ifaceIdentity {
	var out []ifaceIdentity
	for _, id := range c.fa.interfacesImplementedBy(typeName, origin) {
		if it := c.visibleInterface(id); it != nil && interfaceMethodFuncType(it, method) != nil {
			out = append(out, id)
		}
	}
	return out
}

// visibleInterface is the declaration this file's registry binds id's name
// to, where that is id's declaration, else nil. An id of no recorded origin
// takes the binding whatever it is.
func (c *checker) visibleInterface(id ifaceIdentity) *InterfaceType {
	it, ok := c.reg.Lookup(id.Name).(*InterfaceType)
	if !ok || it == nil || !sameNominalIdentity(it.Origin, it.Name, id.Origin, id.Name) {
		return nil
	}
	return it
}

// interfacesWritingMethod is interfacesDeclaringMethod widened to the
// interfaces this file does not name: an impl in a third file, of an
// interface this file never imported or binds its name to another
// declaration of, still gives `Type.method` a second meaning. Such an
// interface counts when its declaration declares the method, read in its
// own file (implementedInterface), or, where that cannot be read, when an
// impl of it for this receiver writes the method, the receiver compared by
// its declaring module (QualifiedReceiver) so another file's same-named
// type does not.
//
// A declared method counts with a body the impl leaves unwritten: the
// receiver inherits that default, and spec §12 *Item kinds* makes an
// inherited default reachable through the type exactly as a function the
// impl writes is, with no import of the interface (`Square.describe(sq)`
// beside `Square.area(sq)`).
//
// Every type implements Debug (spec §12 *Display and Debug*), so Debug
// counts for every declared type whether a block of it exists or not:
// `Point.inspect(p)` names Debug's function for a type with no impl, and
// the call is answered by the type's shape (noImplUse), as
// `Debug.inspect(p)` is (universalDebugFor).
func (c *checker) interfacesWritingMethod(typeName, origin, method string) []ifaceIdentity {
	out := c.interfacesDeclaringMethod(typeName, origin, method)
	if id, ok := c.universalDebugFor(typeName, method); ok && !slices.ContainsFunc(out, func(o ifaceIdentity) bool {
		return o.Name == id.Name && (o.Origin == id.Origin || o.Origin == OriginUnresolved)
	}) {
		out = append(out, id)
	}
	idx := c.fa.Program().ImplIndex
	if idx == nil {
		sortIfaceIdentities(out)
		return out
	}
	seen := map[ifaceIdentity]bool{}
	for _, id := range out {
		seen[id] = true
	}
	qualified := qualifyReceiver(c.fa, typeName, nil, c.fa.Program().entryOrigin())
	for _, id := range c.fa.interfacesImplementedBy(typeName, origin) {
		if seen[id] || c.visibleInterface(id) != nil {
			// interfacesDeclaringMethod asked this one's own declaration.
			continue
		}
		writes := false
		if it := c.implementedInterface(typeName, id); it != nil {
			writes = interfaceMethodFuncType(it, method) != nil
		} else {
			for _, fn := range idx.IfaceMethodImpls[id.Name][method] {
				if fn == nil || idx.ReceiverOf(fn) != typeName {
					continue
				}
				if !c.fa.sameReceiver(typeName, qualified, idx.QualifiedReceiver[fn]) {
					continue
				}
				writes = true
				break
			}
		}
		if writes {
			seen[id] = true
			out = append(out, id)
		}
	}
	sortIfaceIdentities(out)
	return out
}

// universalDebugFor is std's Debug, by its identity, when typeName names
// a declared type in this file's registry (no interface, which qualifies
// its own functions) and Debug declares method: every type implements
// Debug, with a block of it or by its shape.
func (c *checker) universalDebugFor(typeName, method string) (ifaceIdentity, bool) {
	if stdDebugDecl == nil || interfaceMethodFuncType(stdDebugDecl, method) == nil {
		return ifaceIdentity{}, false
	}
	switch c.reg.Lookup(typeName).(type) {
	case nil, *InterfaceType, *ConjunctionType:
		return ifaceIdentity{}, false
	}
	return ifaceIdentity{Origin: stdDebugDecl.Origin, Name: stdDebugDecl.Name}, true
}

// implementedInterface is the declaration of id, an interface typeName
// implements: read in id's declaring file, or, where no impl recorded which
// declaration id is, the one this file names, else the one the impl's own
// file names (FileAnalysis.unimportedInterface), else std's, which
// `String.contains?` reaches in a std file that binds no `Contains` and
// whose impl writes only `host fn`s.
func (c *checker) implementedInterface(typeName string, id ifaceIdentity) *InterfaceType {
	if id.Origin != OriginUnresolved {
		it, _ := c.fa.interfaceDeclaredAt(id.Origin, id.Name)
		return it
	}
	if visible, ok := c.reg.Lookup(id.Name).(*InterfaceType); ok && visible != nil {
		return visible
	}
	if it, _ := c.fa.unimportedInterface(typeName, id.Name, ""); it != nil {
		return it
	}
	for _, info := range lookupImplTypeArgSets(typeName, id.Name, c.implTypeArgSetsContext()) {
		if info == nil {
			continue
		}
		if mod, isStd := strings.CutPrefix(info.Origin, "std/"); isStd {
			if scope := c.fa.Program().StdlibModuleScopes[mod]; scope != nil {
				if sym := scope.Lookup(id.Name); sym != nil {
					if it, ok := sym.Type.(*InterfaceType); ok {
						return it
					}
				}
			}
		}
	}
	return nil
}

// sortIfaceIdentities orders ids by name, then by declaring origin.
func sortIfaceIdentities(ids []ifaceIdentity) {
	sort.Slice(ids, func(i, j int) bool {
		if ids[i].Name != ids[j].Name {
			return ids[i].Name < ids[j].Name
		}
		return ids[i].Origin < ids[j].Origin
	})
}

// lookupTypeMethodSymbol resolves an impl-block method symbol for
// `Type.method` access. Checks the per-file type-method table first (covers
// same-file methods, including module-private ones) then the project-level
// table (cross-module public methods — e.g. stdlib `List.first`,
// `String.to_string`). Returns nil when the type has no such method. The
// returned symbol carries the impl method's resolved type (hover) and source
// position (go-to-def).
//
// `origin` is the build key of the module that declared the RECEIVER type, as
// resolved at the call site. When it is known, the identity-keyed project table
// answers first: `TypeMethods` is keyed by bare receiver name, so std/calendar
// and std/random both deposit an `Error.to_string` into one slot
// and whichever the union loop's map iteration reached first wins — the same
// source resolving to a different module's method on a different run. Passing
// OriginUnresolved (a receiver whose declaration could not be established, or
// an index that never ran PopulateTypeMethodIdentities) falls through to the
// bare table and behaves exactly as before.
//
// Recording wrapper over resolveTypeMethodSymbol. The split exists because
// checkTaggedString has to ASK this procedure which `from_fragments` the
// desugared `<Tag>.from_fragments([…])` would reach, purely to compare it with
// the `(Literal, Tag)` handler the literal site is contracted by — a question,
// not a resolution, so it must not deposit a provider record for a call the
// program never makes. Two entry points onto ONE rule; a second copy of the
// rule is what the split avoids.
func (c *checker) lookupTypeMethodSymbol(typeName, method, origin string) *Symbol {
	sym, from := c.resolveTypeMethodSymbol(typeName, method, origin)
	switch from {
	case typeMethodByIdentity:
		// A genuinely cross-module answer: record the provider so the runtime
		// type-method bridge force-loads it. `byIdentity == local` is this
		// file's OWN method reached by a better key — no boundary was crossed,
		// and recording a provider there asks the bridge to load the module
		// currently being evaluated. Measured: without this arm the tour
		// doctest's `Dog.speak(rex)` sent the bridge after "main" and failed
		// `no project root set; cannot resolve imports`. The bare path
		// encoded the same intent as `key != ""`, which does not hold when
		// the entry's build key is a real name.
		c.recordTypeMethodModuleByIdentity(origin, typeName, method)
	case typeMethodByName:
		// Cross-module resolution: record the provider module so the
		// runtime type-method bridge force-loads it before main (the
		// method's module may not be in the entry's import closure).
		c.recordTypeMethodModule(typeName, method)
	}
	return sym
}

// importedNothing reports whether name is bound at module scope by an
// import that resolved to no symbol: one from a module that does not exist
// or that exports no such name. The import reports the failure.
func (c *checker) importedNothing(name string) bool {
	if c.fa.ModuleScope == nil {
		return false
	}
	sym := c.fa.ModuleScope.Lookup(name)
	if sym == nil || sym.Resolved != nil || sym.Kind != SymbolBinding {
		return false
	}
	_, imported := sym.Node.(*ast.ImportStmt)
	return imported
}

// UndefinedTypeOrVariantCode tags the error for a capitalized name used as
// a value that names no type and no variant in scope. Its one argument is
// the name.
const UndefinedTypeOrVariantCode = "undefined-type-or-variant"

// undefinedTypeOrVariant is the error that n names no type and no variant.
func (c *checker) undefinedTypeOrVariant(n *ast.TypeIdent) TypeError {
	return TypeError{
		Line:    n.Line,
		Col:     n.Col,
		Message: "undefined type or variant '" + n.Name + "'",
	}.coded(UndefinedTypeOrVariantCode, n.Name).WithHint(c.undefinedTypeHint(n.Name, n.Line, n.Col))
}

// reportedUndefinedOwner reports whether checking ident, the owner of a
// type-qualified access, reported it as a name the file does not bind.
func (c *checker) reportedUndefinedOwner(ident *ast.TypeIdent) bool {
	for i := len(c.errors) - 1; i >= 0; i-- {
		if e := c.errors[i]; e.Line == ident.Line && e.Col == ident.Col && e.Code == UndefinedTypeOrVariantCode {
			return true
		}
	}
	return false
}

// fileDeclaresOtherType reports whether the checked file declares its own
// type named typeName while origin, the receiver's declaring module, is
// another: the file's impls on that name are then its own type's.
func (c *checker) fileDeclaresOtherType(typeName, origin string) bool {
	if origin == OriginUnresolved || c.fa.ModuleScope == nil {
		return false
	}
	sym := c.fa.ModuleScope.Lookup(typeNameHead(typeName))
	if sym == nil || sym.Resolved != nil {
		return false
	}
	declared := declaringOriginOfType(c.fa, typeNameHead(typeName), nil)
	return declared != "" && declared != origin
}

// typeMethodSource names which table answered a type-method resolution. Only
// lookupTypeMethodSymbol acts on it; it exists so the recording lives in one
// place instead of being duplicated into every caller that needs the answer.
type typeMethodSource int

const (
	typeMethodUnresolved typeMethodSource = iota
	typeMethodByIdentity
	typeMethodLocal
	typeMethodByName
)

// resolveTypeMethodSymbol is lookupTypeMethodSymbol's answer with no side
// effects, plus which table supplied it.
func (c *checker) resolveTypeMethodSymbol(typeName, method, origin string) (*Symbol, typeMethodSource) {
	if c == nil || c.fa == nil {
		return nil, typeMethodUnresolved
	}
	// Identity first, and that ordering is the fix. The visible table is
	// bare-keyed too: it reaches the public functions of every user module
	// the file imports, so two SIBLING modules each declaring `Error` answer
	// one `Error.to_string` lookup with whichever import comes first.
	// Measured: leaving the per-file probe first resolved `beta.Error.to_string`
	// to alpha's method with the origin correctly in hand, which is the original
	// defect one table over.
	idx := c.fa.Program().ImplIndex
	byIdentity := idx.LookupTypeMethodByIdentity(origin, typeName, method)
	if byIdentity != nil && !byIdentity.IsImplMethod && !c.fa.Sees(byIdentity) {
		// The index holds every module's internal functions too, and a file
		// reaches only those its module's files may name.
		byIdentity = nil
	}
	local := c.fa.LookupVisibleTypeMethod(typeName, method)
	// The file's own impl of the method wins: the identity index keeps one
	// function per receiver and name, so with two files each implementing
	// their own same-named interface for `List<Int>`, it answers one file's
	// `List.size` with the other's.
	// It answers only for the receiver its impl header names: under a block
	// import of std's `Duration`, the file's own `struct Duration` and its
	// `Duration.seconds` are not the receiver.
	ownImpl := local != nil && local.SourceFile != "" && local.SourceFile == c.fa.FilePath &&
		!c.fileDeclaresOtherType(typeName, origin)
	if byIdentity != nil && byIdentity != local && !ownImpl {
		return byIdentity, typeMethodByIdentity
	}
	// A receiver whose declaring module is known is never answered by
	// another module's same-named type: a program's own `interface Html`
	// or `struct Url` is not std's, and `Html.to_html` on it must not reach
	// std/html's impl through the bare-name tables below.
	if idx.foreignTypeMethod(local, origin) {
		local = nil
	}
	// Then the per-file table, which still owns what the project index
	// deliberately excludes: a private inherent method, reachable only from
	// its own file and so never ambiguous by module.
	if local != nil {
		return local, typeMethodLocal
	}
	if idx == nil {
		return nil, typeMethodUnresolved
	}
	if byName, ok := idx.TypeMethods[typeName]; ok {
		if sym := byName[method]; sym != nil && !idx.foreignTypeMethod(sym, origin) && (sym.IsImplMethod || c.fa.Sees(sym)) {
			return sym, typeMethodByName
		}
	}
	return nil, typeMethodUnresolved
}

// receiverOriginForReceiver resolves the declaring module of the type a call
// site's receiver spelling names, for lookupTypeMethodSymbol's identity key.
//
// Two sources, in this order, because neither covers both spellings — measured,
// not assumed:
//
//   - The REFERENCE the builder recorded for a file-qualified owner
//     (`calendar.Error`, `beta.Error`). This is the only source that answers for
//     a SIBLING module: the type registry does not bind the dotted spelling of a
//     sibling's type, so a registry-only version resolved `beta.Error` through
//     the bare name `Error` and picked whichever sibling that happened to hit —
//     reproducing the very defect one level down. `namespaceQualifiedTypeName`
//     reads the same table for the same reason.
//   - The type REGISTRY, by the spellings the caller already computed. This
//     covers the base form under a selective import (`import std::calendar.Error`
//     then `Error.to_string`), where there is no dotted owner to reference.
//
// Returns OriginUnresolved for a primitive, a type parameter, or a name that
// resolves to nothing — every one of which must fall back to the bare table
// rather than refuse.
func (c *checker) receiverOriginForReceiver(object ast.Node, names ...string) string {
	if c == nil || c.fa == nil {
		return OriginUnresolved
	}
	if fa, ok := object.(*ast.FieldAccess); ok && fa.Field != nil {
		sym := c.fa.References[Pos{Line: fa.Field.Line, Col: fa.Field.Col}]
		for sym != nil && sym.Resolved != nil {
			sym = sym.Resolved
		}
		if sym != nil {
			if origin, ok := nominalOrigin(sym.Type); ok && origin != OriginUnresolved {
				return origin
			}
		}
	}
	if ti, ok := object.(*ast.TypeIdent); ok && ti.Col < 0 {
		// A subtype literal's check call (subtypeCheckCall), whose
		// owner is the declaration it recorded, whatever this file binds
		// the name to.
		if sym := c.fa.References[Pos{Line: ti.Line, Col: ti.Col}]; sym != nil {
			if origin, ok := nominalOrigin(sym.Type); ok && origin != OriginUnresolved {
				return origin
			}
		}
	}
	if c.reg == nil {
		return OriginUnresolved
	}
	for _, name := range names {
		if name == "" {
			continue
		}
		if origin, ok := nominalOrigin(c.reg.Lookup(name)); ok && origin != OriginUnresolved {
			return origin
		}
	}
	return OriginUnresolved
}

func (c *checker) lookupTypeOnceSymbol(typeName, name string) *Symbol {
	if c == nil || c.fa == nil || c.fa.ModuleScope == nil {
		return nil
	}
	sym := c.fa.ModuleScope.Lookup(typeName)
	if sym == nil {
		return nil
	}
	if sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Members == nil {
		return nil
	}
	member := sym.Members[name]
	if member == nil || member.Kind != SymbolOnce {
		return nil
	}
	return member
}

// ownerOnceSymbol finds an owner-level `once` the module-scope lookup above
// misses. A file-qualified owner (`other.Policy.default`) is resolved through
// the type symbol the checker recorded for the owner's own name, and its
// public members answer. A bare owner (`Policy.secret`) may name a private
// binding declared in this file, which spec §14 *Visibility* makes visible here.
func (c *checker) ownerOnceSymbol(object ast.Node, name string) *Symbol {
	switch o := object.(type) {
	case *ast.FieldAccess:
		if o.Field == nil {
			return nil
		}
		owner := c.fa.References[Pos{Line: o.Field.Line, Col: o.Field.Col}]
		for owner != nil && owner.Resolved != nil {
			owner = owner.Resolved
		}
		if owner == nil {
			return nil
		}
		switch owner.Kind {
		case SymbolStruct, SymbolEnum, SymbolType:
		default:
			return nil
		}
		if member := owner.Members[name]; member != nil && member.Kind == SymbolOnce {
			return member
		}
	case *ast.TypeIdent:
		return c.fileTypeOnceSymbol(o.Name, name)
	}
	return nil
}

// fileTypeOnceSymbol is the owner-level `once` this file declares in an
// inherent `impl owner` block, public or private.
func (c *checker) fileTypeOnceSymbol(owner, name string) *Symbol {
	if c.ownTypeOnces == nil {
		c.ownTypeOnces = map[string]map[string]*Symbol{}
		for _, sym := range c.fa.Definitions {
			if sym == nil || sym.Kind != SymbolOnce || sym.OwningType == "" {
				continue
			}
			if _, ok := sym.Node.(*ast.OnceBinding); !ok {
				continue
			}
			byName := c.ownTypeOnces[sym.OwningType]
			if byName == nil {
				byName = map[string]*Symbol{}
				c.ownTypeOnces[sym.OwningType] = byName
			}
			// A redeclared `once` is an error; the first declared answers,
			// whatever order the map yields them in.
			if prior := byName[sym.Name]; prior == nil || earlierDeclaration(sym, prior) {
				byName[sym.Name] = sym
			}
		}
	}
	return c.ownTypeOnces[owner][name]
}

func (c *checker) sameOwnerBareCallType(ident *ast.Ident) (Type, bool) {
	if c == nil || ident == nil {
		return nil, false
	}
	// Lexical resolution has already identified locals and ordinary file
	// declarations. An enclosing receiver must not replace that binding.
	if sym := c.fa.References[Pos{Line: ident.Line, Col: ident.Col}]; sym != nil {
		for sym.Resolved != nil {
			sym = sym.Resolved
		}
		if sym.OwningType == "" && sym.Kind != SymbolInterfaceMethod {
			return nil, false
		}
	}
	if c.currentInterface != "" {
		if ft, ok := c.sameInterfaceDefaultBareCallType(ident); ok {
			return ft, true
		}
	}
	if c.selfTypeName == "" {
		return nil, false
	}
	selfOrigin := c.receiverOriginForReceiver(nil, c.selfTypeName)
	providers := c.interfacesDeclaringMethod(c.selfTypeName, selfOrigin, ident.Name)
	if len(providers) >= 2 {
		shown := shownInterfaces(providers)
		c.addError(ident.Line, ident.Col, fmt.Sprintf(
			"bare same-owner call '%s(...)' is ambiguous: type '%s' impl %s, which each declare '%s' — qualify by interface, e.g. '%s.%s(...)'",
			ident.Name, c.selfTypeName, quoteNames(shown), ident.Name, shown[0], ident.Name))
		return nil, true
	}
	pos := Pos{Line: ident.Line, Col: ident.Col}
	if sym := c.lookupTypeMethodSymbol(c.selfTypeName, ident.Name, selfOrigin); sym != nil {
		c.fa.References[pos] = sym
		if sym.Type != nil {
			return sym.Type, true
		}
	}
	if len(providers) == 1 {
		if it := c.visibleInterface(providers[0]); it != nil {
			if ft := interfaceMethodFuncType(it, ident.Name); ft != nil {
				return ft, true
			}
		}
	}
	return nil, false
}

func (c *checker) sameInterfaceDefaultBareCallType(ident *ast.Ident) (Type, bool) {
	if c.currentInterface == "" {
		return nil, false
	}
	it, ok := c.reg.Lookup(c.currentInterface).(*InterfaceType)
	if !ok || it == nil {
		return nil, false
	}
	ft := interfaceDefaultMethodFuncType(it, ident.Name)
	if ft == nil {
		return nil, false
	}
	if sym := c.lookupInterfaceMethodSymbol(c.currentInterface, ident.Name); sym != nil {
		pos := Pos{Line: ident.Line, Col: ident.Col}
		c.fa.References[pos] = sym
		// `compare(b, a)` in Comparable's `min` is for the type the default
		// runs for: the default's `self`, which each instance binds.
		c.recordCallSelf(pos, it.SelfParam)
	}
	return ft, true
}

func interfaceDefaultMethodFuncType(iface *InterfaceType, name string) *FuncType {
	ft := interfaceMethodFuncType(iface, name)
	if ft == nil || iface == nil || iface.SelfParam == nil {
		return ft
	}
	subs := map[*TypeParam_]Type{iface.SelfParam: interfaceSelfType(iface)}
	params := make([]Type, len(ft.Params))
	for i := range ft.Params {
		params[i] = Substitute(ft.Params[i], subs)
	}
	cp := *ft
	cp.Params = params
	cp.Return = Substitute(ft.Return, subs)
	return &cp
}

// interfaceSelfType is the type of a `self` value inside one of iface's
// default bodies: iface at its own parameters, marked DefaultSelf.
func interfaceSelfType(iface *InterfaceType) Type {
	if iface == nil {
		return nil
	}
	self := interfaceAtOwnParams(iface)
	self.DefaultSelf = true
	return self
}

// interfaceAtOwnParams is iface applied to its own type parameters
// (`Iter<T>` in `interface Iter<T>`): the bound a call of one of its
// functions holds `self` to (solveInterfaceArgs).
func interfaceAtOwnParams(iface *InterfaceType) *InterfaceType {
	args := make([]Type, len(iface.TypeParamDefs))
	for i, d := range iface.TypeParamDefs {
		args[i] = d
	}
	return &InterfaceType{
		Origin:        iface.Origin,
		Name:          iface.Name,
		Methods:       iface.Methods,
		TypeParams:    iface.TypeParams,
		TypeParamDefs: iface.TypeParamDefs,
		TypeArgs:      args,
		SelfParam:     iface.SelfParam,
	}
}

func (c *checker) lookupInterfaceMethodSymbol(interfaceName, method string) *Symbol {
	if c == nil {
		return nil
	}
	return interfaceMemberIn(c.fa, interfaceName, method)
}

// interfaceMemberIn is the symbol of the function method that the interface
// fa's scope names interfaceName declares, or nil.
func interfaceMemberIn(fa *FileAnalysis, interfaceName, method string) *Symbol {
	if fa == nil || fa.ModuleScope == nil {
		return nil
	}
	sym := fa.ModuleScope.Lookup(interfaceName)
	if sym == nil {
		return nil
	}
	for sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym.Kind != SymbolInterface || sym.Members == nil {
		return nil
	}
	return sym.Members[method]
}

func quoteNames(names []string) string {
	quoted := make([]string, len(names))
	for i, name := range names {
		quoted[i] = "'" + name + "'"
	}
	return strings.Join(quoted, " and ")
}

// recordTypeMethodModule adds the provider module path of a cross-module
// type-promoted method to the file's TypeMethodModules demand set, so the
// runtime bridge force-loads it. No-op when the provider is the entry ("").
func (c *checker) recordTypeMethodModule(typeName, method string) {
	if c.fa == nil || c.fa.Program().ImplIndex == nil || c.fa.Program().ImplIndex.TypeMethodModule == nil {
		return
	}
	byName, ok := c.fa.Program().ImplIndex.TypeMethodModule[typeName]
	if !ok {
		return
	}
	path, ok := byName[method]
	if !ok || path == "" {
		return
	}
	if c.fa.TypeMethodModules == nil {
		c.fa.TypeMethodModules = make(map[string]bool)
	}
	c.fa.TypeMethodModules[path] = true
}

// recordTypeMethodModuleByIdentity is recordTypeMethodModule for the identity
// path. It must follow the SYMBOL the identity key selected: the bare
// TypeMethodModule slot names whichever module won the collapsed contest, so
// reusing it would force-load std/random for a call that resolved to
// std/calendar's method — the original defect displaced one table sideways.
func (c *checker) recordTypeMethodModuleByIdentity(origin, typeName, method string) {
	if c.fa == nil || c.fa.Program().ImplIndex == nil {
		return
	}
	path := c.fa.Program().ImplIndex.TypeMethodModuleByIdentity[TypeMethodKey{
		Origin: origin, Type: typeName, Method: method,
	}]
	if path == "" {
		return
	}
	if c.fa.TypeMethodModules == nil {
		c.fa.TypeMethodModules = make(map[string]bool)
	}
	c.fa.TypeMethodModules[path] = true
}

// attachDispatchImpl records, on the call-site method-name reference of
// an interface-qualified call (`Display.to_string(x)`), the single
// concrete impl FuncDef the call statically dispatches to — when the
// receiver type is concrete and the resolution is unambiguous. The LSP
// reads Symbol.DispatchImpl to make go-to-def land on the impl (and
// hover render it) rather than the abstract interface method. Stores the
// target on a per-call-site PROXY copy so the shared interface-method
// symbol (reused across every call site) never accumulates one site's
// target. No-op when there is no concrete single impl — go-to-def/hover
// then fall back to the interface contract. The impl is one of iface's
// declaration, by its origin: `b.Show.show(u)` records no impl of a's Show.
func (c *checker) attachDispatchImpl(fa *ast.FieldAccess, iface *InterfaceType, concrete Type) {
	if c == nil || c.fa == nil || c.fa.Program().ImplIndex == nil || fa.Field == nil || iface == nil {
		return
	}
	var impl ast.ImplMethodDecl
	if fn := resolveConcreteImpl(c.fa.Program(), iface.Name, iface.Origin, fa.Field.Name, concrete); fn != nil {
		impl = fn
	} else if ext := resolveConcreteImplExtern(c.fa.Program(), iface.Name, iface.Origin, fa.Field.Name, concrete); ext != nil {
		impl = ext
	}
	if impl == nil || !c.fa.implOfOwnType(impl, iface.Name, iface.Origin, concrete) {
		return
	}
	fieldPos := Pos{Line: fa.Field.Line, Col: fa.Field.Col}
	existing, ok := c.fa.References[fieldPos]
	if !ok || existing == nil {
		return
	}
	proxy := *existing
	proxy.DispatchImpl = impl
	proxy.DispatchReceiver = concrete
	c.fa.References[fieldPos] = &proxy
}

func (c *checker) attachDispatchImplForInterfaceKey(fa *ast.FieldAccess, ifaceName, ifaceKey string, concrete Type) {
	if c == nil || c.fa == nil || fa.Field == nil || ifaceKey == "" {
		return
	}
	impl := c.resolveImplForInterfaceKey(ifaceName, ifaceKey, fa.Field.Name, concrete)
	if impl == nil {
		return
	}
	fieldPos := Pos{Line: fa.Field.Line, Col: fa.Field.Col}
	existing, ok := c.fa.References[fieldPos]
	if !ok || existing == nil {
		return
	}
	proxy := *existing
	proxy.DispatchImpl = impl
	proxy.DispatchReceiver = concrete
	c.fa.References[fieldPos] = &proxy
}

func (c *checker) attachBareDispatchImplForInterfaceKey(ident *ast.Ident, ifaceName, ifaceKey string, concrete Type) {
	if c == nil || c.fa == nil || ident == nil || ifaceKey == "" {
		return
	}
	impl := c.resolveImplForInterfaceKey(ifaceName, ifaceKey, ident.Name, concrete)
	if impl == nil {
		return
	}
	pos := Pos{Line: ident.Line, Col: ident.Col}
	existing := c.fa.References[pos]
	if existing == nil {
		existing = c.lookupInterfaceMethodSymbol(ifaceName, ident.Name)
	}
	if existing == nil {
		return
	}
	proxy := *existing
	proxy.DispatchImpl = impl
	proxy.DispatchReceiver = concrete
	if ft := c.implMethodFuncType(impl); ft != nil {
		proxy.Type = ft
	}
	c.fa.References[pos] = &proxy
}

// resolveImplForInterfaceKey is the impl function a call of the interface
// ifaceKey names dispatches to on concrete, when it is one of concrete's
// own declaration's (implOfOwnType).
func (c *checker) resolveImplForInterfaceKey(ifaceName, ifaceKey, methodName string, concrete Type) ast.ImplMethodDecl {
	impl := c.resolveImplForInterfaceKeyByName(ifaceName, ifaceKey, methodName, concrete)
	if impl == nil || !c.fa.implOfOwnType(impl, ifaceName, OriginUnresolved, concrete) {
		return nil
	}
	return impl
}

func (c *checker) resolveImplForInterfaceKeyByName(ifaceName, ifaceKey, methodName string, concrete Type) ast.ImplMethodDecl {
	if c == nil || c.fa == nil {
		return nil
	}
	if c.fa.Program().ImplIndex != nil {
		if fn := resolveConcreteImplForInterfaceKey(c.fa.Program(), ifaceName, ifaceKey, methodName, concrete); fn != nil {
			return fn
		}
		if ext := resolveConcreteImplExternForInterfaceKey(c.fa.Program(), ifaceName, ifaceKey, methodName, concrete); ext != nil {
			return ext
		}
	}
	return c.resolveLocalImplForInterfaceKey(ifaceName, ifaceKey, methodName, concrete)
}

func (c *checker) resolveLocalImplForInterfaceKey(ifaceName, ifaceKey, methodName string, concrete Type) ast.ImplMethodDecl {
	name := concreteTypeName(resolveTypeVar(concrete))
	if name == "" || c == nil || c.fa == nil {
		return nil
	}
	var match ast.ImplMethodDecl
	for _, fn := range c.fa.Program().IfaceMethodImpls[ifaceName][methodName] {
		if fn == nil {
			continue
		}
		recv := funcDefReceiverBaseName(fn)
		if c.fa.Program().ImplBlockReceiver != nil {
			if r := c.fa.Program().ImplBlockReceiver[fn]; r != "" {
				recv = r
			}
		}
		if recv != name {
			continue
		}
		if ifaceKey != "" && c.fa.Program().ImplBlockInterfaceKey[fn] != ifaceKey {
			continue
		}
		if match != nil {
			return nil
		}
		match = fn
	}
	for _, ext := range c.fa.Program().IfaceMethodImplExterns[ifaceName][methodName] {
		if ext == nil || c.fa.ImplBlockReceiverExtern[ext] != name {
			continue
		}
		if ifaceKey != "" && c.fa.Program().ImplBlockInterfaceKeyExtern[ext] != ifaceKey {
			continue
		}
		if match != nil {
			return nil
		}
		match = ext
	}
	return match
}

// resolveConcreteImpl returns the single impl FuncDef an interface-method
// call dispatches to for a concrete receiver type, or nil when there is
// no unambiguous, navigable answer: the receiver isn't concrete, no impl
// matches its type, more than one distinct impl matches (a coherence
// violation reported elsewhere — here we just decline to guess), or the
// only match is a `@derive`-synthesized impl that has no real source
// position to navigate to. Matching is by the impl's first-parameter base
// type name against the receiver's impl-lookup name — the same name
// keying the project Impls table and the runtime dispatch — so the
// resolved target agrees with where the call actually lands, and by the
// interface's identity: an impl whose header names another interface of
// the name than the one ifaceOrigin declares is not a candidate
// (ImplIfaceOrigin). OriginUnresolved matches an impl of any interface of
// the name.
func resolveConcreteImpl(p *Program, ifaceName, ifaceOrigin, methodName string, concrete Type) *ast.FuncDef {
	return resolveConcreteImplMatching(p, ifaceName, ifaceOrigin, "", methodName, concrete)
}

// resolveConcreteImplForInterfaceKey is resolveConcreteImpl among the impls
// whose header is spelled ifaceKey, which names an operator interface's type
// arguments (`Add<Days, Date>`).
func resolveConcreteImplForInterfaceKey(p *Program, ifaceName, ifaceKey, methodName string, concrete Type) *ast.FuncDef {
	return resolveConcreteImplMatching(p, ifaceName, OriginUnresolved, ifaceKey, methodName, concrete)
}

func resolveConcreteImplMatching(p *Program, ifaceName, ifaceOrigin, ifaceKey, methodName string, concrete Type) *ast.FuncDef {
	idx := p.ImplIndex
	if idx == nil {
		return nil
	}
	name := concreteTypeName(resolveTypeVar(concrete))
	if name == "" {
		return nil
	}
	var candidates []*ast.FuncDef
	for _, fn := range idx.IfaceMethodImpls[ifaceName][methodName] {
		if fn == nil || len(fn.Params) == 0 || fn.Params[0].TypeAnnotation == nil {
			continue
		}
		// Match by the impl's recorded receiver, not its first-param type:
		// block-form impls write `self` there, so ReceiverOf consults the
		// block-header receiver (falling back to the first param for
		// decorator-form impls). Without this, no block-form interface impl
		// resolves to its concrete source for go-to-def / hover.
		if idx.ReceiverOf(fn) != name {
			continue
		}
		if !sameNominalIdentity(ifaceOrigin, ifaceName, idx.ImplIfaceOrigin[fn], ifaceName) {
			continue
		}
		if ifaceKey != "" && idx.ImplBlockInterfaceKey[fn] != ifaceKey {
			continue
		}
		if IsSynthesizedLine(fn.Line) {
			// Derive-synthesized impl: real dispatch target, but no
			// hand-written source position to jump to. Decline.
			continue
		}
		candidates = append(candidates, fn)
	}
	var match *ast.FuncDef
	for _, fn := range ownReceiverImpls(idx, candidates, concrete, p.entryOrigin()) {
		if match != nil {
			// Two impls of two files are two impls even at one position:
			// a file copied from another holds its impls where the other
			// does.
			if match.Line != fn.Line || match.Col != fn.Col || idx.ImplFiles[match] != idx.ImplFiles[fn] {
				return nil // genuinely ambiguous — two distinct impls match
			}
			continue // duplicate pointer to the same source impl
		}
		match = fn
	}
	return match
}

// resolveConcreteImplExtern is the `host fn` analog of resolveConcreteImpl:
// it resolves an interface-method call to the single EXTERN impl method it
// dispatches to for a concrete receiver, or nil. Externs are never
// @derive-synthesized, so there is no synthesized-line skip; matching is by the
// recorded block-header receiver (ImplBlockReceiverExtern) and by the
// interface the impl's home file names (externImplIfaceOrigin). Callers try
// this after resolveConcreteImpl returns nil — a given (iface, method, type)
// is implemented either by a `fn` or an `host fn`, never both (coherence), so
// the order is immaterial to correctness.
func resolveConcreteImplExtern(p *Program, ifaceName, ifaceOrigin, methodName string, concrete Type) *ast.ExternFunc {
	return resolveConcreteImplExternMatching(p, ifaceName, ifaceOrigin, "", methodName, concrete)
}

func resolveConcreteImplExternForInterfaceKey(p *Program, ifaceName, ifaceKey, methodName string, concrete Type) *ast.ExternFunc {
	return resolveConcreteImplExternMatching(p, ifaceName, OriginUnresolved, ifaceKey, methodName, concrete)
}

func resolveConcreteImplExternMatching(p *Program, ifaceName, ifaceOrigin, ifaceKey, methodName string, concrete Type) *ast.ExternFunc {
	idx := p.ImplIndex
	if idx == nil {
		return nil
	}
	name := concreteTypeName(resolveTypeVar(concrete))
	if name == "" {
		return nil
	}
	var match *ast.ExternFunc
	for _, ext := range idx.IfaceMethodImplExterns[ifaceName][methodName] {
		if ext == nil {
			continue
		}
		if idx.ImplBlockReceiverExtern[ext] != name {
			continue
		}
		if ifaceOrigin != OriginUnresolved && !sameNominalIdentity(ifaceOrigin, ifaceName, externImplIfaceOrigin(p.File(idx.ImplExternFiles[ext]), ext, ifaceName), ifaceName) {
			continue
		}
		if ifaceKey != "" && idx.ImplBlockInterfaceKeyExtern[ext] != ifaceKey {
			continue
		}
		if match != nil {
			if match.Line != ext.Line || match.Col != ext.Col || idx.ImplExternFiles[match] != idx.ImplExternFiles[ext] {
				return nil // genuinely ambiguous — two distinct externs match
			}
			continue // duplicate pointer to the same source impl
		}
		match = ext
	}
	return match
}

// concreteTypeName returns the impl-lookup name for a concrete Type.
// Returns "" for types that cannot carry an impl block (functions, tuples,
// anonymous structs, etc.).
// isStructShaped reports whether t is a struct type — a named struct or an
// anonymous struct — after following type-var resolution. These are the only
// types with fields to patch, so they are the only valid inner type for a
// `Partial<T>` parameter (enforced by checkPartialParamStructs at generic call
// sites and by the type resolver's `Partial` case for concrete inners).
func isStructShaped(t Type) bool {
	switch resolveTypeVar(t).(type) {
	case *StructType, *AnonStructType:
		return true
	}
	return false
}

// orderingUnsupportedKind reports whether a concrete operand type can never
// be `Comparable`, returning a human-facing description of its kind. An
// anonymous struct is structural: it has no declaration to attach an `impl
// Comparable` to and no nominal name for the strong-demand recorder, so an
// ordering operator on one is a compile-time missing-impl error rather than
// the unreachable runtime "cannot compare" trap. A tuple is Comparable when
// its elements are (comparable_structural.go). Returns
// ("", false) for every type that either has a nominal name (so it *can* impl
// Comparable, named structs included) or is existential (interface / type
// param / type var — those skip the demand recorder separately).
func orderingUnsupportedKind(t Type) (string, bool) {
	if t == nil {
		return "", false
	}
	switch resolveTypeVar(t).(type) {
	case *AnonStructType:
		return "anonymous struct", true
	case *FuncType:
		// A function has no order, and no declaration either: a tuple
		// holding one (`(f, 1) < (g, 2)`) demands it of the function.
		return "function", true
	}
	return "", false
}

func concreteTypeName(t Type) string {
	switch ty := t.(type) {
	case *PrimitiveType:
		return ty.Name_
	case *StructType:
		return ty.Name
	case *EnumType:
		return ty.Name
	case *DistinctType:
		return ty.Name
	case *ListType:
		return "List"
	case *MapType:
		return "Map"
	}
	return ""
}

// literalImplOf is the `from_fragments` of the `impl Literal` for the type tag
// names in this file, when several modules declare a type of that name with
// one each (a program's `type Sql` beside std/sql's `Sql`): the impls are
// compared by their receiver's declaring module, as interfacesWritingMethod
// compares them. Nil when none, or more than one, is the tag's.
func (c *checker) literalImplOf(tag string) *ast.FuncDef {
	return c.handlerImplOf(tag, "Literal", "from_fragments")
}

// handlerImplOf is literalImplOf for any handler interface and function: the
// `from_fragments` of `Literal`, or the `build` of `CheckedLiteral`.
func (c *checker) handlerImplOf(tag, iface, method string) *ast.FuncDef {
	idx := c.fa.Program().ImplIndex
	if idx == nil {
		return nil
	}
	qualified := qualifyReceiver(c.fa, tag, nil, c.fa.Program().entryOrigin())
	var match *ast.FuncDef
	for _, fn := range idx.IfaceMethodImpls[iface][method] {
		if fn == nil || idx.ReceiverOf(fn) != tag || IsSynthesizedLine(fn.Line) {
			continue
		}
		if q := idx.QualifiedReceiver[fn]; q != "" && q != qualified {
			continue
		}
		if match != nil && match != fn {
			return nil
		}
		match = fn
	}
	return match
}

// checkedLiteralBuildOf is the `build` of the `impl CheckedLiteral` for
// tagType, the type a typed literal's tag names (literalTagType), or nil.
func (c *checker) checkedLiteralBuildOf(tagType Type) *ast.FuncDef {
	if fd := resolveConcreteImpl(c.fa.Program(), "CheckedLiteral", OriginUnresolved, "build", tagType); fd != nil {
		return fd
	}
	return c.handlerImplOf(concreteTypeName(tagType), "CheckedLiteral", "build")
}

// literalTagType is the type tag, a typed literal's tag or the receiver of
// a handler impl, names in this file, so the handler lookup compares each
// impl's receiver with it by identity (ownReceiverImpls): a program's
// `struct Tag` does not take another file's `impl CheckedLiteral<String,
// Tag> for Tag`. A tag that resolved to no type of its own name (an alias)
// is a placeholder of that name, which matches by name.
func (c *checker) literalTagType(tag string) Type {
	if t := c.reg.Lookup(tag); t != nil && concreteTypeName(t) == tag {
		return t
	}
	return &DistinctType{Name: tag}
}

// checkOneLiteralHandler reports an `impl CheckedLiteral` for a type that
// also implements `Literal`, at the CheckedLiteral impl's interface: a typed
// literal has one handler, and which interface the tag implements decides
// the literal's type.
func (c *checker) checkOneLiteralHandler(n *ast.ImplBlock) {
	if implInterfaceName(c.fa, n.Interface) != "CheckedLiteral" {
		return
	}
	blockTP, _ := buildImplBlockTypeParams(c.fa, c.reg, n)
	resolved, err := ResolveTypeExpr(n.Interface, c.reg, blockTP, nil)
	it, isIface := resolved.(*InterfaceType)
	if err != nil || !isIface || it.Origin != "std/literals" {
		return
	}
	tag := TypeExprBaseName(n.Receiver)
	if resolveConcreteImpl(c.fa.Program(), "Literal", OriginUnresolved, "from_fragments", c.literalTagType(tag)) == nil && c.literalImplOf(tag) == nil {
		return
	}
	c.errors = append(c.errors, TypeError{
		Line:    n.Line,
		Col:     n.Col,
		Message: fmt.Sprintf("type `%s` implements both `Literal` and `CheckedLiteral`; a typed literal has one handler", tag),
	}.WithHint("keep `CheckedLiteral`, whose literal is checked when the program is checked, and parse text the program reads at run time with the type's own function"))
}

// checkTaggedString type-checks a typed literal `<tag>"..."` and
// returns the literal's value type (the return type of the resolved
// `<tag>.interpolate`). The flow is:
//
//  1. Look up the `interpolate` symbol on the tag's module via the
//     References table populated by builder.go's resolveTaggedStringTag.
//  2. Verify the symbol's Type is a FuncType with shape
//     `(List<Fragment<I>>) -> R` for some interface or concrete type I
//     and return type R.
//  3. For each Dynamic slot (StringExpr) in the literal's Parts, check
//     the slot's expression type and verify it satisfies I (interface
//     conformance reuses typeImplementsInterface; concrete-I just
//     unifies via TypesEqual).
//  4. Return R as the typed-literal expression's type.
//
// All four steps are best-effort: any failure emits a precise diagnostic
// and returns nil, leaving downstream uses to fall back to permissive
// checking. builder.go's resolveTaggedStringTag handles the "tag not in scope" /
// "module has no interpolate" cases before this method runs.
//
// expected is the type the literal's own position expects, nil for none,
// which solves the type arguments a checked literal's handler leaves open
// (checkedLiteralTypeArgs). It is handed in, as a brace literal's is
// (checkStructLit), since the type staged for dot-leading variants
// (expectedAt) may be an outer expression's. For an untagged literal its
// position reads as a checked literal (target_literal.go) it is also the
// type whose impl the position chose.
func (c *checker) checkTaggedString(n *ast.TaggedString, expected Type) Type {
	if x, ok := n.Template(); ok {
		return c.checkHtmlLiteral(n, x)
	}
	// Walk every slot expression first so each one's identifiers /
	// nested calls / etc. get checked even if the tag itself is
	// unresolved. The slot-level conformance check below short-circuits
	// when interfaceTy is nil.
	slotTypes := make([]Type, len(n.Parts))
	for i, part := range n.Parts {
		if se, ok := part.(ast.StringExpr); ok {
			slotTypes[i] = c.checkNode(se.Expr)
		}
	}

	// The TaggedString AST node's Line/Col is the opening quote (the
	// lexer captures position there after consuming the tag identifier).
	// builder.go's resolveTaggedStringTag registers the Reference at the
	// tag identifier position — `len(n.Tag)` columns earlier — so the
	// click range matches the visible tag in editors. Mirror that math
	// here so the lookup hits.
	tagCol := max(n.Col-len(n.Tag), 1)
	tagPos := Pos{Line: n.Line, Col: tagCol}
	var ft *FuncType
	var tagType Type
	checked := false
	if build := c.fa.TargetLiteralBuilds[n]; build != nil {
		// An untagged literal its position reads as this type's checked
		// literal (target_literal.go): the position chose the impl, and
		// no tag was written to resolve.
		f, isFn := c.fa.Program().ImplIndex.ImplFuncTypes[build].(*FuncType)
		if !isFn {
			return nil
		}
		c.fa.RecordManifest(n.Tag, "CheckedLiteral", c.literalSite(n.Tag, tagPos.Line, tagPos.Col))
		return c.checkTaggedStringHandler(n, f, resolveTypeVar(expected), true, tagCol, slotTypes, expected)
	}
	interpSym, ok := c.fa.References[tagPos]
	if !ok {
		// builder.go already emitted the "tag not in scope" /
		// "module exports no interpolate" error — no return type to
		// thread through; bail out silently.
		return nil
	}
	if interpSym.Resolved != nil {
		interpSym = interpSym.Resolved
	}
	switch interpSym.Kind {
	case SymbolStruct, SymbolEnum, SymbolType:
		// Block form: the tag names a type whose handler is an
		// `impl Literal for <Tag> { fn from_fragments }` block — the
		// ordinary (Literal, Tag) dispatch the literal site desugars
		// to. Resolve the impl the interface-aware way and read the
		// receiver-less method's post-BuildTypes signature from the project
		// ImplFuncTypes index (the TypeMethods table doesn't carry
		// interface-impl methods cross-module). The receiver is the type
		// the tag names, compared with each impl's by identity.
		tagType = c.literalTagType(n.Tag)
		impl := resolveConcreteImpl(c.fa.Program(), "Literal", OriginUnresolved, "from_fragments", tagType)
		if impl == nil {
			impl = c.literalImplOf(n.Tag)
		}
		handlerIface := "Literal"
		if impl == nil {
			// A checked literal (spec §18 *Checked literals*): the handler
			// is CheckedLiteral's build, and the literal is build's result
			// in every quote style.
			impl = c.checkedLiteralBuildOf(tagType)
			if impl != nil {
				checked = true
				handlerIface = "CheckedLiteral"
			}
		}
		if impl == nil {
			c.errors = append(c.errors, TypeError{
				Line:    n.Line,
				Col:     tagCol,
				Message: fmt.Sprintf("type '%s' has no typed-literal handler — write `impl Literal for %s` with `fn from_fragments(fragments: List<Fragment<I>>) -> R`", n.Tag, n.Tag),
			})
			return nil
		}
		if rival, ok := c.fromFragmentsRival(n.Tag, impl); !checked && ok {
			c.errors = append(c.errors, TypeError{
				Line:    n.Line,
				Col:     tagCol,
				Message: fmt.Sprintf("typed literal '%s\"...\"' is ambiguous: %s, and a typed literal has no way to say which one it means — %s", n.Tag, rival.describe(n.Tag), rival.remedy(n.Tag)),
			})
			return nil
		}
		f, isFn := c.fa.Program().ImplIndex.ImplFuncTypes[impl].(*FuncType)
		if !isFn {
			c.errors = append(c.errors, TypeError{
				Line:    n.Line,
				Col:     tagCol,
				Message: fmt.Sprintf("typed-literal handler '%s.from_fragments' has no resolved function type", n.Tag),
			})
			return nil
		}
		ft = f
		// Record the (Literal, Tag) impl demand so coherence / orphan
		// / the runtime manifest bridge force-load the handler's module, and
		// point the tag reference at the impl for go-to-def.
		c.fa.RecordManifest(n.Tag, handlerIface, c.literalSite(n.Tag, tagPos.Line, tagPos.Col))
		proxy := *interpSym
		proxy.DispatchImpl = impl
		proxy.DispatchReceiver = tagType
		c.fa.References[tagPos] = &proxy
	default:
		c.errors = append(c.errors, TypeError{
			Line:    n.Line,
			Col:     tagCol,
			Message: fmt.Sprintf("'%s' is not a typed-literal handler — write `impl Literal for %s`", n.Tag, n.Tag),
		})
		return nil
	}
	return c.checkTaggedStringHandler(n, ft, tagType, checked, tagCol, slotTypes, expected)
}

// checkTaggedStringHandler is checkTaggedString once the handler is known:
// ft is its signature, tag the type whose impl it is, checked marks a
// CheckedLiteral's build, and expected is the type the literal's position
// expects, nil for none.
func (c *checker) checkTaggedStringHandler(n *ast.TaggedString, ft *FuncType, tag Type, checked bool, tagCol int, slotTypes []Type, expected Type) Type {
	ft = c.freshHandlerSignature(ft)
	// Step 3: signature shape — exactly one parameter of type
	// List<Fragment<I>>, any return type R.
	if len(ft.Params) != 1 {
		c.errors = append(c.errors, TypeError{
			Line:    n.Line,
			Col:     tagCol,
			Message: fmt.Sprintf("tag module '%s' interpolate must take exactly one parameter of type List<Fragment<...>>, got %d parameters", n.Tag, len(ft.Params)),
		})
		return ft.Return
	}
	listTy, ok := ft.Params[0].(*ListType)
	if !ok {
		c.errors = append(c.errors, TypeError{
			Line:    n.Line,
			Col:     tagCol,
			Message: fmt.Sprintf("tag module '%s' interpolate parameter must be List<Fragment<...>>, got %s", n.Tag, typeStringOrUnknown(ft.Params[0])),
		})
		return ft.Return
	}
	fragmentTy, ok := listTy.Elem.(*EnumType)
	if !ok || !isStdType(fragmentTy, stdFragmentType) || len(fragmentTy.TypeArgs) != 1 {
		c.errors = append(c.errors, TypeError{
			Line:    n.Line,
			Col:     tagCol,
			Message: fmt.Sprintf("tag module '%s' interpolate parameter must be List<Fragment<...>>, got List<%s>", n.Tag, typeStringOrUnknown(listTy.Elem)),
		})
		return ft.Return
	}
	interfaceTy := fragmentTy.TypeArgs[0]
	c.recordTypedLiteral(n, tag, checked, interfaceTy)

	// Step 4: type-check each Dynamic slot against I. The signature-
	// shape check above already returned for malformed tags, so we
	// only get here when interfaceTy is well-formed.
	for i, part := range n.Parts {
		se, isExpr := part.(ast.StringExpr)
		if !isExpr {
			continue
		}
		c.checkTaggedStringSlot(n, se, slotTypes[i], interfaceTy)
	}

	ret := ft.Return
	if checked {
		// build cannot fail, so the literal is its result whatever the
		// quote style; check runs when the program is checked.
		if c.fa.CheckedLiterals == nil {
			c.fa.CheckedLiterals = map[*ast.TaggedString]bool{}
		}
		c.fa.CheckedLiterals[n] = true
		if err := c.checkedLiteralFailure(n); err != nil {
			c.displayUses = append(c.displayUses, displayUse{at: n, t: err, failure: true})
		}
		return c.checkedLiteralTypeArgs(n, ret, expected)
	}
	if typed := regexLiteralType(n, ret); typed != nil {
		// `Regex`(\d+)-(\w+)?``: the capture type from the pattern
		// (regex_literal.go).
		ret = typed
	}
	if ok, err := FixedLiteralType(n.Fixed(), ret); ok != nil {
		if err != nil {
			c.displayUses = append(c.displayUses, displayUse{at: n, t: err, failure: true})
		}
		return ok
	}
	return ret
}

// FixedLiteralType is the type of a typed literal whose handler returns ret,
// when the literal is checked at compile time: a literal without slots
// (fixed, ast.TaggedString.Fixed), in any quote style, whose handler can
// fail, returning `Result<T, E>`. The handler's input is fixed text; the
// compiler runs the handler (vmhost's checkLiterals), an Err is a compile
// error at the literal, and the literal's type is T. ok is T and err is E;
// both are nil for every other literal, whose type is ret itself.
func FixedLiteralType(fixed bool, ret Type) (ok, err Type) {
	if !fixed {
		return nil, nil
	}
	et, isEnum := resolveTypeVar(ret).(*EnumType)
	if !isEnum || !isStdType(et, stdResultType) || len(et.TypeArgs) != 2 || et.TypeArgs[0] == nil {
		return nil, nil
	}
	return et.TypeArgs[0], et.TypeArgs[1]
}

// fromFragmentsRival is the ONE admission point for "this tag type declares a
// second `from_fragments`", and the rule it enforces is one sentence: a typed
// literal is well-formed only when the tag type carries exactly one
// declaration of that name, the `(Literal, tag)` handler's.
//
// # Why the sugar has to ask
//
// Spec §18 *Typed literals*: `<Tag>"…"` IS `<Tag>.from_fragments([Fragment.Static(…), …])`. The
// author of a typed literal writes no method name — `from_fragments` is the
// compiler's, from the spec — so every rule the language has for choosing
// between two providers of one method name is stated in terms of text that is
// not here. `preferTypeMethodSymbol` prefers an inherent declaration because
// "the source said which one wins"; between two INTERFACE impls it has nothing
// to say at all and falls through to a positional tie-break that exists to keep
// an index reproducible, not to decide what a program means.
//
// # Why the answer is a DIAGNOSTIC and not a pick
//
// This adds no policy: it applies to the sugar what the language already does
// to the spelling the sugar IS. Measured by running both, with a hand-written
// `Pick.from_fragments([Fragment.Static("x")])` in place of `Pick"x"`:
//
//   - With the INHERENT rival it resolves to the inherent method and prints
//     `inherent`, by inherent-beats-impl. So the sugar picked the OPPOSITE side
//     from its own desugaring — the checker typed the literal by the `Literal`
//     handler.
//   - With the SECOND-INTERFACE rival it is REJECTED, by spec §12 *Function Name Collisions*' own ambiguity
//     check: `type 'Pick' impl 'Literal' and 'Other', which each declare
//     'from_fragments' — type-qualified 'Pick.from_fragments(...)' is
//     ambiguous; qualify by interface, e.g. 'Literal.from_fragments(...)'`. So
//     the sugar was the ONLY form of that call that picked, and it picked
//     where the language refuses. The remedy that section offers is also the one a
//     literal cannot take: there is no `<Iface>"…"` spelling to qualify with.
//
// Picking a side at the literal breaks something exact either way. Picking the
// handler makes the sugar differ from its own desugaring, which the IR builder
// already refuses (`ambiguous type-qualified call`,
// internal/irbuild/literal.go). Picking the other lets an unrelated declaration
// silently disable a type's `impl Literal` handler, including one whose
// parameter is not `List<Fragment<I>>` at all, at which point the literal has
// no meaning to give.
//
// Neither case is a choice between two well-typed readings. The construct is
// UNSOUND both times, because `checkTaggedString` types the literal by the
// `Literal` handler's return while the desugared call resolves through the
// type-method table.
//
//   - INHERENT rival: with the impl returning `Int` and the inherent one
//     `String`, `n: Int = Pick"x"` type-checked and `n + 1` faulted at run time
//     with `cannot add String and Int`.
//   - SECOND-INTERFACE rival: with `interface Other` also declaring
//     `from_fragments`, `s: String = Pick"x"` type-checked against the
//     `Literal` handler's `String` and could run the `Other` impl, which
//     answers `7`, so the meaning of a typed literal depended on the order two
//     unrelated impl blocks were written in.
//
// checker_typed_literal_test.go pins both.
//
// # TWO INDEXES, because neither sees both populations
//
// The type-method table keeps ONE representative per (receiver, method) — its
// own comment says so (defineImplBlockAnnotations) — and for two interface
// impls that representative is whichever block came first. So asking it about
// the second-interface population answers a coin flip: with `impl Literal`
// written first the table holds the handler itself and reports no rival, which
// is exactly the false negative that left this half of the defect live after
// the inherent half was closed. The (receiver → interface) impl index is the
// one that sees both blocks, because it is keyed by interface rather than by
// method name.
//
// That index is read DIRECTLY rather than through `interfacesDeclaringMethod`,
// and the difference is a measured hole rather than a preference:
// `interfacesDeclaringMethod` admits an interface only if `c.reg` can resolve
// it, and the checking file's registry does not bind an interface declared in
// a sibling file it never imported. With the first
// version of this arm, the same-file spelling was rejected in both orders and
// the sibling-file one still type-checked `s: String = Pick"x"` and printed
// `7`. Asking the project index for the (interface, receiver, method) triple
// needs no registry and answers for every file layout.
//
// A MISS is not a rival. Nil, an unpopulated index and an unresolved origin all
// fall through to "no rival", per type_method_identity.go's lattice rule: this
// check may only ever report a POSITIVE second declaration, never a lookup that
// failed to find the first.
//
// # Why not pointer identity against the handler
//
// Because an AST pointer is not a declaration's identity across PARSES, and
// that cost a measurement: the stdlib is parsed once for std.Load() and again
// for the project index, so the type-method symbol and the resolved impl of one
// `fn from_fragments` are two nodes of one declaration. `sym.Node == handler`
// read FALSE for every stdlib handler, and the first run of this check reported
// every `DateTime"…"` and `NaiveDateTime"…"` in the tour as ambiguous against
// its own handler (`vmhost.TestTourDoctests`, two blocks). Both arms below
// therefore compare source POSITIONS with the handler, not pointers.
func (c *checker) fromFragmentsRival(tag string, handler *ast.FuncDef) (fromFragmentsRivalInfo, bool) {
	if c == nil || c.fa == nil || handler == nil {
		return fromFragmentsRivalInfo{}, false
	}
	// Arm 1, the INHERENT rival: the type-method table is sound here because
	// defineImplBlockStub lets an inherent block overwrite an interface-impl
	// entry, so an inherent `from_fragments` always owns the slot and an answer
	// that is still an interface-impl method proves no inherent rival exists.
	origin := c.receiverOriginForReceiver(nil, tag)
	sym, _ := c.resolveTypeMethodSymbol(tag, "from_fragments", origin)
	for sym != nil && sym.Resolved != nil {
		sym = sym.Resolved
	}
	if sym != nil && !sym.IsImplMethod &&
		(sym.Pos.Line != handler.Line || sym.Pos.Col != handler.Col) {
		return fromFragmentsRivalInfo{Line: sym.Pos.Line}, true
	}
	// Arm 2, the SECOND-INTERFACE rival. Interface names are sorted so a
	// receiver with two rivals reports the same one on every run; a map-order
	// answer here is a diagnostic that moves under you.
	//
	// `Literal` is NOT special-cased out of this loop, and the first version of
	// it was: `if iface == "Literal" { continue }`, justified as "the handler is
	// unique so it cannot be its own rival". Removing that line and running
	// `./analysis` plus `./runtime` (TestTourDoctests included, which is the
	// test the same check's pointer-identity ancestor died on) left BOTH green,
	// so the claim was true and the line was not carrying it. The POSITION
	// comparison below is: `resolveConcreteImpl` is deterministic — its index
	// row is a slice and two distinct matches return nil — so for the `Literal`
	// row it returns the same FuncDef `checkTaggedString` already resolved as
	// `handler`, and the comparison excludes it by identity of declaration
	// rather than by name. One rule for every interface, and no name string to
	// get wrong.
	for _, iface := range c.fa.interfacesImplementedBy(tag, origin) {
		fd := resolveConcreteImpl(c.fa.Program(), iface.Name, iface.Origin, "from_fragments", c.literalTagType(tag))
		if fd == nil || (fd.Line == handler.Line && fd.Col == handler.Col) {
			continue
		}
		return fromFragmentsRivalInfo{Line: fd.Line, Interface: iface.Name}, true
	}
	return fromFragmentsRivalInfo{}, false
}

// fromFragmentsRivalInfo is a second `from_fragments` declaration on a tag
// type: where it is, and what declares it. Interface is "" for an inherent
// `impl Tag { … }` block and the interface's name for an `impl Iface for Tag`
// one. The two spellings need different remedies — an inherent rival can be
// moved out of the block, an interface rival cannot without dropping the impl —
// so the diagnostic is built from this rather than from one fixed sentence.
type fromFragmentsRivalInfo struct {
	Line      int
	Interface string
}

// describe names the rival declaration in the diagnostic's middle clause.
func (r fromFragmentsRivalInfo) describe(tag string) string {
	if r.Interface == "" {
		return fmt.Sprintf("`%s.from_fragments` also names the type function declared at line %d", tag, r.Line)
	}
	return fmt.Sprintf("`impl %s for %s` also declares `from_fragments`, at line %d", r.Interface, tag, r.Line)
}

// remedy is the diagnostic's closing advice, which differs by spelling.
func (r fromFragmentsRivalInfo) remedy(tag string) string {
	if r.Interface == "" {
		return fmt.Sprintf("move one of them out of `impl %s` or rename it", tag)
	}
	return fmt.Sprintf("rename one of them, or drop `impl %s for %s`", r.Interface, tag)
}

// checkTaggedStringSlot verifies that a single Dynamic-slot expression's
// type conforms to the tag's per-slot value-type interface (or concrete
// type). Slot-level diagnostics point at the slot expression's source
// position so multi-slot typed literals report exactly which `${expr}`
// is wrong, not the literal as a whole.
func (c *checker) checkTaggedStringSlot(n *ast.TaggedString, se ast.StringExpr, slotTy Type, interfaceTy Type) {
	if slotTy == nil {
		// Sub-expression failed to type-check; that path emitted its
		// own error. Skip the conformance check rather than piling on.
		return
	}
	// The slot is checked against I, so a concrete value entering an
	// interface I has its coercion recorded as an argument's is
	// (recordCoercions).
	c.fa.recordExpectedType(se.Expr, interfaceTy)
	slotLine, slotCol := slotPosition(se)
	if iface, ok := interfaceTy.(*InterfaceType); ok {
		// A value of another interface type may hold anything, so it must be
		// the slot's interface itself, as an argument of that type must
		// (existential_demand.go). typeImplementsInterface answers yes for
		// every interface-typed value.
		if it, isIface := resolveTypeVar(slotTy).(*InterfaceType); isIface && !it.DefaultSelf {
			c.checkExistentialDemand(it, iface.Name, c.slotSite(n.Tag, slotLine, slotCol))
			return
		}
		if conj, isConj := resolveTypeVar(slotTy).(*ConjunctionType); isConj {
			c.checkExistentialDemand(conj, iface.Name, c.slotSite(n.Tag, slotLine, slotCol))
			return
		}
		if !c.typeImplementsInterface(slotTy, iface.Name, iface.Origin, c.slotSite(n.Tag, slotLine, slotCol)) {
			if c.boundsMissOf(slotTy, iface) == missByAnotherBound {
				// The value's impl of iface is unmet at this instance:
				// the demand names the bound, as an argument's does
				// (ifaceParamAdmits).
				c.recordBoundConformance(slotTy, iface.Name, iface.Origin, c.slotSite(n.Tag, slotLine, slotCol))
				return
			}
			c.errors = append(c.errors, TypeError{
				Line:    slotLine,
				Col:     slotCol,
				Message: fmt.Sprintf("slot expression of type '%s' does not implement '%s' (required by tag '%s')", slotTy, iface.Name, n.Tag),
			})
		}
		return
	}
	// Concrete-I (e.g. List<Fragment<String>>): require equality. Use
	// unify so TypeVars from polymorphic slot expressions can bind, but
	// fall back to TypesEqual for the fast path.
	if !TypesEqual(slotTy, interfaceTy) {
		if err := c.unify(interfaceTy, slotTy, nil); err != nil {
			c.errors = append(c.errors, TypeError{
				Line:    slotLine,
				Col:     slotCol,
				Message: c.typef("slot expression of type '%s' does not match required type '%s' (required by tag '%s')", slotTy, interfaceTy, n.Tag),
			})
		}
	}
}

// slotPosition returns a best-effort source position for a tagged-
// literal Dynamic slot expression. Used for slot-level diagnostics so
// multi-slot typed literals report which `${expr}` failed.
func slotPosition(se ast.StringExpr) (int, int) {
	if se.Expr == nil {
		return 0, 0
	}
	type lineCol interface {
		LineNum() int
	}
	if lc, ok := se.Expr.(lineCol); ok {
		line := lc.LineNum()
		// Best-effort column extraction. Most expression nodes have a
		// Col field accessible via type-switch; fall back to 0 when
		// the AST doesn't carry one.
		switch v := se.Expr.(type) {
		case *ast.Ident:
			return v.Line, v.Col
		case *ast.TypeIdent:
			return v.Line, v.Col
		case *ast.IntLit:
			return v.Line, v.Col
		case *ast.FloatLit:
			return v.Line, v.Col
		case *ast.DecimalLit:
			return v.Line, v.Col
		case *ast.PercentLit:
			return v.Line, v.Col
		case *ast.CodepointLit:
			return v.Line, v.Col
		case *ast.StringLit:
			return v.Line, v.Col
		case *ast.Call:
			return v.Line, v.Col
		case *ast.FieldAccess:
			return v.Line, v.Col
		case *ast.Binary:
			return v.Line, v.Col
		case *ast.Unary:
			return v.Line, v.Col
		}
		if sp, ok := spanOf(se.Expr); ok && sp.StartLine == line {
			return line, sp.StartCol
		}
		return line, 0
	}
	return 0, 0
}

// typeStringOrUnknown stringifies a Type for error messages, returning
// a placeholder when the type is nil so diagnostics don't render as
// "got %!s(<nil>)".
func typeStringOrUnknown(t Type) string {
	if t == nil {
		return "<unknown>"
	}
	return t.String()
}

// enumFieldAgreed is t, the type of field name in et's variant first, when
// every other variant has the field too and gives it the same type. A read of
// the field off an enum value takes whichever variant the value is, so every
// variant must supply it at one type. Variants that disagree (`w: Int` in one
// and `w: Float` in another) leave the read no one type, and a variant
// without the field leaves it nothing to read. Either is an error at the
// field, and the answer is nil. The disagreement is the one reported when
// both hold, since adding the field to the lacking variants leaves it.
func (c *checker) enumFieldAgreed(et *EnumType, first int, t Type, name string, at Pos) Type {
	var lacking []string
	for i, v := range et.Variants {
		if i == first {
			continue
		}
		other, has := variantFieldType(v, name)
		if !has {
			lacking = append(lacking, v.Name)
			continue
		}
		if TypesEqual(t, other) {
			continue
		}
		c.report(TypeError{Line: at.Line, Col: at.Col, Message: c.typef(
			"field '%s' is %s in %s.%s and %s in %s.%s, so reading it off a %s has no one type",
			name, t, et.Name, et.Variants[first].Name, other, et.Name, v.Name, et.Name)}.WithHint(
			"match the variant in a `case` and read the field there"))
		return nil
	}
	if len(lacking) > 0 {
		c.report(TypeError{Line: at.Line, Col: at.Col, Message: fmt.Sprintf(
			"field '%s' is not in every variant of %s: %s none",
			name, et.Name, lackingVariants(lacking))}.coded(EnumFieldNotEverywhereCode, append([]string{name}, lacking...)...).WithHint(
			"match the value with `case` to read a field only some variants have"))
		return nil
	}
	return t
}

// EnumFieldNotEverywhereCode tags the error for a field read off an enum
// value, `s.w`, where some variant of the enum has no field of that name.
// Its arguments are the field's name, then each variant that lacks it.
const EnumFieldNotEverywhereCode = "enum-field-not-in-every-variant"

// lackingVariants names the variants of an EnumFieldNotEverywhereCode error
// with their verb: "Circle has", "Circle and Point have", and past three,
// "Circle, Point, Line and 2 more have".
func lackingVariants(names []string) string {
	if len(names) == 1 {
		return names[0] + " has"
	}
	if len(names) > 3 {
		names = append(append([]string(nil), names[:3]...), fmt.Sprintf("%d more", len(names)-3))
	}
	return joinAnd(names) + " have"
}

// variantFieldType is the type of field name in variant v's payload: an
// inline struct-shaped variant's field or an embedded struct's.
func variantFieldType(v VariantDef, name string) (Type, bool) {
	for _, f := range v.Fields {
		if f.Name == name {
			return f.Type, true
		}
	}
	if st, ok := v.DataType.(*StructType); ok {
		for _, f := range st.Fields {
			if f.Name == name {
				return f.Type, true
			}
		}
	}
	return nil, false
}

// argumentCount is "1 argument" or "n arguments", for an arity error.
func argumentCount(n int) string {
	if n == 1 {
		return "1 argument"
	}
	return fmt.Sprintf("%d arguments", n)
}
