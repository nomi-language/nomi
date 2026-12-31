# What a parked task costs

A task that waits for a time, another task, an actor's message or a stream's
value costs the Rust engine no thread and no CPU. At 10,000 tasks and more the
process takes 11% to 37% of the memory it takes on the Go engine.

A task that waits for a socket is parked as well, whatever is built on it: a
read, a write or an accept, a TLS handshake or record, a connection of
`http.serve`, the HTTP client, HTTP/2 and a WebSocket. tokio is the poller, and
nothing more of tokio is used but the timer that a WebSocket's pings have. 10,000
idle connections of any kind use no CPU and slow nothing down.

A task that waits for a child process is not parked. A worker sleeps 200 µs, looks
and queues the task again. "What is left" says what parks it.

## Measured

Taken on 2026-12-29, and the rows marked "parked" on 2026-12-30, macOS 26, 12
cores, 32 GB, with release builds and executables that each engine's `nomi build`
wrote. Other work ran on the machine, with a load average of 3 to 20, and of 26
to 61 for the rows marked "parked", so a time is good to about a factor of two.
Each row is one run. `nomi-vm/tests/parking/parking.nomi` is the program and
`measure.py` beside it runs it.

- Peak is the process's peak resident memory. A program that only sleeps has
  21 MB on both engines.
- Idle CPU is over five seconds in which everything waits.
- Start is how long it took to start all of the tasks. Late is how long after the
  wait was over the program ended.
- Threads are those of the process while everything waits: 7 to 16 on Rust and
  17 to 38 on Go, at every count and for every kind. One of them is the poller
  once there is a socket.
- "Before" is an engine that looks at each socket again and again, and "parked"
  one that parks what waits for it. The `http`, `tls` and `websocket` rows marked
  "parked" were taken with every kind of socket wait parked, at a load average of
  7 to 17.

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

The Rust rows of 1,000 and 10,000 were taken again on 2026-12-30, with sockets
parked, at a load average of 26 to 64. The peaks were 0% to 16% lower. 10,000
actors ran twelve times beside twelve on an engine that does not park sockets:
both ended 0.2 s to 0.6 s late with 0.42 s of CPU, and the peak was 102 MB
against 92 MB.

Idle CPU is 0.00 s in every row but Go's 100,000 streams, which used 11 s and
had not settled in the ten seconds it was given. A stream is two tasks, its
reader and its producer. The awaits are all of one task that sleeps. The time at
the end of 100,000 actors is their scope closing them one after another, with a
walk over all that are left for each (`close_next`, `nomi-vm/src/served.rs`, and
`closeNext`, `rt/served.go`).

### Idle connections

`echo` is a `net.serve` whose handlers each wait in `Reader.read_line`, and `tls`
the same over TLS. `http` is `http.serve` with kept-alive HTTP/1.1 connections that
have had one answer each. `websocket` is `http.serve` with a WebSocket on each
connection, whose handlers wait in `WebSocket.receive`.
The client is `measure.py`, another process. The probe is a request on one
connection while the others are idle.

| Server | Count | Peak | Idle CPU in 5 s | Probe median | Probe longest |
|---|---|---|---|---|---|
| echo, Go | 1,000 | 93 MB | 0.0 s | 0.07 ms | 0.3 ms |
| echo, Rust, before | 1,000 | 28 MB | 2.8 s | 22 ms | 22 ms |
| echo, Rust, parked | 1,000 | 25 MB | 0.00 s | 0.06 ms | 0.3 ms |
| echo, Go | 10,000 | 610 MB | 0.0 s | 0.13 ms | 0.3 ms |
| echo, Rust, before | 10,000 | 66 MB | 2.8 s | 217 ms | 218 ms |
| echo, Rust, parked | 10,000 | 76 MB | 0.00 s | 0.04 ms | 0.1 ms |
| http, Go | 1,000 | 204 MB | 0.0 s | 0.17 ms | 0.8 ms |
| http, Rust, before | 1,000 | 26 MB | 3.6 s | 35 ms | 825 ms |
| http, Rust, parked | 1,000 | 23 MB | 0.00 s | 0.10 ms | 0.5 ms |
| http, Go | 10,000 | 728 MB | 0.0 s | 0.16 ms | 0.9 ms |
| http, Rust, before | 10,000 | 48 MB | 4.8 s | 23 ms | 2,295 ms |
| http, Rust, parked | 10,000 | 39 MB | 0.00 s | 0.11 ms | 0.9 ms |
| tls, Go | 1,000 | 111 MB | 0.0 s | 0.07 ms | 0.3 ms |
| tls, Rust, before | 1,000 | 29 MB | 2.0 s | 30 ms | 63 ms |
| tls, Rust, parked | 1,000 | 39 MB | 0.00 s | 0.11 ms | 2.5 ms |
| tls, Go | 10,000 | 826 MB | 0.0 s | 0.08 ms | 0.5 ms |
| tls, Rust, parked | 10,000 | 179 MB | 0.00 s | 0.09 ms | 0.6 ms |
| websocket, Go | 1,000 | 237 MB | 0.0 s | 0.13 ms | 2.0 ms |
| websocket, Rust, before | 1,000 | 35 MB | 2.6 s | 26 ms | 32 ms |
| websocket, Rust, parked | 1,000 | 35 MB | 0.00 s | 0.08 ms | 0.8 ms |
| websocket, Go | 10,000 | 1,769 MB | 0.0 s | 0.32 ms | 5.3 ms |
| websocket, Rust, before | 10,000 | 145 MB | 2.4 s | 265 ms | 316 ms |
| websocket, Rust, parked | 10,000 | 163 MB | 0.00 s | 0.07 ms | 0.3 ms |

