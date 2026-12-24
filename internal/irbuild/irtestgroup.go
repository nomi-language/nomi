package irbuild

// A test case under a `group`.
//
// A group contributes three things to each case in it:
//
//   - `boot server.boot(Startup.new())`: a fresh app per case, built on the case's
//     own frame and torn down (its scope drained, boot cleanups run) when
//     the case ends. The case records, in its `ir.TestGroup`, the entry
//     boot's symbol and a zero-parameter function that evaluates the `boot`
//     line's argument, the Startup; `ir.Module` records the boot through
//     `AddTestBoot`, and the VM runner calls the startup function and then
//     the boot on the frame rt hands the case.
//   - `clock Clock.Virtual`: the case, its boot and its drain run in a
//     virtual-time bubble. The VM runner supplies `rt/vclock.RunCase`, and
//     rt's runner opens it.
//   - `setup` and the case's pattern: the setup's statements run in the
//     case's own activation before the body, and the pattern binds its
//     value. See irtestsetup.go.

import (
	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
	"github.com/nomi-language/nomi/internal/ir"
)

// irTestGroup answers what the case's group asks a runner to arrange, or false
// when it is outside what the VM runner can arrange.
func (g *gen) irTestGroup(c testCaseDecl) (ir.TestGroup, bool) {
	group := ir.TestGroup{VirtualClock: c.clock == "Virtual"}
	for _, s := range c.setups {
		if s.boot == nil {
			continue
		}
		t, _ := s.group.(*ast.TestDecl)
		fd := analysis.TestGroupBoot(g.fa, t)
		owner := g.irEntryBootOwner(fd)
		if fd == nil || owner == nil {
			g.dc.note("a test boot that names no entry boot this program lowers")
			return ir.TestGroup{}, false
		}
		startup, ok := g.irTestStartup(t, owner.typeOf(fd.Params[0].TypeAnnotation), c.row)
		if !ok {
			return ir.TestGroup{}, false
		}
		group.Boot = owner.irCalleeSym(fd, fd.Name)
		group.BootLine, group.BootText = t.BootLine, "boot "+renderNode(t.Boot)
		group.Startup = startup
		g.irRecordTestBoot(group.Boot)
	}
	return group, true
}

// irEntryBootOwner answers the unit that declares entry boot fd, whose symbol
// table names it, or nil.
func (g *gen) irEntryBootOwner(fd *ast.FuncDef) *gen {
	if fd == nil {
		return nil
	}
	if g.reg == nil {
		if declaresBoot(g.nodes) == fd {
			return g
		}
		return nil
	}
	for _, unit := range g.reg.gens {
		if unit != nil && declaresBoot(unit.nodes) == fd {
			return unit
		}
	}
	return nil
}

// irRecordTestBoot notes a boot this unit's cases start, recorded on the
// module with AddTestBoot once every unit is built.
func (g *gen) irRecordTestBoot(sym *ir.Symbol) {
	for _, seen := range g.irTestBoots {
		if seen == sym {
			return
		}
	}
	g.irTestBoots = append(g.irTestBoots, sym)
}

// irNoteBootCall records callee as a boot this unit's tests start when decl
// is an entry boot: a test that calls one as an ordinary function (the
// checker admits no other call outside a group's `boot` line). The VM then
// runs it on a boot frame, and hands the calls it defers to the case's cleanup, as for a group's boot.
func (g *gen) irNoteBootCall(decl *ast.FuncDef, callee *ir.Symbol) {
	if decl != nil && callee != nil && g.fa != nil && g.fa.Program().BootFunctions[decl] {
		g.irRecordTestBoot(callee)
	}
}

// irTestStartupToken is the declaration identity of a group's startup
// function: the group whose `boot` line it evaluates, and the row of the
// group's `subtests` block it evaluates it for (-1 when it has none).
type irTestStartupToken struct {
	group *ast.TestDecl
	row   int
}

