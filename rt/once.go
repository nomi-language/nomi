package rt

import (
	"sync"
	"sync/atomic"
)

// A Nomi `once` binding, as Go.
//
// # The three guarantees, and why none of them is Go's package-level `var`
//
// Spec §6 *`once` Bindings* makes `once` lazy, cached, and exactly-once. A Go package-level
// `var x = rhs()` is eager and ordered by the initialization graph, so it
// breaks the first two outright: `once a = b + 1` above `once b = 5` is legal
// Nomi and definition order is irrelevant, while Go would either reorder it or
// (through a function call it cannot see into) run it at a moment the program
// never asked for. An eager RHS also runs its side effects in a program that
// never reads the binding, which is observable.
//
// `sync.Once` is the right shape for exactly-once and caching, and it is
// deliberately not what this uses: `sync.Once.Do` re-entered on the same
// goroutine deadlocks. A cyclic `once` is a diagnosable Nomi error, and
// hanging is the one answer worse than a wrong one — a test run would hang
// with it. So the cell keeps sync.Once's lock-plus-atomic shape and adds the
// cycle test in front of the lock. The lock is held only to decide who
// forces: a second forcer waits on the cell's waiter list, a wait object
// (wait.go), so a task waiting for a `once` another task forces is one the
// task registry knows waits (package doc, "Deadlock").
//
// # Caching is on the cell, never written back to the binding's storage
//
// Writing the resolved value back into a shared map would race concurrent
// reads from sibling `spawn` task goroutines and produce a Go `fatal error:
// concurrent map read and map write`. `done` is the atomic publication flag
// whose acquire load pairs with the release store below, so the fast path
// reads `v` with no lock and no possibility of tearing.
//
// # Cycle detection is per-lineage, not per-cell, and that is load-bearing
//
// A flag on the cell would make two goroutines forcing the same once look like
// a cycle: the losing goroutine would report a spurious cyclic-once and
// corrupt the total. What identifies a cycle is that this chain of activations
// is already inside this cell's RHS, so the state belongs to the activation chain: a
// cons-list on *Frame, extended for the RHS and propagated caller-to-callee by
// the frame pointer every call already threads. That is what
// catches a cycle through an ordinary function call, which is the case the
// mechanism exists for — a direct `once a = a` is the easy half.
//
// A static acyclicity proof was considered and rejected: across an indirect
// call it is necessarily conservative, so it would refuse `once a = f()` where
// `f` simply never reaches `a` — idiomatic, safe code — while still missing a
// real cycle through a function value or a spawned task. Rejecting the valid
// and missing the invalid is strictly worse than observing the cycle happen.
//
// # Cost
//
// One atomic load per access after the first force, which laziness plus
// caching requires regardless. The cons push, the lineage walk and the child
// frame are on the first force only — once per cell per program run — so they
// are not a per-access cost.

// onceID is a cell's identity. It is the address of the header embedded in the
// cell that is compared, never the name: two files may each declare a private
// `once config`, and a name-keyed lineage would report the second as a cycle
// through the first. Same discipline as TypeID, and for the same reason — see
// dispatch.go. The struct is non-empty on purpose: Go may give two variables
// of a zero-sized type one address, which would merge two identities.
type onceID struct {
	name string
}

// forcing is one entry in a lineage's stack of `once` cells whose RHS is being
// evaluated. Immutable once built — each force conses a new node onto the
// caller's list — so the head pointer is safe to share across the
// caller-to-callee propagation the frame pointer performs, with no copying and
// no locking.
type forcing struct {
	cell *onceID
	next *forcing
}

