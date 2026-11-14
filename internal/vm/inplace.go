package vm

import (
	"os"
	"slices"
	"sync"

	"github.com/nomi-language/nomi/internal/ir"
	"github.com/nomi-language/nomi/rt"
)

// Updates written in place.
//
// The compiler asks ir.Owns once per function. A struct update whose base
// the activation owns and never reads again is `opUpdateIn`, which writes
// the new fields into the base's record instead of a clone, so a chain of
// updates of a literal allocates the literal and nothing more. The rest of
// opUpdate is unchanged: the same cache, and the same handler when the
// cache cannot resolve the base, which builds a new record.
//
// Ownership crosses direct calls. Each activation carries a mask of the
// parameters its caller handed it as its own (frame.owned). A direct call
// that hands on an argument (ir.Ownership.Moves: a move of an owned class)
// is `opCallO` or `opTailO`, opCall and opTail with the index of its moves:
// the caller sets the callee's bit for each argument whose need its own
// mask meets. An update whose base is owned only through parameters tests
// its need against the mask (code.uneed) and copies when the caller kept
// the value. Every other way into a function (a function value, interface
// dispatch, a call from Go or a host, a handler's call, a tail call with
// deferred calls pending) leaves the mask empty, so a parameter is borrowed
// unless a caller proved it its own. A function's result counts as fresh at
// a call site from its own analysis (ownTable), so `s = step(s)` keeps s
// owned around a loop.
//
// A debug machine copies, on both sides of every call: it compiles no
// opUpdateIn and no opCallO, so no activation's mask is ever set. A stopped
// frame shows its variables from their registers after their last use, and
// a debugger reading `p` after `q = {..p, x: 1}`, in the caller or the
// callee, must see p's own fields. A profiling machine reads no values, so
// it writes in place as a plain one does.
//
// NoInPlaceEnv set to anything makes every machine the process opens copy,
// and so does WithCopiedUpdates; a differential run compares the two
// (TestExpectation_InPlaceUpdatesRunAsCopying).

// NoInPlaceEnv names the environment variable that turns in-place updates
// off for every machine the process opens.
const NoInPlaceEnv = "NOMI_NO_INPLACE"

// WithCopiedUpdates makes every struct update the machine runs copy its
// base, as NoInPlaceEnv does for a process.
func (m *Machine) WithCopiedUpdates() *Machine {
	m.copyUpdates = true
	return m
}

// ownership answers what this machine writes in place in f and what f's
// direct calls hand on, or nil on a machine that copies.
func (m *Machine) ownership(f *ir.Func) *ir.Ownership {
	if m.dbg != nil || m.copyUpdates || os.Getenv(NoInPlaceEnv) != "" {
		return nil
	}
	return m.codes.owns(m, f)
}

// Ownership answers what this machine writes in place in f and what f's
// direct calls hand on, as its compiler asks: nil on a machine that copies.
// A census reads it (vmhost's TestInPlaceCensus).
func (m *Machine) Ownership(f *ir.Func) *ir.Ownership { return m.ownership(f) }

// move is one argument an opCallO or opTailO may hand its callee: argument
// arg is the callee's own when the caller owns every parameter in need.
type move struct {
	need uint64
	arg  uint8
}

func movesOf(ms []ir.Move) []move {
	out := make([]move, len(ms))
	for i, mv := range ms {
		out[i] = move{need: mv.Need, arg: uint8(mv.Arg)}
	}
	return out
}

// ownTable memoizes what each function's returns hand a caller
// (ir.ResultOwnership), which every caller's ownership reads. A function's
// own recursive calls assume at first that its result is fresh and returns
// no parameter, and the analysis runs again on what it found until the
// answer holds: a call that returns has a finite depth, so its result is
// fresh by induction when every return is. A call to any other function
// still being analysed is answered not fresh, which is always right, so no
// stored answer rests on an assumption that later fails.
type ownTable struct {
	mu      sync.Mutex
	results map[*ir.Func]ir.ResultOwnership
	// stack are the functions being analysed, innermost last, and assume
	// the innermost one's assumption about its own result.
	stack  []*ir.Func
	assume ir.ResultOwnership
}

