package irbuild

import (
	"fmt"
	"strings"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A qualified call reaches the function it calls through call's intrinsic
// owner arms, typeQualCall's helpers and qualImplPlan's routes. Of those,
// qualImplPlan's first two and stdRecvOwnerPlan's first read the call's
// record (recordedCallPlan, dispatchedCallPlan, recordedImplPlan); the
// others decide by what the builder spells or holds: an owner's name, a
// name-keyed table, an operand's kind. callRouteCensus counts the distinct
// sites each decision answers, split by where the call comes from (the
// source, a derive, the builder), so that a route the record makes
// unneeded is seen to reach 0 and deleted (TestIRGolden_RecordsMatchTheVM,
// maxCallRouteSites).

// callRoute is a decision that chose the function a call reaches.
type callRoute string

const (
	// qualImplPlan's routes, in the order it tries them.
	viaByRecord      callRoute = "qualImplPlan 1, recordedCallPlan: the function the record names"
	viaByDispatch    callRoute = "qualImplPlan 2, dispatchedCallPlan: the interface function the record names"
	viaConcreteIface callRoute = "qualImplPlan 3, concreteInterfacePlan: the owner's spelling as an interface, the receiver's kind"
	viaForeignIface  callRoute = "qualImplPlan 4, foreignIfacePlan: the impls filed under the owner's key, the operands' kinds"
	viaImplItem      callRoute = "qualImplPlan 5, implItemPlan: the owner's spelling as a type, its impls"
	viaStdIface      callRoute = "qualImplPlan 6, stdIfacePlan: std's index by spelling and receiver kind"
	// No program the census runs reaches routes 7 and 8, and other tests'
	// programs do. An `export fn` whose parameters are std types
	// (TestExports_ListEachExportedFunctionWithItsBodyAndTypes) reaches
	// route 7: std/json's `decode_as` instance respells `T.from_json(json)`
	// with the std type as its owner (stdKindQualCall). A `fn main` whose
	// failure is a std type (`-> Result<Unit, CurrencyMismatch>`, the
	// tour's money page) reaches route 8 through the failure's rendering
	// (displayImpl).
	viaStdMethod       callRoute = "qualImplPlan 7, stdMethodCallPlan: std's index by spelling"
	viaSiblingReceiver callRoute = "qualImplPlan 8, siblingReceiverPlan: the receiver's file's impl, by spelling"

	// typeQualCall's helpers that take the owner's spelling (ti.Name), at
	// the sites where one answers the call.
	viaSignallingOwner    callRoute = "typeQualCall, signallingOwner: a signalling callback by the owner's spelling"
	viaGenericSubst       callRoute = "typeQualCall, genericSubstKind: the owner's spelling as a type parameter"
	viaStdGenericQual     callRoute = "typeQualCall, stdGenericQualCall: a generic std member by the owner's spelling"
	viaSynthDebugRender   callRoute = "typeQualCall, synthDebugRender: a synthesized Debug by the owner's spelling"
	viaIfaceContainer     callRoute = "typeQualCall, ifaceContainerCall: an interface's container impl by the owner's spelling"
	viaStdRecvOwnerRecord callRoute = "typeQualCall, stdRecvOwnerPlan: the program's function the record names"
	viaStdRecvOwner       callRoute = "typeQualCall, stdRecvOwnerPlan: the program's impl over a std container by the owner's spelling"
	viaStdIfaceDefault    callRoute = "typeQualCall, stdIfaceDefaultCall: a std interface's default by the owner's spelling"

	// call's arms for std's intrinsic owners, which switch on the owner's
	// name and the method's.
	viaChannelArm    callRoute = "call, intrinsic owner arm: Channel, Sender, Receiver, Arm"
	viaTaskArm       callRoute = "call, intrinsic owner arm: Task"
	viaSupervisorArm callRoute = "call, intrinsic owner arm: Supervisor.spawn, spawn_all"
	viaReaderArm     callRoute = "call, intrinsic owner arm: Reader.from_chunks, from_text_chunks"

	// stdPick choosing among several std overloads by the operands' kinds,
	// by the route that asks it.
	viaPickStdIface       callRoute = "stdPick among overloads by operand kinds, in stdIfacePlan"
	viaPickStdMethod      callRoute = "stdPick among overloads by operand kinds, in stdMethodCallPlan"
	viaPickStdModuleIface callRoute = "stdPick among overloads by operand kinds, in stdModuleIfacePlan"
	viaPickStdModuleType  callRoute = "stdPick among overloads by operand kinds, in stdModuleTypePlan"
)

// callRoutes is every callRoute, with whether it is held to a maximum
// (maxCallRouteSites): every route but those that read the record. A
// route it does not list fails the lowering.
var callRoutes = map[callRoute]bool{
	viaByRecord:           false,
	viaByDispatch:         false,
	viaConcreteIface:      true,
	viaForeignIface:       true,
	viaImplItem:           true,
	viaStdIface:           true,
	viaStdMethod:          true,
	viaSiblingReceiver:    true,
	viaSignallingOwner:    true,
	viaGenericSubst:       true,
	viaStdGenericQual:     true,
	viaSynthDebugRender:   true,
	viaIfaceContainer:     true,
	viaStdRecvOwnerRecord: false,
	viaStdRecvOwner:       true,
	viaStdIfaceDefault:    true,
	viaChannelArm:         true,
	viaTaskArm:            true,
	viaSupervisorArm:      true,
	viaReaderArm:          true,
	viaPickStdIface:       true,
	viaPickStdMethod:      true,
	viaPickStdModuleIface: true,
	viaPickStdModuleType:  true,
}

// A call route census class is its route and where the call comes from:
// written in the source, written by the front end for a derive (on a
// synthesized line), or made by the builder.
const (
	callWritten = " (written)"
	callDerived = " (derived)"
	callMade    = " (made)"
)

// callOrigins is every origin a call route census class names.
var callOrigins = []string{callWritten, callDerived, callMade}

// noteCallRoute counts, under substVerify, the site of t under route: as
// written or derived when the checker recorded t (FileAnalysis.Calls), and
// as made otherwise (a call the builder wrote, carrying a record or none,
// and a copy of a written call). A route callRoutes does not list fails
// the lowering.
func (g *gen) noteCallRoute(t *ast.Call, route callRoute) {
	if !substVerify || t == nil || !(callRouteCensus.counting() || stdCallRouteCensus.counting()) {
		return
	}
	fa := g.srcFA()
	if fa == nil {
		return
	}
	line, col := nodePos(t)
	if _, listed := callRoutes[route]; !listed {
		g.calleeMismatch(line, col, fmt.Sprintf("a call is routed by %q, which no route lists", route))
		return
	}
	class := string(route) + callMade
	switch {
	case fa.Calls[t] == nil:
	case analysis.IsSynthesizedLine(line):
		class = string(route) + callDerived
	default:
		class = string(route) + callWritten
	}
	stdCallRouteCensus.note(g, class, line, col)
	if strings.HasPrefix(fa.Origin, "std/") {
		// A std function's body lowered in a program's gen (an instance,
		// a module lowered with each program) is lowered there only when
		// the artifact cache holds no lowering of it, so its sites would
		// make a count depend on the cache.
		return
	}
	callRouteCensus.note(g, class, line, col)
}

// planned counts p, when there is one, under route, and answers it.
func (bl *irScalarBuilder) planned(t *ast.Call, route callRoute, p *irQualPlan) *irQualPlan {
	if p != nil {
		bl.g.noteCallRoute(t, route)
	}
	return p
}

// pickedByKinds is stdPick for the call t, counted under route when the
// operands' kinds choose among several functions.
func (bl *irScalarBuilder) pickedByKinds(t *ast.Call, route callRoute, fs []*stdFunc, kinds []kind) *stdFunc {
	f := stdPick(fs, kinds)
	if f != nil && len(fs) > 1 {
		bl.g.noteCallRoute(t, route)
	}
	return f
}
