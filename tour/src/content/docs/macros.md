---
title: "Macros"
description: "Use a library's macro to write declarations for you, see and debug what it wrote, and write a macro of your own."
---

A macro is a library's code that runs while your program is checked and
writes a declaration for you. You write one line with the macro's keyword,
and the macro turns it into ordinary Nomi functions or types. The `!` after
the keyword marks a macro, so you can always tell which declarations a
library writes.

The [Databases](/databases/) chapter uses one: `sqlkit.query!` turns a SQL
query into a typed Nomi function. This chapter uses a smaller one,
`csvdata.table!`, which turns a CSV file into a lookup function.

## Using a macro

Here is a small project. It keeps a shop's prices and product names in two
CSV files, and `csvdata` is the module that declares the macro:

```text
shop/
├── go.mod
├── nomi.toml
├── main.nomi
├── tables.nomi
├── data/
│   ├── names.csv
│   └── prices.csv
└── macros/csvdata/
    ├── nomi.toml
    ├── csvdata.nomi
    └── tools/
        ├── create.nomi
        └── rows.nomi
```

`data/prices.csv` holds each product's price in cents:

```text
sku,cents
mug,1450
poster,2200
tote,1800
```

`tables.nomi` imports csvdata and declares two tables:

```nomi
import csvdata

/// Each product's price, in cents.
pub csvdata.table! price(sku: String) -> Maybe<Int> `prices.csv`

/// What each product is called.
pub csvdata.table! product_name(sku: String) -> Maybe<String> `names.csv`
```

A macro declaration has the same parts every time:

- the keyword, qualified by the file that declares it and marked with `!`:
  `csvdata.table!`, as you call `io.print` through `io`;
- a name, `price`, and optionally parameters and a result type, written as
  a function's are. A macro's declaration states the type of what it
  declares, so `price` is declared `-> Maybe<Int>`, the type of the
  function you call;
- optionally a body between backticks. This macro's body is the CSV file's
  name.

`pub` in front makes the generated function public, as it does for a
function you write yourself.

A macro writes only top-level declarations. It cannot change code you
wrote, and it cannot appear inside a function body. Since every macro
declaration has this shape, the formatter and the editors handle a new
macro with no changes.

csvdata reads its settings from a `[csvdata]` table in your `nomi.toml`.
`dir` is the directory the CSV files are in:

```toml
# nomi.toml
[module]
name = "shop"
entry_points = ["main"]

[csvdata]
dir = "data"
```

Each declaration becomes a function that answers `Some(value)` for a key in
the file and `None` for any other key. csvdata refuses a declaration whose
result is not a `Maybe`: `-> Int` is the error ``a table answers `None` for
a missing key, so write `-> Maybe<Int>` ``, under the `Int`. You call it like any function:

```nomi
import {
    std/io
    tables
}

fn main() {
    sku = "mug"
    name = tables.product_name(sku) |> Maybe.with_default(sku)
    cents = tables.price(sku) |> Maybe.with_default(0)
    io.print("${name}: ${cents} cents")
}
```

```console
$ nomi run main.nomi
Coffee mug: 1450 cents
```

In the editor, go to definition on `tables.price` jumps to the
`table!` declaration in `tables.nomi`.

### Importing the keyword by name

You can import the keyword itself instead of the file, as you can import a
function by name. Then you write it without the qualifier:

```nomi
import csvdata.table

/// Each product's price, in cents.
pub table! price(sku: String) -> Maybe<Int> `prices.csv`
```

`import csvdata.{table as csv}` renames it, and the declaration
becomes `pub csv! price(...)`. The usual import rules apply, so an import
you don't use is an error.

### Tagged bodies

A body may start with a tag, as a [typed literal](/typed-literals/) does.
sqlkit's queries are tagged `Sql`:

```nomi
pub sqlkit.query! user_by_email(email: String) -> Maybe<Users> Sql`
        SELECT id, email, name, created_at
        FROM users
        WHERE email = @email
    `
```

Editors highlight a tagged body in the tag's language, so the SQL above is
highlighted as SQL. The macro sees the tag and decides whether it wants
one. sqlkit requires `Sql`. csvdata's body is a file name, so it refuses
any tag.

## Seeing the generated code

`nomi expand <file>` prints what each macro declaration in a file became:

```console
$ nomi expand tables.nomi
// csvdata.table! price (line 4), expanded by the macro table of module csvdata
/// Each product's price, in cents.
pub fn price(sku: String) -> Maybe<Int> {
    case sku {
        "mug" -> Some(1450)
        "poster" -> Some(2200)
        "tote" -> Some(1800)
        _ -> None
    }
}

// csvdata.table! product_name (line 7), expanded by the macro table of module csvdata
/// What each product is called.
pub fn product_name(sku: String) -> Maybe<String> {
    case sku {
        "mug" -> Some("Coffee mug")
        "poster" -> Some("Concert poster")
        "tote" -> Some("Tote bag")
        _ -> None
    }
}
```

