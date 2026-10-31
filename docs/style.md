# Writing Idiomatic Nomi

Style guidelines for hand-written Nomi (`.nomi`): examples, the stdlib
(`std/`) and `tests/`. `nomi fmt -w` owns *layout* (indentation, line
breaks, spacing, import grouping): code is indented 4 spaces per level and
lines break at 100 columns. This guide owns *idiom*, which construct to reach
for. Run `fmt` after editing a `.nomi` file. Where a rule below is one
`fmt` applies for you, the guide says so, so that you know not to fight it.

This is the canonical list. When a new convention is established, add it here
rather than scattering it across other docs.

---

## 1. Pipe nested calls

When a function call's result is an argument to another function call, write it
as a `|>` pipe chain instead of nesting:

```nomi
// no
Iter.to_set(Iter.map(s, f))

// yes
s
|> Iter.map(f)
|> Iter.to_set()
```

A constructor is a function call like any other, so a constructor whose
argument is another call is a nested call too:

```nomi
// no
MeteredReader.new(Reader.from_text("hello"))

// yes
"hello" |> Reader.from_text() |> MeteredReader.new()
```

The same goes for `Seed.from_int(42) |> Factory.new()` and
`Reactor.new() |> Reactor.input("input", 1)`.

**Every stage is a call.** The pipe passes its value as the first argument
of the call after `|>`, so a stage keeps its parentheses even when nothing
else goes in them: `|> Iter.to_list()`, `|> io.print()`, `|> Ok()`. A name
without parentheses is a function reference, as it is in
`Iter.map(xs, io.print)`, so `x |> io.print` is a compile error that names
the call to write. The exceptions are the keyword stages (`|> dbg`,
`|> if`, `|> case`, `|> todo`), `|> then fn v -> ...`, which applies a
lambda to the value, and `|> tap fn v -> ...`, which runs one on the value
and passes it on. A `?` after a stage, `|> parse()?`, is part of that stage. Reach for `then` for a small step no named function
covers; once the step has a name worth giving, write the function and call
it.

**Inline or stacked is your choice, and `fmt` keeps it.** Write a pipe on one
line and it stays inline; write it across several lines and it stays stacked,
each `|>` aligned with the subject. `fmt` breaks an inline chain only when it
overflows 100 columns, and never joins a stacked chain back onto one line:

```nomi
// written inline, kept inline (any stage count)
Set.insert(s, 9) |> Set.size() |> io.print()

// written stacked, kept stacked
Set.insert(s, 9)
|> Set.size()
|> io.print()
```

When `fmt` breaks an overflowing chain that is bound to a name, it moves the
chain under the binding:

```nomi
evens =
    [1, 2, 3, 4, 5, 6, 7, 8]
    |> Iter.filter(fn x -> x % 2 == 0)
    |> Iter.map(fn x -> x * 1000)
    |> Iter.to_list()
```

**Let the pipeline subject lead.** When a value is the subject flowing through
several operations, put it on its own first line and align every `|>` with it,
even when the subject is a bare name:

```nomi
s
|> Set.size()
|> io.print()
```

Inline is still fine for a short expression where the call itself is the point:
`Set.size(s) |> io.print()`. Prefer the stacked form once the chain is doing
real pipeline work, when a lambda makes a stage multi-line, or when starting
from the subject makes the data flow easier to scan. `fmt` stacks every
pipeline that has a `then` or `tap` stage: such a lambda's body ends at the
next `|>`, and a line per stage shows where. Any other lambda's body runs to the
end of its expression, so `Iter.map(xs, fn s -> String.to_int(s) |> Maybe.with_default(0))`
needs no braces.

**Lift a composite-literal seed to its own stage.** When the innermost subject
is a composite literal (a list, map, set, tuple or struct literal), give it its
own seed stage so the pipeline visibly starts from the data:

```nomi
// no: the data is buried inside the first call
Iter.to_set([1, 2, 3])
|> Set.size()
|> io.print()

// yes: the list literal seeds the chain
[1, 2, 3]
|> Iter.to_set()
|> Set.size()
|> io.print()
```

**Don't pipe when there's no nested call:**

- A plain value or literal argument stays a direct call: `Int.to_string(n)`,
  `Iter.count(s)`. A lone call is never a pipe.
- A composite literal also stays direct when there is only one operation and
  the call is the whole expression: `Iter.reduce([1, 2, 3], fn acc = 0, n -> acc + n)`.
- A nested call that is not the first argument stays nested:
  `Map.put(m, k, compute(v))`, `Cipher.decode(cipher, Cipher.encode(cipher, plaintext))`.
  `compute(v)` is a value being stored, not the pipeline subject. Reach for
  `|> then &f(a, &1)` only when the nested call is the subject and its value
  goes elsewhere than the first argument.
- A recursive call with several arguments may keep a nested first argument
  too, so that its arguments line up with the parameters they replace:
  `search(Iter.to_list(next), Set.union(seen, next), moves + 1, sizes, goal)`.
- A short nested call inside a literal stays nested:
  `#(Reverse.of(Standing.points(s)), s.team)`, not
  `#(Standing.points(s) |> Reverse.of(), s.team)`. A pipe reads well as a
  literal's whole field value, not as one short element among others.

**Operators and fields:**

- A `|>` chain can feed equality or ordering directly:
  `xs |> Iter.to_list() == [1, 2, 3]`.
- A `|>` chain can be an operand of `and` or `or` directly:
  `Iter.is_empty(run) or Iter.windows(list, Iter.count(run)) |> Iter.any(&(&1 == run))`.
  Don't bind it first: a binding runs the chain even when the other operand
  already decides the answer, and the operator would not.
- For arithmetic, concatenation and other expression-building operators, bind
  the pipeline first (`inner = xs |> Iter.map(Int.to_string) |> Iter.to_list()`),
  then build the expression from the binding.
- Pipes work in place inside struct and enum literal fields
  (`#Foo{v: x |> g() |> h()}`), so don't extract a binding just to pipe a field
  value.

## 2. Blank lines between statements

`fmt` sets a statement that spans more than one line apart from its
neighbours: a blank line goes before it, unless it opens its block, and after
it, unless it closes its block. A block's final expression counts as a
statement. Whether a statement spans lines is what `fmt` renders at the
block's indent and the 100-column width, so a call that fits on one line in a
shallow block may break, and be set apart, in a deeper one. A `case`, a nested
block, a triple-quoted string and a list, vector, set, map, tuple or struct
literal you break after its opening bracket always span lines: `fmt` keeps such
a literal one element per line (a list of numbers filled several to a line)
even when it would fit on one, so write a grid of rows one row per line and it
stays a grid. Delete the line break after the bracket to let `fmt` join a
literal that fits. The rule holds
in every block: function, lambda, test and `case` arm bodies and `if`/`else`
branches. A pipe statement is no exception: a stacked pipeline, or one `fmt`
breaks because it does not fit, is set apart, and one that fits on its line,
such as `a = c |> Int.to_string() |> String.pad_start(5)`, sits with its
neighbours. A binding `else` block is measured by its first line: a guard
whose `Some(n) = String.to_int(word) else {` fits on one line sits with its
neighbours however its block breaks, so a run of guards reads as one step. A
binding `else` with arms is laid out as a `case`, and is set apart like one.

`fmt` also puts a blank line after a block's imports. One-line statements sit
together; `fmt` keeps a single blank line you write between them, so use one to
mark a step. It removes a blank line at the top or bottom of a block:

```nomi
fn pad(generation: Int) -> String {
    text = "${generation}"
    width = String.length(text)

    if width >= 3 {
        text
    } else {
        String.repeat(" ", 3 - width) + text
    }
}
```

```nomi
s = %[1, 2, 3]

Set.size(s) |> io.print() // expect: 3

(2 in s) |> io.print() // expect: True

s
|> Iter.map(fn x -> x * 2)
|> Iter.to_list()
|> io.print() // expect: [2, 4, 6]
```

A guard, an `if` with no `else` whose block is one statement
(`if n < 0 { return 0 }`), goes on one line when the whole statement fits the
100 columns at its indent, and so does a binding `else` whose block is one
statement (`Some(n) = String.to_int(word) else { return None }`). A run of
guards then stays a run of one-line statements. `fmt` measures the line as it
writes it, so the same guard may break inside a deeper block. An `if`/`else`
whose branches are single expressions goes on one line only when it is at
most 50 columns. In each case `fmt`
joins one written across lines when it fits, and breaks one that does not.

`fmt` lays out the arms of a `case` together, in one of two ways. When every
arm fits on one line as `pattern -> body` and no arm's body is a block, the
arms sit on consecutive lines:

