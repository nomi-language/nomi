---
title: "Files"
description: "Read and write files, a line or a piece at a time, list and walk directories, keep paths inside a directory, and test code that uses files."
---

[`std::fs`](/reference/fs/) reads and writes files, and lists and walks
directories. A path is a `String`. Reads and writes return a `Result`, since a
file can be missing or locked and a disk can be full.

## Reading and writing

`fs.read_text` returns a whole file as text, and `fs.write_text` replaces a
file with new text.

The examples on this page run against files that live in the page, not on
your disk. Each `// FILE:` section that is not Nomi code is a file the
program starts with, so you can edit `todo.txt` below and run it again:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main() -> Result<Unit, io.Error>
    try fs.write_text("todo.txt", "milk\n", mode: .Append)
    io.write(try fs.read_text("todo.txt"))

    try fs.write_text("done.txt", "nothing yet\n")
    io.write(try fs.read_text("done.txt"))
    Ok(Unit)
end

// FILE: todo.txt
bread
```
<!-- expect
bread
milk
nothing yet
-->

`mode` says what to do with a file that is already there. The default,
`.Replace`, empties it first. `.Append` writes at its end, `.New` fails
with `AlreadyExists` instead of touching it, and `.ReplaceAtomically`
writes a temporary file and renames it over the old one, so a program that
reads the file never sees half of the new text. `fs.read` and `fs.write`
are the same pair for `Bytes`.

The error is an [`io.Error`](/reference/io/#enum-error), an enum whose variants
name the path they are about. A program branches on the ones it expects,
and its `Display` text names the path and the problem for the rest:

```nomi-run
import
    std::fs
    std::io
end

fn main()
    case fs.read_text("settings.toml")
        Ok(text)                      -> io.print(text)
        Err(io.Error.NotFound{path:}) -> io.print("no ${path}, so the defaults")
        Err(e)                        -> io.eprint("cannot read the settings: ${e}")
    end

    case fs.write_text("logs/today.txt", "started\n")
        Ok(_)  -> io.print("written")
        Err(e) -> io.print(e)
    end
end
```
<!-- expect
no settings.toml, so the defaults
logs: not found
-->

A write into a directory that does not exist is `NotFound`, and it names
the directory. `fs.create_dir("logs")` makes it.

A relative path starts at the program's working directory. Under `nomi test`
that is the test file's package root, so a test reads the same file wherever
it is run from
([The test environment](/tooling/running-tests/#the-test-environment)).

## Lines

`fs.lines(path)` is an `Iter` over a file's lines, each without its line
ending. Each item is a `Result`, since a read can fail partway through.
`Result.collect` turns the items into one `Result` holding a list, and stops
at the first error:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main() -> Result<Unit, io.Error>
    lines = try Result.collect(fs.lines("server.log"))
    errors = Iter.count_by(lines, fn line -> String.starts_with?(line, "ERROR"))
    io.print("${errors} of ${Iter.count(lines)} lines are errors")
    Ok(Unit)
end

// FILE: server.log
INFO started
ERROR disk full
INFO retrying
ERROR disk full
```
<!-- expect
2 of 4 lines are errors
-->

That list holds the whole file. To keep only one line in memory at a time,
fold over the lines with `Iter.reduce_ok`. Its function returns a `Result`,
and the fold stops at the first `Err`:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main() -> Result<Unit, io.Error>
    io.print("${try count_errors("server.log")} errors")
    Ok(Unit)
end

fn count_errors(path: String) -> Result<Int, io.Error>
    fs.lines(path)
    |> Iter.reduce_ok(0, fn count, line ->
        if String.starts_with?(try line, "ERROR") then
            Ok(count + 1)
        else
            Ok(count)
        end
    end)
end

// FILE: server.log
INFO started
ERROR disk full
INFO retrying
ERROR disk full
```
<!-- expect
2 errors
-->

Each run of an `fs.lines` iterator opens the file, reads it and closes it,
so running it twice reads the file twice. `Iter.first(fs.lines(path))` reads
one line and closes the file. `fs.chunks(path)` is the same for `Bytes`, a
piece at a time.

## Streams

A stream is a file you read or write a piece at a time. `fs.open` returns a
[`Reader`](/reference/io/#type-reader) and `fs.create` a `Writer`. A `defer`
on the next line closes each one however the function ends.
`Reader.copy_to` copies everything left in a reader into a writer:

```nomi-run
// FILE: main.nomi
import
    std::fs
    std::io.{self, Reader, Writer}
end

