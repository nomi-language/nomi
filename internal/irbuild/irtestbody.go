package irbuild

// A `test` declaration's body, retained as an `ir.Func` and declared in the
// module's test table.
//
// A test body is retained here rather than at `funcDecl` or `emitStdFunc`,
// so the VM's test runner has a graph to drive.
//
// # Where a test body is built
//
// The body is built into an `ir.Func` for `internal/vm` to run, once, after
// `Generate` has walked every module (irRetryWalkOnlyTestBodies), so the
// generator state it writes cannot change another body's lowering. A grouped
// case is built at its declaration, since its group is already known there.
//
// So the grammar here is wider than `irScalarBody`'s, and each widening is
// gated on `irScalarBuilder.inTest` rather than admitted generally. A test
// body is observed through its own hook (`irTestBodyObserved`), so it does
// not move the `fn`-body counts `irFuncObserved` reports.
//
// The four widenings:
//
//  1. COMPARISON (`ir.Compare`). An `assert` subject is a comparison in almost
//     every case in the corpus, so without this the reachable subset is empty.
//     See internal/ir/compare.go.
//  2. `and` / `or`. The shape is `ir.BeginShortCircuit`'s, shared, and the
//     ASYMMETRIC RECORDING RULE is the reason it appears here: `or` shows its
//     left operand always and `and` shows its left only when the left DECIDED.
//     That rule is only observable through a FAILING assertion, so it has no
//     coverage anywhere except a fixture that fails on purpose.
//  3. A raw or triple-quoted String literal, which a test body uses
//     (`01-foundations/raw_strings_test.nomi`,
//     `triple_quoted_strings_test.nomi`).
//  4. `assert` / `refute` as a statement, with the `values:` rows the report
//     prints (`ir.Assert`, `ir.Record`).
//
// # What is declined
//
//   - A case under a `group`: its boot, setup, pattern and clock are
//     irtestgroup.go's and irtestsetup.go's.
//   - A bare name bound by a pipe whose stages were not recorded declines. See
//     irpatternassert.go.
//   - `testing.check`: see irtestingcheck.go for what it declines.

