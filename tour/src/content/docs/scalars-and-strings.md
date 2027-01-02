---
title: Scalars & Strings
description: Integers, floats, decimals, booleans, strings, bytes and regular expressions.
---

Nomi has three number types: [`Int`](/reference/int/),
[`Float`](/reference/float/) and [`Decimal`](/reference/decimal/). The other
basic types are [`Bool`](/reference/bool/),
[`String`](/reference/strings/#type-string), and
[`Bytes`](/reference/bytes/#type-bytes) for binary data.

## Numbers, booleans, operators

```nomi-run
fn main()
    dbg 42 + 8
    dbg 2 * 21
    dbg 7 / 2
    dbg Int.remainder(7, 2)
    dbg -(3 + 4)
    dbg 42 > 10
    dbg True and not False
    dbg Int.pow(2, 100)
end
```
<!-- expect
dbg line 2: 42 + 8 = 50
dbg line 3: 2 * 21 = 42
dbg line 4: 7 / 2 = 3
dbg line 5: Int.remainder(7, 2) = 1
dbg line 6: -(3 + 4) = -7
dbg line 7: 42 > 10 = True
dbg line 8: True and not False = True
dbg line 9: Int.pow(2, 100) = 1267650600228229401496703205376
-->

Arithmetic and comparisons work as in most languages. An
[`Int`](/reference/int/) is a whole number of any size, so arithmetic never
overflows. `/` on `Int` drops the remainder, and `Int.remainder(7, 2)` gives it.
Nomi has no `%` operator.

The logical operators are `and`, `or` and `not`. `not` binds looser than a
comparison, so `not a == b` is `not (a == b)`.

### Dividing by a variable

Nomi doesn't compile an `Int` division that could be by zero. A literal divisor, as in
`7 / 2`, is fine. A variable has to be checked first:

```nomi-run
fn main()
    dbg average(17, 4)
    dbg average(17, 0)
end

fn average(total: Int, count: Int) -> Option<Int>
    if count == 0 then return None
    Some(total / count)
end
```
<!-- expect
dbg line 2: average(17, 4) = Some(4)
dbg line 3: average(17, 0) = None
-->

Past the check, `count` can't be zero, and the compiler knows it. Without the
check, `total / count` is the error
`` `/` divides by a NonZeroInt; `count` is an Int ``. `NonZeroInt` is the type of
the `Int`s other than zero, and `Int.remainder` takes one too.
[Validated Types & Subtypes](/validated-types-and-subtypes/#subtypes) covers such
types.

### Converting between number types

The number types never mix. With `i` an `Int`, `i + 2.5` is an error, and
`Int.to_float(i) + 2.5` is a `Float`. `Int.to_string(i)` gives the text of a
number, and `String.to_int(text)` reads one, as an `Option<Int>`.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- `/` on `Int` rounds toward zero: `-7 / 3` is `-2`. `Int.remainder` takes the
  sign of the first number, so `Int.remainder(-7, 3)` is `-1`.
  [`Int.modulo`](/reference/int/#intmodulo) is the floored form:
  `Int.modulo(-7, 3)` is `2`.
- The bitwise operators are `&&&`, `|||`, `^^^`, prefix `~~~`, `<<<` and
  `>>>`. `&&&` and the shifts bind like `*`, and `|||` and `^^^` like `+`.
- `Float.to_int` returns an `Option`: it is `None` for NaN and the infinities.
- Each arithmetic operator comes from an interface, such as
  [`Add`](/reference/add/) for `+`, which your own types can implement
  ([Operators that dispatch](/interfaces-and-dispatch/#operators-that-dispatch)).

Spec: [Integer division and remainder](/spec/expressions/#integer-division-and-remainder),
[Integer arithmetic is exact](/spec/expressions/#integer-arithmetic-is-exact),
[No Implicit Conversion](/spec/type-relations/#no-implicit-conversion).

</div>

## Number literal forms

```nomi-run
fn main()
    dbg 1_000_000
    dbg 0xFF
    dbg 0b1010
    dbg 1.0e10
end
```
<!-- expect
dbg line 2: 1_000_000 = 1000000
dbg line 3: 0xFF = 255
dbg line 4: 0b1010 = 10
dbg line 5: 1.0e10 = 10000000000.0
-->

A number can use `_` to separate digits. `0x` starts a hexadecimal number,
`0b` a binary one, and `0o` an octal one. `e` writes a number in scientific
notation.

## Exact arithmetic with `Decimal`

```nomi-run
fn main()
    dbg 0.1 + 0.2 == 0.3
    dbg 0.1d + 0.2d == 0.3d
    dbg 19.99d + 5.00d + 2.50d + 0.99d
end
```
<!-- expect
dbg line 2: 0.1 + 0.2 == 0.3 = False
dbg line 3: 0.1d + 0.2d == 0.3d = True
dbg line 4: 19.99d + 5.00d + 2.50d + 0.99d = 28.48d
-->

[`Float`](/reference/float/) is fast but not exact. It stores numbers in
binary, so `0.1 + 0.2` is not quite `0.3`. To compare a computed Float, give
the difference you accept: `Float.equal_within?(0.1 + 0.2, 0.3, 1e-9)` is
`True`. Dividing a `Float` by zero doesn't stop the program: `1.0 / 0.0` is
`+Inf`, and `0.0 / 0.0` is NaN, which
[`Float.nan?`](/reference/float/#floatnan-q) detects.

[`Decimal`](/reference/decimal/) stores numbers in base 10. Use it when a
rounding error would be a bug, as with money. A decimal literal ends in `d`.

`Decimal`'s `+`, `-` and `*` are exact. `/` keeps 34 significant digits. To
round to a number of places, name them and the rounding:
`Decimal.divide(10d, 3d, 2, .HalfEven)` is `3.33d`.

### Literals take the type they need

A literal takes the number type expected where it is written:

```nomi-run
fn main()
    price: Decimal = 19.99
    rate: Float = 1
    half: Float = 7 / 2
    dbg price * 3
    dbg rate / 4
    dbg half
    dbg 7 / 2
end
```
<!-- expect
dbg line 5: price * 3 = 59.97d
dbg line 6: rate / 4 = 0.25
dbg line 7: half = 3.5
dbg line 8: 7 / 2 = 3
-->

In `price * 3` the `3` takes `price`'s type. Where a `Float` is expected,
`7 / 2` divides two `Float`s. With nothing expected it is an `Int` division.
Only a literal does this: with `n = 3`, `price * n` is an error, since `n` is
an `Int`.

A number with `%` right after it is a percent, the number divided by 100.
A percent is a `Decimal`, so it is exact:

```nomi-run
fn main()
    dbg 12.5%
    dbg 19.99d * 15%

    width: Float = 120.0
    dbg width * 25%
end
```
<!-- expect
dbg line 2: 12.5% = 0.125d
dbg line 3: 19.99d * 15% = 2.9985d
dbg line 6: width * 25% = 30.0
-->

Beside a `Float` such as `width`, a percent is a `Float`. It is never an `Int`:
with `n` an `Int`, `n * 15%` is an error.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

NaN compares three ways, chosen so maps, sorting and patterns behave:

- `==` is reflexive: `nan == nan` is `True`, so a NaN map key is found
  again. `-0.0 == 0.0` is `True`, and the two are one key.
- `Float.compare` is a total order with NaN highest, so a sort is
  deterministic: `Float.compare(nan, nan)` is `Equal`.
- `<`, `<=`, `>` and `>=` follow IEEE 754: `nan <= nan` is `False`.

`Decimal` has no NaN or infinity, so its divisor is checked as an `Int`'s is.
Its scale shows in display but not in equality: `1.50d == 1.5d`.

Spec: [Number literals by position](/spec/literals/#number-literals-by-position),
[Percent literals](/spec/literals/#percent-literals),
[Float Special Values](/spec/types/#float-special-values),
[NaN and the three comparison behaviors](/spec/type-relations/#nan-and-the-three-comparison-behaviors),
[Decimal arithmetic](/spec/expressions/#decimal-arithmetic).

</div>

## String interpolation and concatenation

```nomi-run
import std::io

fn main()
    name = "Nomi"
    io.print("Hello, ${name}!")
    io.print("1 + 2 = ${1 + 2}")
    io.print("Hello" + ", " + "Nomi")
end
```
<!-- expect
Hello, Nomi!
1 + 2 = 3
Hello, Nomi
-->

`${expr}` inside a string inserts the value of `expr`, so you rarely convert a
value to a string yourself. `+` joins two strings.

A backslash starts an escape: `\n`, `\r`, `\t`, `\\`, `\"` and
`\u{1F600}`, a character by its Unicode number. To write a literal `${`,
write `\${`. A `$` on its own is ordinary text.

[`String.split`](/reference/strings/#stringsplit) splits at a separator,
[`String.words`](/reference/strings/#stringwords) at runs of whitespace, and
[`String.lines`](/reference/strings/#stringlines) into lines. The
[`String` reference](/reference/strings/) lists the rest.

## Text model

Nomi looks at text at three levels:

- A [`String`](/reference/strings/#type-string) is text. Its characters are
  what a reader sees: `é` and most emoji are one character each, even when
  Unicode builds them from several parts. Unicode's word for such a character
  is a grapheme. There is no `Char` type, so a single character is a `String`
  too.
- A [`Codepoint`](/reference/code_points/) is one of the numbered parts Unicode
  builds text from.
- [`Bytes`](/reference/bytes/#type-bytes) is the encoded form, for files and
  the network.

[`String.length`](/reference/strings/#stringlength),
[`String.slice`](/reference/strings/#stringslice) and
[`String.reverse`](/reference/strings/#stringreverse) count characters, not
bytes. You can't loop over a `String` directly. You choose what to walk:
[`String.graphemes`](/reference/strings/#stringgraphemes) gives its characters
and [`String.to_codepoints`](/reference/strings/#stringto_codepoints) its code
points:

```nomi-run
fn main()
    dbg String.length("café")
    dbg Iter.to_list(String.graphemes("café"))

    "a, b"
    |> String.to_codepoints()
    |> Iter.map(kind)
    |> Iter.to_list()
    |> dbg
end

fn kind(cp: Codepoint) -> String
    case cp
        ',' -> "comma"
        ' ' -> "space"
        _   -> Codepoint.to_string(cp)
    end
end
```
<!-- expect
dbg line 2: String.length("café") = 4
dbg line 3: Iter.to_list(String.graphemes("café")) = ["c", "a", "f", "é"]
dbg line 9:
  "a, b"
  |> String.to_codepoints()
  |> Iter.map(kind)
  |> Iter.to_list()
  = ["a", "comma", "space", "b"]
-->

An ASCII character in single quotes is a `Codepoint` literal: `','`, `'\n'`. It
is not a string, so `"a" == 'a'` is a type error. Use code points for scanning
and matching characters, and keep text in strings.

`Codepoint` can say what kind of character it holds, with
[`letter?`](/reference/code_points/#codepointletter-q),
[`whitespace?`](/reference/code_points/#codepointwhitespace-q) and others. They
follow Unicode, so `é` and `ж` are letters.
[`digit?`](/reference/code_points/#codepointdigit-q) is `True` only for `0` to
`9`, not for the digits of other scripts.

`==` compares strings byte by byte. The same visible text can be stored in
more than one Unicode form, and two such strings are not equal. Before
comparing text from different sources, put both in the same form with
[`String.normalize`](/reference/strings/#stringnormalize).

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A grapheme can be many code points. The family emoji `👨‍👩‍👧` is one
  grapheme of five code points, so `String.length` counts it as 1.
- Ordering compares bytes too, which is code point order. For the order a
  reader expects, use [`std::collation`](/reference/collation/).
- `'é'` is an error, since only an ASCII character is the same thing as a
  character, a code point and a byte. Outside ASCII, take a code point from
  `String.to_codepoints` or build it with
  [`Int.to_codepoint`](/reference/int/#intto_codepoint).

Spec: [Strings](/spec/types/#strings),
[Codepoint literals](/spec/literals/#codepoint-literals).

</div>

## Binary data with `Bytes`

```nomi-run
import std::io

fn main()
    raw = String.to_bytes("café")
    dbg Bytes.length(raw)
    raw |> Iter.map(Byte.to_int) |> Iter.to_list() |> dbg

    prefix = Bytes.from_list([0x67, 0x6F, 0x3A])

    case Bytes.to_string(prefix + raw)
        Ok(text)    -> io.print(text)
        Err(reason) -> io.print(reason)
    end
end
```
<!-- expect
dbg line 5: Bytes.length(raw) = 5
dbg line 6: raw |> Iter.map(Byte.to_int) |> Iter.to_list() = [99, 97, 102, 195, 169]
go:café
-->

- [`String.to_bytes`](/reference/strings/#stringto_bytes) encodes text as
  UTF-8. `é` takes two bytes, so `café` is 5 bytes.
- `+` joins two `Bytes` values.
- `Bytes.to_string` decodes UTF-8 and returns a `Result`, since the bytes
  may not be valid UTF-8.

`Bytes` holds [`Byte`](/reference/bytes/#type-byte)s. A `Byte` is not a number,
so you can't do arithmetic on it: `Byte.to_int` gives the number. An integer
literal from 0 to 255 is a `Byte` where one is expected, as in the list of
`prefix`.

For a binary format, std::bytes has a [`Builder`](/reference/bytes/#type-builder)
that writes one and a [`Cursor`](/reference/bytes/cursor/) that reads one.

## Triple-quoted strings

```nomi-run
import std::io

fn main()
    name = "Alice"

    query = """
        SELECT *
        FROM users
        WHERE name = '${name}'
        """

    io.print(query)
end
```
<!-- expect
SELECT *
FROM users
WHERE name = 'Alice'
-->

A string in `"""` quotes can span several lines. Interpolation works as
usual. The indentation that every line shares is removed.

## Raw strings

```nomi-run
import std::io

fn main()
    pattern = `\d{3,4}`
    template = `price: ${PRICE}`

    io.print(pattern)
    io.print(template)
end
```
<!-- expect
\d{3,4}
price: ${PRICE}
-->

A string in backticks is raw. Backslashes and `${...}` are kept as written.
Use it for text that contains those characters. A raw string can span
several lines, as a triple-quoted one can.

<div class="tour-details">
<p class="tour-details-label">Fine print</p>

- A raw string has no escapes at all, so it can't hold a backtick: the
  first backtick ends it.
- A triple-quoted string reads no escapes either, except `\${`, but it
  still interpolates `${...}`.
- In both forms, the newlines beside the quotes are dropped.

Spec: [Raw strings](/spec/literals/#raw-strings),
[Triple-quoted strings](/spec/literals/#triple-quoted-strings).

</div>

## Regular expressions

A [`Regex`](/reference/regex/) is written as a backtick string with the type's
name in front, as ``Regex`\d+` ``. The compiler checks the pattern, so
`` Regex`[` `` is an error before the program runs. The `String` functions that
look for text take a `Regex` as they take a `String`:

```nomi-run
import std::regex.Regex

fn main()
    text = "Order 1042 shipped, order 977 waiting"

    dbg String.contains?(text, Regex`\d+`)
    dbg String.find(text, Regex`\d+`)
    dbg String.find_all(text, Regex`(?i)order \d+`)
    dbg String.split("a, b,c ,  d", Regex`\s*,\s*`)
    dbg String.replace(text, Regex`\d+`, "#")
end
```
<!-- expect
dbg line 6: String.contains?(text, Regex`\d+`) = True
dbg line 7: String.find(text, Regex`\d+`) = Some("1042")
dbg line 8: String.find_all(text, Regex`(?i)order \d+`) = ["Order 1042", "order 977"]
dbg line 9: String.split("a, b,c ,  d", Regex`\s*,\s*`) = ["a", "b", "c", "d"]
dbg line 10: String.replace(text, Regex`\d+`, "#") = "Order # shipped, order # waiting"
-->

`String.find` returns the first match and `String.find_all` every one. `(?i)`
at the start of a pattern ignores case.

`String.captures` returns the text that each group in parentheses matched, as a
tuple:

```nomi-run
import std::regex.Regex

fn main()
    date = Regex`(\d{4})-(\d{2})-(\d{2})`
    dbg String.captures("due 2026-10-25", date)
    dbg String.replace("due 2026-10-25", date, "$3/$2/$1")
end
```
<!-- expect
dbg line 5: String.captures("due 2026-10-25", date) = Some(("2026", "10", "25"))
dbg line 6: String.replace("due 2026-10-25", date, "$3/$2/$1") = "due 25/10/2026"
-->

In the replacement text, `$1` is what the first group matched. The
[std::regex reference](/reference/regex/) covers named and optional groups, and
[Typed Literals](/typed-literals/) explains literals with a type in front.

## See it in action

<div class="tour-examples">
<a href="/examples/reverse-string/"><span class="tour-example-name">Reverse String</span><span class="tour-example-what">Reverse a string as a reader sees it.</span></a>
<a href="/examples/micro-blog/"><span class="tour-example-name">Micro Blog</span><span class="tour-example-what">Cut a post to five characters, emoji and all.</span></a>
<a href="/examples/line-up/"><span class="tour-example-name">Line Up</span><span class="tour-example-what">Write 1st, 2nd, 3rd and 11th.</span></a>
</div>

<a class="tour-examples-all" href="/examples/?chapter=scalars-and-strings">Every example that uses Scalars &amp; Strings</a>

[Collections](/collections/) is next. It puts these values into lists, maps
and sets.
