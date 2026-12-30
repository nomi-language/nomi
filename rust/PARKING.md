# What a parked task costs

A task that waits for a time, another task, an actor's message or a stream's
value costs the Rust engine no thread and no CPU. At 10,000 tasks and more the
process takes 11% to 37% of the memory it takes on the Go engine.

A task that waits for a socket is not parked. A worker sleeps 200 µs, looks at
the socket and queues the task again, so idle connections use CPU, slow every
other task down, and get slower with each one that is added.

Recommendation: park socket waits, with tokio as the poller and nothing more of
tokio. The scheduler and the host operations stay as they are.

## Measured

Taken on 2026-12-29, macOS 26, 12 cores, 32 GB, with release builds and
executables that each engine's `nomi build` wrote. Other work ran on the machine, with a load
average of 3 to 20, so a time is good to about a factor of two. Each row is one
run. `nomi-vm/tests/parking/parking.nomi` is the program and `measure.py` beside
it runs it.

- Peak is the process's peak resident memory. A program that only sleeps has
  21 MB on both engines.
- Idle CPU is over five seconds in which everything waits.
- Start is how long it took to start all of the tasks. Late is how long after the
  wait was over the program ended.
- Threads are those of the process while everything waits: 15 or 16 on Rust and
  17 to 19 on Go, at every count and for every kind.

### Waits inside the program

| Wait | Count | Peak, Go | Peak, Rust | Start, Go | Start, Rust | Late, Go | Late, Rust |
|---|---|---|---|---|---|---|---|
| `timer.sleep` | 1,000 | 48 MB | 25 MB | 10 ms | 0 ms | 3 ms | 9 ms |
| | 10,000 | 263 MB | 48 MB | 87 ms | 21 ms | 16 ms | 31 ms |
| | 100,000 | 2,170 MB | 275 MB | 1.1 s | 0.4 s | 0.1 s | 0.04 s |
| `Task.await` | 1,000 | 48 MB | 25 MB | 9 ms | 0 ms | 12 ms | 9 ms |
| | 10,000 | 266 MB | 47 MB | 84 ms | 21 ms | 0.1 s | 0.04 s |
| | 100,000 | 2,339 MB | 264 MB | 1.9 s | 0.3 s | 1.4 s | 0.3 s |
| Idle actor | 1,000 | 64 MB | 31 MB | 36 ms | 11 ms | 67 ms | 13 ms |
| | 10,000 | 409 MB | 106 MB | 0.3 s | 0.1 s | 0.6 s | 0.3 s |
| | 100,000 | 3,384 MB | 850 MB | 4.1 s | 1.0 s | 86 s | 13 s |
| `Stream.next` | 1,000 | 240 MB | 49 MB | 56 ms | 0 ms | 7 ms | 45 ms |
| | 10,000 | 2,048 MB | 285 MB | 0.1 s | 0.2 s | 1.0 s | 0.2 s |
| | 100,000 | 7,211 MB | 2,649 MB | 4.5 s | 2.4 s | 11 s | 1.4 s |

Idle CPU is 0.00 s in every row but Go's 100,000 streams, which used 11 s and
had not settled in the ten seconds it was given. A stream is two tasks, its
reader and its producer. The awaits are all of one task that sleeps. The time at
the end of 100,000 actors is their scope closing them one after another, with a
walk over all that are left for each (`close_next`, `nomi-vm/src/served.rs`, and
`closeNext`, `rt/served.go`).

### Idle connections

`echo` is a `net.serve` whose handlers each wait in `Reader.read_line`. `http` is
`http.serve` with kept-alive HTTP/1.1 connections that have had one answer each.
The client is `measure.py`, another process. The probe is a request on one
connection while the others are idle.

