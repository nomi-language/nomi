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
// qualImplPlan's routes 4, 5, 6, 8 and 9, stdRecvOwnerPlan's routes by
// spelling and every stdPick choice are. The counts leave out sites in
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
	// `Display.to_string(xs)` over a std container.
	string(viaIfaceContainer) + callWritten: 7,
	string(viaIfaceContainer) + callMade:    1,
	// `Decimal.min(a, b)`, a derive's `ToJson.to_json_field(f)`.
	string(viaStdIfaceDefault) + callWritten: 4,
	string(viaStdIfaceDefault) + callDerived: 5,
	string(viaStdIfaceDefault) + callMade:    2,
	// `Debug.inspect(x)` whose record names an impl with no row in
	// machineImpls, or no impl, chosen by the operand's kind: a struct's
	// or an enum's body, an interface value's implementors, a function
	// value, a distinct over a value, the universal Debug of a Channel, a
	// Sender, a Receiver, a `Type<T>` and a type declared in a body, most
	// of them in derived Debug bodies. A record whose impl has a row is
	// viaDebugMachineRow, which reads the record.
	string(viaSynthDebugRender) + callWritten: 72,
	string(viaSynthDebugRender) + callDerived: 109,
	string(viaSynthDebugRender) + callMade:    0,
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
