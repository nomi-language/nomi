---
title: "Macros"
description: "Use a library's macro to write declarations for you, see what it wrote, read its errors, and write a small macro of your own."
---

A macro is code from a library that writes declarations for you while your
program is checked. You write one line with the macro's keyword, and the
macro turns it into ordinary Nomi functions or types. The `!` after the
keyword marks a macro, so you can always tell which declarations a library
writes.

The [Databases](/databases/) chapter uses one: `sqlkit.query!` turns a SQL
query into a typed Nomi function. This chapter uses a smaller one,
`csvdata.table!`, which turns a CSV file into a lookup function.

## Using a macro

A shop keeps its prices and product names in two CSV files:

```tree
shop/
├── go.mod
├── nomi.toml
├── main.nomi
├── tables.nomi
├── data/
│   ├── names.csv
│   └── prices.csv
└── macros/csvdata/
```

`data/prices.csv` holds each product's price in cents:

```csv
sku,cents
mug,1450
poster,2200
tote,1800
```

The macro comes from the module `csvdata`, which here is the directory
`macros/csvdata/`. You add it as you add any dependency, and `go.mod`
then requires it:

```console
$ nomi add ./macros/csvdata
added csvdata from ./macros/csvdata (module csvdata; import csvdata)
```

```gomod
module shop

go 1.27.0

require csvdata v0.0.0

replace csvdata => ./macros/csvdata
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
  a function's are. They are the type of what the macro declares, so
  `price` is a function from `String` to `Maybe<Int>`;
- optionally a body between backticks. This macro's body is the name of
  the CSV file.

`pub` makes the generated function public, as it does for a function you
write yourself. A doc comment on the declaration becomes the generated
function's doc comment.

You can also import the keyword by name and write it without the
qualifier, as you can import a function:

```nomi
import csvdata.table

/// Each product's price, in cents.
pub table! price(sku: String) -> Maybe<Int> `prices.csv`
```

A macro reads its settings from a table in your `nomi.toml` named after
its module. csvdata's `dir` is the directory the CSV files are in:

```toml
[module]
name = "shop"
entry_points = ["main"]

[csvdata]
dir = "data"
```

Each table becomes a function that answers `Some(value)` for a key in the
file and `None` for any other key. You call it like any function:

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

In the editor, go to definition on `tables.price` jumps to the `table!`
declaration in `tables.nomi`.

A macro writes only top-level declarations. It cannot change code you
wrote, and it cannot appear inside a function body. A body may start with
a tag, as a [typed literal](/typed-literals/) does, and editors highlight
the body in the tag's language: sqlkit's queries are tagged `Sql`. csvdata's
body is a file name, so it takes no tag.

## Seeing what it wrote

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

## Errors

The compiler checks the generated code as part of your file, but it never
shows you a line of it. Each error is reported at something you wrote.

### Errors in your input

csvdata links each value it writes to its cell in the CSV file. If someone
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

### The macro's own errors

A macro reports mistakes it finds itself at the part of the declaration
they are about. Here the first table has a tag and the second names a file
that does not exist:

```console
$ nomi check .
FAIL tables.nomi
error: a table's body is the path of its CSV file and takes no tag: remove `Csv`
 --> tables.nomi:4:53
  |
4 | pub csvdata.table! price(sku: String) -> Maybe<Int> Csv`prices.csv`
  |                                                     ^^^

error: no file data/name.csv
 --> tables.nomi:7:64
  |
7 | pub csvdata.table! product_name(sku: String) -> Maybe<String> `name.csv`
  |                                                                ^^^^^^^^
  = help: the path is under the module root, after `[csvdata].dir`
```

csvdata also refuses `-> Int`, with
``a table answers `None` for a missing key, so write `-> Maybe<Int>` ``
under the `Int`.

A declaration that fails like this declares nothing, and the compiler
reports only the macro's errors. `main.nomi` calls `tables.price`, but you
don't also get an error for each call.

### A name you declare too

What a macro generates joins your file's
top-level names. If `tables.nomi` also declares a `fn price` of its own,
both claim the name:

```console
$ nomi check .
FAIL tables.nomi
error: `price` is declared here and by `csvdata.table! price` on line 4
 --> tables.nomi:9:4
  |
