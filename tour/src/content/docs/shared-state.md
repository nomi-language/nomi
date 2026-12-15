---
title: "Shared State"
description: "Keep state that several tasks share and change in one task that takes messages: an agent behind a type of your own, and an actor when the answer has to wait."
---

This page builds on tasks ([Concurrency](/concurrency/)) and supervisors
([Background Work](/background-work/)).

## One task holds the state

Nomi has no variable you can change, and app fields can't change once
`boot` returns. When several callers share something that changes, such as
a hit counter, a cache or a rate limiter's tokens, give it to one task and
send the task messages. It handles one at a time, so no two changes overlap
and no locks are needed.

[`std::actors`](/reference/actors/) has two such tasks. An `Agent` holds a
value and runs the functions it is sent. It is the one to reach for. An
`Actor` takes messages of your own design, for the cases
[at the end of this page](#when-to-use-an-actor).

## An agent behind a type

Put the agent in an opaque type, and write a function for each thing a
caller can do. This rate limiter hands out tokens until none are left:

```nomi-run
// FILE: main.nomi
import
    std::io
    std::supervisors.{Restart, Supervisor}
    limiter.Limiter
end

struct Config
    context: Context
    limiter: Limiter
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(max_running: 1, restart: Restart.Transient)
    Ok(Config{context: Context.root(), limiter: Limiter.new(workers, 2)})
end

fn main()
    io.print("first: ${Limiter.take(Config.limiter)}")
    io.print("second: ${Limiter.take(Config.limiter)}")
    io.print("third: ${Limiter.take(Config.limiter)}")
    _ = Limiter.refill(Config.limiter, 2)
    io.print("after a refill: ${Limiter.take(Config.limiter)}")
end

// FILE: limiter.nomi
import
    std::actors.{Agent, CallError}
    std::tasks.Owner
end

pub opaque struct Limiter
    tokens: Agent<Int>

    pub fn new(owner: Owner, tokens: Int) -> Limiter
        Limiter{tokens: Agent.new(owner, tokens)}
    end

    // Takes a token, and answers whether there was one.
    pub fn take(limiter: Limiter) -> Result<Bool, CallError>
        Agent.get_and_update(limiter.tokens, fn tokens ->
            if tokens > 0 then
                (True, tokens - 1)
            else
                (False, 0)
            end
        end)
    end

    pub fn refill(limiter: Limiter, tokens: Int) -> Result<Unit, CallError>
        Agent.update(limiter.tokens, fn _ -> tokens)
    end
end

test "the last token is the last one taken"
    answers =
        concurrent scope
            limiter = Limiter.new(scope, 1)
            [Limiter.take(limiter), Limiter.take(limiter)]
        end

    assert answers == [Ok(True), Ok(False)]
end
```
<!-- expect
first: Ok(True)
second: Ok(True)
third: Ok(False)
after a refill: Ok(True)
ok the last token is the last one taken
test result: ok. 1 passed, 0 failed
-->

`Agent.get_and_update` runs its function on the tokens. The function returns
a pair: the answer for the caller, and the value the agent holds next.
Asking and changing are one step, so two callers never take the same token.

- `Agent.get` reads the value.
- `Agent.update` changes it, and returns once the change has run.
- `Agent.send` returns once the change is queued. It waits only while the
  inbox is full.

An agent runs any function it is sent, so whoever holds it can change the
value in any way. Here only `limiter.nomi` can: `Limiter` is opaque, and
other files have `take` and `refill`.

In `main.nomi` a supervisor owns the agent, so it lives as long as the
program. In the test a block's scope owns it, and it ends with the block.

## An agent in a block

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

## Giving up on a call

`get`, `update` and `get_and_update` are calls: they wait for the agent. To
give up after a while, wrap the call in
[`Task.within`](/concurrency/#the-first-answer-and-a-time-limit):
`Task.within(Duration.seconds(1), fn -> Limiter.take(Config.limiter))`.

A call belongs to its caller. If the caller stops waiting, because it was
canceled or a `Task.within` around it ran out, its message is withdrawn: one
still queued is never run, and one already running is stopped. The agent
keeps the value it had before that message.

## When a call fails

A call fails with a [`CallError`](/reference/actors/#enum-callerror):

- `Crashed(message)`, at once, when the function it sent traps, with the
  trap's text. The agent keeps its value and goes on. A trap on a send ends
  the agent instead, and a supervisor's restart rule decides whether it
  starts again, with the value it was started with.
- `Stopped`, when the agent has stopped, or its owner has ended.

## When to use an actor

An agent answers as soon as it has run your function. Use an `Actor` when
that doesn't fit:

- **The answer has to wait.** A pool with nothing free answers once
  something comes back.
- **The task runs by itself.** It sends itself messages on a timer, as
  [`std::jobs`](/reference/jobs/) does to look for work.
- **Nobody asks it anything.** It takes events as they come, as the
  [chat room](/http/#websockets) does.

An actor has a state, an enum of the messages it takes, and a handler that
returns the next state. This desk lends out one key, and whoever asks while
it is out waits their turn:

```nomi-run
import
    std::actors.{Actor, CallError, Reply}
    std::tasks.Task
end

enum Desk
    Borrow {reply_to: Reply<String>}
    Return String
end

struct Keys
    free:    List<String>
    waiting: List<Reply<String>>
end

fn handle(keys: Keys, message: Desk) -> Keys
    case message
        .Borrow{reply_to:} -> hand_out({..keys, waiting: [..old, reply_to]})
        .Return(key)       -> hand_out({..keys, free: [..old, key]})
    end
end

// Gives a free key, if there is one, to whoever has waited longest.
fn hand_out(keys: Keys) -> Keys
    case (keys.free, keys.waiting)
        ([key, ..free], [first, ..waiting]) ->
            Reply.send(first, key)
            {..keys, free:, waiting:}

        _ ->
            keys
    end
end

fn main()
    visits =
        concurrent scope
            desk = Actor.new(scope, Keys{free: ["the key"], waiting: []}, handle)

            Task.spawn_all(scope, ["Ada", "Ben", "Cy"], max_running: 3, fn name ->
                visit(desk, name)
            end)
            |> Task.await_all()
        end

    dbg visits
end

fn visit(desk: Actor<Desk>, name: String) -> Result<String, CallError>
    key = try Actor.call(desk, fn reply_to -> .Borrow{reply_to:})
    try Actor.cast(desk, .Return(key))
    Ok("${name} had ${key}")
end
```
<!-- expect
dbg line 46: visits = [Ok("Ada had the key"), Ok("Ben had the key"), Ok("Cy had the key")]
-->

`Return` needs no answer, so `Actor.cast` sends it and goes on. `Borrow`
does, so it carries a `Reply`: the address its answer goes to. The actor can
send the answer at once or, as here, keep the address and use it later.

`Actor.call` makes that address, so you give it a function that builds the
message around it. `fn reply_to -> .Borrow{reply_to:}` runs before anything
is sent. The call then waits until the handler passes the address to
`Reply.send`. A handler that never does leaves its caller waiting.

A call to an actor is withdrawn and fails as a call to an agent does.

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