```nomi
fn label(n: Int) -> String {
    case n {
        0 -> "zero"
        n when n < 0 -> "negative"
        _ -> "regular"
    }
}
```

Otherwise the arms break. An arm whose body is a block keeps `-> {` on the
pattern's line, with its statements on the lines below, even when there is
only one. Every other arm puts its body on the next line, one indent in. One
blank line separates every two arms:

```nomi
fn describe(result: Result<Int, String>) -> String {
    case result {
        Ok(n) ->
            "${n}"

        Err(message) -> {
            io.print(message)
            "failed"
        }
    }
}
```

In both layouts `fmt` ignores the blank lines the source put between arms, and
a comment stays directly above its arm.

A multi-line call has a trailing comma after its last argument when it has
more than one argument, and none when it has one. `fmt` applies this.

**Declarations inside `impl` and `interface` blocks** follow the same rule as
top-level declarations: `fmt` puts a blank line between items that have bodies,
and one-line items (`host fn` declarations, `once` values, interface
requirements with no default body) may sit together as a tight group. A blank
line you write inside such a group is kept as a grouping boundary.

At top level, group related bodyless declarations tightly: `once`, `type`,
`typealias`, `host type`, `host fn`, and same-receiver `derive` runs. `fmt`
separates different declaration kinds with a blank line and keeps any blank
line you write within a kind, so use one only to mark a real grouping boundary:

```nomi
once max_retries = 3
once default_host = "localhost"

pub type Email String
pub type Coord #(Int, Int)
pub type Handler (String, String) -> Result<String, String>
pub type Expired
pub opaque type Counter Int

pub typealias Rule (String) -> Maybe<String>
pub typealias Span #{start: Int, end: Int, line: Int}
```

Declarations with bodies get a blank line between them. A bodyless declaration
with a doc comment also stands apart, so the comment visibly belongs to that one
declaration.

## 3. Order declarations in a file

Order declarations by what helps the reader build the API model first. `fmt`
owns import layout; authors choose where declarations live.

The normal file shape is:

1. imports, when needed
2. file-level `once` values
3. public types, each followed by its `impl` block, derives and interface impls
4. file-level functions: entry points first, then helpers
5. standalone named tests

A type's own operations and constants go in an `impl Type { ... }` block right
after the type, and its derives and interface implementations follow that
block:

```nomi
pub struct RetryPolicy {
    attempts: Int
    delay: Duration
}

impl RetryPolicy {
    pub once default = #RetryPolicy{
        attempts: 3,
        delay: Duration.seconds(1),
    }

    pub fn with_attempts(policy: RetryPolicy, attempts: Int) -> RetryPolicy {
        #{..policy, attempts}
    }
}

derive Equatable for RetryPolicy

impl Display for RetryPolicy {
    fn to_string(policy: RetryPolicy) -> String {
        "${policy.attempts} attempts"
    }
}
```

Type bodies are shape only: structs hold fields, enums hold variants, and
opaque, host and distinct types declare shape. A type is not a namespace for
unrelated helpers. Choose a separate file when a name only groups functions;
choose a `type` when the name should also be a value type (for example a
zero-data capability that implements an interface, is stored in an application
field, or is passed to a function). Related value types are ordinary sibling
declarations (`Days`, `Months`).

This is a house style. Keep a different order when the local narrative is
clearer, for example a tiny helper type right next to the one function that
builds it, or a `once` right above the one function that reads it.

Attached tests (`//!`) stay with the declaration they exercise, even if that
means a test appears before later functions. The ordering rule is for
independent declarations.

## 4. Naming

Types use `PascalCase`; functions, bindings and parameters use `snake_case`
(spec §4). Don't add needless name suffixes: no `_basic`, `_simple`, `_v2` or
`_new` on a file, type or function unless a real counterpart exists to
distinguish it from. A lone `foo_basic` with no `foo_advanced` is noise; call
it `foo`.

Write an acronym as a word: `Json`, `Toml`, `Uuid`, `HttpClient`, `IoError`.

A file's name is its module's name, and it is `snake_case` like every other
lowercase name: `std/message_format`, `std/code_points`, `order_lines.nomi`,
never `orderlines` or `orderLines`. The file qualifier code writes is the
same name (`order_lines.total(lines)`). A name ends in `_test` only when the
file holds tests, since `_test.nomi` is what marks a test file; a module that
helps tests run is named for what it holds, as `std/sql_testing` holds the
fake `Conn` and the conformance suite.

Don't repeat the file's name in a type the file is about. A module with one
error type calls it `Error`, and code outside writes it with the file's name:
`uuid.Error`, `random.Error`, `locale.Error`. Two modules' errors then never
collide, and `uuid.Error` says no less than `UuidError`. A module with several
error types names each for what failed: `Json.DecodeError`,
`NumberParseError`.

```nomi
import std/uuid.Uuid

fn read_id(text: String) -> Result<Uuid, uuid.Error> {
    Uuid.parse(text)
}
```

Nomi does not overload functions by argument type. When two operations would
want the same verb, put the distinction in the owner or the name.
`String.to_int(text)` and `Date.parse(text)` are fine because the owners
differ; within one owner, pick a name that describes the path, such as
`String.to_codepoints(text)`. The operator tokens `+`, `-`, `*` and `/` are
extensible only through their standard interfaces (`Add`, `Subtract`,
`Multiply`, `Divide`), with the right-hand and result types in the impl header:
`impl Add<Months, Date> for Date`.

A conversion from one value type to another is `to_<target>` on the source
type: `Int.to_float`, `Int.to_decimal`, `Float.to_int`, `String.to_int`,
`String.to_decimal`, `Int.to_codepoint`. `from_` is for building a value out
of its units, an encoding or a collection, on the type it builds:
`Instant.from_seconds`, `Uuid.from_bytes`, `Int.from_digits`,
`String.from_codepoints`, `Bytes.from_list`. A function that answers a
value of the type it takes is named for what it does, with no `to_`:
`String.trim`, `String.uppercase`, `String.fold_case`, `String.snake_case`.

A function that reads or changes text by a locale's conventions ends in
`_in` when its name without the suffix is, or would be, the same operation
by no locale's conventions: `Date.parse` reads ISO 8601 (`2024-03-15`) and
`Date.parse_in` a reader's (`15.03.24` in `de`), and `Int.parse_in` is to
`String.to_int` what `Date.parse_in` is to `Date.parse`; `String.uppercase`
is Unicode's default casing and `String.uppercase_in` the locale's;
`Money.parse_in` reads what `Money.format` writes, beside the `12.50 EUR`
its `Display` writes. A function that only means something in a locale
takes one with no suffix: every `format` and `format_*` (a value's text in
no locale is its `Display`, not a `format`), `String.join_list`,
`PluralCategory.cardinal` and `Collator.new`. Either way the locale is the
second parameter, after the value the function reads or writes, and
before the options: `Decimal.parse_in(text, locale, lenient: True)`,
`TimeUnit.format_relative(3, locale, TimeUnit.Day)`. Std follows the rule,
and a library that formats for a reader should too.

Name a function, binding or field that answers a `Bool` for what it asks. A
state or an adjective takes `is_` or `has_`: `is_empty`, `is_valid`,
`is_leap_year`, `has_children`. A verb stays bare: `Set.contains`,
`String.starts_with`, `Iter.any`, `path.matches`. A `?` after an expression
propagates a failure (§16), so it is no part of a name.

## 5. No `let`

Bindings are bare `name = expr` (optionally `name: T = expr`), never
`let name = …`. This applies to every binding shape: simple, tuple destructure
(`#(a, b) = …`), struct destructure (`#{a, b} = …`) and distinct destructure
(`Id(n) = …`). File-level values use `once name = …`.

Read binding-position `=` as match-and-bind, not assignment: the value on the
right is matched by the shape on the left, and any names the shape introduces
become immutable bindings. This is distinct from `=` in declaration defaults
(`port: Int = 8080`) and in application-field overrides
(`with App.logger = logger`), where the glyph is punctuation rather
than a match.

Use `if Pattern = expr` for a small, local refutable match where only the
success branch needs the destructured names:

```nomi
label = if Some(name) = maybe_name {
    name
} else {
    "unknown"
}
```

For more than one shape, or when exhaustiveness matters, use `case`.

Add `as name` to a pattern when the arm needs the whole value the pattern
matched, such as to pass it on. When the arm needs only fields, bind the
fields and leave the whole unnamed:

```nomi
case result {
    Ok(#Transaction{kind: .Deposit} as t) -> record(t)
    Ok(#Transaction{amount}) -> amount
    Err(msg) -> msg
}
```

