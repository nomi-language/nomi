# Writing Idiomatic Nomi

These rules say which of several legal forms to choose when you write Nomi,
and why. The standard library follows them.

The [specification](spec.md) says what the language does, and `nomi fmt`
owns layout (§1). Each rule ends with the sections of the specification that
define the features it names and the pages of the tour that teach them.

## Files and layout

### 1. Let `nomi fmt` own the layout

Run `nomi fmt -w` after editing a `.nomi` file, or let the editor format on
save. Don't line code up by hand or fight a break `fmt` chose.
[Formatting](/tooling/formatting/) says what it does. It leaves these
choices to you:

- **A pipe inline or stacked** (§7).
- **A blank line between one-line statements**, which marks a step.
- **A literal broken after its opening bracket** stays one element per line
  even when it would fit. Delete that line break to let `fmt` join it.
- **A lambda body below its `->`**, closed by `end`, stays there. Write
  `fn x -> x + 1` to put a short body on the header's line.
- **A blank line within a run of one-line declarations** (`once`, `type`,
  `host fn`), which marks a group. Use one only at a real boundary.

### 2. Order declarations in a file

Put first what a reader needs to understand the rest:

1. imports
2. file-level `once` values
3. types, each with its functions in its body, followed by its derives and
   interface impls
4. file-level functions: entry points first, then helpers
5. tests

A `once` that describes a type (`Float.pi`, `RetryPolicy.default`) goes in
the type's body, so a caller reaches it through the type. A file-level `once`
is for a value that belongs to the file, such as a lookup table its
functions share:

```nomi
pub struct RetryPolicy
    attempts: Int
    delay:    Duration

    pub once default = RetryPolicy{
        attempts: 3,
        delay:    Duration.seconds(1),
    }

    pub fn with_attempts(policy: RetryPolicy, attempts: Int) -> RetryPolicy
        {..policy, attempts:}
    end
end

derive Equatable for RetryPolicy

impl Display for RetryPolicy
    fn to_string(policy: RetryPolicy) -> String
        "${policy.attempts} attempts"
    end
end
```

Keep a different order when it reads better, such as a small helper type
beside the one function that builds it. An attached test (`//!`) stays with
the declaration it exercises (§49).

### 3. Imports

Import a file for its file-level functions and a type by name. With
`import std::io`, each `io.print(x)` shows where `print` comes from. With
`import std::calendar.Date`, each `Date.parse(text)` says which type it works
on, and `calendar.Date` is not repeated at every use.

```nomi
import
    std::calendar.{Date, Months}
    std::io
    myapp::config.Config
end
```

Use `self` when you need both an owner and names from it, so one line
replaces two:

```nomi
// no
import
    shape.Shape
    shape.Shape.{Circle, Rectangle}
end

// yes
import shape.Shape.{self, Circle, Rectangle}
```

Don't import a variant you only write with a dot (`.Some(v)`, `.Circle{..}`),
since that form names no import.

Where two files share a short name, or a declaration has it, import the
directory above them and write the path at the use. The path says which file
it is, and an `as` alias is one more name to look up:

```nomi
// no
import
    db::notifications as db_notifications
    jobs::notifications as job_notifications
end

// yes
import
    db
    jobs
end

fn pending() -> Int
    db::notifications.pending() + jobs::notifications.pending()
end
```

A directory import also reaches several files with one line: `import
views::admin`, then `admin::users.index(rows)` and
`admin::reports::daily.show()`. To reach one file whose short name is free,
import the file.

