---
title: "Shared State"
description: "Keep state that several tasks share and change in one task that takes messages: an actor with a handler, calls that answer, and an agent for a plain value."
---

This page builds on tasks ([Concurrency](/concurrency/)) and supervisors
([Background Work](/background-work/)).

## One task holds the state

Nomi has no variable you can change, and app fields can't change once
`boot` returns. When several callers share something that changes, such as
a hit counter, a cache or a rate limiter's tokens, give it to one task and
send the task messages. It handles one at a time, so no two changes overlap
and no locks are needed.

That task is an `Actor` from [`std::actors`](/reference/actors/). An `Agent`
is the short form for a plain value.

## An actor

An `Actor` has a state, a set of messages as an enum of your own, and one
handler that folds each message into the state. Every rule about the state
is in that handler. This rate limiter hands out tokens until none are left,
and a `Refill` message gives it more:

```nomi-run
import
    std::actors.{Actor, CallError, Reply}
    std::io
    std::supervisors.{Restart, Supervisor}
    std::testing.Clock
end

enum Limiter
    Take {reply_to: Reply<Bool>}
    Refill
end

struct Config
    context: Context
    limiter: Actor<Limiter>
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(max_running: 1, restart: Restart.Transient)
    Ok(Config{context: Context.root(), limiter: Actor.new(workers, 2, handle)})
end

fn handle(tokens: Int, message: Limiter) -> Int
    case message
        .Take{reply_to:} ->
            Reply.send(reply_to, tokens > 0)
            if tokens > 0 then tokens - 1 else 0

        .Refill ->
            2
    end
end

fn main()
    io.print("first: ${allowed()}")
    io.print("second: ${allowed()}")
    io.print("third: ${allowed()}")
    _ = Actor.cast(Config.limiter, .Refill)
    io.print("after a refill: ${allowed()}")
end

fn allowed() -> Result<Bool, CallError>
    Actor.call(Config.limiter, fn reply_to -> .Take{reply_to:})
end

group "a rate limiter"
    clock Clock.Virtual

    boot boot()

    test "it allows two, then none until a refill"
        assert allowed() == Ok(True)
        assert allowed() == Ok(True)
        assert allowed() == Ok(False)
        _ = Actor.cast(Config.limiter, .Refill)
        assert allowed() == Ok(True)
    end
end
```
<!-- expect
first: Ok(True)
second: Ok(True)
third: Ok(False)
after a refill: Ok(True)
ok a rate limiter / it allows two, then none until a refill
test result: ok. 1 passed, 0 failed
-->

