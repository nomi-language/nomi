---
title: Introduction
description: What Nomi is like, how to run it, and a first look at the code, before the tour's first chapter.
---

The Language Tour covers the whole language, a chapter at a time, each
building on the ones before it. It assumes you program already. If you have
never programmed, start with the book,
[Learn Programming with Nomi](/book/).

## Nomi at a glance

```nomi-run
import std::io

struct Item
    name:  String
    count: Int
end

fn main()
    [Item{name: "tea", count: 3}, Item{name: "rice", count: 0}]
    |> Iter.map(describe)
    |> String.join(", ")
    |> io.print()
end

fn describe(item: Item) -> String
    case item.count
        0 -> "no ${item.name}"
        n -> "${n} ${item.name}"
    end
end
```
<!-- expect
3 tea, no rice
-->

This program builds two structs, turns each one into text with a `case`, and
prints the result. The examples on this site are editors: change one and it
runs again.

- **Static types.** A function writes out its parameter types and its return
  type. Inside the function, Nomi works the types out.
- **Immutable values.** Bindings, structs and collections never change. To
  "modify" a value, you make a new one.
- **No null and no exceptions.** A value that may be missing is an `Option`,
  and a call that can fail returns a `Result`.
- **Every case covered.** A [`case`](/pattern-matching/) must handle every
  shape its value can take, or the program does not compile.
- **Qualified calls.** A function is called through the type or file that
  owns it: `String.join(names, ", ")`, `io.print(text)`. There is no
  `names.join()`.
- **Pipes.** `x |> f()` is `f(x)`, so a series of calls reads from top to
  bottom.
- **Structured concurrency.** Tasks start inside a
  [`concurrent` block](/concurrency/), which waits for them before it ends.

The standard library also has an HTTP server, HTML templates, SQL, JSON and
dates, and `nomi test` runs the [tests](/testing/) you write beside your code.

## Running Nomi

[Installing Nomi](/tooling/install/) covers getting the `nomi` command.
Then:

```console
$ nomi run app.nomi           # run a program
$ nomi run                    # run the project in the current directory
$ nomi run --watch app.nomi   # run it again on every save
$ nomi test                   # run every test under the current directory
$ nomi test --watch           # run the tests again on every save
$ nomi                        # an interactive REPL
$ nomi build app.nomi         # write a standalone executable
```

`nomi build` writes one executable file that needs nothing else installed.
[Building & Shipping](/building-and-shipping/) covers building for another
platform and for a web page.

### The Nomi VM

Nomi compiles your program and runs it on its own virtual machine (VM), as
Lua and Python do. It is the same VM wherever a program runs:

- `nomi run`, `nomi test` and the REPL run your program on it.
- `nomi build` puts it in the executable beside your program.
- The examples on this site run on it in your browser.
- Another application can embed it to load a Nomi program and call its
  functions.

The compiler and the VM are written in Rust. You don't need Rust to write,
run or ship Nomi.

The tour starts with [Bindings & Expressions](/bindings-and-expressions/).
