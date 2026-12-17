---
title: "Shared State"
description: "Keep state that several tasks share and change in an actor: one task that holds the state and runs each change in turn, behind a type of your own."
---

Tasks share values freely, because no value can change. Some things do have
to change while several tasks use them: a hit counter, a cache, a rate
limiter's tokens. Nomi has no variable you can assign twice, and app fields
are fixed once `boot` returns. So you give that state to an *actor*.

## One task holds the state

An [`Actor`](/reference/actors/) is a task that holds the state. You send it
functions, and it runs them on the state one at a time. No two changes
overlap, so you need no locks.

Here two tasks count visits on one hit counter:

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

            ada = Task.spawn(scope, fn -> visit(hits))
            ben = Task.spawn(scope, fn -> visit(hits))
            Task.await(ada)
            Task.await(ben)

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
dbg line 20: total = Ok(2)
-->

`Actor.new(scope, 0)` starts an actor that holds `0`. Like any task it has an
owner, and here that is the block. Each function you send gets the current
state:

- `Actor.update` changes the state. Its function returns `Ready(next)`.
- `Actor.get` reads it. Its function returns `Ready(answer)`.

Both wait until the actor has run the function. The answer is a `Result`,
because the actor may have stopped by then
([When a call goes wrong](#when-a-call-goes-wrong)).

The actor stops when the block ends, so read its last state inside the block.

## An actor behind a type

An actor runs any function it is sent, so whoever holds it can change the
state in any way. Put it in an opaque type, and write a function for each
thing a caller may do. This rate limiter hands out tokens until none are
left:

```nomi-run
// FILE: main.nomi
import
    std::io
    std::supervisors.{Restart, Supervisor}
    limiter.Limiter
end

struct Config
    limiter: Limiter
end

fn boot() -> Result<Config, String>
    workers = Supervisor.new(restart: Restart.Transient)
    Ok(Config{limiter: Limiter.new(workers, 2)})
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
    std::tasks.ActorOwner
end

pub opaque struct Limiter
    tokens: Actor<Int>

    pub fn new(owner: ActorOwner, tokens: Int) -> Limiter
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

Only `limiter.nomi` can touch the count. Other files have `take` and
`refill`.

`take` reads the tokens and changes them, so it uses `Actor.get_and_update`.
Its function returns `Ready` with a pair: the answer for the caller, and the
next state. Both happen in one step, so two callers never take the same
token. A `get` followed by an `update` would lose any change another task
made in between.

`Limiter.new` takes the actor's owner, an `ActorOwner`. The program and the
test pass different ones:

- `main.nomi` passes a
  [`Supervisor`](/reference/supervisors/#type-supervisor), which `boot`
  makes. It lives as long as the program, and so does the actor. A supervisor
  is to actors what a [task pool](/background-work/) is to tasks.
- The test passes a block's scope, so each test has a limiter of its own,
  which stops when the test's block ends.

## Waiting until it's ready

Sometimes there is no answer yet. Instead of `Ready`, the function returns
`Wait`, and its caller waits until the state has changed enough. This desk
lends out one key, and whoever asks while it is out waits their turn:

```nomi-run
import
    std::actors.{self, Actor}
    std::actors.Turn.{Ready, Wait}
    std::tasks.{ActorOwner, Task}
end

opaque struct Desk
    keys: Actor<List<String>>

    fn new(owner: ActorOwner, keys: List<String>) -> Desk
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

            ["Ada", "Ben", "Cy"]
            |> Task.spawn_all(fn name -> visit(desk, name), max_running: 3)
            |> Iter.to_list()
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
dbg line 39: visits = [Ok("Ada had the key"), Ok("Ben had the key"), Ok("Cy had the key")]
-->

Only the caller waits. The actor goes on with its other messages, which is
how a key can come back. After each change it runs the functions still
waiting, the oldest first, and answers those that now return `Ready`.

`Actor.get` and `Actor.update` take `Wait` too. The function can run many
times, so let it only look at the state and decide.

`give_back` uses the fourth function, `Actor.send`. It returns once the
change is queued, without waiting for it to run, so its function returns the
next state alone.

## The four functions

| Function | Its function returns | The caller |
| --- | --- | --- |
| `Actor.get` | `Ready(answer)` or `Wait` | Waits for the answer |
| `Actor.update` | `Ready(next)` or `Wait` | Waits until the change is made |
| `Actor.get_and_update` | `Ready((answer, next))` or `Wait` | Waits for the answer |
| `Actor.send` | `next` | Goes on once the change is queued |

The first three are *calls*. A call belongs to its caller: if the caller is
canceled, the call is withdrawn and never changes the state. A `send` belongs
to the actor once it is queued, and runs even if its sender is canceled. That
is why `give_back` uses it: the key always comes back.

## When a call goes wrong

### It takes too long

A call waits for the actor however long that takes. To give up after a
while, use [`timer.with_timeout`](/concurrency/#a-time-limit):

```nomi
case timer.with_timeout(Duration.seconds(1), fn -> Desk.borrow(desk))
    Ok(answer)    -> use_key(answer)
    Err(TimedOut) -> come_back_later()
end
```

When the time runs out the call is withdrawn, and the actor keeps the state
it had before the call.

### It fails

A call fails with an [`actors.Error`](/reference/actors/#enum-error):

- `Trapped(message)`, when the function it sent
  [traps](/concurrency/#it-traps). The actor keeps its state and goes on.
- `Stopped`, when the actor has stopped, or its owner has ended.

A `send` has no caller to tell, so a trap in one ends the actor. Its
supervisor reports the trap, and its
[restart rule](/background-work/#it-traps) decides whether the actor starts
again. If it does, it keeps the state it had before that change. Pass
`on_restart:` to start from something else:

```nomi
// Start the count over after a crash.
hits = Actor.new(workers, 0, on_restart: fn _ -> 0)
```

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

When a supervisor starts the actor again after a trap, the timer it had set
is dropped and `on_start:` sets a new one, so the ticks never double.

## When an actor stops

An actor stops when its owner ends: a block at the end of its body, a
supervisor at [shutdown](/background-work/#shutdown). It first runs the
changes already queued, then its `on_stop:` function with the last state:

```nomi
log = Actor.new(workers, [], on_stop: fn lines -> write_lines(lines))
```

Actors stop one at a time, the last started first. So an `on_stop:` function
can still call the actors started before its own.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

## When you don't need one

Use an actor when callers need the current state while the work goes on. Each
call costs a message and a switch between tasks, and the callers wait in one
line.

- If you only want a total at the end, have each task return its part, and
  add them up.
- If the state is a row in a database you already query, leave it there.
- If you can compute the value again cheaply, do that.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The actor runs the function of every call, `get` included, so a slow one
  holds up the other callers. Take the state with `Ready(state)` and do slow
  work on it after the call returns.
- A function an actor runs never calls that actor, which would wait for
  itself. `Actor.send_after` is how it sends itself a change.
- `Actor.send` waits only while the inbox is full.
- Callers still waiting when the actor stops get `Err(Stopped)`.
- A caller can stop after the answer came and before it read it. When the
  answer hands something out, as a pool lends a connection, pass
  `get_and_update` an `on_undelivered:` function. It gets the state and the
  answer nobody read, and returns the state with the answer put back.
- An actor can own other actors and tasks. What it starts for itself goes
  under [`Actor.as_owner(actor)`](/reference/actors/#actoras_owner) and stops
  just before it.

Reference: [`std::actors`](/reference/actors/).

</div>

[Generating Code](/generating-code/) is next. It shows how a tool writes
Nomi code from data, as sqlkit does in [Databases](/databases/).
