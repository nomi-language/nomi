---
title: "Shared State"
description: "Keep state that several tasks share and change in an actor: one task that holds the state and runs each change in turn, behind a type of your own."
---

This page builds on tasks ([Concurrency](/concurrency/)) and supervisors
([Background Work](/background-work/)).

## One task holds the state

Nomi has no variable you can change, and app fields can't change once
`boot` returns. When several callers share something that changes, such as
a hit counter, a cache or a rate limiter's tokens, give it to one task and
send the task messages. It handles one at a time, so no two changes overlap
and no locks are needed.

That task is an `Actor`, from [`std::actors`](/reference/actors/). It holds
the state, and the messages it takes are functions to run on it.

Here a hundred visits share one hit counter:

```nomi-run
import
    std::actors.Actor
    std::actors.Turn.Ready
    std::tasks.Task
end

fn main()
    total =
        concurrent scope
            hits = Actor.new(scope, 0)

            _ =
                Task.spawn_all(scope, 1..=100, max_running: 8, fn _ -> visit(hits))
                |> Task.await_all()

            Actor.get(hits, fn n -> Ready(n))
        end

    dbg total
end

// Adds one to the count.
fn visit(hits: Actor<Int>) -> Unit
    _ = Actor.update(hits, fn n -> Ready(n + 1))
end
```
<!-- expect
dbg line 19: total = Ok(100)
-->

`Actor.new(scope, 0)` starts an actor that holds `0`, owned by the block as
its tasks are. Each function you send gets the current state:

- `Actor.update` changes the state. Its function returns `Ready(next)`.
- `Actor.get` reads it. Its function returns `Ready(answer)`.