Leave a binding's type off when inference settles it. That covers local
bindings, `once` values (`pub` ones included) and lambda parameters,
including an `Iter.reduce` seed:

```nomi
once upto = 400
once offsets = [#(-1, 0), #(1, 0), #(0, -1), #(0, 1)]

total = Iter.reduce(1..=upto, fn sum = 0, n -> sum + n)

lengths = Iter.reduce(words, fn acc = %{}, word -> Map.put(acc, word, String.length(word)))
```

Write the type when nothing else pins the value down, such as an empty
`Map`, `List` or `None` that no later use fixes: the checker rejects it with
"type is not locally determined" until it has an annotation
(`once routes: Map<String, Handler> = %{}`). Struct field defaults
(`port: Int = 8080`) are declarations, not bindings, and always carry their
type.

Write an empty collection as its literal: `[]`, `#[]`, `%[]` or `%{}`. The
collections have no empty constructor. Where nothing else gives the literal
its type, annotate the binding (`seen: Set<String> = %[]`).

## 6. Call style

Nomi has functions, not methods: there is no value-dot `x.method()` call, and
`x.field` is only field access. Which qualifier a call takes depends on where
the function is declared:

- **A file-level function** is called bare in its own file and file-qualified
  from another: `validate(user)`, `users.validate(user)`, `io.print(x)`.
- **A function in an inherent `impl Type { ... }` block** is called
  owner-qualified: `String.trim(s)`, `Map.get(m, key)`, `List.head(xs)`.
  File-qualifying it (`strings.trim(s)`) is a compile error whose hint names
  the owner form.
- **An interface implementation function** is called type-qualified
  (`Int.to_string(n)`), interface-qualified (`Display.to_string(x)`) or through
  a bounded type parameter (`T.to_string(x)`). Use the interface qualifier when
  the contract is the useful thing to name, or when two interfaces share a
  function name on the same type. When the value's type is known, call
  through the type: `Date.year(on)`, not `DateParts.year(on)`. Bare dispatch
  (`to_string(n)`) and file-qualified dispatch (`int.to_string(n)`) are
  errors.

Inside an `impl` block, a sibling function of the same block may be called
bare:

```nomi
impl Speech for Dog {
    fn speak(d: Dog) -> String {
        "${d.name} says woof"
    }

    fn shout(d: Dog) -> String {
        speak(d) + "!"
    }
}
```

**`io.print` takes any `Display` value; don't pre-stringify.** It dispatches
`Display.to_string` itself (the same path `${...}` interpolation uses), so write
`x |> io.print()` or `io.print(x)`, not `x |> Int.to_string() |> io.print()`
and not `io.print("${x}")`, a string that is one interpolation and nothing
else. Interpolate when the line has text around the value (`"total: ${x}"`).
That includes a value whose static type is the `Display` interface itself:
`io.print(v)` and `"${v}"` render it through the value's own impl. The one
case that stringifies before printing is feeding `+` concatenation
(`io.print("n=" + Int.to_string(n))`, which needs a `String`). `io.inspect(x)` is the parallel shorthand
for the Debug rendering and returns `Unit`. Use `dbg` (§10) to inspect a value
without breaking an expression or pipeline.

**Don't write `derive Debug` on an ordinary type; Debug is automatic.** The
compiler synthesizes a structural Debug impl for every declared type, so
`io.inspect(x)` always works. Write a hand-written `impl Debug` only to
customize a type's rendering. `derive Debug` means something only on an
`opaque` type, where it replaces the name-only `<opaque T>` rendering with the
structural one. `Display` is the opposite, opt-in, so `derive Display` and a
hand-written `impl Display` stay meaningful.

**Signatures spell the concrete type.** In an interface declaration, `self`
appears only in type position, as the placeholder for the implementing type.
It is not a value, an implicit argument or a qualifier, and there is no
`self.some_fn(x)` form. An implementation writes the actual type (`String`,
`List<T>`, `Point`, `Result<T, E>`), and so does an inherent function:

```nomi
struct Stack<T> {
    items: List<T>
}

impl Stack<T> {
    pub fn peek<T>(stack: Stack<T>) -> Maybe<T> {
        List.head(stack.items)
    }

    pub fn push<T>(stack: Stack<T>, item: T) -> Stack<T> {
        #Stack{items: [item, ..stack.items]}
    }
}

impl Display for Stack<T> {
    fn to_string(stack: Stack<T>) -> String {
        "stack of ${Iter.count(stack.items)}"
    }
}
```

So a contract function reads concretely across implementors: `String`'s
`Display` function is `fn to_string(s: String) -> String`, and `Int`'s is
`fn to_string(n: Int) -> String`. What differs between signatures is only ever a
different type: a different instantiation (`Iter.map` returns `Iter<U>`, not
`Iter<T>`), the element type (`List.head` returns `Maybe<T>`), or a plain other
type (`Comparable.compare` returns `Ordering`). See spec §13.

## 7. Doc comments and examples

Put a `///` doc comment on every `pub` declaration. Show usage with `//!`
attached tests between the doc comment and the declaration, ended by a bare
`//` line. `nomi test` runs them, and the generated stdlib reference renders
them as runnable examples. The stdlib does this throughout (`std/sets.nomi`,
`std/iter.nomi`):

```nomi
impl Set<T> {
    /// Returns a new set with `elem` added (no-op if already present).
    //! assert Set.insert(%[1, 2], 3) == %[1, 2, 3]
    //! assert Set.insert(%[1, 2], 2) == %[1, 2]
    //
    pub fn insert<T>(s: Set<T>, elem: T) -> Set<T> {
        #Set{items: Map.put(s.items, elem, True)}
    }
}
```

Keep a fenced ` ```nomi ` block inside `///` for code that is not an assertion,
such as how to implement an interface (`Iter`'s doc comment shows a custom
`each_while`). Nothing checks those blocks, so prefer `//!` whenever an
assertion can show the point.

Describe a whole file with `//#` lines at its top, in every file, not only in
`std/`. A test file may leave it out: its name says which file it tests, and
its tests' names say what they check. A plain `//` comment directly above the first declaration reads as
that declaration's comment, and `nomi fmt` keeps the two together; `//#`
attaches to nothing, so it stays the file's.

```nomi
//# Parses and evaluates the word problems of the exercise.

/// Answers a word problem.
pub fn answer(question: String) -> Result<Int, Error> {
    ...
}
```

## 8. Tests

Prefer `_test.nomi` files with explicit `test "..." { ... }` blocks for
behavior checks. A test should read like ordinary Nomi code with a small number
of direct assertions:

```nomi
test "result values can be asserted directly" {
    assert parse_id("42") == Ok(42)
    assert parse_id("nope") == Err("expected a numeric id")
}
```

Use unique full test names within a file. The enclosing `group` is part
of the full name, so repeated leaf names are fine in different groups.

A `group` is for tests that share a `clock`, `boot` or `setup`, or for
several tests that belong under one heading. Don't wrap a single test in a
group to name it: name the test.

```nomi
test "a new clock wraps past midnight" {
    assert "${Clock.new(25, 0)}" == "01:00"
}
```

Use attached tests (§7) for compact examples that belong to one declaration,
especially stdlib reference examples. Keep broader workflows and multi-case
behavior in named `test` / `group` blocks.

When an attached assertion's subject becomes multi-line, keep the assertion at
the front and prompt each continuation line:

```nomi
//! assert Iter.loop(fn n = 0 -> {
//!     if n >= 3 {
//!         break n
//!     } else {
//!         n + 1
//!     }
//! }) == 3
```

When a compact example needs setup, write the setup as ordinary prompted lines:

```nomi
//! v: Vector<Int> = #[]
//! assert Vector.length(v) == 0
```

`fmt` applies the same layout in ordinary code: a single-expression lambda
whose body is an `if` containing `break`, `continue` or `return` goes below
the lambda header in braces. A value-producing conditional lambda stays inline
when it fits; when it does not, its body goes below the header in braces too,
and a call it ends closes with `})`. A lambda body written in braces with its contents on the lines below the
`{` stays that way, even when it would fit on one line; write `fn x -> x + 1`, or
`fn x -> { x + 1 }` on one line, to let `fmt` put a short body on the header's
line.

Use `assert` for the positive shape and `refute` when the thing under test is
already a predicate. Don't wrap simple value checks in `io.inspect` or string
interpolation to produce output; assert the value itself. Don't introduce a
pipeline for a simple call-and-compare; direct equality is clearer:

```nomi
assert String.to_decimal("1.50") == Some(1.50d)
```