9 | fn price(sku: String) -> Int {
  |    ^^^^^
  = help: rename one of them
```

The table declares nothing, so your own `price` keeps its meaning. Two
files never collide, since each file has its own names.

### A bug in the macro

The compiler holds every macro to its declaration. The generated code must
declare the name you wrote, be `pub` exactly when the declaration is, and
take the parameters and return the type you wrote. A macro may add parameters before yours, as sqlkit adds the
database connection, and may return a `Result` of your type, as sqlkit's
queries do. An expansion that breaks these rules, or has an error in code
that came from nothing you wrote, is a bug in the macro. The compiler
reports it at your declaration, says it is a defect in the macro, and
points you to `nomi expand`.

## Files a macro reads

The CSV files are inputs of `tables.nomi`, and so is the macro's own
source. In the editor, saving `data/prices.csv` expands the tables again
and updates every error that depends on them, and an error in the CSV file
shows in the CSV file.

`nomi check`, `nomi run` and `nomi build` keep nothing on disk between
runs. Each run reads the files again and runs every macro in the program.

## Writing a macro

A macro is a type that implements the [`Macro`](/reference/macro/)
interface from `std/macro`. Here is a small one, `sizes.bytes!`. It lets
you write a number of bytes with its unit, and checks the number and the
unit while the program is checked. A project's `limits.nomi`
uses it:

```nomi
import sizes

pub sizes.bytes! max_upload -> Int `25 MiB`

pub sizes.bytes! cache_size -> Int `2 GiB`
```

This is the macro, in the `sizes` module's `sizes.nomi`:

```nomi
import {
    std/json.Json
    std/macro.{Body, Declaration, ExpandCall, Expansion, Macro, Source, Span, TypeText}
}

/// A number of bytes, written with its unit: ``sizes.bytes! limit -> Int `25 MiB` ``.
pub macro bytes: ByteSize

type ByteSize

impl Macro for ByteSize {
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

        number_span = Body.span_at(body, 0, String.length(number))
        unit_start = String.length(number) + 1
        unit_span = Body.span_at(body, unit_start, unit_start + String.length(unit))

        if String.to_int(number) |> Maybe.none?() {
            return Expansion.error(number_span, "the number is a whole number of units: `2560 KiB`")
        }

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
        |> Source.mapped("${number} * ${scale}", body.span)
        |> Source.add("\n}\n")
        |> Source.expansion()
    }
}
```

`pub macro bytes: ByteSize` declares the keyword and the type that expands
it. The file must implement `Macro` for that type, and `pub` lets other
modules use the keyword. (`Json`, `Span` and `TypeText` are for the tests
further down.)

The compiler calls `expand` once for each declaration. Its `ExpandCall`
holds `decl`, the declaration as you wrote it: its name, whether it is
`pub`, its parameters and result type, and its body, each with where it
is. Types arrive as text. The macro copies them into the code it writes,
and the checker resolves them there. The call also holds `config`, the
macro's table from `nomi.toml` as `Json`, and `inputs`, the files the macro
asked to read. A macro that reads files also writes `request`, which
returns the paths: csvdata's returns `#Request{files: [path]}`. `bytes`
reads none, so it uses the default `request`, which asks for nothing.

`bytes` splits the body into a number and a unit and writes a function
that multiplies them:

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

It writes `pub` when the declaration has it, because the compiler checks
that. A version that always left `pub` out would get an error at each
declaration, ending
``it should be `pub`, as the declaration is, a defect in the macro``.
It writes no doc comment, because the compiler gives the function the
declaration's.

### Mapping code to what the user wrote

`expand` returns an `Expansion`: Nomi source, and diagnostics for the
mistakes the macro found. `Source` builds the source piece by piece.
`Source.add` adds text. `Source.mapped` adds text and records the span it
was made from, a place in the user's file or in an input.
`Source.string_literal` adds a string from the input as a Nomi string
literal, so a quote or a `${` in it stays text.

The mapping is what keeps errors on code the user wrote. `bytes` maps the
result type to the declaration's `Int` and the multiplication to the body.
Declare `-> String` and the checker's error lands on the body, with a note
at the type:

```console
$ nomi check limits.nomi
error: return type mismatch: expected String, got Int
 --> limits.nomi:3:40
  |
3 | pub sizes.bytes! max_upload -> String `25 MiB`
  |                                        ^^^^^^
  = note: the return type is declared here: limits.nomi:3:32
```

Map each piece the checker might reject. Text added with `Source.add` has
no place in the user's files, so an error in it is reported as a bug in
the macro. `Source.mapped(text, span, hint: Some("..."))` adds a hint to
an error in its piece, as csvdata's ``values of `price` are of type `Int` ``.

### Reporting mistakes

When the macro finds a mistake itself, it reports it with
`Expansion.error(span, message)`, an expansion that declares nothing and
reports `message` at the span. `Body.span_at(body, start, end)` gives the
span of a part of the body, counted as `String.slice` counts, and
`Input.span_at` does the same for an input. `Declaration.error(decl,
message)` reports at the declaration's keyword, for a mistake with no
better place, such as a missing body.