The generated functions have the signatures the declarations state, and
the compiler holds every macro to that. What a declaration names is
declared with that name, it is `pub` exactly when the declaration is, and
a function's parameters and result are the ones written. A macro may add
parameters before yours, as sqlkit adds the database connection, and may
return a `Result` of the declared type, as sqlkit's queries do. The doc
comment comes from the declaration: the compiler attaches it, so the macro
doesn't copy it. A macro that writes anything else has a bug, and the
compiler reports it at the declaration, with the signature it expected
and the one it got.

## Errors

The compiler checks the generated code as part of your file. You never see
an error inside code you did not write. Each error is reported at something
you wrote.

A macro can say which part of your input each piece of generated code came
from. csvdata links each value to its cell in the CSV file. If someone
writes a price in dollars instead of cents, the error points at the cell:

```console
$ nomi check .
FAIL data/prices.csv
error: case branch type mismatch: expected Maybe<Int>, got Maybe<Float>
 --> data/prices.csv:4:6
  |
4 | tote,18.00
  |      ^^^^^
  = help: values of `price` are of type `Int`
```

`FAIL` names the file that holds the errors, here the CSV file.

A macro can also report mistakes itself, at the part of the declaration
they are about. Here the first table has a tag and the second names a file
that does not exist:

```console
$ nomi check .
FAIL tables.nomi
error: a table's body is the path of its CSV file and takes no tag: remove `Csv`
 --> tables.nomi:4:45
  |
4 | pub table! price(sku: String) -> Maybe<Int> Csv`prices.csv`
  |                                             ^^^

error: no file data/name.csv
 --> tables.nomi:7:56
  |
7 | pub table! product_name(sku: String) -> Maybe<String> `name.csv`
  |                                                        ^^^^^^^^
  = help: the path is under the module root, after `[csvdata].dir`
```

When a declaration fails like this, it declares nothing, and the compiler
reports only the macro's errors. You don't also get an error for each call
of `tables.price`.

An error in a part of the generated code that came from nothing you wrote
is a bug in the macro. The compiler reports it at your declaration and says
so. Here a version of csvdata with a bug writes `Nothing` where it means
`None`:

```console
error: the macro `table` (module csvdata) expanded `csvdata.table! price` to code with an error, a defect in the macro: undefined type or variant 'Nothing'
 --> tables.nomi:4:13
  |
4 | pub csvdata.table! price(sku: String) -> Maybe<Int> `prices.csv`
  |             ^^^^^^
  = help: `nomi expand` prints what the declaration expands to
```

## Files a macro reads

The CSV files are inputs of `tables.nomi`, and so is the macro's own
source. When one of them changes, the declaration expands again. In the
editor, saving `data/prices.csv` updates `tables.price` and every error that
depends on it, and an error in the CSV file shows in the CSV file. `nomi
check`, `nomi run` and `nomi build` read the files fresh each time.

The editor keeps each expansion and runs the macro again only when
something it read has changed: the declaration, the `[csvdata]` table, a
requested file, or the macro's code.

## Writing a macro

A macro is a type that implements the `Macro` interface from
[`std/macro`](/reference/macro/). Here is a small one, `sizes.bytes!`. It
lets you write a number of bytes with its unit, and checks the unit while
the program is checked. A project's `limits.nomi` uses it:

```nomi
import sizes

pub sizes.bytes! max_upload -> Int `25 MiB`

pub sizes.bytes! cache_size -> Int `2 GiB`
```

This is the whole of the `sizes` module's `sizes.nomi`:

```nomi
import std/macro.{Body, Declaration, ExpandCall, Expansion, Macro, Request, RequestCall, Source}

/// A number of bytes, written with its unit: ``sizes.bytes! limit -> Int `25 MiB` ``.
pub macro bytes: ByteSize

type ByteSize

impl Macro for ByteSize {
    fn request(call: RequestCall) -> Request {
        _ = call
        #Request{files: [], sites: []}
    }

    fn expand(call: ExpandCall) -> Expansion {
        decl = call.decl

        #(body, result) = case #(decl.body, decl.result) {
            #(Some(b), Some(r)) -> #(b, r)
            _ -> return Declaration.error(decl, "write a size as ``name -> Int `25 MiB` ``")
        }

        #(number, unit) = case String.split(body.text, " ") {
            [n, u] -> #(n, u)
            _ -> return Expansion.error(body.span, "write a number and a unit: `25 MiB`")
        }

        unit_span = Body.span(body, 0, "${number} ", unit)

        scale = case unit {
            "B" -> 1
            "KiB" -> 1024
            "MiB" -> 1024 * 1024
            "GiB" -> 1024 * 1024 * 1024
            _ -> return Expansion.error(unit_span, "the unit is B, KiB, MiB or GiB")
        }

        visibility = if decl.public { "pub " } else { "" }

        Source.new()
        |> Source.add("${visibility}fn ${decl.name}() -> ")
        |> Source.mapped(result.text, result.span)
        |> Source.add(" {\n    ")
        |> Source.mapped("${number} * ${scale}", Body.span(body, 0, "", number))
        |> Source.add("\n}\n")
        |> Source.expansion()
    }
}
```