// forcingOnce returns a child frame whose lineage records cell as being
// forced. Everything the RHS calls receives this frame, so a cycle through any
// depth of ordinary calls is visible at the re-entry.
//
// A new Frame here is the frame design's own rule: one is allocated only where
// the scope genuinely changes, and forcing a `once` is named as one of the
// four such places. It costs one allocation per cell per run.
//
// The RHS runs under the forcer's cancellation and deadline, and not under its
// scoped fields. `ctx` is the forcer's, so a `Task.cancel` or a deadline stops a
// slow RHS at its next blocking operation; `inTask` and `underDeadline` travel
// with it so that stop unwinds the forcer the way it would unwind any other
// work (a task settles Canceled, the main line reports its deadline), rather
// than landing on raiseCanceled's producer-bug arm, which a frame built
// without them would reach. `task` travels for the same reason: the RHS runs
// as the forcer's task, so a wait inside it blocks that task's record. The unwind leaves the cell unforced,
// exactly as a faulting RHS does, so the next access runs the RHS again.
//
// The forcer's `app` deliberately does not travel: a cached value must not
// depend on which caller's `with` overrides were in force when it happened
// to be forced first. The RHS reads what boot published instead (spec §15
// *Scoped application fields*): the module-level app state, which holds
// boot's result and none of the rebinds. A force before boot has published
// sees no fields, and a read traps as any pre-boot read does. A function
// value the RHS makes keeps no fields (KeptFields), for the same reason.
func (fr *Frame) forcingOnce(cell *onceID) *Frame {
	return &Frame{ctx: fr.ctx, forcing: &forcing{cell: cell, next: fr.forcing},
		app: fr.booted, booted: fr.booted, inTask: fr.inTask, underDeadline: fr.underDeadline, host: fr.host, stop: fr.stop, task: fr.task, concurrentTask: fr.concurrentTask, capture: fr.capture,
		files: fr.files, processes: fr.processes, network: fr.network, debug: fr.debug}
}

// CyclicOnceText is the one spelling of the cyclic-`once` diagnostic.
func CyclicOnceText(name string) string {
	return "cyclic 'once' binding: '" + name + "' depends on itself"
}

// OnceCell is one `once` binding's storage. The VM makes one cell per
// binding and reads it only through Get.
type OnceCell[T any] struct {
	id onceID
	mu sync.Mutex
	// forcing says a lineage runs the RHS; another forcer waits on waiters
	// until it ends, with or without a value.
	forcing bool
	waiters waitq
	done    atomic.Bool
	v       T
}

// NewOnceCell builds an unforced cell. name is the Nomi binding's own name and
// is used only in the cyclic diagnostic.
func NewOnceCell[T any](name string) *OnceCell[T] {
	return &OnceCell[T]{id: onceID{name: name}}
}

// Get returns the binding's value, forcing rhs on the first access; site is
// the read, where a forcer waits while another forces the cell.
//
// Split so the resolved path is a load and a return with nothing else in it —
// that is every access after the first, and it is what Go's inliner can see
// through.
func (c *OnceCell[T]) Get(fr *Frame, site Site, rhs func(fr *Frame) T) T {
	if c.done.Load() {
		return c.v
	}
	return c.force(fr, site, rhs)
}

func (c *OnceCell[T]) force(fr *Frame, site Site, rhs func(fr *Frame) T) T {
	// Ahead of the wait, so a re-entrant force reports the cycle instead of
	// waiting for the outer force, which waits for it.
	for n := fr.forcing; n != nil; n = n.next {
		if n.cell == &c.id {
			Trap(CyclicOnceText(c.id.name))
		}
	}
	for {
		c.mu.Lock()
		if c.done.Load() {
			// Another lineage resolved it while this one waited.
			c.mu.Unlock()
			return c.v
		}
		if !c.forcing {
			c.forcing = true
			c.mu.Unlock()
			break
		}
		// Another lineage forces it: wait for that force to end, so
		// concurrent forcers observe the one cached value — spec §6
		// *`once` Bindings*: "side effects happen exactly once". A force
		// that fails leaves the cell unforced, and a waiter forces it next.
		c.waitForce(fr, site)
	}
	defer c.endForce()
	v := rhs(fr.forcingOnce(&c.id))
	c.v = v
	c.done.Store(true)
	return v
}

// waitForce waits at site for the force in progress to end. Called with
// c.mu held; it lets it go. The wait is not cancellable, as a force in
// progress is not.
func (c *OnceCell[T]) waitForce(fr *Frame, site Site) {
	p := parkerOf(fr)
	defer p.close()
	e := &p.ents[0]
	e.reset(p, 0)
	c.waiters.push(e)
	w := wait{kind: waitOnce, site: site}
	p.block(w)
	c.mu.Unlock()
	if p.sleep(w) == wonDeadlock {
		c.mu.Lock()
		c.waiters.remove(e)
		c.mu.Unlock()
		p.deadlocked()
	}
}

// endForce ends a force, with a value or without, waking every lineage
// waiting for it.
func (c *OnceCell[T]) endForce() {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.forcing = false
	for e := c.waiters.claim(); e != nil; e = c.waiters.claim() {
		e.p.release()
	}
}