`bytes` could copy the number into the code and let the checker reject
`2.5`. That gives two errors for one mistake, one for the `*` and one for
the result type. So it checks the number itself, and each mistake is one
error under the part that is wrong:

```console
$ nomi check limits.nomi
error: the number is a whole number of units: `2560 KiB`
 --> limits.nomi:3:37
  |
3 | pub sizes.bytes! max_upload -> Int `2.5 MiB`
  |                                     ^^^

error: the unit is B, KiB, MiB or GiB
 --> limits.nomi:5:39
  |
5 | pub sizes.bytes! cache_size -> Int `2 GB`
  |                                       ^^
```

### Where a macro lives

A module cannot use a macro it declares, because the compiler runs the
macro before it checks the module that uses it. So a macro lives in a
module of its own. For a macro of your own app, make one in a subdirectory
and add it:

```console
$ nomi new sizes macros/sizes
wrote macros/sizes/nomi.toml, macros/sizes/go.mod and macros/sizes/main.nomi
next: cd macros/sizes && nomi run main.nomi
```

A macro module has no program to run, so delete the `main.nomi` it wrote
and the `entry_points` line of its `nomi.toml`. Write `sizes.nomi` beside
them, and add the module to your app:

```console
$ nomi add ./macros/sizes
added sizes from ./macros/sizes (module sizes; import sizes)
```

Files under
`macros/sizes/` belong to sizes, not to your app, because that directory
has its own `nomi.toml`. To share the macro with other projects, publish
its module like any Nomi module, as
[Modules & Imports](/modules-and-imports/) describes.

### Testing a macro

`expand` is an ordinary Nomi function, so a test can call it with an
`ExpandCall` it builds and check what comes back. This test goes at the
end of `sizes.nomi`:

```nomi
/// The call `expand` gets for ``pub sizes.bytes! max_upload -> Int `text` ``.
fn max_upload(text: String) -> ExpandCall {
    at = #Span{file: "limits.nomi", line: 3, col: 37, end_line: 3, end_col: 37}

    decl = #Declaration{
        keyword: "bytes",
        name: "max_upload",
        public: True,
        params: [],
        result: Some(#TypeText{text: "Int", span: at}),
        body: Some(#Body{text, span: at, start_line: 3, start_col: 37, indent_col: 1, tag: None}),
        doc: "",
        file: "limits.nomi",
        span: at,
        name_span: at,
    }

    #ExpandCall{decl, config: Json.Null, inputs: [], sites: []}
}

test "a size is its number times its unit, and the unit is checked" {
    expansion = ByteSize.expand(max_upload("25 MiB"))
    assert expansion.source == "pub fn max_upload() -> Int {\n    25 * 1048576\n}\n"

    problems = ByteSize.expand(max_upload("25 MB")).diagnostics

    assert Iter.map(problems, fn d -> d.message) |> Iter.to_list() == [
        "the unit is B, KiB, MiB or GiB",
    ]
}
```

```console
$ nomi test macros/sizes
ok macros/sizes/sizes.nomi :: a size is its number times its unit, and the unit is checked
test result: ok. 1 passed, 0 failed
```

### More for macro authors

The [`std/macro` reference](/reference/macro/) and the spec's
[Macros section](https://github.com/nomi-language/nomi/blob/main/docs/spec.md#45-macros)
cover the rest:

- what the compiler checks an expansion against, and the hygiene rules: the
  generated code names only what it declares, what its own imports bring
  and what the declaration writes, and a helper it declares is named after
  the declaration (`price_rows`) so two declarations in one file do not
  collide ([What it answers](https://github.com/nomi-language/nomi/blob/main/docs/spec.md#what-it-answers));
- the sandbox and the budgets. A macro runs while code is checked, in the
  editor too, so it may not print, touch files or the network, or read the
  clock, and each run has a fixed budget of steps and memory
  ([How it runs](https://github.com/nomi-language/nomi/blob/main/docs/spec.md#how-it-runs));
- `ProgramCheck`, a check over every declaration of a keyword at once, and
  `Navigation`, hover, go to definition, completion and quick fixes inside
  a declaration's body
  ([Whole-module checks and the editor](https://github.com/nomi-language/nomi/blob/main/docs/spec.md#whole-module-checks-and-the-editor));
- tools: programs in the macro's module, run with `nomi tool`, that do what
  a macro may not, such as reading a database
  ([`nomi expand` and `nomi tool`](https://github.com/nomi-language/nomi/blob/main/docs/spec.md#nomi-expand-and-nomi-tool)).

The next chapter, [Formatting for a Reader](/locales-and-formatting/),
writes numbers, prices, dates and lists the way a reader's language writes
them.