Use `subtests` when one claim is checked over a table of inputs: the same
assertions, rows that differ only in data. Each row then reports on its own,
and a failure names the row. Write the rows as a named binding of tuples or
structs above the statement, and bind them with a pattern that names each
column:

```nomi
test "parses ids" {
    cases = [#("42", Ok(42)), #("007", Ok(7)), #("nope", Err("expected a numeric id"))]

    subtests cases, #(text, expected) {
        assert parse_id(text) == expected
    }
}
```

When the data alone does not say what a row checks, give each row a
description column and name the row with it, so a failure reads as the case
it is:

```nomi
test "leap years" {
    cases = [
        #("year divisible by 400 is leap year", 2000, True),
        #("year divisible by 100, not divisible by 400 in common year", 1900, False),
    ]

    subtests cases, #(description, year, expected), description {
        assert is_leap_year(year) == expected
    }
}
```

Name rows with a column rather than a string built from the other columns
when the table already carries one, and leave the name out when the rendered
row says enough.

When the table's type needs one variant or struct name to settle, write the
name in the first row that needs it and leave the other rows bare, rather
than annotating the table:

```nomi
cases = [
    #("single bit one to decimal", 2, [1], 10, Ok([1])),
    #("input base is one", 1, [0], 10, Err(Error.InvalidInputBase)),
    #("input base is zero", 0, [], 10, Err(.InvalidInputBase)),
    #("negative digit", 2, [1, -1, 1, 0, 1, 0], 10, Err(.InvalidDigit)),
]
```

Annotate the table when a column is an anonymous struct, which has no name
to write, or when several columns would each need a name.

Write separate tests instead when the rows need different setup or different
assertions: a `subtests` body that branches on its row is several tests in
one. Keep a
table to one claim, and split a long one into tests by what the rows have in
common.

Write the value under test on the left of `==` and the expected value on the
right. A failed comparison of multi-line Strings prints a diff that reads the
right operand as expected and the left as actual.

Test an interactive program, one that prompts and reads in turn, with
`assert io.replay(script, main)` and a `"""` script, not with
`io.capture(input, main)` and separate input and output strings. The script
shows each answer next to the prompt it answers, so the reader follows one
conversation instead of matching two lists. Keep `io.capture` for a program
that reads its input in one go, or when the value `main` returns matters.
A program that reads nothing is checked with `io.replay` too, with a
script of its output alone.

Write the output at the closing `"""`'s column, so the literal keeps only
the indentation that is part of the output. Indent each input line four
columns past it and put one space after its `>`. Write a prompt the program
writes with `io.write` as its own output line, without its trailing space,
and the answer on the input line under it.

```nomi
test "deposit money" {
    assert io.replay(
        """
        What is the starting balance?
            > 500
        deposit:
            > 25
        new balance is 525
        """,
        main,
    )
}
```

A prompt of `> ` is output like any other: it is the line `>` at the left
edge, above the input line `    > north`. Output that is indented and starts
with `> ` would read as input; write it as `    \> text`.

A script with no input is its output, written the same way:

```nomi
test "prints the table" {
    assert io.replay(
        """
        -10.0 C |   14.0 F
         -5.0 C |   23.0 F
        """,
        main,
    )
}
```

When the value under test comes from a pipeline and the intermediate meaning is
useful, bind the pipeline result and assert the binding. The failure report
then shows a named expression:

```nomi
found =
    [1, 2, 3, 4, 5]
    |> Iter.find(fn x -> x == 3)

assert found == Some(3)
```

For one-shot checks where a binding would only name the plumbing, let the
pipeline compute the assertion subject and put `assert` or `refute` at the
head. Prefer an existing predicate or equality function (`String.contains`,
`String.equal`, `Result.is_ok`) over a throwaway lambda. When a predicate has
semantic weight or several conditions, give it a predicate's name (§4) and
assert that instead; keep `then` stages for tiny local transformations. Indent the
stages under the asserted operand, which distinguishes it from a statement-level
pipeline:

```nomi
assert "  ADA LOVELACE  "
    |> String.trim()
    |> String.lowercase()
    |> String.equal("ada lovelace")

assert values
    |> Iter.map(normalize)
    |> Iter.all(is_valid)
```

**A boot's error is the error of what it calls.** A boot returns
`Result<App, E>`. When its steps fail with one error type, such as a
database's `sql.Error`, make that `E` and end each step with `?`. A boot whose
steps fail with different types converts them before each `?` with
`Result.map_err` to a type of its own. A boot that cannot fail says `Result<App, String>` and
returns `Ok(...)`.

**Boot with no startup input when the tests need none.** A boot that reads no
startup input declares no parameter, `fn boot() -> Result<App, E>`, and its groups write
`boot server.boot()`. A boot that reads startup takes
`startup: Startup`. When most of its tests need no input, default the
parameter, `fn boot(startup: Startup = #Startup{}) -> Result<App, E>`, so those groups
write `boot server.boot()` and only the groups that test the inputs build a
Startup. The runtime still passes the real Startup to `main`'s boot, so the
default changes nothing outside tests. Leave the parameter required when every
test must decide its inputs, such as a boot that fails without a database URL.

**Groups that boot share one helper file.** Put the fakes a project's tests
install, and the `Startup` they boot with when they need one, in a test helper
file such as `test_support.nomi`. It exports the fake types and, when tests
need startup input, `pub fn startup() -> Startup`. A group passes
`test_support.startup()` to its `boot` line and installs fakes with `with`
lines in `setup`, so every test in the group runs against them. Build the
Startup with only the fields it sets; the rest default to empty:

```nomi
// test_support.nomi
import server.Mailer

pub fn startup() -> Startup {
    #Startup{env: %{"SENDER" => "test@example.com"}}
}

pub type FakeMailer

impl Mailer for FakeMailer {
    fn send(_mailer: FakeMailer, to: String) -> Result<Unit, String> {
        if to == "" {
            Err("no address")
        } else {
            Ok(Unit)
        }
    }
}
```

```nomi
// signup_test.nomi
import {
    server
    server.App
    test_support
    test_support.FakeMailer
}

group "signup" {
    boot server.boot(test_support.startup())

    setup {
        with App.mailer = FakeMailer
        "ada@example.com"
    }

    test "sends a welcome", to {
        assert server.welcome(to)
    }
}
```

A test that needs a different startup builds it from the shared one:
`#{..test_support.startup(), args: ["--dry-run"]}`. Groups do not nest; write
sibling groups, and share setup between them through a function.

**A group's lines may be written in any order.** `clock`, `boot` and `setup`
always run in that order, before each test's body, wherever they sit in the
group. `nomi fmt` places them first, in that order, so add a `setup` below an
existing test and let the formatter move it.

**Keep tests focused.** A test name should carry the intent, so avoid comments
that restate the next line. Split unrelated rules into separate tests instead
of collecting a tour of a feature in one block.

**Compiler diagnostics are tested as values.** Use `compiler.check` with a
`"""..."""` literal and assert on the diagnostics. If a fixture needs helper
functions, keep them in a file beside it in the same test-program directory.
Keep the embedded program focused on the rejected shape; when a bad expression
only needs to be referenced, prefer `dbg bad_expression` over importing
`std/io` to call `io.inspect`:

```nomi
import {
    std/compiler
    test_helpers
}

test "missing members are rejected" {
    diagnostics = compiler.check(
        """
            fn main() {
                dbg List.empty()
            }
        """
    )

    assert test_helpers.has_diagnostic(diagnostics, "type 'List' has no member 'empty'")
}
```

**Program output is tested through `compiler.run`.** Use it when stdout is the
behavior under test, such as `dbg` rendering. It returns the captured output:

```nomi
test "debug output is rendered" {
    result = compiler.run(
        """
        fn main() {
          _ = dbg 41 + 1
        }
        """
    )

    assert result == Ok(
        """
        dbg line 2: 41 + 1 = 42

        """
    )
}
```

**Hover text is tested through `compiler.hover`.** Use a hover test when the
hover text is the behavior under test: inferred signatures, doc rendering,
import visibility. Don't add type-describing comments to ordinary value tests;
assert the value, then add one focused hover test if the signature is part of
the contract. Put the marker `ˇ` inside the name whose hover is under test:

```nomi
test "once hover shows its inferred type" {
    signature = test_helpers.hover_signature(
        """
          once defaultˇ_port = 8080

          fn main() {
            Unit
          }
        """
    )

    assert signature == "once default_port: Int = 8080"
}
```

**Use `// expect:` only for intentional output examples.** Trailing
`// expect:` comments belong in runnable examples where printed output is the
behavior being shown, one expected line per comment. They are not the way to
test ordinary values.