// irTestStartup builds, once per group, the zero-parameter function that
// evaluates the argument of the group's `boot` line, the Startup the entry
// boot receives, whose kind is k, and answers its symbol.
//
// In a group's `subtests` block the argument may read the row, so each row
// has a startup function of its own, which binds the row's pattern first.
func (g *gen) irTestStartup(t *ast.TestDecl, k kind, row *testRow) (*ir.Symbol, bool) {
	call, isCall := t.Boot.(*ast.Call)
	if !isCall || len(call.Args) != 1 {
		panic("irbuild: irTestStartup: a `boot` line that does not call a boot with its Startup, which the checker refuses")
	}
	arg := call.Args[0]
	if named, isNamed := arg.(*ast.NamedArg); isNamed {
		arg = named.Value
	}
	token := irTestStartupToken{group: t, row: -1}
	if row != nil {
		token.row = row.index
	}
	sym := g.irCalleeSym(token, "boot startup")
	if g.irModule().FuncFor(sym) != nil {
		return sym, true
	}
	if !irRetainedValueKind(k) {
		panic("irbuild: irTestStartup: the boot's parameter is std's Startup struct, which is retained")
	}
	at := g.irNodePos(arg)
	f := ir.NewFuncFor(at, sym)
	sh := &irFuncShell{fn: f, params: map[string]ir.Temp{}}
	sh.entry = f.NewBlock(at, "entry")
	sh.result = f.NewTemp()
	sh.slot = ir.NewSlot(at, sh.result, g.irTypeOf(k))
	sh.entry.Append(sh.slot)
	bl := &irScalarBuilder{g: g, sh: sh, f: f, b: sh.entry, returnKind: k}
	if row != nil {
		if !bl.testBindRow(row) {
			return nil, false
		}
	}
	val, _, _, ok := bl.lowerWant(arg, k)
	if !ok {
		return nil, false
	}
	bl.resultCopy(arg, val)
	bl.side(sh.result, irScalarSide{k: k})
	bl.b.SetTerm(ir.NewReturn(at, sh.result))
	g.irRequireLint(f, "a test boot startup graph")
	g.irModule().AddFunc(f)
	return sym, true
}

// irTestGrouped reports whether a case inherits anything from a group. Such a
// case is built at its declaration; any other waits for
// irRetryWalkOnlyTestBodies (irTestBodyBuild).
func irTestGrouped(c testCaseDecl) bool {
	return len(c.setups) != 0 || c.ctxPat != nil || c.clock != "" || c.row != nil
}

// recordedQualCall lowers a qualified call inside a grouped case's assertion
// subject and then records its `values:` rows after the call's operands are
// evaluated: after every row the operands themselves recorded, with the
// literal rule decided by the call's result.
//
// A path that does not lower its operands through irQualLowerArgs leaves no
// operands to record, and a report missing a row is a wrong failure message,
// so such a call declines. A piped call records nothing.
func (bl *irScalarBuilder) recordedQualCall(t *ast.Call, lower func() (ir.Temp, kind, bool, bool)) (ir.Temp, kind, bool, bool) {
	prevCall, prevArgs, prevSeen := bl.qualRecord, bl.qualRecordArgs, bl.qualRecordSeen
	bl.qualRecord, bl.qualRecordArgs, bl.qualRecordSeen = t, irQualArgs{}, false
	v, k, mobile, ok := lower()
	args, seen := bl.qualRecordArgs, bl.qualRecordSeen
	bl.qualRecord, bl.qualRecordArgs, bl.qualRecordSeen = prevCall, prevArgs, prevSeen
	if !ok {
		return ir.NoTemp, kindInvalid, false, false
	}
	if t == bl.pipedCall {
		return v, k, mobile, true
	}
	if !seen || !args.ok || len(args.temps) != len(t.Args) {
		bl.g.dc.note("a qualified call in an assertion subject whose operands no row can name")
		return ir.NoTemp, kindInvalid, false, false
	}
	if bl.isMembershipCall(t) {
		// `assert x in xs`: the rows read in the test's order, the value
		// before the collection, as they run.
		bl.recordCallArgs([]ast.Node{t.Args[1], t.Args[0]}, []ir.Temp{args.temps[1], args.temps[0]}, []kind{args.kinds[1], args.kinds[0]}, k)
		return v, k, mobile, true
	}
	bl.recordCallArgs(t.Args, args.temps, args.kinds, k)
	return v, k, mobile, true
}

// rowsUnrecorded reports whether lowering call t inside an assertion subject
// would leave its `values:` rows unrecorded: true unless recordedQualCall is
// lowering t and records them after it.
func (bl *irScalarBuilder) rowsUnrecorded(t *ast.Call) bool {
	return bl.recording > 0 && bl.qualRecord != t
}