import (
	"fmt"
	"maps"
	"strings"

	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irTestBodyObserved is a test-only hook, nil in production, called once per
// `test` declaration the builder lowers a body for: with the case's reported
// name and its retained `ir.Func`, or nil when the shape declined.
//
// It is a hook rather than a counter, for `irFuncObserved`'s reason: a caller
// that needs it runs whole lowerings through `Generate`, which hands back no
// gen.
//
// It is separate from `irFuncObserved` rather than a third origin on it,
// because that hook's contract is "once per function the builder builds a
// body for", and a test case is not one.
var irTestBodyObserved func(name string, f *ir.Func)

// irTestBody builds a grouped case's body into a retained `ir.Func` and
// declares it in this module's test table, or queues an ungrouped case for
// irRetryWalkOnlyTestBodies. It answers nil: the case is built for the VM.
//
// It DECLINES rather than refuses, exactly as `irScalarBuild` does: the caller
// reports the refusal with the decline's reason, and a second refusal here
// would name the same gap twice.
//
// It is called with the case's scope freshly pushed, before anything else
// binds the body's names, and the order is load-bearing. `bl.lower`'s
// `*ast.Ident` arm asks `g.lookup`, so a name already bound in the gen's
// scope would resolve to an `ir.Ref` naming it, which no machine can read.
// Building first means a body's own names come from `bl.bound`, the
// `ir.Bind` destinations this builder created, which is the def-use chain
// the graph carries.
func (g *gen) irTestBody(c testCaseDecl, name string) *irScalarPlan {
	p, group, st := g.irTestBodyBuild(c, name)
	if st == irTestBodyDeferred {
		// Observed, linted and declared by irRetryWalkOnlyTestBodies.
		return nil
	}
	var fn *ir.Func
	if st == irTestBodyBuilt {
		fn = p.fn
	}
	if irTestBodyObserved != nil {
		irTestBodyObserved(name, fn)
	}
	if st != irTestBodyBuilt {
		return nil
	}
	g.irTestBodyDeclare(len(g.irModule().Tests()), name, fn, group)
	g.dc.why = "a grouped test case, built for the VM only"
	return nil
}

// irTestBodyDeclare lints a retained body and declares it at position at of
// this module's test table.
func (g *gen) irTestBodyDeclare(at int, name string, fn *ir.Func, group ir.TestGroup) {
	if err := g.irLint(fn); err != nil {
		// `irScalarLower`'s discipline: a malformed `ir.Func` is a producer
		// bug with no user input that reaches it, and recording a refusal
		// instead would let a wrong graph reach a consumer while the tally
		// reported a missing feature.
		panic(err)
	}
	g.irModule().DeclareTestAt(at, name, fn, group)
}

// irTestBodyStatus is what one case's inline build answered.
type irTestBodyStatus int

const (
	irTestBodyDeclined irTestBodyStatus = iota
	irTestBodyBuilt
	// irTestBodyDeferred is a case whose reader-shaped attempt declined and
	// whose VM-only attempt waits in gen.irTestRetries.
	irTestBodyDeferred
)

// irTestRetry is one ungrouped case waiting for its VM-only attempt. at is
// its position in the module's test table, counted when the walk reached it.
type irTestRetry struct {
	c     testCaseDecl
	name  string
	group ir.TestGroup
	at    int
	// retained is set once the attempt declared the body.
	retained bool
}

// irTestBodyBuild is the build itself, split from the declaration so the
// observation hook sees a declined attempt as nil.
func (g *gen) irTestBodyBuild(c testCaseDecl, name string) (*irScalarPlan, ir.TestGroup, irTestBodyStatus) {
	g.irDeclineOpen("test body: " + name)
	switch {
	case c.refusedBy != "":
		g.dc.note("a case the builder refused: " + c.refusedBy)
		return nil, ir.TestGroup{}, irTestBodyDeclined
	case c.body == nil || len(c.body.Stmts) == 0:
		g.dc.note("an empty test body")
		return nil, ir.TestGroup{}, irTestBodyDeclined
	case !emittableLine(c.line):
		g.dc.note("a test on a synthesized line")
		return nil, ir.TestGroup{}, irTestBodyDeclined
	}
	group, ok := g.irTestGroup(c)
	if !ok {
		g.dc.note("a `group` setup outside the retained shape")
		return nil, ir.TestGroup{}, irTestBodyDeclined
	}
	if irTestGrouped(c) {
		if p, ok := g.irTestBodyAttempt(c, name, group, irTestGrouped(c)); ok {
			return p, group, irTestBodyBuilt
		}
		g.dc.close()
		return nil, ir.TestGroup{}, irTestBodyDeclined
	}
	// AN UNGROUPED CASE IS BUILT AFTER THE MODULE WALK IS COMPLETE. It resolves
	// types and calls, and resolving writes generator state: registering the
	// generic TEMPLATE's mirror of `shapes.Holder` in `g.types`, for one,
	// would make later lowering find that mirror instead of minting the
	// `Holder<Int>` instance. Built once `Generate` has walked every module,
	// nothing it writes can change another body's lowering, so there is
	// nothing to restore. TestIRTestBody_CorpusWalkRetryMovesNoSource is the guard.
	at := 0
	if g.irMod != nil {
		at = len(g.irMod.Tests())
	}
	g.irTestRetries = append(g.irTestRetries, irTestRetry{c: c, name: name, group: group, at: at})
	return nil, ir.TestGroup{}, irTestBodyDeferred
}

// irRetryWalkOnlyTestBodies runs the VM-only attempt of every case whose
// reader-shaped attempt declined, in declaration order, and declares each body
// it retains at the position the walk reached it.
//
// `Generate` calls it once every module of the program is walked, so the
// generator state the attempts write — types, instances, package-wide names,
// used packages, the error list — is read by nothing that emits. What they
// keep is IR: the module, its symbols, the `ir.Table` of type identities and
// the host keys, which the retained graph names and the VM links.
func (g *gen) irRetryWalkOnlyTestBodies() {
	if g.fromObjects {
		return
	}
	g.irRetryWalkOnlyTestBodiesWith(nil)
}

// irRetryWalkOnlyTestBodiesWith is irRetryWalkOnlyTestBodies with a hook that
// sets up each case's context and answers its undo; a stdlib module's cases
// install their self type through it (stdtests.go).
func (g *gen) irRetryWalkOnlyTestBodiesWith(setup func(testCaseDecl) func()) {
	retries := g.irTestRetries
	g.irTestRetries = nil
	for i, r := range retries {
		g.irDeclineOpen("test body: " + r.name)
		g.at(r.c.line)
		undo := func() {}
		if setup != nil {
			undo = setup(r.c)
		}
		prevInTest, prevResult := g.inTest, g.result
		g.inTest, g.result = true, kindInvalid
		g.pushScope()
		p, ok := g.irTestBodyAttempt(r.c, r.name, r.group, true)
		g.popScope()
		g.inTest, g.result = prevInTest, prevResult
		undo()
		var fn *ir.Func
		if ok {
			fn = p.fn
		} else {
			g.dc.close()
		}
		if irTestBodyObserved != nil {
			irTestBodyObserved(r.name, fn)
		}
		if !ok {
			continue
		}
		// Earlier retries in this loop were declared before this one, and
		// every one of them preceded it in the file.
		at := r.at
		for _, prev := range retries[:i] {
			if prev.retained {
				at++
			}
		}
		retries[i].retained = true
		g.irTestBodyDeclare(at, r.name, fn, r.group)
	}
	// A retried body may have queued a generic function's instance, or a
	// generic type instance's impls, after the module flushed its own.
	g.flushInstanceQueues()
}

// flushInstanceQueues builds every queued generic function instance, generic
// type instance impl and method instance, until no queue grows.
func (g *gen) flushInstanceQueues() {
	for {
		impls, monos, methods, defaults := len(g.genericImplQueue), len(g.monoQueue), len(g.methodInstQueue), len(g.fieldDefaultQueue)
		accessors, ifaceDefaults, slots := len(g.instImplAccessorQueue), len(g.ifaceDefaultQueue), len(g.ifaceSlotQueue)
		g.flushMonoInstances()
		g.flushGenericImpls()
		g.flushMethodInsts()
		g.flushIfaceDefaults()
		g.flushFieldDefaults()
		g.flushInstImplAccessors()
		g.flushIfaceSlotDefaults()
		if impls == len(g.genericImplQueue) && monos == len(g.monoQueue) && methods == len(g.methodInstQueue) &&
			defaults == len(g.fieldDefaultQueue) && accessors == len(g.instImplAccessorQueue) &&
			ifaceDefaults == len(g.ifaceDefaultQueue) && slots == len(g.ifaceSlotQueue) {
			break
		}
	}
}

// instancesPending reports whether a queue holds work no flush has built:
// an instance another file's call asked this gen for after its own walk.
func (g *gen) instancesPending() bool {
	if g.fromObjects {
		// What a lowered file asks of it is the kept objects' or missing
		// (perfile.go), never lowered from its interface.
		return false
	}
	if g.genericImplsDone < len(g.genericImplQueue) {
		return true
	}
	for _, inst := range g.monoQueue {
		if !inst.emitted {
			return true
		}
	}
	for _, mi := range g.methodInstQueue {
		if !mi.built {
			return true
		}
	}
	for _, r := range g.fieldDefaultQueue {
		if !r.built {
			return true
		}
	}
	if g.ifaceDefaultsPending() || g.ifaceSlotDefaultsPending() {
		return true
	}
	return g.instImplAccessorsPending()
}

// irFlushLateInstances builds the instances a file's call asked another
// file's gen for after that gen's own module walk had flushed, until no gen
// has any left. Building one can ask a third gen, or the first again, for
// more, hence the loop.
func irFlushLateInstances(gens []*gen) {
	for {
		built := false
		for _, g := range gens {
			if !g.instancesPending() {
				continue
			}
			built = true
			g.flushInstanceQueues()
		}
		if !built {
			return
		}
	}
}

// irTestBodyAttempt builds one case's body. walked admits what a body built
// for the VM only admits.
func (g *gen) irTestBodyAttempt(c testCaseDecl, name string, group ir.TestGroup, walked bool) (*irScalarPlan, bool) {
	at := g.irNodePos(c.body)
	fn := ir.NewFunc(at, name)
	sh := &irFuncShell{fn: fn, syms: map[string]*ir.Symbol{}, params: map[string]ir.Temp{},
		patternOK: true, at: c.body}
	sh.frame = newIRFuncFrame(fn)
	sh.entry = fn.NewBlock(at, "entry")
	// NO RESULT SLOT AND NO RESULT TEMPORARY, which is the one structural
	// difference from `irFuncShellFor`. A test body answers nothing: a
	// passing case is the ABSENCE of a failure and its only other exit is
	// the assertion's own, so there is no storage to declare. `sh.result` stays `ir.NoTemp` and nothing here reads it.
	bl := &irScalarBuilder{
		g: g, sh: sh, f: fn, b: sh.entry,
		bound: map[string]ir.Temp{}, boundK: map[string]kind{},
		inTest: true, testApp: group.Boot != nil, testWalked: walked,
		root: c.body,
		// A block lowered as a value (an arm of an `if` or `case` used as a
		// value, `x = begin ... end`) opens its own defer scope, as it does in a
		// function body; the body's own statements register in
		// testDeferScope.
		deferOK: true,
	}
	// Types the body declares resolve by name for the extent of the body,
	// as they do for the front end (blocklocaltype.go).
	defer g.enterBlockTypes(c.body)()
	// The body's deferred calls, and those of the `setup` frames around it,
	// run at the case's exit, most recent first: a setup's resource
	// stays alive for the case and is released after the body's own.
	bl.testDeferScope = &irDeferScope{block: c.body}
	// A `with` in the setup or the body holds to the case's end, which is
	// the activation's.
	bl.testWithScope = &irWithScope{root: true, saved: ir.NoTemp}
	if !bl.testSetupChain(c) {
		return nil, false
	}
	bl.testTail = true
	ok := bl.testStmts(c.body.Stmts)
	bl.testTail = false
	if !ok {
		return nil, false
	}
	bl.closeDefers(bl.testDeferScope, c.body.Stmts[len(c.body.Stmts)-1])
	// THE EXIT IS `ir.NewReturnUnit`, the valueless `Return` the
	// representation has always had and which no producer had built: every
	// retained `fn` returns its result slot. A test body answers nothing: a
	// passing case is the ABSENCE of a failure and its only other exit is
	// the assertion's own, so there is no storage to declare and nothing to
	// return. The machine answers
	// Unit, and what a test body's value IS has one answer: nothing reads it.
	bl.b.SetTerm(ir.NewReturnUnit(bl.lastPos(c)))
	return &irScalarPlan{fn: fn, result: kindUnit}, true
}

// testStmts lowers a run of test-body statements, each seeing the ones after
// it for testStagesRead.
//
// Only the last statement of a run in the body's value position is itself in
// that position (testTail); every earlier one is an ordinary statement.
func (bl *irScalarBuilder) testStmts(stmts []ast.Node) bool {
	tail := bl.testTail
	defer func() { bl.testTail = tail }()
	for i, s := range stmts {
		bl.testAfter = stmts[i+1:]
		bl.testTail = tail && i == len(stmts)-1
		bl.markStmt(s, ir.StmtStatement)
		if leaves, ok := bl.testLeaving(s); leaves {
			if !ok {
				bl.g.dc.note("a test-body region that leaves, outside the shape")
				bl.g.dc.atNode(s)
				return false
			}
			// The region never finishes or leaves the case, so the rest of
			// the run cannot execute.
			return true
		}
		if !bl.testStmt(s) {
			bl.g.dc.note(fmt.Sprintf("a test-body statement outside the shape: %T", s))
			// A statement lowered outside `lower` (a `case`, an
			// assertion) is where a decline nothing inside it placed is
			// reported, not the test's line.
			at := s
			if es, isExpr := s.(*ast.ExprStmt); isExpr && !isNilNode(es.Expr) {
				at = es.Expr
			}
			bl.g.dc.atNode(at)
			return false
		}
		if _, returned := s.(*ast.Return); returned {
			// The rest of the run cannot execute.
			return true
		}
	}
	return true
}

// testLeaving lowers a test-body statement or binding that runs a region
// every path of which leaves (exitingOperand): an `Iter.loop` with no `break`,
// an `if` or `case` every arm of which returns or never finishes, or a block
// whose tail does (blockLeaves), alone or as an operand evaluated whatever the
// values before it. It lowers those operands for their effects, then the
// region as a statement: the loop through endlessLoop, after which the
// builder continues in a fresh block no edge reaches, as after a `return`
// (testReturn); an `if` or `case` through testRegion and a block through
// testBlock, whose arms and tail end the case by testReturn, leaving the
// builder at a join no edge reaches. Nothing after the region runs, so
// testStmts lowers nothing after it. A region that is the whole statement,
// `if c { return } else { return }`, is an ordinary statement (testStmt)
// unless it never finishes. It answers whether s is such a statement, and
// when it is, whether it lowered. A loop is still bounded by the runner's
// step budget, which ends a case that never ends.
func (bl *irScalarBuilder) testLeaving(s ast.Node) (leaves, ok bool) {
	// A statement with a value is searched as a block's is (irScalarBlock):
	// in `assert "x" == { io.print("y")  return }` nothing is judged, and
	// in `defer note(if c { return } else { return })` nothing is
	// registered.
	e := s
	stmt, isStmt := s.(*ast.ExprStmt)
	if isStmt {
		e = stmt.Expr
	}
	prefix, region, found := bl.g.exitingOperand(e)
	if !found {
		return false, false
	}
	endless := bl.g.neverFinishes(region)
	if region == e && !(isStmt && endless) {
		return false, false
	}
	if bl.recording > 0 {
		// An assertion subject reads what it lowers.
		return true, false
	}
	// In a setup, an arm's `return` ends the setup with its value
	// (testReturn), as it would ending a statement.
	for _, p := range prefix {
		val, k, _, lowered := bl.lower(p)
		if !lowered {
			return true, false
		}
		bl.irStatementDrop(p, val, k)
	}
	if !endless {
		tail := bl.testTail
		bl.testTail = false
		defer func() { bl.testTail = tail }()
		line, col := nodePos(region)
		return true, bl.testStmt(&ast.ExprStmt{Expr: region, Line: line, Col: col})
	}
	if _, ok = bl.endlessLoop(region); !ok {
		return true, false
	}
	bl.b = bl.f.NewBlock(bl.g.irNodePos(region), "after-loop")
	return true, true
}

// lastPos is the position the exit is blamed on: the body's final statement,
// which is where control leaves a case that passed.
func (bl *irScalarBuilder) lastPos(c testCaseDecl) ir.Pos {
	last := c.body.Stmts[len(c.body.Stmts)-1]
	if line, _ := nodePos(last); emittableLine(line) {
		return bl.g.irNodePos(last)
	}
	return bl.g.irNodePos(c.body)
}

// testStmt lowers one statement of a test body, reporting whether it is in the
// shape.
//
// THREE FORMS, which is `irScalarBody`'s two plus the assertion. There is no
// final-expression form: a test body's value is discarded, so the last
// statement is an ordinary statement rather than the tail `irScalarBuild`
// unwraps.
func (bl *irScalarBuilder) testStmt(s ast.Node) bool {
	line, _ := nodePos(s)
	if !emittableLine(line) {
		return false
	}
	switch st := s.(type) {
	case *ast.Assertion:
		if bl.testTail && bl.setupExit != nil {
			// A setup's final `assert x` is its value (spec §17).
			return bl.setupValue(st, st)
		}
		return bl.assertion(st)
	case *ast.PatternDestructure:
		return bl.patternAssert(st)
	case *ast.Subtests:
		return bl.subtests(st)
	case *ast.PatternBinding:
		return bl.patternBindingStmt(st, nil)
	case *ast.Binding:
		return bl.testBinding(st)
	case *ast.TupleDestructure:
		return bl.tupleBinding(st)
	case *ast.StructDestructure:
		return bl.structBinding(st)
	case *ast.With:
		return bl.withStmt(st, bl.testWithScope)
	case *ast.DistinctDestructure:
		return bl.distinctBinding(st)
	case *ast.FuncDef:
		return bl.nestedFunc(st)
	case *ast.If, *ast.Case:
		return bl.testRegion(st)
	case *ast.Block:
		return bl.testBlock(st)
	case *ast.Defer:
		return bl.deferCall(st, bl.testDeferScope)
	case *ast.ImportStmt:
		return bl.testImport(st)
	case *ast.Return:
		return bl.testReturn(st)
	case *ast.StructDef, *ast.EnumDef, *ast.TypeDef, *ast.TypeAlias, *ast.InterfaceDef:
		// A block-local type or interface declaration runs nothing: its values' layout
		// and identity come from the typeDef blocklocaltype.go resolved.
		return true
	case *ast.ExprStmt:
		if isNilNode(st.Expr) {
			panic("irbuild: testStmt: the parser never builds an ExprStmt with a nil expression")
		}
		switch e := st.Expr.(type) {
		case *ast.If, *ast.Case:
			return bl.testRegion(st.Expr)
		case *ast.Block:
			return bl.testBlock(e)
		}
		if bl.testTail && bl.setupExit != nil {
			return bl.setupValue(st, st.Expr)
		}
		val, k, _, ok := bl.lower(st.Expr)
		if !ok {
			return false
		}
		if bl.testTail && bl.testVerdict(st.Expr, val, k) {
			return true
		}
		// `irScalarBuild`'s expression-statement arm, including the `dbg`
		// drop. The drop is gated on `irTempDefinedByCall`; see irdiscard.go.
		bl.irStatementDrop(st.Expr, val, k)
		return true
	}
	bl.g.dc.note(fmt.Sprintf("a test-body statement form: %T", s))
	return false
}

// testReturn lowers `return` in a test body: it ends the case. Its value, if
// any, is the body's final value (testVerdict), and a Return runs every
// pending deferred call on the way out, as it does for a function.
//
// Nothing after the return runs, so the statements after it in its run are
// not lowered (testStmts stops), and the builder continues in a fresh block
// no edge reaches: an enclosing arm's jump or the body's exit terminates it.
func (bl *irScalarBuilder) testReturn(r *ast.Return) bool {
	if bl.setupExit != nil {
		// A `return` in a group's setup ends the setup, not the case.
		return bl.setupValue(r, r.Value)
	}
	if !bl.testExit(r) {
		return false
	}
	pos := bl.g.irNodePos(r)
	bl.b = bl.f.NewBlock(pos, "after-return")
	return true
}

// testExit ends the case at r, a `return` in a test body outside a group's
// setup, and leaves the cursor on the terminated block: the value, if any, is
// the case's verdict (testVerdict) or discarded, and the Return runs every
// pending deferred call. testReturn continues in a fresh block; an arm that
// ends in the return (`Err(e) -> return Err(e)` in a binding's `case`) is
// diverged, and its region's exit is the other arms'.
func (bl *irScalarBuilder) testExit(r *ast.Return) bool {
	if !isNilNode(r.Value) {
		val, k, _, ok := bl.lower(r.Value)
		if !ok {
			return false
		}
		if !bl.testVerdict(r.Value, val, k) {
			bl.irStatementDrop(r.Value, val, k)
		}
	}
	bl.b.SetTerm(ir.NewReturnUnit(bl.g.irNodePos(r)))
	return true
}

// testVerdict makes a value-position statement's value (testTail) the case's
// verdict when its type is `Result<T, AssertionFailure>`: an `Err` fails the case with that
// failure's own report, as a failed `assert` would. A final statement that is
// itself an assertion never reaches here, so `refute testing.check(e)` passes.
//
// The exit is an `ir.Try` whose boundary is the test body: the VM's runner
// reads an AssertionFailure a try carried out of a test body back into the
// failure's report (internal/vm/testrun.go), the path `testing.check(e)?`
// already takes. Only an `Err` whose payload is an AssertionFailure fails the
// case, and this type is the only one whose `Err` carries one.
func (bl *irScalarBuilder) testVerdict(at ast.Node, val ir.Temp, k kind) bool {
	failure, anchored := assertionFailureKind()
	d := k.def
	spec := preludeSpecFor("std/results", "Result")
	if !anchored || spec == nil || d == nil || d.preludeOf == nil || d.preludeOf.spec != spec || len(d.variants) != 2 {
		return false
	}
	errVariant := &d.variants[len(d.variants)-1]
	if len(errVariant.payloads) != 1 || errVariant.payloads[0].k != failure {
		return false
	}
	bl.b.Append(ir.NewTry(bl.g.irNodePos(at), val, renderNode(at)))
	return true
}

// testRegion lowers an `if` or `case` STATEMENT in a test body: the shared
// branch builder, with each arm's statements lowered as test statements, so
// an arm may assert, bind and print. The statement's value is discarded, so an
// `if` may omit its `else` and the arms need not agree on a kind.
//
// Only in a body built for the VM only: the test-body reader spells one
// straight block. A region inside an assertion subject is the subject's own
// lowering.
func (bl *irScalarBuilder) testRegion(n ast.Node) bool {
	if bl.recording > 0 {
		panic("irbuild: testRegion: an `if` or `case` statement while an assertion subject is recording, where testStmt never runs")
	}
	sig := irFuncSig{testArms: true}
	var ok bool
	switch t := n.(type) {
	case *ast.If:
		_, ok = bl.ifRegion(t, sig)
	case *ast.Case:
		_, ok = bl.caseRegion(t, sig)
	}
	return ok
}

// testBlock lowers a block statement in a test body: its statements are test
// statements in their own lexical scope, its deferred calls run at its exit,
// and a `with` in it holds for the block alone.
func (bl *irScalarBuilder) testBlock(block *ast.Block) bool {
	if bl.recording > 0 {
		panic("irbuild: testBlock: a block statement while an assertion subject is recording, where testStmt never runs")
	}
	defer bl.g.enterBlockTypes(block)()
	bound, boundK, syms := bl.bound, bl.boundK, bl.sh.syms
	defs, stages, after, outer, outerWith := bl.testDefs, bl.testStages, bl.testAfter, bl.testDeferScope, bl.testWithScope
	bl.bound, bl.boundK, bl.sh.syms = maps.Clone(bound), maps.Clone(boundK), maps.Clone(syms)
	bl.testDefs, bl.testStages = maps.Clone(defs), maps.Clone(stages)
	defer func() {
		bl.bound, bl.boundK, bl.sh.syms = bound, boundK, syms
		bl.testDefs, bl.testStages, bl.testAfter, bl.testDeferScope, bl.testWithScope = defs, stages, after, outer, outerWith
	}()
	scope := &irDeferScope{block: block}
	bl.testDeferScope = scope
	ws := &irWithScope{saved: ir.NoTemp}
	bl.testWithScope = ws
	defer bl.pushSetupFrame(scope, ws)()
	if !bl.testStmts(block.Stmts) {
		return false
	}
	bl.closeDefers(scope, block)
	bl.closeWithScope(ws, block)
	return true
}

// testArm lowers one arm of a test-body statement region into the current
// block and jumps to exit. The arm is its own lexical scope:
// names it binds, and their "defined as:" records, end with it.
// leaves is irFuncSig.leaves: an arm whose last statement is a `todo` or an
// `unreachable` traps there and reaches no exit.
func (bl *irScalarBuilder) testArm(exit *ir.Block, body ast.Node, leaves bool) (kind, bool) {
	bound, boundK, syms := bl.bound, bl.boundK, bl.sh.syms
	defs, stages, after, outer, outerWith := bl.testDefs, bl.testStages, bl.testAfter, bl.testDeferScope, bl.testWithScope
	bl.bound, bl.boundK, bl.sh.syms = maps.Clone(bound), maps.Clone(boundK), maps.Clone(syms)
	bl.testDefs, bl.testStages = maps.Clone(defs), maps.Clone(stages)
	defer func() {
		bl.bound, bl.boundK, bl.sh.syms = bound, boundK, syms
		bl.testDefs, bl.testStages, bl.testAfter, bl.testDeferScope, bl.testWithScope = defs, stages, after, outer, outerWith
	}()
	// The arm is a lexical scope: its deferred calls run at its exit, and a
	// `with` in it holds to its exit.
	scope := &irDeferScope{}
	bl.testDeferScope = scope
	ws := &irWithScope{saved: ir.NoTemp}
	bl.testWithScope = ws
	defer bl.pushSetupFrame(scope, ws)()
	var stmts []ast.Node
	switch t := body.(type) {
	case *ast.Block:
		defer bl.g.enterBlockTypes(t)()
		stmts = t.Stmts
	case *ast.Assertion, *ast.PatternDestructure, *ast.Binding, *ast.If, *ast.Case, *ast.ExprStmt,
		// An arm that ends the case, `Err(_) -> return`, as a test statement does.
		*ast.Return:
		stmts = []ast.Node{t}
	default:
		// A case arm's expression body, lowered as the statement it is.
		line, col := nodePos(body)
		stmts = []ast.Node{&ast.ExprStmt{Expr: body, Line: line, Col: col}}
	}
	if !bl.testStmts(stmts) {
		return kindInvalid, false
	}
	if last := lastStmtExpr(stmts); leaves && bl.g.isTrapExpr(last) {
		bl.b.SetTerm(ir.NewJump(bl.g.irNodePos(last), bl.b.ID()))
		return kindDiverged, true
	}
	bl.closeDefers(scope, body)
	bl.closeWithScope(ws, body)
	bl.b.SetTerm(ir.NewJump(bl.g.irNodePos(body), exit.ID()))
	return kindUnit, true
}

// lastStmtExpr is the expression the last of stmts is, through an
// expression statement, or nil when there is none.
func lastStmtExpr(stmts []ast.Node) ast.Node {
	if len(stmts) == 0 {
		return nil
	}
	if es, ok := stmts[len(stmts)-1].(*ast.ExprStmt); ok {
		return es.Expr
	}
	return stmts[len(stmts)-1]
}

// testBinding lowers `name = expr` inside a test body.
//
// An annotation is a coercion target with its own refusal paths, which a body
// the Go reader reads back declines and a VM-only body takes as a named
// function's body does. Repeated names also decline until assertion metadata
// follows the latest binding.
func (bl *irScalarBuilder) testBinding(b *ast.Binding) bool {
	if bl.inTest && ast.IsDiscardName(b.Name) {
		// `_ = expr` (or `_x: T = expr`) in a VM-only body: the value and its drop, as a named
		// function's body lowers it.
		src, k, ok := bl.bindingExpression(b)
		if !ok {
			return false
		}
		bl.irStatementDrop(b, src, k)
		bl.irDiscardStmtUnit(b)
		return true
	}
	if a, isAssert := b.Value.(*ast.Assertion); isAssert && b.TypeAnnotation == nil && !ast.IsDiscardName(b.Name) {
		return bl.testAssertionBinding(b, a)
	}
	if (b.TypeAnnotation != nil && !bl.inTest) || ast.IsDiscardName(b.Name) {
		panic("irbuild: testBinding: testBinding is only reached from testStmt, whose builders (test body, setup, subtests row) all have inTest set, and a discard is handled above")
	}
	// A VM-only body may rebind a name it bound itself, as a named function's
	// body may: the new binding is a fresh identity, reads in its initializer
	// see the previous one, and a later assertion's "defined as:" block
	// follows the latest binding (testDefs is overwritten below). Shadowing a
	// module-level name still declines.
	_, shadows := bl.g.lookup(b.Name)
	rebind := bl.bound[b.Name] != ir.NoTemp
	if shadows || (rebind && !bl.inTest) {
		bl.g.dc.note("a test-body binding that shadows or rebinds: " + b.Name)
		return false
	}
	// A VM-only body's annotation is a coercion target exactly as in a named
	// function's body; bindingExpression is that path. A block-valued
	// binding takes a named function's typed block delivery.
	var src ir.Temp
	var k kind
	var ok bool
	var stages []ir.AssertStage
	_, block := b.Value.(*ast.Block)
	_, conditional := b.Value.(*ast.If)
	_, match := b.Value.(*ast.Case)
	if prefixes := pipeStagePrefixes(b.Value); prefixes != nil && bl.testStagesRead(b.Name) {
		src, k, stages, ok = bl.testPipeStages(prefixes)
		if ok && b.TypeAnnotation != nil {
			// The whole pipe's value is the binding's; an annotation that
			// would convert it is not a stage the list can show.
			if want := bl.g.typeOf(b.TypeAnnotation); k != want {
				bl.g.dc.note("an annotated pipe binding whose value is not the annotation's type: " + k.nomi() + " vs " + want.nomi())
				ok = false
			}
		}
	} else if (block || conditional || match) && bl.inTest {
		// The checker's binding type is the region's destination, so an arm
		// answering `[]` takes the other arm's list type.
		src, k, ok = bl.bindingValue(b)
	} else {
		src, k, ok = bl.bindingExpression(b)
	}
	if !ok {
		return false
	}
	sym := bl.sh.localSym(b.Name)
	if rebind {
		// Reads in the initializer kept the previous identity; later reads
		// see this one.
		sym = ir.NewSymbol(b.Name)
		bl.sh.syms[b.Name] = sym
	}
	bind := ir.NewBind(bl.g.irPos(b.Line, b.Col), bl.f.NewTemp(), src, sym)
	bl.b.Append(bind)
	bl.side(bind.Dst(), irScalarSide{k: k})
	bl.bound[b.Name], bl.boundK[b.Name] = bind.Dst(), k
	bl.declareBind(bind, k)
	if bl.testDefs == nil {
		bl.testDefs = map[ir.Temp]*ast.Binding{}
	}
	bl.testDefs[bind.Dst()] = b
	if stages != nil {
		if bl.testStages == nil {
			bl.testStages = map[ir.Temp][]ir.AssertStage{}
		}
		bl.testStages[bind.Dst()] = stages
	}
	return true
}

// testAssertionBinding lowers `name = assert e` / `name = refute e`: the
// assertion, then a binding of its value, which is the judged subject.
func (bl *irScalarBuilder) testAssertionBinding(b *ast.Binding, a *ast.Assertion) bool {
	_, shadows := bl.g.lookup(b.Name)
	rebind := bl.bound[b.Name] != ir.NoTemp
	if shadows {
		bl.g.dc.note("a test-body binding that shadows or rebinds: " + b.Name)
		return false
	}
	subj, k, ok := bl.assertionValue(a)
	if !ok {
		return false
	}
	sym := bl.sh.localSym(b.Name)
	if rebind {
		// The subject read the previous identity; later reads see this one.
		sym = ir.NewSymbol(b.Name)
		bl.sh.syms[b.Name] = sym
	}
	bind := ir.NewBind(bl.g.irPos(b.Line, b.Col), bl.f.NewTemp(), subj, sym)
	bl.b.Append(bind)
	bl.side(bind.Dst(), irScalarSide{k: k})
	bl.bound[b.Name], bl.boundK[b.Name] = bind.Dst(), k
	bl.declareBind(bind, k)
	if bl.testDefs == nil {
		bl.testDefs = map[ir.Temp]*ast.Binding{}
	}
	bl.testDefs[bind.Dst()] = b
	return true
}

// testStagesRead reports whether a later statement of the test body names
// this binding bare, which is when its report prints the binding's
// `pipeline values:` block.
func (bl *irScalarBuilder) testStagesRead(name string) bool {
	for _, s := range bl.testAfter {
		if assertsBareName(s, name) {
			return true
		}
	}
	return false
}

// testPipeStages lowers a pipe-valued binding one cumulative prefix at a time
// and keeps each prefix's value for the binding's `pipeline values:` block.
// Each later stage is the pipe with its left operand replaced by the previous
// prefix's held value, so every prefix is evaluated once. A chain whose stage
// list is not a function of its spine declines.
func (bl *irScalarBuilder) testPipeStages(prefixes []ast.Node) (ir.Temp, kind, []ir.AssertStage, bool) {
	if !pipeStagesRecordable(prefixes) {
		bl.g.dc.note("a defined-as block over a pipe whose stages are not its spine")
		return ir.NoTemp, kindInvalid, nil, false
	}
	return bl.pipeStageValues(prefixes)
}

// pipeStageValues lowers a recordable pipe one cumulative prefix at a time and
// answers the whole pipe's value with each prefix's held value.
func (bl *irScalarBuilder) pipeStageValues(prefixes []ast.Node) (ir.Temp, kind, []ir.AssertStage, bool) {
	var cur ir.Temp
	var k kind
	stages := make([]ir.AssertStage, 0, len(prefixes))
	for i, node := range prefixes {
		var v ir.Temp
		var mobile, ok bool
		if i == 0 {
			v, k, mobile, ok = bl.lower(node)
		} else {
			pipe := node.(*ast.Binary)
			line, col := nodePos(pipe.Left)
			hole := &ast.Ident{Name: fmt.Sprintf("|stage %d", cur), Line: line, Col: col}
			bl.bound[hole.Name], bl.boundK[hole.Name] = cur, k
			if bl.g.holeFor == nil {
				bl.g.holeFor = map[ast.Node]ast.Node{}
			}
			bl.g.holeFor[hole] = pipe.Left
			spliced := *pipe
			spliced.Left = hole
			v, k, mobile, ok = bl.pipe(&spliced)
			delete(bl.bound, hole.Name)
			delete(bl.boundK, hole.Name)
			delete(bl.g.holeFor, hole)
		}
		if !ok {
			return ir.NoTemp, kindInvalid, nil, false
		}
		if !mobile {
			// Each prefix is held once, before the next stage reads it.
			c := ir.NewCopy(bl.g.irNodePos(node), bl.f.NewTemp(), v)
			bl.b.Append(c)
			bl.side(c.Dst(), irScalarSide{k: k, copy: irCopyForce})
			v = c.Dst()
		}
		cur = v
		stages = append(stages, ir.AssertStage{Text: renderNode(node), Val: v})
	}
	return cur, k, stages, true
}

// assertion lowers `assert e` / `refute e` in statement position: the rows the
// report will print, then the judgement.
//
// THE ROWS ARE BUILT BY THE SUBJECT'S OWN LOWERING, not here. A comparison,
// a call's arguments and `irLogical`'s two branches each record their own
// operands, because which operands are worth showing is a property of the OPERATOR and
// not of the assertion. `bl.recording` is this builder's `g.traceVar`: the
// flag that says a subject is being lowered and the rows are live.
//
// A BARE BOUND NAME IS DECLINED, and it is the one decline that is about the
// REPORT rather than about the subject. See the file header.
func (bl *irScalarBuilder) assertion(t *ast.Assertion) bool {
	_, _, ok := bl.assertionValue(t)
	return ok
}

// assertionValue is assertion answering the subject's temporary, which is the
// assertion's value: `truth = assert True` binds True.
func (bl *irScalarBuilder) assertionValue(t *ast.Assertion) (ir.Temp, kind, bool) {
	if t.Check || isNilNode(t.Expr) {
		panic("irbuild: assertionValue: nothing in the parser or analysis sets Assertion.Check, and the parser requires an expression")
	}
	// A bare name this body bound carries the binding's "defined as:" block
	// in its report (assertDefinedAs). Any other bare name, a parameter or a
	// `once`, has none.
	bare, isBare := t.Expr.(*ast.Ident)
	kw := ir.KeywordAssert
	if t.Refute {
		kw = ir.KeywordRefute
	}
	bl.recording++
	root := bl.assertRoot
	bl.assertRoot = t.Expr
	subj, k, mobile, ok := bl.lower(t.Expr)
	bl.assertRoot = root
	bl.recording--
	if !ok {
		return ir.NoTemp, kindInvalid, false
	}
	// A `Maybe`/`Result` or `Assertable` subject is a different judgement —
	// a tag comparison or the value's own `failure` impl — and
	// `rt.AssertionSite` has a separate entry point for each. The VM reads
	// the shape off the value; an Assertable's verdict is its impl's answer,
	// called below. The test-body reader spells only JudgeBool.
	shape := irAssertShapeKind(k)
	var assertable *assertableImpl
	if k != kindBool && !shape {
		if assertable = bl.assertableFailure(k); assertable == nil {
			bl.g.dc.note("an assertion subject that is not a Bool, Maybe, Result or retained Assertable")
			return ir.NoTemp, kindInvalid, false
		}
	}
	if !mobile {
		// The subject is named twice in the Go the reader spells: once in
		// `JudgeBool`'s argument list and once in the statement's own
		// `_ = <subject>` discard, so an impure one must be in a temporary.
		//
		// AFTER THE ROWS AND BEFORE THE `ir.Assert`: the records are built
		// inside the subject's own lowering, and the copy holds the value
		// that lowering answered.
		c := ir.NewCopy(bl.g.irNodePos(t.Expr), bl.f.NewTemp(), subj)
		bl.b.Append(c)
		bl.side(c.Dst(), irScalarSide{k: k, copy: irCopyForce})
		subj = c.Dst()
	}
	a := ir.NewAssert(bl.g.irPos(t.Line, t.Col), ir.NoTemp, subj, kw, renderNode(t.Expr))
	if assertable != nil {
		a.WithAnswer(bl.assertableAnswer(t.Expr, assertable, subj))
	}
	if isBare {
		def, ok := bl.assertDefinedAs(bare, subj)
		if !ok {
			return ir.NoTemp, kindInvalid, false
		}
		if def != nil {
			a.WithBinding(*def)
		}
	}
	bl.b.Append(a)
	return subj, k, true
}

// record builds one `values:` row, if a subject is being lowered.
//
// `gen.recordOperand`'s counterpart, and the two differ in ONE thing: the
// builder renders the operand at build time into Go text
// (`gen.inspectCode`) and holds that text in the Record's temporary, while
// this holds the OPERAND ITSELF and leaves the rendering to the consumer.
// `ir.Record.Val`'s doc records both readings; the node's meaning is "the
// observed value" and a Temp naming its rendering is the Go reader's own
// realization, the way every entry in `irScalarSide` is.
//
// THE SUPPRESSION IS A REQUEST AND NOT AN ANSWER, which is `ir.Record`'s own
// rule: `rt.RecordOperand` applies "an operand that reads exactly like its
// value explains nothing", so `assert 1 == 2` prints no rows and this producer
// does not decide that.
func (bl *irScalarBuilder) record(at ast.Node, val ir.Temp, k kind, suppressRedundantLiteral bool) {
	if bl.recording == 0 || isNilNode(at) || val == ir.NoTemp {
		return
	}
	// THE ROW'S GO RENDERING IS THE READER'S, AND THE KIND DECIDES WHETHER
	// THE READER CAN SPELL IT WITHOUT MINTING AT BUILD TIME.
	//
	// `bl.g.inspector(k)` is not a pure query: for a NAMED kind it reaches
	// `namedInspector`, which mints `nomiInspect_X_N` through `gen.uniq` and
	// registers an inspector for the module to emit. `gen.uniq` is one
	// counter for every generated identifier, so asking it during the build
	// would renumber every later identifier in the file, breaking this
	// type's rule that it mints no Go identifier.
	//
	// SO THE CHECK IS A CLOSED PREDICATE OVER THE KIND and touches nothing.
	// It is narrower than `inspector` — a named type's row IS renderable,
	// and this declines the reader for it rather than claiming otherwise.
	// Retention is unaffected either way: `internal/vm` renders with
	// `rt.RowText`, which is total.
	// A span, so a triple-quoted operand's row says where its closing
	// `"""` is: a String diff numbers the literal's lines from it
	// (internal/vm's literalFirstLine).
	r := ir.NewRecordOperand(bl.g.irNodeSpan(at), val, renderNode(at), suppressRedundantLiteral)
	if before, after, ok := elidedOperand(bl.assertRoot, at); ok {
		r.WithElision(before, after)
	}
	bl.b.Append(r)
}

// elisionHole stands in for an elided literal while the assertion around it
// is rendered. An identifier cannot be spelled this way, and it is about as
// wide as the collapsed literal the report writes in its place.
const elisionHole = "\x00elided literal\x00"

// elidedOperand is the text of root, the expression an assertion renders,
// split around lit: a `"""` literal that is one side of root, when root is
// a binary operator, or one of its arguments, when root is a call. The text
// is laid out with the literal written as one short word, as the report
// writes it when a line diff shows the literal's lines (ir.Record's
// WithElision). ok is false for any other operand.
func elidedOperand(root, lit ast.Node) (before, after string, ok bool) {
	if !tripleQuoted(lit) {
		return "", "", false
	}
	hole := &ast.Ident{Name: elisionHole}
	var elided ast.Node
	switch r := root.(type) {
	case *ast.Binary:
		c := *r
		switch lit {
		case r.Left:
			c.Left = hole
		case r.Right:
			c.Right = hole
		default:
			return "", "", false
		}
		elided = &c
	case *ast.Call:
		c := *r
		c.Args = append([]ast.Node(nil), r.Args...)
		for i, a := range c.Args {
			switch {
			case a == lit:
				c.Args[i] = hole
				elided = &c
			case isNamedArgOf(a, lit):
				na := *a.(*ast.NamedArg)
				na.Value = hole
				c.Args[i] = &na
				elided = &c
			}
		}
	}
	if elided == nil {
		return "", "", false
	}
	return strings.Cut(renderNode(elided), elisionHole)
}

func isNamedArgOf(arg, value ast.Node) bool {
	na, ok := arg.(*ast.NamedArg)
	return ok && na.Value == value
}

// tripleQuoted reports whether n is a `"""` literal, interpolated or not.
func tripleQuoted(n ast.Node) bool {
	switch t := n.(type) {
	case *ast.StringLit:
		return t.Triple
	case *ast.StringInterp:
		return t.Triple
	}
	return false
}

// recordCallArgs builds the `values:` rows a CALL inside an assertion subject
// contributes: `gen.recordCallArgs`.
//
// THE LITERAL RULE IS THE WHOLE CONTENT OF IT AND IT IS NOT SYMMETRIC. An
// ordinary call's literal arguments are noise — `assert double(3) == 7`
// explains nothing by printing `3 = 3` — while a call returning a BOOL is a
// PREDICATE whose literal inputs are precisely what the reader wants:
// `assert is_even(5)` shows `5 = 5`. The builder decides it from the callee's
// declared return type.
//
// `skipAssertionArg` IS CALLED RATHER THAN RESTATED, so the classification of
// a lambda, a block and a type name has one home.
// recordCallSlots is recordCallArgs for a call whose written arguments were
// placed by argSlotPlan: `recordAssertionCallSlots` exactly. Positional
// arguments come first, each against the slot at its own position, except that
// a last positional lambda or block that moved reads the last slot; then named
// arguments in written order, each against its parameter's slot. A slot no
// written argument filled holds a default the callee supplies, and records
// nothing. vals is indexed by slot.
//
// A moved bare function name (`one_skip(double)`) therefore reads its OWN
// position's slot: that slot is a
// default, so the name records no row.
func (bl *irScalarBuilder) recordCallSlots(args []ast.Node, plan argPlan, names []string, vals []ir.Temp, params []kind, result kind) {
	if bl.recording == 0 {
		return
	}
	written := make(map[int]bool, len(plan.slots))
	for _, slot := range plan.slots {
		written[slot] = true
	}
	var positional []ast.Node
	var named []*ast.NamedArg
	for _, a := range args {
		if na, ok := a.(*ast.NamedArg); ok {
			named = append(named, na)
		} else {
			positional = append(positional, a)
		}
	}
	includeLiterals := result == kindBool
	recordAt := func(arg ast.Node, slot int) {
		if slot < 0 || slot >= len(vals) || slot >= len(params) || !written[slot] || skipAssertionArg(arg, includeLiterals) {
			return
		}
		bl.record(arg, vals[slot], params[slot], !includeLiterals)
	}
	for i, arg := range positional {
		slot := i
		if i == len(positional)-1 && i != len(params)-1 && len(positional) <= len(params) {
			switch arg.(type) {
			case *ast.Lambda, *ast.Block, *ast.FieldAccessor, *ast.Capture:
				slot = len(params) - 1
			}
		}
		recordAt(arg, slot)
	}
	for _, na := range named {
		slot := -1
		for j, name := range names {
			if name == na.Name {
				slot = j
			}
		}
		recordAt(na.Value, slot)
	}
}

func (bl *irScalarBuilder) recordCallArgs(args []ast.Node, vals []ir.Temp, params []kind, result kind) {
	if bl.recording == 0 {
		return
	}
	includeLiterals := result == kindBool
	for i, arg := range args {
		if i >= len(vals) || i >= len(params) || skipAssertionArg(arg, includeLiterals) {
			continue
		}
		bl.record(arg, vals[i], params[i], !includeLiterals)
	}
}