**Tests live in numbered category folders**, `tests/NN-category/`,
discovered recursively by `nomi test` (see `tests/README.md`). A
single-file test is usually `NN-category/<name>_test.nomi`; supporting files
are plain `.nomi` files imported by those tests. Drop a new test in the right
category; no harness wiring is needed.

**A test of a build-time failure** stays a passing test that asserts
diagnostics with `compiler.check` or `compiler.check_project`. Runtime failure
behavior uses `compiler.run` or a domain API that returns an inspectable value.

**A test that exercises a syntactic form keeps that form**, even when a rule
here would rewrite it. The pipe tests in `tests/13-iterators-and-pipes/`
keep value-seeded and single-stage pipes because the pipe is what they test.
Apply §1 only where the pipe is incidental.

## 9. Imports

**`fmt` owns import layout.** It combines a file's or block's imports into one
`import { … }` block sorted with `std/` paths first, whatever blank lines sit
between them, and leaves a lone import bare. A comment inside an `import { … }`
block is kept in place; a comment line between two separate `import`
statements keeps them apart, and `fmt` combines and sorts the imports on each
side of it separately.

```nomi
import {
    std/io
    std/lists.List
    myapp/config.Config
    myapp/db.Db
}
```

Several names from one path go in one selector list,
`import std/calendar.{Date, Months}`. `fmt` merges separate `import` lines of
the same path into that form, but not two entries of one `import { ... }`
block; merge those by hand.

Use `self` only when you need both an owner (a file or an enum type) and
selected children from it. `self` inside an owner selector binds the owner as
well as the named items, so one line replaces two:

```nomi
// no
import {
    shape.Shape
    shape.Shape.{Circle, Rectangle}
}

// yes
import shape.Shape.{self, Circle, Rectangle}
```

If you need only the owner or only one member, don't add `self` for its own
sake: `import shape.Shape` and `import shape.Shape.Circle` stay as they are.

A file that re-exports some items and imports others privately writes two
statements, and `fmt` keeps them as an `import` block followed by a
`pub import` block:

```nomi
import {
    std/io
    calc.helper
}
pub import {
    std/comparable.{Comparable, Ordering}
    calc.{add, subtract as minus}
}
```

Don't write imports you don't use; the compiler rejects each unused imported
item, module, alias or `self` marker (spec §14). Dot-shorthand patterns
(`.Some(v)`) don't reference imported variant names, so don't import variants
you only match with the dot form.

An import inside a block sits at the top of that block, followed by a blank
line; `fmt` moves it there:

```nomi
fn first() -> Maybe<Int> {
    import std/maybe.Maybe as Local

    Local.Some(1)
}
```

## 10. Tracing with `dbg`

`dbg expr` prints the source line, the expression and its Debug rendering, then
returns the value:

```nomi
total = dbg subtotal + tax
```

In a pipeline, use `dbg` as a transparent stage:

```nomi
total =
    items
    |> Iter.map(price)
    |> Iter.sum()
    |> dbg
```

Keep `io.inspect(value)` for intentional program output where a Debug rendering
is part of the program's behavior. Reach for `dbg` for temporary tracing.

**`dbg`, `tap` or `then`.** The three stages answer different needs:

- `|> dbg` is a temporary look at the value. It is a warning in the editor and
  `nomi build` refuses it, so it never ships.
- `|> tap fn v -> ...` is an effect the program keeps, such as a log line or a
  progress message, run on the value without changing it. Its lambda returns
  `Unit`.
- `|> then fn v -> ...` replaces the value with the lambda's result.

```nomi
command =
    input
    |> String.words()
    |> tap fn words -> log.debug("got ${Iter.count(words)} words")
    |> parse_command()
```

Do not use `tap` to hide work that computes something: if the lambda's result
matters, it is a `then` stage or a named function.

**End a fallible stage with `?`.** Write the `?` right after the stage whose
failure it passes up, so each stage reads as one step:

```nomi
order =
    text
    |> parse()?
    |> validate()?
```

When a `then` lambda's result is what can fail, write `then?`. A `?` at the
end of the lambda's body exits the lambda, not the function:

```nomi
port =
    text
    |> String.trim()
    |> then? fn t -> parse_port(t, config)
```

**Keyword stages.** `if` and `case` can consume a piped value directly, or
prefix the stage that produces their subject:

```nomi
status
|> if Status.is_ready() { "go" } else { "wait" }

input
|> case parse_id() {
    Ok(id) -> id
    Err(_) -> 0
}
```

## 11. Thread one binding instead of inventing name ladders

Same-scope shadowing lets you refine a value in place rather than inventing
suffixed names:

```nomi
// no: invented ladder
fn normalize(name: String) -> String {
    name_trimmed = String.trim(name)
    name_lower = String.lowercase(name_trimmed)
    name_lower
}

// yes: thread the binding
fn normalize(name: String) -> String {
    name = String.trim(name)
    name = String.lowercase(name)
    name
}
```

**A rebinding that discards the old value is a bug.** If the shadowed value is
never read before the new binding takes over, the compiler reports it as a
binding that is never read:

```nomi
fn greet() {
    name = "jane"
    name = "john"
    io.print(name)
}
```

The threading idiom (`x = f(x)`) always reads the prior `x`, so it is clean.

When a value is intentionally ignored, use a discard binder: `_`, or `_name`
when a label makes the ignored value clearer. Discard binders do not enter
scope, so `_name` cannot be read later. The same holds inside a pattern: write
`fn #(_word, count) -> count`, `Some(_) -> True` or `[first, ..]`, and leave a struct
pattern's unneeded fields out (`#.Suspended{reason}`) rather than binding them.

`assert` and `refute` may stand alone as statements, since the check is the
reason the expression is there. Use a pattern assertion when a payload matters:

```nomi
assert parse_id("42")

assert Err(message) = parse_id("wat")

assert "numeric" in message
```

Inside tests, use `?` for fallible setup when the happy-path value is what
the rest of the test needs. Use a pattern assertion when the returned shape is
itself under test:

```nomi
t = Time.parse("09:30:00")?

assert Time.to_string(t) == "09:30:00"

assert Err(Error.InvalidFormat(_)) = Time.parse("bad")
```

## 12. Reach for `DateTime`, not `NaiveDateTime`, for real timestamps

`std/calendar` gives the bare name to the safe default: `DateTime` is zoned by
an IANA time zone, DST-aware, and equal only to the same instant.
`NaiveDateTime` carries its prefix as a warning. It is a wall-clock reading
without a zone, not a moment in history.

```nomi
// yes: a real moment, anchored
appointment = DateTime`2026-06-15T14:30:00-04:00[America/New_York]`

// only for wall time without a zone, which is rare
template_time = NaiveDateTime`2026-06-15T14:30:00`
```

If you find yourself writing a `NaiveDateTime` literal, check whether you want a
`DateTime` with a zone. The naive type fits recurring schedule templates,
form input before zone resolution, and naturally zone-less data such as
birthdays. It does not fit "the meeting is at 2:30pm": meetings happen in time
zones.

## 13. Keep shape, operations and interface impls in separate declarations

Type declarations own shape. Struct bodies hold only `name: Type` fields, one
per line and optionally with a default; enum bodies hold only variants; and
`type` / `host type` declarations describe an opaque, distinct or host-backed
value. A type's operations live in an inherent `impl Type { ... }` block beside
it. Interface implementations use top-level `impl Iface for Type { ... }`
blocks, whether the type is local, from another file, generic or constrained.
The header names one interface, so the body holds only that interface's
functions.

```nomi
struct Dog {
    name: String
}

impl Dog {
    fn rename(_d: Dog, new_name: String) -> Dog {
        #Dog{name: new_name}
    }
}

impl Speech for Dog {
    fn speak(d: Dog) -> String {
        "${d.name} says woof"
    }
}

impl Html for users.User {
    fn to_html(u: users.User) -> String {
        "<span>${u.name}</span>"
    }
}
```

For a generic type, put the constraints that always hold on the type
declaration. Use a function-level or impl-level `where` for extra constraints
that apply only there:

```nomi
struct Span<T> where T: Comparable {
    start: T
    stop: T
}

impl Span<T> {
    fn is_longer(a: Span<T>, b: Span<T>) -> Bool {
        a.stop > b.stop
    }
}
```

Interface functions follow the same rule for their own type parameters: declare
the parameter in the function header, then constrain it with `where`. A bare
PascalCase name does not create an implicit type parameter.

```nomi
interface Ranked<T> {
    fn item(value: self) -> T
    fn prefer<K>(value: self, lhs: K, rhs: K) -> Bool where K: Comparable
}
```

