---
title: "Shared State"
description: "Keep state that changes while a program runs in an actor, which holds the state and runs each change in turn, behind a type of your own."
---

Values in Nomi never change. You can't assign to a variable twice, and the
fields of your app struct are fixed once `boot` returns.

But some things have to change while a program runs. A hit counter goes up.
A cache fills. A rate limiter runs out of tokens. For state like that, you
use an *actor*.

## One task holds the state

An [`Actor`](/reference/actors/) is a task that holds one value, its *state*.
Nothing else can touch that value. To read or change it, you send the actor a
function, and the actor runs your function on the state.

The actor runs these functions one at a time. Two changes can never happen at
the same moment, so you need no locks.

This program counts visits:

```nomi-run
import
    std::actors.Actor
    std::tasks.TaskScope
end

struct App
    hits: Actor<Int>
end

fn boot(scope: TaskScope) -> Result<App, String>
    Ok(App{hits: Actor.new(scope, 0)})
end

fn main()
    visit()
    visit()
    dbg Actor.get(App.hits, fn n -> n)
end

// Adds one to the count.
fn visit() -> Unit
    _ = Actor.update(App.hits, fn n -> n + 1)
end
```
<!-- expect
dbg line 17: Actor.get(App.hits, fn n -> n) = Ok(2)
-->

`Actor.new(scope, 0)` starts an actor whose state is `0`.