// owns answers f's ownership, with its direct callees' results.
func (t *codeTable) owns(m *Machine, f *ir.Func) *ir.Ownership {
	t.own.mu.Lock()
	defer t.own.mu.Unlock()
	return ir.Owns(f, t.callees(m, f))
}

// callees is the ir.Callees f's analysis asks, with t.own.mu held.
func (t *codeTable) callees(m *Machine, f *ir.Func) ir.Callees {
	return ir.Callees{
		Result: func(c *ir.Call) ir.ResultOwnership {
			callee, err := m.resolveFunc(c.Callee(), f.Name())
			if err != nil || callee == nil {
				return ir.ResultOwnership{}
			}
			return t.resultOf(m, callee)
		},
		Writes:  m.writesInPlace,
		Borrows: m.borrows,
	}
}

// resultOf is f's ResultOwnership, with t.own.mu held.
func (t *codeTable) resultOf(m *Machine, f *ir.Func) ir.ResultOwnership {
	o := &t.own
	if r, done := o.results[f]; done {
		return r
	}
	if len(o.stack) > 0 && o.stack[len(o.stack)-1] == f {
		return o.assume
	}
	if slices.Contains(o.stack, f) {
		return ir.ResultOwnership{}
	}
	outer := o.assume
	o.stack = append(o.stack, f)
	o.assume = ir.ResultOwnership{Fresh: true}
	var r ir.ResultOwnership
	for {
		r = ir.Owns(f, t.callees(m, f)).Result
		if r == o.assume {
			break
		}
		o.assume = r
	}
	o.stack = o.stack[:len(o.stack)-1]
	o.assume = outer
	if o.results == nil {
		o.results = map[*ir.Func]ir.ResultOwnership{}
	}
	o.results[f] = r
	return r
}

// inPlaceHost is the in-place form of a collection operation that may
// write an owned receiver (operand 0), or nil for any other crossing.
func inPlaceHost(name string) hostFn {
	switch name {
	case "Vector.set", "Vector.push":
		return vectorHostWith(name, true)
	case "Map.put", "Map.remove":
		return mapHostWith(name, true)
	case "Set.insert", "Set.remove":
		return setHostWith(name, true)
	}
	return nil
}

// writesInPlaceHosts names inPlaceHost's operations.
var writesInPlaceHosts = map[string]bool{
	"Vector.set": true, "Vector.push": true, "Map.put": true, "Map.remove": true,
	"Set.insert": true, "Set.remove": true,
}

// borrowingHosts are the collection operations that read their operands
// and keep none of them: a lookup's answer is an element, never the
// collection, so a read by one does not end the collection's ownership.
var borrowingHosts = map[string]bool{
	"Vector.length": true, "Vector.get": true, "Vector.contains": true,
	"Map.get": true, "Map.size": true, "Map.contains": true,
	"Set.size": true, "Set.contains": true,
}

// writesInPlace answers, for a crossing, the operand it may write in place
// when that operand is owned, or -1: a collection operation the machine's
// own intrinsic answers.
func (m *Machine) writesInPlace(c *ir.Call) int {
	name := c.Callee().Name()
	if !writesInPlaceHosts[name] || m.hosts[name] == nil {
		return -1
	}
	return 0
}

// borrows reports whether a crossing keeps none of its operands.
func (m *Machine) borrows(c *ir.Call) bool {
	name := c.Callee().Name()
	return borrowingHosts[name] && m.hosts[name] != nil
}

// setOwned is the owned Set record v with its membership map replaced by
// items: the record is written in place, since nothing else reaches it.
func setOwned(v any, items vmap) any {
	r, ok := structRecord(v, "sets.Set")
	if !ok || len(r.R) == 0 {
		return setFromMap(items)
	}
	r.R[0] = items
	return r
}

// ownsStorage reports whether rec has slots of its own to write. A record
// with none may be its descriptor's one shared value (a marker), which an
// update must not write into.
func ownsStorage(rec *rt.Record) bool {
	return len(rec.W)+len(rec.S)+len(rec.R) > 0
}