See spec §14 *Import forms*, spec §14 *Short names* and spec §14 *Directory
imports*; tour: [Modules & Imports](/tour/modules-and-imports/#import-syntax).

## Names and bindings

### 4. Naming

The checker enforces case and the `?` at the end of a function that returns
`Bool`. These rules cover the rest.

- **No suffix without a counterpart.** A lone `foo_basic` with no
  `foo_advanced` is `foo`. The same goes for `_simple`, `_new` and `_v2`.
- **An acronym is a word**: `Json`, `Uuid`, `HttpClient`, `IoError`.
- **A file's name is split into words**: `order_lines.nomi`, not
  `orderlines.nomi`. It ends in `_test` only when the file holds tests. A
  file that helps test another is named `testing`, below it:
  `std::sql::testing`.
- **A type doesn't repeat its file's name.** A file with one error type calls
  it `Error`, and other files write `uuid.Error` or `random.Error`. A file
  with several names each for what failed, such as `NumberParseError`.
- **A predicate is named for what it asks.** A state or an adjective is the
  bare word: `empty?`, `leap_year?`, not `is_empty?`. A possession keeps
  `has_`: `has_children?`. A verb stays a verb: `Set.contains?`,
  `String.starts_with?`.
- **A `Bool` value takes a `?` when it reads as a question**:
  `near_x? = rock.x > ship.x - 50`, not `is_near_x`.
- **Two operations that want one verb differ by owner or by name**, since
  functions are not overloaded: `String.to_int(text)` and `Date.parse(text)`,
  and within one owner `String.to_codepoints(text)`.

```nomi
import std::uuid.{self, Uuid}

fn read_id(text: String) -> Result<Uuid, uuid.Error>
    Uuid.parse(text)
end
```

See spec §2 *Naming Conventions* and spec §7 *No Overloaded Functions*.

### 5. Leave a binding's type off when inference settles it

This covers local bindings, `once` values, lambda parameters and the
starting value of an `Iter.reduce`. The value already says the type:

```nomi
once upto    = 400
once offsets = [(-1, 0), (1, 0), (0, -1), (0, 1)]

total = Iter.reduce(1..=upto, 0, fn sum, n -> sum + n)

lengths = Iter.reduce(words, {}, fn acc, word -> Map.put(acc, word, String.length(word)))
```

Write the type where the value alone does not settle it, as with an empty
literal, a `None`, or an `Ok` or `Err`, which says half of its `Result`:
`seen: Set<String> = []`. The checker asks for it.

A struct field or a parameter with a default follows the same rule:
`misses = 0` and `mode = WriteMode.Replace` need no type. Keep the type on a
public one whose default is a call, such as `limit: Int = default_limit()`,
so a reader sees it without looking up the function.

See spec §5 *Annotations and local inference*, spec §4 *Field types from
defaults* and spec §7 *Parameter types from defaults*; tour: [Bindings &
Expressions](/tour/bindings-and-expressions/#type-annotations).

### 6. Thread one binding instead of inventing name ladders

Bind a name again to refine its value, rather than inventing a suffix for
each step:

```nomi
// no
fn normalize(name: String) -> String
    name_trimmed = String.trim(name)
    name_lower = String.lowercase(name_trimmed)
    name_lower
end

// yes
fn normalize(name: String) -> String
    name = String.trim(name)
    name = String.lowercase(name)
    name
end
```

Steps this short read better still as one pipe (§7). Rebinding is for steps
with other work between them.

Ignore a value with `_`, or with `_name` when the name helps the reader:
`fn (_word, count) -> count`, `Some(_) -> True`. In a struct pattern, leave
out the fields you don't need and end with `..`. A parameter the body ignores
is its type alone when the type says enough: `fn health(Request) -> Response`,
not `fn health(_request: Request) -> Response`.

See spec §6 *Shadowing and redeclaration*, spec §2 *Discard names* and spec
§7 *Parameter Destructuring*; tour: [Bindings &
Expressions](/tour/bindings-and-expressions/#bindings).

## Calls and functions

### 7. Pipe nested calls

When a call's first argument is another call, write a `|>` pipe, so the steps
read in the order they run:

```nomi
// no
Iter.to_set(Iter.map(s, f))

// yes
s
|> Iter.map(f)
|> Iter.to_set()
```

A constructor is a call like any other:
`"hello" |> Reader.from_text() |> MeteredReader.new()`, not
`MeteredReader.new(Reader.from_text("hello"))`.

**Let the subject lead.** Put the value that flows through the pipe first,
on its own line in a stacked pipe. This matters most when it is a list, map
or struct literal, which would otherwise be buried inside the first call:

```nomi
// no
Iter.to_set([1, 2, 3])
|> Set.size()
|> io.print()

// yes
[1, 2, 3]
|> Iter.to_set()
|> Set.size()
|> io.print()
```

**Stack a long pipe.** Put four or more stages on several lines, and any pipe
with a lambda that takes several. A short one may stay inline:
`Set.size(s) |> io.print()`.

**Fold in a binding used once.** A name that only carries a value to the next
call is a stage of the pipe:

```nomi
// no
fn longest(text: String) -> Option<Int>
    words = String.words(text)
    lengths = Iter.map(words, String.length)
    Iter.max(lengths)
end

// yes
fn longest(text: String) -> Option<Int>
    text
    |> String.words()
    |> Iter.map(String.length)
    |> Iter.max()
end
```

Keep the binding when its name tells the reader something the call does not.

**Don't pipe without a nested call.** These stay as they are:

- a lone call: `Int.to_string(n)`, `Iter.count([1, 2, 3])`;
- a nested call that is not the first argument: `Map.put(m, k, compute(v))`;
- a recursive call whose arguments line up with its parameters:
  `search(Iter.to_list(next), Set.union(seen, next), moves + 1)`;
- a short call that is one element of a literal:
  `(Reverse.of(Standing.points(s)), s.team)`. A pipe does read well as a
  field's whole value: `Foo{v: x |> g() |> h()}`.

**Operators.** A pipe can be an operand of a comparison, `and` or `or`
directly: `xs |> Iter.to_list() == [1, 2, 3]`. For arithmetic and
concatenation, bind the pipe first and build the expression from the name.

**Use `then` for a small step no function covers**, `|> then fn v -> ...`.
Once the step has a name worth giving, write the function.

**Put `try` in front of the stage that can fail.** Each stage then reads as
one step, and the `try` marks the one whose failure is passed up. Inside an
argument list a reader may miss it:

```nomi
// no
conn = connect(try parse(text), timeout)

// yes
conn = text |> try parse() |> connect(timeout)
```

When the lambda of a `then` stage can fail, write `try then`. A `try` inside
the lambda leaves the lambda, not the function:

```nomi
port =
    text
    |> String.trim()
    |> try then fn t -> parse_port(t, config)
```

See spec §8 *Pipes*; tour: [Pipes](/tour/pipes/#the-pipe-operator).

### 8. Tracing with `dbg`

Use `dbg` for a temporary look at a value. It returns the value, so it goes
inside an expression without changing it: `total = dbg subtotal + tax`. In a
pipe it is a stage of its own: put `|> dbg` after the stage whose value you
want to see. `nomi build` refuses a program that holds one, so it never
ships. `io.inspect(value)` is for output the program keeps.

`dbg`, `tap` and `then` are for different things:

- `|> dbg` is temporary.
- `|> tap fn v -> ...` is an effect the program keeps, such as a log line. It
  passes the value on unchanged. A function that takes the value as it is
  goes by name: `|> tap log_line`.
- `|> then fn v -> ...` replaces the value with the lambda's result.

```nomi
command =
    input
    |> String.words()
    |> tap fn words -> log.debug(App.logger, "got ${Iter.count(words)} words")
    |> parse_command()
```

See spec §8 *`dbg`* and spec §8 *The `tap` stage*; tour:
[Pipes](/tour/pipes/#other-stages).

### 9. Call style

An interface function can be called through its type, its interface or a
bounded type parameter. Choose the qualifier that says the most. When the
value's type is known, that is the type: `Date.year(on)`, not
`DateParts.year(on)`. Name the interface when the contract is the point, or
when two interfaces give one type a function of the same name.

Inside a type's body or an `impl` block, call a function of the same block by
its bare name:

```nomi
impl Speech for Dog
    fn speak(d: Dog) -> String
        "${d.name} says woof"
    end

    fn shout(d: Dog) -> String
        speak(d) + "!"
    end
end
```

**Don't turn a value into text before printing it.** `io.print` takes any
`Display` value, so write `io.print(x)`, not `io.print("${x}")` or
`io.print(Int.to_string(x))`. Interpolate when the line has text around the
value: `"total: ${x}"`.

See spec §8 *Calls and qualification*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#qualified-call-shapes).

### 10. Pass a function by its name, and anything else as a lambda

Where a function already does the job, pass its name. A lambda that only
calls it adds a parameter name to invent: `Iter.map(words, String.length)`,
not `Iter.map(words, fn w -> String.length(w))`. Anything else, a field read
included, is a lambda, its parameter named for the element:

```nomi
names = users |> Iter.map(fn user -> user.name) |> Iter.to_list()

youngest_first = Iter.sort_by(users, fn user -> user.age)
```

Take a tuple apart in the lambda's parameter, so the names say what the parts
are: `Iter.map(roster, fn (name, _grade) -> name)`.

### 11. Pass a constructor, not `fn x -> Some(x)`

Where a function only wraps its argument, pass the constructor itself: a
variant that holds one value (`Some`, `Ok`) or a distinct type (`UserId`):

```nomi
ids = rows |> Iter.map(fn row -> row.id) |> Iter.map(UserId) |> Iter.to_list()

labeled = Result.map_err(result, ParseError)
```

Keep the lambda when it does more than wrap (`fn n -> Id(n + 1)`), and for a
variant with named fields, which has no function value
(`fn w -> Shape.Rect{w:, h: w}`).

See spec §7 *Constructors as Function Values*; tour: [Structs, Enums &
Distinct Types](/tour/structs-enums-distinct/#enums).

### 12. `return` is for leaving early

A block's last expression is its value, so a function or lambda ends with the
value, not `return value`. Keep `return` for an exit before the end. A run of
guards leaves the main path unindented, where an `if`/`else` would nest it:

```nomi
fn clamp(n: Int) -> Int
    if n < 0 then return 0
    if n > 100 then return 100
    n
end
```

See spec §7 *Returning*.

## Types and values

### 13. Keep a type's impls beside it

Put the impls of a type you declare right after it (§2), so a reader finds
everything the type can do in one place:

```nomi
struct Dog
    name: String

    fn rename(dog: Dog, name: String) -> Dog
        {..dog, name:}
    end
end

impl Speech for Dog
    fn speak(d: Dog) -> String
        "${d.name} says woof"
    end
end
```

An impl for a type from another file sits with the code that needs it.

Don't declare a type only to group functions. A file does that. Declare one
when the name is also a value's type, such as a type with no data that
implements an interface and is held in an app field.

Put a bound that always holds on the generic type's declaration, and one that
a single function or impl needs on that function or impl:

```nomi
struct Span<T> where T: Comparable
    start: T
    stop:  T

    fn longer?(a: Span<T>, b: Span<T>) -> Bool
        a.stop > b.stop
    end
end
```

See spec §12 *Implementations*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#defining-and-implementing-an-interface).

### 14. Write one derive declaration per interface

Write one `derive Iface for Type` line per interface, where §2 places them.
Each can then have its own bounds or options:

```nomi
struct Box<T>
    value: T
end

derive Display for Box<T> where T: Display
derive Equatable for Box<T>

struct Account
    first_name: String
    age:        Int
end

derive ToJson for Account with ToJson.Options{rename_all: Json.Case.Camel}
```

Every type already has a `Debug`, so write `derive Debug` only on an `opaque`
type, to show its structure in place of `<opaque T>`.

See spec §12 *Derive*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#deriving-impls).

### 15. List an enum's variants with `derive Variants`

When code needs every variant of an enum, derive `Variants` and call
`variants()` rather than writing the list out. The list follows the
declaration, so a new variant joins it:

```nomi
pub enum Nucleotide
    A
    C
    G
    T
end

derive Equatable for Nucleotide
derive Hashable for Nucleotide
derive Variants for Nucleotide

fn no_counts() -> Map<Nucleotide, Int>
    Nucleotide.variants() |> Iter.map(fn n -> (n, 0)) |> Iter.to_map()
end
```

Don't compute a variant's value from its position in that list, since
reordering the enum would change it. Write a `case` with an arm per variant:

```nomi
fn code(color: Color) -> Int
    case color
        .Black -> 0
        .Brown -> 1
        .Red   -> 2
    end
end
```

See spec §12 *Derivable interfaces*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#listing-an-enums-variants).

### 16. Leave out a literal's type name where the context names it

Where an annotation, a parameter, a field, a return type or a `case` subject
already names the type, leave it out of the literal or the pattern. A struct
is `{...}`, a variant is `.Name`, and a vector or set is `[...]`:

```nomi
enum Status
    Open
    Paid
end

struct Order
    status: Status
    total:  Int
    tags:   Set<String>
end

fn new_order() -> Order
    {status: .Open, total: 0, tags: []}
end

fn describe(order: Order) -> String
    case order
        {status: .Paid, total:, ..} when total > 100 -> "big order"
        {status: .Paid, ..}                          -> "paid"
        {status: .Open, ..}                          -> "open"
    end
end
```

Write the name when nothing else gives it: on an unannotated binding
(`home = Address{...}`, `seen = Set[1, 2]`), and in a pattern that chooses
between types. Write it too when a reader cannot see the expected type from
where the literal stands, such as an argument to a function declared far
away.

See spec §4 *Target-typed construction* and spec §3 *Literal forms*; tour:
[Structs, Enums & Distinct Types](/tour/structs-enums-distinct/#structs).

### 17. Use a tuple for a local pairing and a struct once it travels

Use a tuple for a small, local pairing whose positions are obvious: a
function that returns two values, a map entry. Switch to a struct, anonymous
or named, once an item is updated or is read far from where the tuple was
built. A field's name says what the item is, and `.second` does not. Past
four items, always use a struct.

```nomi
fn divide(x: Int, y: NonZeroInt) -> (Int, Int)
    (x / y, Int.remainder(x, y))
end

fn step(point: {x: Int, y: Int}) -> {x: Int, y: Int}
    {..point, y: old + 1}
end
```

In an update, write `old` for the field's current value, as `step` does, and
a bare `..` to change part of a nested value:
`{..user, address: {.., city: "York"}}`. Both save repeating the path the
field already names.

See spec §4 *Tuples* and spec §4 *Struct Updates*; tour: [Structs, Enums &
Distinct Types](/tour/structs-enums-distinct/#tuples).

### 18. Read a distinct's value by destructuring

Read a distinct type's value with the pattern that mirrors its construction:
`Balance(n) = balance`, a `case` arm, or a parameter. When other code reads
the value in many places, give the type an accessor and call that:

```nomi
type Balance Int
    fn cents(Balance(n)) -> Int
        n
    end
end
```

An opaque distinct needs one, since other files cannot take it apart.

See spec §10 *Distinct Type Destructuring*; tour: [Structs, Enums & Distinct
Types](/tour/structs-enums-distinct/#distinct-types).

### 19. Use `typealias` only to shorten a long anonymous shape

A `typealias` is another spelling of its target. Use one for a long anonymous
struct, function type or tuple that signatures would otherwise repeat:

```nomi
typealias Rule (String) -> Option<String>
typealias Span {start: Int, stop: Int, line: Int}
```

When the thing is a concept of your program, declare a struct or a `type`,
which the checker tells apart from others. An alias of a named type, such as
`typealias UserList List<User>`, only hides what it stands for.

See spec §4 *Type Aliases*; tour: [Structs, Enums & Distinct
Types](/tour/structs-enums-distinct/#type-aliases).

### 20. Use a codepoint literal for codepoint work and a string for text

Write a codepoint literal (`'a'`) when the code works on codepoints: a range
of ASCII (`'a'..='z'`), the output of `String.to_codepoints`, a delimiter in
a `case`:

```nomi
fn delimiter?(cp: Codepoint) -> Bool
    case cp
        ',' or ';' or '\t' -> True
        _                  -> False
    end
end
```

Keep text in strings, a single character included:
`String.starts_with?(s, "#")`. What a reader sees as one character can be
several codepoints. Converting back and forth (`Codepoint.to_string('a')`) is
a sign the value wanted to be a string.

See spec §3 *Codepoint literals*; tour: [Scalars &
Strings](/tour/scalars-and-strings/#text-model).

### 21. Write a typed literal with backticks only when its text has backslashes

The quotes of a typed literal decide only how its text is read. Use backticks
for text with backslashes, such as a regex, since they keep each one as
written. Use double quotes otherwise:

```nomi
release = Date"2026-05-04"

digits = Regex`\d+`
```

Write a literal for a value you know while writing the program. The compiler
checks it, so it needs no `must`: `Date"2026-05-04"`, not
`must Date.parse("2026-05-04")`.

See spec §18 *A literal without slots is checked at compile time*; tour:
[Typed Literals](/tour/typed-literals/#a-literal-without-slots-is-checked-at-compile-time).

### 22. Reach for the type that holds the value exactly: `DateTime`, and `Decimal` over `Float`

Use `DateTime` for anything that happens at a moment. It holds a time zone,
so it stays right across daylight saving time. `NaiveDateTime` is a reading
of a clock with no zone. It fits a recurring schedule, a form's input before
its zone is known, and other values that have no zone of their own.

```nomi
// a moment
appointment = DateTime"2026-06-15T14:30:00-04:00[America/New_York]"

// a clock reading with no zone, which is rare
template_time = NaiveDateTime"2026-06-15T14:30:00"
```

Use `Decimal` for a number with a fraction that people read, add up or
compare, such as a measurement or a percentage. Its `+`, `-` and `*` are
exact: `0.1d + 0.2d` is `0.3d`, where the same sum of Floats is
`0.30000000000000004`. `Float` is for science, graphics and statistics, where
speed and range matter more than the last digit. An amount in a currency is a
[`Money`](/tour/money/).

```nomi
// read by people
discounted = 19.99d * (1d - 15%)

// a step of a simulation
velocity = velocity + acceleration * dt
```

See spec §3 *Decimal literals*; tour: [Dates & Times](/tour/dates-and-times/).

### 23. Write bit operations with the operators

Mask, combine and shift Ints with `&&&`, `|||`, `^^^`, `~~~`, `<<<` and
`>>>`, which read as the formula does:

```nomi
low = byte &&& 0x7F

value = value <<< 7 ||| low
```

`Int.bitwise_or` and the other functions are for passing as values:
`Iter.reduce(flags, 0, Int.bitwise_or)`.

See spec §8 *Bitwise operators*; tour: [Scalars &
Strings](/tour/scalars-and-strings/#numbers-booleans-operators).

## Patterns and conditions

### 24. Test a match with `is`, bind with `if Pattern = x`, branch with `case`

When only whether a value matches matters, write `value is Pattern`, not a
`case` with a `True` arm and a `False` arm:

```nomi
fn isosceles?(sides: (Float, Float, Float)) -> Bool
    kind(sides) is Some(.Equilateral or .Isosceles)
end
```

An equality test against one value stays `==`: `state == .Open`.

When one branch needs the names a pattern binds and a miss needs little, write
`if Pattern = expr`:

```nomi
label =
    if Some(name) = option_name then
        name
    else
        "unknown"
    end
```

Write a `case` when there are more than two shapes to tell apart, or when
every outcome has work of its own.

Add `as name` to a pattern when the arm needs the whole value it matched.
When the arm needs only fields, bind those:

```nomi
case result
    Ok(Transaction{kind: .Deposit, ..} as t) -> record(t)
    Ok(Transaction{amount:, ..})             -> amount
    Err(msg)                                 -> msg
end
```

See spec §8 *Pattern test* and spec §10 *Naming the Whole Match*; tour:
[Pattern Matching](/tour/pattern-matching/#testing-a-match-with-is).

### 25. Join arms with one body by `or`

Arms that return the same thing are one arm with alternatives:

```nomi
case cp
    ' ' or '(' or ')' or '-' -> True
    _                        -> False
end
```

Put the `or` where the patterns differ: `Some(.Equilateral or .Isosceles)`,
not `Some(.Equilateral) or Some(.Isosceles)`. Keep separate arms when their
bodies agree only by chance.

See spec §10 *Alternatives*; tour: [Pattern
Matching](/tour/pattern-matching/#matching-alternatives-with-or).

### 26. Take a vector apart with a pattern when its shape decides

When the code branches on a vector's length, or reads its first or last
elements, match it with a pattern instead of `Vector.length` and
`must Vector.get(...)`. The compiler checks that the arms cover every length:

```nomi
fn describe(v: Vector<Int>) -> String
    case v
        []                -> "empty"
        [only]            -> "just ${only}"
        [first, .., last] -> "${first} to ${last}"
    end
end
```

Keep `Vector.get` for an index that comes from arithmetic, such as a grid's
row and column.

See spec §10 *Vector Destructuring*; tour: [Pattern
Matching](/tour/pattern-matching/#lists-vectors-and-sets).

### 27. Write a `case` of conditions with no subject

A `case` whose arms all test conditions needs no subject. The same form
replaces an `if` chain that picks a value from three or more branches:

```nomi
size =
    case
        bytes < 1_024     -> "${bytes} B"
        bytes < 1_048_576 -> "${bytes / 1_024} KB"
        _                 -> "${bytes / 1_048_576} MB"
    end
```

Don't write `case bytes` with arms such as `_ when bytes < 1_024 -> ...`,
where no pattern reads the subject. An `if`/`else` of two branches stays an
`if`, and so does a chain whose branches run statements for their effects.

In an `Html` literal, show a part only when a condition holds with an `if`
whose `else` is `None`, not `Html.empty()` or `""`:

```nomi
count = if unread > 0 then Some(Html" <b>${unread}</b>") else None
```

See spec §8 *`case`*; tour: [Pattern
Matching](/tour/pattern-matching/#binding-patterns-and-guards).

### 28. Negate with `!=`, `refute` and `Iter.reject` before `not`

Write `a != b` rather than `not a == b`, `refute x` rather than
`assert not x`, and `Iter.reject` rather than an `Iter.filter` whose lambda
begins with `not`. Each says in one word what `not` adds to another:

```nomi
fresh = Iter.reject(candidates, fn c -> c in seen)
```

Elsewhere `not f(x)` is fine, and in a pipe it is a stage:
`name |> String.trim() |> not String.starts_with?("#")`.

See spec §8 *Logical operators* and spec §17 *Assertions*.

## Failure

### 29. Pick the tool by what happens on failure

**Writing a function that cannot answer for every input.** Pick the first of
these that fits:

1. **Type the argument**, when a rule about that one value decides. A count
   is a `NonNegativeInt`, a divisor a `NonZeroInt`, a list that must have an
   element a `NonEmptyList`. The compiler checks a literal, and a check the
   code already makes proves the rest: after
   `if d == 0 then return Err(.DivisionByZero)`, `d` is a `NonZeroInt`.
2. **Define the answer**, when an unusual input has the meaning a caller
   would expect: `String.take(s, 99)` is all of a shorter `s`. Don't guess at
   one. A chunk size of 0 has no meaning, so `Iter.chunks` takes a
   `PositiveInt`.
3. **Return `Option`**, when absence is ordinary and depends on the data: a
   lookup that may miss, the first element of a list that may be empty.
4. **Return `Result`**, when the failure has a reason worth reporting or comes
   from outside the program: a parse, a file, the network.
5. **Trap**, only on a caller's mistake that no type can rule out at a fair
   cost. Say in the doc comment what traps, name the bad value in the
   message, and give the caller a sibling that returns an `Option` or a check
   to run first.

Write one function that returns an `Option` or a `Result`, and let a caller
that knows the call cannot fail write `must`:

```nomi
// the index comes from data, so a miss is an outcome
case Vector.get(row, column)
    Some(cell) -> cell
    None       -> blank
end

// the index is always within bounds, so a miss is a bug
middle = must Vector.get(sorted, Vector.length(sorted) / 2)
```

**Taking a result apart.** Choose by what the failure path does:

- **`try`** passes the failure up unchanged.
- **`must`** traps. Use it when a failure would be a bug and the expression
  itself shows why it cannot happen: constant arguments, a key taken from the
  map itself, an index the code computed in range.
- **A binding `else`** handles one step's failure in place: it returns a
  different error, skips a loop item or supplies a fallback.
- **`case`** fits when both outcomes continue with work of their own.
- **`if Pattern = expr`** fits when a miss does nothing (§24).

```nomi
// try: the caller gets load's error as it is
user = try load(id)

// else: the error is replaced with one that says which user
Ok(user) = load(id) else
    Err(.NotFound) -> return Err("no user ${id}")
    Err(e)         -> return Err("loading user ${id}: ${e}")
end

// else: a fallback stands in for the missing value
Some(email) = user.email else "none"

// else: skip what does not parse
Iter.each(lines, fn line ->
    Ok(entry) = parse(line) else continue
    record(entry)
end)

// case: both outcomes do work
case load(id)
    Ok(user) -> greet(user)
    Err(e)   -> log_failure(e)
end

// if: only a match does anything
if Some(email) = user.email then send(email)
```

Prefer a binding `else` to a `case` whose failure arm only leaves, since the
`case` would nest the whole success path. When nothing follows the binding
but the function's last expression, write the `case`:

```nomi
// no
fn find_post(id: Int) -> Result<Post, NotFound>
    Ok(Some(post)) = posts.by_id(id) else
        Ok(None) -> return Err(NotFound{id:})
        Err(_)   -> return Err(NotFound{id:})
    end

    Ok(post)
end

// yes
fn find_post(id: Int) -> Result<Post, NotFound>
    case posts.by_id(id)
        Ok(Some(post))     -> Ok(post)
        Ok(None) or Err(_) -> Err(NotFound{id:})
    end
end
```

**State an invariant with `unreachable`**, when a miss is impossible for a
reason the reader cannot see from the call. Give the invariant as the reason,
"every student is listed" rather than "not found":

```nomi
fn position(student: Student) -> Int
    Some(i) = Student.variants() |> Iter.find_index(fn s -> s == student) else
        unreachable "every student is listed"
    end
    i
end
```

`Option.with_default(0)` in its place would answer 0 for a student someone
forgot to list, and nothing would flag it. Never write `unreachable` or
`must` about data from outside the program, where the failure can happen.

**Turn a missing value into an error** with a binding `else` when later lines
use the value, and with `Option.to_result` when the lookup is a stage of a
pipe. In `to_result`, name the error's enum, which nothing else there fixes:

```nomi
// bound for later lines
Some(user) = Map.get(users, id) else return Err(.NotFound)

// a stage of a pipe
count =
    word
    |> String.trim()
    |> String.to_int()
    |> try Option.to_result(Error.NotANumber)
```

**Wait for a task whose failure is an outcome with `Task.outcome`**, such as
one the code may cancel. `Task.await` fits every other task: it traps when the
task trapped, which was a bug.

See spec §11 *Traps, `Option` and `Result`*, spec §4 *Subtypes* and spec §4
*Narrowing*; tour: [Pattern Matching](/tour/pattern-matching/#optiont-and-resultt-e)
and [Validated Types & Subtypes](/tour/validated-types-and-subtypes/#subtypes).

### 30. Stub unwritten code with `todo`

When a signature is settled and its body is not, write `todo` with what is
left to do:

```nomi
fn parse(text: String) -> Header
    todo "parse the header"
end
```

A made-up `Header{name: "", size: 0}` runs and gives a wrong result that
nothing flags. `todo` stops the program there, the editor lists it, and
`nomi build` refuses it. For a case that cannot happen, write `unreachable`
(§29).

See spec §11 *Unwritten code*; tour: [Functions &
Lambdas](/tour/functions-and-lambdas/#unwritten-code).

## Collections and iteration

### 31. Test membership with `in`

Write `x in c` for a set, a map's keys, a range, a list, a vector, bytes or a
string. It reads as the question does:

```nomi
if name in reserved then
    Err("${name} is reserved")
else
    Ok(name)
end
```

Don't write `List.contains?(reserved, name)`, or an `Iter.any_match?` whose
lambda only compares. Use `Set.contains?` and its siblings where a function
value is wanted, and `Iter.contains?` in a lazy pipeline, which has no `in`.

A lookup in a list or a vector reads it from the start. Collect values you
look up repeatedly into a `Set` once, with `Iter.to_set`.

Write a bounds check as a range too: `not square in 1..=64`, not
`square < 1 or square > 64`. The range states the valid values once.

See spec §8 *Membership*; tour: [Collections](/tour/collections/#sets).

### 32. Collect a grid into a `Set` or `Map` once

When code asks what stands at positions of a grid, read the grid once into a
`Set` of the occupied positions, or a `Map` from each position to what is
there. A position off the grid is absent, so a neighbor needs no bounds
check:

```nomi
flowers: Set<(Int, Int)> =
    garden
    |> Iter.with_index()
    |> Iter.flat_map(fn (row, line) ->
        line
        |> Iter.with_index()
        |> Iter.filter(fn (_column, square) -> square == "*")
        |> Iter.map(fn (column, _square) -> (row, column))
    end)
    |> Iter.to_set()

count = Iter.count_by(neighbors, fn (dr, dc) -> (row + dr, column + dc) in flowers)
```

Keep a `Vector<Vector<T>>` when the code reads whole rows and columns by
index, as a matrix does.

See [std::sets](/std/sets/) and [std::maps](/std/maps/).

### 33. Reach for a named fold before `Iter.reduce`

[`std::iter`](/std/iter/) names the common folds, and the name says what
the reader would have to work out from a lambda:

| The fold | Write |
|---|---|
| adds every element | `Iter.sum` |
| multiplies every element | `Iter.product` |
| multiplies one value by itself | `Int.pow`, `Decimal.pow` |
| sums and counts to divide | `Iter.mean` |
| keeps every intermediate state | `Iter.scan` |
| gives one output per element, with a state carried along | `Iter.map_reduce` |
| has a step that returns a `Result` | `Iter.reduce_ok` |

```nomi
total = prices |> Iter.map(fn price -> price.cents) |> Iter.sum()

balances = Iter.scan(deposits, opening, fn balance, amount -> balance + amount)

(_width, rows) =
    lines
    |> Iter.reverse()
    |> Iter.map_reduce(0, fn width, line ->
        width = Int.max(width, String.length(line))
        (width, String.pad_end(line, width))
    end)
```

`Iter.reduce` is for the rest. When its state is a tuple, take it apart in
the lambda's parameter: `Iter.reduce(xs, ([], 0), fn (found, n), x -> ...)`.
Pass a step that is a function by its name (§10):
`Iter.reduce(orders, 0, add_order)`.

Tour: [Iteration & Loops](/tour/iteration-and-loops/#keeping-every-step-with-iterscan).

### 34. Number elements with `Iter.with_index`, not a counter in the state

When a step needs each element's position, pair the elements with it and take
the pair apart in the lambda. What remains is a plain map and a named fold:

```nomi
fn checksum(digits: List<Int>) -> Int
    digits
    |> Iter.reverse()
    |> Iter.with_index()
    |> Iter.map(fn (i, d) -> if Int.remainder(i, 2) == 1 then double(d) else d)
    |> Iter.sum()
end
```

Don't carry the position in an `Iter.reduce` state such as `(total, index)`,
or flip a flag at each step. The index counts from 0.

### 35. Choose between recursion, `Iter.loop` and `Iter.iterate`

When a loop only walks a collection, write a pipeline over it. Otherwise
choose by the shape of the repetition:

- **`Iter.iterate(start, next)`** for a sequence where each value comes from
  the one before. The pipeline after it says how much to take.
- **`Iter.loop(start, step)`** for a state that changes until a `break`, when
  only the final state is wanted.
- **Recursion** for data that is recursive (a tree, nested lists), for a step
  whose `try` should end the whole walk, and for a search that backs out of
  dead ends. A call in tail position uses no extra memory.

```nomi
// a sequence
fn steps(number: Int) -> Int
    Iter.iterate(number, next)
    |> Iter.take_while(fn n -> n != 1)
    |> Iter.count()
end

// a state until a condition
fn first_power_above(limit: Int) -> Int
    Iter.loop(1, fn n ->
        if n > limit then break n
        n * 2
    end)
end
```

See spec §13 *`loop`* and spec §7 *Tail-call optimization*; tour: [Iteration &
Loops](/tour/iteration-and-loops/#loops-with-iterloop).

### 36. Build a list newest first and reverse it once

`[x, ..rest]` puts `x` in front of a list without copying it. `[..rest, x]`
copies `rest`. So a recursion or loop that grows a list puts each element in
front, and reverses the list when it is done:

```nomi
// no: each step copies the trail
fn trail(at: Point, seen: List<Point>) -> List<Point>
    case next_step(at)
        Some(step) -> trail(step, [..seen, at])
        None       -> [..seen, at]
    end
end

// yes
fn trail(at: Point, seen: List<Point>) -> List<Point>
    case next_step(at)
        Some(step) -> trail(step, [at, ..seen])
        None       -> Iter.reverse([at, ..seen])
    end
end
```

Say in the doc comment that the parameter is newest first. When each element
of an input gives one output, `Iter.map` or `Iter.map_reduce` builds the list
in order and needs neither.

See spec §4 *List*.

### 37. Sort by several keys with one tuple key

Tuples compare item by item, so a sort by several keys is one `Iter.sort_by`
whose key is a tuple, most significant first. Wrap an item in `Reverse.of`
from [std::reverse](/std/reverse/) to sort by it descending:

```nomi
// most points first, then by name
table = Iter.sort_by(standings, fn s -> (Reverse.of(s.points), s.team))
```

Don't chain two sorts, which the reader has to read bottom up. To sort a whole
list descending, pass `.Descending`. `Iter.sort_with` is for a comparison
that is not by a key.

See spec §5 *Ordering requires a declared `Comparable`*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#ordering).

## Applications and tests

### 38. Boot builds the application value

Build every field of the app struct in `boot`, from defaults and the startup
input, and nowhere else. The program then reads its environment in one place,
and a bad setting stops it before `main`:

```nomi
struct Config
    port:     Int = 8080
    database: String
end

fn boot(startup: Startup) -> Result<Config, String>
    database =
        Map.get(Startup.env(startup), "DATABASE_URL")
        |> try Option.to_result("DATABASE_URL is not set")

    Ok(Config{database:})
end
```

**A boot's error is the error of what it calls.** When its steps fail with one
error type, make that the `E` of `Result<App, E>`. When they fail with several,
declare an error type with a `From` impl for each, so each `try` converts.

**Give a test's boot only the input it tests**: `boot
server.boot(Startup.new())`, or `Startup.new(env: {"STORE" => "files"})`. A
helper that reads settings takes the map, `Startup.env(startup)`, so a test
can pass one.

Put `with` lines at the top of the block they govern, so the reader sees the
replaced fields before the code that runs under them. When only part of a
function should run under a `with`, move that part into a function of its own:

```nomi
fn import_quietly()
    with Config.logger = Silent
    with Config.store = FakeStore{}

    run_import()
end
```

See spec §15 *Scoped application fields* and spec §11 *Propagating with
`try`*; tour: [App Fields](/tour/app-fields/#the-basic-shape).

### 39. Write tests as ordinary code with direct assertions

Put the tests of `shapes.nomi` in `shapes_test.nomi` beside it, as `test`
blocks with a few direct assertions each:

```nomi
test "result values can be asserted directly"
    assert parse_id("42") == Ok(42)
    assert parse_id("nope") == Err("expected a numeric id")
end
```

- Let the name carry the intent, and split unrelated rules into separate
  tests. A failure then says what broke.
- Use a `group` for tests that share a `clock`, `boot` or `setup`, or several
  that belong under one heading. Don't wrap a single test in one to name it.
- Test a `private` function in a `test` block in its own file, rather than
  loosening its visibility for a test.
- Keep the code that computes apart from the code that reads files or prints.
  A test of a function with no effects needs no fakes, and `nomi test` skips
  it while nothing it runs has changed
  ([Effects](/tour/effects/#what-a-test-can-rely-on)).

See spec §17 *Tests*; tour: [Testing](/tour/testing/).

### 40. Assert the value under test

Assert the value itself, not text made from it or a pipeline around a simple
call. Write the value under test on the left of `==` and the expected one on
the right, which is how a failure's diff reads them:

```nomi
assert String.to_decimal("1.50") == Some(1.50d)
```

Use `refute` for a predicate that must be false. Use a pattern when the shape
matters or the next line needs the payload, and `try` for a setup step that
can fail:

```nomi
t = try Time.parse("09:30:00")

assert Time.to_string(t) == "09:30:00"

assert Err(Error.InvalidFormat(_)) = Time.parse("bad")
```

When a pipeline computes the value, bind it to a name that says what it is,
and the failure report shows that name. When a name would say nothing, put
`assert` in front of the pipeline and end it with a predicate that exists,
such as `String.contains?`:

```nomi
found =
    [1, 2, 3, 4, 5]
    |> Iter.map(fn x -> x * 2)
    |> Iter.find(fn x -> x == 6)

assert found == Some(6)

assert values
    |> Iter.map(normalize)
    |> Iter.all_match?(valid?)
```

See spec §17 *Assertions*; tour: [Testing](/tour/testing/#assertions).

### 41. Check a table of inputs with `subtests`

Use `subtests` when one claim is checked over rows that differ only in data.
Each row reports on its own, so a failure names the row. Pipe the table in,
and bind each row with a pattern that names its columns:

```nomi
test "parses ids"
    [("42", Ok(42)), ("007", Ok(7)), ("nope", Err("expected a numeric id"))]
    |> subtests (text, expected)
        assert parse_id(text) == expected
    end
end
```

When the data alone does not say what a row checks, add a description column
and name the row with it:

```nomi
test "leap years"
    [
        ("year divisible by 400 is leap year",                         2000, True),
        ("year divisible by 100, not divisible by 400 in common year", 1900, False),
    ]
    |> subtests (description, year, expected), description
        assert leap_year?(year) == expected
    end
end
```

When the table's type needs a name to settle, write it in the first row that
needs it (`Err(Error.InvalidBase)`) and leave it out of the others
(`Err(.InvalidDigit)`). Annotate the table only when that is not enough.

Write separate tests when rows need different setup or different assertions.
A `subtests` body that branches on its row is several tests in one.

See spec §17 *Subtests*; tour: [Testing](/tour/testing/#subtests).

### 42. Keep expected values the tests share in a `once`

When several tests check against the same expected values, write them in a
`once` in the test file, and have each test take what it needs. A fix to a
value then reaches every test:

```nomi
once verses = [
    (1, "On the first day of Christmas my true love gave to me: a Partridge."),
    (2, "On the second day of Christmas my true love gave to me: two Doves."),
]

test "each verse"
    subtests verses, (number, expected)
        assert recite(number, number) == [expected]
    end
end

test "two verses together"
    expected =
        verses
        |> Iter.map(fn (_number, verse) -> verse)
        |> Iter.to_list()

    assert recite(1, 2) == expected
end
```

Keep a value that one test uses in that test.

See spec §6 *`once` Bindings*; tour: [Bindings &
Expressions](/tour/bindings-and-expressions/#file-level-values-with-once).

### 43. Test an interactive program with `io.replay`

Test a program that prompts and reads in turn with `io.replay` and a script.
The script shows each answer under the prompt it answers, so the reader
follows one conversation instead of matching a list of inputs to a list of
outputs:

```nomi
test "deposit money"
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
end
```

Write the output at the column of the closing `"""`. Indent each input line
four columns past it, and put one space after its `>`. Write a prompt without
its trailing space.

A program that reads nothing is tested the same way, with a script of its
output alone. Use `io.capture` for a program that reads its input in one go,
or when the value `main` returns matters.

See [`io.replay`](/std/io/#ioreplay); tour:
[Testing](/tour/testing/#input-and-output).

### 44. Share a group's boot and fakes through a helper file

Put the fakes that a project's tests install in a helper file such as
`test_support.nomi`, with the environment the tests boot with. Each group
then builds its `Startup` from that map and installs the fakes in `setup`:

```nomi
// test_support.nomi
import server.Mailer

fn env() -> Map<String, String>
    {"SENDER" => "test@example.com"}
end

type FakeMailer end

impl Mailer for FakeMailer
    fn send(FakeMailer, to: String) -> Result<Unit, String>
        if to == "" then Err("no address") else Ok(Unit)
    end
end
```
```nomi
// signup_test.nomi
import
    server
    server.App
    test_support
    test_support.FakeMailer
end

group "signup"
    boot server.boot(Startup.new(env: test_support.env()))

    setup begin
        with App.mailer = FakeMailer
        "ada@example.com"
    end

    test "sends a welcome", to
        assert server.welcome(to)
    end
end
```

Groups do not nest. Write sibling groups, and share their setup through a
function.

See spec §17 *Groups*; tour: [Testing](/tour/testing/#groups-and-setup).

## Designing a module's API

### 45. Put the data first

A function takes the value it works on as its first parameter, so a caller
can pipe into it (§7): `Map.get(m, k)`, `String.trim(s)`, `Iter.map(xs, f)`.
Options and callbacks come after it.

For HTTP middleware that value is the handler, and the middleware returns a
new one: `fn require_admin(handler: Handler) -> (Request) -> Response`. One
that hands the handler a value, such as the signed-in user, says so in the
handler's type, `(Request, User) -> ToResponse`. A route that needs a user
then cannot be registered without the middleware that finds one
([HTTP](/tour/http/#middleware)).

### 46. Name conversions and locale functions by their shape

| The function | Its name | Examples |
|---|---|---|
| converts a value to another type | `to_<target>` on the source type | `Int.to_float`, `String.to_int` |
| builds a value from its parts, an encoding or a collection | `from_<source>` on the type it builds | `Uuid.from_bytes`, `String.from_codepoints` |
| returns a value of the type it takes | what it does | `String.trim`, `String.uppercase` |
| reads an amount out in a unit | `as_<unit>` | `Duration.as_seconds`, `Angle.as_degrees` |
| builds an amount from a unit | the unit | `Duration.seconds`, `Angle.degrees` |

Implement a conversion interface on the target type, `impl From<sql.Error>
for ApiError`. `try` then converts the error, and the impl is allowed, since
`ApiError` is the package's own.

A function that reads or writes text by a locale's conventions ends in `_in`
when there is, or could be, one of that name with no locale: `Date.parse`
reads ISO 8601 and `Date.parse_in` reads `15.03.24` in `de`, beside
`String.uppercase` and `String.uppercase_in`. One that means nothing without a
locale takes it with no suffix: every `format`, and `String.join_list`. The
locale is the second parameter, before the options:
`Decimal.parse_in(text, locale, lenient: True)`.

See spec §12 *Foreign Types*; tour: [Locales &
Formatting](/tour/locales-and-formatting/).

### 47. Make a type opaque to keep an invariant

When only some values of a representation are valid, declare the type `opaque`
and build it only through functions that establish the rule. Other files
cannot build or take apart a value, so nothing downstream checks it again:

```nomi
pub opaque type Clock Int
    pub fn new(hour: Int, minute: Int) -> Clock
        Clock(Int.modulo(hour * 60 + minute, 1_440))
    end
end
```

Keep one representation for each thing a value stands for, and a derived
`Equatable` is right: two clocks that show the same time hold the same Int. A
constructor that can refuse its input returns a `Result` (§29). A type with no
rule to keep stays transparent, since `opaque` would only hide fields that
callers read.

**Declare a subtype** when the rule is a test of one value that callers go on
using as its base: a port number, a tolerance that is not negative. A
parameter of that type replaces a check in the function's body. A literal is
checked when the program compiles, and a computed value goes through
`option_from` once, where it is made:

```nomi
pub subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

pub fn listen(port: Port) -> String
    "listening on ${port}"
end
```

Use the prelude's subtypes (`NonNegativeInt`, `PositiveFloat`,
`NonEmptyString` and the rest) before declaring one. A function that has no
answer for an empty collection takes a `NonEmptyList` and returns its answer,
rather than an `Option` that a caller with a full list must unwrap:

```nomi
fn average(xs: NonEmptyList<Float>) -> Float
    Iter.sum(xs) / Int.to_float(NonEmptyList.length(xs))
end
```

**Declare a validated `type`** when the value is a thing of its own that
callers must not mix with others of its base, such as an email address or a
user id. It converts to nothing.

See spec §4 *Opaque distinct types*, spec §4 *Subtypes* and spec §4 *Validated
types*; tour: [Validated Types &
Subtypes](/tour/validated-types-and-subtypes/#which-one-to-write).

### 48. Give a module's errors an enum

A module whose functions can fail in more than one way declares an enum named
`Error` (§4) with a variant per way. A caller matches a variant, a test
compares variants, and the compiler checks that a `case` covers them all. A
`Display` impl gives the message a person reads:

```nomi
pub enum Error
    TooShort
    AreaCodeStartsWithZero
end

impl Display for Error
    fn to_string(error: Error) -> String
        case error
            .TooShort               -> "must not be fewer than 10 digits"
            .AreaCodeStartsWithZero -> "area code cannot start with zero"
        end
    end
end
```

A caller of a function that returns `Result<String, String>` can only compare
text. Keep a `String` error for a failure only a person reads, such as a
script's or a `boot`'s. A variant carries the data its message needs
(`InvalidDigit Int`), not the message.

In an HTTP app, implement `ToResponse` for the error enum, so a handler
returns `Result<Response, AppError>` and passes failures up with `try`
([HTTP](/tour/http/#errors)).

See spec §11 *Error types*.

### 49. Doc comments and examples

Put a `///` doc comment on every `pub` declaration, and show its use with
`//!` attached tests. `nomi test` runs them, so an example that goes stale
fails:

```nomi
pub opaque struct Set<T>
    items: Map<T, Bool>

    /// Returns a new set with `elem` added (no-op if already present).
    //! assert Set.insert([1, 2], 3) == [1, 2, 3]
    //! assert Set.insert([1, 2], 2) == [1, 2]
    //
    pub fn insert<T>(s: Set<T>, elem: T) -> Set<T>
        Set{items: Map.put(s.items, elem, True)}
    end
end
```

The bare `//` line sets the tests apart from the declaration, as std writes them.
A setup line or a long assertion goes over several `//!` lines. Use a fenced
` ```nomi ` block inside `///` only for what an assertion cannot show, such as
how to implement an interface, since nothing runs it.

Describe a whole file with `//#` lines at its top, not plain `//`, which reads
as the first declaration's comment. A test file may leave it out.

```nomi
//# Parses and evaluates the word problems of the exercise.

/// Answers a word problem.
pub fn answer(question: String) -> Result<Int, Error>
    ...
end
```

See spec §2 *Comments* and spec §17 *Attached tests*; tour:
[Testing](/tour/testing/#attached-tests).

### 50. Write generated code a reader can trust

These rules are for the author of a tool that generates Nomi code:

- **Lay the code out as `nomi fmt` does**, by passing it through
  `compiler.format`, so a later format changes nothing in a diff.
- **Say what made the file.** Start it with a comment that names the tool and
  its inputs and says not to edit it.
- **Check the inputs before writing.** Report each problem at its file and
  line, and write nothing when there is one.
- **Offer `--check` and a test**, so a forgotten run is noticed. `--check`
  writes nothing and fails when a file is out of date. The test compares a
  checksum of the inputs with the one recorded in the generated file.

Tour: [Generating
Code](/tour/generating-code/#keeping-generated-files-current).

### 51. Acquire a resource, then `defer` its release on the next line

Open a file, a process or a connection, and defer its release on the line
after. The release then runs however the function ends, and a reader sees the
pair together. A writer's success path also closes it with `try`, which
commits the write and reports a failed close:

```nomi
fn save(path: String, rows: List<String>) -> Result<Unit, io.Error>
    w = try fs.create(path, mode: .ReplaceAtomically)
    defer Writer.discard(w)

    try Writer.write_lines(w, rows)
    try Writer.close(w)
    Ok(Unit)
end
```

The checker requires the release for a type that implements `Release`. A type
of your own that holds something to give back implements it too, rather than
offering a function that takes a lambda and runs it with the resource.

See spec §9 *Releasing resources*; tour: [Defer](/tour/defer/).

### 52. Take an interface value unless the caller's type comes back

A parameter used only through one interface takes that interface as its type.
It reads as what it is, any value that can do this:

```nomi
fn text(error: Display) -> String
    "failed: ${error}"
end
```

Write a type parameter when the caller's type matters past the call: it
recurs in another parameter or in the result, it needs two bounds, or the body
calls an interface function that returns `self`:

```nomi
fn larger<T>(a: T, b: T) -> T where T: Comparable
    if a > b then a else b
end
```

`nomi check` and the editor suggest the interface, with a fix, for a type
parameter that needs no such thing.

See spec §12 *Interface values*; tour: [Interfaces &
Dispatch](/tour/interfaces-and-dispatch/#interfaces-as-types).

### 53. Pass a handle, or hold it in an app field, rather than a `once`

A function that writes to a stream, a file or a database takes the handle as a
parameter, or reads it from an app field that `boot` opens. A test can then
give it a writer into memory or a fake:

```nomi
import std::io.{Error, Writer}

fn report(to: Writer, count: Int) -> Result<Unit, Error>
    Writer.print(to, "${count} items")
end
```

A `once` that opens a handle hides it. Every caller shares it, and no test can
replace it. The standard streams, `io.stdout` and its siblings, are std's own
`once` values. Read them where the program starts, as in
`report(io.stdout, 3)`.

See spec §19 *Effects*; tour: [App Fields](/tour/app-fields/).

## Building a value step by step

Every value is immutable, so a loop that builds a collection makes a new value
at each step. What each step copies decides whether the whole loop takes time
in proportion to what it builds, or to its square.

### 54. Grow text, bytes and lists with the tool that appends

Adding to the end of a String, Bytes or a List copies the whole value. Done
once per piece, that makes the loop quadratic:

| Building | Write | Not, one piece per step |
|---|---|---|
| text | `String.join` once over the parts | `text + part`, `"${text}${part}"`, `Iter.sum` |
| bytes | a `Builder` and `Builder.to_bytes`, or `Bytes.concat_all` | `bytes + part` |
| a list in order | `[x, ..xs]` and one `Iter.reverse` (§36), or a Vector | `[..xs, x]` |

```nomi
// no: each step copies the text built so far
fn to_csv(rows: List<List<String>>) -> String
    Iter.reduce(rows, "", fn text, row -> "${text}${String.join(row, ",")}\n")
end

// yes: the lines are joined once
fn to_csv(rows: List<List<String>>) -> String
    rows |> Iter.map(fn row -> String.join(row, ",")) |> String.join("\n")
end
```

When each element of a source gives one entry, collect them with
`Iter.to_vector`, `Iter.to_map` or `Iter.to_set` rather than a fold that adds
one entry per step.

### 55. Hand the value being built to the next step, and read the old one no more

When nothing will read a Vector, Map or Set again, an update changes it in
place. When something still holds it, the update copies: a Vector copies a few
blocks of 32 elements, and a Map or a Set copies every entry. So a loop that
reads the old map after each `Map.put` takes time in proportion to the square
of its size.

Ask about the old value before the update, not after it:

```nomi
// no: the old map is read after the put, so each put copies it
fn first_seen(words: List<String>, at: Int, seen: Map<String, Int>) -> Map<String, Int>
    case words
        [] ->
            seen

        [word, ..rest] ->
            next = Map.put(seen, word, at)
            first_seen(rest, at + 1, if Map.size(next) > Map.size(seen) then next else seen)
    end
end

// yes
fn first_seen(words: List<String>, at: Int, seen: Map<String, Int>) -> Map<String, Int>
    case words
        []                               -> seen
        [word, ..rest] when word in seen -> first_seen(rest, at + 1, seen)
        [word, ..rest]                   -> first_seen(rest, at + 1, Map.put(seen, word, at))
    end
end
```

The usual forms of a loop update in place: a tail call that passes the new
value on, `Iter.reduce`, `Iter.map_reduce`, `Iter.loop`, a pipe of updates,
and a field updated through its struct
(`{..state, seen: Map.put(old, key, at)}`). Two folds copy a map at every
step: `Iter.reduce_ok`, and an `Iter.reduce` whose lambda holds a `break`.
Build a large map with `Iter.loop` or a recursion where the walk can stop
early.

## Concurrency

### 56. Reach for a task function before building one

Running a batch, taking the first few answers or waiting with a limit is a
call to [std::tasks](/std/tasks/). Each would otherwise be tasks, a
cancel and a wait put together by hand:

```nomi
quote = Task.with_timeout(Duration.seconds(2), fetch_quote)
```

See spec §16 *`concurrent` and tasks*; tour: [Tasks](/tour/tasks/).

### 57. Keep shared state in an `Actor` inside an opaque type

State that several tasks change lives in an `Actor`. Hold it in an opaque
type, and give other files a function for each thing they can do, so the rules
are in one place:

```nomi
pub opaque struct Limiter
    tokens: Actor<Int>

    pub fn refill(limiter: Limiter, tokens: Int) -> Result<Unit, actors.Error>
        Actor.update(limiter.tokens, fn _ -> tokens)
    end
end
```

An actor that one function or block uses needs no type around it.

Make each change in one step, with `Actor.update` or `Actor.get_and_update`.
A `get`, some work and then an `update` with the result loses what another
task changed in between.

Tour: [Shared State](/tour/shared-state/#an-actor-behind-a-type).

### 58. Await in the function that spawns

A function that starts tasks takes the caller's scope and awaits them before
it returns, so one function shows the whole life of each task. Returning a
`Task` leaves the waiting to the caller:

```nomi
fn priced(scope: ConcurrentScope, id: Int) -> Result<(Valid, Price), Error>
    validation = Task.spawn(scope, fn -> validate(id))
    pricing = Task.spawn(scope, fn -> price(id))
    Ok((try Task.await(validation), try Task.await(pricing)))
end
```

See spec §16 *Static guarantees*; tour:
[Tasks](/tour/tasks/#different-things-at-once).

### 59. Run a function over many items with `Task.map`

Don't spawn a task per item, which runs them all at once. `Task.map` runs as
many at once as the program has CPUs. Set `max_running` when what the calls
talk to can take more or fewer, such as an API with a rate limit:

```nomi
ids |> Task.map(fetch_user, max_running: 8) |> Iter.to_list()
```

Tour: [Tasks](/tour/tasks/#one-function-over-a-list).

### 60. Read values that arrive over time from a stream

Values that arrive over time, such as file changes, come as a `Stream`. Read
it with `Iter.each` or another `Iter` function, which ends when the stream
does, rather than a loop that calls `Stream.next` and breaks on `None`:

```nomi
Iter.each(Watcher.events(watcher), rebuild)
```

Use `Stream.new` for values that one task makes for another. Values from
several tasks go to one actor.

A stream ends with its scope. Make one that should last as long as the
program on the program's scope, and shutdown ends it.

See spec §16 *Streams*; tour:
[Tasks](/tour/tasks/#values-that-arrive-over-time).

## Visibility

### 61. Leave a declaration unmarked unless another package or a file boundary needs a level

Every file of a package sees a declaration with no modifier. Write that by
default. Mark a declaration `pub` when another package needs it, and `private`
when keeping it to its file is the point:

```nomi
// Other packages call it.
pub fn total(items: List<Decimal>) -> Decimal
    with_tax(subtotal(items))
end

// The package's other files call it too.
fn subtotal(items: List<Decimal>) -> Decimal
    Iter.sum(items)
end

// A detail of this file.
private fn with_tax(amount: Decimal) -> Decimal
    amount * 1.2d
end
```

A library's `pub` declarations are its API, and a change to one can break
other packages, so choose them one by one. An application, which no other
package imports, rarely writes `pub`.

To protect a type's rule, make the type `opaque` (§47) rather than mark its
functions `private`. No other file can then build or take apart a value,
whichever functions it can call.

See spec §14 *Visibility*; tour: [Modules &
Imports](/tour/modules-and-imports/#visibility).
