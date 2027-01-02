---
title: Validated Types & Subtypes
description: A rule on a type, a subtype or a struct, how a value gets into it, and when the compiler already knows that a value fits.
---

A type can carry a rule that every one of its values passes. The rule is checked
when a value is made, so a function that takes the type never checks it again.
This chapter covers the three ways to write a rule, how a value gets into such a
type, and when the compiler already knows that a value fits.

## Validated types

The `type Email String end` in
[Distinct types](/tour/structs-enums-distinct/#distinct-types) accepts any
`String`, even one with no `@`. A `when` rule says which strings are allowed. It
is a function that returns `True` for a good value:

```nomi-run
type Email String
    when fn s -> String.contains?(s, "@")
end

fn main()
    dbg welcome(Email("ada@example.com"))
    dbg sign_up("bo@example.com")
    dbg sign_up("bo")
end

fn sign_up(typed: String) -> String
    case Email.option_from(typed)
        Some(email) -> welcome(email)
        None        -> "${typed} is not an email address"
    end
end

fn welcome(Email(address)) -> String
    "welcome, ${address}"
end
```
<!-- expect
dbg line 6: welcome(Email("ada@example.com")) = "welcome, ada@example.com"
dbg line 7: sign_up("bo@example.com") = "welcome, bo@example.com"
dbg line 8: sign_up("bo") = "bo is not an email address"
-->

`welcome` takes an `Email`, so it needs no check, and nobody can hand it a plain
`String`. A value becomes an `Email` in one of three ways:

- **As a literal.** `Email("ada@example.com")` is checked when the program is
  compiled, so `Email("ada")` doesn't compile.
- **Through `Email.option_from`.** It checks a value that is known only when the
  program runs, and returns an `Option<Email>`. Any validated type has it.
- **With `must`.** Where your own code guarantees the value,
  `must Email.option_from(text)` is the `Email`, and a wrong guarantee stops the
  program.

`Email(typed)` is an error, since `typed` could be any `String`:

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

## Subtypes

An `Email` is a type of its own, so it doesn't pass where a `String` is expected.
Sometimes you want the rule without a new type. A port number is an `Int` from 1
to 65535, and code that has one still wants to print it and compare it as an
`Int`. A `subtype` is the values of another type that a rule allows:

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg serve(8080)
    dbg connect("443")
    dbg connect("99999")
end

fn connect(text: String) -> String
    case String.to_int(text)
        Some(Port(port)) -> serve(port)
        _                -> "bad port: ${text}"
    end
end

fn serve(port: Port) -> String
    kind = if port < 1024 then "system" else "user"
    "listening on ${port}, a ${kind} port"
end
```
<!-- expect
dbg line 6: serve(8080) = "listening on 8080, a user port"
dbg line 7: connect("443") = "listening on 443, a system port"
dbg line 8: connect("99999") = "bad port: 99999"
-->

A `Port` is an `Int`, so `serve` can compare it with 1024, and a `Port` passes
wherever an `Int` is expected. Nothing goes the other way without a check.

A literal is checked when the program is compiled, as in `serve(8080)`, and
`Port.option_from` checks any other `Int`. The subtype's name is also a pattern
that runs the rule. `Some(Port(port))` matches when the text was a number and the
number is a `Port`. So `connect` checks the text once, where it enters the
program, and `serve` can trust what it gets.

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

### The subtypes that come with Nomi

These need no import:

- `NonZeroInt`, `NonNegativeInt` and `PositiveInt`, and the same three for
  `Float` and `Decimal`.
- `NonEmptyString`, and `NonEmptyList<T>`, `NonEmptyVector<T>`, `NonEmptyMap<K, V>`
  and `NonEmptySet<T>`.

The standard library takes them where another value would make no sense.
`Iter.chunks` splits a list into pieces of a size, and the size is a
`PositiveInt`, so `Iter.chunks(xs, 0)` doesn't compile. It returns them as well:
`List.length` gives a `NonNegativeInt`, and `String.split` a
`NonEmptyList<String>`, whose first item
[`NonEmptyList.first`](/std/lists/#nonemptylistfirst) gives with no
`Option`.

## Structs with a rule

A struct's rule goes after its fields, and is about the fields together:

```nomi-run
struct Span
    low:  Int
    high: Int

    when fn s -> s.low <= s.high
end

fn main()
    dbg Span{low: 1, high: 5}
    dbg between(3, 30)
    dbg between(30, 3)
end

fn between(a: Int, b: Int) -> Option<Span>
    Span.option_from({low: a, high: b})
end
```
<!-- expect
dbg line 9: Span{low: 1, high: 5} = Span{low: 1, high: 5}
dbg line 10: between(3, 30) = Some(Span{low: 3, high: 30})
dbg line 11: between(30, 3) = None
-->

`Span{low: 1, high: 5}` is checked when the program is compiled, so its fields
must be literals too. For anything else, `Span.option_from` takes the fields as an
anonymous struct. An update such as
`{..span, high: 3}` could break the rule, so it is an error: build the new value
with `option_from`.

## When the compiler already knows

A value that your code has checked doesn't need `option_from`. The compiler
follows the checks, and past one it treats the value as the subtype:

```nomi-run
fn main()
    dbg rating(3)
    dbg rating(0)

    dbg line_up(["Ada", "Bo", "Cy"])
    dbg line_up([])

    dbg underline("Totals")
end

// A comparison: past `n > 0`, `n` is a PositiveInt.
fn rating(n: Int) -> String
    if n > 0 then stars(n) else "unrated"
end

fn stars(n: PositiveInt) -> String
    String.repeat("*", n)
end

// A pattern: in the arm `[_, ..]`, `names` is a NonEmptyList.
fn line_up(names: List<String>) -> String
    case names
        []      -> "nobody"
        [_, ..] -> "${NonEmptyList.first(names)} to ${NonEmptyList.last(names)}"
    end
end

// Arithmetic: a length is 0 or more, so the sum is too.
fn underline(title: String) -> String
    String.repeat("=", String.length(title) + 2)
end
```
<!-- expect
dbg line 2: rating(3) = "***"
dbg line 3: rating(0) = "unrated"
dbg line 5: line_up(["Ada", "Bo", "Cy"]) = "Ada to Cy"
dbg line 6: line_up([]) = "nobody"
dbg line 8: underline("Totals") = "========"
-->

- **A comparison with a constant** narrows a number, in the branch it guards and
  after an `if` that returns. This is how `if count == 0 then return None` lets
  you divide by `count`.
- **A pattern** narrows the value it is matched against. So does a subtype's
  name: in `if n is Port(_) then serve(n)`, `n` is a `Port` in the branch.
- **Arithmetic** keeps track of a number's range. The count that `String.repeat`
  takes is a `NonNegativeInt`, and a length plus 2 is one.

Only a parameter or a local binding narrows. To check a field such as
`user.age`, bind it first.

The spec has the [complete rules](/spec/types/#narrowing).

## Which one to write

| Declaration | Passes as its base | Pick it when |
|---|---|---|
| `type Email String` with a rule | No | The value is a thing of its own that must not mix with other strings: an email address, a user id. |
| `subtype Port Int` with a rule | Yes | Callers go on using the value as its base: a port, a size that is not zero. |
| `struct Span` with a rule | It has no base | Two values must agree, as the ends of a span do. |

Look for a subtype in the list above before you declare one.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The rule is a lambda or the name of a function that returns `Bool`. It must
  be pure: a rule that prints or reads a file is an error.
- A subtype can narrow several others, joined by `and`, and then needs no rule
  of its own: `subtype PositiveInt NonNegativeInt and NonZeroInt end`.
- A parameter can ask for two at once: `n: NonNegativeInt and NonZeroInt`.
- A subtype can take type parameters, bounded with `where` before `when`:
  `subtype Sorted<T> List<T> where T: Comparable`.
- A `type` over a subtype is a validated type: `type UserId PositiveInt end`
  has `UserId.option_from`.
- A list literal with an item in it is a `NonEmptyList` where one is expected,
  whatever the item is, so `[name]` needs no check.
- Where a `Port` meets an `Int` with no type written, as in the two branches of
  an `if`, the value is an `Int`.

Spec: [Validated types](/spec/types/#validated-types),
[Subtypes](/spec/types/#subtypes).

</div>

## See it in action

<div class="tour-examples">
<a href="/examples/rational-numbers/"><span class="tour-example-name">Rational Numbers</span><span class="tour-example-what">A divisor typed as a subtype of a struct.</span></a>
</div>

[Generics](/tour/generics/) is next. It writes one function or type that works
with many types.