`pub macro bytes: ByteSize` declares the keyword and the type that expands
it. The type must be declared in the same file, and the file must
implement `Macro` for it. `pub` lets other modules use the keyword.

The compiler calls the two functions in turn for each declaration. Each
takes one record, so a macro reads only the fields it needs.

**`request`** says what the macro needs to read. Its `RequestCall` has
`decl`, the declaration, and `config`, the macro's settings. It returns a
`Request`: `files`, paths or globs such as `data/*.csv` from the root of
the module that uses the macro, and `sites`, other macro keywords whose
declarations in that module it wants to know about. `bytes` needs nothing,
so it asks for nothing, and `_ = call` says it reads none of the record.

**`expand`** writes the code. Its `ExpandCall` has:

- `decl`, the declaration as you wrote it: its keyword, name, whether it
  is `pub`, its doc comment, its parameters and result type, and its body.
  Types arrive as text (`TypeText`), with where they are. The macro never
  resolves a type. It copies the text into the code it writes, and the
  checker resolves it there.
- `config`, the macro module's table from the user's `nomi.toml`, as
  `Json`, or `Json.Null` when there is none. The table is named after the
  macro's module, so csvdata's is `[csvdata]`.
- `inputs`, each requested file that exists, with its path and text.
- `sites`, the declarations that `request` asked about.

`bytes` reads only `decl`. It splits the body into a number and a unit and
writes a function that multiplies them. It writes `pub` when the
declaration has it, because the compiler checks that the function is
public exactly when the declaration is. It writes no doc comment, because
the compiler gives the function the declaration's:

```console
$ nomi expand limits.nomi
// sizes.bytes! max_upload (line 3), expanded by the macro bytes of module sizes
pub fn max_upload() -> Int {
    25 * 1048576
}

// sizes.bytes! cache_size (line 5), expanded by the macro bytes of module sizes
pub fn cache_size() -> Int {
    2 * 1073741824
}
```

`expand` returns an `Expansion`: Nomi source, and diagnostics for the
mistakes it found. `Source` builds the source piece by piece. `Source.add`
adds text. `Source.mapped` adds text and records the span it was made from,
a place in the user's file or in an input.

The mapping is what keeps errors on code you wrote. `bytes` never checks the
number itself. It copies it into the generated code and lets the checker
check it, and since the piece is mapped to the number in the body, that is
where the error goes. Write `2.5 MiB` and the generated `2.5 * 1048576` is a
Float:

```console
$ nomi check .
FAIL limits.nomi
error: binary * type mismatch: Float vs Int
 --> limits.nomi:3:37
  |
3 | pub sizes.bytes! max_upload -> Int `2.5 MiB`
  |                                     ^^^

error: return type mismatch: expected Int, got Float
 --> limits.nomi:3:37
  |
3 | pub sizes.bytes! max_upload -> Int `2.5 MiB`
  |                                     ^^^
  = note: the return type is declared here: limits.nomi:3:32
```

The note points at `Int` because the result type is mapped too. Map the
whole expression the checker might reject: `bytes` maps
`${number} * ${scale}`, not only the number, because the multiplication is
what has the wrong type. Text you add without a span has no place in your
files, so an error in it is reported as a bug in the macro.
`Source.mapped_with_hint` also attaches a hint to an error in its piece.

A mistake the macro finds itself, it reports with `Expansion.error(span,
message)`, an expansion that declares nothing and reports `message` at a
span the macro has. `Body.span` gives the span of a part of the body, so
an unknown unit is reported under the unit:

```console
$ nomi check .
FAIL limits.nomi
error: the unit is B, KiB, MiB or GiB
 --> limits.nomi:3:40
  |
3 | pub sizes.bytes! max_upload -> Int `25 MB`
  |                                        ^^
```

`Declaration.error(decl, message)` does the same at the declaration's
keyword, for a mistake with no better place, such as a missing body.

The source may start with imports, such as `import std/strings`. Only the
generated code sees them.

### Checks across declarations, and quick fixes

`std/macro` has two more interfaces, both optional:

- `ProgramCheck` runs once over every declaration of the keyword in the
  program, for mistakes no single declaration shows. csvdata uses it to
  report two tables that read the same file.
- `Navigation` answers the editor inside a declaration's body: hover, go
  to definition, completion, and quick fixes for the diagnostics the macro
  reported. A quick fix is an `Action`: edits to the user's files, and
  optionally a `Tool` to run.