fn main() -> Result<Unit, io.Error>
    copied = try prepend_header("prices.csv", "with-header.csv")
    io.print("copied ${copied} bytes")
    io.write(try fs.read_text("with-header.csv"))
    Ok(Unit)
end

fn prepend_header(input: String, output: String) -> Result<Int, io.Error>
    r = try fs.open(input)
    defer Reader.close_quietly(r)

    w = try fs.create(output, mode: .ReplaceAtomically)
    defer Writer.discard(w)

    try Writer.write_text(w, "name,price\n")
    copied = try Reader.copy_to(r, w)
    try Writer.close(w)
    Ok(copied)
end

// FILE: prices.csv
apple,3
pear,4
```
<!-- expect
copied 15 bytes
name,price
apple,3
pear,4
-->

The function can end in two ways:

- It reaches `try Writer.close(w)`, which finishes the write and puts the new
  file in place. The deferred `discard` then does nothing.
- It leaves earlier, with an `Err` or a trap. The deferred `discard` drops
  the write, and because of `.ReplaceAtomically` the old file stays as it
  was.

`Writer.close` returns a `Result` because a writer collects what you write
and sends it to the disk in large pieces. A full disk may show up only when
the last piece goes out.

The compiler checks that both lines are there. Without the close, the error
is:

```console
error: `w` is discarded here: this path returns without `try Writer.close(w)`
  --> main.nomi:22:5
   |
22 |     Ok(copied)
   |     ^^
```

Leaving out the `defer` is an error too, for the writer and for the reader:
`` `r` is never released ``. The editor's quick fix writes the missing line.
The spec has the
[rules for every type that must be released](/spec/statements-and-control-flow/#releasing-resources).

To read or write in the middle of a file, as a database does, open it with
`fs.open_file`. An [`io.File`](/reference/io/#type-file) reads and writes at
a position, and can be locked.

Standard input is a stream too. `io.stdin` is a `Reader`, so a function that
takes a `Reader` works on standard input and on a file. `Reader.from_text`
makes a reader over text, which is how a test feeds such a function.
`Reader.lines(r)` is a reader's lines as an `Iter`:

```nomi-run
import std::io.{self, Reader}

fn main()
    run = io.capture("one\ntwo\nthree\n", fn -> count_lines(io.stdin))
    io.print(run.value)
    io.print(count_lines(Reader.from_text("a\nb")))
end

fn count_lines(r: Reader) -> Result<Int, io.Error>
    lines = Reader.lines(r) |> try Result.collect()
    Ok(Iter.count(lines))
end
```
<!-- expect
Ok(3)
Ok(2)
-->

`Reader.lines` reads from where the reader is, so unlike `fs.lines` its
iterator runs only once.

## Directories and paths

`fs.list` returns a directory's entries sorted by name, so a listing is the
same on every computer. [`std::path`](/reference/path/) puts paths together
and takes them apart. It only reads the text, so it never fails:

```nomi-run read-only:photos/*
// FILE: main.nomi
import
    std::fs
    std::io
    std::path
end

fn main() -> Result<Unit, io.Error>
    try fs.create_dir("photos/2026/summer", parents: True)
    try fs.write_text(path.join("photos/2026", "notes.txt"), "trip\n")

    entries = try fs.list("photos")
    Iter.each(entries, fn e -> io.print("${e.path} ${Debug.inspect(e.kind)}"))

    io.print(path.extension("photos/beach.jpg"))
    io.print(path.base("photos/2026/notes.txt"))
    io.print(path.clean("photos/2026/../alps.jpg"))
    io.print(try fs.exists("photos/2026/notes.txt"))
    Ok(Unit)
end

// FILE: photos/beach.jpg

// FILE: photos/alps.jpg
```
<!-- expect
photos/2026 Directory
photos/alps.jpg File
photos/beach.jpg File
Some(jpg)
notes.txt
photos/alps.jpg
True
-->

Paths use `/` on every operating system, Windows included.
[`std::fs`](/reference/fs/) also removes, renames and copies files, reads
their metadata and permissions, and makes and reads symlinks.

## Walking a tree

`fs.walk` goes through every entry under a directory, depth first and in
name order: each directory, then what is in it. It does not follow
symlinks, so it never leaves the tree. `fs.glob` returns the paths that
match a pattern, where `*` matches within one name and `**` any number of
directories:

```nomi-run read-only:notes/* read-only:notes/2026/*
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main() -> Result<Unit, io.Error>
    entries = try Result.collect(fs.walk("notes"))
    Iter.each(entries, fn e -> io.print("${e.path} ${Debug.inspect(e.kind)}"))

    io.print(try fs.glob("notes/**/*.md"))
    Ok(Unit)