[`Actor.new(owner, state, handler)`](/reference/actors/#actornew) takes any
owner: a supervisor here, so the limiter lives as long as the program, or a
block's `scope`. In a running service a
[`timer.every`](/reference/timer/#timerevery) job under the same supervisor
would send `Refill` each second.

## Calls and casts

`Actor.cast` returns once its message is queued. It waits while the inbox
is full, so a sender can't get far ahead of the handler.

`Actor.call` builds its message around a new `Reply`, which the handler
answers with `Reply.send`, and waits until it is answered. Each call has its
own `Reply`, so callers can't get each other's replies. To give up after a
while, wrap the call in
[`Task.within`](/concurrency/#the-first-answer-and-a-time-limit):
`Task.within(Duration.seconds(1), fn -> allowed())`.

A call belongs to its caller. If the caller stops waiting, because it was
canceled or a `Task.within` around it ran out, its message is withdrawn: a
message still queued is never handled, and a handler already running it is
stopped. The actor keeps the state it had before that message.

## When a call fails

A call to an agent or an actor fails with a
[`CallError`](/reference/actors/#enum-callerror):

- `Crashed(message)`, at once, when the handler or the change traps on the
  message, with the trap's text. The actor keeps its state and goes on. A
  trap on a cast ends the task instead, and a supervisor's restart rule
  decides whether it starts again, with the state it was started with.
- `Stopped`, when the agent or actor has stopped, or its owner has ended.

## An agent, for a plain value

An `Agent` is an actor whose messages are functions. Callers send it
functions on the value, and it runs them one at a time, in the order they
were sent. It needs no enum and no handler, which suits a value with no
rules of its own: a counter, a budget, the list a test collects.

`Agent.update` changes the value and returns once the change has run,
`Agent.cast` returns once it is queued, `Agent.get` reads the value, and
`Agent.get_and_update` asks and changes in one step. A block's scope and a
supervisor are both an `Owner`, so `counter` below works with either:

```nomi-run
import
    std::actors.{Agent, CallError}
    std::io
    std::supervisors.{Restart, Supervisor}
    std::tasks.Owner
    std::testing.Clock
end

struct Config
    context: Context
    hits:    Agent<Int>
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(max_running: 1, restart: Restart.Transient)
    Ok(Config{context: Context.root(), hits: counter(workers)})
end

// A hit counter, owned by whatever the caller passes.
fn counter(owner: Owner) -> Agent<Int>
    Agent.new(owner, 0)
end

fn main()
    _ = Agent.update(Config.hits, fn n -> n + 2)
    io.print("hits: ${hits()}")
end

fn hits() -> Result<Int, CallError>
    Agent.get(Config.hits, fn n -> n)
end

group "a hit counter"
    clock Clock.Virtual

    boot boot()

    test "changes run in order, and a read sees every one sent before it"
        _ = Agent.cast(Config.hits, fn n -> n + 5)
        _ = Agent.cast(Config.hits, fn n -> n + 7)
        assert hits() == Ok(12)
    end

    test "a counter a block owns stops with the block"
        mine =
            concurrent scope
                counter(scope)
            end

        assert Agent.get(mine, fn n -> n) == Err(CallError.Stopped)
    end
end
```
<!-- expect
hits: Ok(2)
ok a hit counter / changes run in order, and a read sees every one sent before it
ok a hit counter / a counter a block owns stops with the block
test result: ok. 2 passed, 0 failed
-->

An agent runs whatever function it is sent, so anyone who holds it can
change the value in any way. Keep an agent private to one file, and give
other files functions to call, as `hits` is here. When other files need to
send the changes themselves, use an actor: its enum lists every message
they can send.

### An agent in a block

[`Agent.new(scope, 5)`](/reference/actors/#agentnew) starts an agent owned
by a block, as the block's tasks are. Here eight tasks fetch pages and share
a budget of five fetches:

```nomi-run
import
    std::actors.Agent
    std::tasks.Task
end

fn main()
    (pages, left) =
        concurrent scope
            budget = Agent.new(scope, 5)

            pages =
                Task.spawn_all(scope, 1..=8, max_running: 4, fn page -> fetch(page, budget))
                |> Task.await_all()

            (pages, Agent.get(budget, fn left -> left))
        end

    fetched = pages |> Iter.filter(fn page -> page != "skipped") |> Iter.count()

    dbg fetched
    dbg left
end

// Takes one from the budget if any is left, and fetches only then.
fn fetch(page: Int, budget: Agent<Int>) -> String
    took = Agent.get_and_update(budget, fn left ->
        if left > 0 then
            (True, left - 1)
        else
            (False, left)
        end
    end)

    case took
        Ok(True) -> "page ${page}"
        _        -> "skipped"
    end
end
```
<!-- expect
dbg line 20: fetched = 5
dbg line 21: left = Ok(0)
-->

`Agent.get_and_update` takes one from the budget and answers whether it
did, in one step, so no two tasks take the same one of the five.

When the block's body ends, the block lets the agent finish the changes
already queued, then stops it, so read its last value inside the block.

Use an agent in a block when the tasks must see each other's changes while
they run. For a total at the end, have each task return its part and add
them up, which costs no messages.

## What a call costs

Each call costs a send on the actor's inbox, a slot for its answer, and
switches between tasks. If the state is mostly read, ask whether it
needs to live in the program and change at all. A value you can compute
again, or a row in a database you already query, needs none of this.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A `stopped:` function given to `Actor.new` runs once with the last state
  when the actor ends, after its queued messages, to release what the state
  holds.
- Agents and actors close one at a time, the last started first, so a
  `stopped:` function can call the actors started before its own.
- What an actor starts for itself later, as a pool opens its connections,
  goes under [`Actor.owner(actor)`](/reference/actors/#actorowner) and
  closes just before that actor.
- `Actor.cast_now` never waits: it answers `Ok(False)` when the inbox is
  full.
- `Actor.cast_after(actor, delay, message)` sends a message later, with no
  task waiting for it.
- A caller can stop after the answer came and before it read it. A call
  whose answer hands something out, as a pool lends a connection, passes
  `unclaimed:` to get it back as a message:
  `Actor.call(pool, unclaimed: Some(Pool.Return), fn reply_to -> .Borrow{reply_to:})`.
- Many tasks may cast to one actor. Its inbox keeps their messages in the
  order they arrived, so an actor is also where values from several tasks
  come together.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).
Reference: [`std::actors`](/reference/actors/).

</div>

[Generating Code](/generating-code/) is next. It shows how a tool writes
Nomi code from data, as sqlkit does in [Databases](/databases/).