A conformance with nothing to implement (a marker interface, or one with
defaults only) is a bodyless `impl Iface for Type` declaration. Bodiless type
declarations (`pub host type Unit`, `type Expired`) stay braceless too.

## 14. Write one derive declaration per interface

Structural derivation is requested with `derive Iface for Type`. Write one
derive declaration per interface and cluster consecutive derives for the same
type without blank lines (`fmt` removes blank lines inside such a run). Put
derive options after `with`, and a `where` clause after the options.

```nomi
type Off

derive Comparable for Off
derive Equatable for Off
derive Hashable for Off

struct Box<T> {
    value: T
}

derive Display for Box<T> where T: Display

struct Account {
    first_name: String
    age: Int
}

derive ToJson for Account with #ToJson.Options{rename_all: Json.Case.Camel}
derive FromJson for Account with #FromJson.Options{rename_all: Json.Case.Camel}
```

A `derive` must sit in the same file and scope as the type's declaration, since
it needs the declaration's fields or variants; a derive for a type from another
file is rejected. `Debug` never needs a derive on a non-opaque type (§6).

## 15. Boot builds the application value

`boot` lives in the entry file, beside `main`, and takes no parameter or one
`Startup`. Give the application struct at most one `Context` field, and build
it in boot from `Context.root()`, or derive a tighter one there:

```nomi
pub struct Config {
    port: Int = 8080
    context: Context
}

pub fn boot() -> Result<Config, String> {
    Ok(#Config{context: Context.root()})
}
```

Make `boot` and the struct it returns `pub` when tests name the boot.

Name the application type freely, and read its fields by naming it:
`Config.port` and `Config.context`. A differently named Context field, such as
`execution`, is read as `Config.execution`. A file that reads a field imports
the type as it would any other.

Put `with` lines at the top of the block they govern where practical, so the
reader sees the replaced fields before the code that runs under them. Write one
`with` line per field:

```nomi
fn import_quietly() {
    with Config.logger = Silent
    with Config.store = #FakeStore{}

    run_import()
}
```

A `with` lasts to the end of its block. When only part of a function should
run under it, move that part into a helper function and put the `with` lines at
the top of the helper. Use a bare block statement only when a helper would be
ceremony.

Startup environment and arguments are explicit inputs. Configuration helpers
that build the whole application receive `startup` explicitly. `defer` in
`boot` itself runs at application shutdown; `defer` in a helper runs when that
helper returns.

## 16. Pick the tool by what happens on failure

Five constructs take a value apart when it might not have the shape you want.
Choose by what the failure path does:

- **`?`** passes the error up unchanged. Use it when the function returns a
  `Result` or a `Maybe` and the caller should handle this step's failure as
  it is. In a pipe, write it after the stage: `text |> parse()? |>
  validate()?`.
- **`!`** traps. Use it when a failure would be a bug, not something to
  handle (§28).
- **A binding `else`** (`Pattern = value else { ... }`) handles or replaces
  one step's failure in place: it returns a different error, skips a loop
  item, or supplies a fallback, and the success path continues unindented.
- **`case`** when both outcomes continue with work of their own.
- **`if Pattern = expr`** when only the success branch needs the names and a
  miss does nothing.

```nomi
// ?: the caller gets load's error as it is
user = load(id)?

// else: the error is replaced with one that says which user
Ok(user) = load(id) else {
    Err(.NotFound) -> return Err("no user ${id}")
    Err(e) -> return Err("loading user ${id}: ${e}")
}

// else: a fallback stands in for the missing value
Some(email) = user.email else { "none" }

// else: skip what does not parse
Iter.each(lines, fn line -> {
    Ok(entry) = parse(line) else { continue }
    record(entry)
})

// case: both outcomes do work
case load(id) {
    Ok(user) -> greet(user)
    Err(e) -> log_failure(e)
}

// if: only a match does anything
if Some(email) = user.email { send(email) }
```

Prefer a binding `else` to a `case` whose failure arm only leaves: the
`case` would nest the whole success path one level in. Prefer `?` to an
`else` whose arm returns the same error unchanged
(`Err(e) -> return Err(e)`).

To turn a missing value into an error, use a binding `else` when the value
is bound for the lines that follow, and `Maybe.to_result` with a `?` after it
when the lookup is one stage of a pipe. Name the variant with its enum in
`to_result`: nothing at that position fixes the error type, so `.NotFound`
alone cannot be resolved there.

```nomi
// bound for later lines
Some(user) = Map.get(users, id) else { return Err(.NotFound) }

// one stage of a pipe
count =
    word
    |> String.trim()
    |> String.to_int()
    |> Maybe.to_result(Error.NotANumber)?
```

## 17. Leave out a struct literal's type name where the context names it

Every struct literal starts with `#`. `#{...}`, one with no type name after
the `#`, builds the struct its position expects (spec, *Target-typed
construction*), so where an annotation, a parameter, a field or a return type
already names the struct, write `#{...}` rather than `#Point{...}`:

```nomi
ada = #Person{name: "Ada", address: #{street: "1 Main", city: "Bath"}}

fn origin() -> Point {
    #{x: 0, y: 0}
}
```

Write the type name anyway when a reader cannot see the expected type from
the literal's own line: an argument to a function defined far away, an
element deep inside a nested call, or a literal whose struct shares field
names with another struct the reader might expect. `#Address{...}` at the
top of an expression also says what is being built before the fields do, so
keep it on an unannotated binding (`home = #Address{...}`), where `#{...}`
would make an anonymous struct instead.

## 18. Use a tuple for a local pairing and a struct once it travels

Use a tuple, `#(a, b)`, for a small, local pairing whose positions are
obvious: a function returning two values, a map entry. Switch to an anonymous
struct, `#{x: 1, y: 2}` (or a struct), once a slot is updated, or read by
position far from where the tuple was built. Both start with `#`, the symbol
of the indexed and product shapes, which a vector shares (`#[1, 2]`); the
hashed shapes, maps and sets, start with `%` (`%{"a" => 1}`, `%[1, 2]`). A
named field reads better than `.1`, and an anonymous struct already supports
a spread update, which a tuple does not: there is no
`Tuple.update`, because its result type would depend on a literal index.

```nomi
fn divide(x: Int, y: Int) -> #(Int, Int) {
    #(x / y, x % y)
}

fn step(point: #{x: Int, y: Int}) -> #{x: Int, y: Int} {
    #{..point, y: point.y + 1}
}
```

To change part of a nested value inside an update, write the bare `..`
(`#{..user, address: #{.., city: "NYC"}}`) rather than repeating the path as a
base (`#{..user.address, city: "NYC"}`); write a literal without `..` only
when the field gets a whole new value.

## 19. Use a codepoint literal for codepoint work and a string for text

A codepoint literal (`'a'`) is a `Codepoint`, not a character of text. Reach
for it when the code works at the codepoint level: enumerating ASCII
(`'a'..='z'`), scanning `String.to_codepoints` output, or matching delimiters
in a `case`. Write `'a'` rather than `Int.to_codepoint(97)?`: the literal
is infallible and says which character it is.

```nomi
fn is_delimiter(cp: Codepoint) -> Bool {
    case cp {
        ',' -> True
        ';' -> True
        '\t' -> True
        _ -> False
    }
}
```

Keep text in strings, a one-character one included: `String.starts_with(s,
"#")`, not a comparison against `'#'`, and `"é"`, which has no codepoint
literal at all. Converting back and forth (`Codepoint.to_string('a')`) is a
sign the value wanted to be a string.

## 20. Stub unwritten code with `todo`

When a signature is settled and its body is not, write `todo` with a reason
rather than a value that happens to type-check:

```nomi
fn parse(text: String) -> Header {
    todo "parse the header"
}
```

A made-up `#Header{name: "", size: 0}` runs and returns a wrong answer that
nothing flags; `todo` stops the program at the line that is missing, the editor
lists it as a warning, and `nomi build` refuses to ship it. Give a reason when
the next step is not obvious from the signature, and keep it to what is left to
do. Use `todo` while writing code, not as a permanent marker for a case that
cannot happen: such a case is better shaped out of the types, and where the
types cannot say it, `unreachable "reason"` states the invariant (§28). One
that can happen deserves a real answer or an `Err`.

## 21. Read a field with `.name`, not `fn x -> x.name`

Where a function only reads a field, pass the field accessor (spec, *Field
Accessors*). It says the one thing the lambda says, without a parameter name
to invent:

```nomi
names = users |> Iter.map(.name) |> Iter.to_list()

youngest_first = Iter.sort_by(users, .age)

cities = users |> Iter.map(.address.city) |> Iter.to_list()
```