end

// FILE: notes/todo.md
milk

// FILE: notes/2026/trip.md
alps

// FILE: notes/2026/budget.csv
food,40
```
<!-- expect
notes/2026 Directory
notes/2026/budget.csv File
notes/2026/trip.md File
notes/todo.md File
[notes/2026/trip.md, notes/todo.md]
-->

Like `fs.lines`, a walk lists the directories again each time it runs. A
directory it cannot list is an `Err` among the entries, and the walk goes
on, so `Result.collect` stops at the first one and `Iter.filter` can skip
them.

## Keeping paths inside a directory

A path that comes from outside the program, such as a name in an archive
or a request, can reach any file: `../../etc/passwd`. `fs.within(dir, fn
-> ...)` runs a function with every file call in it confined to `dir`. A
relative path starts there, and a path that leads outside, by `..` or
through a symlink, is an error instead of a file:

```nomi-run read-only:private.txt
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main()
    io.print(page("index.txt"))
    io.print(page("../private.txt"))
end

fn page(name: String) -> Result<String, io.Error>
    fs.within("site", fn -> fs.read_text(name)) |> Result.map(String.trim)
end

// FILE: site/index.txt
home

// FILE: private.txt
secret
```
<!-- expect
Ok(home)
Err(invalid path "../private.txt": the path leads outside the directory it is confined to)
-->

On the disk the operating system enforces the confinement, so a symlink
changed while the function runs cannot lead out either.

A function can take the directory instead. `fs.open_dir` opens a `Dir`,
and `Dir`'s functions are the ones above, each reaching only what is under
it. The signature then says what the function can touch, and a library that is
handed a `Dir` needs no `std::fs` in an [effects
list](/tooling/effects/#authority-by-handle):

```nomi
fn page(site: Dir, name: String) -> Result<String, io.Error>
    Dir.read_text(site, name) |> Result.map(String.trim)
end
```

## Testing code that uses files

A test should not depend on what is on the disk of the computer it runs
on. [`std::fs::testing.run`](/reference/fs/testing/) runs a function against
a sandbox: a file system in memory, made from the files you give it. It
returns the function's result and every file as the function left it:

```nomi-run
import
    std::fs
    std::fs::testing.{self, Failure, Sandbox}
    std::io
end

fn sort_file(input: String, output: String) -> Result<Int, io.Error>
    lines = try Result.collect(fs.lines(input))
    sorted = Iter.sort(lines)
    try fs.write_text(output, String.join(sorted, "\n") + "\n", mode: .ReplaceAtomically)
    Ok(Iter.count(sorted))
end

test "sorts the lines into the output file"
    ran = testing.run(Sandbox{files: {"in.txt" => "pear\napple\n"}}, fn ->
        sort_file("in.txt", "out.txt")
    end)

    assert ran.value == Ok(2)
    assert testing.text(ran, "/work/out.txt") == Some("apple\npear\n")
    assert ran.open == []
end

test "a full disk leaves the old output in place"
    sandbox = Sandbox{
        files: {"in.txt" => "b\na\n", "out.txt" => "old\n"},
        failures: [
            Failure{path: "out.txt", operation: .Write, error: io.Error.NoSpace{path: "out.txt"}},
        ],
    }

    ran = testing.run(sandbox, fn -> sort_file("in.txt", "out.txt"))

    assert ran.value == Err(io.Error.NoSpace{path: "out.txt"})
    assert testing.text(ran, "/work/out.txt") == Some("old\n")
end
```
<!-- expect
ok sorts the lines into the output file
ok a full disk leaves the old output in place
test result: ok. 2 passed, 0 failed
-->

A sandbox's working directory is `/work`, so `testing.text` reads `out.txt` by
its full path, `/work/out.txt`. A `Failure` makes an operation on a path fail
with the error you pick, here the write that would fill the disk. `ran.open`
lists the files still open when the function returned.

A test that needs the real disk makes a fresh directory with
`fs.make_temp_dir`, and removes it with `defer fs.remove_all_quietly(dir)` on
the next line.

## Files in the browser

A web page has no disk, so a program built with `nomi build --web` gets a
file system in memory, as the examples on this page do. The page gives it
its files when it runs it, and gets every file back when it ends, as
[Building & Shipping](/building-and-shipping/#web-pages) shows.

[Dates & Times](/dates-and-times/) is next. It works with calendar dates,
moments in time and time zones.
