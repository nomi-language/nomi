package rt

// ActorInbox is std/actors/host's `Inbox<M>`: an actor's queue of
// messages (package doc, "Calls to an actor"). It is the bounded queue of
// queue.go, so an inbox's waits, its timers and its close on a
// supervisor's drain are the queue's. A wait on an inbox reads in a
// deadlock's report as one on an actor (waitMessage, waitInboxRoom).
//
// A struct over the queue, so the value is copyable and nothing a
// program lowers reaches inside it. A message is held as the machine's own
// value, so the inbox has no Go type parameter, and so is closed, the
// message take answers once the inbox is closed and drained: a take
// answers a message on its own, never an Option the adapter would build
// around one (internal/hostgen package doc, "Type parameters").
type ActorInbox struct {
	c      *queue
	closed Value
	// kept is what the actor's last run left for the next one
	// (ActorInboxKeep), nil when it left nothing. The actor's runs follow
	// one another, so it needs no lock.
	kept *Value
}

// ActorInboxNew is `Inbox.new(size, closed)`: an empty inbox that holds
// size messages before a put waits, whose take answers closed once it is
// closed and drained.
func ActorInboxNew(size Int, closed Value) ActorInbox {
	return ActorInbox{c: newQueue(IntSaturated(size.Value())), closed: closed, kept: new(Value)}
}

// ActorInboxPut is `Inbox.put?(inbox, message)`: queues v, waiting while
// the inbox is full, and answers false when the inbox is closed, before or
// while it waits (queue.put).
func ActorInboxPut(fr *Frame, in ActorInbox, v Value) bool {
	return in.c.put(fr, waitInboxRoom, Site{}, v, nil)
}

// ActorInboxPutNow is `Inbox.put_now(inbox, message)`: queues v when the
// inbox has room and never waits. Some(true) when it queued v, Some(false)
// when the inbox is full and v is dropped, None when it is closed.
func ActorInboxPutNow(in ActorInbox, v Value) Option[bool] {
	sent, open := in.c.putNow(v)
	if !open {
		return None[bool]()
	}
	return Some(sent)
}

// ActorInboxPutAfter is `Inbox.put_after(inbox, delay, message)`: queues v
// once delay has passed on the clock in force, past the inbox's size when
// it is full, and drops it when the inbox has closed by then. No task
// waits for it, and while it is pending it feeds the inbox, so an actor
// waiting for it is not deadlocked (queue.enqueueAfter). Sent by the
// actor's own task, it belongs to the actor's current run, whose end drops
// it while it is pending or queued and not taken (servers.endRun).
func ActorInboxPutAfter(fr *Frame, in ActorInbox, delay Duration, v Value) Unit {
	in.c.enqueueAfter(delay, v, in.c.runOf(fr))
	return Unit{}
}

// ActorInboxHandBack is `Inbox.hand_back(inbox, message)`: queues v at
// once, past the inbox's size when it is full, and on a closed inbox too,
// where the actor still draining it takes it before the close. It never
// waits, so an actor handing an answer nobody read back to itself does not
// wait on its own full inbox (queue.enqueue).
func ActorInboxHandBack(in ActorInbox, v Value) Unit {
	in.c.enqueue(v, true)
	return Unit{}
}

// ActorInboxTake is `Inbox.take(inbox)`: the next message, waiting while
// the inbox is open and empty, and the inbox's closed message once it is
// closed and drained.
func ActorInboxTake(fr *Frame, in ActorInbox) Value {
	v, ok := in.c.take(fr, waitMessage, Site{})
	if !ok {
		return in.closed
	}
	return v
}

// ActorInboxClose is `Inbox.close(inbox)`: a later put answers closed and
// a waiting one wakes to say so; the messages queued stay for take. A
// second close does nothing.
func ActorInboxClose(in ActorInbox) Unit {
	in.c.close()
	return Unit{}
}

// ActorInboxKeep is `Inbox.keep(inbox, kept)`: holds v beside the queue
// for the actor's next run, in place of what was held.
func ActorInboxKeep(in ActorInbox, v Value) Unit {
	*in.kept = v
	return Unit{}
}

// ActorInboxKept is `Inbox.kept(inbox, none)`: what ActorInboxKeep holds,
// or none when nothing was kept.
func ActorInboxKept(in ActorInbox, none Value) Value {
	if *in.kept == nil {
		return none
	}
	return *in.kept
}

// ActorInboxCloser is `Inbox.closer(inbox)`: the Closer `ActorOwner.serve`
// takes, which closes this inbox as the owner ends, after the owner's other
// tasks and in reverse order of start among its actors (served.go).
func ActorInboxCloser(in ActorInbox) Closer {
	return Closer{q: in.c, actor: true}
}
