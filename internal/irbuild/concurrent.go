package irbuild

import ()

// `concurrent { }` and `std/tasks` — the structured-concurrency surface.
//
// The `concurrent { body }` block itself is lowered to IR in irconc.go. This
// file holds the `std/tasks` call rows and the helpers the builder reads for
// them.

// --- the `std/tasks` call arm ------------------------------------------------

// taskFn is one `Task` function this builder lowers.
//
// Every declaration in std/tasks is a `pub host fn ...<T>`, so
// `stdCandidateFor` short-circuits at `case generic:` before it asks anything
// about a signature and the stdlib index carries a refusal for all of them.
// The type argument comes from a Task function's first parameter or its
// lambda argument, so no turbofish is needed and none appears in the corpus.
type taskFn struct {
	// args is the Nomi arity.
	args int
	// callback marks the rows with an argument that is a CALLBACK rather
	// than a value, so the result type is read off the lambda's own kind
	// rather than off the checker's instantiated return.
	callback bool
}

// taskFuncs is the lowered surface of `impl Task<T>`.
//
// Keyed by NAME rather than positional, so a row may be added anywhere; the
// append-only rule the spec tables carry does not apply here.
//
// `spawn`, `spawn_all` and std's internal `spawn_with_timeout` take a CALLBACK
// and therefore set `callback`:
// they lower on the owner arm (ownerSpawn, ownerSpawnAll). taskCall lowers
// the rest, and std/actors/host's `Slot.run`, which also takes one, on its
// own (slotRun).
var taskFuncs = map[string]taskFn{
	"spawn":     {args: 2, callback: true},
	"spawn_all": {args: 4, callback: true},
	"await":     {args: 1},
	"outcome":   {args: 1},
	"cancel":    {args: 1},
	"await_all": {args: 1},
	// std's own waits on how tasks ended, under Task.race, timer.with_timeout,
	// Task.await_all_ok and Task.stream.
	"first_ended":   {args: 1},
	"ended_within?": {args: 2},
	// std's own spawn under timer.with_timeout.
	"spawn_with_timeout": {args: 3, callback: true},
}

// taskSpec is the `Task` row of the generic-std-host table, resolved by
// (origin, name) so a reorder cannot repoint it silently.
var taskSpec = genHostSpecFor("std/tasks", "Task")

// taskElem reads the payload kind off a `Task<T>`, by SPEC POINTER rather than
// by rendered name — so a user type spelled `Task` has its own def and answers
// false, which is the half a name check gets wrong.
func taskElem(k kind) (kind, bool) {
	spec, args, isHost := genHostOf(k)
	if !isHost || spec != taskSpec || len(args) != 1 {
		return kindInvalid, false
	}
	return args[0], true
}

// --- Task handles --------------------------------------------------------------

// taskHandleKind is the kind of `Task<payload>`.
//
// `genHostInstance` is a `*gen` method so that an instance at a
// package-RELATIVE type argument reaches a per-gen table rather than only the
// process-wide one. That per-gen fallback is needed: `Task<Request>` over a
// user enum is exactly the shape the process-wide table refuses, and a spawn
// whose body returns a user type is an ordinary program.
//
// payload is a lowered function's result or Unit, a valid kind, and the
// instance forms over any: genHostInstance refuses only an invalid argument.
func (g *gen) taskHandleKind(payload kind) kind {
	handle, built := g.genHostInstance(taskSpec, payload)
	if !built {
		panic("irbuild: Task<" + payload.nomi() + "> did not form over a lowered function's result")
	}
	return handle
}
