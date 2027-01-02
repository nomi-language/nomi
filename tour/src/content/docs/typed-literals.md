---
title: "Typed Literals"
description: "Put a type name in front of a string to write a date, a URL or a regex in your source. The compiler checks the text, and your own types can do the same."
---

A typed literal is a type name followed by a string, such as
`Date"2026-06-15"`. The type's own code turns the string into a value, and
the compiler checks the text:

```nomi-run
import
    std::calendar.{Date, Days}
    std::money.Money
    std::url.Url
end

fn main()
    due = Date"2026-06-15"
    price = Money"19.99 USD"
    help = Url"https://example.com/help?topic=billing"

    dbg due + Days(30)
    dbg price * 3
    dbg Url.hostname(help)
end
```
<!-- expect
dbg line 12: due + Days(30) = 2026-07-15
dbg line 13: price * 3 = Money{amount: 59.97d, currency: Currency"USD"}
dbg line 14: Url.hostname(help) = "example.com"
-->

`due` is a `Date`, `price` is a `Money` and `help` is a `Url`. None of them
is a string that some later function still has to parse.
[Dates & Times](/dates-and-times/) and [Money](/money/) cover the first two
types.

## A literal without slots is checked at compile time

A literal with no `${...}` in it has the same text every time, so the
compiler builds its value while it checks your program. If the type refuses
the text, the program does not compile:

```nomi-run error
import std::calendar.Date

fn main()
    dbg Date"2026-13-01"
end
```
<!-- expect
main.nomi:4:9: typed literal Date"2026-13-01" is invalid: invalid value: month out of range: 13
-->

So a literal without slots is the value itself. It needs no `try`, and you
can use it anywhere, including in a top-level `once`.

A literal with a slot is built when the program runs. The text in the slot
could make it invalid, so for most types the literal is then a `Result`, and
you unwrap it with `try` or `case`. A [`Regex`](/scalars-and-strings/#regular-expressions)
shows both:

```nomi-run
import std::regex.Regex

once digits = Regex`\d+`

fn main() -> Result<Unit, String>
    word = "floor"
    floor = try Regex"${word} \\d+"
    text = "room 42, floor 7"

    dbg String.find_all(text, digits)
    dbg String.find(text, floor)

    Ok(Unit)
end
```
<!-- expect
dbg line 10: String.find_all(text, digits) = ["42", "7"]
dbg line 11: String.find(text, floor) = Some("floor 7")
-->

The quotes only change how the text is read. Backticks keep every backslash,
which suits a regex, and they have no slots. Double quotes and triple quotes
work as they do for strings.

To build a value from text that arrives while the program runs, call one of
the type's functions, such as `Date.parse(text)`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A `try` on a literal without slots is an error, since the literal is
  the value, not a `Result`. The hint says to remove the `try`.
- When the program runs, a literal without slots is built once, the first
  time it is reached, even in a function that runs many times.

Spec: [A literal without slots is checked at compile time](/spec/typed-literals-and-keyword-declarations/#a-literal-without-slots-is-checked-at-compile-time).

</div>

## Checked literals

Some types can check a literal that has slots too. Such a literal is always
the value, never a `Result`. `Url` is one. It escapes each slot for the place
it stands in:

```nomi-run
import
    std::io
    std::url.Url
end

fn main()
    io.print(profile("ann b"))
end

fn profile(name: String) -> Url
    "https://example.com/users/${name}"
end
```
<!-- expect
https://example.com/users/ann%20b
-->

A slot in the host, as in `Url"https://${host}/"`, is a compile error, since
no escaping makes a value safe there.

`profile` leaves out the type name. Where a `Url` is expected, a string
literal is read as one and checked the same way, so `http.get("https://example.com/")`
needs no tag. Only a literal is read like this. A `String` value where a
`Url` is expected is still an error.

Spec: [Checked literals](/spec/typed-literals-and-keyword-declarations/#checked-literals),
[Literals typed by their position](/spec/typed-literals-and-keyword-declarations/#literals-typed-by-their-position).

## Writing your own

Any type can have literals. Implement the
[`Literal`](/reference/literals/#interface-literal) interface for it, whose
one function is [`from_fragments`](/reference/literals/#literalfrom_fragments).
This type holds one row of a CSV file, and a value in a slot can't break the
row:

```nomi-run
import
    std::io
    std::literals.{Fragment, Literal}
end

type CsvRow String end

fn main()
    name = "Lovelace, Ada"
    CsvRow(line) = CsvRow"1815,${name},London"
    io.print(line)
end

impl Literal for CsvRow
    fn from_fragments(fragments: List<Fragment<String>>) -> CsvRow
        fragments
        |> Iter.map(fn fragment ->
            case fragment
                .Static(text)   -> text
                .Dynamic(value) -> quote(value)
            end
        end)
        |> String.join()
        |> CsvRow()
    end
end

// A value with a comma or a quote in it goes in quotes.
fn quote(value: String) -> String
    if String.contains?(value, ",") or String.contains?(value, "\"") then
        "\"${String.replace(value, "\"", "\"\"")}\""
    else
        value
    end
end
```
<!-- expect
1815,"Lovelace, Ada",London
-->

Nomi splits the string into a list of
[fragments](/reference/literals/#enum-fragment). Plain text becomes a
`Static(text)` fragment, and each `${...}` becomes a `Dynamic(value)`
fragment. `from_fragments` turns the list into a value of your type.

[`Sql`](/reference/sql/#type-sql) from `std::sql` works the same way, but it
keeps each value apart from the SQL as a query parameter, so a value can
never change what a query does. [Databases](/databases/#parameters) shows
it.

`from_fragments` can also return a `Result`. Then an `Err` for a literal
without slots is a compile error with that error's message, as with
`Date"2026-13-01"` above.

The compiler runs `from_fragments` itself, so the function has to work from
the text alone. If it prints, reads a file, asks for the time or never
finishes, a literal without slots is a compile error that says so.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- The impl chooses what a slot must hold. `Fragment<String>` takes only
  `String` values, and a slot of another type is an error at the slot. An
  interface such as `Display` takes any implementor.
- You can implement `Literal` for a type your package declares
  ([The orphan rule](/modules-and-imports/#the-orphan-rule)).
- To check a literal that has slots, as `Url` does, implement
  [`CheckedLiteral`](/reference/literals/#interface-checkedliteral) instead.
- A prefix that is not a type in scope, or a type with no impl, is an error
  that names what to write.

Spec: [Typed literals](/spec/typed-literals-and-keyword-declarations/#typed-literals),
[Desugaring](/spec/typed-literals-and-keyword-declarations/#desugaring),
[Typed literal forms](/spec/literals/#typed-literal-forms).

</div>

[Modules & Imports](/modules-and-imports/) is next. It covers how a program
is split across files.