Before it went idle, each connection asked once, all at the same time, and all
were answered. The 10,000 HTTP answers took Go 0.3 s, and 0.7 s when it was taken
again beside the parked rows. They took Rust 59 s before and 0.3 s parked, in two
runs. Opening the 10,000 echo connections took Go 0.6 s, and Rust 8.5 s before and
0.6 s parked. Opening 1,000 over TLS, one after another, took Go 0.8 s, and Rust
18 s before and 0.6 s parked. The 10,000 were not waited for before. The `tls` and
`websocket` rows of Go and of "before" were taken at a load average of 11 to 104.

With both ends in one program (`net`), which dials one after another:

| | Go | Rust, before | Rust, parked |
|---|---|---|---|
| 1,000 connections are open after | 0.08 s | 11 s | 0.8 s |
| 10,000 connections are open after | 1.0 s | not in 240 s | 2.2 s |
| A computation, alone and then beside 1,000 | 0.17 s, 0.17 s | 0.35 s, 35 s | 0.37 s, 0.36 s |
| How late `timer.sleep` of 10 ms wakes, alone and then beside 1,000 | 0.5 ms, 0.9 ms | 2.2 ms, 27 ms | 4.9 ms, 3.1 ms |

Each dial starts a thread, which is part of what they take on Rust. Beside
10,000 connections the computation took 0.37 s and the sleep woke 4.9 ms late.

### Requests in flight

Requests at once on open connections, each handler asleep for 200 ms. All were
answered.

| Requests | Go | Rust, before | Rust, parked |
|---|---|---|---|
| 1,000, two runs of each | 233 ms, 237 ms | 690 ms, 724 ms | 224 ms, 225 ms |
| 10,000 | 828 ms | not measured | 817 ms |

### Not measured

- 100,000 connections: the system has 16,384 ports for clients on one address,
  and a process may have 122,880 files. The file limit in the runs was 65,536.
- HTTP/2 connections that are idle. 200 requests at once on one of them, each
  handler asleep for 4 s, took 4.1 s with 0.36 s of CPU for the whole run, and
  1.8 s of CPU before.
- Unix sockets and datagrams, which wait as `echo` does.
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
| A read, a write or an accept of a TCP, Unix or datagram socket, or of a pipe in memory | Parked. An operation that gets `WouldBlock` lists the task's waker with the socket (`Line::wait`, `nomi-host/src/connection.rs`; `Door::wait`, `sockets.rs`) and answers `Wants::Outside` (`ask.rs`). The poller's thread (`poller.rs`) wakes those that a socket has listed, which queues their runs (`Signal`, `nomi-vm/src/outside.rs`). |
| The same over TLS, and a handshake | Parked on the socket beneath (`Secure::wait` and `Shaking::go`, `tls/session.rs`). A read waits to write as well while it has something to tell the peer. |
| `http.serve` | Parked. Each connection waits on its own socket with its own waker, a `Bell` (`server.rs`), which puts the connection on the server's list and wakes the task in `Next`. That task goes on with the connections on the list and no others. Their times are one ordered map, whose first ends the wait of `Next`. The task that answers a request goes on with its connection itself. |
| The HTTP client | Parked: on the socket for a handshake, a head, a body and a proxy (`Flight::wait`, `flight.rs`; `Tunnel::wait`, `proxy.rs`), and on the pool for a connection that another request has (`Pool::wait`, `pool.rs`). |
| HTTP/2, either end | Parked. All that wait for a connection are listed with it, and `h2` and the socket have one waker, which wakes them all (`http2.rs`). Each looks at its own stream. |
| A WebSocket | Parked on the socket, or on the socket's turn when another task reads or writes (`Socket::wait`, `websocket.rs`). Its pings are a timer on the poller's thread (`poller::every`). |
| A dial or a lookup of a name | A thread of its own for each (`Away::start`, `ask.rs`), whose end wakes the task, which is parked. |
| A child process's output, input and end | A thread for each pipe (`Flow`, `Pipe`, `processes.rs`), and a worker for 200 µs at a time: `later()` (`ask.rs`) calls `thread::sleep` and then asks for a wait of no time. |
| Standard input, a WebAssembly module that runs | A worker, counted as away, so another takes its place. |

