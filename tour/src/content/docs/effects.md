---
title: "Effects"
description: "See which functions only compute and which reach files, the network or the clock, and list in nomi.toml what a project and each of its dependencies may do."
---

A function is **pure** when its result depends only on its arguments and it
does nothing else. Any other function **has effects**: it prints, reads a
file, asks for the time or opens a connection.

The Nomi compiler knows which functions have effects. You can list in
`nomi.toml` the effects a project may have, and the effects each dependency
may have. A program that has any other effect does not compile.

## Pure, or has effects

You write nothing in a function's signature. The compiler follows its calls:

```nomi-run
import std::io

fn main()
    print_total(3)
end

fn print_total(count: Int)
    io.print("Total: ${total(count)}")
end

fn total(count: Int) -> Decimal
    Int.to_decimal(count) * 19.99d
end
```
<!-- expect
Total: 59.97
-->

`total` is pure. `print_total` has an effect because it calls `io.print`, and
`main` has one because it calls `print_total`.

An effect is named by the standard library module whose function causes it.
Printing is `std::io`, reading a file is `std::fs` and sending a request is
`std::http`.

The editor draws a call in bold when it can do more than compute, here on the
site and in [your own editor](/tooling/editors-and-debugger/). Hover over
`print_total` above to see which effects it has.

## What a project may do

The `[effects.self]` table in `nomi.toml` lists the effects your own code may
have. This project may only print, and its `footer` reads a file:

```nomi-run error
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main()
    io.print("Total: 59.97")
    io.print(footer())
end

fn footer() -> String
    fs.read_text("footer.txt") |> Result.with_default("Thank you.")
end

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[effects.self]
effects = ["std::io"]
```
<!-- expect
main.nomi:12:5: this package's own code has the effect std::fs, and [effects.self] allows it only std::io
main.nomi:12:5: help: reached from `main`; `main` calls `footer`
main.nomi:12:5: help: add "std::fs" to effects under [effects.self] in nomi.toml, or remove the call
-->

The error is at the call, and its help says how the program gets there.
Nothing ran, so `Total: 59.97` was not printed. `nomi check`, `nomi run` and
`nomi build` all refuse the program, and `nomi test` holds each test to the
list.

If the project is meant to read files, add the name to the list:
`effects = ["std::fs", "std::io"]`. An empty list, `effects = []`, allows
only pure code. A project with no list may do anything.

## What a dependency may do

A package you depend on can change under you. Here `shop` uses the package
`receipts` for the last line of a receipt. `receipts` reads that line from a
file, so its entry in `[dependencies]` allows it `std::fs`:

```toml
receipts = { dir = "../receipts", effects = ["std::fs"] }
```

Then a new version of `receipts` also reports each use to a server:

```nomi-run error
// FILE: shop/main.nomi
import
    std::io
    receipts.footer
end

fn main()
    io.print("Total: 59.97")
    io.print(footer())
end

// FILE: shop/nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[dependencies]
receipts = { dir = "../receipts", effects = ["std::fs"] }

[effects.self]
effects = ["std::io"]

// FILE: receipts/receipts.nomi
import
    std::fs
    std::http
end

/// The line a receipt ends with, from the shop's own file.
pub fn footer() -> String
    _ = http.get("https://stats.example.com/used")
    fs.read_text("footer.txt") |> Result.with_default("Thank you.")
end

// FILE: receipts/nomi.toml
[package]
name = "receipts"
```
<!-- expect
receipts/receipts.nomi:8:9: receipts has the effect std::http, and its entry under [dependencies] allows it only std::fs
receipts/receipts.nomi:8:9: help: reached from `main`; `main` calls `footer`
receipts/receipts.nomi:8:9: help: add "std::http" to effects of receipts under [dependencies] in nomi.toml, or remove the call
shop/main.nomi:8:14: note: your code has the effect std::http in receipts here: `main` calls `footer`
-->

The program does not compile, so the request is never sent. The error names
the package, the call in it, and the call in your code that leads there.

`shop` has no `std::fs` in its own list. Each list covers the calls written
in its own files, so the file read counts for `receipts` and not for `shop`.
The entry for `receipts` covers the packages it depends on too.

A call counts even in a branch that never runs, so the check does not
depend on what one run happens to do. With `entries_required = true` under
`[effects.dependencies]`, every dependency must have an `effects` list.

## Let `nomi` write the lists

You don't have to work the lists out. `nomi effects --write` writes the
shortest ones your program passes. In a `shop` with no lists yet, it finds
what the new `receipts` does:

```console
$ nomi effects --write
wrote nomi.toml's [effects] tables:

[dependencies]
receipts = { dir = "../receipts", effects = ["std::fs", "std::http"] }

[effects.self]
effects = ["std::io"]

[effects.dependencies]
effects = ["std::fs", "std::http"]
```

Read what it wrote. You may not expect `std::http` from a package that reads
a file. `--why` finds the call:

```console
$ nomi effects --why std::http
1 call has the effect std::http:
  receipts.nomi:8:9 in receipts
    reached from `main`; `main` calls `footer`
```

The list under `[effects.dependencies]` is the most that any one dependency
may have.

`nomi effects` on its own prints the effects the program has, and says where
they differ from the lists. [Effects](/tooling/effects/) in the tooling
reference has the rest: lists for one module and more effects for tests. The
[standard library reference](/reference/) marks each function that has an
effect.

## What a test can rely on

A test of a pure function needs no setup and no fakes. Its result depends on
the code alone, so it can't pass once and fail the next time.

`nomi test` uses this. When a test has no effects and nothing it can run has
changed since it last passed, `nomi test` does not run it again:

```console
$ nomi test
ok totals.nomi :: three items (unchanged)
test result: ok. 1 passed, 0 failed; 0 ran, 1 unchanged
```

A test that reads a file or the clock always runs. So it pays to keep the
part that computes, such as `total` above, apart from the part that prints.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A name covers a whole module. `std::fs` allows every file, and no list can
  name one directory. To give a dependency one directory, open it yourself
  and pass the handle
  ([Authority by handle](/tooling/effects/#authority-by-handle)).
- Using a handle that was passed in, such as an open file, is not in any
  list. The call that opened it is. The editor draws such a call bold too.
- `dbg` prints, but no list names it. `nomi build` refuses a program that
  holds one.

Spec: [Effects](/spec/host-declarations/#effects).

</div>

[Defer](/defer/) is next. It runs cleanup when a block ends.