`Ready` says the actor can answer now; [`Wait`](#waiting-until-its-ready) says
not yet. The answer is a `Result`, because an actor can have stopped
([When a call fails](#when-a-call-fails)).

When the block's body ends, the block lets the actor finish the changes
already queued, then stops it, so read its last state inside the block.

Use an actor when callers need the current state while the work goes on. If
you only want a total at the end, have each task return its part and add them
up, which costs no messages.

## An actor behind a type

An actor runs any function it is sent, so whoever holds it can change the
state in any way. When more than one file uses it, put it in an opaque type,
and write a function for each thing a caller can do. This rate limiter hands
out tokens until none are left:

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
    std::actors.{self, Actor}
    std::actors.Turn.Ready
    std::tasks.Owner
end

pub opaque struct Limiter
    tokens: Actor<Int>

    pub fn new(owner: Owner, tokens: Int) -> Limiter
        Limiter{tokens: Actor.new(owner, tokens)}
    end

    // Takes a token, and answers whether there was one.
    pub fn take(limiter: Limiter) -> Result<Bool, actors.Error>
        Actor.get_and_update(limiter.tokens, fn tokens ->
            if tokens > 0 then
                Ready((True, tokens - 1))
            else
                Ready((False, 0))
            end
        end)
    end

    pub fn refill(limiter: Limiter, tokens: Int) -> Result<Unit, actors.Error>
        Actor.update(limiter.tokens, fn _ -> Ready(tokens))
    end
end

test "a second caller finds no token left"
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
ok a second caller finds no token left
test result: ok. 1 passed, 0 failed
-->

`take` has to read the tokens and change them, so it uses
`Actor.get_and_update`. Its function returns `Ready` with a pair: the answer
for the caller, and the state the actor holds next. Both happen in one step,
so two callers never take the same token. Reading with `get` and then writing
with `update` would lose any change another task made in between.

Only `limiter.nomi` can touch the count: `Limiter` is opaque, and other files
have `take` and `refill`.

In `main.nomi` a supervisor owns the actor, so it lives as long as the
program. In the test a block's scope owns it, and it ends with the block.

## Waiting until it's ready

Sometimes there is no answer yet: a pool has nothing free until something
comes back. The function then returns `Wait`, and its caller waits. This desk
lends out one key, and whoever asks while it is out waits their turn:

```nomi-run
import
    std::actors.{self, Actor}
    std::actors.Turn.{Ready, Wait}
    std::tasks.{Owner, Task}
end

opaque struct Desk
    keys: Actor<List<String>>

    fn new(owner: Owner, keys: List<String>) -> Desk
        Desk{keys: Actor.new(owner, keys)}
    end

    // Waits for a free key.
    fn borrow(desk: Desk) -> Result<String, actors.Error>
        Actor.get_and_update(desk.keys, fn keys ->
            case keys
                [key, ..rest] -> Ready((key, rest))
                []            -> Wait
            end
        end)
    end

    fn give_back(desk: Desk, key: String) -> Result<Unit, actors.Error>
        Actor.send(desk.keys, fn keys -> [..keys, key])
    end
end

fn main()
    visits =
        concurrent scope
            desk = Desk.new(scope, ["the key"])

            Task.spawn_all(scope, ["Ada", "Ben", "Cy"], max_running: 3, fn name ->
                visit(desk, name)
            end)
            |> Task.await_all()
        end

    dbg visits
end

fn visit(desk: Desk, name: String) -> Result<String, actors.Error>
    key = try Desk.borrow(desk)
    try Desk.give_back(desk, key)
    Ok("${name} had ${key}")
end
```
<!-- expect
dbg line 40: visits = [Ok("Ada had the key"), Ok("Ben had the key"), Ok("Cy had the key")]
-->

Only the caller waits. The actor goes on with its other messages, which is
how a key can come back. After each change it runs the functions still
waiting, the oldest first, and answers those that now return `Ready`.

`give_back` uses `Actor.send`, which returns once the change is queued and
does not wait for it to run. Its function returns the next state alone, since
nobody waits for an answer. A queued `send` still runs if its caller is
canceled. An `update` would be withdrawn, and
the key lost.

`Actor.get` and `Actor.update` take `Wait` too. A `get` that waits for a
total to reach 100 is
`Actor.get(total, fn n -> if n >= 100 then Ready(n) else Wait)`.

The function can run many times, so let it only look at the state and
decide. A caller whose function never returns `Ready` waits for good, unless
it [gives up](#giving-up-on-a-call).

## Working on a timer

An actor can also send itself changes. `on_start:` runs each time the actor
starts, and `Actor.send_after` sends a change once a delay has passed. This
ticker counts once a second, and the test's
[virtual clock](/testing/#virtual-time) makes the wait take no time:

```nomi-run
import
    std::actors.Actor
    std::actors.Turn.Ready
    std::duration.Duration
    std::testing.Clock
    std::timer
end

fn tick_later(ticker: Actor<Int>) -> Unit
    Actor.send_after(ticker, Duration.seconds(1), fn ticks -> tick(ticker, ticks))
end

// Counts one tick, and sets the timer for the next.
fn tick(ticker: Actor<Int>, ticks: Int) -> Int
    tick_later(ticker)
    ticks + 1
end

group "a ticker"
    clock Clock.Virtual

    test "it ticks once a second"
        ticks =
            concurrent scope
                ticker = Actor.new(scope, 0, on_start: tick_later)
                timer.sleep(Duration.milliseconds(3500))
                Actor.get(ticker, fn ticks -> Ready(ticks))
            end

        assert ticks == Ok(3)
    end
end
```
<!-- expect
ok a ticker / it ticks once a second
test result: ok. 1 passed, 0 failed
-->

When a supervisor starts a crashed actor again, the timer it had set is
dropped and `on_start:` sets a new one. The count goes on from where it was
([When a call fails](#when-a-call-fails)).

## Giving up on a call

Every function that returns an answer is a call: it waits for the actor. To
give up after a while, wrap the call in
[`Task.within`](/concurrency/#the-first-answer-and-a-time-limit):
`Task.within(Duration.seconds(1), fn -> Limiter.take(Config.limiter))`.

A call belongs to its caller. If the caller stops waiting, because it was
canceled or a `Task.within` around it ran out, its message is withdrawn: one
still queued is never run, and one already running is stopped. The actor
keeps the state it had before that message.

## When a call fails

A call fails with an [`actors.Error`](/reference/actors/#enum-error):

- `Trapped(message)`, at once, when the function it sent
  [traps](/concurrency/#errors-cancel-siblings), with the trap's text. The
  actor keeps its state and goes on.
- `Stopped`, when the actor has stopped, or its owner has ended.

A `send` has no caller to tell, so a trap in one ends the actor. Its
supervisor reports the trap, and its
[restart rule](/background-work/#restarting-work-that-breaks) decides whether
the actor starts again. If it does, it keeps the state it had before that
change. Pass `on_restart:` to start from something else:

```nomi
// Start again from an empty cache, in case an entry caused the trap.
cache = Actor.new(workers, {}, on_restart: fn _ -> {})
```

## What a call costs

Each call costs a message to the actor's inbox, a slot for its answer, and
switches between tasks. If the state is mostly read, ask whether it
needs to live in the program and change at all. A value you can compute
again, or a row in a database you already query, needs none of this.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- An `on_stop:` function given to `Actor.new` runs once with the last state
  when the actor ends, after its queued messages, to release what the state
  holds.
- Actors close one at a time, the last started first, so an `on_stop:`
  function can call the actors started before its own.
- What an actor starts for itself later, as a pool opens its connections,
  goes under [`Actor.as_owner(actor)`](/reference/actors/#actoras_owner) and
  closes just before that actor.
- `Actor.send` waits only while the inbox is full.
- A change never calls its own actor: the actor would wait for itself.
  `Actor.send_after` is how it sends itself a message.
- Callers still waiting when the actor stops, or when a trap on a send ends
  it, get `Err(Stopped)`.
- The actor runs the function of every call, `get` included, so a slow one
  holds up the other callers. Take the state with `Ready(state)` and do slow
  work on it after the call returns.
- A caller can stop after the answer came and before it read it. When the
  answer hands something out, as a pool lends a connection, pass
  `get_and_update` an `on_undelivered:` function, which gets the state and the
  answer nobody read, and returns the state with it put back.
- To keep a list of everything that can happen to the state, write an enum
  and one function that takes it, and send
  `fn ledger -> changed(ledger, .Deposit(50))`. The enum can be logged, and
  the function tested with no task running.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).
Reference: [`std::actors`](/reference/actors/).

</div>

[Generating Code](/generating-code/) is next. It shows how a tool writes
Nomi code from data, as sqlkit does in [Databases](/databases/).
