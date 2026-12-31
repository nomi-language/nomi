---
title: "Defer"
description: "Run cleanup when a block ends with `defer`, however the block ends, and only on failure with `defer on error`."
---

Some things have to be undone or closed when you are finished with them: an
open file, a connection, a temporary folder. `defer` does that.

`defer` runs a call when the block it is in ends. Several deferred calls run
in reverse order, last one first:

```nomi-run
import std::io

fn main()
    begin
        io.print("open notes")
        defer io.print("close notes")
        io.print("open log")
        defer io.print("close log")
        io.print("body")
    end

    io.print("after the block")
end
```
<!-- expect
open notes
open log
body
close log
close notes
after the block
-->

`close log` runs before `close notes`, the reverse of the order they were
deferred in. Both run when the inner block ends, before the line after it.

## Opening something that can fail

Opening something can fail. When it returns a `Result`, open it with `try`
and then defer the cleanup:

```nomi
notes = try fs.open("notes.txt")

defer Reader.close_quietly(notes)
```

If opening fails, the `try` returns before the `defer` line runs, so there is
nothing to close. Calls deferred earlier in the block still run.
[Files](/files/#streams) has more on closing files.

## Cleanup only on failure

A function that opens something and returns it can't defer the close, since
the caller still needs it. `defer on error` runs its call only if the
function fails after that line, through a `try`, a `return` of `Err` or
`None`, or a trap:

```nomi
fn open_log(path: String) -> Result<Writer, io.Error>
    log = try fs.create(path)
    defer on error Writer.close_quietly(log)
    try Writer.write_text(log, "started\n")
    Ok(log)
end
```

If writing the first line fails, the file is closed. If it succeeds, the
caller gets the open file and closes it later.

The checker holds these rules for every resource. An opened value that is
neither released by a `defer` nor returned is an error. So is a `try` between
opening a value and handing it on, with nothing that releases it on that
path, and a path that returns normally without the value, such as
`return Ok(None)`, unless it calls the release first. A value that a plain `defer` releases can't leave
its block, since it is closed by the time anything outside sees it.
[Files](/files/#streams) shows the errors.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The function and its arguments are evaluated on the `defer` line, with
  the [app fields](/app-fields/) in force there. Only the call waits.
- The deferred call must return `Unit`, so it can't report a failure. A
  cleanup that can fail handles it inside, as `Reader.close_quietly` does.
- Every way out of the block runs it: the end, `return`, `break`,
  `continue`, a `try` and a trap. A deferred call that traps doesn't stop the
  others or hide the failure that ended the block.
- [Canceling a task](/concurrency/#what-canceling-does) doesn't cut a deferred
  call short. The task stops once the block's deferred calls have finished.
- A `defer` in a lambda runs when that call of the lambda ends, so one in
  an `Iter` callback runs once per round.
- A pending `defer` turns a tail call into an ordinary call
  ([Recursion and tail calls](/iteration-and-loops/#recursion-and-tail-calls)).

Spec: [`defer`](/spec/statements-and-control-flow/#defer).

</div>

[App Fields](/app-fields/) is next. It gives a whole program its settings and
services, and uses `defer` to clean up when the program ends.
