# Circular Buffer

Subject: Collections & Algorithms

A fixed-capacity buffer that is read oldest first: writes fail when it is full, reads fail when it is empty, and an overwrite drops the oldest item to make room.

Adapted from Exercism problem-specifications (MIT), exercises/circular-buffer.

## Choices

- `Buffer<T>` is a value, an opaque struct of its capacity and its items oldest first. Each operation answers the buffer after it: `write` a `Result<Buffer<T>, Error>`, `read` a `Result<#(T, Buffer<T>), Error>` with the item and the rest, and `clear` and `overwrite` a `Buffer<T>`, since they cannot fail. There is no array and no read or write position to wrap around: the items are a `List`, and the ring is what the operations promise, not how the items are stored.
- The errors are an `Error` enum, `Full` and `Empty`.
- The operations are file-level functions, `circular_buffer.write(buffer, 1)`, rather than functions of `impl Buffer<T>`, because of the bug under Friction.
- The canonical cases are lists of operations, each with whether it should succeed. The test file turns each into a `Step` (`Write(1)`, `WriteFails(2)`, `Read(1)`, `ReadFails`, `Clear`, `Overwrite(3)`), and `replay` runs the steps on a buffer and answers the steps as they happened. A buffer that behaves answers the steps it was given, so each row asserts `replay(capacity, steps) == steps`, and a failure shows the list with the step that went another way.
- `replay` is one `Iter.map_reduce` whose state is the buffer and whose output is each step as it happened. A failed write or read keeps the buffer as it was.
- The 14 canonical cases are one `subtests` table named by the description column. The first row qualifies its first step, `Step.Write(1)`, and the steps after it are bare.

## Friction

- [bug] A generic function of a generic type's inherent impl cannot be called from another file: `Buffer.write(buffer, 1)` from the test file is reported as "this call to `Buffer.write` is not supported yet", although it checks, and the same call in the declaring file runs. The API is file-level functions instead, which run from any file. Two files are enough to show it: `pub struct Box<T> { items: List<T> }` with `impl Box<T> { pub fn size<T>(b: Box<T>) -> Int { Iter.count(b.items) } }` in `boxes.nomi`, and `Box.size(#Box{items: [1]})` in a test file that imports `boxes.Box`.
- [bug] A bare variant does not resolve inside `Err(...)` in a generic function whose result names its type parameter on the `Ok` side: `fn write<T>(...) -> Result<Buffer<T>, Error>` must write `Err(Error.Full)`, where a non-generic function writes `Err(.Full)`. With `Result<Int, Error>` in a generic function the bare variant resolves, so it is the type parameter in the result that stops it.