Their functions take one record too: `check_all` a `CheckCall` with every
declaration, the settings and the inputs; `hover`, `definition` and
`complete` a `NavigationCall` with the declaration, its inputs and the
position's `line` and `col`; and `actions` an `ActionsCall` with the
declaration, its inputs and the diagnostic to fix.

A tool is a program in the macro's module, `tools/<name>.nomi`, listed in
that module's `entry_points`. `nomi tool <module> <name> [args]` runs it in
the current directory. A tool is an ordinary program with every effect, so
it can do what a macro may not, such as read a database or write a file.
csvdata's quick fix for a missing CSV file is an `Action` whose `tool` is
`#Tool{name: "create", args: [path]}`. Choosing it in the editor runs `nomi
tool csvdata create data/name.csv` in the project's root, which writes the
file, and the editor checks the open files again. The editor runs a tool
only when you choose the fix that names it. You can also run a tool
yourself, as you run sqlkit's `prepare` to write the database snapshot.

### What a macro may do

A macro runs whenever code is checked, including in your editor as you
type, so it runs in a sandbox. Its `request` and `expand` may not print,
read or write files, use the network, read the clock or randomness, or
start tasks. The compiler refuses a macro that can reach any of these
before it runs it. A `table` whose `expand` calls `io.read_file` is the
error ``its `expand` has effects, which a macro may not have while a
program is checked (CsvTable.expand calls io.read_file)``, at each
declaration, with a hint to move that work into a tool. A refused
declaration declares nothing, so as with the macro's own errors, the
calls of `tables.price` are not errors too.

The only files a macro sees are the ones its `request` names. They must be
under the root of the module that uses the macro: a path that leaves it,
with `..` or through a symbolic link, is an error at the declaration. The
compiler records every file it reads for a macro, which is how it knows
when to expand again.

The code a macro writes is ordinary code in your program. It runs with
your program's effects, as any library's code does. That is how sqlkit's
query functions can talk to a database.

### Where a macro lives

A module cannot use a macro it declares. The compiler runs a macro's code
before it checks the module that uses it, so the two must be separate
modules. A `table!` declaration inside csvdata itself is the error
``a module cannot use its own macros``.

To write a macro for your own app, put it in a subdirectory with its own
`nomi.toml`, as `macros/csvdata/` is in the project above:

```toml
# macros/csvdata/nomi.toml
[module]
name = "csvdata"
entry_points = ["tools/create", "tools/rows"]
```

`entry_points` lists the module's tools. A macro module with no tools
needs only the `[module]` name. Then require the module in your app's
`go.mod` and point it at the directory with a `replace` line:

```text
module shop

go 1.27.0

require csvdata v0.0.0

replace csvdata => ./macros/csvdata
```

Both lines are needed. Without the `require`, `import csvdata` finds no
module. Files under `macros/csvdata/` belong to csvdata, not to your app,
because that directory has its own `nomi.toml`. To share the macro with
other projects, give its module a `go.mod` and publish it like any Nomi
module, as described in [Modules & Imports](/modules-and-imports/).

## Names and limits

The functions and types a macro generates join your file's top-level
names. A generated name that your file also declares or imports is an
error, and so is one that another macro declaration in the same file
generates. The error names both sides. Here `tables.nomi` declares a
`fn price` of its own below the table:

```console
$ nomi check .
FAIL tables.nomi
error: `price` is declared here and by `csvdata.table! price` on line 4
  --> tables.nomi:10:4
   |
10 | fn price(sku: String) -> Int {
   |    ^^^^^
   = help: rename one of them
```

The expansion that collides declares nothing, so your own `price` keeps
its meaning. Two files never collide, since each file is its own scope.

Generated code may name only what it declares, what its own imports bring,
the prelude, and what the declaration writes, such as its parameter and
result types. It cannot pick up one of your file's other names by
accident, so a macro's code means the same in every file that uses it. A
macro that needs a helper beside the main function should name it after
the declaration, as in `price_rows`, so two declarations in one file do
not collide.

Each run of `request` or `expand` has a budget of 20,000,000 steps (calls,
backward branches and iteration elements) and 1 GiB of memory. A run that
goes over either is an error at the declaration that says which. Neither
budget depends on how fast the machine is, so a declaration that expands
on your laptop also expands on a slow build server. The compiler also
stops a run that is still going after two minutes, in case a single step
hangs. That is reported as an internal failure, not as the macro's answer,
and it is never cached, so the next check runs the macro again.

A macro's own code cannot reach outside the Nomi VM that runs it while it
expands a declaration. The code it generates runs with your program's
effects.

The next chapter, [Formatting for a Reader](/locales-and-formatting/),
writes numbers, prices, dates and lists the way a reader's language writes
them.
