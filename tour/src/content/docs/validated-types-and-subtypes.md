---
title: Validated Types & Subtypes
description: A `when` rule on a type, a struct or a subtype, and the checks that narrow a value to a subtype.
---

A type can carry a rule that every one of its values passes. This chapter
covers the three ways to write one, which to pick, and how a check in the
code narrows a value to a subtype so that it needs no conversion.

## Validated types

The `type Email String end` declared in
[Distinct types](/structs-enums-distinct/#distinct-types) accepts any
`String`, even one with no `@`. A `when` rule after the wrapped type says
which values the type accepts, and every value is checked before it exists.

There are two ways to make one. A literal, as in `Email("ada@example.com")`,
is checked when the program compiles, so a bad one never runs. A value known
only when the program runs goes through `Email.option_from`, which runs the rule
and returns an `Option<Email>`: `Some` when the value passes, `None` when it
doesn't.

```nomi-run
type Email String
    when fn s -> String.contains?(s, "@")
end

fn main()
    dbg Email("ada@example.com")
    dbg sign_up("bo@example.com")
    dbg sign_up("bo")
end

fn sign_up(typed: String) -> String
    case Email.option_from(typed)
        Some(_) -> "welcome, ${typed}"
        None    -> "${typed} is not an email address"
    end
end
```
<!-- expect
dbg line 6: Email("ada@example.com") = Email("ada@example.com")
dbg line 7: sign_up("bo@example.com") = "welcome, bo@example.com"
dbg line 8: sign_up("bo") = "bo is not an email address"
-->

Inside `sign_up`, `typed` is whatever `String` a caller passes, so the
compiler can't check it, and the literal form is an error there:

```nomi-run error
type Email String
    when fn s -> String.contains?(s, "@")
end

fn main()
    dbg sign_up("bo@example.com")
end

fn sign_up(typed: String) -> Email
    Email(typed)
end
```
<!-- expect
main.nomi:10:11: Email(...) takes a literal: Email is a validated type, and a String computed when the program runs may not satisfy its rule `fn s -> String.contains?(s, "@")`
main.nomi:10:11: help: check the value with `Email.option_from(typed)`, an `Option<Email>`
-->

A function that needs an `Email` takes one. With
`fn sign_up(email: Email)`, a caller writes
`sign_up(Email("bo@example.com"))`, and the literal is checked at the call.

`option_from` is a function of the prelude's `OptionFrom` interface, which the rule
implements for the type.
[Interfaces & Dispatch](/interfaces-and-dispatch/) covers interfaces.

Spec: [Validated types](/spec/types/#validated-types).

## Subtypes

An `Email` with a rule is still its own type, so it doesn't pass where a
`String` is expected. Sometimes you want the check without a new type. A port
number is an `Int` from 1 to 65535, and code that takes one should still be
able to print it or compare it as an `Int`. A `subtype` is the values of
another type that a `when` rule allows, and its values remain that type.

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg serve(8080)

    // A computed Int is checked when the program runs.
    base = 8000
    dbg Port.option_from(base + 80)
    dbg Port.option_from(base * 10)

    // A PositiveFloat is a NonNegativeFloat and a NonZeroFloat.
    half: PositiveFloat = 0.5
    dbg scale(10.0, half)
    dbg Float.floor(half)
end

fn serve(port: Port) -> String
    "listening on ${port}"
end

fn scale(x: Float, by: NonNegativeFloat) -> Float
    x * by
end
```
<!-- expect
dbg line 6: serve(8080) = "listening on 8080"
dbg line 10: Port.option_from(base + 80) = Some(8080)
dbg line 11: Port.option_from(base * 10) = None
dbg line 15: scale(10.0, half) = 5.0
dbg line 16: Float.floor(half) = 0.0
-->

A `Port` is stored and used as an `Int`, so `serve` can interpolate it, and
a `Port` passes wherever an `Int` is expected. A subtype may narrow other
subtypes, several joined by `and`: the prelude's `PositiveFloat` is
`NonNegativeFloat and NonZeroFloat` over `Float`, so `half` goes to `scale`
and to `Float.floor` as it is. Nothing converts down or sideways.

A literal where a `Port` is expected, as in `serve(8080)`, is checked while
the program compiles, so a bad one never runs:

```nomi-run error
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg serve(0)
end

fn serve(port: Port) -> String
    "listening on ${port}"
end
```
<!-- expect
main.nomi:6:15: 0 is not a Port: `fn p -> p >= 1 and p <= 65535` is false
main.nomi:6:15: help: a literal is checked when the program is compiled; a value known only when it runs goes through `Port.option_from(...)`, an `Option<Port>`
-->

Any other `Int` becomes a `Port` through `Port.option_from`, as a validated
type's value does. The prelude also has `NonZeroInt`,
`NonNegativeInt` and `PositiveInt`, their Float and Decimal counterparts, and
`NonEmptyString`. Std functions take them where a value would trap or be
ignored, and return them where a result always satisfies one: `Int.pow`'s
exponent and the counts of `String.repeat` and `Iter.take` are
`NonNegativeInt`s, and so is `List.length`, so `Int.pow(2, List.length(xs))` needs no `option_from`.
`Iter.chunks` takes a `PositiveInt`, so `Iter.chunks(xs, 0)` does not
compile.

## Which one to write

| Declaration | What it is | Passes as its base | Pick it when |
|---|---|---|---|
| `type Email String when email?` | A new type over `String` whose values pass the rule | No: it converts to nothing | The value is a thing of its own that must not mix with other values of its base: an email address, a user id. |
| `subtype Port Int when fn p -> ...` | The `Int`s the rule allows | Yes: a `Port` is an `Int` | The rule tests one value that callers go on using as its base: a port, a divisor that is not zero, a tolerance that is not negative. |
| `struct Span` with `when fn s -> s.low <= s.high` | A record whose fields pass the rule together | No: a struct has no base | Two values must agree, as the ends of a span do. |

Look for a subtype in the prelude before declaring one: `NonNegativeInt`,
`PositiveFloat`, `NonEmptyList` and the rest. A parameter that needs two of
them takes both, `NonNegativeInt and NonZeroInt`, rather than a new subtype
for one function.

## Narrowing

A check in the code narrows a binding to the subtype it proves, in the code
the check guards. So a value the code checks needs no `option_from`. What
narrows is a parameter or a local binding: a field read such as `user.age`
narrows nothing.

### A comparison

A comparison of a number with a constant narrows the number. In the `then`
branch of `if n > 0`, `n` is a `PositiveInt`. Past
`if count == 0 then return 0`, `count` is a `NonZeroInt`, which is what `/`
takes as its divisor, so `total / count` compiles and never divides by zero:

```nomi-run
fn main()
    dbg rating(3)
    dbg rating(0)
    dbg mean(10, 4)
    dbg mean(10, 0)
end

fn rating(n: Int) -> String
    if n > 0 then stars(n) else "unrated"
end

fn stars(n: PositiveInt) -> String
    String.repeat("*", n)
end

fn mean(total: Int, count: Int) -> Int
    if count == 0 then return 0
    total / count // count is a NonZeroInt here
end
```
<!-- expect
dbg line 2: rating(3) = "***"
dbg line 3: rating(0) = "unrated"
dbg line 4: mean(10, 4) = 2
dbg line 5: mean(10, 0) = 0
-->

### A pattern

A pattern that can fail narrows the value it is matched against. The
prelude's `NonEmptyList<T>` is a List with at least one element
([Generic subtypes](#generic-subtypes) below). In a `case`, `words` is a
`NonEmptyList` in the arm `[_, ..]`, and in any arm after `[]`. Past
`[first, ..] = names else return ...`, `names` is one too:

```nomi-run
fn main()
    dbg longest(["a", "bcd", "ef"])
    dbg span(["Ada", "Bo", "Cy"])
    dbg span([])
end

fn longest(words: List<String>) -> String
    case words
        []      -> ""
        [_, ..] -> NonEmptyList.max_by(words, String.length)
    end
end

fn span(names: List<String>) -> String
    [first, ..] = names else return "nobody"
    "${first} to ${NonEmptyList.last(names)}"
end
```
<!-- expect
dbg line 2: longest(["a", "bcd", "ef"]) = "bcd"
dbg line 3: span(["Ada", "Bo", "Cy"]) = "Ada to Cy"
dbg line 4: span([]) = "nobody"
-->

### A subtype's name as a pattern

A subtype's name is also a pattern. Over an `Int`, `Port(port)` matches a
value that passes the rule and binds it as a `Port`. As a condition,
`n is Port(_)` runs the same test, and `n` is a `Port` in the first branch
of the `if`:

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg start(8080)
    dbg start(0)
    dbg restart(443)
end

fn start(n: Int) -> String
    case n
        Port(port) -> serve(port)
        _          -> "${n} is not a port"
    end
end

fn serve(port: Port) -> String
    "listening on ${port}"
end

fn restart(n: Int) -> String
    if n is Port(_) then serve(n) else "no restart"
end
```
<!-- expect
dbg line 6: start(8080) = "listening on 8080"
dbg line 7: start(0) = "0 is not a port"
dbg line 8: restart(443) = "listening on 443"
-->

### A call of the rule

When a subtype's rule is a function's name, a call of that function that is
true proves the subtype. Inside `if even?(n) then ...`, `n` is an `Even`:

```nomi-run
fn main()
    dbg halve(10)
    dbg halve(7)
end

subtype Even Int
    when even?
end

fn halve(n: Int) -> Int
    if even?(n) then half(n) else n
end

fn even?(n: Int) -> Bool
    Int.remainder(n, 2) == 0
end

fn half(n: Even) -> Int
    n / 2
end
```
<!-- expect
dbg line 2: halve(10) = 5
dbg line 3: halve(7) = 7
-->

Only a call of the rule's own function counts: a function that calls
`even?` proves nothing. The pattern form, `Even(e)` in a `case` or
`n is Even(_)`, works for any rule, and is the usual way to write the check.

### Arithmetic

The compiler follows each number's range through comparisons with constants
and through arithmetic. After `if size > 1`, `size - 1` is a `PositiveInt`:

```nomi-run
fn main()
    dbg last_index(5)
    dbg last_index(0)
end

fn last_index(size: Int) -> PositiveInt
    if size > 1 then size - 1 else 1
end
```
<!-- expect
dbg line 2: last_index(5) = 4
dbg line 3: last_index(0) = 1
-->

## Check once, pass it along

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg connect("localhost", "8080")
    dbg connect("example.com", "443")
    dbg connect("localhost", "99999")
end

fn connect(host: String, text: String) -> String
    case String.to_int(text)
        Some(Port(port)) -> describe(host, port)
        _                -> "bad port: ${text}"
    end
end

fn describe(host: String, port: Port) -> String
    kind = if system?(port) then "system" else "user"
    "${address(host, port)}, a ${kind} port"
end

fn system?(port: Port) -> Bool
    port < 1024
end

fn address(host: String, port: Port) -> String
    "${host}:${port}"
end
```
<!-- expect
dbg line 6: connect("localhost", "8080") = "localhost:8080, a user port"
dbg line 7: connect("example.com", "443") = "example.com:443, a system port"
dbg line 8: connect("localhost", "99999") = "bad port: 99999"
-->

`connect` checks the text once, where it enters the program, with the
pattern `Some(Port(port))`. `describe`, `address` and `system?` take a
`Port`, so none of them checks it again, and none can be handed an `Int`
that was never checked.

## Generic subtypes

A subtype can take type parameters. The prelude's `NonEmptyList<T>` is a
List with at least one element, so its first element is a `T`, not an
`Option<T>`:

```nomi-run
fn main()
    dbg greet(["Ada", "Bo"])

    typed = String.words("Cy Di")
    NonEmptyList.option_from(typed) |> Option.map(greet) |> dbg
    dbg welcome(typed)

    // Below this check, typed is a NonEmptyList.
    if typed == [] then return
    dbg greet(typed)
end

fn greet(names: NonEmptyList<String>) -> String
    "Hello, ${NonEmptyList.first(names)}"
end

fn welcome(names: List<String>) -> String
    case names
        []      -> "Nobody here"
        [_, ..] -> greet(names) // names is a NonEmptyList in this arm
    end
end
```
<!-- expect
dbg line 2: greet(["Ada", "Bo"]) = "Hello, Ada"
dbg line 5: NonEmptyList.option_from(typed) |> Option.map(greet) = Some("Hello, Cy")
dbg line 6: welcome(typed) = "Hello, Cy"
dbg line 10: greet(typed) = "Hello, Cy"
-->

A list literal with an element is a `NonEmptyList` whatever its elements
are, so `greet([name])` needs no check, and the same holds for vector, set and map literals and their non-empty subtypes.
A binding with no type written keeps that: after `names = [name]`, and for `once names = ["Ada"]`, `greet(names)` needs no check either.

## Written and read as its base

A value of a subtype is written and read as its base. A subtype of a struct
takes the struct's literal under its own name and reads the struct's fields,
and a subtype of a collection takes its name in front of the literal and of
the pattern, where it tests the rule:

```nomi-run
struct Span
    low:  Int
    high: Int
end

subtype Wide Span
    when fn s -> s.high - s.low >= 10
end

subtype Pair List<Int>
    when fn xs -> List.length(xs) == 2
end

fn main()
    dbg width(Wide{low: 1, high: 20})
    dbg sum(Pair[3, 4])
    dbg sum([1, 2, 3])
end

fn width(span: Wide) -> Int
    span.high - span.low
end

fn sum(xs: List<Int>) -> Int
    case xs
        Pair[a, b] -> a + b
        _          -> 0
    end
end
```
<!-- expect
dbg line 15: width(Wide{low: 1, high: 20}) = 19
dbg line 16: sum(Pair[3, 4]) = 7
dbg line 17: sum([1, 2, 3]) = 0
-->

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The rule is a lambda or the name of a function returning `Bool`. It must
  be pure: a rule that prints or reads a file is an error.
- Every `Port` satisfies its rule. Arithmetic never proves a rule such as
  `Even`'s, so a function that adds two `Even`s ends with
  `must Even.option_from(a + b)`.
- A `struct` takes a rule as the last line of its body, after every field:
  `when fn s -> s.low <= s.high`.
- A subtype can't be `opaque`. It may take type parameters, which its
  parents name, bounded with `where` before `when`:
  `subtype Sorted<T> List<T> where T: Comparable`.
- A subtype must narrow: one with no rule of its own needs two parents,
  as `subtype Strict NonNegativeInt and NonZeroInt end`, and a value of every
  parent converts into it.
- A `type` over a subtype is a validated type: `type UserId PositiveInt end`
  has `UserId.option_from`, and converts to nothing.
- `NonNegativeInt and NonZeroInt` is a type wherever one is written, the
  values that are both.
- Where a `Port` meets an `Int` with no type written, as the two branches
  of an `if` or two elements of a list, the value is an `Int`. A literal
  beside a std numeric subtype that satisfies its rule is that subtype:
  with `n` a `NonNegativeInt`, `if c then n else 0` is one.
- Arithmetic gives the std numeric subtype its result's range proves:
  with `n` a `NonNegativeInt`, `n + 1` is a `PositiveInt`, `n * n` a
  `NonNegativeInt`, and `n - 1` an `Int`. A value whose range proves a
  subtype passes where one is expected, std::int's `Int64` and a rule of
  literal bounds over `Int` included. No range relates two bindings:
  `i < n` says nothing of `i`.

Spec: [Subtypes](/spec/types/#subtypes),
[Narrowing](/spec/types/#narrowing).

</div>

## See it in action

<div class="tour-examples">
<a href="/examples/rational-numbers/"><span class="tour-example-name">Rational Numbers</span><span class="tour-example-what">A divisor typed as a subtype of a struct.</span></a>
</div>

Next: [Pattern Matching, Option & Result](/pattern-matching/), which shows how
`case` takes apart every value you can now build.
