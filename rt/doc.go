// Package rt is Nomi's runtime library: the collections, exact Int
// arithmetic and its trap text, Float semantics, structural hashing,
// equality, scalar rendering, the frame, the task and supervisor runtime,
// and the test reporter, whose line diff is also the unified diff
// `nomi fmt -d` prints. The VM (internal/vm) runs over it, and built
// executables link it. Its internal
// organization may change freely to serve the VM.
//
// # It is a leaf
//
// rt imports only the Go standard library, one third-party module
// (github.com/rivo/uniseg, for grapheme clusters), and its own packages. It
// must never reach nomi/analysis, nomi/ast or nomi/parser: a VM runner that
// carries a program's bytecode has no front end in it, and rt is the library
// it links. rt shares a Go module with the compiler, so a new dependency of
// the module is not a dependency of rt unless rt imports it.
//
// This is enforced, not intended: see imports_test.go's
// TestRuntimeImportsOnlyItsAllowlist and internal/vm/runtime_deps_test.go's
// TestRuntimeArtifactLinksNoFrontEnd.
//
// # One implementation, not two agreeing ones
//
// rt owns the native-typed core (IntAdd and its siblings over Int values,
// DivByZeroError, FormatFloat over float64), and everything that needs one
// of those rules calls it. `9223372036854775807 + 1` is therefore
// 9223372036854775808 wherever it happens because the same lines run, not
// because a test says so. One thing in this package is genuinely a second
// encoding of a rule stated elsewhere, and it is called out where it is
// defined: FormatBool (std derives "True"/"False" from a Nomi `impl
// Display`).
//
// # Calling convention
//
// Functions that run Nomi code take `fr *Frame` first (see frame.go).
// Runtime faults are panics carrying *Error, recovered at the VM's boundary.
// A task's end, a supervised task's attempt and a call's function run with
// ReplySlotRun recover theirs, and a cancellation's, and classify them with
// one function (endingOf in concurrent.go) into std's `Outcome`.
//
// # Calls to an actor
//
// A call to an std::actors actor is one ReplySlot (replyslot.go), a one-shot
// slot the caller waits on and the call's step, run by the actor, answers. It is waiting, then
// answered or withdrawn, and an answered slot is claimed when the caller
// takes it or withdrawn when the caller leaves first. Each move is made
// under the slot's lock, so an answer and a withdrawal that race have one
// order. The caller's wait is a wait object (waitReply), so it answers the
// caller's cancellation and the deadlock report. An answer to a
// slot the caller withdrew from, or to one answered already, is refused
// (ReplySlotAnswer answers false), and a withdrawal from a slot answered says
// the caller did not return the answer (ReplySlotWithdraw answers true).
// Either side then gives the answer back, and when the call passed
// std/actors' `on_undelivered`, the actor gets it as a change, put with
// ActorInboxHandBack (actorinbox.go): it queues the change past the
// inbox's size and never waits, so an actor handing back from its own task
// does not wait on its own full inbox.
//
// An actor's inbox is an ActorInbox: the bounded queue (queue.go) under
// entry points of its own, so a put, a take, a timer's put and the close a
// supervisor's drain makes are the queue's, with its feeders and its waits,
// and a wait on an inbox reads in a deadlock's report as an actor's
// (waitMessage, waitInboxRoom).
//
// ReplySlotRun runs the call's step on the actor's own goroutine, on a
// frame whose context is the actor's and also ends when the caller
// withdraws, from the withdrawing goroutine, so no goroutine waits per
// call. The context is part of the slot, and the Go context a wait selects
// on is made only when the step waits, so a step that never waits costs
// no context. A withdrawal sets the frame's stop flag, the actor's own, so
// the body stops at its next safe point and its deferred calls run, as a
// canceled task's do, and the flag is the actor's again when the body
// ends. A withdrawal while the step runs, before it answers, makes the run
// Canceled however the step ended, so the actor keeps its earlier value;
// an answer the stopped step sent is dropped, since nothing was handed
// out. A cancellation of the actor's own task while the body runs is not
// the body's answer: it unwinds the actor
// (TestReplySlotRun_TheActorsOwnCancellationPassesThrough). A slot whose
// caller still waits runs again, as an actor tries a caller whose
// function answered `Wait` after each change, each run on a context of
// its own.
//
// SupervisorSpawnWithEnd and SupervisorServe are how a task a supervisor
// owns learns that it will not run again. Its ended function runs in the
// task's own goroutine once runWithRestarts has returned without canceling
// it: the body completed, or it failed and the policy gave up. It never
// runs between restarts, holds no `max_running` slot, and a trap in it is
// reported and contained (TestSupervisorEnded_*). std::actors passes the
// actor's `shut`, so the calls still queued answer `Stopped`. Before it
// runs, the task has left the supervisor's count of unfinished tasks
// (SupervisorUnfinished), so what it tells another task is read against a
// count without it: std::jobs' runs tell the claimer their slot is free
// this way.
//
// # Ending what an owner serves
//
// SupervisorServe and ScopeServe are std::tasks' `Owner.serve` on a
// supervisor and on a block: a task that reads a queue, an actor's inbox or
// a stream's, until its owner closes it. Both list the task in one servers
// set (served.go), a block's own or the supervisor registry's, and both
// owners end what they serve the same way: a stream's queue closes when the
// owner begins to end, and the actors' inboxes close after the owner's
// other tasks have ended, one at a time, the actor started last first, each
// actor's task ended before the next inbox closes. The order is the order
// of start across the program, so an actor finds what it calls, which was
// started before it, still open as it handles what is queued and runs its
// `on_stop` function, whichever owner holds each. A supervisor's drain
// takes every supervisor's ordinary tasks first (their grace period, then
// cancel and unwind), then closes the actors of all of them in that order
// within the longest shutdown_timeout among their supervisors, and cancels
// the actors left when it passes (closeActors). An actor's task is no
// ordinary task of its supervisor (server.servesActor): it takes no
// `max_running` slot, before or after a restart (runInSlot), so the limit
// counts the supervisor's tasks alone; the grace period and
// `Supervisor.flush` do not wait for it; the supervisor's cancel does not
// stop it; and once the drain has closed its inbox the supervisor does not
// restart it. A stream's producer is an ordinary task but takes no slot
// either, so a stream never keeps the task that reads it from starting. A
// task `Owner.spawn` starts on `Actor.as_owner` is ordinary and takes one.
// Once the actors begin to
// close, an owner serves nothing new of its own (servers.start answers
// false).
//
// A task served with an actor as its parent (the `of` Closer, from
// std::actors' `Actor.as_owner`, which ActorOwnerOf resolves to the actor's
// owner) is that actor's helper, listed in the same set. It closes just
// before its parent, the helper started last first, whenever it started,
// and a helper's own helpers before it (closeNext goes down from the actor
// started last to its newest open helper). It may start while the actors
// close, as long as its parent is open, and it ends with its parent's run:
// a supervisor that restarts the parent starts it with none (endRun).
//
// ScopeSpawn is `Task.spawn(scope, body)` on a block's Scope, the value a
// `concurrent scope` block hands its body (ScopeOf): the task starts in the
// block the Scope names (spawnScopeTask), whatever frame calls it, and
// TaskSpawnAll starts each of a batch the same way. No spawn reads the
// calling frame's block. A block counts a task in (blockScope.enroll) only
// while its context has not ended, under the lock its end's wait takes, so
// a Scope kept past its block starts nothing and answers a task already
// Canceled. ScopeStart is `Owner.spawn` on a block: a task the block's
// normal end waits for before it cancels the rest (ScopeFinish).
// ScopeServe is `Owner.serve` on a block ("Ending what an owner serves").
// ScopeSpawnWithTimeout is the spawn under `timer.with_timeout`: its task's Go context
// answers Deadline with the moment the wait runs out, or the earlier
// deadline it already had, so Go code under the body (a dialer, an HTTP
// client) bounds its work by it. The deadline ends nothing itself;
// `timer.with_timeout` cancels the task, which ends its context as any cancel
// does.
//
// A frame's Go context carries what the machine gives every frame: its
// locale data, phrase tables, streams, files and input. A supervised task's
// frame takes those values from the frame that spawned it and its
// cancellation from the supervisor (supervisor.go), so it outlives the
// request that spawned it and still reads the program's locale data rather
// than `cldrdata.Default`'s, which a runner leaves empty
// (TestSupervisorTaskReadsTheSpawnersContextValues, and vmhost's
// TestLocaleImage_ASupervisedTaskReadsTheProgramsLocales).
//
// # The queue
//
// One bounded queue (queue.go) carries values between tasks: a buffer of
// a fixed capacity, a closed flag and two waiter lists under one lock. A
// put waits while it is full, a take while it is open and empty, and a
// close wakes both; a value can also be queued past the capacity at once
// (enqueue), after a delay (enqueueAfter), or not at all when it is full
// (putNow), and a queue a supervisor's task serves closes in the program's
// drain (served.go). It has three users, each with entry points and
// wait kinds of its own: an actor's inbox (ActorInbox), a std::streams
// stream's values (StreamQueue), and a signal feed (signals.go), which a
// std::signals stream reads as its StreamQueue.
//
// # Cleanups after a stop
//
// A deferred call that runs while its task is being stopped (canceled, or
// a call's function whose caller withdrew) runs on
// Unstoppable's frame. It has no safe point, and its context keeps the
// stopped one's values and drops its cancellation, so every wait in the
// cleanup runs to its end: a timer, a queue, a task, an actor's answer, an
// adapter that reads the frame's context. Only the final stop the context
// carries ends those waits (withFinalStop), and only time running out sets
// one: the host's context of an activation (NewHostFrame), a test case's
// limit or a host's end of a started program's call (WithCancel), and for
// a supervised task the registry's root, which the drain ends after every
// supervisor's shutdown_timeout and unwind budget and the actors' close. A main line under a
// context that never ends has none, so only a deadlock report or the
// process's exit stops its cleanups; a shutdown signal's drain ends with
// os.Exit.
//
// # Int: exact at any size
//
// An `Int` holds a whole number of any size, and its arithmetic is exact. A
// value that fits in 64 bits stays as cheap as a plain 64-bit integer.
//
// A value that fits int64 is an `int64` everywhere: a [Value], a VM word
// register, a record's word slot. A value past int64's range is a
// [*BigInt], an immutable `math/big` integer (bigint.go). There is one
// canonical form: every operation and constructor returns an int64 when the
// value fits, so `big - big` that lands back in range is an int64 again,
// and a value that fits int64 is never a *BigInt. Two equal Ints therefore
// have the same Go type, and equality, hashing, ordering, Map keys and
// rendering compare like with like and need no normalization.
//
// A big value in a word slot occupies the word [BigWord] (2^63, the bits of
// `math.MinInt64`), and the value itself sits beside the word, where the
// collector can see it. In a record that is the record's big slots
// (record.go): references past the layout's own, one per word slot, which a
// record allocates only when it holds a big Int. A record that holds none
// keeps its plain layout, and code that writes an int64 word straight into
// a slot stays right, since a word of BigWord with no big slot beside it is
// its own int64, `math.MinInt64`. In the VM's registers it is the word
// bank's shadow (internal/vm package doc, "Big Ints in the word bank"),
// which also lists the representations not taken.
//
// A literal too long for int64 is carried through the AST and IR as a big
// constant, and the image encodes it as base-10 text.
//
// `Int.wrapping_add`, `wrapping_sub` and `wrapping_mul` ([IntWrapAdd] and
// its siblings, over [Wrap64]) return the low 64 bits of the exact result as
// a signed int64, so a hash a program writes stays a 64-bit number.
//
// # Hashing
//
// Every structural hash, `String.hash` and `Bytes.hash` among them, is keyed
// by a 128-bit key each process draws from crypto/rand when it starts, so
// nobody outside the process can choose keys that collide; NOMI_HASH_SEED
// fixes it, and a test binary fixes it for itself and its children
// (hashkey.go). Strings and Bytes hash by SipHash-1-3, composites fold
// through a keyed non-linear mix, and an Int and a Float keep their own
// bits (hash.go).
//
// # Deadlock
//
// A program stops with a report when no task of it can run again (spec §16
// *Deadlock*). The report may miss a deadlock and never names one that is
// not: a false report would kill a correct program.
//
// One registry (deadlock.go) holds a record per task, under one lock: each
// main line (`nomi run`'s main, an embedder's call, a test case: MainLine),
// each `concurrent` task and each supervised task. A record runs or is
// blocked, and the registry counts the running ones. A spawner records its
// task running before the task starts, and only a task's own goroutine
// blocks its record.
//
// Every wait that can block a task forever is a wait object with its own
// waiter list (wait.go): a queue's takes and puts (queue.go), which an
// actor's inbox and std::streams' queue are (actorinbox.go,
// streamqueue.go), a task's end (latch), which
// `Task.await`, `Task.outcome` and `Task.await_all` wait for, and
// std/tasks' internal `first_ended` and `ended_within?` (TasksFirstEnded,
// TaskEndedWithin, which tell the order tasks ended in by a count each end
// takes), a block's first failure, which `await_all` also waits for, a block's
// running tasks, which its end waits for, a `max_running` slot (semaphore)
// of a `spawn_all` batch or of a supervisor's ordinary tasks, a `once` another task forces
// (once.go), and a supervisor's ordinary tasks, those that serve no actor's
// inbox, which `Supervisor.flush` and the drain's grace period wait for. A Go channel or WaitGroup would wake some goroutine without
// saying which; a wait object's waker knows exactly whom it wakes.
//
// A waiter puts its parker on the list of each object it waits on and
// records itself blocked while it holds the locks of all of them, so no
// waker finds it before the registry knows it waits. A waker takes it off
// the list and claims its parker under the object's lock, once, and records
// it running before the waker goes on, so before the waker can itself
// block. The invariant: the registry's count of running records is exact
// at the instant it reads zero. Every claim of a blocked record comes from
// a running task holding an object's lock, which records the waiter running
// before it can block itself; from the registry, delivering its report;
// or from something outside the tasks, which the check counts as able to
// wake the waiter for as long as it can claim it (below). So when the
// count reads zero and no blocked wait could end from outside, no claim is
// pending and none can come: every task waits for another, for good. The
// check runs at each moment the count can reach zero, when a task blocks
// or ends, and when something that could wake a waiter stops being able to.
//
// A wait could end from outside the tasks, and nothing is reported while
// one exists, when it has a timer of its own (std/tasks' `ended_within?`,
// a flush's bound, std/timer's `slept?`); when its context has a
// deadline or has ended already (an embedder's deadline, a task whose
// cancel will wake it, a cleanup's final stop; a cleanup's wait does not
// answer its task's cancel); when it is on a queue something
// outside the tasks feeds; or when it is a `Supervisor.flush`, whose
// supervisor's tasks may wait in ways no wait object records. Nothing is
// reported while a drain runs (it closes queues and cancels supervised
// tasks from goroutines of its own), nor while a task lives that no main
// line spawned (a program kept for a host's calls), nor once the registry
// found two goroutines waiting on one record, which it then distrusts for
// good. An embedder canceling its call is no wake: it ends the call.
//
// What feeds a queue from outside the tasks, found in the code: a signal
// feed (subscribeSignals), which puts from a goroutine of its own, the
// drain of the supervisors, which a shutdown signal starts and which
// closes each queue a supervisor's task serves (SupervisorServe,
// queue.feedUntilClosed), and a pending ActorInboxPutAfter (std::actors'
// `Actor.send_after`), whose timer puts from a goroutine of its own, until
// it fires or, when the actor sent it itself, its run's end drops it
// (served.go, "What a run sends itself"). Each
// counts itself on its queue while it can put or close
// (taskRegistry.feed). A queue a block's task serves (ScopeServe) counts
// nothing: the block's own frame closes it when the body returns, and a
// frame that waits cannot. Every other
// outside event reaches a program
// through a task in a call into Go: std's servers hand a request to a task
// waiting in `next`, its process waits, standard input and terminal reads,
// sockets, WebAssembly calls and `timer.sleep` are host calls their task
// makes, and a task in one is never blocked, since only a wait object
// blocks a record. A supervised task's restart delay and the input lock
// are waits of that kind too.
//
// The report goes to every blocked main line as the fault its wait raises:
// DeadlockText, then each of its tasks, what it waits for and where, the
// Site its machine gave the wait (internal/vm passes each blocking call's
// position). A machine running a case under a virtual clock also notes
// each call into Go on the calling task's record (EnterGo), which is where
// a case given up on waits (CaseStillRunning). In a virtual-clock bubble the
// report comes before the bubble finds every goroutine blocked, since the
// last task to block runs the check before it sleeps; a parker's channel is
// made by the goroutine that waits on it, so the bubble counts that wait as
// durably blocked.
//
// The registry is touched only when a task starts or ends, blocks or is
// woken: a put into a buffer with room, or a take from a buffer with no
// put waiting, takes the queue's lock alone.
//
// # A virtual-clock bubble on js/wasm
//
// In a js/wasm build, a function syscall/js's FuncOf makes inside a bubble
// enters the bubble when JavaScript calls it, and entering it panics on a
// goroutine already in it, which is where JavaScript calls a function it
// answers before returning. Two kinds of Go code meet that in a bubble.
// Go's own file calls (os, and the zone loader through it) make such a
// function for each call; OutsideBubble runs them on a goroutine started
// at init, outside every bubble, and the caller's wait there does not move
// the bubble's clock. std::wasm's imports are called by the instance's
// code during the caller's own call and run Nomi code, which must run on
// the caller's goroutine in its bubble: internal/stdwasm makes its one
// JavaScript function for every import at init, outside every bubble.
//
// # Signals
//
// SIGINT and SIGTERM are shutdown's (shutdown.go): they drain the
// supervisors, run boot's cleanup and exit, and nothing else takes them.
// Every other signal the process catches goes through one registry
// (signals.go): a watch per signal number, registered with signal.Notify
// for that number alone, hands each arrival to the feeds that want it, and
// a feed puts a value on a queue its subscriber reads
// (subscribeSignals). std::signals' streams read feeds; another runtime
// feature a signal drives subscribes the same way, with the value computed
// at each arrival. An arrival while a value of its signal waits untaken is
// dropped, and the take that takes the value ends that, under the queue's
// lock, so an arrival after a take returned is a value. A feed
// closes with the frame that made it and at the drain, and a signal no feed
// wants gets its default action back.
package rt
