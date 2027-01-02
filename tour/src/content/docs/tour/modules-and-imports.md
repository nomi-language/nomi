---
title: "Modules & Imports"
description: "Import from other files, group files into a package, use other packages, and choose who can use each declaration."
---

Nomi organizes code at two levels:

- A module is one `.nomi` file. An import names a module by its path.
- A package is a directory with a `nomi.toml` file, and everything under
  it. It is what you publish as a project or library.

The standard library, `std`, is one package of many modules.

## Import syntax

One import stands alone. Two or more go in one `import` ... `end` block. You can
import a file, import single items from it, and rename what you import:

```nomi-run
import
    std::calendar.Date.parse
    std::io as console
end

fn main()
    parsed = parse("2026-05-27")

    console.print(String.length("hello"))
    console.print(Iter.count([1, 2, 3]))
    console.print(String.join(["a", "b", "c", "d"]))
    console.inspect(parsed)
end
```
<!-- expect
5
3
abcd
Ok(2026-05-27)
-->

- `std::io` imports the file `io` in the standard library. A path joins its
  parts with `::`. You then reach the file's functions through its last part,
  `io`, as in [`io.print`](/std/io/#ioprint).
- `std::calendar.Date.parse` imports the function `parse` from the type `Date`.
  You then call it as plain `parse`.
- `as console` renames what you import. Here `std::io` is reached as `console`
  instead of `io`. Use this when a name clashes with one you already have.
- `String`, `Iter`, `List`, `Map` and the other prelude types need no import.

To import several items from one type or file, list them in `{...}`:

```nomi
import shape.Shape.{Circle, Rectangle}
```

That imports the variants `Circle` and `Rectangle` of the `Shape` enum. To
import `Shape` itself as well, add `self`:

```nomi
import shape.Shape.{self, Circle, Rectangle}
```

That imports `Shape`, `Circle` and `Rectangle`. `self` means whatever is
before the `{`. So `import std::calendar.{self, Date}` imports both the file
`calendar` and the type `Date`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- An imported name nothing uses is an error, item by item:
  `imported name 'Months' is unused — remove it from the import`.
- Importing a name the prelude already gives you is an error too:
  `import std::iter.Iter` is
  `imported name 'Iter' is already in scope from the prelude — remove it from the import`.
- A variant comes in through its enum: `import shape.Circle` is an error
  that suggests `import shape.Shape.{Circle}`.
- Braces select names from one file. `import std::{io, regex.Regex}` is an
  error, and `import std` alone names no file.
- A path is written with `::`, never `/`: `import std/io` is the error
  ``import paths use `::`: write `std::io` ``.
- Imports come first in a file. An import at the top of a block binds its
  names in that block only.

Spec: [Import forms](/spec/files-modules-and-imports/#import-forms),
[Unused imports are errors](/spec/files-modules-and-imports/#unused-imports-are-errors),
[Re-importing a prelude name is an error](/spec/files-modules-and-imports/#re-importing-a-prelude-name-is-an-error).

</div>

## Declaration order and cycles

A file can use a name declared anywhere in it or in any file it imports, in
any order. You don't need to declare anything ahead of time. Two files can
even import each other. That works, though it may mean the code should be
split differently.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A `once` whose initializer ends up reading its own value is a compile
  error that names the chain, whichever files the cycle passes through.
- A `fn` nested in a body is the exception to "any order": it is visible
  only below its declaration, so nested functions can't call each other in
  a cycle.

Spec: [Cyclic imports](/spec/files-modules-and-imports/#cyclic-imports),
[Resolution and declaration order](/spec/declarations-and-scope/#resolution-and-declaration-order).

</div>

## Modules and packages

A program in one file needs nothing more. A larger project is a package, with
a `nomi.toml` and one or more `.nomi` files.

Files in a package import each other by their path from the package's
directory, without `.nomi`. A file in the same directory is imported by its
name (`math`). A file in a subdirectory is imported by its path, with `::`
between directories (`http::header`).

The next example is a small package with two `.nomi` files and a `nomi.toml`.
In a real project, the three files would sit side by side in one directory.

```nomi-run
// FILE: math.nomi
fn double(n: Int) -> Int
    n * 2
end

// FILE: main.nomi
import
    std::io
    math
end

fn main()
    io.print(math.double(7))
end

// FILE: nomi.toml
[package]
name = "myproject"
entry_points = ["main"]
```
<!-- expect
14
-->

`entry_points` lists the files that have a `fn main`, and so can be run as a
program. A file in the package's `tools/` directory is a
[tool](/tour/generating-code/), which is an entry point without being listed.

## Using another package

A package lists the packages it uses in the `[dependencies]` table of its
`nomi.toml`. The `nomi` command writes the table for you:

- `nomi new myproject` starts a project in a new directory, and `nomi run` in
  it runs its program.
- `nomi add github.com/user/somelib` adds a package from its git repository.
  `nomi add ../shared` adds one from a directory beside yours.
- `nomi update` moves a package to a newer release, and `nomi remove` takes
  it out.

`nomi` also writes `nomi.lock`, which records the version and hash of each
package it fetched. Commit both files. You publish a package by pushing a
version tag, such as `v1.2.0`, to its repository.

This example holds two packages. `app` runs, and it added `shared` with
`nomi add ../shared`. Change the greeting in `shared.nomi` and run it again:

```nomi-run
// FILE: app/main.nomi
import
    std::io
    shared.greet
end

fn main()
    io.print(greet("Ada"))
end

// FILE: app/nomi.toml
[package]
name = "app"
entry_points = ["main"]

[dependencies]
shared = { dir = "../shared" }

// FILE: shared/shared.nomi
/// A greeting for `name`.
pub fn greet(name: String) -> String
    "Hello, ${name}!"
end

// FILE: shared/nomi.toml
[package]
name = "shared"
```
<!-- expect
Hello, Ada!
-->

An import of a dependency's file starts with the dependency's key in
`[dependencies]`. `import shared` imports the file named after the package,
`shared.nomi`, and `import shared::dates` would import its file `dates.nomi`.

A project can also limit what its own code and each dependency may do, such
as use files but never the network. [Effects](/tour/effects/) shows how.

Packages you develop together can form a workspace, which builds them all
with the same version of each dependency. [Packages and
dependencies](/tooling/packages-and-dependencies/) covers
[workspaces](/tooling/packages-and-dependencies/#workspaces), versions and
working offline.

## Short names and directory imports

A file is used by its short name, the last part of its path: after
`import db::posts`, you call `posts.post_by_id(1)`.

Two files can have the same short name. Then import the directories they are
in, and write the path where you use each file:

```nomi-run
// FILE: db/notifications.nomi
fn pending() -> Int
    3
end

// FILE: jobs/notifications.nomi
fn pending() -> Int
    7
end

// FILE: main.nomi
import
    std::io
    db
    jobs
end

fn main()
    io.print(db::notifications.pending() + jobs::notifications.pending())
end

// FILE: nomi.toml
[package]
name = "app"
entry_points = ["main"]
```
<!-- expect
10
-->

An imported file reaches the files below it in the same way. After
`import std::http`, `http::testing` is the module `std::http::testing`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A file import binds its short name only. `db::posts.find(1)` after
  `import db::posts` is an error whose fix writes `posts.find(1)`.
- Two imports of one short name are an error at the second, and so is an
  import whose short name a declaration has.
- Where `views/admin.nomi` sits beside `views/admin/`, `import views::admin`
  names the file, `admin::users` a file below it, and `import app` the root.
- Only the files a path names become part of the program.

Spec: [Short names](/spec/files-modules-and-imports/#short-names),
[Directory imports](/spec/files-modules-and-imports/#directory-imports).

</div>

## Visibility

Every file of a package can use the declarations of the others, as
`main.nomi` used `math.double` above. Such a declaration is internal to its
package, and you write nothing to get that. Two words change who can use a
declaration:

- `pub` lets other packages use it too. A library writes it on the functions
  and types that make up its API. An application rarely needs it.
- `private` keeps it to its own file. It is for a helper that only that file
  should use.

This file has one function of each kind:

```nomi-run
// FILE: prices.nomi
// Public: any package may call it.
pub fn total(items: List<Decimal>) -> Decimal
    with_tax(subtotal(items))
end

// Internal: every file of this package may call it.
fn subtotal(items: List<Decimal>) -> Decimal
    Iter.sum(items)
end

// Private: only prices.nomi may call it.
private fn with_tax(amount: Decimal) -> Decimal
    amount * 1.2d
end

// FILE: main.nomi
import
    std::io
    prices
end

fn main()
    items = [2.5d, 4d]
    io.print(prices.subtotal(items))
    io.print(prices.total(items))
end

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]
```
<!-- expect
6.5
7.80
-->

Naming a private declaration from another file is an error, whose help says
what would make it reachable:

```nomi-run error
// FILE: prices.nomi
private fn with_tax(amount: Decimal) -> Decimal
    amount * 1.2d
end

// FILE: main.nomi
import
    std::io
    prices
end

fn main()
    io.print(prices.with_tax(10d))
end

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]
```
<!-- expect
main.nomi:7:21: `with_tax` is private to `prices.nomi`
main.nomi:7:21: help: drop `private` to name it from the other files of its package, or write `pub` to name it from any package
-->

A test file such as `prices_test.nomi` is an ordinary file of its package, so
it can't call `with_tax` either. Test a private function in a `test` block in
its own file ([Testing](/tour/testing/)).

`pub` and `private` go on any top-level declaration and on each function in a
type's body. The functions in an `impl Interface for Type` block take neither.
They can be called wherever the interface can be named.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A declaration can't expose a type that fewer files can see. A `pub fn`
  that returns an internal `Secret` is
  `function return exposes internal type Secret`, and an internal function
  can't return a private type. The same holds for parameters, fields,
  `embeds`, aliases and `once`. An `opaque` type's contents are the
  exception, since no other file reaches them.
- A type's functions are declared in its own file. To give another file's
  type new behavior, write a function that takes it, or implement an
  interface for it.
- A file's name is not a value: `x = io` is `` `io` is a file, not a value ``.

Spec: [Visibility](/spec/files-modules-and-imports/#visibility),
[Visibility consistency](/spec/files-modules-and-imports/#visibility-consistency).

</div>

## Opaque types

A type shows its contents to every file that can name it: a struct's
fields, an enum's variants, or the value a distinct type wraps. Those files
can build a value, take one apart and read its fields.

Sometimes you want to stop that. Every value may have to pass a check first,
or you may want to change the contents later. `opaque` keeps a type's contents
to its own file. Other files can use the type's name, but only its own file
can build a value:

```nomi-run
// FILE: ids.nomi
opaque type UserId Int
    fn new(n: Int) -> Result<UserId, String>
        if n > 0 then
            Ok(UserId(n))
        else
            Err("user IDs must be positive")
        end
    end

    fn value(id: UserId) -> Int
        UserId(n) = id // only ids.nomi can destructure UserId
        n
    end
end

// FILE: main.nomi
import
    std::io
    ids.UserId
end

fn main()
    case UserId.new(42)
        Ok(id) -> io.print(UserId.value(id))
        Err(e) -> io.print("error: ${e}")
    end

    case UserId.new(-1)
        Ok(_)  -> io.print("unexpected")
        Err(e) -> io.print("error: ${e}")
    end

    // Uncomment to see that main.nomi can hold a UserId, but can't
    // build or take apart one directly:
    // bad = UserId(7)
end

// FILE: nomi.toml
[package]
name = "ids_demo"
entry_points = ["main"]
```
<!-- expect
42
error: user IDs must be positive
-->

In `main.nomi`, you can hold a `UserId`, pass it around and store it in a
list. You can't build one with `UserId(7)`, take one apart with
`UserId(raw) = id`, or read the `Int` inside. Only the functions in
`ids.nomi` can do those things. Since `UserId.new` checks its argument, every
`UserId` holds a positive number.

`opaque` works with each of the three kinds of type:

- `opaque struct` hides the fields.
- `opaque enum` hides the variants.
- `opaque type Name InnerType end` hides the wrapped value, as above.

## Re-exports

`pub import` imports an item and makes it public from your file too. A library
uses it to gather its API in one file, so its users import from one place:

```nomi
// Files that import this one see `Parser` and `parse_source`.
pub import
    other::parser.Parser
    other::parser.parse as parse_source
end
```

You list each item, and each has to be `pub` where it is declared.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- You can't re-export a whole file: `pub import other::parser` is an error.
- A name given with `as` has the same kind of name as the original:
  snake_case for a function and PascalCase for a type.
- A re-exported item counts as used, so it needs no other use in the file.

Spec: [Re-exporting imported names](/spec/files-modules-and-imports/#re-exporting-imported-names).

</div>

## The orphan rule

Suppose two libraries each wrote `impl Display for Int`. Each would
compile on its own, but a program that used both would have two impls of
`Display` for `Int`. The **orphan rule** prevents this. An
`impl Iface for T` block must be in the package that declares
`Iface` or the one that declares `T`. An impl anywhere else is called an
orphan impl, and it is a compile error.

To implement someone else's interface for someone else's type, wrap the type
in one of your own. Declare `type MyId Int end` in your package. Then
`impl Display for MyId` is allowed, because `MyId` is yours.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A program with no `nomi.toml`, such as a lone script, is a package of its
  own. It declares neither `Display` nor `Int`, so it can't write
  `impl Display for Int` either.
- A generic interface gives one more way. A package that declares `Rate` may
  write `impl Multiply<Rate, Decimal> for Decimal`, so that `price * rate`
  works, because its own type is the type of a parameter. No other package
  can write an impl that names your `Rate`, so two can't clash.

Spec: [Foreign types](/spec/interfaces-implementations-and-derive/#foreign-types).

</div>

[Effects](/tour/effects/) is next. It shows which functions only compute, and how a
project lists what its code and its dependencies may do.