| Server | Count | Peak, Go | Peak, Rust | Idle CPU in 5 s, Go | Rust | Probe median, Go | Rust | Probe longest, Go | Rust |
|---|---|---|---|---|---|---|---|---|---|
| echo | 1,000 | 93 MB | 28 MB | 0.0 s | 2.8 s | 0.07 ms | 22 ms | 0.3 ms | 22 ms |
| echo | 10,000 | 610 MB | 66 MB | 0.0 s | 2.8 s | 0.13 ms | 217 ms | 0.3 ms | 218 ms |
| http | 1,000 | 204 MB | 26 MB | 0.0 s | 3.6 s | 0.17 ms | 35 ms | 0.8 ms | 825 ms |
| http | 10,000 | 728 MB | 48 MB | 0.0 s | 4.8 s | 0.16 ms | 23 ms | 0.9 ms | 2,295 ms |

Before it went idle, each connection asked once, all at the same time. The
10,000 HTTP answers took Go 0.3 s and Rust 59 s. All of them came. Opening the
10,000 echo connections took Go 0.6 s and Rust 8.5 s.

With both ends in one program (`net`), 1,000 connections took Go 0.08 s to dial
one after another and Rust 11 s. At 10,000 Go took 1.0 s and Rust had not
finished after 240 s, so there is no Rust row for that. What else the program
did beside 1,000 idle connections:

| Beside 1,000 idle connections | Go | Rust |
|---|---|---|
| A computation, alone and then beside them | 0.17 s, 0.17 s | 0.35 s, 35 s |
| How late `timer.sleep` of 10 ms wakes, alone and then beside them | 0.5 ms, 0.9 ms | 2.2 ms, 27 ms |

### Requests in flight

1,000 requests at once on open connections, each handler asleep for 200 ms, two
runs each. All were answered. Go took 233 and 237 ms, Rust 690 and 724 ms.

### Not measured

- 100,000 connections: the system has 16,384 ports for clients on one address,
  and a process may have 122,880 files. The file limit in the runs was 65,536.
- TLS, HTTP/2, WebSockets, Unix sockets and datagrams. They wait by the same
  function.
- Many dials that do not answer. By the code each has a thread.
- Linux and Windows.

## Where each wait is

### Rust

The scheduler runs one worker for each core and keeps one more idle
(`Threads::wants_another`, `nomi-vm/src/threads.rs`). Here that is 13, and with
the main thread and the one that hears signals it is the 15 counted. Another
starts when a worker goes away into the operating system (`World::away`,
`nomi-vm/src/world.rs`).

| Wait | What happens |
|---|---|
| `timer.sleep` | Parked. `sleep` (`nomi-vm/src/concurrency.rs`) asks for a `Wait` with a time, and `Scheduler::park` (`schedule.rs`) holds the run in `parked` and `timers`. One idle worker waits for the next time (`World::rest`). |
| `Task.await` | Parked on the task's `ended` (`Event`, `task.rs`). |
| Idle actor, `Stream.next` | Parked in the queue's `takes` (`Queue::list`, `queue.rs`). |
| A read, a write or an accept of a socket | Holds a worker for 200 µs at a time. `Reading::next` (`nomi-host/src/streams.rs`), `Accepts::go` (`sockets.rs`) and the others get `WouldBlock` and answer `later()` (`ask.rs`), which calls `thread::sleep` and then asks for a wait of no time. |
| `http.serve` | One task holds one worker nearly all the time. `Next::go` calls `Server::look` (`server.rs`), which reads every connection, and then `later()`. A handler that waits is parked as any task is. |
| A dial or a lookup of a name | A thread of its own for each (`Away::start`, `ask.rs`), and the task looks for its end with `later()`. |
| A child process's output and input | A thread for each pipe (`Flow`, `Pipe`, `processes.rs`), and `later()`. |
| A WebSocket that pings | A thread for each (`ping_every`, `websocket.rs`), beside `later()` for its reads. |
| Standard input, a WebAssembly module that runs | A worker, counted as away, so another takes its place. |

`later()` has 24 callers in 12 files.

Three things follow, and the measurements agree with each:

