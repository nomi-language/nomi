package irbuild

import (
	"testing"
)

// maxCallRouteSites is how many distinct call sites each route that
// decides by spelling or by an operand's kind (callRoutes) answers in the
// programs TestIRGolden_RecordsMatchTheVM runs, as calls written in the
// source, calls the front end writes for a derive, and calls the builder
// made. Each count only goes down: a call the record plans
// (recordedCallPlan, dispatchedCallPlan) needs none of them, and a route
// no call reaches is deleted. A class with no entry is held at 0, as
// qualImplPlan's routes 4 to 7, 9 and 10, typeQualCall's late
// siblingReceiverPlan and stdRecvOwnerPlan's routes by spelling, the
// Reader arm and every stdPick choice are. The counts leave out sites in
// std's files (noteCallRoute), and were the same with the artifact cache
// empty, warm and off.
var maxCallRouteSites = map[string]int{
	// An interface's default lowered for one implementor
	// (`Shape.side(value)` with value: self): the record leaves the call
	// to dispatch, and the implementor's kind picks the impl.
	string(viaConcreteIface) + callWritten: 3,
	// A carried record that names the interface and no receiver type
	// (`Hashable.hash(%0)` in a box's thunk).
	string(viaStdIface) + callMade: 1,
	// `T.shout(x)` with T an instance's type argument.
	string(viaGenericSubst) + callWritten: 14,
	// `Display.to_string(xs)` over a std container.
	string(viaIfaceContainer) + callWritten: 7,
	string(viaIfaceContainer) + callMade:    1,
	// `Iter.map(xs, f)` and the other operations that drive a callback
	// that can signal.
	string(viaSignallingOwner) + callWritten: 46,
	string(viaSignallingOwner) + callMade:    139,
	// `Generator.bool()`, `Maybe.hash(x)`: a generic std member.
	string(viaStdGenericQual) + callWritten: 60,
	string(viaStdGenericQual) + callMade:    10,
	// `Decimal.min(a, b)`, a derive's `ToJson.to_json_field(f)`.
	string(viaStdIfaceDefault) + callWritten: 4,
	string(viaStdIfaceDefault) + callDerived: 5,
	string(viaStdIfaceDefault) + callMade:    2,
	// `Debug.inspect(x)`, most of them in derived Debug bodies.
	string(viaSynthDebugRender) + callWritten: 156,
	string(viaSynthDebugRender) + callDerived: 685,
	string(viaSynthDebugRender) + callMade:    5,
	// std's intrinsic owners.
	string(viaChannelArm) + callWritten:    57,
	string(viaChannelArm) + callMade:       1,
	string(viaTaskArm) + callWritten:       30,
	string(viaSupervisorArm) + callWritten: 19,
	string(viaSupervisorArm) + callMade:    2,
}

// callRouteRatchet holds the call route census to maxCallRouteSites: every
// route callRoutes holds, from every origin.
func callRouteRatchet() censusRatchet {
	r := censusRatchet{what: "call sites", held: map[string]bool{}, max: map[string]int{},
		fix: "plan the call from the function its record names (recordedCallPlan)"}
	for class := range maxCallRouteSites {
		// A maximum of a class no route holds is reported by
		// checkSiteCensus.
		r.max[class] = maxCallRouteSites[class]
	}
	for route, held := range callRoutes {
		if !held {
			continue
		}
		for _, how := range callOrigins {
			class := string(route) + how
			r.held[class] = true
			r.max[class] = maxCallRouteSites[class]
		}
	}
	return r
}

// checkCallRouteCensus holds the programs' call route census to
// callRouteRatchet and logs std's own lowerings', which are never held.
func checkCallRouteCensus(t *testing.T, program, std map[string][]string) {
	t.Helper()
	checkSiteCensus(t, callRouteRatchet(), program)
	checkSiteCensus(t, censusRatchet{what: "call sites in std's own lowerings"}, std)
}