Keep the lambda when its body does more than read fields: a computation
(`fn u -> u.age + 1`), a call (`fn u -> String.uppercase(u.name)`), or a condition
(`fn u -> u.age > 18`). Don't pipe into an accessor; read the field from the
value: `user.name`, not `user |> .name`, which is an error.

A tuple's elements are read the same way, `.0` and `.1`, when the tuple was
built a line or two above, where the reader can see what each part is:

```nomi
message |> Iter.zip(zigzag(rails)) |> Iter.sort_by(.1) |> Iter.map(.0)
```

When the tuple was built far from where it is read, such as in another
function or a `once`, take it apart in the lambda instead, so the names say
what the parts are: `Iter.map(roster, fn #(name, _grade) -> name)`.

## 22. Pass a constructor, not `fn x -> Some(x)`

Where a function only wraps its argument, pass the constructor itself (spec,
*Constructors as Function Values*): a positional variant (`Some`, `Ok`,
`Shape.Circle`) or a distinct type that wraps a value (`Id` for
`type Id Int`). The lambda says the same thing with a parameter name to
invent:

```nomi
ids = rows |> Iter.map(.id) |> Iter.map(UserId) |> Iter.to_list()

somes: List<Maybe<Int>> = Iter.map(ns, Some) |> Iter.to_list()

labelled = Result.map_err(result, ParseError)
```

Keep the lambda when it does more than wrap: a computation inside the
constructor (`fn n -> Id(n + 1)`), a struct-shaped variant, which has no function
value (`fn w -> #Shape.Rect{w: w, h: w}`), or a positional variant over a tuple
whose parts arrive as separate arguments.

## 23. `return` is for leaving early

A block's last expression is its value, so a function or lambda ends with
the value, not `return value`. Keep `return` for an exit before the end:

```nomi
fn clamp(n: Int) -> Int {
    if n < 0 { return 0 }
    if n > 100 { return 100 }
    n
}
```

`fmt` applies this for you. It removes a `return` that is the last thing a
function, lambda or test body does, including the last expression of each
branch of a tail `if` and each arm of a tail `case`; a brace value such as
`return #{..p, x: 0}` becomes `#{..p, x: 0}`. A bare `return` at the end of a
`Unit` body goes too when an expression statement comes before it. In a test
body, a tail `if` or `case` keeps its `return value`s, since its branches'
values need not share a type there.

A bare `return` that `fmt` leaves at the end of a body, alone in it, after a
binding, or carrying a comment, is a compiler error, as is a final
`if done { return }`. Delete it; write `todo` in a body you have not written
yet.

## 24. Read a distinct's value by destructuring

A distinct is read with the pattern that mirrors its construction:
`Balance(n) = balance`, a `case` arm, or a parameter (`fn cents(Balance(n)):
Int`). Calling the inner type's name is not a conversion, so `Int(balance)`
is an error. The pattern names the distinct, so changing `type Balance Int`
to `type Balance Decimal` leaves each one correct and only retypes `n`.

When other code reads the value in many places, give the type an accessor in
its own file and call that:

```nomi
type Balance Int

impl Balance {
    pub fn cents(Balance(n)) -> Int {
        n
    }
}
```

An opaque distinct needs one, since code outside its file cannot destructure
it.

## 25. Join arms with one body by `or`

Arms that answer the same thing are one arm with alternatives:

```nomi
case cp {
    ' ' or '(' or ')' or '-' -> True
    _ -> False
}
```

not one arm per value repeating `-> True`. Put the `or` where the arms
differ: `Some(.Equilateral or .Isosceles) -> True` rather than
`Some(.Equilateral) or Some(.Isosceles) -> True`. Keep separate arms when
their bodies only happen to agree today and are expected to diverge.

## 26. Total with `Iter.sum`, not a `reduce` from zero

A fold that starts from the empty sum and adds each element is `Iter.sum`:

```nomi
total = prices |> Iter.map(.cents) |> Iter.sum()
```

not `Iter.reduce(fn total = 0, n -> total + n)`, which spells out the starting
value and the step the type's `Summable` and `Add` impls already name. Keep
`Iter.reduce` when the fold does more than add (`total + n * weight`), starts
from another value, or breaks early.

A fold that multiplies from 1 is `Iter.product` for the same reason, and a
fold that multiplies one value by itself is `Int.pow` or `Decimal.pow`:
`Int.pow(10, zeros)`, not `Iter.reduce(1..=zeros, fn n = 1, _ -> n * 10)`.

## 27. Keep a fold's states with `Iter.scan` or `Iter.map_reduce`

A fold whose every intermediate state is wanted is `Iter.scan`, and a map that
threads a state from one element to the next is `Iter.map_reduce`:

```nomi
balances = deposits |> Iter.scan(fn balance = opening, amount -> balance + amount)

#(rows, _width) =
    lines
    |> Iter.reverse()
    |> Iter.map_reduce(fn width = 0, line -> {
        width = Int.max(width, String.length(line))
        #(String.pad_end(line, width), width)
    })
```

not an `Iter.reduce` whose accumulator is a `#(state, list)` pair that conses
each result and is reversed afterwards. Use `scan` when the outputs are the
states themselves, and it stays lazy, so it can run over an unbounded source
under a `take`. Use `map_reduce` when each element has its own output and
the state only carries what the next one needs. Keep `Iter.reduce` when only
the final state is wanted.

A fold whose step can fail is `Iter.try_reduce(rolls, Game.new(), Game.roll)`,
which stops at the first `Err`, not an `Iter.reduce` with `?` on a `Result`
accumulator, which visits every element and whose `?` leaves only the lambda.

A fold's starting value goes where its callback is written. A lambda carries
it as its first parameter's default; a named function is passed itself, with
the starting value as `from:`:

```nomi
total = Iter.reduce(orders, add_order, from: 0)
```

not `Iter.reduce(orders, fn total = 0, o -> add_order(total, o))`, a lambda
that only passes its parameters on. A capture is passed the same way, with
`from:`: `Iter.reduce(counts, &Map.merge_with(&1, &2, Int.add), from: %{})`. `Iter.loop` takes a named step the same
way, `Iter.loop(step, from: start)`.

## 28. Return `Maybe` for data, trap for a broken promise

When a function you write cannot give the answer asked for, decide by who
could have known (spec §17, *Traps, `Maybe` and `Result`*):

- Return `Maybe` or `Result` when the answer depends on data the caller does
  not control or cannot cheaply check: a lookup that may miss, a parse, input,
  a file, a position that may legitimately fall off the edge.
- Trap when the caller broke a promise it could have checked: an index it
  computed, a divisor it chose, a count that must not be negative, a range
  whose bounds it picked (`Generator.int(6, 1)`). A trap reports a bug;
  nothing in the program catches it.
- Give every trapping function a total way around it: a sibling that returns
  `Maybe`, or a cheap check the caller can run first.

Write the function once, returning a `Maybe` or a `Result`, as std's `get`
does. A caller that knows the call cannot fail writes a postfix `!` after it,
`Vector.get(v, i)!`, which answers the value and traps when the call fails.

```nomi
// the index comes from data: the miss is an answer
case Vector.get(row, column) {
    Some(cell) -> cell
    None -> blank
}

// the index is within bounds by construction: a miss is a bug
middle = Vector.get(sorted, Vector.length(sorted) / 2)!
```

Don't return a `Maybe` whose `None` every caller must unwrap with an
"impossible" arm: that arm is untested code, and it hides the bug a trap would
report at its line. Don't trap on data from outside the program either; a
missing key in a config file is something to report, not a crash.

Use `!` when a failure would be a bug and the expression itself explains
it: constant arguments (`Date.new(2024, 1, 1)!`), a key taken from the map
itself, an index the code computed in range, input already validated. Its
trap quotes the expression and shows the error, so the reader of the trap
needs nothing more:

```nomi
fn first_of_january(year: Int) -> Date {
    Date.new(year, 1, 1)!
}
```

When a `Maybe` or a `case` arm can only miss because of an invariant the
reader cannot see from the call, write a binding `else` with `unreachable` and
the invariant as its reason. A made-up default would hide the bug instead:

```nomi
// every student is in Student.variants(), so the search cannot miss
fn position(student: Student) -> Int {
    Some(i) = Student.variants() |> Iter.find_index(&(&1 == student)) else {
        unreachable "every student is listed"
    }
    i
}
```

`Maybe.with_default(0)` in its place answers 0 for a student someone forgot
to list, and nothing flags it. The reason is the claim a reader checks, so
state the invariant, not the symptom: "every student is listed", not "not
found". Never use either for data from outside the program: an
`unreachable` or a `!` after parsing a line of input claims something the
program does not control, and a failure that can really happen is a `Maybe`
or a `Result` to handle.