- With N tasks waiting on sockets, each has its turn after N/12 sleeps of about
  260 µs: 22 ms at 1,000 and 217 ms at 10,000. All other tasks take their turns
  in the same queue, which is why the computation took 100 times as long.
- `Server::look` makes a `read` call for each connection, into 16 KB that it
  clears first, and holds the server's lock meanwhile. With 1,000 connections it
  sleeps for a quarter of the time or less. A profile of a client that asks
  again and again shows the task that answers waiting for that lock in `finish`
  for most of the time. That is the likely cause of the 59 s and of the probes
  that took seconds.
- A dial that is over is seen only when its task has its turn.

### Go

Each task is a goroutine, and none of the waits measured here holds a thread. A sleep is a
timer (`SleepCtx`, `rt/opaque.go`). An await and a queue wait on a channel
(`parker.sleep`, `rt/wait.go`; `queue.take`, `rt/queue.go`). A socket's read,
accept and dial wait on the runtime's poller (`internal/stdhttp/netconn.go`), and
`net/http` has a goroutine for each connection, which hands its requests to
`Next` (`internal/stdhttp/server.go`). The memory is the goroutines' stacks.

## What to do

| | Leave as it is | Park on `mio` | Move the host layer to `tokio` |
|---|---|---|---|
| Idle connections | From about one for each core, each slows the program | As cheap as a sleep | As cheap as a sleep |
| Lines changed, roughly | 0 | 1,100 to 1,300 | 900 to 1,100 as the poller only; most of 11,000 as async functions |
| Files | 0 | About 22 | About 21 as the poller only |
| Crates | None | `mio` | `tokio`'s `net` and `rt`, which bring `mio` |

The line counts are estimates from reading the code. The 11,000 lines are those
of the 15 files that hold a connection or call `later()`.

Take the third, as the poller only. The design is the same with `mio` or `tokio`:
a wait gives the operation a `std::task::Waker` that ends it, and whatever the
operation waits for keeps the waker. `tokio` has what would have to be written
over `mio`: a record of what each socket is ready for, who waits for it, and
Windows. That is about 200 lines in which a mistake is a wake that is lost. `h2`
already takes a waker, and `tokio` is already in the workspace for its traits.

Async functions through the host layer would change ten times as much and park
nothing more. The scheduler has to stay ours for the virtual clock, the debugger,
the deadlock report and cancellation.

What it touches:

- **`nomi-host/src/ask.rs`, `nomi-vm/src/asking.rs`, `native.rs`, `schedule.rs`,
  about 200 lines.** `later()` goes. A new `Wants` says that a waker ends the
  wait, or a time does, and `Context` hands out the waker. `Away` wakes it when
  its thread is done.
- **`connection.rs`, `sockets.rs` and `sockets/`, about 250.** `Wire` and `Door`
  register with the poller, which is one thread. The pipes in memory keep the
  waker of the other end.
- **`server.rs`, about 250.** A connection's waker puts it on a list, `look` goes
  on with those alone, and the times that connections wait for become one ordered
  map. This is the largest piece.
- **`http2.rs` and `http2/`, `tls/session.rs`, `websocket.rs`, `client.rs`,
  `pool.rs`, `handshake.rs`, `inbox.rs`, `streams.rs`, `writers.rs`,
  `processes.rs`, about 300.** Each caller of `later()` says what it waits for.
  Pings become a time that the scheduler has.

Two things to hold on to:

- A virtual clock must stand still while a task waits for a socket, as Go's does.
  Today the task is never parked, so it does. `Scheduler::due` and
  `may_end_from_outside` have to know of such a wait.
- Tokio's `net` does not build for `wasm32-unknown-unknown`, so it goes where
  `socket2` is in `nomi-host/Cargo.toml`, and `sockets/none.rs` stays.

Making `later()` a wait of 200 µs in place of a sleep would free the workers, and
is no way out: 10,000 connections would be looked at 50 million times a second.
