---
title: "Channels"
description: "Channels pass a stream of values between tasks. The task functions, agents and actors are written over them, and most programs need none of their own."
---

Most programs never name a channel. [Concurrency](/concurrency/)'s task
functions (`Task.race`, `Task.await_all_ok`), `timer.every`, and std's
agents and actors are all written in Nomi over channels, and they cover
running work at once, taking the first answer, giving up after a wait and
sharing state.

Reach for a channel yourself in two cases:

- A stream of events: signals, file changes or messages from a websocket.
  Values one task makes for another go in a [`Stream`](/concurrency/#a-stream-of-values).
- Waiting on several different things at once, with `Channel.select`.

## Sending and receiving

A [`Channel`](/reference/channels/) passes values between tasks. It has
two halves. Producers send on the
[`Sender`](/reference/channels/#type-sender). A consumer receives on the
[`Receiver`](/reference/channels/#type-receiver) until the channel is
closed.

```nomi-run
import
    std::channels.{Channel, Receiver, Sender}
    std::io
    std::tasks.Task
end

fn main()
    ch = Channel.buffered<Int>(4)

    total =
        concurrent scope
            p1 = Task.spawn(scope, &produce(ch.sender, 10))
            p2 = Task.spawn(scope, &produce(ch.sender, 20))
            p3 = Task.spawn(scope, &produce(ch.sender, 30))
            sum = Task.spawn(scope, fn -> Receiver.iter(ch.receiver) |> Iter.sum())

            // Wait for the producers, then close so the sum's walk ends.
            Task.await(p1)
            Task.await(p2)
            Task.await(p3)
            Sender.close(ch.sender)
            Task.await(sum)
        end

    dbg total
end

fn produce(out: Sender<Int>, n: Int) -> Unit
    case Sender.send(out, n)
        Ok(_)  -> Unit
        Err(_) -> io.print("send failed")
    end
end
```
<!-- expect
dbg line 25: total = 60
-->

[`Receiver.iter`](/reference/channels/#receiveriter) reads the values as an
`Iter`, waiting for each, until the channel is closed and empty. So the
summing task is a pipeline, and it ends once the sender is closed. The
example closes it only after all three producers have finished.

The summing task gets only the `Receiver<Int>`, so it can't send or close
the channel. Closing is done with
[`Sender.close`](/reference/channels/#senderclose). Closing means "nothing
more is coming", and only the sending side can promise that. Where std makes
the channel, it closes it for you: a `signals.receiver` closes when the
block that made it ends or the program shuts down, and a file watcher's
events close when it stops, so a walk over either ends by itself.

There are two ways to make a channel:

- [`Channel.buffered<T>(n)`](/reference/channels/#channelbuffered) holds up
  to `n` values. A producer can get `n` values ahead of its consumer before
  `send` waits. Choose `n` by how far ahead is useful and how much you are
  willing to hold in memory.
- [`Channel.unbuffered<T>()`](/reference/channels/#channelunbuffered) holds
  nothing. Each `send` waits until another task receives the value.

With an unbuffered channel, the producer runs only as fast as the consumer.
That makes deadlock easy: a task that sends and then receives on the same
channel waits forever, and once every task waits, the program stops with a
report of each wait. Use `buffered` by default, `unbuffered` for a hand-off.

## Waiting on more than one channel

[`Channel.select`](/reference/channels/#channelselect) waits on several
channels, or a timer, and runs the handler of whichever arm finishes first.
Each arm's handler turns its own outcome into the one result:

```nomi-run
import
    std::channels.{Arm, Channel, Sender}
    std::duration.Duration
    std::tasks.Task
end

fn main()
    replies = Channel.buffered<String>(1)
    failures = Channel.buffered<Int>(1)

    answer =
        concurrent scope
            worker = Task.spawn(scope, &Sender.send(failures.sender, 503))
            _ = Task.await(worker)

            Channel.select([
                Arm.receive(replies.receiver, fn reply -> Option.with_default(reply, "closed")),
                Arm.receive(failures.receiver, fn code ->
                    "failed: ${Option.with_default(code, 0)}"
                end),
                Arm.after(Duration.seconds(1), fn -> "timed out"),
            ])
        end

    dbg answer
end
```
<!-- expect
dbg line 25: answer = "failed: 503"
-->

When several arms are ready at once, the first one listed wins. For one
channel and a timeout,
[`Receiver.receive_within`](/reference/channels/#receiverreceive_within)
returns `Ok(Some(v))`, `Ok(None)` when closed, or `Err(TimedOut)`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- `Sender.send` on a closed channel returns `Err(ChannelClosed)`.
  `Receiver.receive` keeps returning values already sent after the close,
  and `None` once they are gone.
- There is no `Receiver.close`. Only the sending side closes.
- The capacity is a `PositiveInt`, so `Channel.buffered(0)` does not
  compile. A channel with no buffer is `Channel.unbuffered()`.
- A channel belongs to no block. It can be made in one block and used in a
  later one.
- A `send`, `receive` or `select` that is waiting when its task is
  canceled stops like any other wait.
- Timers in `select` run on the clock in force, so under
  `clock Clock.Virtual` a test of a timeout takes no real time.

Spec: [Channels](/spec/concurrency/#channels).

</div>

[Databases](/databases/) is next. It queries SQLite and Postgres from Nomi
and shows the [transactions](/databases/#transactions) a job is enqueued
in.