`later()` has four callers in two files: two in `processes.rs`, and two in
`streams.rs`, for a source that says nothing of what it waits for. Only the
output of a child process is one.

With N tasks that look again and again, each has its turn after N/12 sleeps of
about 260 µs, and all other tasks take their turns in the same queue. That was
22 ms at 1,000 sockets and 217 ms at 10,000 before they were parked, and a
computation took 100 times as long. A program that waits for many child processes
still has that.

### Go

Each task is a goroutine, and none of the waits measured here holds a thread. A sleep is a
timer (`SleepCtx`, `rt/opaque.go`). An await and a queue wait on a channel
(`parker.sleep`, `rt/wait.go`; `queue.take`, `rt/queue.go`). A socket's read,
accept and dial wait on the runtime's poller (`internal/stdhttp/netconn.go`), and
`net/http` has a goroutine for each connection, which hands its requests to
`Next` (`internal/stdhttp/server.go`). The memory is the goroutines' stacks.

## The design

The scheduler, the debugger, the deadlock report, cancellation and the host
operations are ours. tokio says when a socket is ready, on one thread, and has no
task of a program. A wait gives the operation a `std::task::Waker` that ends it
(`Context::waker`), and whatever the operation waits for keeps the waker
(`Waiting`, `nomi-host/src/ask.rs`) until the wait is over or given up.

`mio` alone would need a record of what each socket is ready for, who waits for
it, and Windows, about 200 lines in which a mistake is a wake that is lost. Async
functions through the host layer would change most of 11,000 lines and park
nothing more.

- **The virtual clock** stands still while a task waits for a socket, as Go's
  does, and such a wait is no deadlock. `Scheduler` counts those waits
  (`outside`). `nomi-cli/tests/sockets.rs` holds both, over HTTP, TLS and
  WebSockets too.
- **A wait that is canceled or timed out** drops its operation, which takes the
  waker off the socket's list. The tests in `nomi-host/src/sockets.rs` hold it,
  and `nomi-cli/tests/sockets.rs` has a program go on after each.
- **A look comes after the listing.** A task is listed with what it waits for, and
  then looks once more, so a wake between the two is not lost. A socket does that
  in `Line::wait`.
- **The server's locks.** Whoever goes on with a connection holds that one's lock
  and no other's, so an answer waits for no other connection. The server's own
  lock is held for a few steps, never while a socket is read.
- **A deadline** of a socket is by the machine's clock, whatever clock the program
  has (`Wait::by`, `nomi-vm/src/task.rs`).
- **A debugger** that waits for the program to go on is told of a wake
  (`Debugger::on_wake`, `nomi-vm/src/debug.rs`).
- tokio's `net` does not build for WebAssembly, so it goes where `socket2` is in
  `nomi-host/Cargo.toml`, and `poller/none.rs` stands in its place.

## What is left

Child processes. `later()` goes when they say what they wait for, and there are
two ways:

- **Keep the threads, about 40 lines.** `Flow` and `Pipe` hold a `Waiting` each,
  which their threads wake after a chunk, as `Away` does. The end of a process
  needs a wake too: a thread that blocks in `wait`, one for each process. This
  works on every system.
- **Poll the pipes, about 150 lines.** `tokio::net::unix::pipe` has a pipe's
  reading and writing ends on the poller's thread, with the `net` feature there is
  now, so the threads go. The end of a process needs `SIGCHLD`, which tokio's
  `process` feature has and which would share the signals with the program's own.
  Windows keeps the threads.

The first is the one to take. A program has few child processes, so the threads
cost little, and the wait on a worker is what slows other tasks down.
