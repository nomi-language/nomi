# Error Handling

Subject: Parsing & Validation

Report failure in the ways the language offers, and release a resource whichever way the work using it ends.

Adapted from Exercism problem-specifications (MIT), exercises/error-handling.

## Choices

- Adapted: the exercise has no canonical data; each track sets its own tests, and most ask for an exception to be thrown and caught, a "none" result, a success-or-failure result, and a file-like object closed on success and on an exception. Nomi has no exceptions, and a trap is never caught inside the program. This port keeps the tests' shape, after the Python track's five: a missing answer is `None` (`number`), a failure the caller handles is an `Err` (`parse`), a broken promise traps (`parse_trusted`, seen from outside as a spawned task's `Failed` outcome), and a resource is released when the work succeeds, fails or traps.
- The resource is a real one, a `std/io` `Reader` over text, so the tests need no fake that records being closed: reading from a closed reader is refused with `io.Error.Closed`, which `closed?` checks.
- `sum_lines` and `sum_trusted_lines` register `defer Reader.close_quietly(reader)` first, so the reader is closed on every way out of the function: the sum, an `Err` from `try`, and a trap. The sum is bound and then returned, `sum = try total(...)` and `Ok(sum)`, rather than returned as the tail call `total(reader, parse)`: a function's deferred calls run before its tail call's callee, so the reader would be closed before it was read.
- The trap is an `unreachable` with the broken promise as its reason, the form the spec gives a caller's broken invariant. A test spawns the trapping call in a `concurrent` block and checks `Task.outcome` is `.Failed(_)`, the one place a program can see a trap.
- `Error` has its own variant for a line that is not a number and one that wraps the reader's `io.Error`, so `total` passes `Error.Io` to `Result.map_err`.

## Friction

- [language] A `defer` and a tail call meet silently: a function's deferred calls run before its tail call's callee, so `defer Reader.close_quietly(reader)` followed by the tail call `total(reader, parse)` closes the reader before `total` reads it, and `sum_lines` answers `Err(Io(Closed))` with no warning. The spec says so (tail calls and `defer`), but nothing at the call points it out; `sum_lines` binds the sum first. Go and Swift run deferred code after the returned call has run, as there is no tail-call elimination to reorder it.