## 29. Take a vector apart with a pattern when its shape decides

When the code branches on a vector's length or reads its first or last
elements, match it with a vector pattern instead of `Vector.length` and
`Vector.get(...)!`. The pattern says which shapes the code handles, and the
compiler checks that it handles them all:

```nomi
fn describe(v: Vector<Int>) -> String {
    case v {
        #[] -> "empty"
        #[only] -> "just ${only}"
        #[first, .., last] -> "${first} to ${last}"
    }
}
```

Keep `Vector.get(...)!` and `Vector.get` for an index that comes from arithmetic,
such as a grid's row and column. A set pattern tests membership, so reach
for one when an arm needs several elements present at once
(`%["admin", "owner", ..]`) or binds the rest; to test one element,
`Set.contains` is shorter.

## 30. Test membership with `in`

Every collection answers membership, and `x in c` asks it: a set, a map (a
key), a range, a list, a vector, bytes and a string. Write `name in
reserved`, not `List.contains(reserved, name)` or `Contains.contains(reserved,
name)`, for a Bool test:

```nomi
if name in reserved {
    Err("${name} is reserved")
} else {
    Ok(name)
}
```

not `Iter.any(reserved, fn r -> r == name)`, which spells out the comparison
`in` makes. Keep `Iter.any` for a predicate other than `==`, and
`Iter.contains` for a lazy pipeline, which has no `Contains` impl. A
predicate that only tests membership needs no lambda:
`Iter.reject(&(&1 in seen))`. Name the function (`Set.contains`) only where
a function value is wanted. A `List`, `Vector`, `Bytes` or `Iter` lookup is
a linear scan, so a value looked up repeatedly belongs in a `Set`: convert
once with `Iter.to_set` and test that.

A bounds check is a range membership test too: `not square in 1..=64`, not
`square < 1 or square > 64`. The range states the valid values once, and its
`..` or `..=` says whether the upper bound is one of them.

## 31. Write generated code a reader can trust

These rules are for the author of a tool that generates Nomi code (`nomi
tool`), such as sqlkit's `generate`.

- **Write files `nomi fmt` leaves alone.** A reader reviews generated code
  in a diff, and a formatter pass that rewrites it every time hides the
  change that matters. Lay the code out as the formatter does.
- **Say what made the file.** Start each file with a comment that names the
  tool and its inputs and says not to edit it, and record a checksum of the
  inputs there: `// inputs sha256: ...`.
- **Fail before writing.** Check the inputs first, report each problem at
  its file and line, `db/queries/users.sql:12:5: ...`, and write nothing when
  there is one, so a half-written set of files never reaches the checker.
- **Offer `--check` and a test.** `--check` writes nothing and fails when a
  file is not what the tool would write, for an automated check. A generated
  test that computes the inputs' checksum again and compares it with the
  header's makes a plain `nomi test` notice a forgotten run.

## 32. Sort by several keys with one tuple key

Tuples compare element by element, so a sort by several keys is one
`Iter.sort_by` whose key is a tuple of them, most significant first. Wrap a
key in `Reverse.of` (`std/reverse`) to sort it descending; it works for any
`Comparable` key, and reads as intent where negating a number reads as
arithmetic:

```nomi
// most points first, then by name
table = Iter.sort_by(standings, fn s -> #(Reverse.of(s.points), s.team))
```

Don't chain stable sorts, `|> Iter.sort_by(.team)` and then
`|> Iter.sort_by(Direction.Descending, .points)`: the reader has to know the
sort is stable and read the keys bottom up. To sort a whole list descending,
pass `Direction.Descending`. `Iter.sort_with` and `Ordering.chain` remain for
a comparator that is not a key, such as one that compares by a function of
both values.

## 33. Use `typealias` only to shorten a long anonymous shape

A `typealias` is another spelling of its target, with no identity of its own.
Use one to shorten a long anonymous shape that signatures would otherwise
repeat: an anonymous struct, a function type, a long tuple.

```nomi
typealias Rule (String) -> Maybe<String>
typealias Span #{start: Int, end: Int, line: Int}
```

When the thing deserves a name, a domain concept that functions take and
return, declare a struct or a `type` instead. A `type` is checked as its own
type, and a struct names its fields. An alias of a named type
(`typealias UserList List<User>`) only hides what the reader would see by
writing `List<User>`. An alias takes no type parameters, and no impl, derive
or qualified call goes through one.

## 34. Write a typed literal of fixed text with backticks

A typed literal whose text is fixed uses backticks. The compiler runs its
handler when it checks the program, so a bad literal is a compile error at the
literal, and a good one is the value itself, with no `?`.

```nomi
// yes: checked when the program compiles
release = Date`2026-05-04`

// no: built at run time, and the Result needs unwrapping
release = Date"2026-05-04"?
```

Use double quotes for a literal that interpolates (`Date"2026-${month}-04"`),
or whose handler has an effect and so cannot run at compile time; the compiler
says when that is the case. A test that checks a bad literal's `Err` at run
time keeps double quotes too, since a backtick literal with that text would
not compile.

## 35. Write a `case` of conditions with no subject

A `case` whose arms all test conditions matches nothing, so it has no
subject:

```nomi
case {
    count < 10 -> Err(.TooFewDigits)
    count == 10 -> Ok(digits)
    _ -> Err(.TooManyDigits)
}
```

not `case digits { _ when count < 10 -> ... }`, where every arm matches
the subject with `_` and only the guards decide. Keep the subject when an
arm's pattern reads it, and write a condition there as that arm's `when`
guard.

An `if` chain that picks a value from three or more branches is the same
choice, so it is this `case` too:

```nomi
size = case {
    bytes < 1_024 -> "${bytes} B"
    bytes < 1_048_576 -> "${bytes / 1_024} KB"
    _ -> "${bytes / 1_048_576} MB"
}
```

not

```nomi
size = if bytes < 1_024 {
    "${bytes} B"
} else if bytes < 1_048_576 {
    "${bytes / 1_024} KB"
} else {
    "${bytes / 1_048_576} MB"
}
```

A plain `if`/`else` of two branches stays an `if`, and so does a chain
whose branches run statements for their effects rather than produce a
value.

## 36. Write bit operations with the operators

Mask, combine and shift Ints with `&&&`, `|||`, `^^^`, `~~~`, `<<<` and
`>>>`, not with the `Int.bitwise_*` and `Int.shift_*` functions:

```nomi
low = byte &&& 0x7F

value = value <<< 7 ||| low
```

not `Int.bitwise_or(Int.shift_left(value, 7), Int.bitwise_and(byte, 0x7F))`.
The functions are for passing as values (`Iter.reduce(flags, Int.bitwise_or,
from: 0)`). The shifts and `&&&` bind like `*`, so a shift count that is a sum
or product takes parentheses: `byte >>> (7 - i) &&& 1`.

## 37. Negate with `!=`, `refute` and `Iter.reject` before `not`

`not` takes everything down to `==`, so `not a == b` reads as `a != b` and is
best written that way. An assertion that something is false is `refute x`,
not `assert not x`. A predicate passed to `Iter.filter` only to be negated is
`Iter.reject`:

```nomi
fresh = candidates |> Iter.reject(&(&1 in seen))
```

not `Iter.filter(fn c -> not c in seen)`. Elsewhere a negated
call reads well as a `not` pipe stage when the value is already flowing
through a pipeline (`name |> String.trim() |> not String.is_empty()`), and as
a plain `not f(x)` otherwise. A capture's body cannot start with `not`; when
`Iter.reject` does not fit, write `&(not f(&1))`.

## 38. Test a match with `is`, bind with `if Pattern = x`, branch with `case`

When only whether a value matches matters, write `value is Pattern`, not a
`case` with a `True` arm and a `_ -> False` arm:

```nomi
fn is_isosceles(sides: #(Float, Float, Float)) -> Bool {
    kind(sides) is Some(.Equilateral or .Isosceles)
}
```

A predicate that only tests a pattern needs no function of its own: pass a
capture, `Iter.filter(&(&1 is .Item(_)))`, or `Iter.reject(&(&1 is None))`.
When the branch that matched uses the payload, `is` cannot help, since it
binds nothing: write `if Some(n) = x { ... }` when only the match continues,
and `case` when every outcome does, or when the arms answer more than
`True` and `False`. An equality test against one value stays `==` (`state ==
.Open`); `is` reads better once the pattern has a payload, a wildcard or an
`or` (`state is (.Open or .Paused)`).