Like every task, an actor runs in a scope. Here it is the program's
[`TaskScope`](/reference/tasks/#type-taskscope), the one that holds
[background tasks](/background-work/): `boot` receives it, and it lasts as
long as the program.

`boot` stores the actor in `App`, so any function can reach it as
`App.hits`.

The program uses two functions on the actor:

- `Actor.update` changes the state. You give it a function that takes the
  current state and returns the new state. In `visit`, that is
  `fn n -> n + 1`.
- `Actor.get` reads the state. You give it a function that takes the current
  state and returns whatever you want back. In `main`, that is `fn n -> n`,
  which returns the count itself.

Both wait until the actor has run your function. Both return a `Result`,
which is why the output is `Ok(2)`. The `Err` case is for an actor that has
stopped ([When a call goes wrong](#when-a-call-goes-wrong)).

## An actor behind a type

In the program above, any code that can see `App.hits` can set the count
to anything. That is fine in one small file. In a larger program, hide the
actor inside an opaque type, and give that type a function for each thing
callers are allowed to do.

This rate limiter starts with two tokens. Each `take` uses one, and `refill`
puts them back:

```nomi-run
// FILE: main.nomi
import
    std::io
    std::tasks.TaskScope
    limiter.Limiter
end

struct App
    limiter: Limiter
end

fn boot(scope: TaskScope) -> Result<App, String>
    Ok(App{limiter: Limiter.new(scope, 2)})
end

fn main()
    io.print("first: ${Limiter.take(App.limiter)}")
    io.print("second: ${Limiter.take(App.limiter)}")
    io.print("third: ${Limiter.take(App.limiter)}")
    _ = Limiter.refill(App.limiter, 2)
    io.print("after a refill: ${Limiter.take(App.limiter)}")
end

// FILE: limiter.nomi
import
    std::actors.{self, Actor}
    std::tasks.TaskScope
end

pub opaque struct Limiter
    tokens: Actor<Int>

    pub fn new(scope: TaskScope, tokens: Int) -> Limiter
        Limiter{tokens: Actor.new(scope, tokens)}
    end

    // Takes a token, and says whether there was one.
    pub fn take(limiter: Limiter) -> Result<Bool, actors.Error>
        Actor.get_and_update(limiter.tokens, fn tokens ->
            if tokens > 0 then
                {reply: True, new_state: tokens - 1}
            else
                {reply: False, new_state: 0}
            end
        end)
    end

    pub fn refill(limiter: Limiter, tokens: Int) -> Result<Unit, actors.Error>
        Actor.update(limiter.tokens, fn _ -> tokens)
    end
end

test "a second caller finds no token left"
    taken =
        concurrent scope
            limiter = Limiter.new(scope, 1)
            [Limiter.take(limiter), Limiter.take(limiter)]
        end

    assert taken == [Ok(True), Ok(False)]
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

`Limiter` is opaque, so only `limiter.nomi` can see the actor inside it.
`main.nomi` can call `take` and `refill`, and nothing else.

`take` has to do two things: find out whether a token is left, and remove
one. It uses `Actor.get_and_update`, which does both in one step. Its
function returns two things by name: `reply` is what the caller gets back,
and `new_state` is what the actor holds from then on. Together they are a
`Change`, a struct from `std::actors`, which you write without its name.

Doing it in one step matters. Suppose `take` called `Actor.get` and then
`Actor.update`. Two callers could both read "one token left" before either
removed it, and both would get a token.

`Limiter.new` takes the actor's scope as a parameter, of type `TaskScope`.
That lets each caller choose the scope:

- `main.nomi` passes the program's scope, so the limiter lasts as long as the
  program.
- The test passes the `scope` of a `concurrent` block. Each test gets a fresh
  limiter, and it stops when the block ends.

## Waiting until it's ready

Sometimes the actor can't reply yet. Think of a front desk with one key. If
someone has the key, the next person has to wait for it to come back.

`Actor.wait` is for this. Its function looks at the state and returns one of
two things:

- `Ready({reply: ..., new_state: ...})`, when it can reply. The two fields
  are the ones `Actor.get_and_update` returns.
- `Wait`, when it can't yet. The caller waits, and the actor runs the
  function again each time the state changes.

```nomi-run
import
    std::actors.{self, Actor}
    std::actors.Turn.{Ready, Wait}
    std::tasks.{Task, TaskScope}
end

opaque struct Desk
    keys: Actor<List<String>>

    fn new(scope: TaskScope, keys: List<String>) -> Desk
        Desk{keys: Actor.new(scope, keys)}
    end

    // Waits for a free key.
    fn borrow(desk: Desk) -> Result<String, actors.Error>
        Actor.wait(desk.keys, fn keys ->
            case keys
                [key, ..rest] -> Ready({reply: key, new_state: rest})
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
            |> Task.map(fn name -> visit(desk, name), max_running: 3)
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

Ada, Ben and Cy all ask for the key at the same time. One of them gets it.
For the other two, `borrow`'s function sees an empty list and returns `Wait`.
When the key is given back, the actor runs the waiting functions again,
oldest first. One of them now sees a key and returns `Ready`.

While a caller waits, the actor is not stuck. It keeps running other calls
and changes. That is how `give_back` gets through.

Your function may be run several times before it returns `Ready`. So it
should only look at the state and decide. It shouldn't print or do other
work.

`Ready` always takes both fields. To wait and only read, give the state back
unchanged as `new_state`.

`give_back` uses one more function, `Actor.send`. `send` doesn't wait for the
actor to make the change. It puts the change in the actor's queue and
returns.

## The five functions

Those are all five ways to use an actor:

| Function | What your function returns | The caller waits |
| --- | --- | --- |
| `Actor.get` | The reply | For the reply |
| `Actor.update` | The new state | Until the change is made |
| `Actor.get_and_update` | `{reply: ..., new_state: ...}` | For the reply |
| `Actor.wait` | `Ready({reply: ..., new_state: ...})` or `Wait` | Until the function returns `Ready` |
| `Actor.send` | The new state | Not at all |

The first four are named *calls*, because the caller waits.

There is one more difference between a call and a `send`. If the caller of a
call is canceled while it waits, the call is dropped, and the state does not
change. A `send` that has been queued always runs, even if the task that sent
it is canceled.

That is why `give_back` uses `send`. If `visit` were canceled just after it
gave the key back, the key would still be returned.

## An actor for each device

Some programs have thousands of things that each have their own state: the
devices in a building, the rooms of a chat server, the games in progress. You
can give each one its own actor.

This program keeps an actor for every device. Devices can be added, changed
and removed while it runs:

```nomi-run
import
    std::actors.Actor
    std::tasks.TaskScope
end

struct Device
    name:     String
    readings: Int = 0
end

struct App
    background: TaskScope
    devices:    Actor<Map<String, Actor<Device>>>
end

fn boot(scope: TaskScope) -> Result<App, String>
    Ok(App{background: scope, devices: Actor.new(scope, {})})
end

fn main()
    // A real program would read these from its database.
    add("lamp", Device{name: "Hall lamp"})
    add("door", Device{name: "Front door"})

    update("door", fn d -> {..d, readings: old + 1})
    update("door", fn d -> {..d, name: "Back door"})
    dbg read("door")

    remove("lamp")
    dbg read("lamp")
end

fn add(id: String, device: Device) -> Unit
    actor = Actor.new(App.background, device)
    _ = Actor.update(App.devices, fn all -> Map.put(all, id, actor))
end

fn find(id: String) -> Option<Actor<Device>>
    case Actor.get(App.devices, fn all -> Map.get(all, id))
        Ok(found) -> found
        Err(_)    -> None
    end
end

fn read(id: String) -> Option<Device>
    case find(id)
        Some(actor) -> Result.to_option(Actor.get(actor, fn d -> d))
        None        -> None
    end
end

fn update(id: String, change: (Device) -> Device) -> Unit
    case find(id)
        Some(actor) ->
            _ = Actor.update(actor, change)
            Unit

        None ->
            Unit
    end
end

fn remove(id: String) -> Unit
    removed = Actor.get_and_update(App.devices, fn all ->
        {reply: Map.get(all, id), new_state: Map.remove(all, id)}
    end)

    case removed
        Ok(Some(actor)) -> Actor.stop(actor)
        _               -> Unit
    end
end
```
<!-- expect
dbg line 27: read("door") = Some(Device{name: "Back door", readings: 1})
dbg line 30: read("lamp") = None
-->

There are two kinds of actor here:

- Each device has an actor that holds its `Device`.
- One more actor, `App.devices`, holds a map from each device's id to its
  actor. The set of devices changes while the program runs, so the map is
  state too, and it needs an actor of its own.

`read` and `update` start with `find`, which asks the map for one device's
actor. After that they talk to that device alone. Two devices never wait for
each other.

- `add` starts an actor for the device and puts it in the map. The scope
  is kept in `App.background` so `add` can use it.
- `update` changes one device's state.
- `remove` takes the device out of the map and gets its actor back, in one
  `Actor.get_and_update`. Then it calls `Actor.stop`, which stops that one
  actor.

Starting an actor is cheap. The same program with five thousand devices
starts them all in about a quarter of a second.

## When a call goes wrong

### It takes too long

A call waits as long as it has to. If `borrow` is called and the key never
comes back, it waits forever. To give up after some time, wrap the call in
[`timer.with_timeout`](/concurrency/#a-time-limit):

```nomi
case timer.with_timeout(Duration.seconds(1), fn -> Desk.borrow(desk))
    Ok(Ok(key))   -> use_key(key)
    Ok(Err(_))    -> desk_closed()
    Err(TimedOut) -> come_back_later()
end
```

There are two `Result`s here. The outer one is from `timer.with_timeout`,
and the inner one is `borrow`'s own.

When the time runs out, the call is dropped. The actor's state is as it was
before the call.

### It fails

A call returns a `Result`. Its error type is
[`actors.Error`](/reference/actors/#enum-error), which has two cases:

- `Trapped(message)`: the function you sent
  [trapped](/concurrency/#it-traps). The actor is unharmed. It keeps the
  state it had and carries on.
- `Stopped`: the actor is no longer running.

This change has a bug, and traps:

```nomi-run
import
    std::actors.Actor
    std::tasks.TaskScope
end

struct App
    hits: Actor<Int>
end

fn boot(scope: TaskScope) -> Result<App, String>
    Ok(App{hits: Actor.new(scope, 5)})
end

fn main()
    dbg Actor.update(App.hits, broken)
    dbg Actor.get(App.hits, fn n -> n)
end

// A change with a bug in it: there are no readings.
fn broken(n: Int) -> Int
    n + must List.first(readings())
end

fn readings() -> List<Int>
    []
end
```
<!-- expect
dbg line 15: Actor.update(App.hits, broken) = Err(Trapped("line 21: `List.first(readings())` found nothing"))
dbg line 16: Actor.get(App.hits, fn n -> n) = Ok(5)
-->

The call returns `Err(Trapped(...))` with the trap's message. The count is
still 5.

A `send` is different, because nobody is waiting to be told. If the function
in a `send` traps, the program prints a report. The actor keeps the state it
had and carries on here too.

## Working on a timer

An actor can also change its own state on a schedule. Two things make that
possible:

- `Actor.send_after` is a `send` with a delay.
- `on_start:` is a function the actor runs when it starts.

This ticker adds one to its count every second. `on_start:` schedules the
first tick, and each tick schedules the next:

```nomi-run
import
    std::actors.Actor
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
                Actor.get(ticker, fn ticks -> ticks)
            end

        assert ticks == Ok(3)
    end
end
```
<!-- expect
ok a ticker / it ticks once a second
test result: ok. 1 passed, 0 failed
-->

The test sleeps for 3.5 seconds and finds three ticks. It runs under a
[virtual clock](/testing/#virtual-time), so those seconds take no real time.

## When an actor stops

An actor stops when its scope ends. For a `concurrent` block, that is the
end of the block. For the program's scope, it is when the program
[shuts down](/background-work/#shutdown).

Before it stops, the actor finishes the changes already in its queue. Then it
runs its `on_stop:` function, if you gave it one, with the final state. This
log writes its lines out before it stops:

```nomi
log = Actor.new(scope, [], on_stop: fn lines -> write_lines(lines))
```

When several actors stop, they stop one at a time, in the reverse of the
order they started. So an actor's `on_stop:` function can still use any
actor that was started before it.

Spec: [Flushing and shutdown](/spec/concurrency/#flushing-and-shutdown).

## When you don't need one

An actor is the right tool when other code needs the up-to-date state while
the program is running. It has a cost: every caller waits in one line, and
each call passes a message between tasks.

Often something simpler will do:

- If you only need a total at the end, have each task return its number, and
  add the numbers up.
- If the state is already a row in your database, read and write the row.
- If the value is cheap to work out again, work it out each time.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The actor runs your function itself, even for `get`. A slow function makes
  every other caller wait. Return the state itself, and do the slow work
  after the call returns.
- A function running inside an actor must not call that same actor. It would
  wait for itself forever. Use `Actor.send_after` to send the actor a change
  from inside.
- `Actor.send` normally returns right away. It waits only if the actor's
  queue is full.
- If an actor stops while callers are waiting, they get `Err(Stopped)`.
- A caller can be canceled after the actor replied but before the caller
  read the reply. That matters when the reply hands something out, such as
  a connection from a pool. Pass `get_and_update` an `on_undelivered:`
  function, which receives the state and the unread reply, and returns the
  state with the reply put back.
- An actor can have tasks and other actors of its own. Start them on
  [`Actor.as_scope(actor)`](/reference/actors/#actoras_scope),
  and they stop just before the actor does.

Reference: [`std::actors`](/reference/actors/).

</div>

[Generating Code](/generating-code/) is next. It shows how a tool writes
Nomi code from data, as sqlkit does in [Databases](/databases/).
