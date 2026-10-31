# Nomi Language Specification

Nomi is a fully immutable, functional-first, statically typed language. Types are inferred within a function; function signatures are annotated. Programs run on a bytecode VM (see the [tooling reference](/tooling/building/)).

---

## 1. Introduction

This document says what the language does. A feature described here works unless it carries a `Status: not yet implemented` callout. How parts of it are built is in [`implementation-notes.md`](implementation-notes.md). The standard library's types and functions are documented in the [standard library reference](/reference/), and the `nomi` command, `nomi.toml`, dependencies and builds in the [tooling reference](/tooling/). Open design questions are in the [roadmap](roadmap.md).

## 2. Lexical structure

### Source text

> **Line ends.** A source file's lines may end in `\n` or `\r\n`, and the
> two mean the same program: a multi-line string or a comment holds no
> `\r` from a `\r\n` line end. `nomi fmt` writes `\n`.

### Shebang line

A file may begin with a `#!` line so that it runs as an executable script
([tooling reference](/tooling/commands/#scripts-nomi-file)). The `#!` must be the file's first two bytes; the compiler
ignores the rest of that line, and line numbers count it, so everything after
it keeps its source position in diagnostics, test reports and the editor.
`#!` anywhere else is a syntax error (`` a `#!` line is allowed only as the
first line of a file ``). `nomi fmt` keeps the line as written, minus trailing
whitespace; a blank line after it stays one blank line, and no blank line
stays none.

```nomi
#!/usr/bin/env nomi
import std/io

fn main() {
    io.print("hi")
}
```

### Comments

Line comments:

```nomi
// This is a comment
```

Doc comments use triple-slash (`///`) and attach to the declaration that follows:

```nomi
/// An integer of any size.
host type Int

/// Returns the absolute value of n.
host fn abs(n: Int) -> Int

/// A value that may or may not be present.
enum Maybe<T> {
    Some T
    None
}
```

- No block comments
- A line comment may sit inside a bracketed, comma-separated list: a call's arguments; a list, vector, set, map, tuple or struct literal; a function's or lambda's parameters; type parameters and type arguments; a list, vector, set, tuple, map, struct or variant pattern; a destructure; and an import's `{...}` selector. It goes on a line of its own before an item, after the opening bracket, after the last item, or at the end of a line after an item's comma. `nomi fmt` writes a list holding a comment one item per line, keeping each comment where it was:

```nomi
import std/io

fn add(a: Int, b: Int) -> Int {
    a + b
}

fn main() {
    total = add(
        // the base
        1,
        2, // the step
    )

    io.print(total)
}
```

- Doc comments show in editor hovers and in generated documentation
- A `///` comment with no declaration after it to document (above an `import` or a `test` block, for instance) is a parse error; write `//` or `//#` there
- A `//!` line is an attached test (§17), so `//!` must start its line: after code on the same line (`x = 1 //! note`) it is a parse error; write `//` there
- Inside a body, a `///` line is a parse error (a doc comment documents the declaration after it), and so is a `//!` line not followed by a nested declaration; the language server offers a quick fix that makes each such line of the run a `//` comment

File-level documentation uses `//#`. To the compiler these are ordinary line
comments. They are not doc comments and do not attach to any declaration, so a
module description written as `//#` at the top of a file does not become the
first declaration's hover. The standard library reference collects a module's
`//#` lines as its page intro:

```nomi
//# Operations on the persistent linked `List<T>` type. Use `Iter` owner
//# functions for lazy pipelines over any `Iter<T>`.

/// Returns the next element and remaining list, or None if empty.
pub fn list_next(list: List<T>) -> Maybe<#(T, List<T>)> {
    ...
}
```

### Naming Conventions

| Entity               | Convention              | Example                        |
| -------------------- | ----------------------- | ------------------------------ |
| Types (`type`, `interface`, `typealias`) | PascalCase (required) | `User`, `HttpRequest` |
| Enum variants        | PascalCase (required)   | `Some(T)`, `Active`, `True`    |
| Type parameters      | PascalCase (required)   | `T`, `Elem`                    |
| Functions            | snake_case              | `fn parse_input()`             |
| `once` bindings      | snake_case              | `once max_retries = 3`         |
| Struct fields        | snake_case              | `name`, `email`, `age`         |
| Variables/bindings   | snake_case              | `user_name`, `max_retries`     |
| Modules              | snake_case              | `users`, `http`, `math_utils`  |

Visibility is declared by the optional `pub` modifier on each declaration (see §14 *Visibility*). PascalCase is a style rule for types and enum variants, not a visibility mechanism. The lexer enforces the leading-character rule (lowercase identifiers are `IDENT`, uppercase are `TYPE_IDENT`); the analyzer further checks that PascalCase names contain no underscores and snake_case names contain no uppercase letters, so violations like `Http_Request` or `userName` are flagged at compile time.

An identifier is letters, digits and `_`; a `?` right after one is the postfix `?` (§11), so `f?(x)` propagates `f` and calls its payload. A function, binding or field that answers a `Bool` is named for what it asks. A state or an adjective takes `is_` or `has_`: `is_empty`, `is_leap_year`, `has_tests`. A verb stays bare: `contains`, `starts_with`, `any`, `matches`.

A `!` written right after an expression, `Map.get(m, k)!`, unwraps its `Result` or `Maybe` and traps on a failure (§11 *Unwrapping with `!`*). A `?` there, `Map.get(m, k)?`, passes the failure to the caller (§11 *Propagating with `?`*).

A binding-position identifier that starts with a single `_` is a discard name. It still follows snake_case spelling, but it intentionally does not enter scope.

### Operators and punctuation

`=` is not a general expression operator and does not mean mutation. It has a
pattern-match role only where the left side is a binding, control-flow, or
assertion pattern, including ordinary local bindings, destructuring bindings,
parameter patterns, `if Pattern = expr`, bindings with `else`
(`Pattern = expr else { ... }`), and pattern assertions
(`assert Pattern = expr`). Other syntactic uses of the same glyph are
declaration punctuation: parameter defaults
(`port: Int = 8080`), struct/enum field defaults, `once` initializers,
`defer cleanup(value)`, and application-field overrides
(`with App.logger = logger`) introduce or configure values but do not
perform a pattern match.

### Statement ends

- A statement that starts right after the end of another, with no space, newline or `;` between them, is a parse error at its first token: `p = Point{}` is ``unexpected `{` right after the end of a statement``, rather than a binding followed by an empty block. Statements on one line separated by a space are unchanged.

Expressions are separated by newlines. Semicolons are supported but not required — the compiler inserts them at newlines (like Go). Explicit semicolons allow multiple expressions on one line: `{ database.save(db, page)?; count + 1 }`. The formatter normalizes multi-expression blocks to use newlines.

A newline ends an expression only where the expression could end. A line that starts with an operator no expression can start with, `|>`, a comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`), `and` or `or`, continues the expression on the line above, so a long comparison or condition breaks before its operator:

```nomi
test "a long comparison" {
    assert line_up.format("Ingrid", 22)
        == "Ingrid, you are the 22nd customer we serve today. Thank you!"
}

fn is_rectangle(grid: Grid, top: Int, left: Int, bottom: Int, right: Int) -> Bool {
    bottom > top
        and right > left
        and corners_meet(grid, top, left, bottom, right)
        and has_whole_sides(grid, top, left, bottom, right)
}
```

An arithmetic operator (`+`, `-`, `*`, `/`, `%`) at the start of a line does not continue the expression, since `-` also starts one: `+ 2` alone on a line is the error ``` `+` cannot start a line: the line break ended the expression before it ```, and the operator goes at the end of the line above instead.

`nomi fmt` writes a comparison or boolean operation too long for its line with a break before the operator, the rest one indent in, and every `and` (or every `or`) of a chain on a line of its own; a right operand that is a bracketed literal stays after the operator and breaks inside its brackets.

## 3. Literals

### Integers

```nomi
42 // decimal

1_000_000 // underscores for readability

0xFF // hexadecimal

0b1010 // binary

0o77 // octal (Go/Rust style, not C-style 077)
```

An integer literal is an `Int`, except where a `Byte` is expected.

### Byte literals

An integer literal written where a `Byte` is expected is a `Byte`, as Rust,
Go and Swift give a literal the type its position expects:

```nomi
b: Byte = 0x81

bytes: List<Byte> = [0x81, 0x00, 0b0111_1111]

data = Bytes.from_list([104, 105])

fn tag(b: Byte) -> String {
    case b {
        0x00 -> "nul"
        0x7F -> "del"
        _ -> "other"
    }
}
```

A Byte is expected in an annotated binding or `once`, an argument to a
`Byte` parameter, a `Byte` field of a struct literal, a parameter's default,
a function's result (its last expression or a `return`), an element, key or
value of a collection or tuple literal whose type is expected, a payload of
a generic constructor whose result is expected (`Some(0x81)` as a
`Maybe<Byte>`), each branch of an `if` or `case` whose value is expected, and
an arm pattern over a `Byte` (`0x80 -> ...`, `Some(0x80) -> ...`). Without an
expected type, a literal element or branch after a `Byte` one is a `Byte`
too (`[b, 0x42]`, `if keep { b } else { 0x00 }`). In a comparison, and in
`&&&`, `|||` and `^^^`, a literal operand takes `Byte` from the other operand
(`b == 0x80`, `0x80 == b`, `bytes == [0x81, 0x00]`, `b &&& 0x7F`). A generic
call is checked left to right, so in `Iter.map(bytes, fn b -> b &&& 0x7F)`
the lambda's `b` is a `Byte` from `bytes` and the literal follows it.

Only the literal itself, or the literal under a unary minus, takes its type
from its position. A literal anywhere else stays an `Int` (`n = 0x81` is an
`Int`), and an `Int` value never becomes a `Byte`: `b: Byte = n` is a type
mismatch, and `Int.to_byte(n)` converts one, answering `None` outside the
range. `Byte` has no arithmetic, so `b + 1` is still an error.

A literal in a `Byte` position whose value is outside 0 to 255 is a compile
error that names the range, in any spelling: `` `300` does not fit in a Byte
(0 to 255) ``, `` `0x100` does not fit in a Byte (0 to 255) ``, and the same
for `-1`. `-0` is refused too: a Byte literal has no sign.

### Floats

```nomi
3.14 // basic float

0.5 // leading zero required (.5 is not allowed)

1.0 // trailing digit required (1. is not allowed)

1.0e10 // scientific notation

2.5e-3 // negative exponent

1_000.123_456 // underscores in floats
```

### String Literals

Two forms:

**Single-line strings** — escapes and interpolation:

```nomi
"Hello, ${name}!\n"
```

A string literal of any form, raw and typed ones included, holds UTF-8 text. A byte in its body that is not part of a UTF-8 sequence is a compile error: no escape writes one, so `String` stays UTF-8.

Escape sequences: `\n` (newline), `\r` (carriage return), `\t` (tab), `\\` (backslash), `\"` (quote), `\u{1F600}` (Unicode scalar value: braces required, 1–6 hex digits, at most U+10FFFF and not a surrogate U+D800–U+DFFF). These are the only escapes. Any other backslash sequence is a compile error rather than being kept as literal text or coerced to U+FFFD: for example `\q`, a brace-less `\uXXXX`, `\u{}` or `\u{0000041}` with no digits or more than six, `\u{110000}` above U+10FFFF, or a surrogate `\u{D800}`.

`${expr}` interpolates an expression, and `\${` writes a literal `${`. That pair is the only special one: braces, `$`, `#` and `#{` need no escape.

**Triple-quoted strings** — multi-line, raw (no escapes), interpolation still works:

```nomi
query = """
    SELECT *
    FROM users
    WHERE name = '${name}'
    """
```

- No escape processing — backslashes are literal
- Interpolation with `${}` still works; `\${` writes a literal `${`, the one backslash sequence a triple-quoted string reads

**Indentation rules** (applied in order):

1. **Leading-newline strip**: If the opening `"""` is immediately followed by a newline, that newline is removed.
2. **Indentation baseline**: The strip baseline is the **minimum leading whitespace across all non-blank body lines and the closing-delimiter line**. That prefix is removed from the start of each line. Blank (empty or whitespace-only) lines are excluded from the minimum calculation; their content is stripped of whatever leading whitespace they have, up to the baseline length. This matches Java text blocks (JEP 378), Swift multi-line strings, Python `textwrap.dedent`, and Kotlin `trimIndent`.
3. **Trailing-newline strip**: The newline immediately before the closing `"""` is removed.

These rules apply to triple-quoted strings whether or not the body contains interpolation.

For example:

```nomi
q = """
    SELECT *
    FROM users
    """
```

All non-blank body lines and the closing-delimiter line are at four spaces, so the baseline is 4. The body is `"SELECT *\nFROM users"` — the leading newline after the opening `"""` is stripped, the four-space baseline is removed from each line, and the newline before the closing `"""` is stripped.

When body lines have different indents, the **shortest** non-blank line wins:

```nomi
sql = """
    SELECT *
      FROM users
    """
```

`SELECT *` is at 4 spaces, `FROM users` is at 6, the closing-delimiter line is at 4. The minimum is 4, so 4 spaces are stripped from each line: the body is `"SELECT *\n  FROM users"` — `SELECT *` flush left, `FROM users` keeps its 2 extra spaces of relative indent. Lines indented *less* than the closing-delimiter line don't have leading whitespace silently leak into the value; they re-anchor the baseline instead.

**Literal `${`**: Write `\${` for a literal `${...}` in a string. `"\${HOME}"` produces the text `${HOME}` — useful for shell snippets and templating-language content. A `$` not followed by `{` is ordinary text, so `$5` and `$$` need nothing; `$${n}` is a `$` followed by an interpolation.

**Hashes**: `#`, `##` and `#{` are ordinary text in a string. `#{...}` is a struct literal in code (§4) and nothing inside a string.

**Interpolation dispatches `Display`**: `${expr}` calls `Display.to_string(expr)` at runtime. The value's type must implement `Display` (via an `impl Display for T { ... }` block or `derive Display`); otherwise interpolation errors. See *Display and Debug* at the end of §4 *Strings* for the full rule table.

### Raw strings

A backtick-delimited literal opens a **raw string**:

- `` `...` `` — single-line raw
- A backtick literal spanning multiple lines — multi-line raw

**Semantics** — inside a raw string, the body is verbatim text:

- `${...}` is **not** parsed as interpolation; the characters `$`, `{`, ..., `}` are literal.
- `\${` is not an escape; the backslash stays.
- Backslashes are literal (same as triple-quoted non-raw).

For multi-line raw strings, the indentation rules from the previous subsection still apply: leading-newline strip, min-indent baseline strip, trailing-newline strip.

**When to use it** — embedded DSLs with literal backslashes or interpolation markers: regex patterns such as `\d{3,4}`, and shell scripts or templates containing `${...}`, which a quoted string would read as interpolation unless written `\${`.

```nomi
regex = `\d{3,4}` // literal backslash-d, literal braces

shell = `
    for f in *.sh; do
        echo "${f%.sh}"
    done
    `

// ${f%.sh} preserved verbatim
template = `price tag: $${PRICE}` // literal $$ {PRICE}
```

**Raw strings cannot contain a backtick**: the body ends at the first bare backtick. There are no variable-length delimiters like Rust's `r#"..."#`.

Backticks also compose with typed literals (for example, `` Regex`\d+` `` and multi-line `Bash` raw literals). Because a raw body is always fixed text, a backtick typed literal whose handler can fail is checked at compile time and has the handler's success type: `` Regex`\d+` `` is a `Regex<Unit>` (a regex's type names its capture groups, [std/regex](/reference/regex/#capture-types)), and `` Regex`[` `` is a compile error. See "Typed literals" below.

### Codepoint literals

A single-quoted literal is a `Codepoint`, the scalar value of one ASCII character:

```nomi
'a' // Codepoint 97

'\n' // Codepoint 10

'\'' // the single quote, Codepoint 39

'\u{7F}' // DEL, Codepoint 127

'a'..='z' // the 26 lowercase letters, as a Range<Codepoint>

'0'..'9' // the digits 0 through 8

case cp {
    '(' -> Open
    ')' -> Close
    ' ' -> Space
    '\t' -> Space
    _ -> Other
}
```

The literal is infallible: its type is std's `Codepoint` whatever the file has in scope. `Codepoint` is in the prelude, so naming the type needs no import either.

- It is not text: `"a" == 'a'` is a type error (String vs Codepoint), and `Codepoint.to_string('a')` or `"${'a'}"` turns one into a one-character string.
- It compares, orders and hashes as a `Codepoint`, so `cp == ','` and `cp >= 'a'` work, and a range of codepoint literals iterates (`Codepoint` is `Discrete`).
- It is a pattern too, at the top of a `case` arm or inside a variant, tuple or struct pattern. A `case` on a `Codepoint` whose arms test literals needs a `_` arm. There are no range patterns, for codepoints or for `Int`.

**ASCII only (U+0000–U+007F).** For ASCII the codepoint, the UTF-8 byte and the grapheme are the same thing, so `'a'` cannot mean anything other than what it looks like. Above 127 they come apart: `é` is one grapheme, but it is one codepoint (U+00E9) precomposed or two (`e` + U+0301) decomposed, and two UTF-8 bytes either way. A literal there would have to pick one reading, so text stays a `String` (`"é"`), and another scalar value comes from `Int.to_codepoint(0xE9)`, which returns a `Maybe` because it validates.

**What a Codepoint offers.** Besides the literal and `Int.to_codepoint`, `std/code_points` gives `Codepoint.to_int`, `Codepoint.to_string` (`Display`), `next`, `steps_between` and `step_by` (`Discrete`, `Steppable`), and six classifiers:

| Function | Answers |
|---|---|
| `Codepoint.is_letter(cp) -> Bool` | Unicode general category L (Lu, Ll, Lt, Lm, Lo), Go's `unicode.IsLetter`. `é`, `ж` and `中` are letters; U+0301 COMBINING ACUTE ACCENT is not. |
| `Codepoint.is_digit(cp) -> Bool` | ASCII `'0'` through `'9'` only. Arabic-Indic `٣` and full-width `１` are not digits here. |
| `Codepoint.to_digit(cp) -> Maybe<Int>` | `Some(0)` through `Some(9)` for ASCII `'0'` through `'9'`, `None` for everything `is_digit` rejects. |
| `Codepoint.is_whitespace(cp) -> Bool` | The Unicode White_Space property, Go's `unicode.IsSpace`: `' '`, `'\t'`, `'\n'`, U+00A0, U+3000 and the rest. |
| `Codepoint.is_upper(cp) -> Bool` | General category Lu, Go's `unicode.IsUpper`. |
| `Codepoint.is_lower(cp) -> Bool` | General category Ll, Go's `unicode.IsLower`. |

`is_digit` and `to_digit` are ASCII-only on purpose: a phone number, a checksum or a number to parse means ASCII digits. There is no function for Unicode decimal digits (category Nd). A title-case letter such as `ǅ` (U+01C5, category Lt) is a letter but neither `is_upper` nor `is_lower`, and so is a letter without case, such as `中`. The Unicode answers come from the Go toolchain's tables, so they follow its Unicode version.

```nomi
String.to_codepoints("Call 555-0134")
|> Iter.map(Codepoint.to_digit)
|> Maybe.values() // [5, 5, 5, 0, 1, 3, 4]
```

**Escapes.** The 95 printable ASCII characters are written directly, except the single quote and the backslash, which are written `'\''` and `'\\'`. A control character (U+0000–U+001F, U+007F) has to be escaped. The escapes are the string escapes with the literal's own delimiter in place of the string's: `\n`, `\r`, `\t`, `\\`, `\'` and `\u{...}` (braces, 1–6 hex digits, at most `7F` here).

There is no `\0`, as in strings: write `'\u{0}'`. Each literal escapes only its own quote: `\"` is an error in a codepoint literal (write `'"'`), and `\'` is an error in a string (write `"it's"`).

These are compile errors, each naming the literal: an empty `''`; more than one character (`'ab'`, which suggests `"ab"`); a character or `\u{...}` above U+007F (`'é'`, which suggests `"é"` or `Int.to_codepoint`); a control character written directly; an unknown escape; and a literal with no closing quote on its line.

### Literal forms

Every literal of a built-in shape except a list starts with that shape's symbol: `#` for the indexed and product shapes (vector, struct, tuple) and `%` for the hashed ones (map, set). A type built on a shape writes its name right after the symbol. The shape comes from the first token and the token after the name, never from what a name declares:

| Shape | Unnamed | Named | Update | Pattern |
|---|---|---|---|---|
| struct | `#{x: 1}` | `#Point{x: 1}`, `#geo.Point{x: 1}`, `#Shape.Circle{radius: 1.0}`, `#.Circle{radius: 1.0}` | `#{..p, x: 2}`, `#{.., x: 2}` | `#{x, y}`, `#Point{x, y}`, `#.Circle{radius}` |
| tuple | `#(a, b)` | `#Pair(1, "x")` | | `#(a, b)`, `#Pair(a, b)` |
| vector | `#[1, 2]`, `#[]` | `#Path[1, 2]`, `#.Items[1, 2]` | `#[..v, x]`, `#[x, ..v, ..w]`, `#[.., x]` | `#[first, ..rest]`, `#[.., last]`, `#[a, b]`, `#Path[a, ..]` |
| list | `[1, 2]`, `[]` | `Ids[1, 2]`, `.Items[1, 2]` | `[x, ..xs]`, `[..xs, x, ..ys]`, `[x, ..maybe, ..iter]`, `[x, ..]` | `[first, ..rest]`, `[a, b]` |
| map | `%{"k" => v}`, `%{}` | `%Kvs{"k" => 1}`, `%Json.Obj{"k" => v}`, `%.Obj{"k" => v}` | `%{..m, k => v}`, `%{k => v, ..m, ..n}`, `%{.., k => v}` | `%{"k" => v}`, `%Kvs{"k" => v}` |
| set | `%[1, 2]`, `%[]` | `%Tags["a"]` | `%[..s, x]`, `%[x, ..s, ..t]`, `%[.., x]` | `%["admin", ..rest]`, `%["admin", ..]`, `%[1, 2]` |

- A spread has no named form: the base already carries the type (`#Point{..q, x: 1}` is `struct spread \`..\` has no named form; write \`#{..base, field: value}\``).
- A list, vector, set or anonymous map literal takes any number of `..` spreads, anywhere among its elements: `[1, ..xs, 2, ..ys]`, `%[..s, ..t]`, `%{"a" => 1, ..m, ..n}`. The literal is its parts joined in the order written, and is still its own collection.
  - A list's and a vector's parts are concatenated, and a set's are unioned.
  - A map's parts apply left to right: a later key replaces an earlier key's value and keeps the earlier key's position, as Map's `+` does. So `%{"a" => 0, ..m}` is `m` with a default for `"a"`, and `%{..m, "a" => 0}` is `m` with `"a"` replaced.
  - A spread in a list, vector or set literal is any `Iter` of the literal's elements: a collection of the literal's own type, a `Maybe` (zero or one element), a `Range`, another collection, a lazy `Iter` chain, or any type with an `impl Iter`. Its elements join in the order it hands them out, so `["a", ..maybe_line, ..lines |> Iter.map(String.trim)]` is a list. `nomi fmt` writes a spread of a range in parentheses, `[0, ..(1..4)]`, so the two `..` do not run together.
  - A spread that is no `Iter` is `list spread \`..\` requires an Iter of the list's elements, got Int` (or `vector`, `set`). One of other elements is `list spread element type mismatch: String vs Int` (`vector spread element type mismatch: expected Int, got String`).
  - A map spread must be a map of the literal's type (`map spread type mismatch: expected Map<String, Int>, got Map<Int, Int>`), since its entries are keys and values, not elements.
  - A vector, set or map literal of one spread of its own type and no element is that spread's value, and is the error `a set spread with no elements is its base value; write \`s\`` (or `vector`, `map`). `%[..s, ..t]` joins two sets, and a lone spread of another `Iter`, `%[..maybe]` or `#[..iter]`, builds the collection from it.
  - The spreads are evaluated first, from left to right, then the elements from left to right. Each expression runs once.
- A spread shares the collection it spreads, and costs only the elements added, where the collection allows it: a list's last spread when nothing follows it (`[x, ..xs]` puts `x` in front of `xs`), and a set's or map's first spread (`%[..s, x]` inserts `x` into `s`, and `%{..m, k => v}` puts `k` into `m`).
  - Any other spread is copied, as `xs + [3]`, `Set.union` and Map's `+` copy: `[..xs, 3]` is O(n) in `xs`, and `%{"a" => 0, ..m}` merges all of `m`.
  - A vector spread is one `Vector.concat` wherever it stands.
  - A spread that is another `Iter` is first collected into the literal's collection, as `Iter.to_list`, `Iter.to_vector` or `Iter.to_set` would, and then joined like a spread of it.
- Types are written without a symbol, except a tuple's and an anonymous struct's: `Vector<T>`, `Set<T>`, `Map<K, V>`, `#(Int, Int)`, `#{x: Int}`.
- A plain `{` only opens a block, and a name followed by `{` never starts a literal. `Point{x: 1}`, `.Circle{radius: 1.0}`, `Kvs{"a" => 1}` and `Map{"a" => 1}` are parse errors, and `Vector[1]` and `Set[1]` are list literals naming a type that is not a list type.
- A payload variant and a distinct type over a scalar are calls, not literals: `Some(1)`, `.Circle(2.0)`, `UserId(5)`.

### Struct update by spread

`#{..base, field: value}` is the same operation written as a literal. One spread, written first, followed by the fields that change.

```nomi
updated = #{..point, x: 9}
```

**A spread changes at least one field.** `#{..point}` is rejected (`a struct spread with no fields is its base value; write \`point\``): values are immutable and have no identity, so a copy could do nothing the value itself does not.

**The result has the spread head's type.** A nominal struct in gives that nominal struct out, an anonymous struct in gives an anonymous struct out — which is `Struct.update`'s `update(original: self, …) -> self` rule in literal form. That is also why there is no named spelling: `#Cfg{..base, f: v}` is rejected (`struct spread \`..\` has no named form; write \`#{..base, field: value}\``), because the head already carries the type and the name would repeat what the compiler knows.

**Exactly one spread, and it must be the first element.** Two spreads and a spread after a field are both `struct spread \`..\` must be the first element`.

**Position differs from the collection spreads.** A list, vector, set or map literal takes spreads anywhere, any number of them (§3 *Literal forms*), since joining collections is what those spreads do. A record update joins nothing: its order is pure notation, and base-then-overrides is the only order under which "a later field wins" is true.

**The fields are checked exactly as an ordinary struct literal's are**, by the same validator: an unknown field name is a compile error, and each value is checked against the head's declared field type, so an interface-typed or type-parameter field stays as lenient here as in `#Cfg{...}`. One rule differs, and only in an update: a *missing* field is never an error, because the spread supplies every field. A field written as a literal with a bare `..` updates that field's current value (*Nested updates* above).

**The two forms are the same operation.** A spread and `Struct.update`'s `Partial<self>` admit the same fields and the same `..` literals, so these are one operation written two ways:

```nomi
moved = Struct.update(user, #{address: #{.., city: "NYC"}})

same = #{..user, address: #{.., city: "NYC"}}
```

Both leave `address.street` and `address.zip` in place. The nested-spread spelling is still legal and still equivalent:

```nomi
also_same = #{..user, address: #{..user.address, city: "NYC"}}
```

**A `..` literal updates; everything else at a field position is a value.** A literal without `..` (`#{street: …, city: …, zip: …}`) or a nominal literal *replaces* the field wholesale, a binding or a call is the value it evaluates to, and a nested spread with a named head is already a complete value of the field's type — so its own head is the base, not the enclosing field. The discrimination is syntactic: the `..` says which literal updates.

**An interface-typed field takes values only.** You cannot update through an interface that does not name its fields, so `#{..stage, who: #{n: 2}}` is `field 'who' of Stage: expected Speaker, got #{n: Int}` and `#{..stage, who: #{.., n: 2}}` is `struct spread \`..\` requires a struct, got Speaker`, while `#{..stage, who: #Quiet{n: 2}}` is accepted. A field whose declared type is a type parameter takes a `..` literal once the argument is solved (`Box<Address>`) and only a value while it is not (`Box<T>` inside a generic function).

**A brace without `..` is the field's whole value, in an update or not.** `#Person{name: "Ada", address: #{city: "NYC"}}` has no base for `address.street` to come from, so the brace is a target-typed `Address` (see *Target-typed construction*) and reports `missing field 'street' of Address`. `#{..ada, address: #{city: "NYC"}}` reports the same, and its help suggests `#{.., city: "NYC"}`.

**A diagnostic names the type the mistake is in.** `#{..user, address: #{.., zip: 10001}}` reports `Address has no field 'zip'`, and `#{..user, address: #{.., city: 10001}}` reports `field 'city' of Address: expected String, got Int` — the nested type and the nested field, not `Person.address`.

**Field punning works after a spread at any arity**, including one: `#{..base, name}` means `#{..base, name: name}`, as `#{name}` means `#{name: name}`.

Opacity applies as it does to a patch: `#{..counter, value: 9}` from outside `Counter`'s defining file is rejected with the same diagnostic.

`Struct.update` stays. It is the reachable-by-name form, it is what a pipe stage uses, and it is the one of the two that takes a patch as a *value* — a computed patch, held in a binding, which the spread's syntax cannot express.

`%{..base, key => value}` is `Map.merge(base, %{key => value})` written as a literal: the base's entries, then the literal's, a literal key replacing the base's value and keeping its position, a new key appended in the order written. Spreads may stand anywhere among the entries, any number of them, and the parts apply left to right, a later key winning: `%{"theme" => "light", ..prefs}` is `prefs` with a default theme, and `%{..defaults, ..prefs}` is `defaults + prefs`.

```nomi
defaults = %{"theme" => "light", "font" => "mono"}

prefs = %{..defaults, "theme" => "dark", "size" => "12"}
// %{"theme" => "dark", "font" => "mono", "size" => "12"}
```

The rules mirror the struct spread's (§3 *Struct update by spread*):

- **A literal of one spread has an entry.** `%{..m}` is `a map spread with no entries is its base value; write \`m\``.
- **The result has the first spread's type.**
  - Each spread must be a `Map<K, V>` (`map spread \`..\` requires a map, got Point` otherwise), all of one type (`map spread type mismatch: expected Map<String, Int>, got Map<Int, Int>`).
  - Each entry's key must be a `K` and its value a `V`, with the coercions any map literal's entries get from an expected type: `None` for a `Maybe<V>`, `[]` for a `List<T>`. A key or value of the wrong type is `map spread key type mismatch: expected String, got Int` (or `value`).
  - A base whose types are still open, such as `%{}`, takes them from the entries: `%{..%{}, "a" => 1}` is a `Map<String, Int>`.
- **A key may repeat the base's; it may not repeat the literal's.** Replacing a base key is the point of the form, but two equal constant keys among the literal's entries are the error *Repeated keys* below describes.

**An entry replaces the value at its key whole**, even when that value is itself a map, unless the value is written with a bare `..` (§4 *Nested updates*). The `..` stands for the value already at the key, so only the entries or fields written change; where the base lacks the key, it starts from an empty collection or builds a struct from its field defaults:

```nomi
team = %{"home" => %{"city" => "Atlanta", "arena" => "State Farm"}}

moved = %{..team, "home" => %{.., "city" => "Decatur"}, "away" => %{.., "city" => "Leeds"}}
// %{"home" => %{"city" => "Decatur", "arena" => "State Farm"}, "away" => %{"city" => "Leeds"}}
```

The same works at a struct's map field: `#{..cfg, prefs: %{.., "theme" => "dark"}}`.

`m + %{k => v}` and `Map.merge(m, other)` say the same thing, and both stay shallow: a bare `..` in either operand has no value to update. The spread reads best when the entries are written out; `+` and `Map.merge` when the other map is a value already in hand.

```nomi
import std/io

struct Settings {
    name: String
    prefs: Map<String, String>
}

fn with_entry<K, V>(m: Map<K, V>, k: K, v: V) -> Map<K, V> {
    %{..m, k => v}
}

fn main() {
    base = %{"a" => 1, "b" => 2}
    io.print(%{..base, "b" => 20, "c" => 3})
    s = #Settings{name: "x", prefs: %{"theme" => "light", "font" => "mono"}}
    dark = #{..s, prefs: %{.., "theme" => "dark"}}
    io.print(dark.prefs)
    teams = %{"home" => %{"city" => "Atlanta"}}

    io.print(
        %{..teams, "home" => %{.., "arena" => "State Farm"}, "away" => %{.., "city" => "Leeds"}}
    )

    io.print(with_entry(%{1 => "one"}, 2, "two"))
    scores: Map<String, Maybe<Int>> = %{"ada" => Some(3)}
    io.print(%{..scores, "bob" => None})
}
```

### Repeated keys

Keys are evaluated at run time, so two entries of one literal can have equal
keys. The map holds that key once: the later entry's value wins, and the key
keeps the earlier entry's position, as `Map.put` would place it.

```nomi
x = 1

y = 1

m = %{x => "a", 2 => "c", y => "b"} // %{1 => "b", 2 => "c"}
```

When two keys are the same constant, the earlier entry can never be read, so
the literal is a compile error at the second key:
`` key `1` is given twice in this map literal; the later entry would replace the earlier ``.
A constant here is a value whose equality to another constant is certain at
compile time:

- an `Int`, `Float`, `Decimal`, `String` or `Codepoint` literal, or a negated
  numeric literal, compared by value: `255` and `0xFF` are one key, `1.0` and
  `1.00` are one key, `0.0` and `-0.0` are one key (keys match by `==`), and
  `1.0d` and `1.00d` are one key;
- `True` and `False`;
- a variant with no payload (`None`, `Direction.North`, `.North`) or a variant
  constructor applied to constants (`Some(1)`), when the enum has no
  `impl Equatable` of its own, written or derived, or std declares it;
- a tuple of constants (`#(1, "a")`).

Any other key, a variable, a call, a struct or a value of a type with its own
`impl Equatable`, is never compared at compile time, and the later entry wins.
The same rule holds for a set literal (`%[1, 2, 1]` is
`` element `1` is given twice in this set literal; a set holds it once ``)
and for a map pattern, where both entries would match the one value
(`%{"k" => a, "k" => b}` is
`` key `"k"` is given twice in this map pattern; match its value once ``).
A set literal's elements equal only at run time make one element.

### Range

A comparable range, written with `..` (half-open) or `..=` (closed). Both forms require a left and right operand of the same `Comparable` type (see §3 Ranges). Unbounded ranges are integer-only and built with `Range.from(n)` / `Range.naturals()`. `Range<T>` implements `Iter<T>` when `T` also implements `Discrete`, so `Int` and `Codepoint` ranges work with `Iter` owner functions without allocating a list; ranges over successor-less types like `String`, `Float`, and `Decimal` are interval values for queries like `Range.contains`.

```nomi
Iter.known_count(1..5) // Some(4)

Iter.known_count(1..=5) // Some(5)

Iter.known_count(Range.from(1)) // None — unbounded

3 in 1..5 // True

"h" in "a".."m" // True

1.50d in 1.25d..=2.50d // True

Iter.to_list(1..5) // [1, 2, 3, 4]

Iter.to_list(1..=5) // [1, 2, 3, 4, 5]

// Lazy consumption via Iter — no intermediate list
1..1_000_000
|> Iter.filter(fn n -> n % 7 == 0)
|> Iter.take(5)
|> Iter.to_list() // [7, 14, 21, 28, 35]

// Unbounded range bounded by Iter.take
Range.from(1) |> Iter.take(5) |> Iter.to_list() // [1, 2, 3, 4, 5]
```

Two bounded literal forms desugar to a `Range<T>` value:

```nomi
1..5 // Range<Int>, half-open bounded — 1, 2, 3, 4 when iterated

1..=5 // Range<Int>, closed bounded — 1, 2, 3, 4, 5 when iterated

"a".."m" // Range<String>, half-open interval

0.0..=1.0 // Range<Float>, closed interval

1.25d..=2.50d // Range<Decimal>, closed interval
```

`..` is half-open (the unmarked default); `..=` is the explicit inclusive form. Both forms require a left and right operand of the same `Comparable` type; `..` is reserved elsewhere as the list-spread element marker, so open-ended forms (`..5`, `5..`, `..`) are not valid range syntax. For unbounded ascending integer sequences use the stdlib constructors:

```nomi
Range.from(1) // unbounded ascending from 1 — pair with Iter.take

Range.naturals() // unbounded ascending from 0
```

Reversed integer bounds (`5..1`) produce an empty range. To count down, step by a negative amount: `Range.step_by(r, by)` walks the way `by` moves the start, so `Range.step_by(5..=1, -1)` yields 5, 4, 3, 2, 1, and `Range.step_by(5..1, -1)` leaves out the end, 1, as any half-open range does. A range whose end lies the other way from the step yields nothing (`Range.step_by(1..=5, -1)`), and so does a step that does not move (`Range.step_by(1..=5, 0)`). The walk is lazy, so `Range.step_by(9999..=1000, -1)` builds no list.

The opaque struct backing the literals — the fields are internal; interact through the constructors, the `Iter` impl, and the query functions below:

```nomi
opaque struct Range<T> where T: Comparable {
    start: T
    end: Maybe<T>
    inclusive: Bool
}
```

`end` is `None` only when the value is built via `Range.from(N)` or `Range.naturals()`; in that case `inclusive` carries no meaning and is canonically `False`.

`Range<T>` implements `Iter<T>` when `T` implements `Discrete`, because iteration needs a successor operation. Bounded discrete ranges terminate; unbounded integer ranges don't (they are `Iter.is_infinite`, and a terminal that must reach their end traps), so bound them with `Iter.take(N)` downstream — `Range.from(1) |> Iter.take(10) |> Iter.to_list()`. Non-discrete ranges are interval values: use `Range.contains("a".."m", "h")`, `Range.is_bounded(0.0..=1.0)`, `Range.contains(1.25d..=2.50d, 1.50d)`, and similar queries.

Container-specific functions (`std/ranges`):

```nomi
fn from(n: Int) -> Range<Int>              // unbounded ascending from n
fn naturals() -> Range<Int>                // unbounded ascending from 0
fn contains(c: Range<T>, x: T) -> Bool    // Contains impl
fn is_bounded<T>(r: Range<T>) -> Bool
```

Plus the `Iter` protocol for ranges whose endpoint type implements `Discrete` — `Iter.known_count(r)` is `Some(n)` for bounded discrete ranges that can count steps, `None` for an unbounded one (the safe bounded count). Generic ops are `Iter` owner functions: `Iter.to_list(r)` (traps on unbounded, which is `Iter.is_infinite`; bound with `Iter.take` first), `Iter.count(r)`.

Range operator precedence sits above pipes and below arithmetic — `1+2..5+6` groups as `(1+2)..(5+6)`. Pipe precedence sits above comparison, so `xs |> Iter.to_list() == [1, 2, 3]` groups as `(xs |> Iter.to_list()) == [1, 2, 3]`; range comparisons still group naturally as `(1..5) == (1..5)`. Range operands must have the same `Comparable` type. The functions over ranges are in [std/ranges](/reference/ranges/).

### Typed literal forms

A **typed literal** is a string-shaped expression whose body is processed by its prefix *type*'s handler to produce a typed value. Use them where a plain string would lose information or invite injection bugs: parameterised SQL (`Sql"SELECT * FROM users WHERE id = ${id}"`), escape-aware HTML (`Html"<p>${input}</p>"`), typed dates (`Date"2026-05-04"`), regex, and any other embedded DSL whose contents deserve a type stronger than `String`.

The **prefix is a type**: a PascalCase name in scope (`Date`, `Sql`, `Html`) whose `Literal` impl backs the literal. A `<Type>"..."` site desugars to the type-qualified call `<Type>.from_fragments([...])`, so it is ordinary interface dispatch: coherence, the orphan rule and dispatch all apply unchanged.

**Surface forms.** Regular typed literals use quoted or triple-quoted strings; raw typed literals use backticks:

```nomi
Date"2026-05-04" // single-line, interpolated

Date"""
    2026-05-04
    """

// triple-quoted, interpolated
Regex`\d{3,4}` // single-line, raw

Bash`
    for f in *.sh; do
        echo "${f%.sh}"
    `
// multi-line, raw
```

The type name sits **immediately adjacent** to the opening delimiter — no whitespace between the name and `"` / `"""` / backtick. The prefix is PascalCase only: a lowercase identifier adjacent to a literal opener is an ordinary identifier next to a literal, not a typed literal.

## 4. Types

All types are named. Four keywords declare them:

- **`struct`** — a nominal record type with named fields. The body is a newline-separated list of `name: Type` field lines. Derives are sibling `derive Iface for Type` declarations. Manual interface implementations are sibling `impl Iface for Type { ... }` blocks, not type-body items. A single space separates the type name from the opening `{` — matches every other declaration keyword that takes a brace body. Construction uses no space (`#Foo{a: 3, b: "x"}`).
- **`enum`** — a nominal sum type. Variants are one per line — `Red`, `Pending Int`, `embeds OtherType`. There is no `|` separator and no single-line form; enum bodies are always multi-line. Derives are sibling `derive Iface for Type` declarations. Manual interface implementations are sibling `impl Iface for Type { ... }` blocks.
- **`type`** — a distinct-type wrapper or zero-sized marker. The shape after the name distinguishes: tuple-distinct (`#(A, B)`), generic-distinct (`Map<K, V>`), primitive-distinct (a bare type name), or zero-sized (nothing). Distinct `type` declarations do not take bodies; put constructors and helpers beside the type. Derives are sibling `derive Iface for Type` declarations. Manual interface implementations are sibling `impl Iface for Type { ... }` blocks. For nominal records and sum types, see `struct` and `enum`.
- **`typealias`** — a transparent synonym for an existing type. No body.

Type declaration names may be dotted PascalCase paths when the declared type is
owned by a real parent type. `type Civil.Days Int` declares a nominal type named
`Civil.Days`; it is a sibling declaration whose parent must already be in
scope, not an item nested inside `Civil`. Construction, destructuring, derives,
owner functions, and interface impls all use the full name:

```nomi
struct Civil {}

type Civil.Days Int

fn days_value(days: Civil.Days) -> Int {
    Civil.Days(n) = days
    n
}

impl Add<Civil.Days, Date> for Date {
    fn add(lhs: Date, rhs: Civil.Days) -> Date {
        ...
    }
}
```

```nomi
struct User {
    name: String
    age: Int
}

type Id Int
type Nothing

struct Preferences {
    theme: String
    language: String
}

fn new(name: String, age: Int) -> User {
    #User{name, age}
}

user = #User{name: "Alice", age: 30}

prefs = #Preferences{theme: "dark", language: "en"}

id = Id(42)
```

Nominal record types are declared with `struct` — snake_case field names followed by `:` Type, with a single space between the type name and the opening `{`. Distinct-type wrappers use `type`: tuple-distinct `type Pair #(Int, String)`, map-distinct `type Kvs Map<K, V>`, primitive-distinct `type Id Int`, zero-sized `type Expired`. See §4 for the full distinct-type taxonomy.

Struct *declarations* take a single space before `{` (matching every other brace-bodied declaration keyword); struct *construction* uses no space (`#Foo{a: 3, b: "x"}`).


The newline-separated field layout applies only to **declaration bodies**. Anonymous struct *type expressions* (`#{name: String, age: Int}` in type position), struct construction literals (`#Foo{a: 3}`), struct-shaped enum variant payloads (`Card {rank: Int}`), and pattern syntax all keep their comma-separated shape unchanged.

### Primitive Types

`Int` (an integer of any size, exact), `Float` (64-bit IEEE 754 floating point), `Decimal` (arbitrary-precision, exact base-10), `Bool`, `String` (UTF-8, always), `Unit`. All primitive types implement `Display` and `Debug` — see §12 *Display and Debug* for the per-type rendering rules.

`Int` is the single integer type: signed, exact at any size, with no largest or smallest value. There are no sized (`Int32`) or unsigned (`UInt`) variants and no separate big-integer type. This follows Python's and Elixir's one unbounded integer and the one-`Int` simplicity of Elm and Gleam.

- A value that fits in 64 bits costs what a machine integer costs. Arithmetic past that grows the value instead of overflowing (§8 *Integer arithmetic is exact*), so an Int literal may have any number of digits.
- Where an Int meets something that holds a fixed number of bits (a Go binding, a `Duration`, a database column), a value that does not fit is an error there.
- The bitwise operators `&&&`, `|||`, `^^^`, `~~~`, `<<<` and `>>>` (§8 *Bitwise*) work on Ints of any size. `Int.bitwise_and`, `bitwise_or`, `bitwise_xor`, `bitwise_not`, `shift_left` and `shift_right` are the same operations as functions, for passing as values.

`Float` follows the IEEE 754 binary64 format. That includes the three special values **NaN**, **+Infinity**, and **-Infinity** — they are valid `Float` values (not separate types), produced by IEEE 754 arithmetic and constructable directly. See *Float Special Values* below.

`Decimal` is the third built-in numeric type: an arbitrary-precision, exact base-10 number (mantissa × 10⁻ˢᶜᵃˡᵉ), for money and any value where `0.1 + 0.2 == 0.3` must hold (it does not in `Float`). It is in the shopspring/`BigDecimal` family, without `BigDecimal`'s well-known pitfalls. Like `Int` and `Float` it is a primitive, not a stdlib type: it takes part in the built-in arithmetic and comparison operators (§8 *Operators*). Key properties:

- **Exact by default.** `+ - *` never round; scale grows as needed (`1.50d + 1.5d == 3.00d`; `1.50d * 1.5d == 2.250d`). `Decimal.pow(d, exp)` is exact too, at `exp` times `d`'s scale, and traps on a negative `exp`. Only `Decimal.divide`, `Decimal.sqrt` and `Decimal.round` round, and they always name a `RoundingMode` explicitly. There is no hidden global precision or rounding context (unlike Python's mutable `getcontext()` and Java's per-op `MathContext`).
- **No `/`.** Whether an exact quotient terminates depends on the divisor's value: `10d` by `4d` is `2.50d`, and `10d` by `3d` has no finite answer. An operator that answered the first and trapped on the second would let `total / count` pass tests that divide by 2, 4 or 5 and stop in production on 3, so `Decimal` has `+ - *` and no `/`. A division names what it does when the quotient does not terminate:
  - `Decimal.divide(a, b, scale, mode)` rounds to `scale` digits by `mode`.
  - `Decimal.divide_exact(a, b)` answers `Some` of the exact quotient (`Decimal.divide_exact(10.00d, 4d) == Some(2.50d)`) or `None` (`Decimal.divide_exact(10d, 3d) == None`).

  `a / b` with a `Decimal` operand is a compile error that names both.
- **No special values.** Unlike `Float`, `Decimal` has no NaN and no ±Infinity. Division by zero (`Decimal.divide` or `Decimal.divide_exact` with a zero `b`) is a runtime error (like `Int`), not an Infinity.
- **Scale shows in display; equality is by value.** A `Decimal` remembers its scale for display: `1.50d` prints `"1.50"`, and `Decimal.scale(1.50d) == 2`. But `==`, `Comparable`, `Hashable` and pattern matching ignore scale: `1.50d == 1.5d` is `True`, and the two are one `Map`/`Set` key. `Float` has the same split between value and representation (`-0.0 == +0.0`, reflexive `NaN == NaN`). Two `==`-equal decimals remain distinguishable through `Decimal.scale` and display.
- **Literals** carry a `d` (or `D`) suffix, and the literal's text determines its scale: `1.50d` → scale 2, `1.5d` → scale 1, `5d` → scale 0. Underscore digit separators are allowed between two digits, as in Int and Float literals (`1_000.00d`; `1__0.5d` and `1_d` are errors); exponent notation is not. Runtime/parsed values come from `String.to_decimal`.

The arithmetic, conversion and shaping functions live in `std/decimal`: `from_int`, `from_string`, `to_string`, `to_int`, `to_float`, `from_float`, `divide`, `divide_exact`, `round`, `normalize`, `scale`, `abs`, `negate`, `sign`, `is_zero`, `compare`, `min`, `max`. It also holds the `RoundingMode` enum (`Up | Down | Ceiling | Floor | HalfUp | HalfDown | HalfEven | Unnecessary`), the display, debug, equality, hash and order impls, and the `Add`, `Subtract` and `Multiply` impls.

`Decimal.format` and `Decimal.format_percent` (with fraction-digit limits and a `RoundingMode`), `Decimal.parse_in` and `Decimal.parse_percent_in` format and parse it for a locale ([std/int](/reference/int/#formatting-numbers-for-a-reader)). `Money` ([std/money](/reference/money/)) pairs a `Decimal` amount with a `Currency` and builds on `Decimal` without changing it.

`Unit` is the type for functions that don't return a meaningful value. Can be omitted from function signatures:

```nomi
// Unit return can be omitted — these are equivalent:
fn log(message: String) {
    io.print(message)
}

fn log(message: String) -> Unit {
    io.print(message)
}
```

`Unit` is a real type that works in generics: `Result<Unit, String>`. It implements `Equatable` and `Hashable`: its one value equals itself and always hashes the same, so a tuple, struct or record holding `Unit` compares and hashes, and `Set<Unit>` and `Map<Unit, V>` work. It implements neither `Display` (rendering one is a compile error, see §12 *Display and Debug*) nor `Comparable`.

`Infallible` is an uninhabited type — no values of type `Infallible` can ever be constructed. Used to indicate impossible cases, such as `Result<Unit, Infallible>` for operations that always succeed but need to satisfy a `Result`-returning API. Similar to Rust's `Infallible` / `!` type. It implements `Display`, `Equatable` and `Hashable`, whose functions can never be called, so `Display.to_string(r)`, `"${r}"`, `Hashable.hash(r)` and a bound such as `where T: Hashable` accept a `Result<Int, Infallible>`.

No `Char` type — single characters as text are strings of length 1. `Codepoint`
is the scalar-value type for low-level Unicode work, and an ASCII codepoint has
a literal, `'a'` (see "Codepoint literals" in §4 *Strings*). UTF-8 bytes are exposed as
immutable `Bytes`, whose elements are `Byte` values:

```nomi
String.to_bytes("café")
|> Iter.map(Byte.to_int)
|> Iter.to_list() // [99, 97, 102, 195, 169] — "é" is 0xC3 0xA9 in UTF-8

String.to_codepoints("é")
|> Iter.map(Codepoint.to_int)
|> Iter.to_list() // [233]
```

`Bytes` is distinct from text `String` and is the FFI boundary type for Go
`[]byte`. `Byte` is not a numeric type: convert explicitly with
`Byte.to_int` / `Int.to_byte` when integer arithmetic or display is wanted.
An integer literal written where a `Byte` is expected is a `Byte`
(`b: Byte = 0x81`, §3 *Byte literals*); an `Int` value never is.
`Bytes + Bytes` concatenates buffers, matching `Bytes.concat`.

### Strings

Opaque type, worked with through `String` owner functions. No `Char` type —
single characters as text are strings of length 1; `Codepoint` is the
scalar-value type for low-level Unicode work, with a single-quoted literal for
ASCII (`'a'`, see "Codepoint literals" below). Handles Unicode correctly.

```nomi
String.length("café") // 4 (not 5 — é is one grapheme)

Iter.to_list("café") // ["c", "a", "f", "é"] — a String iterates by grapheme

String.length("👨‍👩‍👧") // 1 (family emoji is one grapheme)

Iter.to_list("héllo") // ["h", "é", "l", "l", "o"]

String.slice("café", 0, 3) // "caf"

String.contains("héllo", "éll") // True

String.to_bytes("café")
|> Iter.map(Byte.to_int)
|> Iter.to_list() // [99, 97, 102, 195, 169] — UTF-8 bytes

String.to_codepoints("café")
|> Iter.map(Codepoint.to_int)
|> Iter.to_list() // [99, 97, 102, 233] — Unicode scalar values

String.to_codepoints("👨‍👩‍👧")
|> Iter.map(Codepoint.to_int)
|> Iter.to_list() // [128104, 8205, 128105, 8205, 128103]
```

`String.length` counts graphemes (what humans see). `String.to_bytes` and
`String.to_codepoints` are available when you need the underlying representation.

**Equality is byte-based — no implicit normalization.** `==`, hashing, and ordering compare the raw UTF-8 bytes (ordering is byte-lexicographic, which equals Unicode-scalar order). So two visually identical strings in different Unicode forms — a precomposed `"é"` (U+00E9) and a decomposed `"e"` + U+0301 — are *not* `==`, even though both are one grapheme. This matches Python/Go/Rust/JS (only Swift normalizes implicitly). When you need form-insensitive comparison, normalize first with `String.normalize(s, form)` (forms `NFC` / `NFD` / `NFKC` / `NFKD`).

### Float Special Values

Nomi's `Float` is IEEE 754 binary64, which means three special values are part of the type:

- **NaN** ("not a number") — produced by indeterminate operations like `0.0 / 0.0`.
- **+Infinity** — produced by overflow and by dividing a positive Float by `0.0`.
- **-Infinity** — produced by overflow and by dividing a negative Float by `0.0`.

These are *values* of `Float`, not separate types. Constructed via `Float`:

```nomi
Float.nan() // NaN

Float.positive_infinity() // +Inf

Float.negative_infinity() // -Inf
```

Tested via predicates:

```nomi
Float.is_nan(x) // True if x is NaN

Float.is_infinite(x) // True if x is +Infinity or -Infinity

Float.is_finite(x) // True if x is a real number — not NaN, not ±Infinity
```

Float division by zero **does not error** — it produces the IEEE 754 value:

```nomi
1.0 / 0.0 // +Inf

-1.0 / 0.0 // -Inf

0.0 / 0.0 // NaN
```

Int division by zero still errors at the operator (`1 / 0` is a runtime error), because Int has no value to encode "no value" — every Int is a valid integer. Code that wants total integer division validates the divisor first with `Int.to_non_zero(y) -> Maybe<NonZeroInt>`, then calls `Int.divide(x, nz) -> Int`. The infix operator stays direct, and the fallible step is named at the boundary where the divisor becomes known-safe.

NaN and ±Infinity propagate through arithmetic and through the rounding helpers (`Float.round`, `floor`, `ceil`, `trunc`) per IEEE 754 — `Float.round(NaN)` is `NaN`, `Float.floor(+Inf)` is `+Inf`, etc.

`Float.round(x, scale = 0, mode = RoundingMode.HalfEven)` rounds to `scale` digits after the decimal point with Decimal's `RoundingMode`, and `Unnecessary` traps when rounding would change the value. It rounds the Float's exact binary value, so `Float.round(2.675, 2, RoundingMode.HalfUp)` is `2.67`: 2.675 is stored as 2.67499999…. Exact decimal rounding is `Decimal.round`'s.

`Float.pow`, `sqrt`, `exp`, `log` (natural), `log2`, `log10`, `sin`, `cos`, `tan` and `atan2(y, x)` are Go's `math` functions, with IEEE 754's answers at the edges: `Float.sqrt(-1.0)` and `Float.log(-1.0)` are NaN, `Float.log(0.0)` is `-Inf`, `Float.pow(x, 0.0)` is `1.0` for every `x`, and a result past the Float range is an infinity.

`Int`, `Float` and `Decimal` each have `abs`, `sign` (an `Int`: -1, 0 or 1),
`min` and `max`. On `Float` they follow IEEE 754-2019:

- `Float.abs` clears the sign bit, so `Float.abs(-0.0)` is `0.0`, the abs of
  either infinity is `+Inf`, and the abs of NaN is NaN.
- `Float.sign` is 0 for both zeros, and 0 for NaN too: NaN is neither less
  than nor greater than zero, and no `Float` function traps on a NaN operand.
  Check `Float.is_nan` first where NaN must be told apart from zero.
- `Float.min` and `Float.max` are IEEE 754-2019's `minimum` and `maximum`:
  NaN if either operand is NaN, and `-0.0` is the lesser zero, so
  `Float.min(0.0, -0.0)` is `-0.0` and `Float.max(-0.0, 0.0)` is `0.0`. For
  any other tie they return their first argument.

### Built-in Types

- `Maybe<T>` — `Some(value)` or `None`. Replaces null.
- `Result<T, E>` — `Ok(value)` or `Err(error)`. For fallible operations.
- `List<T>` — linked list. Primary collection type.
- `Map<K, V>` — key-value collection. Keys may be any keyable value (primitives, tuples, lists, structs, distinct types), not just primitives. Keys match by Nomi's `==`, so a `#(Int, Int)` or a record can be a key.
  - A function value, an `Iter`, a handle to running state such as a `Task` or a `Sender`, or a value holding one has no equality (§5 *Equality and Ordering Semantics*), so it can't be a key. A literal, call or pipe that builds such a `Map` or `Set` is a compile error.
  - Because key matching uses `==`, Float keys behave consistently with it: `NaN` is retrievable (reflexive), and `-0.0` and `+0.0` are the same key.
  - A key of a declared type with a hand-written `impl Equatable` matches through that impl at any depth: as the key itself, or inside a tuple, a list, a struct field or an enum payload. Two values its `equal` calls equal are one key, exactly as `==` would say.
  - The type's hand-written `impl Hashable` chooses the bucket when it has one. A type whose `Equatable` is hand-written and whose `Hashable` is not hashes by its type alone: equal values always share a bucket and `equal` decides, at the cost of all that type's keys sharing one bucket.
  - Every other value, a derived impl included, keys by structural hash and structural equality, which is what a derived `Equatable`/`Hashable` answers.
  - An `impl Hashable` must give equal values equal hashes. One that does not breaks the contract, as in Rust and Java.
- `Set<T>` — an insertion-ordered collection of unique values, backed by `Map` (elements may be any keyable value, same as map keys, and are unique under `==` by the same rule). Literal syntax: `%[1, 2, 3]`; empty sets need type context (`empty: Set<Int> = %[]`). `Equatable`/`Hashable` but not `Comparable`.
- `#(A, B, ...)` — tuples. Positional, fixed-size, heterogeneous. No single-element tuples: `(A)` is `A`.
- `#{name: A, age: B, ...}` — anonymous structs. Named fields, fixed-size, heterogeneous.
- `(A, B) -> C` — function type. `fn` defines functions, `(Args) -> Return` is the type.

All are immutable. Defined in detail in their respective sections (§4, §11, §4 *Collections*).

### Tuples

A tuple is written `#(a, b, ...)` — fixed-size, positional, heterogeneous, with at least two items. Its type is written the same way, `#(Int, String)`, and a tuple pattern too. Accessed by index:

```nomi
pair = #("Good Morning", "Good Evening")

pair.0 // "Good Morning"

pair.1 // "Good Evening"

// Destructuring
#(x, y) = pair

// In function signatures
fn divide(x: Int, y: Int) -> #(Int, Int) {
    #(x / y, x % y)
}

#(quotient, remainder) = divide(10, 3)
```

Tuples work inside other types:

```nomi
fn safe_divide(x: Int, y: Int) -> Result<#(Int, Int), String> {
    case {
        y == 0 -> Err("division by zero")
        _ -> Ok(#(x / y, x % y))
    }
}
```

Tuples are structurally typed — the type is `#(Int, String)`, `#(Float, Float)`, etc. No single-element or empty tuples: `#(1)` and `#()` are errors. Parentheses only group, in an expression, a pattern and a type: `(x)` is `x`, `((Int))` is `Int`, and `(1, 2)` is a parse error. The empty value is `Unit`. Use named structs when the type appears in multiple places or needs its own functions.

### Anonymous Structs

An anonymous struct is written `#{...}`, a struct literal with no type name after the `#`, and always has named fields. A lone field may be punned: `#{name}` is `#{name: name}`.

```nomi
g = #{morning: "Good Morning", night: "Good Evening"}

g.morning // "Good Morning"

g.night // "Good Evening"

// Destructuring (field punning)
#{morning, night} = g

// Destructuring with rename
#{morning: m, night: n} = g
```

Anonymous structs are structurally typed — the type is its shape, written as the value is (`#{morning: String, night: String}`), not a name. Two anon struct types are equal when their field sets (name → type) match, regardless of declared order: `#{a: Int, b: String}` and `#{b: String, a: Int}` are the same type. A function expecting `#{morning: String, night: String}` accepts any anonymous struct with those fields and types. There is no nominal distinction.

Anon struct types are writable in any nested type position: function parameters, distinct-type tuple elements, generic type arguments, struct fields, and `typealias` right-hand sides. A distinct type directly over an anonymous struct, `type Foo #{...}`, is the error `a type over an anonymous struct is a struct`: the `struct` keyword declares record types.

```nomi
fn greet(p: #{name: String, age: Int}) -> String {
    p.name
}

type Tagged #(String, #{tag: String, payload: Int})

struct Box {
    value: #{x: Int, y: Int}
    // struct keyword for top-level
}

typealias Point #{x: Int, y: Int} // a name for the shape
```

A function parameter typed `#{name: String, age: Int}` accepts any anonymous struct value with those fields and types — field order at the call site doesn't matter. Error messages and hover render the type in the order it was declared at its source site, so two equivalent shapes can render differently; that's intentional. Nominal struct values (declared with the `struct` keyword) do *not* coerce — they're nominal.

`nomi fmt` keeps a short anonymous struct type or struct literal on one line and breaks a long one with a field per line. It keeps an anonymous struct type you wrote across lines that way, and a struct literal broken after its `{`; the layout rules are in [`docs/style.md`](style.md#2-let-nomi-fmt-own-the-layout).

**No width subtyping.** A function parameter typed `#{x: Int, y: Int}` accepts only values with *exactly* that shape: not anon structs with additional fields, and not nominal structs that happen to have matching fields. Width is part of the type's identity.

This is a deliberate choice against TypeScript-style structural over-acceptance. Field-name coincidence is not a semantic contract (an `id: String` on `User`, `Order`, and `Invoice` shares a type but rarely a meaning), and silent acceptance erodes trust as the codebase grows. Code that needs to operate across several struct shapes has three explicit alternatives:

- declare an interface for the shared *behavior* (not the shared shape);
- construct an anon struct at the callsite (`distance(#{x: p.x, y: p.y}, #{x: q.x, y: q.y})`);
- define a nominal domain type and write a conversion function (`to_coord(p: Point) -> Coord2D`), so mismatches surface where they can be seen.

### Collections

All collections are immutable. Operations return new values.

### List

Linked list. Use it for cons-style recursion, structural pattern matching, and
cheap prepends.

```nomi
names = ["Alice", "Bob", "Carol"]

numbers = [1, 2, 3, 4, 5]
```

- Literal syntax: `[1, 2, 3]`
- Homogeneous — all elements must be the same type
- Immutable — operations return new lists
- `List.contains(xs, x)` is the `Contains` impl, a linear scan (§8 *Membership: `Contains`*)
- `List.remove_at(xs, i)` is the list without its element at index `i`, and traps on an index outside the list as `Vector.set` does; `List.remove(xs, x)` is the list without its first element `==` to `x`. Both are O(n)
- `..xs` spreads a list into a list literal, anywhere and any number of times (*Literal forms*). `[item, ..list]` conses `item` onto `list`, O(1) with structural sharing, while `[..list, item]` and `[..a, ..b]` copy every list but a last spread, as `list + [item]` does. A spread may be any `Iter` of the list's elements, not only a list: `[heading, ..lines]` with `lines` a lazy `Iter<String>`, and `[first, ..maybe_line]` with a `Maybe<String>`.
- A list pattern may have elements after its `..` (List Destructuring).
- At a field or key of an update, a bare `..` is the list already there: `#{..account, log: [t, ..]}` puts `t` in front of the old `log`, and `[.., t]` puts it at the end (§4 *Nested updates*). A missing map key starts from `[]`.
- A literal with spreads evaluates its spreads first, from left to right, then its elements from left to right. Each expression runs once. A plain list literal evaluates its elements from left to right.
- Works in both construction and pattern matching:
  ```nomi
  list = [1, ..[2, ..[3, ..[]]]] // [1, 2, 3]

  case list {
      [] -> "empty"
      [head, ..tail] -> "head is ${head}"
      [a, b, ..rest] -> "first two: ${a}, ${b}"
  }
  ```

### Vector

Immutable random-access sequence. Use it when indexed lookup and push-at-end are
the natural operations.

```nomi
names = #["Alice", "Bob", "Carol"]

empty: Vector<Int> = #[]
```

- Literal syntax: `#[1, 2, 3]`, the `#` and the elements in brackets. The
  empty vector is `#[]`, which takes its element type from the expected type,
  as `[]` does. There is no empty constructor: `#[]` is the empty value. A type over a vector writes its name after the `#`,
  `#Path[1, 2]`, and so does a vector-payload variant, `#.Items[1, 2]`.
  `Vector[1, 2]` is not a vector: it is a list literal naming a type that is
  not a list type, an error
- Homogeneous — all elements must be the same type
- Immutable — operations return new vectors
- `Vector.get`, `Vector.push`, `Vector.set`, `Vector.concat`,
  `Vector.length` and `Vector.contains` (the `Contains` impl, a linear scan)
  are container-specific operations. Converting is `Iter`'s
  job: `Iter.to_list(v)` and `Iter.to_vector(xs)`
- Indexes start at 0. `Vector.get(v, i)` answers `None` for an index outside
  `0 <= i < length`, and `Vector.get(v, i)!` (§11 *Unwrapping with `!`*) answers the
  element and traps on such an index:
  ``line 9: `Vector.get(v, 7)` found nothing``. `Vector.set(v, i, x)`
  returns the new vector and traps on such an index too:
  `line 9: index 7 is out of range for a Vector of length 5`. Use `get` when
  the index comes from data and may miss, and `get(...)!` and `set` when the
  program guarantees it (§11 *Traps, `Maybe` and `Result`*)
- `#[..v, x]` is `Vector.concat(v, #[x])` and `#[x, ..v]` is
  `Vector.concat(#[x], v)`, written as a literal. A vector takes spreads
  anywhere, any number of them, as every collection literal does (*Literal
  forms*): `#[..a, x, ..b]` joins `a`, `#[x]` and `b`. A spread is a
  vector or any other `Iter` of its elements (`#[0, ..xs |> Iter.map(f)]`),
  each element has its element type, with the
  coercions a vector literal's elements take, and an empty `#[]` spread takes
  the elements' type. A spread with no elements is `a vector spread with no
  elements is its base value; write \`v\``. The spreads are evaluated
  first, then the elements from left to right, as in a list. At a field or
  key of an update a spread may be a bare `..`,
  the vector already there (§4 *Nested updates*): `#[.., x]` is
  `Vector.concat(old, #[x])` and `#[x, ..]` is `Vector.concat(#[x], old)`. A
  missing map key starts from `#[]`.
- Generic transforms still go through `Iter`, then materialize explicitly when
  needed: `1..=3 |> Iter.map(f) |> Iter.to_vector()` builds the vector in one
  pass with no intermediate list
- A vector pattern takes a vector apart from either end: `#[first, ..rest]`,
  `#[.., last]`, `#[a, ..mid, z]`, `#[a, b, ..]` and the exact `#[a, b]`
  (§10 *Vector Destructuring*). The rest is a window onto the vector's
  storage, so binding it copies nothing

### Set

Collection of unique values, backed by `Map`. Elements may be any keyable value,
same as map keys. Iteration follows first-occurrence insertion order.

```nomi
roles = %["admin", "editor"]

empty: Set<String> = %[]
```

- Literal syntax: `%[1, 2, 3]`, the `%` and the elements in brackets. The
  empty set is `%[]`, and there is no empty constructor. A type over a set writes its name after the `%`,
  `%Tags["a"]`
- Elements equal at run time make one element; the same constant given twice
  (`%[1, 2, 1]`) is a compile error, by the rule for map keys (Map, *Repeated
  keys*)
- An empty `%[]` takes its element type from the expected type, as `[]` does;
  with none, its binding needs an annotation
- Homogeneous — all elements must be the same type
- Immutable — operations return new sets
- `Set.insert`, `Set.remove`, `Set.contains` (the `Contains` impl, a hash
  lookup), `Set.union`, `Set.intersection`, `Set.difference`, `Set.is_subset`,
  and `Set.size` are container-specific operations
- `a + b` is `Set.union(a, b)` and `a - b` is `Set.difference(a, b)`; both
  operands are sets, so one element is `s + %[x]`
- `%[..s, x]` is `Set.union(s, %[x])` written as a literal, so the base's
  elements keep their places and new ones follow. A set takes spreads
  anywhere, any number of them (*Literal forms*): `%[x, ..s, ..t]` is the
  union of `%[x]`, `s` and `t` in that order. A first spread is shared, so
  `%[..s, x]` is one insert into `s`, while `%[x, ..s]` builds a new set. A
  spread is a set or any other `Iter` of its elements (`%[..tags, "new"]`
  with `tags` a list), and a literal of one set spread needs an element
  (`a set spread with no elements is its base value; write \`s\``). At a field
  or key of an update, the bare `%[.., x]` adds to the set already there (§4
  *Nested updates*); a missing map key starts from `%[]`
- `Set<T>` implements `Equatable` and `Hashable`, but not `Comparable`
- A set pattern tests membership: `%["admin", ..rest]` matches a set holding
  `"admin"` and binds the other elements, `%["admin", ..]` only tests, and
  `%[1, 2]` matches exactly that set (§10 *Set Destructuring*). It never
  covers every set, so a `case` needs a `_` arm

### Map

Key-value collection. Any keyable value can be a key (safe because all values are immutable). Functions and values holding functions cannot be keys since they don't support `==`.

```nomi
ages = %{"Alice" => 30, "Bob" => 25}

name = Map.get(ages, "Alice") // Maybe<Int>

updated = Map.put(ages, "Carol", 28) // new map with Carol added

updated = Map.merge(ages, %{"Alice" => 31, "Bob" => 26}) // new map with values changed
```

- Literal syntax: `%{key => value}`. The empty map is `%{}`, which takes its key and value types from the expected type; there is no empty constructor. A map-distinct type or a map-payload variant writes its name after the `%`: `%Kvs{"a" => 1}`, `%Json.Obj{"k" => v}`, `%.Obj{"k" => v}` (§4 *Distinct Types Over Tuples and Maps*).
- `%{` and `%Name{` always open a map literal and `#{` and `#Name{` a struct literal, so `%Kvs{}` is always the empty map and `#Point{}` always a struct. A plain `{` is a block, never a map, and a name followed by `{` never starts a literal (`Map{"a" => 1}` is a parse error). Where an operand begins, `%{`, `%[` and `%Name` start a literal, written with no space after the `%`; after an operand, `%` is the remainder operator (`a % b`).
- Keys are always expressions — string literals require quotes, bare identifiers are evaluated as variables, and any keyable value works (tuples, variants, lists, structs, distinct types), not just scalars
- `Map.get` returns `Maybe` since key might not exist. For a key the program guarantees is there, `Map.get(m, k)!` (§11 *Unwrapping with `!`*) answers the value itself and traps on a missing key: ``line 9: `Map.get(m, "z")` found nothing`` (§11 *Traps, `Maybe` and `Result`*)
- `Map.put` adds a single key-value pair, `Map.merge` combines two maps (second map wins on conflicts)
- `a + b` is `Map.merge(a, b)`; both operands are maps, so one entry is `m + %{k => v}`. There is no `Map - Map`
- Operations return new maps
- Maps iterate in insertion order. `Map.put(m, k, v)` appends the entry at the end when `k` is new, or preserves position when `k` already exists (only the value is updated). `Map.merge(a, b)` preserves `a`'s order, then appends any new keys from `b` in `b`'s order.
- `%{..m, k => v}` is `Map.merge(m, %{k => v})`, written as a literal, and a map literal takes spreads anywhere (see *Map update by spread* below)

```nomi
%{"name" => "Alice"} // string literal key

%{key => "Alice"} // variable key — evaluates key

%{String.lowercase(k) => "Alice"} // any expression as key

%{#(1, 2) => "origin"} // composite key — tuple

%{Color.Red => "danger"} // composite key — variant

%{#Point{x: 1, y: 2} => "p"} // composite key — struct
```

### Default Values

Struct fields can have default values. Fields with defaults can be omitted at construction:

```nomi
struct Response {
    status: Int = 200
    body: String = ""
}

ok = #Response{} // status: 200, body: ""

not_found = #Response{status: 404} // status: 404, body: ""

full = #Response{status: 200, body: "hi"} // all explicit
```

Fields without defaults must always be provided. Use constructor functions when you need validation or transformation logic beyond simple defaults.

A field default has no function to exit, so a `?`, `return`, `break`, `continue` or an assertion written directly in it is a compile error at the `?` or the keyword (`` `?` cannot be used in the default of field 'port' of Config: a default has no function to return from ``).

A struct-shaped enum variant's fields take defaults the same way, and a default expression runs per construction, only when its field is omitted:

```nomi
enum Shape {
    Circle {radius: Float = 1.0}
    Rectangle {width: Float = 2.1, height: Float}
}

unit = #Shape.Circle{} // radius: 1.0

tall = #Shape.Rectangle{height: 9.0} // width: 2.1, height: 9.0
```

Only named fields take defaults. A positional payload (`Circle Float`) and a bare variant (`North`) cannot: `Circle Float = 3.14` and `North = 1` are compile errors, and the positional one names the struct-shaped form to use instead. A default needs a name so a construction that omits it still says what it left out, and a positional variant referenced bare (`Shape.Circle`) already means the constructor as a function value.

### Optional Fields

A field whose *value may be absent* uses `Maybe<T>`:

```nomi
struct User {
    name: String
    nickname: Maybe<String>
}

user = #User{name: "Alice", nickname: None}
```

`Maybe<T>` and "field with a default" are independent concepts. A field with a default (see Default Values above) always has a value at runtime — the default just spares the caller from spelling it out. `Maybe<T>` says the value can semantically be absent (`None`). The two compose: `nickname: Maybe<String> = None` would mean "optional, defaults to absent."

### Construction

Struct construction uses braces with named fields. Field punning is a shorthand: when a variable has the same name as a field, the field name alone is enough:

```nomi
user = #User{name: "Alice", age: 30}

// destructuring — type name not needed: `#{...}` takes the value's struct
#{name, age} = user

#{name: n, age: a} = user

// field punning — `name` and `age` are bound already, so the field names
// on their own are enough
punned = #User{name, age} // same as #User{name: name, age: age}

bumped = #User{name, age: age + 1} // mix punning and explicit
```

Positional data uses tuples `#(value, value)` or enum variants with parens — struct construction always requires named fields.

A brace literal names each field at most once. `#User{name: "Al", name: "Bo"}` is the compile error `field 'name' is given twice in this User literal`, at the second `name`; there is no last-wins rule. The same holds for an anonymous literal (`this struct literal`), a struct variant (`#.Rect{w: 1, w: 2}` is `this Rect literal`), the fields after a spread and a `Struct.update` patch. A field after a spread may repeat a field of the base, since replacing it is what the spread is for.

A struct can also be constructed in **call-form** by passing a single anonymous struct value to the type name:

```nomi
f1 = #User{name: "Alice", age: 30} // literal

f2 = User(#{name: "Alice", age: 30}) // call-form
```

The two forms are equivalent — pick whichever reads better. The call-form passes an anonymous struct value to the constructor, which coerces it to the nominal struct. Field names and types must match exactly; defaulted fields can be omitted just as in the literal:

```nomi
struct Defaulted {
    a: Int
    b: String = "default"
}

d = Defaulted(#{a: 7}) // b takes its default
```

Generic structs work the same way — type parameters are inferred from the anonymous struct's shape:

```nomi
struct Box<T> {
    v: T
}

b = Box(#{v: 1}) // T = Int, inferred
```

#### Target-typed construction

`#{...}`, a struct literal with no type name and no spread, builds the nominal struct its position expects, so the type name after the `#` can be left out where the context already says it:

```nomi
struct Address {
    street: String
    city: String
    zip: String = "00000"
}

struct Person {
    name: String
    address: Address
}

fn home() -> Address {
    #{street: "1 Main", city: "Bath"} // the return type says Address
}

fn main() {
    a: Address = #{street: "2 Main", city: "Bath"} // the annotation says Address
    ada = #Person{name: "Ada", address: #{street: "3 Main", city: "York"}} // the field says Address
    people: List<Person> = [#{name: "Bo", address: a}] // the element type says Person
    dbg a == #Address{street: "2 Main", city: "Bath"}
    dbg home().zip
    dbg ada.address.city
    dbg people
    Unit
}
```

The positions that supply the struct are the ones that supply an enum to `.Variant` (see *Variant resolution*):

- an annotated binding or `once`;
- a struct field in construction;
- a function or constructor argument;
- a return value or block tail;
- an element of a typed `List`, `Set`, `Vector` or `Map` literal;
- a `case` or `if` arm whose result has an expected type;
- an operand of `==`, `!=`, `<`, `>`, `<=` or `>=` (`p == #{x: 1, y: 2}` builds `p`'s struct);
- a generic position once its type argument is known (`b: Box<Int> = #{item: 3}` builds `Box<Int>`; `Some(#{street: "1 Main", city: "Bath"})` under `Maybe<Address>` builds an `Address`).

The literal follows the ordinary construction rules and builds exactly the value `#Address{...}` builds: every field without a default is given, defaults fill in the rest, an unknown field is rejected, and an opaque struct is constructed this way only in its defining file. Errors name the struct: `missing field 'street' of Address`, `field 'city' of Address: expected String, got Int`, `Address has no field 'zip'`.

Where no struct type is expected, `#{...}` is an anonymous struct, as below. It also stays anonymous where the expected type is an anonymous struct type, an interface, a type parameter or an enum: none of them names one struct to build, so the checker does not guess, and a mismatch there reports the anonymous struct's type (`expected Display, got #{street: String, city: String}`).

An empty `#{}` builds a struct its position expects, from the struct's field defaults; where none is expected it is the error `an anonymous struct has at least one field`. Under a struct-update spread a literal without `..` is still a new struct; a literal with a bare `..` (`#{.., city: "NYC"}`) updates the field's current value instead (see *Struct Updates*).

A plain `{` always opens a block, so `{x: 1}` is a block whose first statement is `x: 1`, a parse error, and `{name}` is a block whose value is `name`. A name followed by `{` never starts a literal either: `Point{x: 1}` is a parse error at the `{`, and every struct literal starts with `#`.

### Struct Updates

`Struct.update` returns a new struct with selected fields replaced. It is the sole function of `Struct`, the universal interface every struct, named or anonymous, satisfies, so it is reached type-qualified (`Struct` is in the prelude, so no import is needed).

Its signature is `update(original: self, updates: Partial<self>) -> self`; for a call such as `Struct.update(point, ...)`, `self` denotes `Point`, so the return type is `Point`, not an abstract `Struct`. `updates` is a `Partial<self>`, a built-in type (like `List<T>` / `Map<K, V>`) describing a *partial* of the struct: an anonymous struct whose fields are a subset of the target's. Each field it writes is a whole value of that field, or, in a literal patch, a literal with a bare `..` that updates the field's current value (*Nested updates* below).

```nomi
updated = Struct.update(user, #{name: "Bob", age: 42})

// works naturally with pipes (inside users.nomi)
user
|> Struct.update(#{name: "Bob"})
|> users.validate()
|> users.save()?
```

**Nested updates.** A bare `..`, written with no base, stands for the value already at the field or key the literal is written at. A literal holding one is that value with the changes written, and a literal without one is a whole new value that replaces the field:

```nomi
// `..` is user.address: only city changes, street and zip are kept
Struct.update(user, #{address: #{.., city: "NYC"}})

// means:
Struct.update(user, #{address: #{..user.address, city: "NYC"}})

// nests to any depth
Struct.update(company, #{
    ceo: #{
        ..,
        address: #{
            ..,
            city: "NYC",
        },
    },
})

// no `..`: a whole new Address replaces the field
Struct.update(user, #{address: #{street: "123 Main", city: "NYC", zip: "10001"}})
```

`#{address: #{city: "NYC"}}` is therefore a whole `Address` with no `street`, and is the error `missing field 'street' of Address`, whose help suggests `#{.., city: "NYC"}`. The same holds for an anonymous-typed field: there is no width subtyping, so a brace that leaves out a field is not the field's type.

The `..` works at any field or key of an update, for every value that has a spread form:

| At a field or key holding | Write | Means |
|---|---|---|
| a struct | `#{.., f: v}` | the struct with `f` replaced, as `#{..old, f: v}` |
| a map | `%{.., k => v}` | `Map.merge(old, %{k => v})` |
| a list | `[x, ..]` or `[.., x]` | `[x, ..old]` or `[..old, x]` |
| a set | `%[.., x]` | `Set.union(old, %[x])` |
| a vector | `#[.., x]` or `#[x, ..]` | `Vector.concat(old, #[x])` or `Vector.concat(#[x], old)` |

The bare `..` may stand anywhere a spread may, beside other spreads (`%{.., k => v, ..defaults}`), and a literal takes one: a second is `list literal takes one bare \`..\`` (or `vector`, `set`, `map`). In a map, an entry written before every spread has no current value, since nothing before it holds its key.

**Where a bare `..` is legal.** Only as the spread of a literal written as the value at a field or key of a literal that is itself an update: one with a named spread (`#{..base, ...}`, `%{..base, ...}`), one that is a bare-`..` literal, or the literal patch of a `Struct.update` call (whose fields are always update positions, since an update is partial).

Anywhere else there is no current value, and the `..` is the error `a bare \`..\` has no value to update here`:

- at the top of a plain literal (`x = #{.., a: 1}`);
- in a list element (`[#{.., a: 1}]`, which has no key);
- in an operand of `+` or `Map.merge` (which stay shallow);
- in a call argument;
- in a patch passed to any function other than `Struct.update`.

The top-level spread always names its base. A literal whose `..` is followed by nothing (`#{..}`, `[..]`) is `an update with nothing after \`..\` changes nothing; leave this field or key out`.

**A `..` must stand for a value of its literal's kind.** `#{.., f: v}` at a list field is `struct spread \`..\` requires a struct, got List<String>`, and likewise for the other forms. A `Maybe`-typed field has no `..` form: the position may hold no value, so `#{.., city: "NYC"}` at a `Maybe<Address>` is `struct spread \`..\` requires a struct, got Maybe<Address>`, and the field takes a whole value (`Some(...)`, `None`). `Some(#{.., ...})` is a call argument, so it has no value to update either. An interface-typed field takes values only, as below.

**A missing map key is created.** In a map update, the base may lack an entry's key, so a `..` at a key may have no old value. It then stands for nothing, and the literal builds the value: an empty map, list, set or vector with the entries or elements written, or a struct from the fields written and the struct's field defaults (*Default Values*). Positions inside a missing value are missing too, so a whole missing chain is built:

```nomi
// no "address" key: the result has "address" => %{"city" => "Atlanta"}
%{..team, "address" => %{.., "city" => "Atlanta"}}

// Geo's fields default to lat 0 and city "?": a missing "rome" builds #Geo{lat: 0, city: "Rome"}
%{..geos, "oslo" => #{.., lat: 59}, "rome" => #{.., city: "Rome"}}
```

The compiler knows which fields a struct literal leaves out, so a struct whose omitted field has no default is a compile error, never a runtime trap: `a missing key leaves \`..\` no Address to update, and field 'street' has no default`. A struct field always has a value, so this applies only under a map key.

**Conformance is structural.** Every struct value satisfies `Struct`; no non-struct type does, with no conformance entry written anywhere. Requiring `Struct` of a non-struct, by calling `Struct.update(5, …)` or by passing a non-struct to a `where T: Struct` bound, is a compile-time error (`Int does not implement Struct`), never a runtime trap.

The compiler also verifies the patch's field names and types against the target via `Partial<self>`: an unknown field name (`User has no field 'bogus'`) or a type-mismatched override (`field 'age' of User: expected Int, got String`) is a compile error. Only the top-level patch target must be a struct; its *fields* may be any type. A patch held in a binding is checked by its type, and its fields must be whole values.

Because `Struct` is a genuine interface, it is also usable as a **bound** (`fn widen<T>(x: T) -> T where T: Struct`) and an **existential** (`fn dump(s: Struct)`, `List<Struct>` holding heterogeneous structs). It is **not hand-implementable**, though. Conformance is decided by shape, not a registered impl, and `update` is a final default no impl can replace, so an `impl Struct for T { ... }` block could not change what satisfies `Struct` and is rejected (`Struct` is a built-in structural marker and cannot be implemented).

**Opacity restricts the operation, not the conformance.** An *opaque* struct (§4 *Opaque distinct types*) satisfies `Struct` exactly like any other struct: at a `where T: Struct` bound, at a `Struct` existential, and everywhere else conformance is asked. Conformance is a property of the type's shape and nothing else.

What opacity closes is the one place `Struct.update` names a private field: **a patch may not name a field of an opaque struct from outside that struct's defining file** (`cannot update field 'value' of opaque type 'Counter' outside its defining module`). This is the same rule as the field-access row of §4 *Opaque distinct types*, applied to the patch. It composes through nesting: `Struct.update(box, #{inner: #{.., value: 0}})` is rejected when `Box.inner` is an opaque `Counter`, even though `Box` itself is transparent.

Replacing a value wholesale names no field and stays legal, including replacing an opaque field: `Struct.update(box, #{inner: counter.new()})` is fine. The auto-`Debug` default makes the same choice for an opaque type (§4 *Opaque distinct types*): `Debug` stays satisfied by every type, and only the *body* goes name-only.

### Enums (Algebraic Data Types)

Enums (sum types) are declared with the `enum` keyword. Each variant is written on its own line — there is no `|` separator, no comma, and no single-line form. Enum bodies are always multi-line.

```nomi
enum Maybe<T> {
    None
    Some T
}
```

Enums are always named. Layout is fixed: one variant line at a time, always multi-line — the formatter never collapses an enum body onto one line. Variants can carry data. Helper functions and `once` values live beside the enum, at file level or in an inherent `impl` block. Derives are sibling `derive Iface for Enum` declarations. Manual interface implementations are sibling `impl Iface for Enum { ... }` blocks. Enums can implement interfaces (see §11 *Error Types* for an example with `Display`).

A variant payload is written as a type expression after the variant name, with no wrapping parens — same shape as a distinct-type declaration. Examples: `Number Int`, `Position #(Int, Int)`, `Card {rank: Int}`, `Computation (Int) -> Int`. Construction (`Token.Number(42)`) and pattern matching (`case t { Number(n) -> ... }`) keep their parens / braces; only the declaration drops the construction-site parens.

Enum variants live in the enum's member surface. Within a single enum, variant names cannot conflict with other variant names. The compiler errors on collisions.

#### Variant Kinds

Four kinds of variants. The fragments below show variants as they appear inside an enum body — each on its own line.

**Bare variants** — no data:

```nomi
Point

Permanent

None
```

**Single-payload variants** — exactly one payload type, written as a bare type expression after the variant name:

```nomi
Some T
Milliseconds Int
Rectangle #(Float, Float)    // payload is a tuple
Bag Map<String, Int>        // payload is a generic type
Computation (Int) -> Int    // payload is a function type
```

A single-payload variant carries one value. The payload type can be anything — primitive, tuple, struct, distinct, generic, or function type. If you want to bundle several values, spell the tuple explicitly (`Rectangle #(Float, Float)`) or — usually nicer — name the bundle as a distinct or use a struct variant. Multi-positional declarations (`Rectangle Float, Float`) are not accepted; the parser rejects them with a hint pointing at the explicit tuple form. The payload syntax mirrors a distinct-type declaration (`type Rectangle #(Float, Float)`).

**Struct variants** — named fields in braces, with optional defaults (the payload's anon-struct shape keeps its commas — only declaration *bodies* are newline-separated):

```nomi
Rectangle {width: Float, height: Float}
HttpError {status: Int, message: String, retryable: Bool = False}
```

**Embedded types** — a standalone struct or distinct type included as a variant via `embeds`. The type is defined independently and can appear in multiple enums:

```nomi
enum Item {
    embeds Circle // struct
    embeds UserId // distinct type
}
```

Only struct types and distinct types can be embedded. Embedding an interface (`embeds SomeIface`) is rejected: there is no subtyping relationship to install (open polymorphism over an interface would be `dyn Trait`-style dispatch, which Nomi does not support; see §12). For an interface-typed payload, use a single-payload variant: `Render Renderable`.

Embedding an enum (`embeds Shape`), directly or through a `typealias` that names one, is rejected at the embedded name; carry the enum in a single-payload variant instead (`Shape Shape`, matched as `Drawable.Shape(Shape.Square(n))`). A distinct over an enum (`type Boxed Shape`) is a distinct type and embeds.

Embedded structs and embedded distinct types are types of their own and can be used as function parameter types (see "Variants as Parameter Types" below). Struct variants and embedded structs are constructed with a struct's two forms: the literal `#Shape.Rectangle{...}` or `#.Rectangle{...}`, or the record call form `Shape.Rectangle(#{...})`. They are matched with a struct pattern, `#.Rectangle{...}`.

A struct-shaped variant's paren pattern matches the anonymous struct of its fields, so `.Rectangle(r)` binds that record and `.Rectangle(#{width, height: 0.0})` is a record pattern over it. Single-payload variants use parens at construction and pattern sites (only the declaration drops the parens). §4 "Embedded Types" states the construction rule in full.

#### Examples

```nomi
struct Circle {
    radius: Float
}

enum Shape {
    embeds Circle
    Rectangle {width: Float, height: Float}
    Point
}
```

```nomi
enum Error {
    HttpError {status: Int, message: String, retryable: Bool = False}
    Timeout
    ConnectionRefused
}
```

#### Construction and Typing

A variant constructor produces a value of the **enum type**, not a distinct variant type. This means `#Shape.Circle{radius: 5.0}` has type `Shape`, `Some(42)` has type `Maybe<Int>`, and `True` has type `Bool`. There is no separate "variant type" to widen from — the value is already the enum type at the point of construction.

Variants must be **qualified** at construction sites: either as `EnumName.Variant` (`Shape.Circle(5.0)`) or as the dot-leading shorthand `.Variant` (`.Circle(5.0)`) when the expected type at the position determines the enum. Bare names like `Circle(5.0)` or `Point` are not legal; the qualification rule eliminates ambiguity when two enums share variant names (e.g. enums `BinaryOp` and `AssignOp` both having `Add` and `Sub` variants in the same file).

The few prelude-promoted variants, `Some`, `None`, `Ok`, `Err`, `True` and `False`, are bare-callable everywhere because the standard library's `Maybe`, `Result`, and `Bool` enums are imported by default; user enums cannot opt into the prelude. See the *Variant resolution* subsection below for the full rule on when the dot-leading form resolves.

```nomi
shape = #Shape.Circle{radius: 5.0} // embedded struct

shape = #Shape.Rectangle{width: 3.0, height: 4.0} // struct variant

shape = Shape.Point // bare variant

err = #Error.HttpError{status: 404, message: "not found"} // retryable defaults to False

err = #Error.HttpError{status: 503, message: "unavailable", retryable: True}

x = Animal.Dog("Rex") // x has type Animal — no annotation needed

y = Some(42) // y has type Maybe<Int>          (prelude variant)

active = True // active has type Bool            (prelude variant)

// Dot-leading shorthand at typed positions:
s: Shape = #.Circle{radius: 5.0} // expected type Shape from the annotation

c: Color = .Red // bare-payload form

paint(.Red) // expected type Color from paint's signature
```

This rule eliminates the need for typed bindings purely for type widening. You never need to write `x: Animal = Animal.Dog("Rex")` because `Animal.Dog("Rex")` is already an `Animal`. Embedded structs and embedded distinct types can also be used as **parameter types** (see "Variants as Parameter Types" below). Such a parameter takes a value of the embedded type, not of the enum: a `Shape` may hold another variant, so a caller holding a `Shape` matches it first (see "Type Narrowing").

When a file works heavily with one enum, an owner selector can lift specific variants into bare scope (see §14):

```nomi
import shape.Shape.{Circle, Point, Rectangle}

shape = #Circle{radius: 5.0} // bare-callable after the owner selector import

shape = Point
```

A selected variant of a generic enum infers the enum's type arguments as the qualified spelling does: after `import shapes.Holder.{Of}`, `#Of{value: 1}` is a `Holder<Int>`, from the field or from the expected type where there is one.

A list-, map-, vector- or set-payload variant written as a literal infers the same way, in every spelling, from its elements: with `Items List<T>` and `Named Map<String, T>` in `Bag<T>`, `shapes.Bag.Items[1, 2]`, `Bag.Items[1, 2]` in the declaring file and `Items[1, 2]` after `import shapes.Bag.{Items}` are each a `Bag<Int>`, and so is `%Named{"a" => 4}`.

An empty literal (`Items[]`, `%Named{}`) takes its arguments from the expected type, and without one its binding needs an annotation, as `[]`'s does. The std collections' literals, `#[1, 2]`, `%[1, 2]` and `%{"a" => 1}`, infer the same way: `%[]` takes its element type from the expected type.

**A variant's name never takes a type's place.** Because a same-file variant is never referenced bare, its name does not compete with the file's other names. A variant may share its name with a type, interface or function the same file declares, or with a name the file imports, in either source order. That other name is what the bare spelling means: in type position, in an `impl` header, as the owner of a call, and as a value.

The variant stays reachable as `Enum.Variant`, as `.Variant` and in patterns. No legal program is made ambiguous by this, because the only reference whose meaning changes is a bare same-file variant, which is an error either way. A variant imported with an owner selector is an import like any other, and two non-variant declarations of one name remain the error "'X' is already defined in this scope".

```nomi
import std/json.{Json, ToJson}

// The variant is Op.ToJson; bare ToJson is still the interface.
enum Op {
    ToJson
    Other
}

fn encode<T>(v: T) -> Json where T: ToJson {
    ToJson.to_json(v)
}
```

#### Variant Resolution

A `.Variant` expression (or `.Variant(payload)` / `#.Variant{fields}` / `.Variant[elements]` / `#.Variant[elements]` / `%.Variant{entries}`) resolves to the variant `Variant` of enum `E` when, at the expression's syntactic position, the **expected type** is `E`. The expected type is the one the checker's standard outside-in walk finds, from the position to the enclosing declaration. The walk passes through transparent constructs:

- `case`/`if-else` arm result positions, block-expression returns and `return` statements;
- list, tuple and map literal elements;
- generic-function argument positions whose `T` is constrained by the call's return type against an outer expected type, including the head of a pipe into such a call and the arguments the stage writes after it.

The constraint is solved before the arguments are checked, so it reaches a variant nested anywhere inside them: `exits: Map<Direction, Place> = Iter.to_map([#(.North, .Cave)])` checks the list against `Iter<#(Direction, Place)>`. An `if` or `case` argument is the value of its branches, so the constraint reaches through it too: in `fn pick(n: Int) -> Maybe<Color>`, `Some(if n == 1 { .Red } else { .Blue })` resolves both variants to `Color`, and `Ok(case ... { ... -> #{category: .FullHouse, ranks} })` builds the `Ok` type's struct in every arm.

A list, vector or set literal checked against `Iter<T>` checks each item against `T`, as it would against `List<T>`. The heads of a list spread are elements too: `a: List<Color> = [.Red, ..rest]` resolves `.Red` against `Color` and checks `rest` against `List<Color>`. Inside a generic function its own type parameters determine as any type does, so `[.Right(x), ..path]` against `List<Crumb<T>>` resolves `.Right` to `Crumb<T>.Right`.

An operand of `==`, `!=`, `<`, `>`, `<=` or `>=` is a determining position too: the two operands have one type (§8 *Operators*), so each is checked against the other's. The operand whose type depends on its position (a `.Variant` in any spelling, or a `#{...}` literal with no type name) is checked second, against the type of the other: `k == .Deposit` and `.Deposit == k` both resolve against `k`'s enum, and `p == #{x: 1, y: 2}` builds `p`'s struct.

The comparison's own expected type (`Bool`, or none at a statement or `if` condition) is never its operands'. When both operands are dot-leading (`.Deposit == .Withdrawal`), neither names the enum, and the comparison is an error that asks for one to be qualified.

A **generic variant constructor** is exactly such a position: `Ok(.Quit)` in a `fn (): Result<Input, String>` resolves `.Quit` to `Input.Quit`, because `Ok`'s payload param is pinned from `Ok`'s `Result<T, E>` return against the outer `Result<Input, String>`. The same holds inside a `case`/`if` arm, an annotated binding, or an argument slot. The outer type may name the enclosing function's own type parameters: in `fn write<T>(buffer: Buffer<T>, item: T) -> Result<Buffer<T>, Error>`, `Err(.Full)` takes `E` from it as `Error` and leaves `T` to the arguments, since a callee parameter is pinned only to a type that names no type parameter.

The walk does **not** look at later uses, unannotated `=` bindings, a bare `.Variant` standing alone as a **pipe stage** (`… |> .Guess() |> Ok()`, where the enum would have to be read from the downstream `Ok()`), or any other site that would require backward inference. This matches Nomi's broader explicit-types philosophy: variant resolution reuses the outside-in walk of ordinary type checking.

**An earlier element of the same literal.** A list, vector, set or map literal checked with no expected type (an unannotated binding, a row of a `subtests` table, an argument whose parameter type nothing has solved) checks its elements left to right. Each element after the first is checked against the type the elements before it give, as against an expected type, whenever that type has an enum or a named struct in it: it is one, or one is among its element, key, value, tuple element or type argument types. A map's keys and its values are two positions, each with its own type.

So the first qualified element sets the enum for the bare variants after it, as Swift's `[Color.red, .green]` does: `[Color.Red, .Green]` is a `List<Color>`, and `%{Nucleotide.A => 0, .C => 0}` a `Map<Nucleotide, Int>`. Nesting is the same rule applied at each level, since the earlier element's whole type is what the later one is checked against: `[%{N.A => 0}, %{.C => 1}]`, `[#(Color.Red, 1), #(.Green, 2)]` and `[Some(Color.Red), Some(.Green)]` resolve. So does `[Ok([Color.Red]), Ok([.Green]), Err("none")]`, where the error type the first `Ok` leaves open does not stop the enum its value fixes from reaching the next.

A `#{...}` literal with no type name after an element of a named struct builds that struct, as it would under an annotation: `[#Point{x: 0, y: 0}, #{x: 1, y: 2}]` is a `List<Point>`, and `[#(#Point{x: 0, y: 0}, "origin"), #(#{x: 1, y: 2}, "corner")]` a `List<#(Point, String)>`. An element whose type is still open sets nothing and blocks nothing: in `[[], [Color.Red], [.Green]]`, `[Color.Red]` fixes the element type `[]` left open, so `.Green` resolves. The heads of `[h1, h2, ..rest]` count as elements.

Resolution runs left to right only: in `[.Red, Color.Green]` nothing before `.Red` gives it an enum, so `.Red` is the *no determinable enum type* error, whose hint asks for the first element to be qualified. A tuple's elements are separate positions of separate types, so `#(Color.Red, .Green)` gives `.Green` nothing. An expected type, when the literal has one, is what every element is checked against instead: in `xs: List<Size> = [Color.Red, .Large]`, `.Large` resolves to `Size.Large` and `Color.Red` is a mismatch.

**An earlier arm of the same `case`, or the first branch of the same `if`.** A `case` or an `if` checked with no expected type follows the same rule for its arms. Each arm's value after the first is checked against the type the arms before it give, as against an expected type, whenever that type has an enum or a named struct in it (and, for a struct, the arm's value holds a `#{...}` literal with no type name). So `format = case order { .Less -> Format.Portrait  .Equal -> .Square  .Greater -> .Landscape }` is a `Format`, as `format = if wide { Format.Landscape } else { .Portrait }` is.

A diverging arm (`todo`, `return`) gives nothing, and the arms after it take the type from the first arm that has a value. Resolution runs from the first arm on: with `.Square` first and `Format.Portrait` second, `.Square` is the *no determinable enum type* error. An expected type, when the `case` or `if` has one, is what every arm is checked against instead.

Concrete consequences:

| Site | Resolves? |
|---|---|
| `#Box{color: .Red}` | ✓ field type is `Color` |
| `paint(.Red)` (paint takes Color) | ✓ param type is `Color` |
| `Iter.sort(xs, .Descending)` | ✓ param type is std/comparable's `Direction`; the calling file need not import it |
| `Iter.sort_with(xs, fn a, b -> .Equal)` | ✓ the lambda's result is checked against the callback's declared result, `Ordering`; a declared result holding a type parameter supplies no enum |
| `paint(case x { 1 -> .Red; _ -> .Blue })` | ✓ propagates through case arms |
| `palette: List<Color> = [.Red, .Green]` | ✓ element type from annotation |
| `themes: Map<String, Color> = %{"a" => .Red}` | ✓ map value type from annotation |
| `palette = [Color.Red, .Green]` | ✓ element type from the earlier element |
| `counts = %{Color.Red => 0, .Green => 0}` | ✓ key type from the earlier key |
| `corners = [#Point{x: 0, y: 0}, #{x: 1, y: 2}]` | ✓ builds a `Point` from the earlier element |
| `c: Color = .Red` | ✓ binding annotation |
| `c: Color = id(.Red)` (generic `id<T>(x: T): T`) | ✓ annotation pins `T` through `id`'s return |
| `pair: #(Color, Size) = #(.Red, .Large)` | ✓ element types from annotation |
| `exits: Map<Direction, Place> = Iter.to_map([#(.North, .Cave)])` | ✓ annotation pins `K` and `V` before the list is checked against `Iter<#(K, V)>` |
| `exits: Map<Direction, Place> = [#(.North, .Cave)] \|> Iter.to_map()` | ✓ the pipe's head is checked against the stage's pinned first parameter |
| `Ok(.Quit)` in `fn (): Result<Input, String>` | ✓ generic constructor's payload pinned from the return |
| `Ok(.Guess(n))` in a `case`/`if` arm | ✓ expected type flows from the arm |
| `c: Color = if cond { .Red } else { .Blue }` | ✓ annotation propagates through if |
| `pub fn default_color() -> Color { .Red }` | ✓ annotated return position |
| `c == .Red`, `.Red != c`, `if c == .Red { … }` (`c: Color`) | ✓ the other operand's type is `Color` |
| `size < .Large` (`size: Size`, `Size` is `Comparable`) | ✓ the other operand's type is `Size` |
| `p == #{x: 1, y: 2}` (`p: Point`) | ✓ builds a `Point` from the other operand's type |
| Patterns: `case (jv: Json) { %.Obj{...} -> ... }` | ✓ scrutinee's type is enum |
| `c = .Red` (unannotated binding) | ✗ no enclosing expected type |
| `palette = [.Red, Color.Green]` | ✗ nothing before `.Red` names the enum — qualify the first element |
| `id(.Red)` alone (statement position) | ✗ `T` unconstrained |
| `c = id(.Red); paint(c)` | ✗ would require backward flow from `paint` |
| `… \|> .Guess() \|> Ok()` (bare `.Variant` pipe stage) | ✗ would require backward flow from the next stage — qualify it (`Input.Guess()`) |
| `.Red == .Blue` | ✗ neither operand names the enum — qualify one (`Color.Red == .Blue`) |
| `paint(.NotAColor)` (Color has no `NotAColor`) | ✗ enum found, variant absent |
| `f(.Red)` where `f` takes `Box` | ✗ expected type isn't an enum |

**Prelude carve-out.** The prelude variants `Ok`, `Err`, `Some`, `None`, `True`, `False` remain reachable as bare names through the prelude's scope export, not through variant resolution. Calling `Ok(user)` or matching `case r { Ok(v) -> ... }` is ordinary name resolution. The dot-leading rule and prelude bare-name reachability are independent paths — they never collide because the prelude exports don't conflict with the dot form (both `Ok(user)` and `.Ok(user)` work; the bare form is idiomatic for prelude variants).

**Diagnostics.** Three failure modes:

- *No determinable enum type at this position.* The position has no annotation/signature to walk to, and no enclosing call/case/binding determines an enum. Example: `c = .Red` with `c` never used in a typed position. Resolution: annotate the binding, or qualify the variant; in a literal with no expected type, qualifying an earlier element of the same position is enough.
  - Once an element of such a literal has a variant this error refuses, the later elements' variants are not reported with it: in `[#(.Small, [Color.Red]), #(.Large, [.Blue])]` the one error is at `.Small`, whose hint names `Size.Small`, since qualifying it resolves the rest.
  - An argument whose parameter type is a type parameter of the called function that nothing has solved determines no enum either: in `total = String.to_int(s) |> Maybe.to_result(.SyntaxError)?`, `to_result`'s error type is fixed only by the `?` after the stage.
  - The error says no enum is known there and names the qualified variant (`Error.SyntaxError`) when one enum in scope declares it.
- *Expected type isn't an enum.* The walk found an expected type, but it's not an enum. Example: `b: Box = .Red`. Resolution: check the binding's type, or qualify.
- *No such variant on the enum.* The expected type is an enum, but the named variant doesn't exist on it. Example: `c: Color = .Purple`. Resolution: pick a valid variant.

**Struct literals use the same walk.** A `#{...}` literal, with no type name and no spread, at a position whose expected type is a nominal struct builds that struct: `#Box{color: .Red}` resolves `.Red` from the field type, and `#Person{name: "Ada", address: #{street: "1 Main", city: "Bath"}}` builds an `Address` from the field type the same way. The positions are this section's, and so are the limits: an unannotated binding has no expected type, so `a = #{street: "1 Main", city: "Bath"}` is an anonymous struct. See *Target-typed construction*.

#### Variants as Parameter Types

An embedded type is a type of its own, so a function that only operates on that variant can take it directly and read its fields:

```nomi
struct Circle {
    radius: Float
}

enum Shape {
    embeds Circle
    Rectangle {width: Float, height: Float}
    Point
}

// Circle is both a standalone struct and a Shape variant
fn area(circle: Circle) -> Float {
    3.14 * circle.radius * circle.radius
}

// Both are valid Shape values
shapes: List<Shape> = [#Circle{radius: 5.0}, #Shape.Rectangle{width: 3.0, height: 4.0}]
```

> **Status: not yet implemented.** A struct variant declared inline
> (`Rectangle {width: Float, height: Float}`) is not a type:
> `fn perimeter(rect: Rectangle)` and `fn perimeter(rect: Shape.Rectangle)`
> are both `unknown type` errors. Declare the payload as a struct and
> `embeds` it when a function needs to take that one variant. Track via
> `feature-status.md`.

**Embedded subtyping goes one way.** A value of an embedded type is accepted wherever its enum is expected: an argument, an annotated binding, a field, a return, a list, map or set element, and a type argument of any of those (`List<Circle>` where `List<Shape>` is expected).

An enum is never accepted where one of its embedded types is expected, at any of those positions, since a `Shape` may hold a variant other than `Circle`. `area(shape)` with `shape: Shape` is the error "argument 1: expected Circle, got Shape", whose help says to match the value first. The only way to get a `Circle` from a `Shape` is to match it: in an arm whose pattern is `#.Circle{...}`, the matched name is a `Circle` (see "Type Narrowing"):

```nomi
fn total(shape: Shape) -> Float {
    case shape {
        #.Circle{} -> area(shape) // shape is a Circle in this arm
        _ -> 0.0
    }
}
```

Where a `Circle` and a `Shape` meet without a direction, the result is the `Shape`. They meet that way as the two branches of an `if` or `case`, the elements of an unannotated list, vector or set, the keys or values of an unannotated map, or two arguments of one generic parameter. The same holds inside a tuple, record or collection: `[#(1, circle), #(2, shape)]` is a `List<#(Int, Shape)>`, and `[[circle], [shape]]` a `List<List<Shape>>`. When neither side takes the other's values, as `#(circle, shape)` beside `#(shape, circle)`, the elements do not join and the literal is an error. `==` compares a `Circle` with a `Shape` as two `Shape`s.

An impl function follows the same rule against its interface: it may not take a `Circle` where the interface's parameter is a `Shape`, nor return a `Shape` where the interface returns a `Circle`. A function value passed as an argument follows it too, since the callee calls it: `Iter.map(shapes, take)` with `take(c: Circle)` and `shapes: List<Shape>` is an error, because `take` would be called with every `Shape`, and `Iter.map(circles, area)` with `area(s: Shape)` is accepted.

#### Embedded Types

A standalone struct or distinct type can be embedded in one or more enums via `embeds`. Only structs and distinct types can be embedded — enums cannot embed other enums. This keeps variant provenance clear (every variant name traces to one definition) and avoids transitive flattening complexity. The embedded type exists independently — it can be constructed, passed to functions, and used as a type whether or not it's part of an enum:

```nomi
struct Circle {
    radius: Float
}

type UserId String

enum Shape {
    embeds Circle
    Point
}

enum Drawable {
    embeds Circle
    Line {length: Float}
}

enum Identifier {
    embeds UserId
    Anonymous
}

// Circle works on its own
c = #Circle{radius: 5.0}

fn area(c: Circle) -> Float {
    3.14 * c.radius * c.radius
}

// And as a variant of either enum
s: Shape = #Circle{radius: 5.0} // s is a Shape

d: Drawable = #Circle{radius: 5.0} // d is a Drawable

// Distinct types work the same way
id: Identifier = UserId("abc") // id is an Identifier
```

**Subtype coercion.** Embedded types are subtypes of their containing enum. A value of type `Circle` (where `Shape` has `embeds Circle`) is also a value of type `Shape`, and flows into `Shape`-typed positions — function arguments, list elements, return values, bindings — without explicit `Shape.Circle(...)` wrapping:

```nomi
fn render(s: Shape) -> String {
    ...
}

c = #Circle{radius: 5.0}

render(c) // Circle -> Shape arg

shapes: List<Shape> = [c, #Circle{radius: 1.0}, Shape.Point]

// each element coerces independently
uid = UserId("alice")

ids: List<Identifier> = [uid, UserId("bob"), Identifier.Anonymous]
```

The coercion reaches inside type arguments, tuple elements and record fields: a `Maybe<Circle>` fits where a `Maybe<Shape>` is expected, and so does a `Box<Circle>` where a `Box<Shape>` is, for any generic type. A construction in such a position builds the expected type, so its embedded value is widened where it sits:

```nomi
enum Box<T> {
    Full T
    Empty
}

b: Box<Shape> = Box.Full(c) // a Box<Shape>

h: Maybe<Shape> = Some(c)
```

A value already built at the narrower type converts the same way, inside a generic type, a tuple, a record or a collection's elements, keys and values: `m: Maybe<Circle> = Some(c)` then `w: Maybe<Shape> = m`, and `cs: List<Circle>` passed where a `List<Shape>` is expected.

The two operands of `==` and `!=` may differ the same way, and compare as the wider type: `Some(c) == Some(Shape.Point)` compares two `Maybe<Shape>` values and is `False`, and `Box.Full(c) == Box.Full(s)` for `s: Shape = c` is `True`. An operand that takes its type from the other (a literal holding `Shape.Point`) takes the wider of the two: `[c, c] == [s, Shape.Point]` compares two `List<Shape>` values.

The qualified construction form (`#Shape.Circle{radius: 5.0}`, `Identifier.UserId("alice")`) is still available — useful when type inference can't see the target enum, or when the reader benefits from the explicit variant tag. Pattern matching is unchanged: `case s { #Shape.Circle{radius} -> ... }` destructures embedded structs the same way regardless of how the value flowed in.

**Construction through a variant.** `Enum.V` followed by a construction syntax takes exactly the construction syntaxes V's own shape takes, builds that V, and widens it into the enum. The rule covers every struct-shaped variant, declared inline or embedded:

```nomi
struct Circle {
    radius: Float = 1.0
}

type UserId String

type Expired

enum Shape {
    embeds Circle
    Rectangle {width: Float = 2.0, height: Float}
}

enum Session {
    embeds UserId
    embeds Expired
}

// A struct shape, inline or embedded: the brace form and the record call
// form, piped or not. Omitted fields take their defaults.
a = #Shape.Circle{radius: 2.0}

b = Shape.Circle(#{radius: 2.0})

c = Shape.Circle(#{}) // #Circle{radius: 1.0}

d = #{height: 3.0} |> Shape.Rectangle() // #Rectangle{width: 2.0, height: 3.0}

e = Shape.Rectangle(dimensions) // a record value, as `Circle(rec)` takes one

// An embedded wrapping distinct: the distinct's call form, from its inner value.
f = Session.UserId("alice") // builds a UserId

g = "bob" |> Session.UserId()

// An embedded zero-sized type: the value, with no arguments.
h = Session.Expired
```

A struct has no positional call form, so neither does a struct-shaped variant: `Shape.Rectangle(4.0, 5.0)` is an error naming the brace and record forms. A struct has no function value either, so a struct-shaped variant is not one: `f = Shape.Rectangle` and `Iter.map(records, Shape.Circle)` are errors, and a lambda that builds the variant (`fn r -> Shape.Rectangle(r)`) is the function. A positional variant (`Iter.map(xs, Shape.Dot)`) and an embedded wrapping distinct (`Session.UserId`) are functions of their payload and remain values.

Passing a value that is already a V is not construction and is rejected too (`Shape.Circle(c)` with `c: Circle`, or `Session.UserId(uid)` with `uid: UserId`), because such a value widens on its own at any position that wants the enum (`s: Shape = c`, `area(c)`). `Session.Expired()` is rejected: the variant takes no arguments.

The built value is the same value as V widened into the enum. `Session.UserId("alice") == (w: Session = UserId("alice"))` is `True`, both render `UserId("alice")`, and both match `Session.UserId(name)` with `name` bound to the inner `"alice"`.

**Dispatch follows the enum.** A value in a position typed as the enum is a value of the enum, however it got there: built through the variant, or widened by a binding (`s: Shape = c`), an argument, a result, a field or a list element. Interface calls on it run the enum's impls, not the embedded type's: `Display.to_string(s)`, `Debug.inspect(s)`, and `==` and `<` through `Equatable` and `Comparable`.

The same value typed as the embedded type (`c: Circle`) runs the embedded type's impls. An enum's automatic `Debug` and its derived impls hand an embedded variant to the embedded type's impl, which is why both values above render `UserId("alice")`.

**Variant payload shape.** The variant's payload type — what the constructor takes and what the pattern destructures — depends on which kind of type is embedded:

- **Struct embed** (`embeds Circle`): the payload is the struct itself. `case s { #Shape.Circle{radius} -> ... }` destructures the struct fields.
- **Wrapping-distinct embed** (`embeds UserId` where `type UserId String`): pattern destructure binds the *inner* value directly: `case id { Identifier.UserId(name) -> ... }` binds `name: String`. Qualified construction is the distinct's own call form, `Identifier.UserId("alice")`, which builds a `UserId` from the inner String; the value is a `UserId`, equal to `UserId("alice")` widened into `Identifier`. A distinct over any other value works the same way: for `type Wrapped Circle`, `Shape.Wrapped(#{r})` is a struct pattern over the Circle, and `Shape.Wrapped(#Circle{r: 1})` builds a `Wrapped`.
- **Zero-sized distinct embed** (`embeds Expired` where `type Expired`): the payload is the (zero-sized) distinct. The variant takes no arguments — `Session.Expired` is field-access, not a call.

**Reading a field off the enum.** `s.radius` on a value typed as the enum reads the field of whichever variant the value is, from a struct-shaped variant or an embedded struct. A value of a variant without the field faults at run time (`variant 'Rect' has no field 'radius'`). Every variant that has the field must give it the same type: `w: Int` in one variant and `w: Float` in another makes `s.w` the error `field 'w' is Int in Shape.Rect and Float in Shape.Circle, so reading it off a Shape has no one type`; read it in a `case` arm that matches the variant.

### Distinct Types

Nominal types are always distinct from any other type — including their underlying representation, when there is one. The type name acts as a conversion function for construction. Always named. Nomi has three keywords for declaring nominal types: `struct` (record types — §4), `enum` (tagged unions — §4 *Enums (Algebraic Data Types)*), and `type` (the other distinct-type forms documented below). All three produce nominal, distinct types; this section covers specifically the `type`-keyword forms.

The body shape attached to the `type` declaration determines its kind:

- **Tuple-distinct** — `#(A, B)` (arity ≥ 2). Wraps a tuple.
- **Generic-distinct** — a generic type expression like `Map<K, V>`, `List<T>` or `Maybe<Int>`. Wraps a generic shape.
- **Primitive-distinct** — a bare type name like `Int`, `String`, or a declared struct, enum or distinct (`type Origin Point`, `type Twice Meters`). Wraps a single non-tuple type.
- **Zero-sized** — nothing after the name. A unique standalone tag. Equivalent to a bare enum variant in standalone form.

The wrapped type is the distinct type's representation, so it cannot contain the type itself, directly or through other distinct types: `type E E`, `type L List<L>`, `type M Maybe<M>` and the pair `type A B` / `type B A` are each an error at the declaration (`type 'L' is defined in terms of itself`). A recursive type is a struct or an enum, and a distinct type may wrap one: `struct Node { next: Maybe<Node> }` is legal, and so is `type Wrapped Node`.

Every distinct type that wraps a value satisfies the prelude interface `Distinct<T>` for exactly the type it wraps: `type Celsius Decimal` is a `Distinct<Decimal>`, `type Twice Meters` a `Distinct<Meters>` (not a `Distinct<Int>`), and a zero-sized type no `Distinct<T>`. Like `Struct` (§4), conformance is decided by the type, so `impl Distinct<Int> for X` is an error.

`Distinct<T>` declares no functions. It is a bound (`fn tag<D>(d: D) -> String where D: Distinct<Int>`), and on an interface default (`where self: Distinct<T>`) it lets the body take the implementor apart with `self(p)` and build one with `self(x)` (§12, *Defaults over distinct types*).

Derives are sibling `derive Iface for Type` declarations. Distinct type names
may be dotted PascalCase paths (`type Civil.Days Int`) when the type belongs
under a real parent type; the full dotted name is the nominal identity.

```nomi
type Id Int
type Status Int

fn id_from_string(s: String) -> Result<Id, String> {
    ...
}

fn id_to_string(id: Id) -> String {
    ...
}

id = Id(42)

// destructuring — mirrors construction syntax
Id(n) = id // n is 42, type Int

Id(_) = id // assert type without binding
```

The call form takes the one value the type wraps, checked against the wrapped type, prefix or piped: `Id(42)` and `42 |> Id()` build an `Id`, and `Id("42")` is an error naming both (`Id wraps Int, so Id(...) takes an Int; got String`).

A tuple-distinct's call form takes its one value too, the tuple: `Pair(#(1, "x"))`, or piped, `#(1, "x") |> Pair()`. Its flat call `Pair(1, "x")` is the error `Pair takes one argument, its tuple #(Int, String); got 2`, whose hint names the literal `#Pair(1, "x")`, which builds the type from its elements. `1 |> Pair("x")` is an error too (`Pair takes the piped value as its only argument, got 1 more`).

A distinct's value is read by destructuring, in any pattern position: a binding (`Id(n) = id`), a `case` arm, an `if` pattern, a binding with `else`, or a function or lambda parameter (`fn raw(Id(n)) -> Int`). Destructuring reads one level: for `type A Int` and `type B A`, `B(a) = b` binds an `A`. A file that reads a distinct's value often defines an accessor for it.

Calling a type name is not a conversion and not an unwrap:

- `Int(id)`, `Int("4")` and `String(4)` are errors (`` `Int` is a type, not a function ``). On a distinct argument the hint names the destructuring to write instead (`Id(n) = id`). Otherwise it names the conversion to call: `String.to_int` (a `Maybe<Int>`), `Int.to_float`, `Float.to_int`, or interpolation `"${x}"` for a String.
- Calling any other type name is an error too (`Dir(1)`, `Maybe(3)`, `Display(x)`). The type names with a call form are a struct (`Point(#{x: 1})`) and a distinct type.
- A pipe into a type name is the same call with the piped value first. A struct takes the piped record (`#{x: 1} |> Point()`), so `1 |> Point()` is an error (`Point expects an anonymous struct literal #{...} matching its fields, got Int`).
- An opaque struct or distinct (`Range`, `Instant`) has no call form outside its defining module, prefix or piped.

A distinct type that wraps a value, named without a call, is its constructor as a function value. `Id` is an `(Int) -> Id`, so `Iter.map(ns, Id)` builds an `Id` from each Int, `f = Id` binds the function, and `Id` passes where an `(Int) -> Id` is expected. A tuple-distinct's function takes the tuple (`(#(Int, String)) -> Pair`); §7 *Constructors as Function Values* states the rule for variants too.

Any other type name is not a value, a `host type` such as `Map` or `List` included, wherever it stands (a binding, an argument, a statement): `f = Int`, `x = Point`, `m = Map` and `Iter.map(xs, String)` are errors (`` `Int` is a type, not a value ``). The other names that are values are an enum variant (`Dir.North`, and a positional variant as its constructor), a zero-sized type (`Expired`), `True`, `False` and `Unit`, and a type name where a `Type<T>` witness is expected (`Context.value(c, TraceId)`).

Distinct types can implement interfaces, just like structs and enums — write an `impl Iface for Type { ... }` block:

```nomi
type Id Int

impl Display for Id {
    fn to_string(id: Id) -> String {
        Id(n) = id
        Display.to_string(n)
    }
}
```

Distinct types can also be zero-sized — no wrapped type, just a unique name:

```nomi
type Expired

impl Display for Expired {
    fn to_string(_value: Expired) -> String {
        "token expired"
    }
}

```

A zero-sized type is its own one value and is written bare: `Expired`. It has no call form, so `Expired()` is an error (`Expired is a zero-sized type and takes no arguments; write Expired`).

Zero-sized distinct types can implement interfaces and be embedded in enums, just like any other distinct type. This is the standalone equivalent of a bare enum variant — use it when the same tag needs to appear in multiple enums or carry interface implementations.

Distinct types can wrap any type, including function types:

```nomi
struct Request {
    method: String
    path: String
    body: String
}

struct Response {
    status: Int
    body: String
}

interface Server {
    fn serve(handler: self, req: Request) -> Response
}

type Handler (Request) -> Response

impl Server for Handler {
    fn serve(handler: Handler, req: Request) -> Response {
        handler(req)
    }
}

```

Usage:

```nomi
handler = Handler(fn _req -> #Response{status: 200, body: "hello"})

response = Server.serve(handler, some_request)
```

Other types can also implement `Server` — for example, a struct with middleware:

```nomi
struct LoggingHandler {
    inner: Handler
}

impl Server for LoggingHandler {
    fn serve(logging: LoggingHandler, req: Request) -> Response {
        io.print("${req.method} ${req.path}")
        Server.serve(logging.inner, req)
    }
}
```

#### Distinct Types Over Tuples and Maps

Distinct types whose underlying type has a shape literal (tuple, list, vector, set, map, or struct body) support two construction forms: the **named literal** and the **call form** (parens around the inner value). Both are equivalent; pick whichever reads better.

A named literal writes the type's name right after its shape's symbol, `#` for a tuple, vector or struct and `%` for a map or set: `#Pair(1, "x")`, `#Path[1, 2]`, `%Kvs{"a" => 1}`, `%Tags["a"]`, `#User{name}`. A list has no symbol, so its named literal is the name and the brackets, `Ids[1, 2]`.

A named literal always builds the type it names, never the underlying shape, wherever it stands: `Ids[1, 2]` is an `Ids` even where a `List<Int>` is expected (a type mismatch there), and a name that names no type is an error. The same holds for a variant whose payload has a shape literal (`Json.Arr[...]`, `%.Obj{"k" => v}`, `#.Items[1, 2]`).

The std collections have only the unnamed literals, `#[1, 2]`, `%[1, 2]` and `%{"a" => 1}`. These are literal syntax, not calls, since `Vector`, `Set` and `Map` are reserved names.

The shape comes from the symbol and the token after the name, so nothing depends on what the name is: `#User{}` is always a struct, built from its field defaults, and `%Kvs{}` and `%Json.Obj{}` are always the empty map of that type. A name followed by `{` or `[` with no symbol before it never starts a map or a struct: `Kvs{"a" => 1}` and `Point{x: 1}` are parse errors at the `{`, and `Vector[1]` is a list literal naming a type that is not a list type.

A spread has no named form: `%Kvs{..base, "a" => 1}` is `map spread \`..\` has no named form; write \`%{..base, key => value}\``, and so for the other shapes (`#{..base, field: value}`, `#[..base, item]`, `%[..base, item]`).

| Distinct over | Named literal | Call-form |
|---|---|---|
| `type Id Int` | (no parallel — primitive has no shape literal) | `Id(42)` |
| `type Pair #(Int, String)` | `#Pair(1, "x")` | `Pair(#(1, "x"))` |
| `type Ids List<Int>` | `Ids[1, 2]` | `Ids(some_list_value)` |
| `type Path Vector<Int>` | `#Path[1, 2]` | `Path(some_vector_value)` |
| `type Tags Set<String>` | `%Tags["a", "b"]` | `Tags(some_set_value)` |
| `type Kvs Map<String, Int>` | `%Kvs{"a" => 1, "b" => 2}` | `Kvs(some_map_value)` |
| `struct User` (fields `name: String`, `age: Int`) | `#User{name: "Alice", age: 30}` | `User(#{name: "Alice", age: 30})` |
| `type Expired` (zero-sized) | `Expired` (no parens) | `Expired` (no parens) |

Tuple-distinct types require **arity ≥ 2** — `type Wrap (Int)` is treated as `type Wrap Int` (wrapping a single non-tuple type), since 1-tuples don't exist in Nomi.

```nomi
type Pair #(Int, String)
type Triple #(Int, Int, Int)
type Kvs Map<String, Int>

p1 = #Pair(1, "hello") // named literal — the elements

p2 = Pair(#(2, "world")) // call-form — explicit inner tuple

t = #Triple(1, 2, 3) // arity 3

kv1 = %Kvs{"a" => 1, "b" => 2} // named literal — inline map literal

kv2 = Kvs(some_existing_map) // call-form — wrap an existing value
```

Construction errors at the call site:

```nomi
Pair(1) // error: Pair wraps #(Int, String), got Int

Pair(1, "x") // error: Pair takes one argument, its tuple #(Int, String); got 2

#Pair("x", 1) // error: element 1 of Pair: expected Int, got String
```

Patterns mirror construction — see §10 "Distinct Type Destructuring" for `case` syntax.

#### Opaque distinct types

A distinct type can be declared `pub opaque type <name>`, which exposes the *type name* while keeping its *construction surface* (constructor, destructuring, field access, and an update patch naming a field) private. Outside callers can refer to the type, pass values around, and call interface functions, but they cannot inspect or build values directly — they go through the owning file's public smart constructors and accessors.

```nomi
// positive.nomi
pub opaque type PositiveInt Int

pub fn positive(n: Int) -> Maybe<PositiveInt> {
    if n > 0 { Some(PositiveInt(n)) } else { None }
}

pub fn to_int(PositiveInt(n)) -> Int {
    n
}
```

Inside `positive.nomi`, every form of the construction surface works — that's how `positive` and `to_int` do their job. From any other file, the boundary blocks four operations:

| Outside the owning file | Status |
|---|---|
| Use in signatures, return types, generic args, field types | **Allowed** — `fn process(p: PositiveInt) -> PositiveInt`, `List<PositiveInt>`, etc. |
| `PositiveInt(5)` (constructor) | **Rejected** — go through an exported constructor |
| `PositiveInt(n) = p`, `case p { PositiveInt(n) -> ... }` (destructuring) | **Rejected** — go through an exported accessor |
| `u.name` (field access on an opaque struct) | **Rejected** — go through an exported accessor |
| `Struct.update(u, #{name: "x"})` (a patch naming an opaque struct's field) | **Rejected** — go through an exported constructor |

`==` and `!=` on opaque values still work: structural equality compares the values without exposing their representation to user code. Calling interface functions (`Display.to_string(p)`) works whether the impl lives in the owning module or another module. Dispatch is on the type, and the impl body decides what to show.

**Opacity restricts operations, never conformance.** An opaque type satisfies every interface a transparent one would (`Struct`, `Debug`, `Display`, `Equatable`), at bounds and existentials too: `fn dump(s: Struct)` accepts an opaque struct. Only the operations in the table above are closed, and only from outside the defining file. Two consequences follow:

- **The universal interfaces stay universal.** `Struct` is satisfied by every struct value (§4), `Distinct<T>` by every distinct type over `T`, and `Debug` by every type, with no exception for opacity. What an opaque type implemented outside its file does not get is an interface default that takes `self` apart or builds one (`self(p)`, `self(x)`, §12); that impl writes the function. Withdrawing `Struct` conformance from an opaque struct would be the other way to close the `Struct.update` hole, but it would also withdraw the bound and the existential, which name no field and expose nothing.
- **The automatic `Debug` is the model.** An opaque type with no explicit `Debug` renders as a name-only `"<opaque T>"` rather than structurally. Conformance is untouched; the behaviour changes because the structural rendering would leak the representation. `Struct.update` follows the same reasoning. They differ in one way: `Debug`'s rendering is the same inside and outside the defining file, while every operation in the table is allowed inside the defining file and rejected outside.

**Allowed forms.** `opaque` can wrap any distinct type with a representation:

- **Primitive-distinct:** `pub opaque type PositiveInt Int`
- **Struct:** `pub opaque struct Date { ... }` (with `year: Int` etc. in the body) — the field set IS the representation, equivalent to wrapping an unnamed inner struct.
- **Enum:** `pub opaque enum Status { ... }` (with variant lines in the body) — the variant set IS the representation, equivalent to wrapping an unnamed sum type.

The `opaque` qualifier sits between `pub` and the type-introducing keyword (`struct`, `enum`, or `type`), and applies only to the type declaration it precedes — `pub opaque type A Int` is opaque, while a separate `pub type B Int` is a normal distinct type.

**Rejected applications** (compile error at the declaration site): functions, type aliases, interfaces, `once` bindings, zero-sized distinct types (no representation to hide), foreign types (opacity is the *defining* file's choice), and built-in types.

Because outside callers can't reach the representation, an opaque distinct type's wrapped type may be private — see §14 *Visibility Consistency*'s relaxation. This enables the "public handle, private internals" idiom (OCaml signatures, Haskell newtype with private constructor):

```nomi
// private — no `pub` modifier
struct InternalUserData {
    id: Int
    label: String
}

pub opaque type UserHandle InternalUserData // public type, private internals

pub fn create(id: Int, label: String) -> UserHandle {
    UserHandle(#InternalUserData{id, label})
}

pub fn label(h: UserHandle) -> String {
    case h {
        UserHandle(d) -> d.label
    }
}
```

**Inline struct body — preferred when the wrapped representation has no other use.** The field set IS the representation; no separately-named inner struct is needed. From outside the defining file, the type is opaque exactly as in the wrapper form: callers cannot construct values directly with `#Date{...}`, cannot destructure with `case`, and cannot read fields with `d.year`. Inside the defining file, fields are reached directly without a `case` step.

```nomi
// Inline struct body — equivalent to defining an unnamed inner struct
// and wrapping it. The Date opaque type's representation is hidden from
// outside callers (no field access, no destructuring) but year/month/day
// can be reached via exported accessors.
pub opaque struct Date {
    year: Int
    month: Int
    day: Int
}

pub fn year(d: Date) -> Int {
    d.year
}

pub fn month(d: Date) -> Int {
    d.month
}

pub fn day(d: Date) -> Int {
    d.day
}
```

**Inline enum body — opacity is strict, and the API surface is heavier.** Outside the defining file, the variants are unreachable for construction, pattern matching, *and* payload access — callers get pass-around, equality, and interface functions only. The owning file therefore typically exports a smart constructor per variant, a predicate per variant, and a `Maybe<T>`-returning accessor for any payload-carrying variant, because outside callers can't `case` on the value themselves.

```nomi
pub opaque enum Status {
    Active
    Inactive String
}

pub fn active() -> Status {
    Status.Active
}

pub fn inactive(reason: String) -> Status {
    Status.Inactive(reason)
}

pub fn is_active(s: Status) -> Bool {
    case s {
        .Active -> True
        _ -> False
    }
}

pub fn inactive_reason(s: Status) -> Maybe<String> {
    case s {
        .Inactive(r) -> Some(r)
        _ -> None
    }
}
```

Reach for opaque enum when hiding the variant set is the goal — API stability across variant churn, invariant-enforced state-machine transitions, or representation flexibility (enum today, struct tomorrow). Most enums should stay plain `pub`: `Result<T, E>`, `Maybe<T>`, `ParseError`, `Bool` work *because* exhaustive pattern matching is the whole point. This is the ML-family idiom (Haskell module exports, OCaml signatures); systems languages without it push you to the struct-with-private-state workaround instead.

The compelling pay-off: opaque types let invariants live in the type system. `Int.divide(x: Int, y: NonZeroInt) -> Int` is **total** — the type rules out `y == 0` at the call site, so the function doesn't need a `Maybe` return. The fallibility moves to the validation step (`Int.to_non_zero(y) -> Maybe<NonZeroInt>`), which is exactly where it belongs.

### Type Aliases

A `typealias` creates a transparent synonym for an existing type. The alias and the original type are fully interchangeable — no wrapping or unwrapping needed:

```nomi
typealias UserResults Map<String, List<Result<User, Error>>>

results = %{"alice" => [Ok(user)]}

Map.keys(results) // works — UserResults IS Map<String, ...>
```

An alias may name any type the file sees, including an alias declared below it. An alias whose target names the alias itself, directly or through other aliases, is an error at each alias on the cycle (`typealias 'X' refers to itself (X → Y → X)`), since the target would be infinite; a recursive type is a struct or an enum.

An alias takes no type parameters: `typealias Lookup<V> Map<String, V>` is a parse error. An alias shortens a long anonymous shape (an anonymous struct, a function type, a long tuple); a shape that deserves a name of its own is a struct or a `type`.

An alias is a spelling of its target in type positions, not a declaration functions hang off. `impl P`, `impl Display for P` and `derive Debug for P`, where `P` is a typealias, are errors that name the target (`` `P` is a typealias for `Pt`; write `impl Pt` ``), and so is a type-qualified call through one, `P.get(p)` or `shapes.P.get(p)` (`` ...; call `Pt.get` ``).

Use `typealias` for readability shortcuts. Use `type` when you want a new, incompatible type with its own identity:

| | `type Id Int` | `typealias Name String` |
|---|---|---|
| New type? | Yes — `Id` ≠ `Int` | No — `Name` = `String` |
| Conversion | Explicit: `Id(42)`, `Id(n) = id` | None needed |
| Can implement interfaces? | Yes | No: an `impl` through an alias is an error; implement the target |
| Use case | Type safety, domain modeling | Abbreviating complex types |

### Generics

Angle bracket syntax. Type parameters are inferred at call sites.

Generic types:

```nomi
struct Pair<A, B> {
    first: A
    second: B
}

p = #Pair{first: 1, second: "hello"}
```

Generic functions:

```nomi
fn first<A>(list: List<A>) -> Maybe<A> {
    List.head(list)
}
```

A function's type parameters are solved at each call from its arguments and
the type its result is expected to have, so each one must appear in a
parameter's type, in the return type, or in a `where` bound on a type
parameter that does (`fn any<I, T>(items: I) -> Bool where I: Iter<T>`). One
that appears nowhere else is a compile error at its declaration: in
`fn f<U>(x: Int) -> Int`, ``type parameter `U` is not used in the signature of
`f`, so no call can determine it``. A `where` bound alone does not count.

A function in an inherent `impl Span<T>` block may use the block's `T`
directly (`fn is_longer(span: Span<T>, other: Span<T>) -> Bool`) or declare its
own, which shadows the block's (`fn first<T>(span: Span<T>) -> T`). Either way
the rule above applies to the parameters the function declares.

The block's `T` is optional. A function whose signature does not name it
(`fn seven() -> Int`, `fn twice<U>(x: U) -> #(U, U)`) does not depend on it, and
a call to it names no instance (`Span.seven()`), as std's `Iter.from(3)`
names no `Iter`. Its body may not name the block's `T` either: in a type
annotation, a turbofish, a lambda parameter or a `T.member` qualifier it is
the error
`` `T` is `Span`'s type parameter, and `seven`'s signature does not determine it ``
at that use. The same holds for an inherent block on an interface
(`impl Iter<T> { ... }`).

Generic type usage:

```nomi
List<String>
Maybe<Int>
Result<User, String>
```

Each generic function is specialized to each set of type arguments it is
called with. A generic function that reaches itself, directly or through
other generic functions, at a type built from its own type parameter
(polymorphic recursion) would need infinitely many copies, so it is a
compile error at the call that grows the type:

```nomi
fn grow<T>(x: T, n: Int) -> Int {
    if n == 0 {
        0
    } else {
        grow(#Box{inner: x}, n - 1)
    } // T = Box<T>: an error
}
```

Recursion at the same type parameters, at a concrete type, or with the
parameters permuted is finite and allowed. Rust, C++ and Go reject the same
shape (Go reports an "instantiation cycle").

The functions over `String`, `Bytes`, `List` and `Map` are in the standard library reference: [std/strings](/reference/strings/), [std/regex](/reference/regex/), [std/bytes](/reference/bytes/), [std/lists](/reference/lists/) and [std/maps](/reference/maps/).

## 5. Type relations

### Locally-determined bindings and turbofish

Type inference and the requirement to annotate are **decoupled**. The checker propagates types as far as it can — a value with an unsolved type parameter unifies against a concrete parameter at a call site, generic returns flow through arguments, and so on; inference is a capability to maximize. *Separately*, a binding must be **locally determined**: its type must be readable from its own line, without scanning forward to how the binding is later used.

A binding is rejected when its type is *wholly unresolved* — it carries no concrete information because its only type parameters are unsolved with nothing on the line to pin them:

```nomi
m = %{} // ✗ Map<?, ?> — not locally determined

ch = Channel.buffered(4) // ✗ Channel<?>

xs = [] // ✗ List<?>

x = None // ✗ Maybe<?>
```

Supply the type with an **LHS annotation** or an **RHS turbofish** — explicit type arguments on a call, `f<T>(...)`, which mirror the callee's signature `<...>`:

```nomi
m: Map<String, Int> = %{} // LHS annotation

ch = Channel.buffered<Int>(4) // RHS turbofish on a type-qualified callee

xs: List<Int> = []

f1 = Static<Int>("hi") // RHS turbofish on a bare variant constructor

f2 = Some<Int>(42) // works on any callable name, snake_case or PascalCase
```

A binding whose type carries *any* concrete information is locally readable and needs no annotation — including the common variant constructions where only a secondary, value-less type parameter is open:

```nomi
x = Ok(42) // ✓ Result<Int, ?> — the success type is known

n = Some(Ok(42)) // ✓ Maybe<Result<Int, ?>>

xs = [1, 2, 3] // ✓ List<Int>
```

The enclosing function's return type is an expected type only for the function's result: its tail, a `return`, and the arms of a `case` or `if` in tail position. In `fn g(s: String) -> Result<Unit, String>`, the binding `r = case s { "a" -> f(); _ -> Err("bad") }` types `Err("bad")` as `Result<?, String>`, which unifies with `f()`'s `Result<Int, String>`; the function's `Result<Unit, String>` plays no part.

A block's expected type is likewise an expected type only for its tail. A binding before the tail is checked with nothing expected, so in `once o: Shape = { b = .Circle(2.0); b }` the `.Circle` names no enum, as `b = .Circle(2.0)` names none in a function body; annotate the binding (`b: Shape = .Circle(2.0)`) or end the block with the variant.

This is deliberately stricter than full inference: a binding's type is *not* rescued by a later use, even though the checker could solve it from that use. The local-readability requirement is a policy, independent of how far inference reaches. Turbofish itself is an ordinary call form — usable anywhere a call is, required only where a binding would otherwise be wholly unresolved. Each type argument is a type annotation, so a name that is no type is the same `unknown type "Nope"` error at the name (`ident<Nope>(1)`).

A name a pattern binds (in a `case` arm, an `if Pattern = value`, a destructure, or a binding with `else`) is held to a narrower rule, checked once the whole file is: its type must not be wholly unknown. `Maybe.to_result(None, "none")` is `Result<?, String>`, so `Ok(z)` would bind `z` to a type nothing fixes, and that is an error at `z` unless the binding's `else` fallback or a later use of `z` fixes it. A name whose type only contains an unknown part, such as `a` in `#(a, b) = #(None, 1)`, is accepted.

```nomi
Ok(z) = Maybe.to_result(None, "none") else { return } // ✗ the type of 'z' is not determined

Some(n) = None else { 0 } // ✓ the fallback makes n an Int
```

### Determined type arguments

A generic function runs at the type arguments of each call (§12), so a call must determine every type argument its function makes values of, wherever the call appears: an argument, a `dbg`, an `assert`, a pipe stage. A function makes values of a type parameter in two cases:

- Its signature mentions the parameter inside a function type, or two levels inside a parameter type when its result holds that parameter in a collection. `Result.collect` takes `Iter<Result<T, E>>` and returns `Result<List<T>, E>`, so it makes Ts.
- The parameter's bound declares a function that takes no value of the type. `Iter.sum` is bounded by `Summable`, whose `empty_sum()` makes a T from nothing, so `Iter.sum([])` makes a T with no element in hand. A bound whose every function takes a value of the type, such as `Comparable`, is called only on the elements, so `Iter.max([])` makes none.

A type argument nothing in the enclosing declaration fixes, by the end of it, is a compile error at the argument that carries it:

```nomi
dbg Result.collect([]) // ✗ the element type of `[]` is not determined

dbg Maybe.values([None]) // ✗ the type argument T of `Maybe.values` is not determined

dbg Iter.map([], fn x -> x) // ✗ the element type of `[]` is not determined: x has it

dbg Iter.sum([]) // ✗ the element type of `[]` is not determined: `empty_sum()` makes a T
```

An unsolved type argument that no value has is not an error: the element of an empty collection (`dbg []`, `Iter.to_list([])`, `List.head([])`, `dbg #[]`, and `Iter.sum([[]])`, whose T is a `List` and whose sum is `[]`) or the variant a value is not (`Ok(1)`, `Result.collect([Ok(1)])`, whose E only passes an error through). Fix the error as a binding: annotate the empty value (`xs: List<Result<Int, String>> = []`) or give the call its type arguments (`Result.collect<Int, String>([])`).

### Type Annotations

Type annotations use `(Args) -> Return` for function types — `fn` defines functions, `(Args) -> Return` is the type:

```nomi
fn handler(db: database.Db) -> (Request) -> Response
```

**A function value fits a function type when it accepts every argument and its result fits.** A function of type `(P1) -> R1` may stand where `(P2) -> R2` is expected when each `P2` fits its `P1` (parameters are contravariant) and `R1` fits `R2` (results are covariant). Inside a function type, one type fits another when:

- they are the same;
- a concrete type meets an interface it implements (a `List<Int>` where an `Iter<Int>` is expected, an `Int` where a `Display` is);
- a type meets an enum that `embeds` it;
- both are function types that fit by this rule.

Type arguments are compared exactly, `Iter`'s element aside: a `List<(Display) -> String>` is not a `List<(Float) -> String>`. An `Iter` only hands its elements out, so its element fits by this rule too: `Iter.flatten`, an `(Iter<Iter<U>>) -> List<U>`, stands where a `(List<List<String>>) -> List<String>` is expected, as `Iter.flatten(lists)` takes the lists. The rule holds at every position a function value flows into: an argument, an annotated binding, a list element, a field, a result and a generic parameter.

```nomi
fn shown(x: Display) -> String {
    Display.to_string(x)
}

fn count(xs: Iter<Int>) -> Int {
    Iter.count(xs)
}

fn pair(n: Int) -> List<Int> {
    [n, n]
}

fn examples() {
    f: (Int) -> String = shown // Int fits Display
    g: (List<Int>) -> Int = count // List<Int> fits Iter<Int>
    h: (Int) -> Iter<Int> = pair // the result List<Int> fits Iter<Int>
}
```

The reverse is a compile error, since the function would receive a value it does not accept: `fn float_str(f: Float) -> String` is not a `(Display) -> String`, and `fn total(xs: List<Int>) -> Int` is not an `(Iter<Int>) -> Int`. Where nothing says which way a value flows, two function types must be the same: the branches of an `if` or `case`, the elements of an unannotated list, and two arguments for one type parameter (`pick(c, shown, float_str)` with `fn pick<T>(c: Bool, a: T, b: T) -> T`). Pass a lambda of the one type instead (`pick(c, float_str, fn x -> shown(x))`).

Required on function signatures, inferred within function bodies:

```nomi
fn add(x: Int, y: Int) -> Int {
    result = x + y // type inferred as Int
    result
}

names = ["Alice", "Bob"] // inferred as List<String>

ages = %{"Alice" => 30} // inferred as Map<String, Int>
```

Annotations are also accepted, optionally, on bindings (`name: Type = value`, see §6 *Bindings*), struct fields, function parameters and lambda parameters. On a binding the annotation drives bidirectional inference into the right-hand side and is a checked assertion against the inferred type. Destructuring patterns do not accept annotations.

A lambda parameter with no annotation and no default takes its type from the function type its position expects: a parameter's declared type at a call, a function-typed binding annotation, a declared return type.

Where no function type is expected, the parameter is the error "cannot infer type for parameter x", and a later use of the lambda does not type it. That covers a lambda bound to a name with no annotation (`f = fn x -> x`), a tuple or list element, and the argument of a generic constructor with no expected type (`h = Some(fn x -> x)`, `h = #Box{v: fn x -> x}`), whose type parameter the lambda would itself have to fix. Annotate the parameter (`Some(fn x: Int -> x)`) or the binding (`h: Maybe<(Int) -> Int> = Some(fn x -> x)`).

### No Implicit Conversion

Int and Float are distinct types. No implicit conversion between them — use the explicit conversion functions in `std/int` / `std/float`:

```nomi
x = 5

y = 3.14

z = x + y // error: cannot add Int and Float

z = Int.to_float(x) + y // fine — total: the nearest Float

w = Float.to_int(y) // Maybe<Int> — truncates toward zero;
// None on NaN or ±Infinity
```

`Float.to_int` returns `Maybe<Int>` because some Float values have no Int (`NaN`, `±Infinity`); every finite Float has one, exactly, at any magnitude. For other rounding rules, compose with `Float.round` (half-to-even), `Float.floor`, or `Float.ceil` first — each returns a `Float`, leaving the conversion as a single concern.

### Equality and Ordering Semantics

Structural equality everywhere. `==` compares values deeply, not references.

```nomi
// structs — all fields compared
#User{name: "Alice", age: 30} == #User{name: "Alice", age: 30} // True

// enums — variant + carried data
#Shape.Circle{radius: 5.0} == #Shape.Circle{radius: 5.0} // True

#Shape.Circle{radius: 5.0} == #Shape.Rectangle{width: 5.0, height: 5.0} // False

// collections — deep equality
[1, 2, 3] == [1, 2, 3] // True

%{"a" => 1} == %{"a" => 1} // True

// tuples
#(1, "hello") == #(1, "hello") // True
```

**NaN equality is reflexive.** IEEE 754 says `NaN != NaN`, but Nomi's `==` is reflexive on `Float` so that pattern matching, `Maybe`/`Result` equality, and structural equality on containers all agree: `nan == nan` is `True`, and `Some(nan) == Some(nan)` is `True`. This deviates from IEEE 754 in `==` only; the Float64 representation and arithmetic are unchanged. To test for NaN, use `Float.is_nan(x)`.

`==` on `Float` compares every bit, so a computed result rarely equals a written one exactly (`Float.pow(8.0, 4.0 / 3.0)` is `15.999999999999998`); `Float.equal_within(a, b, tolerance)` compares within an absolute tolerance the caller picks, is `False` when either operand is NaN, and traps on a negative or NaN tolerance.

**Functions and Iters cannot be compared.** Using `==` or `!=` on a function or an `Iter<T>` is a compiler error: a function's only identity is its closure, and an `Iter` is a function over its source, so comparing two would either compare closures or run both sources.

A value that holds one (a struct field, a tuple or record part, a list element, a `Maybe`/`Result` or enum payload) is also incomparable, and `==` on it is a compiler error naming the part (`` `==` cannot compare `Feed`: it holds `Iter<Int>`, and an Iter has no equality ``). A struct or enum with its own `impl Equatable` compares through that impl, so write one to compare such a type by its other fields; to compare an Iter's elements, materialize it with `Iter.to_list` first.

A `Set` finds its elements and a `Map` its keys by equality, so such a value cannot be either: building a `Set` or `Map` over one (`%[it]`, `%{f => 1}`) is a compiler error at the expression that builds it (`` `Iter<Int>` cannot be a Set element: an Iter has no equality or hashing ``).

**Handles to running state cannot be compared.** std's `Task<T>`, `Sender<T>`, `Receiver<T>`, `Context` and `Supervisor` each refer to something the runtime is running: a task, one half of a channel, a cancellation scope, a supervisor's workload. None has a value to compare, so `==` or `!=` on one, or on a value that holds one, is a compiler error under the same rule as a function (`` `==` cannot compare `Sender<Int>`: a handle to running state has no equality ``), and none can be a `Map` key or a `Set` element.

```nomi
// compiler error: functions cannot be compared
f = fn x -> x + 1

f == f

// compiler error: Handler contains function field on_success
struct Handler {
    on_success: (String) -> Unit
}

a = #Handler{on_success: fn s -> io.print(s)}

a == a
```

#### Custom equality via `impl Equatable`

`==` on a type *without* an `impl Equatable` block uses the structural fallback above — no declaration needed. A hand-written `impl Equatable` block **overrides** the structural default: `==` / `!=` on a struct type with a registered `Equatable.equal` route through that impl. That's how `std/calendar`'s `OffsetDateTime` / `DateTime` get instant-only equality (same moment in two zones is `==`; the zone is display metadata, not identity — see [std/calendar](/reference/calendar/#equality-and-ordering)). Primitives keep the direct-comparison path and never dispatch.

The override holds wherever the value sits. `==` on a container, a tuple, or a struct or enum whose own `Equatable` is derived or absent compares each nested value of such a type through its impl (as a derived impl's field-by-field `==` does; Rust's derived `PartialEq` is the same rule), and a `Map` key or `Set` element matches the same way (see `Map<K, V>` in the collections list for how the bucket is chosen). So `[a] == [b]`, `Some(a) == Some(b)`, `%[a, b]` and `Map.get(%{a => 1}, b)` all agree with `a == b`.

#### Ordering requires a declared `Comparable`

Equality and ordering are deliberately asymmetric:

- **Equality has exactly one canonical structural meaning** — same shape, equal parts, invariant under field reordering — so falling back structurally is almost always what the user meant, and an `impl Equatable` exists to *override* it.
- **Ordering has no canonical structural meaning.** Which field orders first is an arbitrary choice, it is *not* invariant under reordering fields (a pure-refactor hazard if implicit), and a wrong implicit order fails silently — a sort mis-sorts rather than erroring. Nomi is fail-loud, so ordering must be declared.

Concretely: `<` `>` `<=` `>=` on a concrete type with no `Comparable` impl is a **compile-time missing-impl error**:

```nomi
struct Point {
    x: Int
    y: Int
}

#Point{x: 1, y: 2} < #Point{x: 3, y: 4}
// error: no impl of `Comparable` for `Point` (required via ordering operator `<`)
// help: add `derive Comparable` to `Point` or write an `impl Comparable for Point` block
```

Add `derive Comparable` (field-by-field lexicographic, §12 *`derive` — Compile-time impl synthesis*) or a hand-written `Comparable.compare` function and the operators work, routed through `Comparable.compare`. The stdlib declares `Comparable` for the naturally ordered types: `Int`, `Float`, `Decimal`, `String`, `Bool`, `List` (lexicographic), `Duration`, and the `std/calendar` ladder. `Map` is not `Comparable` (it has no natural total order), and opaque `Instant` offers `Instant.is_before` instead.

A **tuple** is `Comparable` when its elements are, lexicographically (§12): its order is its positions, which a reader sees at every use, so it has none of a struct's field-order hazard.

An **anonymous struct** (`#{x: 1} < #{x: 2}`) is a compile-time error here, with no fix: there is no declaration to attach an impl (or `derive Comparable`) to, so the diagnostic reads `no impl of `Comparable` for `#{x: Int}` … anonymous struct types cannot implement `Comparable` rather than suggesting one. Equality is unaffected: `#{x: 1} == #{x: 1}` works structurally. This is Python's line (positional containers compare, records don't), and the opt-in posture matches Rust/Haskell; OCaml/Erlang-style universal compare is a known footgun Nomi declines.

### NaN and the three comparison behaviours

`Float` compares three different ways, and they do not all agree. Two of the
three are forced, so this is a documented consequence rather than a wart to file:

| | Behaviour | On NaN |
|---|---|---|
| `==` / `!=`, `Equatable.equal` | **reflexive** | `nan == nan` is `True` |
| `Comparable.compare` | **a total order**, NaN at the top | `compare(nan, nan)` is `Equal` |
| `<` `<=` `>` `>=` | **IEEE** | `nan <= nan` is `False` |

**Why `==` is reflexive rather than IEEE:** `Hashable` requires that equal values
hash equally, and Nomi's `Map` keys on structural equality — so an IEEE `==`
would make a `NaN` key unretrievable after insertion. `impl Hashable for Float`
normalizes NaN and signed zero for exactly this reason. **Why `compare` agrees
with `==`:** so that `Iter.sort` is deterministic and collects NaNs at one end
rather than depending on comparison order.

**The residual:** `a == b` does not imply `a <= b` when both are NaN. This is
unobservable except on NaN, and it is the price of the hashing law.

Java carries the same three behaviours for the same reason across three
spellings — `==` (IEEE), `Double.equals` (reflexive, so `HashMap` works), and
`Double.compare` (total). Nomi has two spellings, and its `==` is Java's
`.equals()`. Sorting or keying on `Float` therefore behaves predictably; only
the ordering *operators* retain IEEE's non-reflexivity.

## 6. Declarations and scope

### Bindings

```nomi
// Container level — once bindings (set on first access, then immutable)
pub once max_retries = 3 // public — `pub` modifier
once default_port = 8080 // private — no `pub` modifier
once route_table: Map<String, Handler> = build_route_table() // type annotation optional

// Inside function bodies — immutable bindings (snake_case enforced)
x = 5

name = "hello"
```

- All bindings are immutable. No mutation concept.
- All data operations return new values.
- `once name [: T] = expression` is the only "set once, never changes" declaration at file or type-owner level. The right-hand side is evaluated lazily on first access and cached forever; the type annotation is optional and inferred from the value when omitted (see "`once` Bindings" below). Visibility is determined by the optional `pub` modifier (see §14 *Visibility*) — `pub` makes the binding public; without `pub` it is private to the file or owner.
- No other runtime bindings at file level: only `once`, functions, types, and other declarations. A binding (`x = 3`), an expression (`io.print("hi")`) or another statement (`assert`, `defer`, `return`) written at file level is a compile error; code runs inside a function.
- Function bodies use ordinary `pattern = value` bindings for the supported binding-pattern subset; a pattern that can fail takes an `else` (§10, *Bindings with `else`*). In a binding position, `=` is a match/bind separator, not assignment: the right-hand side is evaluated, matched against the left-hand pattern, and any names introduced by that pattern are bound immutably.
- Every ordinary local binding and every ordinary parameter in a function, lambda, or method body must be read. To intentionally ignore a value, bind it with a discard name: `_` or `_name`.
- Discard names use a single leading underscore; double-underscore names are reserved for runtime/compiler internals and remain ordinary bindings. Discard names are binding-position patterns, not readable variables; `_name` is only a human-readable label for the ignored value.
- The rule covers every name a pattern binds: a destructured parameter's names are parameters (`fn #(word, count) -> count` reports `parameter 'word' is never read`), and the names a `case` arm, an `else` arm, an `if` condition or a test's setup binding introduces are local bindings. A struct pattern matches partially, so a field it does not need is left out (`#.Suspended{reason}`).
- Parameter use is checked in every body, including `boot` and interface default methods. Bodyless interface and host declarations have no body to check. Use `_` or `_name` for intentionally unused parameters; a discard parameter does not introduce a readable binding. An interface implementation that must retain a named parameter can explicitly discard it in its body with `_ = name`.

### Shadowing and redeclaration

Nomi rejects redeclaration aggressively, but allows ordinary bindings to shadow prior bindings, parameters, and file-level decls (Gleam/Rust-style):

- **Same-scope duplicates are an error for declaration kinds other than ordinary bindings.** Two declarations of the same name in the same scope — `once x = 1; once x = 2`, `fn foo() {}; fn foo() {}`, duplicate types, duplicate parameters within one signature, duplicate names within one pattern — are rejected. There is no last-wins fallback. Top-level local definitions that share a name with an imported name are also rejected — alias the import (`import std/maps.{self, Map} as StdMap`) to keep both. See §14 (Explicit item imports) for the full rule.
- **An ordinary `name = value` binding may shadow a prior same-scope binding or parameter** (Gleam/Rust-style). The newest binding wins for subsequent references, and a shadow may change the type. A closure created before the shadow keeps the value it captured (§7 *Closures*). This is the value-threading idiom:
  ```nomi
  fn normalize(name: String) -> String {
      name = String.trim(name) // shadow the parameter
      name = String.lowercase(name) // shadow the local
      name
  }
  ```
  Duplicate `once`, `fn`, `type`, `interface`, `typealias`, duplicate parameters within one signature, and duplicate names within one pattern remain same-scope errors.
- **Ordinary `name = ...` bindings may shadow file-level decls.** This is the standard immutable-rebind pattern; it is allowed and idiomatic:
  ```nomi
    once max_retries = 3

    fn main() {
        max_retries = 5 // fine — local binding shadows the file-level once binding inside main
        ...
    }
  ```
- **Block-nested ordinary bindings may shadow each other across nested scopes** (function bodies, lambda bodies, `case` arms).

Inside an implementation or interface default, a bare call first uses its
lexically resolved binding, including a local callable parameter or an ordinary
file function. Same-owner method lookup supplies a callee only when no such
binding resolves the name. This precedence also applies to pipeline calls.

A binding may carry an optional inline type annotation: `name: Type = value`. The annotation drives bidirectional inference into the value (so `m: Map<String, Int> = %{}` gives the empty map literal its key and value types) and is also a checked assertion — a value whose inferred type cannot unify with the annotation is a compile error. A function-typed annotation also drives each lambda parameter's type, so `f: (Int) -> Int = fn x -> x + 1` is accepted without per-param annotations on the lambda. Annotations are not yet supported on destructuring patterns (`#(a, b) = pair`).

```nomi
m: Map<String, Int> = %{} // types the empty literal

count: Int = parse_int("42")? // assertion: Int or compile error

f: (Int) -> Int = fn x -> x + 1 // annotation drives lambda param types
```

### `once` Bindings

`once name [: T] = expression` declares a value that is computed lazily and cached forever. It appears at file scope or in an inherent `impl` block. The right-hand side evaluates the first time the binding is accessed; the result is stored and reused on every subsequent access. Use sites read like ordinary values — `config.value`, `Money.zero_usd`, not `config.value()` or `Money.zero_usd()`. `once` is the language's only "set once, never changes" declaration; trivial constants and lazily-computed values share the same syntax.

```nomi
pub once max_retries = 3 // trivial constant — type inferred
once compiled_email_regex = Regex.compile("^[^@]+@[^@]+$")
once route_table: Map<String, Handler> = build_route_table()
once schema = parse_schema(schema_source_string)

pub struct Money {
    cents: Int
}

impl Money {
    pub once zero_usd = #Money{cents: 0}
}
```

Rules:

- **Type annotation is optional.** Inferred from the value when omitted; required in cases where the value's type is genuinely ambiguous (rare in practice). An inferred type holds at every read, in any file and above the declaration. Unannotated bindings whose values read each other have no type to infer, and each is rejected at its declaration with the cycle (`once 'a' has no type annotation and its value depends on its own type (a → b → a)`); annotating one of them settles the others.
- **Container-level only.** `once` cannot appear inside a function body or an interface `impl Iface for Type` block; the parser points at a file-scope or inherent-impl declaration instead. Block-scoped lazy bindings would be a separate design.
- **File scope or an inherent `impl Type` block.** `once` bindings live beside types and functions, or as items of an inherent impl block (`impl Money { pub once zero_usd = ... }`) — not inside the type declaration itself.
- **No purity enforcement.** The RHS may be any expression valid at file scope. A `once` binding is lazy memoization, no more — like any other function call, the RHS can do whatever the function call could do. The only guarantee is "evaluated at most once." Any side effects in the RHS happen exactly once, on first access.
- **No early exits.** An initializer is not a function body, so it has nothing for a `?`, `return`, `break`, `continue` or an assertion to exit. One written directly in the initializer is a compile error at the `?` or the keyword (`once port = parse(text)?` is `` `?` cannot be used in the initializer of `once port`: a `once` has no function to return from ``); bind the `Result` or `Maybe` and handle it where it is read, or compute the value inside a function. A lambda, a nested `fn` or a `concurrent` block inside the initializer is a boundary of its own, and an exit there leaves it as it does anywhere else.
- **Cycles are rejected at evaluation time.** If `once a` transitively reads itself while forcing, the runtime reports a cyclic-binding error rather than stack-overflowing.
- **Exportable like other container members.** `once` bindings can carry the `pub` modifier (see §14 *Visibility*).
- **A function value has no defaults.** A `once` that holds a lambda or a partial capture is a value, not a declaration: a call through it passes every argument, as a call through a parameter does (§7, *Default Arguments*).

### A name declared twice

Each name in a declaration is declared once: a struct field, a struct-shaped variant's field, an enum variant, an interface function, or a function's or lambda's parameter declared twice is a compile error at the second (``field 'x' is declared twice in struct `Point` ``, with a note at the first), as a repeated field in an anonymous record type is. Two fields on one line of a struct body, or two functions on one line of an interface body, are a parse error; a semicolon may separate them.

## 7. Functions and closures

### Named Functions

```nomi
fn add(x: Int, y: Int) -> Int {
    x + y
}
```

- Type annotations required on parameters and every non-`Unit` return type; omitting the return annotation means the function returns `Unit`. A parameter written without a type, in a `fn`, an impl's or an interface's function, or a `host fn`, is the error `parameter 'x' needs a type annotation`; an interface implementation's parameters are written out, not taken from the interface.
- A parameter needs a name too: a type alone, `fn echo(String) -> String`, is the error `parameter 'String' needs a name`, for a `go`-bound `fn` as for any other. Only a lambda's parameter types may be inferred. A lambda's parameter needs a name as well: `fn String -> 1` is the same error, whether or not a function type is expected for the lambda.
- Types inferred within function body
- Function bodies always render across multiple lines — `fn add(x: Int, y: Int) -> Int { x + y }` reformats to the multi-line shape shown above. This matches the dominant convention from gofmt, Prettier, dart format, zig fmt, swift-format, and rustfmt's default. Empty bodies stay flat as `{}`. The rule applies to top-level `fn`s, impl-block functions, and interface default functions; inline expression-position blocks like `if cond { x }` keep their flat form (see §8 *If/Else*).
- Last expression is the return value
- `return` keyword for early exit: `return value` exits the nearest function boundary with `value`. This applies equally to named functions (`fn name(...)`) and lambdas (`fn ... -> ...`). Nomi has no non-local control flow: `return`, `break` and `continue` each leave only the function they are written in, with no exceptions (§13 *Named Functions as Callbacks*). Bare `return` is valid when the function returns `Unit`.
- A bare `return` that the body would reach its end without is a compiler error. That is one that is the last statement of a function, lambda or test body, reached through the last statement of a block, either branch of a final `if` or any arm of a final `case` (`` this `return` does nothing: it is the last statement of `reset` ``). It is also a final `if` or `case` whose every branch is empty or a bare `return` (`` this `if` does nothing: every branch returns and nothing follows it ``). A bare `return` after a `dbg`, or after an assertion outside a test body, is not one: it discards that statement's value.
- A tail `return value` is legal, and `nomi fmt` rewrites it to `value`.
- A statement after one that always exits can never run, and is a compiler error at that statement whose help is "remove it". A statement always exits when it is:
  - a `return`, `break` or `continue` (`unreachable code after return`);
  - an `unreachable`, which always traps (`` unreachable code after `unreachable` ``, §11 *Unreachable Code*);
  - an `if` with an `else` whose every branch always exits (`` unreachable code: the `if` above returns in every branch ``);
  - a `case` whose every arm always exits (`` unreachable code: the `case` above returns in every arm ``);
  - a block statement that holds one (`unreachable code: the block above always returns`);
  - an `Iter.loop` statement whose callback (a lambda or a named step) holds no `break` of its own, which never finishes (`unreachable code after a loop that never breaks`, with the help "remove it, or give the loop a `break` that ends it"); see §13 *`loop`*.
- A `todo` statement is `Unit` and does not exit, so code after a stub stays legal while it is written, and no other call counts as an exit. An `if` or `case` whose branches all exit and one of which traps says it `exits` in every branch, and one whose branches all trap says it `traps`.
- `x?` is sugar for `case x { Ok(val) -> val, Err(e) -> return Err(e) }` (and similarly for `Maybe`). Since `return` exits the nearest function boundary, a `?` inside a lambda returns from that lambda, not from an outer function (§11 *Propagating with `?`*).
- `defer call(args)` evaluates the call's operands where it stands and runs the call when the block it is written in ends, the most recently registered first. A function's or a lambda's body is such a block, so a `defer` in a lambda runs when that invocation of the lambda ends, and one in an `Iter.loop` or other iteration callback runs at the end of each iteration, before the next starts. Every way out of the block runs them: reaching its end, `return`, a callback's `break` or `continue`, a `?` propagating a failure, and a trap.
- `->` separates the parameter list from the return type: `fn add(x: Int, y: Int) -> Int`. In a generic function the return type comes before the `where` clause: `fn shown<T>(x: T) -> String where T: Display { ... }`.
- Data-first convention — the primary data argument comes first (works naturally with `|>`)
- Named functions are first-class values. Reference without parens, call with parens:
  ```nomi
  handler = process_request // function reference

  handler(request) // call it

  Iter.map(users, format_user) // pass named function as argument
  ```
- Only a function value can be called. Calling a value of any other type is an error at the callee: `1()` is `` `Int` is not a function ``, and so is calling a tuple, a list or a struct value.
- A generic function used as a value is instantiated against the function type its position expects, as a call is instantiated from its arguments, and its `where` bounds are checked at the types that instantiation picks: `Iter.each(names, io.print)` passes `io.print` at `(String) -> Unit`, and `f: (Int) -> Int = ident` binds `ident` at `Int`. A position that leaves a type parameter unsolved, such as the unannotated binding `f = ident`, is a compile error asking for an annotation.
- `fn` declarations may also appear inside a function body. A nested `fn` is scoped to its enclosing block — visible to siblings in the same block (and inner blocks) but invisible outside. Nested fns can close over names in scope, just like lambdas. They cannot carry `pub` (only file-level declarations can).
  ```nomi
  fn classify_all(xs: List<Int>) -> List<Int> {
      fn classify(n: Int) -> Int {
          // helper, only visible inside classify_all
          if n < 0 { return 0 }
          if n > 100 { return 100 }
          n
      }

      xs |> Iter.map(classify) |> Iter.to_list()
  }
  ```
- A `struct`, `enum`, `type`, `typealias` or `interface` may also be declared inside a function body, scoped as a nested `fn` is. Its name is a type in every annotation in that block and its inner blocks: a binding's (`m: Meters = Meters(3)`), a lambda parameter's and its default's, a function type, and a type argument (`ident<Meters>(m)`). An `impl` block or a `derive` declaration may not: behavior is declared at module top level, and one inside a body is the error `` an `impl` block must appear at module top-level, not inside a body `` (or `` a `derive` declaration ... ``).

### Default Arguments

Defaults can appear on any parameter:

```nomi
fn connect(_host: String, _port: Int = 8080, _timeout: Int = 30) {
    // ...
}

connect("localhost") // port = 8080, timeout = 30

connect("localhost", 3000) // timeout = 30

connect("localhost", 3000, 10) // all explicit

connect("localhost", _timeout: 10) // skip port, use default
```

A default is checked against its parameter's type, on a `fn` and on a `host fn` alike: `host fn pad(s: String, width: Int = "wide") -> String` is the error `default value for parameter 'width' is String, expected Int`. A `host fn`'s or `go` binding's default is Nomi code like a `fn`'s: it may name the declaring file's functions and an earlier parameter, and a call that omits the argument evaluates it before the call leaves Nomi.

When a default is **not** trailing, positional args still fill consecutive slots from the start, so to leave a non-trailing default empty you switch to named args for everything after it:

```nomi
fn middle(a: Int, b: Int = 10, c: Int) -> Int {
    ...
}

middle(1, 2, 3) // a=1, b=2, c=3

middle(1, c: 3) // a=1, b=10 (default), c=3

middle(1, 2) // error: missing argument for parameter 'c' (positional can't skip b)
```

An omitted default is evaluated once per call, after the written arguments, in parameter order; a default may refer to earlier parameters.

A default is not part of the function's body, so a `?`, `return`, `break`, `continue` or an assertion written directly in it is a compile error at the `?` or the keyword: `fn f(x: Int = parse(s)?)` is `` `?` cannot be used in the default of parameter 'x': a default has no function to return from ``. A lambda's defaults follow the same rule. An exit inside a lambda that the default builds is the lambda's own.

The one exception is the **trailing-lambda routing** described in the next subsection: a lambda passed as the final positional argument can skip earlier defaulted slots without naming.

**Defaults fill a function value only where a shorter function type is expected.** A function named as a value has its full parameter list, defaulted parameters included. Where the position it stands in expects a function type with fewer parameters, and each parameter past those has a default, the value is the function of its first parameters instead. Its call fills the rest from their defaults, as a call of the function by name would.

That holds at an argument (a generic one's too: `Iter.map`'s `(T) -> U`), an annotated binding, a struct field, a list element, a return value and a `case` or `if` arm. A pipe's head is checked before the stage it feeds, so nothing is expected of it there: `parse |> apply("1")` passes the full function, a mismatch whose help suggests the capture. A parameter without a default past the expected ones is a mismatch too:

```nomi
fn parse(s: String, strict: Bool = False) -> Maybe<Int> {
    ...
}

parse("12") // OK — a call; strict = False

Iter.map(words, parse) // OK — (String) -> Maybe<Int>; strict = False

f: (String) -> Maybe<Int> = parse // OK — the same

g: (String, Bool) -> Maybe<Int> = parse // OK — the full function

Iter.map(words, &parse(&1, strict: True)) // a partial capture passes another value
```

Bound with nothing expected, the value is the full function, and a call through it passes every argument, since only a call of `parse` by name fills its defaults. After `g = parse`, `g("12")` is the error `` expected 2 arguments, got 1: `g` holds the function `parse` as a value, and defaults apply only to a call of `parse` by name ``, whose help suggests calling `parse` directly or binding `g = fn s -> parse(s)`. The same holds for `"12" |> g()`, for `(parse)("12")`, and for a value passed through a parameter, a field or a generic function. The value's parameters have no names either (*Named Arguments* below).

A lambda's own defaults (*Lambda Default Parameters*) and a partial capture's open defaults belong to the name the value is bound to and its copies. So `h = fn x = 1 -> x` is called as `h()`, and so is `g = h`, by a call or a pipe (`1 |> g()`). The value passed on or taken out of a container has no defaults (*Named Arguments*), and neither has one reached through anything but a local name: `(h)()`, `(if b { h } else { k })()` and a pipe into a call's result each pass every argument.

A `once` holding a lambda or a partial capture (`once ping = &connect(&1, port: &2)`) has no defaults either: its value is computed once in its own initializer, so `ping("a")` is `expected 2 arguments, got 1`, and `ping("a", 80)` runs.

### Parameter Destructuring

A function or lambda parameter may be an **irrefutable** destructuring pattern instead of a plain name — the same pattern shapes a binding uses (§4). The body sees the bound sub-names directly:

```nomi
fn subtract(Duration(x), Duration(y)) -> Duration {
    Duration(x - y)
} // distinct, self-typed

fn sum_pt(#Point{x, y}) -> Int {
    x + y
} // typed struct, self-typed

fn add_pair(#(a, b): #(Int, Int)) -> Int {
    a + b
} // tuple needs an annotation

fn rename(#{name: n, age: a}: Person) -> String {
    n
} // anon struct, renaming fields

sub = fn Duration(x), Duration(y) -> Duration(x - y) // lambdas too
```

**The self-typing annotation rule.** A parameter's type comes from *either* its `: Type` annotation *or* a pattern whose head names a concrete type. So:

- **Self-typing → annotation optional.** A pattern whose head names a type carries that type itself: distinct `Duration(x)`, a distinct type over a tuple `#Pair(a, b)`, typed struct `#Point{x, y}`, qualified single-variant enum `E.V(x)`. Writing the redundant annotation (`Duration(x): Duration`) stays legal but `fmt` strips it. A head with nothing after it keeps its annotation: `fn f(Label)` is a parameter with a type and no name, an error (`parameter 'Label' needs a name`), so `fmt` leaves `Label: Label` alone.
- **Type-less → annotation required.** A pattern with no type head has nothing to infer from, so it needs `: Type`: tuple `#(a, b): #(Int, Int)`, anonymous struct `#{x, y}: Point`, dot-enum `.V(x): E`, and the plain `x: Int`. A generic newtype without type arguments (`Box(x)`) also still needs an annotation — it can't pin its type parameters from the head alone.

**Only irrefutable patterns are allowed.** A pattern is irrefutable when *every* value of the parameter's type necessarily matches it. Refutable patterns are **rejected by design** with a diagnostic pointing the author at a body `case`:

- literals (`42`, `"x"`, `true`)
- multi-variant enum variants (`.Some(x)`, `Color.Red`) — a value of the enum may be a *different* variant
- map patterns (`%{"k" => v}`) — the key may be absent at runtime
- list and vector patterns (`[a, b]`, `[h, ..t]`, `#[a, b]`, `#[h, ..t]`) — the length may not match; a vector pattern is refused in a parameter even when it would match every vector (`#[..all]`)
- set patterns (`%["a", ..rest]`) — the element may be absent
- any pattern nesting a refutable sub-pattern

A **single-variant** enum is irrefutable (every value is that one variant), so `E.V(x)` / `.V(x)` is accepted; a multi-variant enum variant is not. The distinction is type-driven: `Duration(x)` (a distinct, irrefutable) and `Some(x)` (an enum variant, refutable) are syntactically identical, and only resolving the head against the parameter's type tells them apart. Matching *into* one variant of a multi-variant enum is still a refutable `case` in the body — that's where conditional, possibly-failing matches belong.

**Multi-clause / overloaded definitions remain deferred** (§7 "No Overloaded Functions"): because Nomi has no fall-through between clauses, a refutable parameter pattern would have nowhere to go on a non-match. Restricting parameters to irrefutable patterns is the principled boundary (the same stance as Rust and Swift).

### Lambdas at Call Sites

Lambdas are always passed explicitly inside the argument parens — there is no trailing-lambda block sugar. A function with a final lambda parameter is called like any other:

```nomi
fn do_thing(required: Int, _option_a: String = "default", f: (Int) -> Int) -> Int {
    f(required)
}

do_thing(5, fn x -> x + 1) // skip optionals — lambda routed to f

do_thing(5, option_a: "custom", fn x -> x + 1) // override option_a; the trailing callback still routes to f
```

**Trailing-callback routing:** when the function's last parameter is still empty, the *final positional* argument is automatically routed into that last slot — even if defaulted parameters sit between it and the preceding positional args. This lets a required trailing callback stay unnamed in the common pattern (`Iter.each(items, fn x -> ...)`, `Iter.reduce(items, fn acc = 0, x -> ...)`) without forcing the caller to name it whenever a middle default is skipped.

The routing is decided by the parameter list, not by how the argument was written, so `each(items, process)` routes exactly like `each(items, fn x -> process(x))`. A lambda routes on sight, and so do a field accessor (`Iter.sort_by(users, .age)`, §4 *Enums (Algebraic Data Types)* Field Accessors) and a capture, a partial one included (`Iter.sort_by(names, &String.length(&1))`, `do_thing(5, &(&1 * 2))`, §7 Captures).

An argument written as a bare name routes when the last parameter takes a function and the slot it would otherwise fill does not. Where both take functions there is a genuine choice, and the left-to-right order the call already states wins.

A single trailing positional may also follow named arguments (`each(items, opts: cfg, process)`): the named argument has already claimed its slot, so the positional skips past it. A positional written *before* a named argument still means the slot it sits in, which keeps `sum(1, a: 2)` the duplicate it reads as.

Defaults otherwise work as described in §7 Default Arguments; the call-site rule for lambdas is just "args go in `(...)`."

`concurrent { ... }` in §16 is a keyword-level block construct, not trailing-lambda sugar. Task work inside it is spawned with ordinary calls such as `Task.spawn(fn -> work())`.

### Named Arguments

Callers can name arguments at the call site. Positional and named can be mixed — positional must come first, with one exception: a single trailing positional is allowed after named args, so the common callback pattern doesn't force the user to name the lambda. It fills the first slot the named arguments left empty (see §7 Lambdas at Call Sites):

```nomi
connect("localhost", port: 3000, timeout: 10) // mixed

connect(host: "localhost", port: 3000) // all named

connect(timeout: 10, "localhost") // OK — the lone trailing positional fills host

each(items, opts: cfg, fn x -> process(x)) // OK — trailing callback after named arg
```

More than one positional after a named argument is a parse error:
`connect(timeout: 10, "localhost", 3000)` reports `positional argument after
named argument`.

**Resolution order:**
1. Positional args fill slots `0..N` left-to-right, where `N` is the number of positional args at the call site. (Exception: trailing-lambda routing — see §7 Lambdas at Call Sites.)
2. Named args fill remaining slots by name.
3. Defaults backfill any still-empty slots.
4. A required slot left empty is a compile error.

A named arg whose name matches a slot already filled positionally, or by an earlier named arg (`add(x: 1, x: 2)`), is a compile error (`parameter 'x' already has a value`), reported at the later one. Reorder the call — switch the colliding positional to named, or drop the redundant name:

```nomi
fn add(x: Int, y: Int) -> Int {
    x + y
}

add(1, 2) // OK — positional

add(x: 1, y: 2) // OK — all named

add(1, y: 2) // OK — positional fills x, named fills y

add(1, x: 2) // error — x already filled by the positional 1
```

This rule also governs a partial capture: a named `&N` targets its named slot, and any positional `&N` or value still fills `0..N` strictly. The `&N` may be named (`port: &1`); either way, the partial's parameter at that slot takes the callee's name for it (see §7 Captures).

A name needs a declaration to name. A declared `fn`, a lambda bound to a name and a partial capture bound to a name have parameter names. A value whose type is only a function type does not: a parameter or struct field typed `(String, Int) -> String`, a binding that copies another function value (`g = connect`), a call's result, or a value taken out of a `Maybe` or a list. A named argument through such a value, in a call or a partial capture, is the error `no parameter named 'port'`, whose help says a function type's parameters have no names and to pass the arguments by position.

Such a value has no defaults either, even when it came from a function with some. The exception is a copy of a lambda or partial capture bound to a name, which keeps them. A call through such a value passes every argument, and leaving one out is the error `expected 2 arguments, got 1`, whose help says a function type's parameters have no defaults.

A positional construction has no names either: a variant's payload (`Some(1)`, `Shape.Square(2.0)`, `.Square(2.0)`, `&Some(&1)`), a distinct type's wrapped value (`UserId(5)`) and a struct's record call form (`Point(#{x: 1})`). `Some(value: 1)` is the error `no parameter named 'value'` at the name, and its help says the payload is positional. An interface-qualified call takes the interface function's own parameter names: `Display.to_string(value: 1)`, `T.to_string(value: x)` and `Struct.update(updates: #{x: 2}, original: p)`.

### No Auto-Currying

Functions are not automatically curried. Use a partial capture (`&add(1, &1)`) instead.

### No Overloaded Functions

Each function name maps to exactly one definition in a scope. Nomi does not
choose between same-named functions by argument type; use descriptive names
(`Date.parse`, `Time.parse`, `String.to_int`) and use interfaces
for polymorphism. Interface implementation functions may share a contract name
across implementing types, but the callable surface is still qualified by a
type or interface (`Dog.speak(dog)`, `Speech.speak(dog)`), not selected
from a same-scope overload set.

### Anonymous Functions (Lambdas)

Lambda syntax is `fn params -> body`. The parameters are written as a
function's are, without parentheses: names, annotations, defaults and
irrefutable patterns, separated by commas. The first `->` after them that is
not part of a parameter's type annotation ends them, so a parameter of function
type keeps its own arrow: `fn f: (Int) -> Int -> f(1)` takes `f` and calls it.
The body is a single expression. A body of several statements is a block,
`fn x -> { ... }`.

`fn` starts a declaration when a lowercase name and `(` or `<` follow it
(`fn helper(x: Int) -> Int { ... }`, `fn id<T>(x: T) -> T { ... }`), at the
top level and inside a block; anything else after `fn` starts a lambda
(`fn x -> x`, `fn -> 1`, `fn #(a, b) -> a`, `fn Duration(ns) -> ns`). A
declaration's `->` comes after its parameter list's `)`; a lambda's comes
after its parameters. `|x| x + 1` is not a lambda: `|` is a parse error. In a call's arguments, a line below an unbraced lambda body, indented deeper than the line the lambda starts on, is the error `this lambda's body continues on the next line; a lambda body with more than one statement needs braces`, and the language server offers a quick fix that adds the braces.

A block body's result type is inferred from its final expression and its
explicit `return` values. All returning paths must agree; bare `return`
contributes `Unit`. Returns inside a nested function, lambda or `concurrent`
block belong to that inner boundary.

A lambda with no parameters writes nothing between `fn` and `->`:

```nomi
// no args
fn -> fetch_user(42)

// single arg
Iter.map(users, fn u -> u.name)

Iter.filter(users, fn u -> u.age > 18)

// multiple args, the first with a default: reduce's starting value
Iter.reduce(items, fn total = 0, item -> total + item.value)

// irrefutable destructuring in parameters — see §7 Parameter Destructuring
Iter.map(pairs, fn #(label, value) -> "  ${label}: ${value}")

Iter.map(pairs, fn #(_, value) -> value)

Iter.map(durations, fn Duration(ns) -> ns) // distinct, self-typed

// lambda parameters with default values
Iter.loop(fn attempts = 0 -> {
    if attempts >= 3 { break attempts }
    attempts + 1
})
```

There is no implicit `it` parameter — every lambda names its parameters explicitly.

A parameter's type comes from its annotation, from its default, or from the function type the lambda's position expects: a call's parameter, an annotated binding, a return.

A generic call's parameter counts when the call's own expected type fixes it: in `f: (Int) -> Int = ident(fn x -> x + 1)`, `ident`'s `T` is `(Int) -> Int`, so `x` is an `Int`. A generic constructor's field or payload counts the same way: in `f: Box<(Int) -> Int> = #Box{v: fn x -> x + 1}` (or `Box(#{v: ...})`) and `g: Maybe<(Int) -> Int> = Some(fn x -> x * 3)`, `x` is an `Int`.

A lambda in a position that expects no type, such as an unannotated binding (`f = fn x -> 1`) or a tuple or list element (`#(fn x -> 1, 2)`), must annotate each parameter that has no default; otherwise it is `cannot infer type for parameter x`. A later use never types a parameter.

### Lambda Default Parameters

Lambda parameters can have default values. This is especially useful with `Iter.loop` where the defaults provide the initial state:

```nomi
// Count the failed attempts before a fetch succeeds
failures = Iter.loop(fn attempts = 0 -> {
    case fetch(url) {
        Ok(_) -> break attempts
        Err(_) -> attempts + 1
    }
})

// Tuple state — the annotation and the default attach to the whole tuple
// parameter, not to its elements
Iter.loop(fn state = #(n / 2.0, 0.0) -> {
    #(guess, prev) = state

    if Float.equal_within(guess, prev, 0.0001) { break state }

    next = (guess + n / guess) / 2.0
    #(next, guess)
})
```

### Multi-Expression Bodies

The body of a lambda is a single expression. To run multiple statements, use a block expression — `{ ... }` is itself an expression whose value is its last expression (see §8 *Block Expressions*):

```nomi
fn x -> {
    doubled = x * 2
    doubled + 1
}
```

The block is the body; the lambda still has a single-expression body, that expression is the block.

### Captures

A capture is a function written in place: `&` and the function's body, in
which `&1`, `&2`, ... stand for its parameters.

```nomi
big = Iter.filter(xs, &(&1 > 2)) |> Iter.to_list()

points = Iter.map(xs, &#Point{x: &1, y: 0}) |> Iter.to_list()

lengths = Iter.map(names, &String.length(&1)) |> Iter.to_list()

add: (Int, Int) -> Int = &(&1 + &2)
```

The `&` is written against the body, with no space, and the body is one of
these:

- a call: `&Int.max(&1, 0)`, `&String.length(&1)`, `&Some(&1 + 1)`,
  `&T.from_json(&1)`, `&f(&2, &1)`;
- a parenthesized expression: `&(&1 > 2)`, `&(&1 * 2 + 1)`,
  `&(&1 % 2 == 0)`, `&(&2)`, `&(not &1)`, `&(not Iter.is_empty(&1))`;
- a literal or a construction: `&#Point{x: &1, y: 0}`, `&#(&1, 0)`,
  `&#.Circle{radius: &1}`, `&%{&1 => 0}`, `&[&1, 0]`, `&#[&1]`, `&%[&1]`.

The body is one postfix-level operand. So
`&f(&1)(2)` captures the call `f(&1)(2)`, and `&f(&1) + 1` adds 1 to a
capture, which is a type error; the function of the sum is
`&(f(&1) + 1)`. Anything else after `&` is the parse error `` a capture
is `&` and a call, a parenthesized expression or a literal, as in `&f(&1)`
or `&(&1 > 2)` ``: `&x`, `&f(&1).x` (write `&(f(&1).x)`), `&Int.max`,
which is no call (the function itself is `Int.max`). `&not f(&1)` is the
error that asks for parentheses around a `not` (§8 *Logical*), `&(not
f(&1))`, and `& (x)`, with a space, is the error that says the `&` goes
against its body.

`&N` is parameter N of the capture around it: `&(&1 > 2)` is `fn x -> x >
2`, `&(&2 - &1)` is `fn a, b -> b - a`, and `&#Point{x: &1, y: 0}` is `fn
x -> #Point{x: x, y: 0}`. `&` followed by a decimal number from 1, with
no leading zero, is one token; `&0` and `&01` are errors that say so, and
`&&` keeps its own error (Nomi spells it `and`).

Each `&N` belongs to one capture, so captures do not nest: `&f(&1,
&g(&1))` is the error `` captures do not nest; write the inner one as `fn
x -> ...` ``, whose help names the inner capture. A lambda is a function
of its own: a capture inside a lambda inside a capture is no nesting, and
an `&N` in a lambda's body belongs to no capture outside the lambda.

An `&N` outside every capture is the error `` `&1` is a capture's
parameter: write the function as `&(...)` or `&f(...)` ``. Its help writes
the capture the `&N` most likely belongs to: the call it is an argument of
(`Iter.map(xs, Int.max(&1, 0))` says to write `&Int.max(&1, 0)`), the
expression an operator, a range, a field read or parentheses make of it
(`Iter.map(xs, &1 * 2 + 1)` says `&(&1 * 2 + 1)`), or the literal it is a
field or element of (`&#Point{x: &1, y: 0}`). In a pipe stage the help
says the pipe fills the first argument (§8, *The `then` stage*). A
capture with no `&N` in it is the error `` a capture uses at least `&1`
``, whose help writes the function of no arguments as a lambda (`fn ->
f()`).

`_` is not a capture's parameter. It is a discard name, in a pattern or as
a parameter or binding name (§6, *Bindings*). Read as a value, `_` is the
error `` `_` is a discard name, not a value ``. When the `_` is a call's
argument, the help writes the call as a capture with its parameters
numbered: `add(1, _)` says to write `&add(1, &1)`, `connect(_, port: _)`
says `&connect(&1, port: &2)`, and a pipe stage's `|> add(100, _)` says
`|> then &add(100, &1)`.

#### Parameters and their types

The function type a capture's position expects fixes how many parameters
it has and their types, as it gives an unannotated lambda's (*Anonymous
Functions* above): a call's parameter (`Iter.map(xs, &(&1 * 2))` solves
`Iter.map`'s result from the body), an annotated binding, a field of
function type (`#Rule{keep: &(&1 > 2)}`), a return, and the piped value
of a `then` stage. Each `&N` must name one of those parameters:
`Iter.map(xs, &(&2 + 1))` is `` `Iter.map` passes one argument; `&2`
names a second ``, and `g: (Int) -> Int = &(&1 + &3)` is `` the function
expected here takes one argument; `&3` names a third ``. A parameter no
`&N` names is ignored, so `apply2(&(&2))`, where `apply2` takes an
`(Int, Int) -> Int`, is `fn _a, b -> b`. One `&N` may stand several times
(`&(&1 * &1)` is `fn x -> x * x`), and the parameters in any order
(`&f(&2, &1)`).

With no function type expected, `f = &(&1 > 2)` is `` cannot infer type
for `&1` in `&(&1 > 2)` ``, whose help says to annotate the binding (`f:
(Int) -> Bool = &(&1 > 2)`) or to write a lambda with an annotated
parameter (`fn x: Int -> x > 2`). A capture that is the argument of a
construction is this error when nothing expects the construction to hold
a function, and its help writes the construction as the capture:
`Some(&(&1 + 1))` is a `Maybe` holding a function, and `&Some(&1 + 1)` is
a function answering a `Maybe`.

A partial capture is the one that needs no expected type: a capture whose
body is a call taking each of its `&N` as one of its own arguments,
positional or named, numbered `&1`, `&2`, ... in the order they are
written, each once (`&add(1, &1)`, `&connect(&1, port: &2)`). It is a
partial application of the callee. Its parameters are the callee's
parameters at those slots, with their types, names and defaults, and it
is held to the callee's argument count as a full call is: `&add(&1, 1,
2)` against a two-parameter `add` is `expected 2 arguments, got 3`. A
generic callee's type parameters are solved from the expected function
type when there is one: `f: (Int) -> Int = &pick(True, &1, 4)`
instantiates `pick` at `Int`. Where the expected function type's
parameters are all known types that the callee's slots take as arguments,
the partial's parameters are those types, as the lambda the capture
stands for would take them: `Result.map(found, &Iter.flatten(&1))` with
`found` a `Result<List<List<String>>, E>` is a `(List<List<String>>) ->
List<String>`, though `Iter.flatten`'s slot is an `Iter<Iter<U>>`. An
expected function type of more
parameters gives the ones past the partial's, which it ignores
(`apply2(&add(&1, 100))` is `fn a, _b -> add(a, 100)`); one of fewer is
the error for an `&N` past the arity. A call whose `&N`s repeat, come in
another order or stand deeper than its own arguments (`&add(&1, &1)`,
`&add(&2, &1)`, `&Some(&1 + 1)`) is no partial, and takes its types from
the expected function type, and so is a parenthesized call (`&(add(1,
&1))`).

A partial of an operator's function (`&Int.add(7, &1)`, `&Int.divide(&1,
d)`) takes each open operand's type from the expected function type, which
also picks among the type's impls of the operator: `Int` divides by an
`Int` and by a `NonZeroInt`, and `Int.to_non_zero(4) |>
Maybe.map(&Int.divide(12, &1))` calls the `NonZeroInt` impl. With nothing
expected, an open left operand is the type that qualifies the function, and
an open right operand is the right-hand type of that type's one impl. When
the type has several, `inv = &Int.divide(12, &1)` is `` cannot infer type
for `&1` in `&Int.divide(12, &1)` ``, whose help names the impls' right
operands and the annotation that picks one.

```nomi
halve = &divide(&1, 2)

divide_from_10 = &divide(10, &1)

connect_local = &connect("localhost", port: &1, timeout: 10)

connect_local(3000) // connect("localhost", 3000, 10)
```

Partial application with defaults:

```nomi
f = &connect(&1, port: &2)

f("localhost", 3000) // timeout uses default 30

f("localhost") // port uses default 8080, timeout uses default 30
```

A partial's parameters are the callee's parameters at its open slots, positional and named alike, with the callee's names and defaults. So a partial bound to a name is called by those names, partially applied again, and leaves a defaulted open slot to its default:

```nomi
import std/io

fn connect(host: String, port: Int = 8080, timeout: Int = 30) -> String {
    "${host}:${Int.to_string(port)}/${Int.to_string(timeout)}"
}

fn main() {
    c = &connect(&1, port: &2)
    io.print(c(port: 80, host: "x")) // x:80/30
    io.print((&c(port: &1, host: "x"))(9)) // x:9/30
    io.print(c("y")) // y:8080/30
}
```

Any other capture's parameters have no names and no defaults, except a
struct literal whose `&N`s are its whole fields, each once, which takes
the fields' names: after `mk: (Int) -> Point = &#Point{x: &1, y: 0}`,
`mk(x: 3)` is `#Point{x: 3, y: 0}`, and `big(lhs: 3)` after `big: (Int)
-> Bool = &(&1 > 2)` is `no parameter named 'lhs'`. A field's default
fills a field the literal leaves out, and a field written `&1` is not left
out, so a call passes every argument.

#### Evaluation

A capture is a function value, and nothing in its body runs when it is
made. A call of it evaluates the whole body with its parameters filled,
as the equivalent `fn` does: `big: (Int) -> Bool = &(&1 > limit())` calls
`limit` on each call of `big`, and `f: (Int) -> Int = &add(noted(1),
&1)` calls `noted` on each call of `f`. A partial capture's written
arguments run in the order its call would run them: the positional ones,
then the named ones, each in the order they are written (*Named
Arguments* above).

A capture routes to a trailing callback as a lambda does
(`do_thing(5, &(&1 * 2))` past a defaulted parameter, *Lambdas at Call
Sites* above), and it is no reduction's starting value
(`Iter.reduce(xs, &(&1 + &2))` is `` `Iter.reduce` needs a starting value
``; `Iter.reduce(xs, &(&1 + &2), from: 0)` gives it one). It is an operand like any other value: in `&(&1 > 2) and ready`
nothing expects a function of the capture, so it is `` cannot infer type
for `&1` in `&(&1 > 2)` ``, and the function of the whole condition is
`&(&1 > 2 and ready)`.

### Closures

Lambdas capture values from enclosing scope naturally. Full immutability means no concerns about captured values changing.

```nomi
fn make_greeter(greeting: String) -> (String) -> String {
    fn name -> "${greeting}, ${name}!"
}

hello = make_greeter("Hello")

hello("Alice") // "Hello, Alice!"
```

Closures are flat: a lambda, a nested `fn` or a task's body copies the value each name it reads holds when the closure is created, and reads those copies from then on. A later binding of the same name, including a same-scope shadow (§6 *Bindings*), is a new binding that does not reach the closure:

```nomi
x = 1

f = fn -> x

x = 2

f() // 1
```

A nested `fn` that calls itself refers to itself through its own closure, not through the enclosing scope, and every other name it reads is captured by value like any closure's. A nested `fn` can call only `fn`s declared before it, so nested `fn`s are never mutually recursive.

Types on anonymous functions are inferred from context. If the compiler can't infer, annotations are required:

```nomi
// inferred — compiler knows Iter.map expects (Int) -> Int
[1, 2, 3] |> Iter.map(fn n -> n * 2)

// explicit — when context isn't enough
f = fn x: Int -> x * 2
```

### Constructors as Function Values

A name that builds a value from one argument is a function value. A positional variant named without a call is its constructor: `Shape.Circle` is a `(Float) -> Shape`, and `Some` is a `(T) -> Maybe<T>`. So is a distinct type that wraps a value (§4 *Distinct Types*): `Id` for `type Id Int` is an `(Int) -> Id`. A value built through the function is the value the call builds: it compares equal and renders the same.

```nomi
enum Shape {
    Circle Float
    Segment #(Int, Int)
    Point
}

circles = Iter.map([1.0, 2.5], Shape.Circle) |> Iter.to_list()

somes: List<Maybe<Int>> = Iter.map([1, 2], Some) |> Iter.to_list()
```

- **A generic constructor is instantiated as a generic function used as a value is** (§7): its type parameters are solved from the function type its position expects. `Iter.map(ns, Some)` solves `T` from the elements. `Ok` and `Err` leave the other parameter to the result, so `Iter.map(ns, Ok)` needs an annotated destination (`rs: List<Result<Int, String>> = Iter.map(ns, Ok) |> Iter.to_list()`) or an annotated function (`f: (String) -> Result<Int, String> = Err`). With nothing to solve it from, `f = Some` is the error "cannot infer type parameter T of generic constructor 'Some' used as a value".
- **A variant over a tuple takes the tuple.** A variant has one payload, so its function takes one argument. `Shape.Segment` is a `(#(Int, Int)) -> Shape`, and `Iter.map(pairs, Shape.Segment)` builds one from each tuple. The flat call `Shape.Segment(1, 2)` is a call form of that one tuple, not a second parameter list.
  - A tuple-distinct (`type Pair #(Int, String)`) has the same function, `(#(Int, String)) -> Pair`, but no flat call: `Pair(1, "x")` is an error, and the literal `#Pair(1, "x")` builds one from its elements (§4 *Distinct Types*).
  - A variant's flat call takes the elements as a call takes arguments: a generic variant's type arguments are solved from them as from the tuple (`Two.Both(1, "x")` is a `Two<Int, String>`), a pipe's head is the first (`2 |> Shape.Segment(3)`), and a partial capture leaves one open (`&Shape.Segment(&1, 0)` is an `(Int) -> Shape`).
- **A payload-free variant is a value, not a function.** `Shape.Point` is a `Shape`.
- **A struct-shaped variant is not a function value**, as a struct is not: `Iter.map(records, Shape.Rectangle)` is an error naming the brace and record forms.
- **`.Variant` is not a function value.** A dot-leading variant resolves only where the expected type is its enum (*Variant Resolution* below), and a function type is not an enum: `f: (Float) -> Shape = .Circle` is an error whose hint names `Shape.Circle`.
- **An opaque type's constructor stays private.** Naming it as a value outside its file is the same error as calling it.

### Field Accessors

`.name` is a function that reads field `name` from its argument. A lower-case name after the leading dot is a field; a capitalized one is a `.Variant`. A chain `.address.city` reads `address`, then `city` from it, and a tuple index reads an element (`.0`, `.1`, or `.1.0` for the first element of the second).

```nomi
names = users |> Iter.map(.name) |> Iter.to_list()

oldest = Iter.sort_by(people, .age) |> Iter.last()

cities = users |> Iter.map(.address.city) |> Iter.to_list()

seconds = pairs |> Iter.map(.1) |> Iter.to_list()
```

An accessor stands only where a function is expected, and it resolves by the same outside-in walk as a `.Variant`. The expected type must be a function type `(S) -> R` of one parameter, and S must be known at the accessor's position: an annotation, a declared parameter type, or a generic parameter that an earlier argument or the piped value has already pinned. S must be a struct, an anonymous struct or a tuple.

The accessor's type is `(S) -> F`, where F is the type of the last field read, and R unifies with F as a lambda's result would. In `Iter.map(users, .name)` the first argument pins `T` to `User` before `.name` is checked, so `.name` is `(User) -> String` and the call returns `Iter<String>`.

A generic struct is read at its instantiation: over a `List<Box<Point>>`, `.value` is `(Box<Point>) -> Point`. A field that holds a function is returned, not called: with `handler: (Request) -> Response`, `.handler` is `(Server) -> (Request) -> Response`.

As an argument, an accessor routes like a trailing lambda, so `Iter.sort_by(people, .age)` fills `key` past the defaulted `direction`.

| Site | Accepted? |
|---|---|
| `Iter.map(users, .name)` | ✓ `users` pins the parameter type first |
| `users \|> Iter.map(.name)` | ✓ the piped value pins it |
| `get: (User) -> String = .name` | ✓ the annotation gives it |
| `fn name_of() -> (User) -> String { .name }` | ✓ the return type gives it |
| `user \|> .name` | ✗ a pipe stage; write `user.name` |
| `get = .name` | ✗ no function type is expected |
| `apply(.name, user)` (`fn apply<A, B>(f: (A) -> B, x: A) -> B`) | ✗ `A` is not known until a later argument |
| `n: Int = .name` | ✗ the expected type is not a function |

```nomi
import std/io

struct Address {
    city: String
}

struct User {
    name: String
    age: Int
    address: Address
}

fn main() {
    users = [
        #User{name: "Ada", age: 36, address: #Address{city: "London"}},
        #User{name: "Alan", age: 41, address: #Address{city: "Wilmslow"}},
    ]

    io.print(
        users
        |> Iter.map(.name)
        |> Iter.to_list()
    )

    io.print(
        Iter.sort_by(users, .age)
        |> Iter.map(.address.city)
        |> Iter.to_list()
    )

    age: (User) -> Int = .age

    io.print(
        Iter.map(users, age)
        |> Iter.to_list()
    )
}
```

**Diagnostics.** Each points at the accessor:

- *No function expected.* `` `.name` reads a field only where a function is expected; write `x.name` to read it from a value ``. A pipe stage gets `` `.name` is not a pipe stage; read the field from the value instead, as in `x.name` ``.
- *Parameter type not known.* `` `.name` needs the record type it reads from; annotate the binding, e.g. `f: (User) -> String = .name` ``.
- *No such field.* `struct 'User' has no field 'nmae'`, with the hint `did you mean 'name'?`, the same as for `user.nmae`.
- *Not a record.* `` `.name` reads a field of a struct, a record or a tuple, and Int is none of those ``.

### Tail-call optimization

Tail calls are guaranteed to run in constant stack space. A call to a Nomi-defined function in tail position replaces the caller's frame instead of adding one, so a function that recurses on itself in tail position iterates indefinitely without overflowing. This is a language-level guarantee, not a best-effort optimization: there is no annotation, no `recur` keyword, and no diagnostic telling you whether a particular call qualifies. The grammar below is the contract.

A call is in **tail position** when its value becomes the enclosing function's return value with no further work in between. Tail position propagates into:

- The last expression of a function or lambda body (and the last statement of any block; preceding statements are not tail). A nested `fn` is a function: its body is its own tail context, so a nested `fn` that calls itself in tail position loops in constant stack like a top-level one.
- Both arms of `if` / `else`, when the `if` itself is in tail position.
- Every arm of `case`, when the `case` itself is in tail position. Guards are not tail.
- The last stage of a `|>` pipe.
- The expression in `return expr`.
- The right-hand side of `and` / `or` (the short-circuit second operand).

Tail position does **not** cross:

- **Lambda body boundaries.** A lambda has its own tail context. In `fn f(xs: List<Int>) -> Int { Iter.reduce(xs, fn acc = 0, x -> f(rest(x))) }`, the call to `Iter.reduce` is in `f`'s tail position and is a tail call, but the call to `f` *inside the lambda* is the lambda's tail, not `f`'s. `Iter.reduce` invokes the lambda fresh on each iteration, so there is no growing chain that crossing the boundary could collapse. Scheme, Clojure, Erlang, Haskell and OCaml draw the same boundary. To iterate by recursing through `Iter.each`, use `loop` instead.
- Default-value expressions. They run before the body, not as part of it.
- The operand of `?`. The `?` performs a pattern-match between the call's return and the function's return, so the call in `f(x)?` is not directly the enclosing function's tail.

**Host functions** (host-provided / builtin) are unaffected: a host function runs and returns, with no Nomi frame to replace. A tail call through an interface (`Iface.some_fn(x)`) that selects a Nomi-defined function is a tail call exactly as a direct call is.

A function that recurses in tail position needs no annotation. A computation whose natural form keeps an accumulator can be a tail-recursive helper or an `Iter.loop`; a function that recurses on both branches of a tree is not tail recursive:

```nomi
import std/io

enum Tree<T> {
    Leaf T
    Node #(Tree<T>, Tree<T>)
}

// tail recursive — requires a private helper to hide the accumulator
fn factorial(n: Int) -> Int {
    factorial_acc(n, 1)
}

fn factorial_acc(n: Int, acc: Int) -> Int {
    // private helper
    case {
        n <= 1 -> acc
        _ -> factorial_acc(n - 1, n * acc)
    }
}

// same computation with loop — no helper function needed
fn factorial_loop(input: Int) -> Int {
    #(_, acc) = Iter.loop(fn #(n, acc): #(Int, Int) = #(input, 1) -> {
        if n <= 1 { break #(n, acc) }
        #(n - 1, n * acc)
    })

    acc
}

// NOT tail recursive — both branches recurse, can't be in tail position
fn depth<T>(tree: Tree<T>) -> Int {
    case tree {
        .Leaf(_) ->
            1

        .Node(left, right) -> {
            l = depth(left)
            r = depth(right)
            if l >= r { 1 + l } else { 1 + r }
        }
    }
}

fn main() {
    io.inspect(factorial(5)) // 120
    io.inspect(factorial_loop(5)) // 120
    io.inspect(depth(Tree.Node(Tree.Leaf(1), Tree.Leaf(2)))) // 2
}
```

Non-tail recursion is allowed; it suits bounded-depth data like trees. For iteration over large or unbounded data, use `loop` or a tail call. `Iter.loop` runs its callback in constant stack space as well.

**Diagnostics.** Tail calls do not appear as separate frames in error reporting. When an error fires inside a tail-recursive function, the trace shows one frame regardless of how deep the iteration ran — that is the cost of constant stack space.

**Deferred calls.** A call in tail position while a `defer` registered in a block around it is still pending is an ordinary call, not a tail call. The deferred calls run when their block ends, which is after the call returns, so the function keeps its frame until then:

```nomi
import std/io

fn leave(n: Int) {
    io.print("leave ${n}")
}

fn down(n: Int) -> Int {
    defer leave(n)
    io.print("enter ${n}")
    step(n)
}

fn step(n: Int) -> Int {
    if n == 0 { 0 } else { down(n - 1) }
}

fn main() {
    _ = down(1)
}
```

`down(1)` prints `enter 1`, `enter 0`, `leave 0`, `leave 1`: each `leave` runs after the call below it has returned. Recursion that registers a `defer` at each step therefore keeps a frame per step and counts toward the limit in *Recursion depth*; a `defer` in a block that has ended, such as one branch of an earlier `if`, is not pending.

### Recursion depth

A call that is not a tail call keeps its caller's frame, so recursion that never reaches its base case grows without bound. At most 100,000 calls may be in progress at once on one task. The call that would start one more is a runtime fault at that call's line:

```
line 4: stack overflow: more than 100000 nested calls
```

It behaves like any other fault: `nomi run` reports it and exits non-zero, `nomi test` fails that test and continues, and inside a spawned task it is the task's `Failed` outcome, which the spawner can inspect with `Task.outcome`. Each spawned task counts from zero.

A tail call does not keep its caller's frame, so it does not count toward the limit: a tail-recursive loop that never reaches its base case runs forever rather than faulting. The constant-stack guarantee holds for every tail call to a Nomi-defined function: direct, mutual, through a function value and through interface dispatch.

A function that cannot return without calling itself with the arguments it was given is a compile error at the function's name. Every path through its body must reach such a call: a call by its own name, by its owner (`Foo.again(foo)`), or, in an impl, by its interface (`Display.to_string(value)`), passing each parameter, or a plain binding of it, in its own position or by its own name.

A call outside tail position always counts, since the chain can only end in the fault above. A call in tail position counts only when nothing before it on its path calls a function, because an effect there can make the loop deliberate (`fn serve(l: Listener) { handle(l); serve(l) }`):

```nomi
fn grow(x: Int) -> Int {
    y = grow(x) // every path reaches grow(x): an error at `grow` above
    y + 1
}
```

```
every path through grow calls grow(x) with the arguments it was given, so it never returns
```

A path that returns without the call (`if x == 0 { 0 } else { f(x) }`), a call with any argument changed (`f(x - 1)`), a call inside a lambda, and mutual recursion are not checked. Interface default bodies are not checked either.

### Exported Functions

`export fn` marks a top-level function that a host calls by name: a web page
through `nomi build --web`, or a WASI runtime through the reactor `nomi build
--target wasip1/wasm` writes. Its arguments and its result cross as JSON, through `ToJson` and `FromJson`.

```nomi
import std/json.{FromJson, ToJson}

struct Game {
    word: String
    guesses: List<String>
}

derive ToJson for Game
derive FromJson for Game

export fn new_game(word: String) -> Game {
    #Game{word, guesses: []}
}

export fn guess(game: Game, letter: String) -> Game {
    #{..game, guesses: [letter, ..game.guesses]}
}
```

The signature is a contract with a caller the compiler cannot see: renaming
the function or changing a parameter breaks that caller with no build error.
A program that wants its logic free of the marker keeps its exported functions
in a thin entry file of short wrappers over plain functions in other files.

Rules:

- **Top level only.** `export` is the leftmost modifier and the only one:
  `export fn name(...)`. `export` before anything else is the error
  `` `export` marks a function: `export fn name(...)` ``. Inside a body it is
  `` `export` applies to top-level functions only ``, and inside an `impl`
  block `` a function in an `impl Type` block cannot be exported: `export fn`
  declares a top-level function ``. A `host fn` has no body to export:
  `export host fn` is an error, and so is `export fn` with a `go` binding.
- **Independent of `pub`.** `pub` makes a function visible to other files of
  the program; `export` makes it callable from outside the program. An
  exported function needs no `pub`, and `pub export fn` is the error
  `` an exported function takes no `pub`: write `export fn` ``. Other files
  call the plain function an exported one wraps.
- **Concrete signature.** An exported function cannot be generic
  (`` exported function `ident` cannot be generic: a host calls it with JSON
  values of one known type ``), and every parameter and result type is one
  known type: an interface value such as `Display` is refused.
- **JSON crossing.** Each parameter's type implements `FromJson`, since the
  host's JSON is decoded into it, and the result's type implements `ToJson`,
  since it is encoded for the host. A generic type's arguments must too, so
  `List<Plain>` needs `FromJson` for `Plain`. A `Unit` result crosses as
  nothing. The error names the parameter, the type and the interface, with
  the derive that fixes it:
  `` parameter `p` of exported function `sum` cannot cross as JSON: `Plain`
  does not implement `FromJson` `` with the help `` add `derive FromJson for
  Plain` ``. A struct, an enum and a distinct type the program declares
  derive both.
- **Unique names.** The host calls by name, so no two files of a program
  export the same name: `` exported function `guess` is already exported by
  other.nomi: a host calls exported functions by name, so each name is
  exported once ``, at the second declaration, with the first as a related
  location.
- **Effects.** An exported function may do anything a function may: print,
  read the clock, use randomness.

A program with exported functions needs no `fn main`. `nomi check` and
`nomi test` treat it as any program. Exported functions are lowered whether
or not `main` reaches them, so `nomi check` reports an exported body the VM
cannot run as it reports one `main` reaches. `nomi run` of such a program with
no `main` is the error `` <file> declares no `fn main`, so there is no program
to run; its exported functions are called by a host, so build it for a page
with `nomi build --web`, or as a WASI reactor with `nomi build --target
wasip1/wasm` ``, and a plain `nomi build` gives the same error for `build`.
`nomi build --web` and `nomi build --target wasip1/wasm` build it.

Values cross as `ToJson` writes them and `FromJson` reads them:

| Nomi | JSON | JavaScript |
|---|---|---|
| `Int`, `Float` | number | `number` |
| `String`, `Bool` | string, boolean | `string`, `boolean` |
| `List<T>`, `Vector<T>`, `Set<T>` | array | array |
| `Map<String, V>` | object | object |
| struct | object, as `derive ToJson` writes it | object |
| enum | a bare variant's name as a string; `{"Variant": payload}` for one with a payload | string or object |
| `Maybe<T>` | the value, or `null` for `None` | the value or `null` |
| `Unit` (a result only) | nothing | `undefined` |

A `Float` parameter reads a whole number too (JavaScript writes `2.0` as `2`).
An `Int` result outside ±2⁵³ is refused rather than rounded: a JavaScript
number cannot hold it exactly, and the call fails with
`` the result of `f` holds the Int 9007199254740993, outside ±2^53: a JSON
number cannot hold it exactly ``.

**Calling from a page.** `nomi build --web` records each exported function in
the program it builds, and `nomi.js` beside it loads the program once and
calls the functions any number of times:

```js
import { load } from "./nomi.js";

const nomi = await load("./app.wasm");
let game = await nomi.call("new_game", "pipeline");
game = await nomi.call("guess", game, "e");
```

`load(url, options)` starts the program in its own worker and runs its `main`
first when it has one, so `main` can print or force `once` values; its output
goes to `options.stdout` and `options.stderr` as `run()`'s does. It resolves
when the functions can be called, and rejects with `main`'s failure when
`main` fails. `call(name, ...args)` encodes the arguments as JSON, runs the
function, and resolves with its decoded result. Calls run one at a time, in
the order they are made, on the one program, so a `once` value an earlier
call forced is not computed again. A call that traps, or whose argument its
parameter's `FromJson` refuses, rejects with an `Error` whose message is the
Nomi diagnostic (`` argument `game` of `guess(game: Game, letter: String):
Game`: guesses: expected List<String>, got missing ``), and the next call runs
normally; so does a call to a name the program does not export, whose error
lists the exported names. `exports()` resolves with each exported function's
name, parameters, result type and signature, and `close()` stops the worker.

`nomi build --web` also writes `nomi.d.ts`, TypeScript declarations for
`nomi.js` with a typed `call` overload for each exported function. A type
maps as the table above says; a struct or enum whose `ToJson` is derived
becomes an interface or a union of its JSON shape, and a type whose impls are
written by hand is `unknown`.

**Calling from a WASI host.** `nomi build --target wasip1/wasm` writes one of
two module shapes, chosen by the program, with no flag. Either carries its
program in its own linear memory, so it needs no file access, no
environment and no particular argv: a browser's WASI shim with no file
system, or any runner that only calls its exports, runs it.

- **No `export fn`: a command module.** It exports `_start`, which runs `main`
  with WASI stdin, stdout and arguments, then exits.
- **At least one `export fn`: a reactor.** It exports `_initialize`, which
  the runner calls once (the WASI reactor convention), its `memory`, and a
  generic call ABI over that memory:

  | Export | Signature | Does |
  |---|---|---|
  | `nomi_alloc` | `(len: i32) -> i32` | reserves `len` bytes and returns a pointer the runner writes into |
  | `nomi_call` | `(name_ptr, name_len, args_ptr, args_len: i32) -> i64` | calls the exported function named by the UTF-8 name with the JSON array of arguments; returns the result's pointer in the high 32 bits and its length in the low 32 bits |
  | `nomi_free` | `(ptr, len: i32)` | releases a buffer from `nomi_alloc` or a result from `nomi_call` or `nomi_load` |
  | `nomi_main` | `() -> i32` | runs `main` over WASI stdin, stdout and stderr and returns the exit status `nomi run` would exit with |
  | `nomi_load` | `(ptr, len: i32) -> i64` | boots the compiled program (`.nomic`) at `ptr` in a reactor that has none, or with `len` 0 the program built into the module; returns its result as `nomi_call` does |

The result is UTF-8 JSON: `{"ok": value}` on success, with `null` for a
`Unit` result, and `{"error": "diagnostic"}` on a trap, a `FromJson` failure
or an argument list that is not a JSON array of the right length. The module
stays usable after an error. A name the program does not export is an error
result naming the exported functions. `nomi_call` copies the name and the
arguments before it runs anything, so the runner may free them as soon as it
returns; a result stays where it is until `nomi_free` releases it.

A runner in JavaScript, after instantiating the module with its WASI imports:

```js
wasi.initialize(instance);
const x = instance.exports;
const put = (text) => {
  const bytes = new TextEncoder().encode(text);
  const ptr = x.nomi_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
};
const [name, nameLen] = put("guess");
const [args, argsLen] = put(JSON.stringify([game, "e"]));
const packed = BigInt.asUintN(64, x.nomi_call(name, nameLen, args, argsLen));
x.nomi_free(name, nameLen);
x.nomi_free(args, argsLen);
const ptr = Number(packed >> 32n), len = Number(packed & 0xffffffffn);
const answer = JSON.parse(new TextDecoder().decode(new Uint8Array(x.memory.buffer, ptr, len)));
x.nomi_free(ptr, len);
```

The program boots on the first `nomi_call` or `nomi_main`, and every later
call runs on that booted program, so a `once` value an earlier call forced is
not computed again. A boot that fails makes every `nomi_call` answer its
error. `main` does not run unless the runner calls `nomi_main`, which it may
do before, between or after calls; in a program with no `fn main` it writes
`` this program has no `fn main`; it is called through its exported
functions `` to stderr and returns 1. Calls run one at a time: the module is
single-threaded, and tasks a call starts make progress only while some
export is running.

**Loading a program into a reactor.** A runner that runs many scripts can
ship the reactor once and each script as a small `.nomic` file (§15,
*Compiled programs and nomi-vm*). `nomi build-vm --reactor` writes the
reactor with no program of its own: the module a
program with an `export fn` is embedded in, with its image area empty.
The runner compiles it once, instantiates it for each script, calls
`_initialize`, writes the whole `.nomic` file, header included, into a buffer
from `nomi_alloc`, and calls `nomi_load` with it. `nomi_load` copies the
bytes before it returns, boots the program, and answers like `nomi_call`:

- `{"ok": ["add(a: Int, b: Int) -> Int", ...]}` on success: the program's
  exported functions as `export fn` declares them, without `export fn`, in
  declaration order. A program with only a `main` answers `{"ok": []}`.
- `{"error": "..."}` when the bytes are not a `.nomic` file (`` the loaded
  program: not a compiled Nomi program (.nomic) ``), are cut short or carry
  bytes after the program, are in a program format this reactor does not
  read (the text `nomi-vm` gives, [tooling reference](/tooling/building/#compiled-programs-and-nomi-vm)), import `std/compiler` in a reactor
  that does not link its hosts, hold neither a `fn main` nor an `export fn`,
  or the program's `boot` fails.

After a successful load, `nomi_call` and `nomi_main` work on the loaded
program exactly as on an embedded one. A failed load leaves the reactor with
no program, so the runner may load again. A reactor with no program answers
`nomi_call` with `` {"error": "this reactor has no program yet: write a
compiled program (.nomic) into memory from nomi_alloc and pass it to
nomi_load first"} ``, and `nomi_main` writes that text to stderr and returns 1.

One instance runs one program. A second `nomi_load` after a successful one
is an error result, `` this reactor already loaded a program, and a reactor
runs one program for its life. To run another, instantiate the module again
``, and the loaded program keeps running. A booted program leaves state
behind in the instance (its `once` values, the tasks it started, the memory
it grew), and nothing can return an instance to the state `_initialize` left
it in; instantiating the compiled module again gives a clean one cheaply,
since the engine compiles a module once however many instances it makes. A
reactor `nomi build` embedded a program in refuses `nomi_load` the same way:
`` this reactor carries the program `nomi build` embedded in it, so it loads
no other. Load programs into a reactor `nomi build-vm --reactor` writes,
which carries none ``.

`nomi_load` with a length of 0 loads nothing (`ptr` is not read). In a
reactor `nomi build` embedded a program in, it boots that program, as the
first `nomi_call` would, and answers as a load does: the exported functions'
signatures, or the boot's error. A runner calls it to learn what it can call
before it calls anything; calling it again answers the same. In a reactor
with no program it is the error result `` this reactor has no program built
in: pass it a compiled program (.nomic) ``, and the reactor stays ready for
a load.

`nomi build-vm --reactor` also writes `nomi-wasi.js` beside the reactor,
with its TypeScript declarations in `nomi-wasi.d.ts`, and `nomi build
--target wasip1/wasm` writes both beside a reactor it embeds a program in: the toolchain's
JavaScript host for this ABI, an ES module that runs in browsers and in Node
with no WASI library, as Go's `wasm_exec.js` is the host for `js/wasm`. It
implements the WASI preview1 imports the reactor needs (no preopened
directories; an import it does not know answers `ENOSYS`), and over the ABI
above it offers `loadRuntime(reactor)`, which compiles the module once;
`runtime.load(nomic)`, which instantiates it, calls `nomi_load`, and resolves
to a program whose `exports` are the load's signatures and whose
`call(name, ...args)` JSON-encodes the arguments, calls `nomi_call`, and
resolves with `ok` or rejects with an `Error` carrying `error`; and
`runtime.run(nomic, #{stdin, args, env})`, which loads into a fresh instance,
calls `nomi_main`, and resolves with its exit status and output. Without
`nomic`, `load()` and `run()` call `nomi_load` with length 0, so they use
the program built into the module, and reject with that error result on a
reactor that has none; a `.nomic` handed to a reactor with a program built
in rejects with the refusal above. A WASI call
is synchronous, so a sleeping task blocks the calling thread for its duration
(with `Atomics.wait` where the thread may block, by spinning elsewhere).

The reactor's exports are the same for every program: a program's own
function names travel as data, in `nomi_call`'s name, rather than as
per-function exports such as `guess(i32, i32) -> i32`. A project with Go
bindings and an `export fn` gets a reactor of its own, with the bound Go
packages linked in, which exports the same functions.

## 8. Expressions

### Operators

The operator token set is fixed: users cannot define new operators or change
precedence. The arithmetic operators `+`, `-`, `*`, and `/` and the bitwise
operators are extensible through standard interfaces. `%` stays closed to the
numeric scalar types.

**Precedence**, from loosest to tightest. Binary operators of one level
associate to the left; the bitwise levels are Go's, so `x &&& mask == 0` is
`(x &&& mask) == 0` and `hi <<< 8 ||| lo` is `(hi <<< 8) ||| lo`. Prefix
`not` sits between `and` and the comparisons (*Logical* below). `is` and `in` bind as `==` does but do not associate: neither
chains with `==`, `!=`, an ordering operator, `is` or `in` (*Pattern test*
and *Membership test* below).

| Level | Operators |
|---|---|
| 1 | `or` |
| 2 | `and` |
| 3 | prefix `not` |
| 4 | `==` `!=` `is` `in` |
| 5 | `<` `>` `<=` `>=` |
| 6 | `\|>` |
| 7 | `..` `..=` |
| 8 | `+` `-` `\|\|\|` `^^^` |
| 9 | `*` `/` `%` `&&&` `<<<` `>>>` |
| 10 | prefix `-` `~~~` |
| 11 | calls, field access, postfix `?` and `!` |

**Arithmetic:**
`+` `-` `*` `/` `%`

**Arithmetic interfaces.** `+`, `-`, `*`, and `/` are backed by
`Add<Rhs, Out>`, `Subtract<Rhs, Out>`, `Multiply<Rhs, Out>`, and
`Divide<Rhs, Out>`. The left-hand operand is the implementing type (`self`);
the interface type arguments describe the accepted right-hand operand and the
result type:

```nomi
interface Add<Rhs, Out> {
    fn add(lhs: self, rhs: Rhs) -> Out
}

type Day Int
type Days Int

impl Add<Days, Day> for Day {
    fn add(day: Day, rhs: Days) -> Day {
        Day(d) = day
        Days(n) = rhs
        Day(d + n)
    }
}
```

That means `Duration + Duration` can return `Duration`, while
`Date + Days` can return `Date`. One receiver may have several impls of an
operator, told apart by the right-hand type: `Instant - Duration` is an
`Instant` and `Instant - Instant` a `Duration`. The same shape applies to the other
operator interfaces: `Duration - Duration`, `Score * Scale`, or `Ratio / Scale`
can each choose the right-hand type and the output type independently. The
stdlib supplies arithmetic impls for `Int`, `Float`, and `Decimal`; `Add` also
covers `String` and `Bytes` concatenation. Generic code that uses an
extensible operator must say the relationship explicitly, e.g.
`where T: Add<Step, Out>` or `where T: Divide<Divisor, Out>`.

On a collection, `+` and `-` combine two collections of the same type:
`List<T> + List<T>` and `Vector<T> + Vector<T>` concatenate, `Set<T> + Set<T>`
is the union and `Set<T> - Set<T>` the difference, and `Map<K, V> + Map<K, V>`
is `Map.merge`, the right-hand map winning on a shared key. Map has no `-`.
There is no collection-plus-element form; a single element is `s + %[x]`,
`list + [x]` or `m + %{k => v}`.

An operator impl may be generic over the receiver's type parameters, and its
interface arguments may name them. The arguments are read at the left
operand's type, so `Set<Int>`'s `Add<Set<T>, Set<T>>` takes a `Set<Int>` and
returns a `Set<Int>`:

```nomi
impl Add<Set<T>, Set<T>> for Set<T> {
    fn add(a: Set<T>, rhs: Set<T>) -> Set<T> {
        Set.union(a, rhs)
    }
}

%[1, 2] + %[2, 3] // %[1, 2, 3]

%[1] + 2 // error: binary + right operand mismatch: Add expects Set<Int>, got Int
```

The same holds for a user type (`impl Add<T, Box<T>> for Box<T>`) and inside
generic code, where `a + b` with `a: Set<T>` and `b: Set<T>` is `Set<T>`.

**Summable.** A type whose `+` takes two of its values and returns one can
also implement the prelude interface `Summable`, which names the sum of no
values: the one value `+` leaves alone, so `T.add(x, T.empty_sum()) == x`.

```nomi
interface Summable {
    fn empty_sum() -> self
}
```

The stdlib implements it for `Int` (`0`), `Float` (`0.0`), `Decimal` (`0d`, at
scale 0, so `x + 0d` keeps `x`'s scale), `Duration` (zero length), `String`
(`""`), `List`, `Vector`, `Set`, `Map` and `Bytes` (each empty). It is not a
default or "unset" value: a type with no `+` over its own values (`Bool`,
`Maybe`, an enum, `Date`, `Instant`) does not implement it. Interfaces do not
extend one another (§12), so code that sums names both bounds: `where T:
Add<T, T> and Summable`. `Iter.sum` ([std/iter](/reference/iter/)) is that code.

**Productable.** The same holds for `*`: a type whose `*` takes two of its
values and returns one can implement the prelude interface `Productable`,
whose `empty_product()` is the product of no values, the one value `*` leaves
alone. The stdlib implements it for `Int` (`1`), `Float` (`1.0`) and `Decimal`
(`1d`, at scale 0). `Money` and `Duration` multiply by a number of another type
and do not implement it. `Iter.product` is bounded by `where T: Multiply<T, T>
and Productable`.

```nomi
interface Productable {
    fn empty_product() -> self
}
```

**Integer arithmetic is exact.** An `Int` holds a whole number of any size. `+`, `-`, `*`, unary `-`, `/` and `%` answer exactly and never overflow: `9_223_372_036_854_775_807 + 1 == 9_223_372_036_854_775_808`, `Int.pow(2, 100) == 1_267_650_600_228_229_401_496_703_205_376`, and `-(-9_223_372_036_854_775_808)` is `9_223_372_036_854_775_808`. A value that fits in 64 bits costs what a machine integer costs; a larger one grows as it needs to.

When 64-bit modular arithmetic is the intent (a hash, a checksum defined over 64 bits), `Int.wrapping_add`, `Int.wrapping_sub` and `Int.wrapping_mul` answer the low 64 bits of the exact result as a signed 64-bit Int (`Int.wrapping_add(9_223_372_036_854_775_807, 1) == -9_223_372_036_854_775_808`). `derive Hashable` mixes with them, so a hash stays a 64-bit number.

Where a value must fit a machine integer, the edge says so:

- An index, a count or a size reads an Int past 64 bits as past any collection: `List.get(xs, Int.pow(10, 30))` is `None`, `Iter.take(xs, Int.pow(10, 30))` takes all of `xs`, and `Vector.get(v, Int.pow(10, 30))!` traps as any index out of range does.
- A Go function bound with `go` (§19 *Host And Foreign Declarations*) that takes `int64`, `int` or a narrower integer refuses an Int it cannot hold. The call traps, as a division by zero does, naming the Go function, its parameter and the value (`` `strconv.FormatInt`'s `i` takes an Int that fits in 64 bits; got 123456789012345678901234567890 ``); an unsigned slot names its range (`` takes an Int from 0 to 4294967295 ``).

  A Go `uint64` result past 64 signed bits is an exact Int, and a Go `*big.Int` parameter or result takes any Int; a nil `*big.Int` result traps (`` `pkg.F` returned a nil *big.Int, which is not an Int ``).
- `Duration` and `Instant` count nanoseconds in 64 bits, about 292 years either way, as clocks and timers do. A constructor or an operator whose answer is past that traps (`Duration out of range: 9223372036854775808 nanoseconds is more than a Duration holds, about 292 years either way`); `Duration.parse` answers `Err(.OutOfRange)`.
- `Date` and the other calendar functions that take a count (`Date.add_days`) refuse one past 64 bits as a Go binding does.
- JSON (§*JSON*) reads an integer of any length as an exact `Int` and writes an Int as its digits. A call from JavaScript into an `export fn` (§7 *Exported Functions*) passes an Int past `Number.MAX_SAFE_INTEGER` as a `BigInt`, both ways.
- A database driver refuses an `Int` its engine cannot store: SQLite's `INTEGER` is 64 bits, so lib/sql/sqlite answers `Err(sql.Error.Database)` with the code `SQLITE_MISMATCH` for a parameter past that.

**No implicit numeric conversion.** `Int`, `Float` and `Decimal` never mix implicitly. Mixed-operand arithmetic (`1 + 2.0`, `1 + 1.50d`, `2.0 + 1.50d`), comparison (`1 < 2.0`, `1 < 2.50d`) and equality (`1 == 1.0`, `1.0 == 1d`) are all compile errors. Convert explicitly with `Int.to_float`, `Float.to_int`, `Int.to_decimal`, `Decimal.to_float` or `Float.to_decimal`.

This avoids the silent precision loss that implicit `Int`→`Float` widening causes for magnitudes above 2^53. More generally, `==` and `!=` require operands of the same type: comparing unrelated types (e.g. `String` to `Int`) is a compile error, not a silent `false`.

**Integer division and modulo.** `/` truncates toward zero and `%` takes the sign of the dividend, so the identity `(a / b) * b + (a % b) == a` holds (`-7 / 3 == -2`, `-7 % 3 == -1`). `%` is the remainder of that division.

- `Int.modulo(a, b)` is floored modulo: its result is zero or takes the sign of the divisor, which wraps a value into a range (`Int.modulo(-7, 3) == 2`, `Int.modulo(-1, 1440) == 1439`, `Int.modulo(7, -3) == -2`). The two agree when the operands have the same sign.
- `Int.floor_div(a, b)` is the floored division it pairs with, so `b * Int.floor_div(a, b) + Int.modulo(a, b) == a` (`Int.floor_div(-7, 2) == -4`). It traps where `/` does.
- `/`, `%` and `Int.modulo` raise a runtime error on a zero divisor. A zero divisor is a promise the caller broke, so it traps (§11 *Traps, `Maybe` and `Result`*).
- When the divisor is proven non-zero, `Int.divide` takes a `NonZeroInt` and is total; `Int.to_non_zero(d)` is the check that makes one. `Int.divide` is a `Divide<NonZeroInt, Int>` impl, and `/` uses it when its right operand is a `NonZeroInt` (`10 / nz`); with an `Int` divisor `/` uses `Divide<Int, Int>`.
- Modulo is not defined on `Float`.

**Integer powers, roots and digits.**

- `Int.pow(n, exp)` is exact. It traps on a negative `exp`, whose answer is a fraction (`Float.pow` gives one), and on a power of more bits than memory holds.
- `Int.sqrt(n)` is the root rounded down and traps on a negative `n`.
- `Int.gcd` and `Int.lcm` are never negative (`Int.gcd(0, 0) == 0`, `Int.lcm(n, 0) == 0`).
- `Int.to_digits(n, base = 10)` lists a non-negative `n`'s digits most significant first (`[0]` for 0) and traps on a negative `n` or a base below 2. `Int.from_digits(digits, base = 10)` reads them back as a `Maybe<Int>`, `None` for a digit outside the base, as `String.to_int` answers for text that is no Int.
- `Int.bit_count(n)` is the number of 1 bits in a non-negative `n` and traps on a negative one, which has endless 1 bits.
- `Int.bit_length(n)` is the number of bits `n` needs besides a sign: `0` for `0`, `k` for `n` from `2^(k-1)` to `2^k - 1`, and for a negative `n` that of `~~~n` (`Int.bit_length(-1) == 0`, `Int.bit_length(-8) == 3`), as Java's `BigInteger.bitLength` answers.

**Where a trap is reported.** A runtime fault (a zero divisor, a `case` with no arm, a call past the depth limit, a failed host function) prints `line N:` and then the fault's own text. `N` is a line of the program's own code: the line of the operation that faulted, or, when the fault happens inside the standard library, the line of the program's call into the standard library that led to it, however many std calls deep the fault is. The text after the line is the fault's own and does not name the std function; the call on line `N` does. So both of these programs print `line 2: division by zero`:

```
fn main() {
    _ = 7 % 0
}
```

```
fn main() {
    _ = Int.modulo(7, 0)
}
```

A lambda of the program that faults while a std function runs it (`Iter.map(xs, fn x -> 10 / x)`) is the program's code, so the fault names the lambda's line. A fault whose text names no line (a host function's own fault, such as `String.repeat` with a negative count) is given the line of the program's call. A `todo` names its own file and line instead (§11 *Unwritten Code*).

The same line is printed by `nomi run`, `nomi test`, a built executable, the REPL and `compiler.run`'s `Err`. The debugger stops where the fault happened, in std's frame when it is std's, and its exception text is the one the program prints.

**Decimal arithmetic.** `Decimal` is the third built-in operator type (§4 *Primitive Types*): `+ - *` and `< > <= >= == !=` work on two `Decimal` operands and yield a `Decimal` / `Bool`. `+ - *` are always exact: they never round, and the scale grows as needed (`1.50d + 1.5d == 3.00d`, `1.50d * 1.5d == 2.250d`).

There is no `/` on `Decimal`. Whether a quotient terminates in base 10 depends on the divisor's value, so an operator would work on `10.00d / 4d` and fail on `10d / 3d`, and a program dividing by a count would pass its tests and stop in production.

- `a / b` with a `Decimal` on either side (`1d / 3d`, `x / y`, `1d / 3`, `1 / 3d`) is a compile error at the operator, ``Decimal has no `/`: write `Decimal.divide(a, b, scale, mode)` to round, or `Decimal.divide_exact(a, b)` for a quotient that must terminate``, and so is `Divide.divide` on decimals.
- `Decimal.divide` rounds to the scale and `RoundingMode` it is given.
- `Decimal.divide_exact` answers `Some` of the exact quotient at its preferred scale: the dividend's scale less the divisor's, or more when the quotient needs more digits (`Decimal.divide_exact(10.00d, 4d) == Some(2.50d)`, `Decimal.divide_exact(1d, 8d) == Some(0.125d)`). It answers `None` for one that does not terminate (`Decimal.divide_exact(10d, 3d) == None`), by the rule in §11 *Traps, `Maybe` and `Result`*.
- Either with a zero divisor is a runtime error (no Infinity); `divide_exact`'s reads `division by zero`, as `Int`'s `/` does.

There is no `%` on `Decimal`. Equality and comparison are by value and ignore scale (`1.50d == 1.5d` is `True`); scale is kept only for display (`Decimal.scale(1.50d) == 2`, `Decimal.to_string(1.50d) == "1.50"`). Decimal literals carry the `1.50d` / `1.50D` suffix.

**Bitwise:**
`&&&` (and) `|||` (or) `^^^` (exclusive or) `~~~` (prefix not) `<<<` (shift
left) `>>>` (arithmetic shift right)

The spellings are Elixir's: `&` starts a capture (§7 *Captures*) and `&&` is
a parse error that says to write `and`. `&&&` and the shifts bind like `*`,
`|||` and `^^^` like `+`, and `~~~` like unary `-`, as Go places them:

```nomi
bit = byte >>> (7 - i) &&& 1 // (byte >>> (7 - i)) &&& 1

framed = data <<< 1 + parity // (data <<< 1) + parity

clear = x &&& mask == 0 // (x &&& mask) == 0
```

On `Int` they read the value as two's complement with as many bits as it
needs, a negative one with endless leading ones, so `&&&`, `|||`, `^^^` and
`~~~` answer at any size (`-1 &&& Int.pow(2, 80) == Int.pow(2, 80)`, `~~~n ==
-n - 1`). `a <<< n` is `a` times 2 to the `n`, exact, so no bit is shifted
out (`1 <<< 64 == 18_446_744_073_709_551_616`); `a >>> n` divides by 2 to the
`n` rounding toward negative infinity, so a count past `a`'s bits answers `0`
for a non-negative `a` and `-1` for a negative one. A negative count is a
runtime error, `line 3: negative shift count -1`, and so is a left shift whose
result would not fit in memory. `C`-family `a << n` and `a >> n` are parse
errors that name `<<<` and `>>>`; a `>>` or `>>>` that closes nested type
arguments (`List<List<List<Int>>>`) is still three closing brackets.

`Byte` has `&&&`, `|||`, `^^^` and `~~~`, whose answers stay within 8 bits
(`~~~b` is `255 - b`), and no shift: a left shift could carry bits past 8,
and Nomi traps rather than wrap, so shift the Int (`Byte.to_int(b) <<< 1`).

The operators dispatch through std interfaces as `+` does through `Add`:
`BitwiseAnd<Rhs, Out>`, `BitwiseOr<Rhs, Out>`, `BitwiseXor<Rhs, Out>`,
`ShiftLeft<Rhs, Out>` and `ShiftRight<Rhs, Out>`, each with one function
named for its operation (`fn bitwise_and(lhs: self, rhs: Rhs) -> Out`), and
`BitwiseNot<Out>` with `fn bitwise_not(value: self) -> Out`. A distinct type
opts in with an impl:

```nomi
type Flags Int

impl BitwiseOr<Flags, Flags> for Flags {
    fn bitwise_or(lhs: Flags, rhs: Flags) -> Flags {
        Flags(a) = lhs
        Flags(b) = rhs
        Flags(a ||| b)
    }
}
```

An operand type with no impl is an error at the operator that names the
interface: ``no impl of `BitwiseAnd` for `Float` (required via bitwise and
operator `&&&`)``. `Int.bitwise_and(a, b)` and the other five are the Int
impls' functions, the operators written as calls, and useful as values
(`Iter.reduce(flags, Int.bitwise_or, from: 0)`).

**Comparison:**
`==` `!=` `<` `>` `<=` `>=`

`==` / `!=` work on any two operands of the same type — structural equality is the universal fallback. The ordering operators `<` `>` `<=` `>=` require the operand type to have a declared `Comparable` impl (`derive Comparable` or an `impl Comparable for T` block); using them on a type without one is a compile-time missing-impl error. See §5 *Equality and Ordering Semantics* for the rationale behind the asymmetry.

**Pattern test:**
`is` (keyword)

`value is Pattern` is `True` when the value matches the pattern, as a `case`
arm's pattern would (§8 *Testing a pattern: `is`*). It binds as `==` does:
looser than `|>`, ranges and arithmetic, so `xs |> List.head() is Some(_)`
tests the pipeline's result and `a + 1 is 2` the sum, and tighter than
`not`, `and` and `or`, so `not block is .Item(_)` is `not (block is
.Item(_))`. It does not chain: `a == b is True` and `x is P == b` are parse
errors that ask for parentheses (`(a == b) is True`, `(x is P) == b`), and
so is any operator that binds more tightly than `is` written after the
pattern (`x is P |> f()`, `x is 1 + 1`), since a pattern is not an
expression.

**Membership test:**
`in` (keyword)

`x in c` is `True` when the collection `c` holds `x`: it is
`Contains.contains(c, x)` written as an operator (§8 *Membership: `Contains`*),
and calls the same impl that call would. Any type with a `Contains` impl
answers it, a program's own included, and so does a type parameter bounded
by `Contains<T>`. A map holds its keys: `"a" in %{"a" => 1}` is `True` and `1
in %{"a" => 1}` is a compile error. `x` is evaluated before `c`, left to
right as written, though the call takes `c` first.

`in` binds as `==` does: looser than `|>`, ranges, arithmetic and the bitwise
operators, so `x in 1..10` is `x in (1..10)` and `id in ids |> Iter.to_set()`
looks in the set, and tighter than `not`, `and` and `or`, so `not id in seen`
is `not (id in seen)`. It does not chain: `a == b in flags`, `x in xs == b`,
`x in a < b`, `x in xs is True` and `x in xs in ys` are parse errors that ask
for parentheses. There is no `not in` operator: `x not in xs` is a parse error
that says to write `not x in xs`.

A collection with no `Contains` impl, or a value its impl does not take, is
an error that names the test's operand: `` the collection `in` looks in: Bag
does not implement Contains `` (with `` no impl of `Contains` for `Bag`
(required via operator `in`) ``), and `` the value `in` looks for: expected
Int, got String `` for `"a" in [1, 2]`.

```nomi
2 in [1, 2, 3] // True

"admin" in %["admin", "dev"] // True

"a" in %{"a" => 1} // True: a map holds its keys

10 in 1..10 // False: the end is excluded

'-' in "a-b" // True

not 7 in [1, 2] // True
```

**Logical:**
`and` `or` `not` (keywords)

`not x` is `True` when the `Bool` `x` is `False`, and an operand of another
type is a compile error: `` `not` takes a Bool, got Int ``. Its operand is
everything to its right that binds at least as tightly as `==`: `not a ==
b` is `not (a == b)`, `not a < b and c`
is `(not (a < b)) and c`, and `not a and b` is `(not a) and b`. Write `a !=
b` for the first. A pipeline binds more tightly than a comparison, so `not`
takes it whole: `not xs |> Iter.is_empty()` is `not (xs |> Iter.is_empty())`.
Postfix `?` and `!` bind to the operand before them, so `not ready()?` is
`not (ready()?)`. `not not x` is `x`.

A `not` stands alone, after `and` or `or`, or after another `not`. As the
operand of a tighter operator it is an error that asks for parentheses:
`a == not b` (write `a == (not b)`), `-not x`, and a capture's body
`&not f(&1)` (write `&(not f(&1))`, or reach for `Iter.reject`). `nomi fmt`
writes one space after it and keeps the parentheses written around it or
around its operand.

A pipe stage may start with `not`, which negates the stage's result, as a
postfix `!` unwraps it: `name |> not String.is_empty()` is `not
String.is_empty(name)`, and the stages after it take the negated value. The
stage is a call, possibly unwrapped with `!` (`text |> not
String.to_bool()!`), or another `not` stage. A `?` there is an error, since
it would propagate the call's failure rather than the negation's; propagate
in a stage of its own first.

The C-family `!x` is a parse error at the `!` that says to write `not x`.

`and` and `or` short-circuit: the right operand runs only when the left does not decide the answer. `a and b` is `if a { b } else { False }`, and `a or b` is `if a { True } else { b }`.

So the right operand may leave instead of answering: a block ending in `return`, `break` or `continue`, an `if` or `case` every arm of which leaves, a failing `?` or a trap. When it leaves, the expression has no value on that path, and its value is the left operand's on the other. `ok = is_ready or { return Err("not ready") }` returns early when `is_ready` is `False` and binds `ok` to `True` otherwise; `_ = n < limit or { break }` ends an `Iter` callback's iteration.

`&&` and `||` are not operators. `a && b` is a parse error at the `&&` that says to write `a and b`, and `a || b` is a parse error at the `||` that says to write `a or b`.

**Other:**

- `|>` — pipe
- `?` (postfix): unwrap a Result or Maybe, or return its Err or None (§11)
- `!` (postfix): unwrap a Result or Maybe, or trap (§7)
- `=` — binding
- `.` — member access
- `+` — `Add` addition/concatenation

### Testing a pattern: `is`

`value is Pattern` is a `Bool`: whether the value matches the pattern. It
answers what a `case` with a `True` arm and a `_ -> False` arm answers, as
Rust's `matches!` and C#'s `is` do:

```nomi
import std/io

enum Block {
    Item String
    Text String
}

fn main() {
    blocks = [Block.Item("milk"), Block.Text("note"), Block.Item("eggs")]
    items = blocks |> Iter.filter(&(&1 is .Item(_))) |> Iter.count()
    io.print(items) // 2
    io.print(Some(3) is Some(_)) // True
    io.print(3 is (1 or 2)) // False
    io.print(not [1, 2] |> List.head() is None) // True
}
```

- **The pattern is a `case` arm's.** Every pattern an arm takes works here,
  nested to any depth: `_`, literals, variants with their payloads, tuple,
  struct, list, vector, set and map patterns, and a string prefix. It is
  checked against the value's type with the arm's errors: a dot-leading
  variant resolves against the value's type (`block is .Item(_)`), and a
  pattern that cannot match it is an error (`` pattern "x" is a String, but
  the value is an Int ``, `variant D not found in enum Kind`). A map pattern's
  keys are expressions evaluated where the test is, as an arm's are.
- **It binds nothing.** A name in the pattern is the error `` an `is` test
  binds nothing, so its pattern cannot name `n` ``, whose help names the
  binding form, `if Some(n) = m { ... }`, or `m == n` when the whole pattern
  is the name; an `as` name is the same error. A discard name (`_rest`) binds
  nothing and is allowed.
- **An `or` pattern goes in parentheses:** `kind is (.Circle or .Square)`. A
  bare `or` after the pattern is the Boolean `or`, so `x is .A or y > 0` is
  `(x is .A) or (y > 0)`. One whose right side can only be a pattern (`_`, a
  dot-leading variant `.B`, or `#.B{...}` and `%.B{...}`) is the parse error
  `` this `or` joins two Bool values, and a pattern cannot be its right
  operand: `is` takes one pattern ``, whose help shows the parentheses. Any
  other right side is read as a Bool, and when it is not one, the `'or'
  operands must be Bool` error's help names the parenthesized form: `m is
  Some(_) or None` is `` m is (Some(_) or None) ``.
- **There is no exhaustiveness to check**, since a test answers `False` for
  what it does not match. A pattern that matches every value of the type
  tests nothing, and is an error: `` `_` matches every value of type Kind, so
  this test is always True ``.
- **The value is evaluated once**, before the pattern is tested.
- `is not` is not an operator: write `not x is P`, which `not`'s precedence
  reads as `not (x is P)`.

### Membership: `Contains`

Every collection answers "does it hold this value?" with one function name,
`contains`, and one operator, `x in c` (§8 *Membership test*), which is
`Contains.contains(c, x)`. The collections implement the prelude interface
`Contains` (`std/contains`):

```nomi
interface Contains<T> {
    fn contains(c: self, x: T) -> Bool
}
```

| Implementor | `contains(c, x)` is true when | Cost |
|---|---|---|
| `Set<T>` | `x` is a member | hash lookup |
| `Map<K, V>`, at its key type `K` | `x` is a key; a value is not a key | hash lookup |
| `Range<T>` | `x` lies between the ends; an exclusive range leaves out its end, an unbounded one checks only its start | two comparisons |
| `List<T>` where `T: Equatable` | an element is `==` to `x` | linear scan |
| `Vector<T>` where `T: Equatable` | an element is `==` to `x` | linear scan |
| `Bytes`, at `Byte` | a byte equals `x` | linear scan |
| `String`, at `String` | `x` occurs as a substring | linear search |
| `String`, at `Regex` | `x` matches anywhere | linear search |
| `String`, at `Codepoint` | `x` occurs in the text | linear search |

`String` implements `Contains` at three type arguments, and a call takes the
one its argument's type chooses (§12 *Several instantiations for one type*):
`String.contains(s, "x")`, `` Contains.contains(s, Regex`\d`) `` and
`String.contains(s, '-')` are three impls. `Iter` answers membership under the
same name without implementing `Contains`: `Iter.contains(source, x)`, where
`T: Equatable`, scans any iterable, a lazy pipeline included ([std/iter](/reference/iter/)).

```nomi
"admin" in %["admin"] // True

"a" in %{"a" => 1} // True

1 in %{"a" => 1} // compile error: 1 is not a key type

5 in 1..5 // False: the end is excluded

2 in [1, 2, 3] // True

'-' in "a-b" // True

Iter.contains(Iter.from(0), 1_000) // True, and stops there
```

A linear scan stops at its first match, so `Iter.contains` ends on an
infinite source that holds `x`. It compares each element with `==`: a struct
with a hand-written `impl Equatable` is compared by it, and every other value
structurally, with no Nomi call per element. Float equality is reflexive
(§4 *Float Special Values*), so `List.contains([Float.nan()], Float.nan())` is
`True` and `List.contains([0.0], -0.0)` is `True`, as for a `Set` or a `Map`
key. For repeated lookups in a `List`, `Vector` or `Bytes`, build a `Set` once.

A generic function takes any implementor with a bound:

```nomi
fn all_present<C, T>(c: C, wanted: List<T>) -> Bool where C: Contains<T> {
    Iter.all(wanted, &(&1 in c))
}
```

`all_present("a word", ["a", "word"])` takes String's impl at `String`, and
`all_present("a-b", ['-'])` its impl at `Codepoint`: the bound's `T` is solved
from `wanted`, and that chooses the impl.

### Struct Field Access

The `.` operator accesses struct fields. Returns the field's value directly.

```nomi
user = users.new("Alice", 30)

name = user.name // "Alice"
```

Chained access for nested structs:

```nomi
city = user.address.city
```

Tuple field access by index:

```nomi
pair = #(1, "hello")

x = pair.0 // 1

y = pair.1 // "hello"
```

Where a function is expected, `.name` with nothing before the dot is a function that reads the field (`users |> Iter.map(.name)`); see §4 *Enums (Algebraic Data Types)* Field Accessors.

`.` is also used for qualified names (`users.new`, `Iter.map`), but the compiler distinguishes between qualification and field access by context — a qualifier is resolved at compile time, field access is a runtime operation.

Struct fields are always snake_case — there is no per-field visibility. Field access is controlled by the struct's visibility.

### Calling Convention

A file's public functions are called through its file API object:

```nomi
user = users.new("Alice", 30)

name = users.full_name(user)
```

Pipes thread a value through a sequence of qualified functions as the first argument:

```nomi
id
|> users.get()?
|> users.validate()
|> users.save()?
```

No methods. Behavior is defined as functions in files, inherent `impl Type { ... }` blocks, interface impl blocks, or interfaces, and every call is a *qualified prefix call*, never a value-dot `x.func()`. The qualifier is the name before `.`, and it names a file, a type, an interface, or a bounded type parameter.

A file-level function is qualified by its file (`io.print(x)`, `timer.sleep(d)`). A function declared in an `impl` block is qualified by its owner: an inherent function by its type (`String.trim(s)`, `Duration.seconds(1)`), an interface implementation function by the implementing type (`User.to_string(x)`) or by the interface (`Display.to_string(x)`). File qualification never reaches into an `impl` block: `users.to_string(u)` is an error that names the owner (`file 'users' has no member 'to_string': it implements Display for User, so call it as User.to_string(...) or Display.to_string(...)`).

In an interface-qualified call, the implementation is selected for the concrete type bound to `self` by the call arguments, or by an explicit target type argument for functions such as `FromJson.from_json<User>(json)`. This is more verbose than `x.func()`, but it buys three things:

1. **Clear member surface** — the qualifier tells you what you're looking through: `users.create(x)` names a function in the `users` file API; `Display.to_string(x)` names the contract a function satisfies; `String.trim(s)` names the type that owns it. Value-dot method syntax like `x.to_string()` hides that surface.
2. **No collision risk** — when a single type implements two interfaces that share a function name, the interface qualifier disambiguates (see §12); file and type qualifiers keep same-named functions distinct.
3. **Pipes already handle chaining** — method syntax primarily exists for fluent chaining (`x.area().to_string()`), but pipes serve the same purpose: `x |> Shape.area() |> Display.to_string()`. Having both would be redundant.

```nomi
// users.nomi
pub struct User {
    name: String
    age: Int
}

pub fn create(name: String, age: Int) -> User {
    ...
} // file-level function — called as users.create(...)

impl Display for User {
    fn to_string(user: User) -> String {
        ...
    } // implementation function — called as User.to_string(...) / Display.to_string(...)
}
```

Like Rust's `impl Trait for Type`, Nomi attributes an interface's functions to a type explicitly with an `impl Display for User { ... }` block (see §12). The difference is at the *call site*: Rust's `user.to_string()` hides the interface behind value-dot method syntax, whereas Nomi has no methods at all. The interface function is reached by a qualified call — type-qualified (`User.to_string(my_user)`) or interface-qualified (`Display.to_string(my_user)`).

### Pipe Operator

Left-to-right piping with `|>`. A stage is a call, and the piped value fills its **first argument**. To put the value anywhere else, apply a capture to it with `then` (*The `then` stage* below):

```nomi
// a call stage: the value fills the first argument
[1, 2, 3] |> Iter.filter(fn x -> x > 2)

// a capture applied to the value, which is its `&1`
10 |> then &divide(100, &1)

// `&1` may be a named argument
"7" |> then &String.pad_start(width: 3, s: &1)

// works with case — piped value becomes the match target
value
|> case transform() {
    Some(x) -> x
    None -> default
}
```

A pipe fills the first argument only. An `&N` in a call stage is outside
every capture, so `x |> divide(100, &1)` is the error `` `&1` is a capture's
parameter: write the function as `&(...)` or `&f(...)` ``, whose help says
`` a pipe fills the first argument; write `|> then &divide(100, &1)` ``. In
a `then` stage the capture's `&1` is the piped value wherever it stands,
positional or named, and as often as it is written, computed once: `x |>
then &connect(port: &1, "localhost")` is `connect("localhost", port: x)`,
and `n |> then &add(&1, b: &1)` is `add(n, b: n)` (§7, *Captures*).

**A stage is a call.** `x |> f()` is `f(x)` and `x |> f(a)` is `f(x, a)`:
the pipe inserts its value into the call that follows it. A name without
parentheses is a function reference wherever it stands, as in
`Iter.map(xs, io.print)`, so it is not a stage. `x |> f`, `x |> io.print`,
`x |> Ok` and `x |> Shape.area` are errors that name the call to write
(`` a pipe stage is a call: write `io.print()` ``), and the language server
offers a quick fix that appends the `()`. A `.Variant` stage is a call
written through its enum (`x |> Shape.Dot()`), since a bare `.Variant`
stage cannot see its enum (§4 *Enums (Algebraic Data Types)*). The stages that are not calls are the
`then` and `tap` stages and the keyword stages below.

**A stage that does not take the piped value is the error.** It is reported
at the stage and names the argument the value fills: `` `String.pad_start`
takes a String as its first argument, but the pipe passes a Fahrenheit ``,
with a note at the expression the value comes from. A `then` stage's
partial capture that does not take the value at its `&1` is reported the
same way, at the `&1`: `` `label` takes a String as its second argument ``,
or, for a named `&1`, the parameter (`` `label` takes a String as `text`,
but the pipe passes an Int ``). When the value's type implements `Display` and the stage takes a
`String`, the help says to add `|> Display.to_string()` before the stage, and
the language server offers a quick fix that inserts it.

**A lambda's body runs to the end of its expression,** or to the `)`, `]`,
`}` or `,` that closes the construct it stands in. A `|>` inside it belongs
to the body: `Iter.map(xs, fn s -> String.to_int(s) |> Maybe.with_default(0))`
maps each string to an `Int`, and `fn n -> n * 2 |> dbg` is a lambda whose body
ends in `dbg`. The one exception is the lambda of a `then` or `tap` stage.

**The `then` stage:** `x |> then fn v -> body` applies the lambda to the piped
value, as `(fn v -> body)(x)` would, and `x |> then &f(a, &1)` applies the
capture, as `(&f(a, &1))(x)` would. `then` is followed by the lambda or the
capture itself; anything else after it (`x |> then f`) is the parse error
`` `then` takes a lambda or a capture: write `then fn v -> ...` or `then &f(&1)` ``,
and the same holds for `tap`. The function takes one parameter, the piped
value: a lambda's may be a destructuring pattern (`then fn #(a, b) -> a +
b`), and a capture's is `&1` (`then &add(&1, &2)` is `` the function
expected here takes one argument; `&2` names a second ``). A capture ends
with its body, so `10 |> then &divide(100, &1) |> dbg` divides and then
prints. A lambda's body ends at the next `|>` of the pipeline, so the
stages after it stay in the pipeline:

```nomi
total =
    orders
    |> Iter.filter(.is_paid)
    |> then fn paid -> Iter.count(paid) * 100 / Iter.count(orders)
    |> dbg
```

Braces keep a pipe inside the body:
`|> then fn v -> { v |> Iter.filter(.is_paid) |> Iter.count() }`. A parameter of a
bare `then` body used in a later stage is an error that says where the body
ended. A lambda is not a stage without `then`: `xs |> fn n -> n * 2` is the error
`` a lambda is not a pipe stage: write `then fn n -> ...` ``, and the language
server offers a quick fix that inserts the `then`. A capture is not a
stage without `then` either: `x |> &f(&1)` is `` a capture is not a pipe
stage: write `then &f(&1)` ``. `then` is a reserved word and stands only
after `|>`. `nomi fmt` puts each stage of a pipeline with a `then` lambda on
its own line; a `then` capture, which ends with its body, does not move the
pipeline off one line.

`then?` is a `then` stage followed by a `?`: `text |> then? fn t ->
parse(t, 16)` and `text |> then? &parse(&1, 16)` apply the function and
propagate an `Err` or `None` in its result (§11 *Propagating with `?`*). A
`?` at the end of the lambda's body belongs to the body and exits the
lambda, as in any lambda.

**The `tap` stage:** `x |> tap fn v -> body` runs the lambda on the piped value
for its effect and passes the value on unchanged, and so does `x |> tap
&io.print(&1)` with its capture. The value is computed once, and the
function runs exactly once, at that point in the pipeline:

```nomi
import std/io

fn main() {
    shout =
        "go north now"
        |> String.words()
        |> tap fn words -> io.print("got ${Iter.count(words)} words")
        |> Iter.map(String.uppercase)
        |> String.join(" ")

    io.print(shout)
}
```

This prints `got 3 words`, then `GO NORTH NOW`. The lambda is a `then`
lambda in every other way: it takes one parameter, which may be a
destructuring pattern; its bare body ends at the next `|>`, and braces keep a
pipe inside it. `tap` is a reserved word and stands only after `|>`. `tap?`
is the error `` `tap` passes its input on unchanged, so there is no result
for a `?` to propagate ``, whose help says to handle the failure inside the
lambda or use `then?` to replace the value.

The lambda must return `Unit`, because the stage discards its result. A body
whose value is not `Unit` is the error `` `tap` passes its input on unchanged,
so its lambda must return Unit; got Int ``, whose help says to use `then` to
replace the value. A body may end in a `dbg` observation (`tap fn v -> dbg v`), as
a `Unit` function body may. A `?` and `return` inside the lambda exit the
lambda, as they do in any lambda, so a body that uses `?` answers a
`Result` or a `Maybe` and is rejected: handle the failure inside the body, or
use `then?`. `nomi fmt` stacks a pipeline with a `tap` lambda as it does one
with a `then` lambda.

**A `?` after a stage** propagates that stage's `Err` or `None` and passes
the value inside on to the next stage (§11 *Propagating with `?`*):

```nomi
id
|> User.get()?
|> User.profile()
```

**Keyword stages:** `dbg`, `if` and `case` consume one pipe value. They can be
bare stages, or they can prefix the single call stage that computes their
operand, condition or scrutinee:

```nomi
status
|> if Status.is_ready() { "go" } else { "wait" }

input
|> case parse_id() {
    Ok(id) -> id
    Err(_) -> 0
}
```

`input |> case parse_id() {` and `input |> parse_id() |> case {` are the same
program, and `nomi fmt` keeps whichever was written. The arms or branches sit
one indent in from the line the `|>` is on.

Assertions wrap the pipeline from the head rather than sitting at the tail:

```nomi
assert message
    |> String.contains("ready")
```

**Debugging pipes:** `dbg` prints a source-located Debug rendering and returns
the value, so you can insert it anywhere in a pipe chain without breaking the
flow:

```nomi
users
|> Iter.filter(.active)
|> Iter.to_list()
|> dbg // prints the filtered list, passes it through
|> Iter.map(.name)
|> Iter.to_list()
```

`dbg expr` works in expression position too. It uses the same universal
`Debug` rendering as `io.inspect`, but includes the source expression and line
number in its output. A parenthesized `dbg expr` is the value of `expr`, not
a pipe stage, so `x |> (dbg 1)` is an error whose help names `|> dbg`.
Because `dbg` is development-only instrumentation, the
LSP reports it as a warning, and `nomi build` refuses a program with a `dbg`
anywhere in its files, reached or not, so it does not ship. `nomi check`,
`nomi run`, `nomi test` and the REPL accept and run it. The refusal lists each
`dbg` with its operand on one line, cut after 40 characters, or `|> dbg` for
the pipe stage:

```text
nomi build: 2 dbgs remain:
  main.nomi:12:5 dbg total
  report.nomi:30:8 |> dbg
```

`io.inspect(value)` remains the ordinary file-level function for explicitly
printing a Debug rendering as a `Unit`-returning side effect.

### Block Expressions

Braces `{ }` form block expressions. The last expression in a block is its value. This is consistent with function bodies, `case` branches, and `if/else` — all of which are already blocks.


```nomi
result = {
    x = compute()
    y = transform(x)
    x + y
}
```

Blocks work anywhere an expression is expected:

```nomi
// in a function argument
do_something(
    {
        a = parse(input)
        transform(a)
    }
)

// in a pipe
{
    config = load_config()
    build_query(config)
}
|> execute()
```

Bindings inside a block are scoped to that block — they don't leak into the enclosing scope. This holds for every block: an `if` or `else` arm, a `case` arm, a bare `{ }`, a lambda body, a `concurrent { }` body. A binding inside a block that shadows an outer name hides it until the block ends, and a read after the block reads the outer binding. So an inner binding nothing in its block reads is the unused-binding error (`binding 'total' is never read`), like any other.

A block whose last statement is a binding has the value `Unit`. A `_` binding may end a block whose value is not used.

Expressions, patterns and types nest at most 256 levels deep: blocks, parentheses, list, vector, set, map, tuple and struct literals, lambdas, `if` bodies, unary operators, interpolations and type arguments each add a level, and a chain of binary operators, `|>` stages or `else if` arms does not. Deeper nesting is a parse error at the first token past the limit (`nesting deeper than 256 levels`).

### If/Else

Expression-based conditionals. No parentheses around the condition. `else` is required when the body returns a non-`Unit` value. When the body returns `Unit`, `else` can be omitted (implicitly evaluates to `Unit`).

```nomi
label = if x > 0 { "positive" } else { "negative" }
```

An `if` condition can also be a one-off refutable pattern match:

```nomi
label = if Some(name) = maybe_name {
    name
} else {
    "unknown"
}
```

The pattern bindings are visible only in the then branch. If the pattern does
not match, the else branch runs; without an else branch the expression evaluates
to `Unit`, like any other `if` without `else`.

The pattern must be able to fail. One that matches every value of the value's
type (a name, `_`, a tuple of names, a distinct type or struct destructure, a
single-variant enum) tests nothing, and is the error `this pattern always
matches a value of type Int, so the `if` has nothing to test; bind it on its
own line with `pattern = value``. `if x = 0` binds a new `x` to 0; when an `x`
of the value's type is already in scope, the help says to write `if x == 0` to
compare it.

`else if` for a few branches:

```nomi
if x > 0 {
    "positive"
} else if x == 0 {
    "zero"
} else {
    "negative"
}
```

The branches of an `if`, like the arms of a `case`, have one type: the value is one of them, and the code after it reads either. Two different types are the error `if/else branch type mismatch: then is Range<Int>, else is List<Int>`, with the joins below as the exceptions: a concrete type beside an interface it implements is the interface, and a type beside an enum that `embeds` it is the enum.

Two different `Iter` types, such as a `Range` and the `List` that `Iter.reverse` returns, join as `Iter<T>` only where the value's type is written as one: a binding's annotation, a parameter's type or a function's declared result. A pipe's head is its first stage's first argument, so `if up { 1..4 } else { [3, 2, 1] } |> Iter.count()` joins at `Iter.count`'s `Iter<T>` parameter as `Iter.count(if up { 1..4 } else { [3, 2, 1] })` does. Each branch's value is then viewed as that `Iter`:

```nomi
fn in_order(values: Range<Int>, descending: Bool) -> Iter<Int> {
    if descending {
        Iter.reverse(values)
    } else {
        values
    }
}
```

Without a written `Iter<T>` the mismatch stands, and its help names the element and the annotation that joins them: ``both are an Iter<Int>, and two kinds of Iter join only where the value's type is written as one: annotate it `: Iter<Int>`, or declare the function's result as `Iter<Int>` ``. The join is not inferred: an unannotated `if` keeps its branches' concrete type, and the annotation is where the program gives it up.

The parser accepts `else` and `else if` rungs on a fresh line after the previous block's closing `}` (`}\nelse if ... {`) — equivalent to keeping `else` on the same line as `}`. The formatter (`nomi fmt`) normalizes every chain to the same-line `} else if` form and always splits each branch body onto its own line, so long chains read uniformly regardless of how they were written.

When the body returns `Unit`, `else` is optional:

```nomi
if should_log { io.print(msg) }
```

`return` can be used for early exit from within `if` branches:

```nomi
fn process(items: List<Item>) -> Result<Summary, String> {
    validated = validate(items)?

    if Iter.is_empty(validated) { return Ok(EmptySummary) }

    // continue processing without nesting into else
    build_summary(validated)
}
```

For many branches, `case` is cleaner:

```nomi
case {
    x > 10 -> "big"
    x > 0 -> "positive"
    x == 0 -> "zero"
    _ -> "negative"
}
```

### Ad hoc conditionals (no value)

```nomi
case {
    x == 0 -> "zero"
    x > 0 -> "positive"
    _ -> "negative"
}
```

`_` in patterns means "ignore this value."

An arm's body is one expression. A body of several statements is a block, in braces:

```nomi
case result {
    Ok(n) -> {
        io.print("got ${n}")
        n
    }

    Err(_) ->
        0
}
```

Indentation never ends an arm. A line below an unbraced body, indented deeper than its arm and not itself an arm, is the error ``this `case` arm continues on the next line; an arm with more than one statement needs braces``, whose hint shows the arm braced (``this `else` arm ...`` in a binding's `else` arms). The language server offers a quick fix that adds the braces.

A no-payload pattern (`None`, `True`, `.Point`) matches only variants that carry no data. Data-carrying variants must spell their payload explicitly — `Some(_)`, `Err(_)`, `#.Rectangle{}` — so the reader sees the shape of what the variant actually holds. A payload of a type with one value is still data: with `Ping(Unit)` or `Marked(Mark)` (for `type Mark`), the variant is built as `Signal.Ping(Unit)` and matched as `Signal.Ping(_)`, and only an `embeds` of a zero-sized type (`embeds Expired`) is written bare:

```nomi
case maybe {
    Some(n) -> n // ok — binds the inner Int (Some is a prelude variant, bare)
    Some(_) -> 0 // ok — explicit "ignore the payload"
    None -> -1 // ok — None has no data
}

case result {
    Ok(v) -> v
    Err -> 0 // error: Err carries data; use Err(_) or Err(name)
}
```

For ad hoc conditionals (without a value), each arm's condition is a Bool expression (`x + 1 -> ...` is the error `case condition must be Bool, got Int`), and a `_` catch-all is always required since the compiler cannot prove boolean conditions are exhaustive:

```nomi
// error: non-exhaustive case: add a `_` arm
case {
    x > 0 -> "positive"
    x == 0 -> "zero"
}

// correct
case {
    x > 0 -> "positive"
    x == 0 -> "zero"
    _ -> "negative"
}
```

## 9. Statements and control flow

### Statements and the Unit rule

- Non-final expression statements must return `Unit` unless they are `dbg` observations. A value-producing expression that appears before the block's final expression is rejected because its result would disappear silently. Bind intentional discards with `_ = expr`; use `dbg expr` or `expr |> dbg` when the point is temporary observation.
- The final expression of a body whose return type is `Unit`, written or omitted, may be a `dbg` observation too: `dbg expr`, or a pipe whose last stage is `|> dbg`. The value `dbg` passes through is discarded and the body returns `Unit`. `dbg` itself still answers its operand, so a `dbg` ending a body of any other return type is that body's value. Any other final expression whose type is not `Unit` is a return type mismatch in a `Unit` body.

```nomi
import std/io

fn main() {
    total = 2 + 3
    io.print("computed")

    [1, 2, 3]
    |> Iter.map(&(&1 * total))
    |> Iter.to_list()
    |> dbg
}
```

### `break` and `continue` in Callbacks

`break` and `continue` work inside iteration callbacks — the callbacks passed to the closed, analyzer-enforced set of iteration functions: `Iter.map`, `Iter.scan`, `Iter.filter`, `Iter.take_while`, `Iter.drop_while`, `Iter.flat_map`, `Iter.iterate`, `Iter.reduce`, `Iter.map_reduce`, `Iter.each`, `Iter.find`, `Iter.any`, `Iter.all`, `Map.map_values` and `Map.map_keys`, plus `Iter.loop`. `break` or `continue` anywhere outside an iteration callback is a compiler error — there's no iteration context.

The keywords are the entire surface of the iteration control protocol. A callback's bare last expression means "here's my result for this element," `continue` means "skip this element," `break` means "stop iterating" (`break value` means "stop, producing this value"). The signal they send to the iteration function has no surface spelling: it is not a Nomi type, and there is nothing to import, construct, or pattern-match.

The `break` / `continue` / `return` keywords are valid as `case`-arm bodies, not just block statements — they unwind to the enclosing loop / lambda exactly as they do elsewhere, so a callback can dispatch with `case` and break or continue from an arm:

```nomi
Iter.loop(fn sum = 0 -> {
    case Receiver.receive(ch.receiver) {
        Some(v) -> sum + v // bare expr: next state, loop again
        None -> break sum // stop, loop value = sum
    }
})
```

**`continue`** — skip this element, never takes a value:

```nomi
// Skip inactive items
Iter.each(items, fn item -> {
    if not item.active { continue }
    process(item)
})

// Skip invalid items in reduce — accumulator unchanged
total = Iter.reduce(items, fn total = 0, item -> {
    if item.invalid { continue }
    total + item.value
})

// Skip in map — element excluded from output
names =
    Iter.map(users, fn u -> {
        if u.inactive { continue }
        u.name
    })
    |> Iter.to_list()
```

**`break`** — stop iteration, return what's accumulated so far. `break value` is `return value` *then* stop — `value` plays the same per-operation role it would as a normal callback result (the accumulator for `reduce`, the emitted element for `map`, the keep/drop decision for `filter`):

```nomi
// Buy items until budget is exceeded — don't include the one that busted it
#(cart, spent) = Iter.reduce(items, fn acc = #([], 0.0), item -> {
    #(cart, spent) = acc
    new_spent = spent + item.price
    if new_spent > budget { break }
    #([item, ..cart], new_spent)
})

// Map with early exit — include the last one, then stop
names =
    Iter.map(users, fn u -> {
        if u.is_last { break u.name }
        u.name
    })
    |> Iter.to_list()

// Stop without including current element
names =
    Iter.map(users, fn u -> {
        if u.inactive { break }
        u.name
    })
    |> Iter.to_list()
```

The other callbacks read the value the same way:

- In `find`, `any` and `all` it is the predicate's answer for this element: `break True` in `find` answers `Some` of this element, and a bare `break` answers what has accumulated, which is `None` for `find`, `False` for `any` and `True` for `all`.
- In `drop_while` it is the drop decision: `break False` emits this element and ends the sequence, and `break True` or a bare `break` ends it with nothing more.
- In `flat_map` it is this element's expansion, emitted before the sequence ends.
- In `Map.map_values` and `Map.map_keys` it is this entry's new value or key; `continue` leaves the entry out, and a bare `break` keeps the entries made so far.
- In `scan` it is this element's new state, yielded before the sequence ends; `continue` yields nothing and keeps the state, and a bare `break` ends the sequence without yielding.
- In `map_reduce` it is this element's `#(output, next_state)`, kept before the call answers; `continue` adds no output and keeps the state, and a bare `break` answers the outputs and state so far.

**`loop`** follows the same rules:

```nomi
// continue — retry
Iter.loop(fn -> {
    case acquire_lock(handle) {
        Ok(lock) -> {
            use_lock(lock)
            break
        }

        Err(_) -> {
            timer.sleep(Duration.milliseconds(100))
            continue
        }
    }
})

// break — stop with the current state; a stateless loop's state is Unit
Iter.loop(fn -> {
    case Receiver.receive(inbox) {
        Some(Message.Shutdown) -> {
            break
        }

        Some(message) ->
            process(message)

        None -> {
            break
        }
    }
})

// break value — stop and return a value; the state carries the attempt
// count and the last result, since `break` answers the state's type
#(_, result) = Iter.loop(fn state: #(Int, Result<Data, String>) = #(0, Err("not tried")) -> {
    #(attempts, _) = state

    case fetch(url) {
        Ok(data) -> break #(attempts, Ok(data))
        Err(_) when attempts >= 3 -> break #(attempts, Err("gave up"))
        Err(e) -> #(attempts + 1, Err(e))
    }
})
```

## 10. Patterns

`case` keyword with `->` arrows. Two forms:

### Matching on a value (destructuring)

```nomi
case shape {
    #.Circle{r} -> 3.14 * r * r
    #.Rectangle{w, h} -> w * h
    .Point -> 0
}
```

Variant patterns use the dot-leading form (`.Circle`) or the fully-qualified form (`Shape.Circle`). A bare variant prefix (`Circle`, `#Circle{radius}`, `Items[x, y]`, `%Named{"k" => v}`) is accepted only for a prelude variant or one an owner selector imported (`import shape.Shape.{Circle}`, or an alias it binds), and is rejected otherwise.

The qualifier of the fully-qualified form must name the scrutinee's enum (or a module-qualified or imported spelling of it): an unknown name is an error (`C6lor.Blue`: `unknown type "C6lor"`), and so is another type, even one with a variant of that name (`Mood.Blue` against a `Color`). The dot-leading prefix resolves against the scrutinee's enum type, by the same outside-in walk described in §4's *Variant Resolution* subsection, with the case's scrutinee as the determining position. Prelude variants (`Ok`, `Err`, `Some`, `None`, `True`, `False`) stay bare in patterns, as everywhere else.

A literal pattern (`3`, `-1`, `2.5`, `1.50d`, `"a"`, `'a'`) has its literal's type, and the value it is matched against must have that same type, at any depth: a `case` arm, a variant payload, a tuple element, a struct field, a list or vector element, a set element, a map value, an `assert` pattern or a binding's `else` pattern. A literal never converts, so `case n { "a" -> ... }` over an `Int` is the compile error `pattern "a" is a String, but the value is an Int`, and `3` does not match a `Float` (write `3.0`).

### Pattern Matching

Patterns inside a `case` arm use the dot-leading form `.Variant` or the fully-qualified form `Shape.Variant`. Bare variant names are rejected for non-prelude variants — the rule is symmetric with construction. The dot-leading form is the idiomatic choice; qualified is the disambiguation/explicit alternative.

```nomi
case shape {
    #.Circle{radius} -> radius * radius * 3.14
    #.Rectangle{width, height} -> width * height
    .Point -> 0.0
}

case err {
    #.HttpError{status, retryable: True} -> retry(status)
    #.HttpError{status, message} -> log(message)
    .Timeout -> retry_later()
    .ConnectionRefused -> fail()
}
```

Qualified pattern forms (`#Shape.Circle{radius} -> ...`) are also accepted when disambiguation is wanted or when the reader prefers the explicit form. Prelude variants (`Ok`, `Err`, `Some`, `None`, `True`, `False`) stay bare via the prelude scope export and are not rewritten through the dot-leading rule.

### Struct Destructuring

Partial matching — only specify the fields you care about. Field punning works here too — `#User{name}` binds the field value to a variable called `name`:

```nomi
case user {
    #User{name: "Alice"} -> "found Alice"
    #User{name, age} when age > 18 -> "adult: ${name}"
    #User{age} when age > 18 -> "adult"
    _ -> "minor"
}

// mix punning and explicit binding
case user {
    #User{name, age: user_age} -> "${name} is ${user_age}"
}

// type name optional when not matching enum variants
case user {
    #{name, age} when age > 18 -> "adult: ${name}"
    _ -> "minor"
}
```

A written type name must name the value's struct, directly or through a `typealias`; any other name is a compile error at the pattern. A typed pattern does not match an anonymous struct: `#User{name} = #{name: "Ada"}` is an error, and `#{name} = #{name: "Ada"}` destructures it.

A struct pattern names each field at most once: `#User{age: 1, age: a}` is the error `field 'age' is given twice in this User pattern`, at the second `age`, and an anonymous one says `this struct pattern`. A punned repeat (`#User{age, age}`) also binds `age` twice, which is the pattern error below.

### Distinct Type Destructuring

Distinct types over tuples, maps, vectors and sets mirror their construction syntax: the named literal pattern (`#Pair(a, b)`, `%Kvs{...}`, `#Path[...]`, `%Tags[...]`) and the call-form pattern (`Pair(#(a, b))`, `Kvs(%{...})`) are both accepted. Pick whichever matches how the value was built:

```nomi
type Pair #(Int, String)
type Kvs Map<String, Int>

p = #Pair(1, "hello")

kv = %Kvs{"a" => 1, "b" => 2}

// tuple-distinct: the named tuple pattern or the call form
case p {
    #Pair(a, b) -> "${a}, ${b}" // equivalent to Pair(#(a, b))
    Pair(#(a, b)) -> "${a}, ${b}" // call-form — same effect
}

// map-distinct: the named map pattern or the call form
case kv {
    %Kvs{"a" => v} -> v // named map pattern
    Kvs(%{"b" => v}) -> v // call-form
}
```

For a tuple-distinct, `Pair(a)` binds the entire inner tuple to `a`: the call form takes one value, the tuple. The flat pattern `Pair(a, b)` is the error ``Pair takes one value, its tuple #(Int, String); a pattern takes it apart with `#Pair(...)` ``. Use `#Pair(a, b)` to take the tuple apart.

### List Destructuring

Lists can be destructured in patterns using `..` to spread the tail after a comma-separated head list, and elements after the `..` match the list's last elements:

```nomi
case items {
    [] -> "empty"
    [only] -> "just ${only}"
    [first, ..rest] -> "first is ${first}, ${Iter.count(rest)} more"
}

// multiple fixed elements
case args {
    ["--port", value, ..rest] ->
        parse_rest(rest, port: String.to_int(value) |> Maybe.with_default(8080))

    ["--verbose", ..rest] ->
        parse_rest(rest, verbose: True)

    [_, ..rest] ->
        parse_rest(rest)

    [] ->
        config
}

// nested destructuring
case grid {
    [[first, ..], ..] -> first // first element of first row
    _ -> default
}

// the last element, and the elements between the first and the last
case lines {
    [.., "}"] -> "closed"
    ["graph {", ..body, "}"] -> "a graph of ${Iter.count(body)} lines"
    _ -> "open"
}
```

A bare `..` ignores the tail (`[first, ..]`), as in a vector pattern. `.._` is the parse error ``write `..` to ignore the rest of a list pattern, not `.._` ``; a labeled discard such as `.._rest` names the tail without binding it, as `_word` does. Note: structs don't need a spread — partial matching is already the default (see Struct Destructuring above).

- **One `..`, anywhere among the elements.** Elements before it match from the front and elements after it from the end. After it comes a pattern for the rest, which is a `List`, or nothing. With elements after it, the rest is a name or nothing (`[first, ..mid, last]`, `[1, .., 9]`), and anything else is the parse error ``a list pattern's `..` takes a name or nothing when elements follow it``. A second `..` is the parse error ``a list pattern takes one `..` ``.
- **A rest at the end shares the list's cells.** `[x, ..rest]` takes no copy, so a recursive walk over it is linear.
- **Elements after the `..` walk the list.** A List is cons cells that know their length, so reaching its last elements takes one walk to them, and a name for the rest before them (`..mid`) is a copy of those elements, made in one more walk. `[first, .., last]` is linear in the list's length, where `[first, ..rest]` reads two cells.

List patterns are refutable — a `_` catch-all or `[]` base case is required for exhaustiveness. Coverage counts the elements after the `..` as a vector pattern's are: `[]`, `[_]` and `[_, .., _]` cover every list, while `[1, .., 3]` can fail, so as a binding it takes an `else` and alone in a `case` it is ``non-exhaustive case on List<Int>: missing []``.

### Vector Destructuring

A vector pattern is written as a vector literal is, `#[...]`, and takes a vector apart as a list pattern takes a list, from either end. Elements before the `..` match from the front, elements after it from the end, and the `..` stands for everything between them:

```nomi
case v {
    #[] -> "empty"
    #[only] -> "just ${only}"
    #[first, .., last] -> "${first} to ${last}"
}

// a head and the rest
case v {
    #[x, ..rest] -> x + sum(rest)
    #[] -> 0
}

// heads, the middle and a tail
case v {
    #[a, ..mid, z] -> #(a, mid, z)
    _ -> #(0, #[], 0)
}

// the first two, ignoring the rest; exactly two
case v {
    #[a, b, ..] -> a + b
    _ -> 0
}

case v {
    #[a, b] -> a + b
    _ -> 0
}
```

- **One `..`, anywhere among the elements.** It is followed by a name, which binds the elements between the heads and the tails as a `Vector`, or by nothing. A second `..` is the parse error ``a vector pattern takes one `..` ``, `.._` is ``write `..` to ignore the rest of a vector pattern, not `.._` ``, and anything else after it is ``the rest of a vector pattern is a name or nothing``.
- **Without a `..`, the pattern matches only vectors of its length.** `#[a, b]` matches a two-element vector, and `#[]` the empty one.
- **The rest shares the vector's storage.** Binding it takes no copy, so a recursive walk over `#[x, ..rest]` is linear.
- **Coverage is by length, as a list's is**: `#[]` and `#[x, ..rest]` cover every vector, and `#[]` with `#[x]` is ``non-exhaustive case on Vector<Int>: missing #[_, _, ..]``. `#[..all]` covers every vector. Elements after the `..` are tested against the vector's last elements: `#[]`, `#[_]` and `#[_, .., _]` cover every vector, while `#[1, .., 3]` can fail, so as a binding it takes an `else` and alone in a `case` it is ``non-exhaustive case on Vector<Int>: missing #[]``.
- **Elements are patterns** and nest as any pattern does: `#[#(n, s), ..]`, `#[Some(x), ..]`, `#[] or #[_]`, `#[4, ..] as v`. A vector pattern stands in a `case` arm, `if Pattern = expr`, a binding with `else` and `assert Pattern = expr`. It is refutable, so as a parameter pattern it is the error `refutable pattern in parameter`, as a list pattern is.
- **A type built on a vector names itself after the `#`**, as its literal does: `#Path[a, .., z]` takes a `type Path Vector<Int>` apart, and `#.Items[x, ..]` a vector-payload variant.
- A vector pattern over a value that is not a vector is the error `vector pattern requires a vector, got Set<String>`.

### Map Destructuring

Maps can be destructured in patterns using the same `%{key => pattern}` syntax as map construction. A key is an ordinary expression evaluated in the branch scope, exactly like a map-construction key. So **any keyable value matches** (variants, tuples, lists, structs, distinct types, …), not just scalar literals, and computed keys are allowed (`%{x => v}` matches the entry whose key equals the current value of `x`).

A key sees the names in scope before the pattern, never a name the pattern itself binds: after `a = "host"`, `%{"mode" => a, a => b}` looks up `"host"` for `b` and binds the mode's value to `a`. Matching is partial: extra keys in the map are ignored (consistent with struct patterns):

```nomi
config = %{"host" => "localhost", "port" => 8080, "debug" => True}

case config {
    %{"debug" => True, "port" => p} -> "debug on port ${p}"
    %{"port" => p} -> "port ${p}"
    _ -> "no port"
}

// literal value matching
case headers {
    %{"content-type" => "application/json"} -> parse_json(body)
    %{"content-type" => ct} -> parse_other(ct, body)
    _ -> Err("no content type")
}

// integer keys
case grid {
    %{0 => first_row} -> first_row
    _ -> []
}

// wildcard values — check key exists without binding
case env {
    %{"DATABASE_URL" => _} -> "db configured"
    _ -> "no db"
}

// non-literal keys: any keyable value, including computed ones
case scores {
    %{#(1, 2) => v} -> v // tuple key
    %{Color.Red => v} -> v // variant key
    %{target => v} -> v // computed — matches the entry equal to `target`
    _ -> 0
}
```

A map pattern is refutable. Whether a key is present is data the program does
not control, so a missing key is a pattern that does not match, never a trap
(§11 *Traps, `Maybe` and `Result`). In a `case` arm the next arm is tried, and
`if Pattern = expr` takes its `else` branch. A map pattern never matches every
map, so a `case` over a map needs a `_` arm (`` non-exhaustive case: add a `_` arm ``).

In a binding, a map pattern takes an `else` as `Some(x) = maybe` does (§10
*Bindings with `else`*). A map pattern has no single payload a fallback could
stand in for, so every path through the `else` leaves:

```nomi
fn address(config: Map<String, String>) -> String {
    %{"host" => host, "port" => port} = config else { return "no address" }

    "${host}:${port}"
}

fn port_of(config: Map<String, Int>) -> Int {
    %{"port" => port} = config else {
        %{"fallback" => fallback} -> return fallback
        _ -> return 80
    }

    port
}
```

Without `else`, `%{"port" => port} = config` is the error `` this pattern can fail
to match a value of type Map<String, Int>; add `else { ... }` to handle a value
it does not match, or match it with `case` or `if Pattern = expr` ``, with the
help `` a map pattern does not match a map that lacks one of its keys. Handle a
missing key with `else { ... }`, or read one key with `Map.get`, which returns
a `Maybe` ``. In a test, `assert %{"port" => port} = config` fails the assertion
when a key is missing and binds `port` when none is.

A map pattern that names the same constant key twice (`%{"k" => a, "k" => b}`) is a compile error at the second key, `` key `"k"` is given twice in this map pattern; match its value once ``, by the rule for map literals (§3 *Repeated keys*). Keys equal only at run time (`%{target => a, other => b}`) both look up the one entry, and both patterns must match its value.

### Set Destructuring

A set pattern is written as a set literal is, `%[...]`, and tests membership as a map pattern tests keys. Each element is an expression, evaluated in the scope before the pattern, and the set must hold its value. A `..` at the end lets the set hold other elements too, and a name after it binds them:

```nomi
fn role(s: Set<String>) -> String {
    case s {
        %["admin", ..rest] -> "admin and ${Set.size(rest)} more"
        %["user", ..] -> "user"
        %[] -> "nobody"
        _ -> "other"
    }
}

who = "user"

case roles {
    %[who, ..others] -> others // the current value of `who`
    _ -> %[]
}

// without `..`: exactly these elements
case s {
    %[1, 2] -> "both"
    _ -> "other"
}
```

- **An element is a value to look up, never a place to bind.** `%[_, ..]` is the error ``an element of a set pattern is a value to look up, not a place to bind: `_` names no value; `..` matches the other elements``, and an element naming nothing in scope, `%[role, ..]`, is ``an element of a set pattern is a value to look up, not a place to bind: `role` is not in scope, and `..role` binds the other elements``.
- **The `..` comes last**: `%[..rest, 1]` is the parse error ``set pattern `..` must be the last element``.
- **A constant element is named once.** `%["a", "a", ..]` is ``element `"a"` is given twice in this set pattern; test it once``. Each element is checked against the set's element type (`set pattern element type mismatch: expected String, got Int`), and a set pattern over a value that is not a set is `set pattern requires a set, got Vector<Int>`.
- **A set pattern never covers every set.** A `case` over a set needs a `_` arm (`` non-exhaustive case: add a `_` arm ``). A binding takes an `else`, and since a set pattern has no single payload, every path through it leaves. Without one, `%["admin", ..rest] = s` is the error `` this pattern can fail to match a value of type Set<String> ``, with the help `` a set pattern does not match a set that lacks one of its elements. Handle that with `else { ... }`, or test one element with `Set.contains` ``.
- **A type built on a set names itself after the `%`**: `%Tags["a", ..others]` takes a `type Tags Set<String>` apart.

### String Prefix Patterns

Strings can be destructured in patterns using `+`, the same operator used for string concatenation. Just as `#User{name: n}` in a pattern destructures what `#User{name: "Alice"}` constructs, `"prefix" + rest` in a pattern destructures what `"prefix" + rest` would concatenate. Construction and destructuring use the same syntax.

Only prefix matching is supported — the left side must be a string literal without interpolation, and the right side a name. `+` prefix patterns are string-only — lists use `..` for destructuring (see List Destructuring above). A string prefix pattern is always refutable (the string may not match the prefix), so it stands where a refutable pattern may: a `case` arm, a pattern `if`, a binding with `else`, or nested inside another pattern (`Some("/users/" + id)`). A plain binding (`"/" + rest = path`) is an error.

The match compares bytes: the pattern matches when the string begins with the literal's bytes, and the name binds the rest, so the string is exactly `literal + rest`. The rest may be empty, and it may begin with a combining mark that follows the literal's last codepoint (`"e" + rest` against `"e\u{301}"` binds `"\u{301}"`).

```nomi
case path {
    "/reports/" + id -> handle_report(id)
    "/users/" + id -> handle_user(id)
    "/health" -> handle_health()
    _ -> not_found()
}
```

A `_` catch-all is always required since the compiler cannot prove string prefix patterns are exhaustive.

### Guards

Use `when` to add a condition to an arm. The arm runs when its pattern matches and the guard is `True`; otherwise matching continues with the next arm:

```nomi
case shape {
    #.Circle{r} when r > 10.0 -> "big circle"
    #.Circle{r} when r > 0.0 and r < 100.0 -> "valid circle"
    #.Circle{r} or #.Square{r} -> "has radius ${r}"
    _ -> "other"
}
```

A guard is a Bool expression: `n when n + 1 -> ...` is the error `` `when` guard must be Bool, got Int ``. In a guard, `or` is the boolean operator: `#.Circle{r} when r < 1.0 or r > 9.0 -> ...`.

### Alternatives: `or`

`A or B` is a pattern that matches a value either `A` or `B` matches. One arm then handles values of several shapes with one body:

```nomi
import std/io

enum Shape {
    Circle {r: Float}
    Square {side: Float}
    Rect {w: Float, h: Float}
    Point
}

fn describe(shape: Shape) -> String {
    case shape {
        #.Circle{r} or #.Square{side: r} when r > 10.0 -> "big, ${r} across"
        #.Circle{r} or #.Square{side: r} -> "${r} across"
        #.Rect{w: 0.0} or #.Rect{h: 0.0} or .Point -> "flat"
        #.Rect{w, h} -> "${w} by ${h}"
    }
}

fn closer(text: List<Codepoint>) -> String {
    case text {
        [')' or ']' or '}' as c, ..rest] -> "${c} closes, ${Iter.count(rest)} left"
        _ -> "no closer"
    }
}

fn main() {
    io.print(describe(#Shape.Circle{r: 12.0})) // big, 12.0 across
    io.print(describe(#Shape.Square{side: 2.0})) // 2.0 across
    io.print(describe(#Shape.Rect{w: 0.0, h: 3.0})) // flat
    io.print(describe(#Shape.Rect{w: 2.0, h: 3.0})) // 2.0 by 3.0
    io.print(closer([']', 'x'])) // ] closes, 1 left
}
```

The rules:

- **Every alternative binds the same names, each at one type.** `#.Circle{r} or #.Square{side: r}` binds `r` from whichever alternative matched. A name one alternative lacks is the error ``` `r` is bound by `#.Circle{r}` but not by `.Point`; every alternative of an `or` pattern must bind the same names ```, and a name bound at two types names both: ``` `v` is an Int in `.N(v)` but a String in `.S(v)`; a name an `or` pattern binds has one type in every alternative ```. A discard name (`_`, `_rest`) binds nothing and need not appear in every alternative.
- **A name an `or` pattern binds is one binding.** It is read, renamed and reported unused as one, and go-to-definition shows each alternative's site.
- **Alternatives are tried left to right**, and the first that matches binds the names.
- **`or` nests** inside any pattern that holds subpatterns: a variant's payload (`Some(.Equilateral or .Isosceles)`), a tuple element (`#(0, x) or #(x, 0)`), a struct field (`#P{kind: .A or .B, n}`), a list or vector element (`[')' or ']' as c, ..rest]`, `#[0 or 1, ..]`) and a map value (`%{"k" => 1 or 2}`). Alternatives may be literals of any type a literal pattern takes (`1 or 2 or 3`, `"yes" or "y"`, `'a' or 'b'`).
- **`or` binds looser than every pattern construct but `as`.** `A or B as x` names the whole value whichever alternative matched (*Naming the Whole Match*). Parentheses group: `(.A(n) as a) or (.B(n) as a)` names each alternative's value, and `.A(n) as a or .B(n)` is the parse error ``` an `as` names the whole `or` pattern, so it goes after the last alternative; to name one alternative, parenthesize it: `(P as a) or ...` ```. A parenthesized `or` among alternatives is the same pattern as without the parentheses: `(A or B) or C` is `A or B or C`.
- **A guard applies to the whole arm.** `.A(n) or .B(n) when n > 0 -> ...` matches either alternative, then tests `n > 0`. When the guard is `False`, matching continues with the next arm, not with the next alternative.
- **Coverage is the union of the alternatives.** `.Red or .Green -> ...` and `.Blue -> ...` cover a three-variant `Color` with no `_` (*Exhaustiveness Checking*).
- **`or` is allowed wherever a pattern is.** In a position that may fail (a `case` arm, `if P = v`, a binding with `else`, `assert P = v`) any alternatives do. In a position that must match every value (a binding without `else`, a parameter or lambda-parameter pattern, a test's setup pattern, a `subtests` pattern) the alternatives must together match every value of its type, by the coverage rules: `fn value(.L(n) or .R(n): Side)` over a two-variant `Side` is fine, and `fn f(.Red or .Green: Color)` is ``refutable pattern in parameter; bind the parameter and use a `case` in the body``.
- **A binding's `else` covers one variant.** A binding's `else` fallback stands in for one variant's payload (*Bindings with `else`*), so `Ok(.L(n) or .R(n)) = r else { Side.L(0) }` takes a fallback, and `.A(n) or .B(n) = e else { return 0 }`, which names two variants, must leave.
- A long `or` pattern breaks after each `or`, one alternative per line, the later alternatives indented one level.

### Naming the Whole Match: `as`

`P as name` matches the pattern `P` and also binds the whole value `P` matched to `name`. It reads a value's shape and keeps the value itself:

```nomi
import std/io

enum Kind {
    Deposit
    Withdrawal
}

struct Transaction {
    kind: Kind
    starting_balance: Int
    ending_balance: Int
}

fn describe(result: Result<Transaction, String>) -> String {
    case result {
        Ok(#Transaction{kind: .Deposit} as t) ->
            "deposited ${t.ending_balance - t.starting_balance}"

        Ok(t) ->
            "withdrew ${t.starting_balance - t.ending_balance}"

        Err(msg) ->
            msg
    }
}

fn main() {
    io.print(describe(Ok(#Transaction{kind: .Deposit, starting_balance: 10, ending_balance: 25})))
    io.print(describe(Ok(#Transaction{kind: .Withdrawal, starting_balance: 25, ending_balance: 5})))
    io.print(describe(Err("no account")))
}
```

The rules:

- **`as` binds looser than every other pattern construct.** It names everything to its left within its pattern position: `Ok(x) as r` binds `r` to the whole `Result`, `Ok(#Transaction{kind: .Deposit} as t)` binds `t` to the payload, and `"/users/" + id as path` binds `path` to the whole string. Parentheses are only grouping: `(Ok(x)) as r` is `Ok(x) as r`.
- **The name is a binding name**, snake_case, not a pattern: `P as Big`, `P as _` and `P as (r)` are parse errors (`expected a binding name after `as` in a pattern`).
- **The name's type is the type of the position the pattern sits in**: the scrutinee's type at the top of a `case` arm, the payload's type inside a variant, the element's inside a list, vector or tuple, the value's inside a map entry, the field's inside a struct pattern. `P` does not narrow it: `Ok(_) as r` over a `Result<Int, String>` binds `r` as a `Result<Int, String>`.
- **`as` never changes what a pattern matches.** `P as name` is refutable exactly when `P` is, and a `case` is exhaustive with it exactly when it is without it.
- **An `as` must add a name.** `y as x` is the error ``` `y as x` binds the same value twice; use one name ```, `P as a as b` is ``` `as a as b` binds the same value twice; use one name ```, and `_ as x` is ``` `_ as x` matches every value, as `x` does; write `x` ```.
- **A pattern binds each name once**, the `as` name included: `Some(n) as n` is the error ``` `n` is bound twice in one pattern; give each binding its own name ```, at the second `n`.
- **The name follows the rules of any other pattern name**: it is in scope in the arm's guard and body (or after the binding), may shadow an earlier binding, must be read unless it starts with `_`, and an `_name` is a discard.

`as` is allowed wherever a pattern is: `case` arms (piped ones too), `if P as name = v`, bindings and bindings with `else` (`Some(n) as m = find() else { return 0 }`), `assert P as name = v`, parameter and lambda-parameter patterns (irrefutable ones, as always: `fn total(#(a, b) as pair: #(Int, Int))`, `fn #{x, y} as p -> ...`), a test's setup pattern, and nested inside variant payloads, tuples, lists, vectors, maps and struct fields.

A binding's `else` fallback stands in for the payload of the variant the pattern names (*Bindings with `else`*), so an `as` around the whole pattern rules a fallback out: in `Some(n) as m = find() else { 0 }` the fallback supplies `n` but there is no `Maybe` to bind to `m`, and the error is the one for a pattern with no single payload. An `as` inside the payload is fine: `Ok(#(w, h) as size) = r else { #(80, 24) }` binds `size` to the fallback when `r` is an `Err`.

With `or` between patterns (*Alternatives: `or`*), `as` binds looser than `or`: `#.Circle{r} or #.Square{r} as s` names the whole value either alternative matched.

### Exhaustiveness Checking

The compiler requires all cases to be handled:

```nomi
// error: non-exhaustive match, missing None
case user.nickname {
    Some(name) -> "Hi, ${name}"
}

// error: non-exhaustive match, missing Point
case shape {
    #.Circle{r} -> r
    #.Rectangle{w, h} -> w * h
}
```

Use `_` as a catch-all when you don't need to handle every variant individually:

```nomi
case shape {
    #.Circle{r} -> r
    _ -> 0.0
}
```

Every `case` must be exhaustive: its unguarded arms together must match every value of the scrutinee's type. The compiler checks this component by component:

- `_` and a bare binding (`n -> ...`) match everything.
- An enum is covered when every variant is, and a variant is covered when the arms naming it cover its payload. `Some(Ok(_))`, `Some(Err(_))` and `None` together cover a `Maybe<Result<T, E>>`.
- A tuple, struct or distinct value is covered when its components are, taken together. `#(Some(_), _)`, `#(None, Some(_))` and `#(None, None)` cover a `#(Maybe<A>, Maybe<B>)`; a struct pattern that only binds its fields covers the struct.
- A list is covered by length: `[]` and `[head, ..tail]` cover every list, while `[]` and `[x]` miss lists of two or more. Elements after the `..` are tested against the list's last elements, so `[]`, `[_]` and `[_, .., _]` cover every list. A vector is covered the same way: `#[]` and `#[first, ..rest]` cover every vector, and so does `#[..all]`.
- A literal (`0`, `"a"`, `'x'`), a string prefix (`"a" + rest`), a map pattern or a set pattern never covers its type, since the compiler does not enumerate the values of `Int`, `Float`, `Decimal`, `String`, `Byte`, `Codepoint`, `Map` or `Set`. Where one of those decides the match, some arm needs `_` or a binding in that position.
- An `or` pattern covers what its alternatives cover together: `Some(.Red or .Green)`, `Some(.Blue)` and `None` cover a `Maybe<Color>`.
- An arm with a `when` guard never counts toward coverage.

A subject-less `case` (§8 *Ad hoc conditionals (no value)*) needs an unguarded `_` arm.

A `case` that misses something is a compile error. When the compiler can name a missing value it does: `non-exhaustive case on Shape: missing Rect` for an enum, and `non-exhaustive case on #(Maybe<Int>, Maybe<Int>): missing #(None, None)`, `non-exhaustive case on List<Int>: missing [_, _, ..]` or `non-exhaustive case on Vector<Int>: missing #[_, _, ..]` for the rest. When the only thing missing is a value no literal list can cover, as in `case #(n, n) { #(0, 0) -> "zero" }`, the error is `non-exhaustive case: add a `_` arm`.

### Type Narrowing

When pattern matching on an enum, the matched value's type is narrowed to the variant's type within that branch. A variant that has a type of its own is an `embeds` variant, so narrowing applies to embedded structs and embedded distinct types:

```nomi
fn describe(value: Shape) -> String {
    case value {
        #.Circle{radius} -> Circle.to_string(value) // value is Circle here
        #.Rectangle{width, height} -> "${width} x ${height}"
        .Point -> "Point"
    }
}
```

Inside the `Circle` branch, `value` is narrowed from `Shape` to `Circle`. You can pass it to any function expecting a `Circle`, or call `Circle`'s interface implementations on it.

- **What narrows is a name.** The matched value must be a parameter or a local binding written as a plain name (`case value`, not `case w.shape` or `case load()`). Every read of that name in the arm's guard and body is the narrowed value, lambdas created there included. A name the arm rebinds is a new binding and is not narrowed.
- **Where it narrows.** A `case` arm, and the first branch of `if Pattern = name`, whose pattern matches one `embeds` variant: `#.Circle{radius}`, `#Shape.Circle{radius: r}` and `.Id(n)` for an embedded distinct `Id` all narrow. An `as` around the pattern narrows the name as it would without the `as` (the `as` name itself keeps the type of its position, as *Naming the Whole Match* says). An `or` pattern, a struct-shaped or positional variant, the `else` branch and a binding with `else` and a piped `case` narrow nothing.

A narrowed value can still be passed to functions expecting the original enum type — a `Circle` is always a valid `Shape`.

### Bindings with `else`

A binding whose pattern can fail may be followed by `else` and a braced block that runs when the value does not match. The braces are always required.

```nomi
// A block that leaves
Some(email) = user.email else { return Err("user ${id} has no email") }

// Case arms over the value that did not match, each leaving
Ok(user) = load(id) else {
    Err(.NotFound) -> return Err("no user ${id}")
    Err(e) -> return Err("loading user ${id}: ${e}")
}

// A fallback value instead of leaving
Some(email) = user.email else { "none" }

Ok(#(width, height)) = parse_size(text) else { #(80, 24) }

// Arms mixing a fallback with leaving
Ok(port) = parse_port(text) else {
    Err(.Empty) -> 8080
    Err(e) -> return Err("bad port: ${e}")
}
```

The braces hold case arms when their first item is `pattern ->` (or `pattern when`), as a `case`'s do; otherwise they are an ordinary block.

- The right-hand side is evaluated once. If the pattern matches, its names are bound and are in scope for the rest of the enclosing block, like any binding's. They are not in scope inside the `else`, which runs because the pattern did not match.
- If it does not match, the `else` runs. Arms match the value that failed, which has the right-hand side's type. The binding's pattern and the arms together must be exhaustive, by `case`'s rules (§10 *Exhaustiveness Checking*), including its `_` requirements; the error is `non-exhaustive `else` on Result: missing Err`.
- Every path through the `else` either **leaves** — `return`, `break` or `continue` (inside an iteration callback, §13), a trap that ends it (`unreachable "reason"`, or `todo` while the code is unwritten), or a branch every path of which leaves — or **produces a fallback**. The names the pattern binds are bound only where it matched, so a path that traps binds none of them.
- A fallback is allowed only when the pattern names one variant with a payload, `Variant(inner)` or `#.Variant{fields}`, whose own pattern always matches. The fallback's type is the payload's (for a struct-shaped variant, the anonymous struct of its fields), and the inner pattern binds from it exactly as it would from a match: `Some(email) = m else { "none" }` binds `email` to `"none"`, and `Ok(#(w, h)) = r else { #(80, 24) }` binds `w` to 80 and `h` to 24. A fallback of another type is the error `the fallback stands in for Some's payload of type String, got Int`.
- A pattern with no single payload to stand in for — a list pattern such as `[first, ..rest]`, a vector pattern such as `#[first, ..rest]`, a map pattern such as `%{"port" => p}`, a set pattern such as `%["admin", ..rest]`, a nested refutable pattern such as `Ok(Some(x))`, a literal, a tuple with a refutable part — requires every path to leave. A path that produces a value is the error `this pattern has no single payload a fallback could stand in for; every path through `else` must return, break or continue`.
- A pattern that always matches takes no `else`: `#(x, y) = pair else { ... }` is the error `this pattern always matches; remove the else`.
- A single-variant enum's pattern always matches, as it does as a parameter (§7 *Parameter Destructuring*): for `enum Only { One Int }`, `Only.One(p) = only` binds `p` to the Int with no `else`, and over a struct-shaped variant `Rec.Fields(r) = rec` binds `r` to the anonymous struct of its fields.
- A pattern that can fail requires one. `Some(n) = maybe` alone is the error `this pattern can fail to match a value of type Maybe<Int>; add `else { ... }` to handle a value it does not match, or match it with `case` or `if Pattern = expr``. On `Ok(x)` over a `Result` or `Some(x)` over a `Maybe` its help points at `?`, which unwraps the value and returns early on `Err` or `None`: write `x = ...?`, or, when the value is a pipe, write `x = ...` and end the pipe's last stage with `?`.
- A `?` inside the `else` behaves as it does anywhere: it exits the enclosing function or lambda. `return` inside a lambda's `else` exits the lambda.

```nomi
import std/io

enum Check {
    Valid {addr: String, score: Int}
    Invalid String
}

fn label(check: Check) -> String {
    #.Valid{addr, score} = check else {
        .Invalid(_) -> #{addr: "unknown", score: 0}
    }

    "${addr}: ${score}"
}

fn first_word(words: List<String>) -> String {
    [first, .._rest] = words else { return "(none)" }
    first
}

fn main() {
    io.print(label(#Check.Valid{addr: "a@b", score: 3})) // a@b: 3
    io.print(label(Check.Invalid("bad"))) // unknown: 0
    io.print(first_word(["hello", "world"])) // hello
    io.print(first_word([])) // (none)

    Iter.each(["1", "x", "3"], fn text -> {
        Some(n) = String.to_int(text) else { continue }
        io.print(n * 10) // 10, then 30
    })
}
```

Which to reach for: `?` passes an error up unchanged; a binding `else` handles or replaces one step's failure in place, or supplies a fallback; `case` when both outcomes continue; `if Pattern = expr` when only the success branch needs the names; `value is Pattern` when only whether it matches matters.

## 11. Failure

`Result` type with `Ok`/`Err` for fallible operations. A postfix `?` propagates a failure (§11 *Propagating with `?`*). `case` handles it explicitly:

```nomi
case users.get(id) {
    Ok(user) -> process(user)
    Err(e) -> handle_error(e)
}
```

Or with `?` for the happy path:

```nomi
fn process(id: Int) -> Result<Bool, String> {
    user = users.get(id)?
    profile = users.get_profile(user)
    email.send(profile)?
}
```

Or piped:

```nomi
fn process(id: Int) -> Result<Bool, String> {
    id
    |> users.get()?
    |> users.get_profile()
    |> email.send()?
}
```

Or with a binding `else`, which handles one step's failure in place (§10, *Bindings with `else`*):

```nomi
fn process(id: Int) -> Result<Bool, String> {
    Ok(user) = users.get(id) else {
        Err(e) -> return Err("loading user ${id}: ${e}")
    }

    email.send(users.get_profile(user))?
}
```

### Maybe

```nomi
enum Maybe<T> {
    Some T
    None
}
```

### Result

```nomi
enum Result<T, E> {
    Ok T
    Err E
}
```

### Propagating with `?`

A `?` written after an expression passes its failure to the caller. The
expression is a `Result` or a `Maybe`. On `Ok(v)` or `Some(v)` the `?`'s value
is `v`. On `Err(e)` or `None`, the nearest function boundary (the enclosing
`fn`, lambda or test) returns `Err(e)` or `None` on the spot. `x?` is sugar for
a pattern match with `return`:

```text
x?  ≡  case x { Ok(v) -> v, Err(e) -> return Err(e) }
```

and for a `Maybe`, `Some(v) -> v, None -> return None`. Its companion `!`
(§11 *Unwrapping with `!`*) traps instead, for a failure that would be a bug.

```nomi
// With Result: unwrap Ok or return Err
fn process(id: Int) -> Result<User, String> {
    user = users.get(id)?
    profile = users.get_profile(user)
    email.send(profile)?
}

// With Maybe: unwrap Some or return None
fn find_name(id: Int) -> Maybe<String> {
    user = users.find(id)?
    Some(user.name)
}

// In a pipe, a `?` after a stage propagates that stage's failure
id
|> users.get()?
|> users.get_profile()
|> email.send()?
```

- **It binds as tightly as a call.** A `?` applies to the expression right
  before it, as a call's parentheses, a field access and a postfix `!` do:
  `f(x)?`, `load()?.name` reads the loaded value's `name`,
  `user.address?.city` the address's `city`, and `a.b()?.c()?` propagates
  from each call. After a `!` it applies to the payload, so `half(4)!?` is
  the error `` `?` requires a Result or Maybe, got Int `` unless the payload
  is itself a `Result` or a `Maybe`. A `not` negates the `?`'s value:
  `not ready(x)?` is `not (ready(x)?)`. `nomi fmt` writes the `?` against its
  expression, with no space.
- **In a pipe it follows a stage.** `text |> parse()? |> validate()?`
  propagates from each stage, and the stage after a `?` gets the unwrapped
  value. A `?` may follow a call stage or the closing brace of an `if` or
  `case` stage (`|> case { ... }?`). A `?` inside a stage's parentheses,
  `t |> (String.to_int()?)`, is the error `` a `?` inside a stage's
  parentheses applies before the pipe passes its value: write the `?` after
  the stage, as in `|> f()?` ``. `|> then? fn v -> ...` applies the lambda
  and propagates its result's failure, and `tap?` is an error (§8 *Pipe Operator*).
- **A lambda is a boundary.** A `?` inside a lambda returns from the lambda,
  not from the function around it, so the lambda's own result must be a
  `Result` or a `Maybe`. A test body is a boundary too: a failing `?` ends the
  test with a report of the `?` and the value it returned (§17). So is a
  `concurrent` block (§16).
- **Some places have no boundary.** A `once` initializer, a parameter or
  field default, and a `subtests` row or row name are not functions, and a
  `?` written directly in one is a compile error at the `?`:
  `` `?` cannot be used in the initializer of `once port`: a `once` has no
  function to return from `` (§6 *`once` Bindings*, §7 *Default Arguments*,
  §4 *Default Values*, §17). A lambda inside one is a boundary of its own.

The propagated value must inhabit the nearest function boundary's declared result type. Three clauses, all checked at the `?` and all naming both sides:

1. **the boundary must be a `Result` or a `Maybe`.** A function returning `Int`, or one with no declared return type (whose result is `Unit`), has nothing for the propagated value to inhabit: `` `?` cannot propagate a Result out of a function returning Int: the enclosing function must return a Result or a Maybe ``.
2. **the flavours must agree.** A `?` on a `Result` needs a `Result` boundary, and one on a `Maybe` a `Maybe` boundary: `` `?` on a Maybe cannot propagate out of a function returning Result<Int, String>: the enclosing function must return a Maybe ``. Inside a lambda this means the lambda's return type, not the outer function's.
3. **when both sides are `Result`s, the ERROR TYPES must be the same type.**

Clause 3 matters because `?` propagates the operand's `Err` payload out of the boundary unchanged. An error type the boundary does not declare would leave the signature not describing the value, and the failure would surface far away (`Display.to_string: no implementation for type 'json.Json.DecodeError'`) naming neither the `?` nor the boundary. All three are diagnostics at the `?`:

```nomi
// REJECTED: Json.decode fails with a Json.DecodeError and this
// function promises String, so the Err path would carry a value the
// signature does not describe.
//   `?` error type mismatch: expected String, got Json.DecodeError
//   (the enclosing function returns Result<Int, String>); convert the
//   error before the `?`, for example with Result.map_err
fn decode_len(s: String) -> Result<Int, String> {
    parsed = Json.decode(s)?

    Ok(String.length(Json.encode(parsed)))
}

// ACCEPTED: the error is converted AT THE SITE, so the declared type
// describes every value the function can produce.
fn decode_len(s: String) -> Result<Int, String> {
    parsed =
        Json.decode(s)
        |> Result.map_err(fn e: Json.DecodeError -> Display.to_string(e))?

    Ok(String.length(Json.encode(parsed)))
}
```

There is no implicit conversion at the `?`: no `From`-style widening, no coercion to a common supertype. `Result.map_err` is the conversion, and it is written where the mismatch is. The one relaxation is the ordinary one: an INTERFACE-typed declared error side accepts a concrete implementer of that interface, exactly as an interface-typed parameter does.

At a boundary without a declared return type (a `concurrent` block or an unannotated lambda) the error side of the result is **inferred from the `?` sites** inside it. A block whose tail is `Ok(...)` pins only the success type; the error type comes from the `Result`s its `?`s unwrap, so this needs no annotation:

```nomi
// outcome: Result<Int, String>; the String is inferred from `Task.await(t)?`
outcome = concurrent {
    t = Task.spawn(fn -> fetch()) // fetch(): Result<Int, String>
    Ok(Task.await(t)?)
}
```

`?` sites that unwrap `Result`s with incompatible error types in the same boundary are the error `` inconsistent error types in `?` expressions: String vs Int ``, since the boundary's error type would be ambiguous. A `?` on a `Maybe` contributes no error type, so `Maybe`-tailed boundaries are unaffected. When no `?` site fixes the error type, as in a `concurrent` block whose only `?` is `Ok(3)?`, it stays open, as `Ok(1)`'s does (see "Determined type arguments"), and the result is a value like any other: it can be matched, compared and interpolated.

Clause 3 therefore does not arise at an inferring boundary, where the error type IS the `?` sites', but clauses 1 and 2 still do, and they are checked against the result the body PRODUCED rather than against a declaration:

```nomi
// REJECTED: the lambda's result is Int, so the propagated Err has
// nowhere to go and the caller would receive it where it expects an Int.
//   `?` cannot propagate a Result out of a lambda whose result is Int:
//   the lambda must produce a Result or a Maybe
_ = fn x: Int -> {
    v = parse(x)? // parse(x): Result<Int, String>

    v
}
```

### Unwrapping with `!`

A `!` written right after an expression, `expr!`, unwraps it. The expression
is a `Result<T, E>` or a `Maybe<T>`; the `!`'s value is the `T` in `Ok` or
`Some`, and an `Err` or a `None` traps at the `!`'s line. It states that the
value is there, so a failure is a bug, as an `unreachable` is.

```nomi
fn half(n: Int) -> Result<Int, String> {
    if n % 2 == 0 {
        Ok(n / 2)
    } else {
        Err("${n} is odd")
    }
}

fn main() {
    ages = %{"Ada" => 36, "Grace" => 45}
    dbg Map.get(ages, "Ada")!
    dbg half(10)!
    dbg "42" |> String.to_int()!
    found = Map.get(ages, "Grace")
    dbg found! + 1
}
```

- **Any expression takes it.** A call of any form (`half(4)!`,
  `io.read(path)!`, `Map.get(m, k)!`, `Date.new(2024, 1, 1)!`,
  `T.parse(text)!`, `Row.get<Int>(row, "n")!`, `f(x)!` through a function
  value), a field (`user.nickname!`), a name (`found!`) and a parenthesized
  expression (`(a |> b())!`). It binds as tightly as a call or a field
  access, so `user.address!.city` reads the payload's `city` and
  `f(x)!.y` the payload's `y`. As a pipe stage it unwraps the stage's result:
  `text |> String.to_int()! |> Int.abs()`. In a capture, `&half(&1)!` is
  `fn x -> half(x)!` and takes its parameter's type from where it is used.
- **It is written against the expression.** The `!` follows the expression
  with no space, on its line; a `!` that starts the next line is the C-family
  negation, an error that says to write `not` (§8 *Logical*). `!=` is
  not-equal, so `x!= y` compares `x` and `y`; to compare an unwrapped value,
  write a space: `x! == y`. `not found!` is the negation of `found!`.
- **What it accepts.** The expression must be a `Result` or a `Maybe`.
  Anything else is an error at the `!`: `` `!` unwraps a Result or a Maybe,
  and `count(1)` is Int ``, whose help says to remove the `!`. For a `Bool`,
  the help says to write an `assert` instead. A `?` after a `!` applies to
  the payload, so `half(4)!?` is the error `` `?` requires a Result or
  Maybe, got Int `` unless the payload is a `Result` or a `Maybe` itself.
- **The trap.** It quotes the expression as written, on one line and cut
  after 60 characters with `...`. An `Err(e)` shows `e`, as its `Display`
  writes it when its type implements `Display` and as its `Debug` writes it
  otherwise; a `None` says it found nothing:

  ```text
  line 4: `half(3)` failed: 3 is odd
  line 7: `Date.new(2024, 13, 1)` failed: invalid value: month out of range: 13
  line 9: `Map.get(counts, "z")` found nothing
  line 3: `user.nickname` found nothing
  ```

  The line is the `!`'s, even when the `!` is inside the standard library
  (§8 *Where a trap is reported*). On success it costs the test of the
  value's variant and nothing more.
- **When to use it.** For a value that is there in this program: constant
  arguments (`Date.new(2024, 1, 1)!`), a key taken from the map itself, an
  index the code computed in range, input already validated. It is never a
  way to skip handling a failure that can happen; data from outside the
  program is a `Maybe` or a `Result` to report (§11). To pass such a
  failure to the caller, write `?` in place of the `!` (§11 *Propagating
  with `?`*).

### Traps, `Maybe` and `Result`

An operation that cannot give the answer asked for either returns a `Maybe` or
`Result`, or traps. One rule decides which, for the standard library and for
APIs written in Nomi:

- **`Maybe` or `Result`** when the outcome depends on data the caller does not
  control or cannot cheaply check: a key that may be absent (`Map.get`),
  parsing (`String.to_int`), input, I/O, a position that may legitimately be
  off the edge (`Vector.get`, `Iter.first`), or a quotient whose termination
  depends on the divisor's value (`Decimal.divide_exact`; Decimal has no `/`).
- **A trap** when the caller broke a promise it could have checked: a divisor
  it chose (`/`, §8 *Operators*), a `Duration` past the 292 years it holds (§8 *Integer
  arithmetic is exact*), an index it computed (`Vector.get(...)!`, `Vector.set`), a key it knows is present
  (`Map.get(...)!`, §11 *Unwrapping with `!`*), a range whose bounds it
  picked (`Generator.int`, [std/random](/reference/random/)), a `todo` it left in (§7 *Unwritten
  Code*), or an `unreachable` whose invariant it broke (§7 *Unreachable
  Code*). A trap means the program has a bug. It is not a situation to
  handle.
- **Every trapping operation has a total way around it**: a sibling that
  returns `Maybe`, or a cheap check the caller can make first. `Int.divide`
  takes a `NonZeroInt` that `Int.to_non_zero` makes, `Vector.get` answers
  `None` where `Vector.get(...)!` traps, and
  `Vector.length` is the check before `Vector.set`.
- **A trap is never caught inside the program.** It ends the task it happens
  in. `nomi run` prints it and exits with status 1, `nomi test` fails the case
  and goes on to the next, and a spawned task's trap is its `Failed` outcome
  (§16 *Failures And Restarts*), which a supervisor may restart. A program
  handles what it expects with `Maybe` and `Result`, through `?`, `case` and
  a binding `else`.

A trap's text names the broken promise: `line 4: division by zero`,
`line 9: index 7 is out of range for a Vector of length 5`. The line is the
program's own, even when the trap happens inside the standard library
(§8 *Where a trap is reported*).

The naming convention follows from the rule. A function named **`get`**
returns a `Maybe`, because what it looks for may not be there (`Map.get`,
`Vector.get`, `Bytes.get`, `Iter.get`). A caller that promises it is there
writes `Map.get(m, k)!`, which answers the value itself and traps
when the position or key does not exist (§11 *Unwrapping with `!`*).

A map pattern follows the rule too. Whether a key is present is data, so
`%{"port" => p} = config` is refutable: it needs an `else`, a `case` or an
`if` (§10 *Map Destructuring*).

### Unwritten Code: `todo`

`todo` is a placeholder for code not written yet. It is an expression, written
bare or with a reason:

```nomi
fn parse(text: String) -> Header {
    todo "parse the header"
}

fn area(shape: Shape) -> Float {
    case shape {
        .Circle(r) -> 3.14 * r * r
        .Square(_) -> todo
    }
}
```

- **Type.** `todo` never produces a value, so it has the type its position
  expects: a function's result, an annotated binding, an argument, a struct
  field, a `case` arm or `if` branch (whose type its other arms decide), a
  lambda body, a pipe stage (`items |> Iter.to_list() |> todo`), a generic
  function's result, an `if` condition or an operand whose type its operator
  decides (`not todo` and `todo and ok` are `Bool`, `n == todo` has `n`'s type,
  `1 + todo` is the type `+` takes on the right). As a statement it is `Unit`. A binding with no
  annotation expects nothing, so `x = todo` is an error asking for one
  (`x: Int = todo`); `_ = todo` is fine.
- **Reason.** The reason is a string literal: `"..."`, `"""..."""` or a raw
  backtick string. It is fixed text that tools list without running anything,
  so an interpolated or tagged string is a parse error.
- **Running it.** A program that reaches a `todo` traps (§11 *Traps, `Maybe` and `Result`*)
  with `todo reached at <file>:<line>` and then `: <reason>` when there
  is one. The file is shown relative to the working directory. A `todo` on a
  path the run does not take does nothing. As a pipe stage, the piped value is
  computed first.
- **Unread parameters.** A function or lambda whose body contains a `todo` is
  not finished, so its parameters are not reported as never read. Likewise the names
  a `case` arm, an `else` arm, an `if` condition or a test's setup binding
  binds are not reported when the body they scope over contains a `todo`.
- **Tooling.** `nomi check`, `nomi run`, `nomi test` and the REPL accept
  `todo`. `nomi build` refuses a program with a `todo` anywhere in its files,
  reached or not, and lists each one:

  ```text
  nomi build: 2 todos remain:
    main.nomi:12:5 todo "parse the header"
    shapes.nomi:30:23 todo
  ```

  It refuses a `dbg` the same way (§8, *Debugging pipes*), and a program with
  both gets one list, in file and source order, under one header
  (`1 todo and 2 dbgs remain:`).

  The LSP reports every `todo` as a warning, as it does `dbg`, because it is
  code that is not written yet; the message carries the reason. The quick
  fixes that write missing functions, fields and `case` arms fill each hole
  with `todo`, so their result checks.

### Unreachable Code: `unreachable`

`unreachable "reason"` is the program's claim that it never reaches a point:
an invariant it guarantees itself, which no `!` already states (§11
*Unwrapping with `!`*, §11). Reaching it is a bug in the program, and it traps:

```nomi
fn position(student: Student) -> Int {
    Some(i) = Student.variants() |> Iter.find_index(&(&1 == student)) else {
        unreachable "every student is listed"
    }
    i
}

fn encode_run(run: List<String>) -> String {
    case run {
        [letter] -> letter
        [letter, ..] -> "${Iter.count(run)}${letter}"
        [] -> unreachable "chunk_by never yields an empty run"
    }
}
```

- **Type.** As `todo`'s: it never produces a value, so it has the type its
  position expects, in every position a `todo` takes one, and an unannotated
  binding of it is an error asking for one (`` cannot infer a type for 'x'
  from `unreachable` ``).
- **Reason.** Required, and a string literal in the forms a `todo` reason
  takes. It states the invariant, so a reader can check the claim. A bare
  `unreachable` is `` `unreachable` needs a reason ``, and an interpolated or
  tagged reason is a parse error.
- **It exits.** Unlike a `todo`, an `unreachable` statement always leaves its
  block, so a statement after it is `` unreachable code after `unreachable` ``
  (*Named Functions* above). It is finished code: a function whose body holds one still reports a
  parameter it never reads.
- **Running it.** Reaching it traps with `line N: unreachable: <reason>` at
  the program's line (§11 *Traps, `Maybe` and `Result`*), and `nomi run`
  exits 1. It always traps, in every build; it is never an assumption the
  compiler optimizes on, as Zig's `unreachable` is in a release build. One
  inside the standard library is reported at the program's call, as any
  trap from there is.
- **Tooling.** `nomi build` accepts it and the LSP does not warn about it:
  unlike a `todo`, it is not code left to write.

It is not for data from outside the program. A value read from input, a file
or the network that a function cannot handle is a `Maybe` or a `Result` to
report (§11); `unreachable` after `String.to_int(line)` claims something the
program does not control.

When the claim is that one value is there, a postfix `!` states it where
the value is read (*Unwrapping with `!`* below): `Date.new(year, 1, 1)!`
rather than
`Ok(date) = Date.new(year, 1, 1) else { unreachable "1 January exists" }`.
Its trap quotes the expression and shows its error. Keep `unreachable` for a
reason the reader cannot see from the expression: a search that cannot miss
because of how the list was built, an arm a `case` cannot reach.

### Error Types

No built-in `Error` type or interface. `Result<T, E>` already communicates "E is the error" semantically — no additional marker needed.

`E` is unconstrained — any type works as an error:

```nomi
Result<User, String>       // quick and dirty
Result<User, UserError>    // custom error enum
Result<User, Int>          // even this works
```

For printable errors, implement `Display` on your error type:

```nomi
enum UserError {
    NotFound Int
    InvalidName String
}

impl Display for UserError {
    fn to_string(e: UserError) -> String {
        case e {
            .NotFound(id) -> "User not found: ${id}"
            .InvalidName(name) -> "Invalid name: ${name}"
        }
    }
}
```

`String` implements `Display`, so `io.print(e)` works when `E` is `String` too.

If error-specific behavior is needed later (wrapping, codes, stack traces), an `Error` interface can be introduced then.

The functions over `Maybe` and `Result` are in [std/maybe](/reference/maybe/) and [std/results](/reference/results/).

## 12. Interfaces, implementations and derive

Define a contract that types can implement. Interfaces live in files like everything else. Interface definitions use `self` as a type placeholder for the concrete implementing type. It is valid in interface signature type positions only: `self` is not a value, not an implicit parameter, and not a qualifier. Every `self` in one interface function signature denotes the same concrete type for a given implementation. A type supplies manual interface functions with a top-level `impl Iface for Type { ... }` block. See the *Implementations* section below.

```nomi
// Display lives in the standard library
interface Display {
    fn to_string(value: self) -> String
}

// Iter — the iteration interface, lives in std/iter
interface Iter<T> {
    fn each_while(collection: self, yield: (T) -> Bool) -> Bool
}
```

The `Iter` interface defines a **push** iterator: `each_while` walks the collection and hands each element to `yield`, which returns `False` to ask it to stop. `each_while` returns `True` when the source ran to exhaustion and `False` when a consumer stopped it early. The source drives its own loop, so no `self` appears in the signature and nothing is rebuilt per element. Works naturally with immutability since `each_while` reads a value it never mutates. This is Go's `iter.Seq` shape, so a Nomi iterator and a Go `for range` speak the same protocol.

These types implement `Iter`, so everything composes under one protocol:

- `List<T>` implements `Iter<T>` by walking its elements in order.
- `Vector<T>` implements `Iter<T>` and keeps its O(1) known count.
- `Map<K, V>` implements `Iter<#(K, V)>`.
- `String` implements `Iter<String>` and iterates by grapheme cluster, one user-visible character per element.
- `Maybe<T>` implements `Iter<T>` as zero or one elements. `Some(x)` yields `x` and `None` yields nothing, so `Iter.to_list(Some(3))` is `[3]`, and `Iter.flat_map(xs, f)` with an `f` that answers a `Maybe` keeps the `Some` values.
- Ranges over `Discrete` values such as `Int` and `Codepoint` implement it too.

`List`, `Vector` and `Map` also implement `Equatable` and `Hashable` structurally. Map equality and hashing ignore order. A type with a collection field can therefore write `derive Equatable` and `derive Hashable`.

`List<T>` and `Vector<T>` implement `Comparable` (lexicographic) when `T` does. A List of anonymous structs has no order: `List.compare`, `<`, `Comparable.compare` and `Iter.sort` over one are compile errors, as `<` on an anonymous struct is. A List of tuples whose elements are `Comparable` orders like any other. `Map` is not `Comparable`, since it has no natural total order (as with Rust's `HashMap`).

A tuple is `Equatable` and `Hashable` structurally. It is `Comparable` when every element is, lexicographically: the first elements decide unless they are `Equal`, then the second, and so on. An element after the deciding one is never compared (as Rust derives `Hash`, `Eq` and `Ord` for tuples).

- `#(1, "b") < #(2, "a")` and `#(1, "a") < #(1, "b")`. `Iter.sort` and `Iter.max` over tuples work, and a tuple is the key for a sort by several fields: `Iter.sort_by(rows, fn r -> #(r.team, r.name))`.
- A tuple with an element that is not `Comparable` is not `Comparable`, and ordering one is a compile error naming the element type. An anonymous record is not `Comparable`.
- `Hashable.hash(#(a, b, c))` is the `derive Hashable` mix over the slots, `(Hashable.hash(a) * 31 + Hashable.hash(b)) * 31 + Hashable.hash(c)` with wrapping arithmetic, each slot hashed by its own type's impl. A positional variant carrying those slots mixes the same number before its variant index. So `Hashable.hash(#(1, 2)) == 33`.
- An anonymous record is `Equatable` and `Hashable` the same way, over its fields in name order, so `#{b: 2, a: 1}` hashes as `#(1, 2)` does.
- `Equatable.equal` over two tuples or two records is `==`.

### Interface Body Items — the Kinds

An interface body is an item list. Each item's *form* determines its role, on two orthogonal axes — whether/how a body is supplied, and (for defaults) whether it's overridable. There is **no `pub` on interface items**: a function's visibility is the interface's. The grid:

| Item form | Role |
|---|---|
| `fn` signature, no body | **Required function** — part of the contract; every impl must supply it. |
| `fn` with body | **Final default** — impls get it for free; overriding is an error. |
| `open fn` with body | **Open default** — impls get it for free; an impl may override it. |
| `host fn` (no body) | **Host-backed default** — provided by the runtime to every implementor; final. |
| `open host fn` (no body) | **Open host-backed default** — host-provided; an impl may override it. |

`open` is the overridability axis; the body source (Nomi `{ … }`, host-provided, or none) is the other. Every item is a function: an interface declares no fields (see *Requiring a Value* below).

Every bodied/host item is part of the contract (a default), reachable both interface-qualified (`Iter.known_count(xs)`) and type-qualified on an implementor (`List.known_count(xs)`) with full generic inference — the two are the *same* function, selected by the concrete type bound to `self`. Operations that take no `self` are **not** interface functions — put them in an inherent `impl Iface { ... }` block beside the interface and call them owner-qualified (`Iter.from(0)`).

> The example uses `known_count` because, for `Iter`, the defaults are protocol hooks. The interface is pure protocol: `each_while` (required) plus the two `open` defaults `known_count` and `is_infinite`.
>
> Every generic iteration algorithm is an `Iter` owner function, not a dispatched interface function:
>
> - the adapters: `map`, `scan`, `filter`, `take`, `drop`, `take_while`, `drop_while`, `flat_map`, `zip`, `cycle`, `concat`, `with_index`;
> - the terminals: `reduce`, `try_reduce`, `map_reduce`, `find`, `each`, `any`, `all`, `is_empty`, `first`, `last`, `get`, `count`, `min`, `max`, `min_by`, `max_by`, `sum`, `sort`, `sort_by`, `partition`, `group_by`, `frequencies`;
> - the materializers: `to_list`, `to_vector`, `to_set`, `to_map`, `reverse`, `flatten`, `transpose`.
>
> So `Iter.map(xs, f)` and `Iter.reduce(xs, f)` are owner-qualified calls, not dispatch calls. There are no eager collection adapters: a `List` back from a chain is the explicit `Iter.map(xs, f) |> Iter.to_list()`.
>
> Work that reads or rebuilds a container's structure, which a generic adapter cannot express, lives on that container's owner: `Map.map_values`, `Set.union`, `List.concat`, `Vector.get`, `Map.size` and `Set.size`, `String.reverse`. The rule: generic over any iterable is `Iter.X`; specific to a container is that container's owner.
>
> `known_count` and `is_infinite` are the only dispatched defaults, because they are protocol hooks: `Iter.count` consults `known_count` for an O(1) count, and every terminal that consumes the whole source consults `is_infinite` before it starts (see §13 *Iter Interface*).

A Nomi-bodied default function may give its **trailing parameters default values**, exactly like a free `fn` (`fn announce(value: self, loud: Bool = False) -> String { … }`); a caller omitting the trailing argument gets the default. Defaults are rejected on a required or host-backed function — only a Nomi default body carries the value at runtime.

An interface function may carry a **function-level `where` clause** that
constrains an in-scope type variable for that one function. Required
signatures write it after the return type; default functions write it between
the return type and the body:

```nomi
interface Ranked<T> {
    fn entries(collection: self) -> List<T>

    // `T` is the interface's element type; `best` additionally requires it
    // be Comparable, without constraining the rest of the interface.
    fn best(collection: self) -> Maybe<T> where T: Comparable {
        Iter.sort(entries(collection), Direction.Descending) |> Iter.first()
    }
}
```

The named variable is the interface's own type parameter (`best`'s `T` above), an explicit method-local type parameter introduced by that interface function, or, on a default, `self` (below):

```nomi
interface Ranked<T> {
    fn item(value: self) -> T

    fn prefer<K>(_value: self, lhs: K, rhs: K) -> Bool where K: Comparable {
        case Comparable.compare(lhs, rhs) {
            .Less -> False
            _ -> True
        }
    }
}
```

Here `K` is declared by `fn prefer<K>` and then constrained by `where K: Comparable`. A bare `K` that appears only in parameters, returns, or a `where` clause is an error: interface methods do not invent implicit function-local generics. The bound list uses the same `: A and B` form everywhere `where` appears.

This is Rust's `fn max(self) -> Option<Self::Item> where Self::Item: Ord`: a per-function bound on the element type, so `best` can require `Comparable` while the interface's other functions stay usable on any element. The bound is checked at each call site.

`where` is a hard keyword. Ordinary `fn` declarations, implementation functions, `host fn` declarations, required interface functions and interface defaults may all use a `where` clause. A function with a Nomi body writes it between the return type and the body; a bodyless signature or `host fn` writes it at the end of the signature.

**`where self` on a default.** A default function runs once for each implementor, with `self` replaced by the implementing type. Its body may therefore use only what every implementor has: the interface's own functions and `Debug`, which every type implements.

Anything else it needs of a `self` value (another interface's function, `"${value}"`, an ordering operator, a generic call whose bound names another interface) is an error at the use, `` `scale` is a `self`, and Scale does not require Display of its implementors ``, with a hint showing the clause to add. `==` is allowed, since it compares structurally where a type has no `Equatable`. The default states what it needs with `where self: Display` (the usual `: A and B` list, beside the function's other constraints):

```nomi
interface Scale {
    fn unit(scale: self) -> String

    fn format(scale: self) -> String where self: Display {
        "${scale} ${unit(scale)}"
    }
}

type Grams Int

impl Display for Grams {
    fn to_string(Grams(n)) -> String {
        "${n}"
    }
}

impl Scale for Grams {
    fn unit(_g: Grams) -> String {
        "g"
    }
}

type Secret Int

impl Scale for Secret {
    fn unit(_s: Secret) -> String {
        "?"
    }

    fn format(_s: Secret) -> String {
        "hidden"
    }
}
```

Inside the body `self` has the bound:

- A `self` value enters a parameter, list or other position typed with a bound interface (`shown(scale)` with `fn shown(x: Display)`, `items: List<Display> = [scale]`).
- A bound such as `where self: Add<self, self>` gives it the operator (`scale + scale`).
- Another value of the interface's own type (`other: Scale`) does not get the bound, since its implementor may lack it.
- A `self` passed to a generic function (`inspect_all(scale)` with `fn inspect_all<T>(x: T)`) instantiates it at the implementor.

An implementor that implements every bound gets the default, which stays final unless it is `open`. An implementor that lacks one does not get it and writes the function itself, final or not, as `Secret` does. An `impl` block that does neither is the error `` `Secret` does not implement Display, which `Scale.format`'s default requires (`where self: Display`) `` at the block, with the hint ``implement Display for Secret, or write `fn format` in this impl``. So every implementor has the function, and a call (`Scale.format(x)`, `Secret.format(x)`, `T.format(x)` under `where T: Scale`, or through a `Scale` value) checks no `self` bound.

This is Rust's `where Self: Display` on a provided method, except that an implementor without the bound supplies the function rather than losing it.

`where self` belongs to a default only:

- On a required function it is the error ``interface function 'unit': `where self` is only allowed on a default function, and 'unit' is a required function``. Every implementor writes a required function, so the bound would restrict nothing.
- On anything outside an interface it is ``function 'f': `where self` is only allowed on an interface's default function``.

A default runs for one implementor at a time, so its signature may name `self` anywhere: in its result (`fn grown(x: self) -> self`), inside a composite (`fn pair(x: self) -> #(self, self)`, `fn twice(x: self, y: self) -> List<self>`), and with no `self` parameter at all (`fn zero() -> self { Sized.make(0) }`, calling a required `fn make(n: Int) -> self`). An interface-qualified call of a function with no `self` parameter inside the interface's own default runs the implementor's function.

**Defaults over distinct types.** A family of distinct types over one representation (temperatures in several units, IDs over `Int`, money in several currencies) would otherwise repeat one body per type, because a default cannot name the implementor to take it apart. The built-in interface `Distinct<T>` (§4 *Distinct Types*) gives it a way: in a default bounded by `where self: Distinct<T>`, the pattern `self(p)` takes a `self` value apart, binding what it wraps to `p`, and `self(x)` builds a `self` from a `T`:

```nomi
type Celsius Decimal
type Fahrenheit Decimal

interface Temperature {
    fn unit(t: self) -> String

    fn label(self(n) as t) -> String where self: Distinct<Decimal> {
        "${Decimal.round(n, 1, .HalfUp)} ${Temperature.unit(t)}"
    }

    fn scale(self(n), by: Decimal) -> self where self: Distinct<Decimal> {
        self(n * by)
    }
}

impl Temperature for Celsius {
    fn unit(_t: Celsius) -> String {
        "C"
    }
}

impl Temperature for Fahrenheit {
    fn unit(_t: Fahrenheit) -> String {
        "F"
    }
}
```

`Temperature.label(Celsius(21.456d))` is `"21.5 C"` and `Celsius.scale(Celsius(10d), 2d)` is `Celsius(20d)`. A default is specialized to each implementor, so `self(p)` is that implementor's own destructuring (`Celsius(n)`) and `self(x)` its constructor.

- A parameter written `self(p)` has type `self` and needs no annotation.
- `self(p)` is also a pattern in a `case` arm and in a binding (`self(m) = other`) for another `self` value. A `case` over `self` patterns must cover the wrapped value as one over `Celsius(...)` would.
- Named as a value, `self` is the constructor function (`ns |> Iter.map(self)`, `n |> self()`).
- `T` may be a type parameter of the interface, so `interface Wrapper<T>` with `fn unwrap(self(x)) -> T where self: Distinct<T>` serves `impl Wrapper<Int> for UserId` and `impl Wrapper<String> for Name`.
- A free function bounded by `where D: Distinct<T>` cannot take `D` apart or build one. Only interface defaults can.

An implementor that is not a distinct type, or wraps another type, lacks the bound and writes the function itself, as for any `where self` bound. The error at the impl names it, `` `Count` does not implement Distinct<Decimal>, which `Temperature.label`'s default requires (`where self: Distinct<Decimal>`) ``, with the hint `` `Count` wraps Int, so it is not a Distinct<Decimal>; write `fn label` in this impl ``.

An opaque type implemented outside its own file (§4 *Opaque distinct types*) satisfies `Distinct<T>`. A default that takes it apart or builds it would open its representation there, so it does not get such a default. The `impl` is the error `` `Meters` is opaque here, so it can't use `Scaled.scale`'s default, which builds and takes apart `self`; write `fn scale` in this impl ``, and writing the function is allowed even when the default is final. An impl in the type's own file gets the default as usual.

Errors for `self(...)`:

- In a default without the bound: `` `self(...)` needs `where self: Distinct<T>` on this function ``, with the clause in the hint.
- Anywhere outside an interface default: `` `self(...)` only appears in an interface's default function `` (an `impl` names its own type: `Celsius(n)`).
- A pattern or argument that does not fit `T` is the usual mismatch at it.
- `self(p)` against a value of the interface's own type (`other: Temperature`, any implementor): `` `self(...)` takes apart a value of type `self` ``.

Interfaces can provide default implementations. Default implementations can call other interface functions unqualified. Implementors get defaults for free; defaults are **final by default** — implementors only get to override them when the interface marks the default `open`:

```nomi
interface Formatted {
    fn format(value: self, style: String) -> String

    // final default — implementors get this for free, can't override.
    fn format_pretty(value: self) -> String {
        format(value, "pretty")
    }

    // open default — an implementing type may override format_brief.
    open fn format_brief(value: self) -> String {
        format(value, "brief")
    }
}
```

The final-by-default rule is the same intuition as a `final` method in Java/C# or a non-`open` method in Swift, translated into Nomi's function model: a default that the interface author did not flag as an extension point is part of the protocol's stable surface, and overriding it would break the contract for callers that rely on the published behavior. Marking a default `open` is an explicit "this is meant to be tweaked" affordance.

**Host-backed defaults** (`host fn` / `open host fn`) are for operations the runtime implements rather than Nomi. They behave like any other default (provided to every implementor, dispatched), but the body comes from the host. `open host fn` permits a type to ship a specialized override.

`Iter`'s own `known_count` is the mirror image: an `open` Nomi default returning `None`. `List` overrides it with a `host fn known_count`, and `Vector` overrides it by returning `Some(Vector.length(vector))`; both give `Iter.count` an O(1) answer (§13 *Iter Interface*). The generic iteration algorithms (`reduce`, `find`, `sort`, `map`, `count`, ...) are not interface defaults: they are owner functions that do not dispatch.

### Requiring a Value

An interface declares functions only. To require that every implementor supply a value, declare a function requirement and read the value with a qualified call:

```nomi
struct Tag {
    id: Int
}

pub interface Tagged {
    fn tag(value: self) -> Tag
}

struct Event {
    tag: Tag
    name: String
}

impl Tagged for Event {
    fn tag(event: Event) -> Tag {
        event.tag
    }
}

fn tag_id<T>(x: T) -> Int where T: Tagged {
    T.tag(x).id
}
```

A struct implements the requirement by returning its field; an enum, a distinct type or any other receiver implements it with whatever computation produces the value. The call is spelled as the dispatch it is: `Tagged.tag(e)` on a value of interface type, `T.tag(x)` through a bound, `Event.tag(e)` on the concrete type.

`field name: Type` in an interface body is a parse error that names the replacement: ``interfaces declare functions only; replace `field tag: Tag` with a function requirement such as `fn tag(value: self) -> Tag` ``. A value of interface type or of type-parameter type has no fields, so `x.tag` on one is an error (§14 *Member access is fail-loud*).

An interface whose functions all have defaults, or one that declares none, is implemented by a bodyless declaration, `impl Iface for Type`, which is the same as an empty body.

### Implementations

Manual implementations are top-level `impl Iface for Type { ... }` blocks. The header names one interface and one implementing type; the body provides that interface's functions as plain `fn` / `host fn` items. Interface signatures use `self` as the concrete implementing-type placeholder; implementations spell the actual concrete type:

```nomi
interface Formatted {
    fn format(value: self, style: String) -> String
}

struct User {
    name: String
}

impl Formatted for User {
    fn format(user: User, style: String) -> String {
        "User: ${user.name} (${style})"
    }
}
```

Inside an impl block, the implementing type is written exactly like any other type annotation: `User`, `Box<T>`, `Result<T, E>`. This keeps generic signatures self-contained: `fn map(maybe: Maybe<T>, f: (T) -> U) -> Maybe<U>` shows at once which parameters belong to the implementing type and which are function-local.

Implementation functions do not write `self`; `self` is never a value, implicit argument, expression qualifier, or concrete-body type alias. Inside an `impl Iface for Type { ... }` block, sibling functions may be called bare. Outside that body, calls are qualified with a type or interface (`Box.map(...)`, `Display.to_string(...)`).

Operations that are not interface implementations are ordinary file-level
functions beside the type, or inherent functions in an `impl Type { ... }` block. Nomi does not have extension methods: a sibling file
cannot reopen an imported type with new type-qualified members.

A file may contain an `impl Iface for Type { ... }` block, but the file is only the lexical home for that declaration. It does not implement the interface. If a stateless API needs to participate in an interface, model it as a zero-sized `type` and implement the interface on that type.

The same interface-implementation form is used whether the implementing type is declared locally or imported from another package.

For generic receiver types, the type parameters come from the receiver itself: write `impl Formatted for Box<T> { ... }`, not `impl<T> Formatted for Box<T>`. The receiver must name them: `impl Formatted for Box` and `impl Box { ... }` for a generic `Box` are the error `` `Box` expects 1 type argument, got 0 ``, whose hint is the header to write.

Constraints written on the type declaration flow into its impls. An impl-level `where` clause adds only further narrowing constraints for that implementation, such as `impl Iter for Range<T> where T: Discrete { ... }`. The block holds only that interface's implementation functions as plain `fn`/`host fn` items: no inherent `fn` items, no nested `impl` entry, and no `derive` entry:

```nomi
import users.User

impl Formatted for User {
    fn format(user: User, style: String) -> String {
        ...
    }
}
```

Once accepted, every manual impl feeds the same implementation model: coherence ("one impl per `#(Iface, Type)` and type arguments, program-wide"), the orphan rule, missing-impl diagnostics, and dispatch. Duplicate `impl Iface for Type` declarations collide.

**The `impl ... for` rule:** an `impl Iface for Type` declaration declares exactly one implementation. Add a `{ ... }` body only when the interface has functions to implement. Implement several interfaces with one declaration each. Generic implementing types name their receiver parameters in the receiver type: `impl Iface for Box<T>`.

**Derives.** `derive Iface for Type` asks the compiler to synthesize the impl (see §12 *`derive` — Compile-time impl synthesis*). Each derive declaration names one interface and the type it applies to. A derive may pass derive-specific compile-time options with `with <config-expression>`, and may add receiver-side narrowing constraints with `where`, using the same form as a manual impl. When both are present, `with` comes before `where`:

```nomi
pub opaque type Duration Int

derive Equatable for Duration
derive Hashable for Duration
derive Comparable for Duration

struct Box<T> {
    value: T
}

derive Display for Box<T> where T: Display

struct User {
    first_name: String
    age: Int
}

derive ToJson for User with #ToJson.Options{rename_all: Json.Case.Camel}
derive FromJson for User with #FromJson.Options{rename_all: Json.Case.Camel}

impl Debug for Duration {
    fn inspect(d: Duration) -> String {
        ...
    }
}

impl Display for Duration {
    fn to_string(d: Duration) -> String {
        ...
    }
}
```

Interface functions can be called two ways — qualified by the implementing type or by the interface itself. Both route through the same runtime dispatch: the concrete type bound to `self` selects the implementation.

```nomi
user = #User{name: "Alice"}

// Type-qualified — names the implementing type
User.format(user, "pretty") // "User: Alice (pretty)"

user |> User.format("pretty") // equivalent with pipe

// Interface-qualified — names the contract
Formatted.format(user, "pretty") // "User: Alice (pretty)"
```

Type-qualified calls, `User.format(x)` with a concrete type or `T.format(x)` when `T` is a generic parameter bounded by the interface (see "Type-parameter-qualified" below), are the usual spelling when the type is in hand.

Interface-qualified calls are for places where the interface is the meaningful static surface: existentials (an interface-typed value, whose static type is the interface), function-name collisions, generic code written against a protocol rather than a known concrete type, and target-typed functions such as `FromJson.from_json<User>(json)`.

A bare `format(user, ...)` is rejected: interface-function calls are always qualified. A file-qualified `users.format(user)` is rejected too: file qualification reaches only file-level functions, never an `impl` block's (§8 *Calling Convention*).

Interface functions do not carry their own visibility — they inherit the visibility of the implemented interface (there is no per-function `pub` marker). Implementing an exported interface makes the functions callable from outside the defining file; implementing a private interface confines them to the same file. Helper functions that don't belong in the interface go in free-standing `fn` declarations at file level — they use the same qualified-prefix call style as every other Nomi function.

Because interface functions inherit interface visibility, implementing a public interface is a public commitment. Outside callers can dispatch every function on that interface, including defaults, against values of the implementing type. A public interface is a published protocol, and an `impl` opts the type into that protocol. The implication is that you cannot use a public interface as purely internal scaffolding for a public type; using the defaults commits to the contract.

When you want the protocol's machinery (typically the default functions) only inside the file — without exposing the impl as part of the type's API — wrap the type in a private distinct type and impl on the wrapper:

```nomi
interface Aggregate {
    fn values(it: self) -> List<Float>

    fn mean(it: self) -> Float {
        xs = values(it)
        Iter.sum(xs) / Int.to_float(Iter.count(xs))
    }
}

pub struct Stats {
    samples: List<Float>
}

// internal scaffolding — not pub, not constructible outside the defining file
type AggStats Stats

impl Aggregate for AggStats {
    fn values(it: AggStats) -> List<Float> {
        AggStats(s) = it
        s.samples
    }
}

pub fn average(s: Stats) -> Float {
    Aggregate.mean(AggStats(s)) // uses Aggregate's default internally
}
```

Outside callers see only `Stats` (no `Aggregate` impl) and cannot construct `AggStats`, so the scaffolding is invisible. The wrapping friction this adds at every internal entry point is usually a useful forcing function: a wrapper that earns a name and a few helpers is a real domain concept; a wrapper that hurts only because of one default-function call probably wants the default inlined instead.

Multiple types in the same file can implement the same interface — each uses
its own `impl Iface for Type` declaration. The compiler dispatches based on the
argument type through the qualified interface function:

```nomi
import std/io

interface Speaker {
    fn speak(value: self) -> String
}

struct Dog {
    name: String
}

impl Speaker for Dog {
    fn speak(dog: Dog) -> String {
        "${dog.name}: woof"
    }
}

struct Cat {
    name: String
}

impl Speaker for Cat {
    fn speak(cat: Cat) -> String {
        "${cat.name}: meow"
    }
}

fn main() {
    // Both dispatched the same way (interface- or type-qualified):
    io.print(Speaker.speak(#Dog{name: "Rex"})) // Rex: woof
    io.print(Cat.speak(#Cat{name: "Tom"})) // Tom: meow
}
```

### Shape and Implementations

A type declaration owns the type's shape and its concrete qualified API.
`derive Iface for Type` asks the compiler to synthesize an implementation from
the declaration's fields or variants. Derives are sibling declarations in the
same file/scope as the type. Manual interface implementations are sibling
`impl Iface for Type { ... }` blocks; the functions inside are plain `fn` /
`host fn` items:

```nomi
struct User {
    name: String
    age: Int
}

fn rename(user: User, name: String) -> User {
    #User{name, age: user.age}
}

impl Display for User {
    fn to_string(user: User) -> String {
        ...
    }
}

impl Serializable for User {
    fn serialize(user: User) -> String {
        ...
    }
}
```

`rename(u, "Bob")` is an ordinary function beside the type; `User.to_string(u)` / `Display.to_string(u)` dispatch through the `Display` implementation declared by `impl Display for User`. See §12 for the full implementation rules.

### Parameter Name Matching

Parameter names for positions typed exactly `self` are free — implementors can use descriptive names because `self` is the implementing type placeholder. Their type is not: a position typed `self` takes the block's receiver, so `fn greet(p: Person)` in `impl Greeter for Peon` is a compile error, and so is an impl block whose receiver names no type. All other parameter names must match the interface (Swift-style). This is required because Nomi supports named arguments at call sites — the interface's parameter names are the contract:

```nomi
interface Formatted {
    fn format(value: self, style: String) -> String
}

struct User {
    name: String
}

impl Formatted for User {
    // ok — the `self` position uses descriptive name "user", non-User param "style" matches
    fn format(user: User, style: String) -> String {
        ...
    }
}

struct Report {
    title: String
}

impl Formatted for Report {
    // compiler error — "s" doesn't match "style"
    fn format(report: Report, s: String) -> String {
        ...
    }
}
```

### Parameter and Return Type Matching

An implementation function's parameter and return types must match the interface function's, after the impl header's type arguments replace the interface's type parameters and the block's receiver replaces `self`.

- That holds for every function, including one that names `self` only in its return type (`fn make(n: Int) -> self` implemented for `Day` returns `Day`). A function the interface declares with no return type returns `Unit` in the implementation too.
- Each of the header's type arguments must name a type: `impl Add<Dbys, Day> for Day` is the error `unknown type "Dbys"`.
- A mismatch names the function the implementation must write, such as ``interface 'Add<Days, Day>' requires `fn add(lhs: Day, rhs: Days) -> Day` ``.
- The impl's own type parameters are fixed inside the impl: where the interface requires `T`, the function takes or returns `T`, never a concrete type and never another of the impl's parameters.
- A function-level type parameter may be renamed, but each one of the interface function's corresponds to exactly one of the implementation's. The implementation may not fix it to a concrete type, merge two into one, or replace it with one of the impl's parameters.

```nomi
interface Store<K, V> {
    fn get(store: self, key: K) -> Maybe<V>
}

struct Cache<T> {
    items: Map<String, T>
}

impl Store<String, T> for Cache<T> {
    // ok — V is T
    fn get(cache: Cache<T>, key: String) -> Maybe<T> {
        ...
    }
}

impl Store<String, T> for Shelf<T> {
    // compiler error — return type Maybe<Int> does not match Maybe<T>
    fn get(shelf: Shelf<T>, key: String) -> Maybe<Int> {
        ...
    }
}
```

An implementation function's `where` clause may only repeat bounds the call through the interface already guarantees: the interface function's own `where` bounds on the corresponding parameter, and, for one of the impl's parameters, the bounds on the impl block (`impl Show<T> for Cache<T> where T: Named`) and on the receiver's declaration. A call through the interface checks only those, so any other bound is an error; a bound on one of the impl's parameters belongs on the impl block.

### Function Name Collisions

If a type implements two interfaces that define the same function name, each
implementation function uses an interface-qualified name; use
interface-qualified calls the same way:

```nomi
import std/io

interface Speaker {
    fn speak(value: self) -> String
}

interface Performer {
    fn speak(value: self) -> String
}

struct Dog {
    name: String
}

impl Speaker for Dog {
    fn speak(dog: Dog) -> String {
        "${dog.name}: woof"
    }
}

impl Performer for Dog {
    fn speak(dog: Dog) -> String {
        "${dog.name} takes a bow"
    }
}

fn main() {
    my_dog = #Dog{name: "Rex"}

    // Disambiguate via interface-qualified calls
    io.print(Speaker.speak(my_dog)) // Rex: woof
    io.print(Performer.speak(my_dog)) // Rex takes a bow
}
```

Type-qualification cannot disambiguate here — `Dog.speak(my_dog)` names the concrete type, which both impls share. Only the interface qualifier can pick a contract, so interface-qualification is **required** for a function name a type implements under two interfaces.

That holds wherever the impls are: a file that imports only `Dog`, with the `Performer` impl in a third file, gets the same error for `Dog.speak(my_dog)`. A bare `speak(my_dog)` is rejected because interface function calls are always qualified. A file may expose a `speak` façade, but that façade still has to resolve to exactly one interface function for the receiver type.

A type's own function may not share a name with a function its interface impls write, in whichever file and order either is declared: Nomi does not overload, so beside `impl Multiply<Int, Box> for Box { fn multiply ... }`, an `impl Box { pub fn multiply(...) }` is the error `` `Box.multiply` is already `Multiply<Int, Box>`'s `multiply` for `Box`, and Nomi does not overload, so a call `Box.multiply(...)` would name both; give this function another name `` at the type function's name.

> **Display and Debug deliberately do *not* collide.** The two most prolific stdlib interfaces have *distinct* function names — `Display.to_string` and `Debug.inspect` — so a type can implement both without a same-name clash. Reach them through the interface (`Display.to_string(xs)`, `Debug.inspect(xs)`). The collision rule above is reachable only by *user* code that defines two interfaces sharing a function name.

When one type intentionally satisfies several contracts that genuinely share a
function name and signature, put each implementation in its own
`impl Interface for Type { ... }` block. The shared function name is resolved
by the interface qualifier at the call site.

### Composition: No Interface Inheritance

Nomi deliberately omits interface inheritance. There is no `extends` keyword and no parent/child relationship between interfaces. Relationships between contracts are expressed at use sites with `where` bounds, optionally named with a `typealias`:

```nomi
// Comparable is the prelude's `interface Comparable { fn compare(a: self, b: self) -> Ordering }`.
interface Sortable {
    fn sort_key(value: self) -> String
}

// Direct multi-interface bound at the consumer.
fn sort_direct<T>(list: List<T>) -> List<T> where T: Sortable and Comparable

// Named bound — `typealias` over `and`. Use sites read as a single name.
typealias SortableValue Sortable and Comparable

fn sort<T>(list: List<T>) -> List<T> where T: SortableValue
```

Each interface stands alone. A function that needs both contracts says so directly in its bound clause (or via a typealias that names the conjunction); nothing is implied by the interface declarations themselves. This keeps interface declarations local — no chain to chase — and makes every required contract visible at the consumer site.

An interface-bound alias (`typealias Name A and B`) is usable only in `where` bounds and in the RHS of another bound alias. Using it as a value type (parameter annotation, struct field, return type) is rejected by the checker with a pointer at the `where T: Name` form.

The cost of this design is a small amount of repetition at consumers that need several interfaces together; bound aliases collapse that to a single name. The benefit is that interface declarations carry no hidden constraints, refactoring an interface doesn't silently change requirements elsewhere, and there is no "where does function X live?" navigation question.

Heterogeneous collections of interface-implementing values — the use case `extends`-style hierarchies often serve in OOP languages (for example, `List<Event>` for mixed click/key/resize events) — are expressed in Nomi via enums with `embeds` instead. See §4 *Enums (Algebraic Data Types)* Embedded Types for the tagged-sum pattern that replaces the inheritance-flavored design.

### Interface Bounds on Generics

Generic type parameters can be constrained to types that implement a specific interface:

```nomi
fn sort<T>(list: List<T>) -> List<T> where T: Comparable
```

`T` must implement `Comparable`. The bound is also what the body may use. A generic body runs for every type argument its callers pass, so an interface it needs of a value of type `T` must be one of `T`'s bounds, from the function's `where`, its impl block's or its type's declaration. That covers an interface-qualified call or pipe, `"${value}"`, an ordering or arithmetic operator, and a call of a generic function bounding it.

- Without the bound the use is an error, `` `x` is a `T`, and `f` does not require Display of `T` ``, with a hint showing the signature with `where T: Display` added.
- A value that holds `T` (`xs: List<T>` in `"${xs}"`) is reported as `` `xs` holds values of `T` ``.
- On an interface impl the hint shows the bound on the block (`impl Display for Box<T> where T: Display`). On an inherent impl, whose block has no `where`, it shows it on the function.
- `Debug` needs no bound, since every type implements it, and neither does `==`, which compares structurally.

The compiler rejects calls with types that don't satisfy the bound: `sort([#{x: 1}])` fails with ``no impl of `Comparable` for `#{x: Int}`; anonymous struct types cannot implement `Comparable` ``.

The error's help offers what the program can write:

- For a type the program declares: `derive` when the interface is derivable (§12 *`derive` — Compile-time impl synthesis*), and an impl block spelled with the interface's required functions (``write an `impl Shape for Point` block with `fn area(s: Point) -> Float` ``).
- Where it declares neither the type nor the interface, the orphan rule forbids the impl, and the help says so.
- For an interface at most four types implement, it names them: `String.split("a1b", 1)` reports ``Int does not implement Matcher (required by `where M: Matcher`)`` with the help ``only std can implement `Matcher` for `Int`; `Codepoint`, `Regex` and `String` implement it``.
- For one that more types implement, it says to wrap the type: ``only std can implement `Hashable` for `Ordering`; wrap it in a type of your own that implements `Hashable` ``.

Multiple bounds are joined with `and`:

```nomi
fn describe<T>(value: T) -> String where T: Showable and Tagged {
    Tagged.tag(value) + " " + Showable.show(value)
}
```

The bound list is conjunctive — every interface in the list must be satisfied at every call site. There is intentionally no `or` operator: a disjunctive bound `T: A or B` could only call functions present in both `A` and `B`, so it adds nothing beyond what bounding on the common parent interface already gives you. The keyword `and` mirrors Nomi's boolean conjunction; symbolic forms like Rust's `+` or Swift's `&` are not used.

Generic headers introduce names only. Constraints are written in a `where` clause. On functions it appears after the return type; on type declarations it appears after the type parameter list and before the body:

```nomi
fn step_by<T, S>(r: Range<T>, by: S) -> Iter<T> where T: Comparable and Steppable<S> {
    #StepByRange{range: r, by}
}
```

All type parameter names are in scope throughout the full generic header and the `where` clause, so `Steppable<S>` refers to the same `S` declared in `<T, S>`.

```nomi
opaque struct StepByRange<T, S> where T: Comparable {
    range: Range<T>
    by: S
}
```

`where` is always a narrowing constraint. It adds requirements to an already-named type parameter; it never removes, weakens, or replaces bounds from the receiver type declaration.

### Calling Interface Functions in Generic Code

Inside a generic function, you don't know the concrete type — so you can't write `User.format(item, style)` (you don't know `item` is a `User`). Use the fully-qualified interface name to call the function:

```nomi
fn render<T>(item: T, style: String) -> String where T: Formatted {
    Formatted.format(item, style)
}

render(#User{name: "Alice"}, "pretty") // "User: Alice"

render(#Report{title: "Q1"}, "pretty") // "Report: Q1"
```

`Formatted.format(item, style)` means "call whichever `format` implementation `T` provides."

Named arguments work as expected — the interface's parameter names are the contract:

```nomi
Formatted.format(value: item, style: "pretty")
```

**Type-parameter-qualified calls.** In generic code, a value's type is often a parameter `T` bounded by an interface (`fn show<T>(x: T) -> String where T: Display`). The call can be qualified by the parameter, `T.to_string(x)`, as a generic form of qualified dispatch. The checker resolves `T` to the bound interface that declares the function. It rejects an unbounded `T`, a function no bound provides, and a call two bounds both declare, which must be interface-qualified instead. The call then selects the implementation for the concrete type bound to `self`, exactly like `Display.to_string(x)`.

Interface-qualified calls (`Interface.some_fn(value)`) are required in exactly two cases:

- When the static type is the interface: an existential, an interface-typed parameter, field or collection element whose concrete type is erased, so there is neither a concrete type nor a parameter to name.
- When two of a parameter's bounds declare the same function name: `T.some_fn` is ambiguous, so name the interface.

Everywhere a concrete type or its bounded parameter is in hand, type- or `T`-qualified calls work too. See "Implementations" above for when each reads more naturally.

### Generic Interfaces

Interfaces can have type parameters:

```nomi
interface Container<T> {
    fn get(container: self, index: Int) -> Maybe<T>
    fn size(container: self) -> Int
}
```

In interface definitions, `self` implicitly includes the type parameters — so `self` in `Container<T>` means the full implementing type with its type arguments. A generic implementation writes the concrete implementing type explicitly (`impl Container for Shelf<T> { ... }`); `T` is the type parameter declared by `Shelf`.

Interface arguments may be inferred from the implementation function signatures or written in the impl header when the interface identity needs to be explicit. For example, `impl Container for Shelf<T>` can infer the contained item type from `fn get(...) -> Maybe<T>`, while `impl Add<Days, Day> for Day` says up front that `Day + Days` returns `Day`.

#### Several instantiations for one type

A type may implement one generic interface at several type arguments. `impl Contains<String> for String`, `impl<C> Contains<Regex<C>> for String` and `impl Contains<Codepoint> for String` are three impls (the second's `<C>` declares the type parameter its argument names, since the receiver names none). So are `impl Add<Days, Day> for Day` and `impl Add<Weeks, Day> for Day`. The operator interfaces follow the same rule as every other generic interface. Two rules keep the impls apart:

- **Each writes its type arguments.** An impl whose header leaves them to be inferred beside another impl of the interface for the type is the error `` `Box` implements `Holds` more than once, so each impl writes its type arguments in its header ``, whose help is the header to write (`` write `impl Holds<Int> for Box` ``).
- **No two overlap.** Either every impl names its interface type arguments with distinct concrete types, or there is exactly one impl, which may be generic in them. `impl Holds<T> for Wrap<T>` beside `impl Holds<Int> for Wrap<T>` is the error `` overlapping impls: `Holds<T>` for `Wrap` is generic in its type arguments, so it covers `Holds<Int>`, which `Wrap` also implements ``. Two impls at the same arguments are a duplicate impl, `` duplicate impl: `Holds<Int>` is implemented for `Box` by modules main (function `holds`); a type implements an interface once at each set of type arguments ``.

The orphan rule applies to each impl as to any other (§12 *Foreign Types*): the interface, the receiver, or a type heading an input type argument is the module's own. So `impl Contains<Tag> for String` is allowed in the module that declares `Tag`, since `contains` takes a `Tag`, and `impl Contains<Int> for String` outside std is an orphan impl.

A call takes the impl its arguments' types choose, statically, and calls it directly. These all select the same way: `String.contains(s, "x")`, `Contains.contains(s, '-')`, a pipe stage `` s |> String.contains(Regex`\d`) ``, a partial capture `&String.contains(&1, "x")` where a `(String) -> Bool` is expected, an operator, and a generic call whose bound `where C: Contains<T>` the call solves (`all_present(s, ["a"])` takes `Contains<String>`).

A type argument that no parameter names, only the result, is chosen by the type the result is expected to have, as a generic call's result-only type parameter is (§6 *Bindings*). With `impl Make<Int> for Factory` and `impl Make<String> for Factory`, `n: Int = Factory.make(f)` calls the first.

When the arguments and the expected type do not choose one impl, the call is an error that names the candidates:

- `Box.holds(b, .Red)` with `Holds` implemented at `Color` and `Shade`: `` `Holds.holds` for `Box` has impls at `Color` and `Shade`; the argument's type does not choose one: annotate it ``.
- An unannotated `Factory.make(f)`: `` `Make.make` for `Factory` has impls at `Int` and `String`; only the result's type tells them apart, and nothing here expects one: annotate the result ``.
- An argument no impl takes: `` `Holds.holds` for `Box` has impls at `Int`, `String` and `Color`, and none takes `Float` ``.

An argument whose type its parameter decides (`.Variant`, a partial capture's open `&1` with nothing expected) does not choose.

A value held as an instantiation, `h: Holds<Int>` or a `List<Holds<Int>>`, takes any type with an impl at those arguments, and a call through it dispatches to that impl; a type implementing two instantiations is held as either.

```nomi
import std/io

interface Holds<T> {
    fn holds(b: self, x: T) -> Bool
}

struct Box {
    n: Int
    s: String
}

impl Holds<Int> for Box {
    fn holds(b: Box, x: Int) -> Bool {
        b.n == x
    }
}

impl Holds<String> for Box {
    fn holds(b: Box, x: String) -> Bool {
        b.s == x
    }
}

fn held_by<C, T>(c: C, x: T) -> Bool where C: Holds<T> {
    C.holds(c, x)
}

fn first_text(hs: List<Holds<String>>) -> Bool {
    case hs {
        [h, ..] -> Holds.holds(h, "a")
        [] -> False
    }
}

fn main() {
    b = #Box{n: 1, s: "a"}
    io.print(Bool.to_string(Box.holds(b, 1))) // True: Holds<Int>
    io.print(Bool.to_string(Holds.holds(b, "b"))) // False: Holds<String>
    io.print(Bool.to_string(held_by(b, "a"))) // True: the bound at String
    io.print(Bool.to_string(first_text([b]))) // True
}
```

Example implementation:

```nomi
import collections.Container

struct Shelf<T> {
    items: List<T>
}

impl Container for Shelf<T> {
    fn get(shelf: Shelf<T>, index: Int) -> Maybe<T> {
        Iter.get(shelf.items, index)
    }

    fn size(shelf: Shelf<T>) -> Int {
        Iter.count(shelf.items)
    }
}

s = #Shelf{items: ["a", "b", "c"]}

Shelf.get(s, 1) // Some("b")

Shelf.size(s) // 3

s |> Shelf.get(0) // Some("a")
```

A function can accept any `Container`:

```nomi
fn first<T>(container: Container<T>) -> Maybe<T> {
    Container.get(container, 0)
}

first(shelf) // Some("a")
```

Or **bound a type parameter** by the interface. Where an interface-typed parameter erases the concrete type, a bound keeps it — and the interface's type argument names the projected element:

```nomi
// `I` is some concrete iterator; `T` names its element type
fn saw_any<T, I>(it: I) -> Bool where I: Iter<T> {
    // `each_while` answers False when a consumer stopped the source, so
    // refusing every element asks "did this source have anything?".
    Iter.each_while(it, fn _x -> False) == False
}

saw_any([10, 20, 30]) // True — I = List<Int>, T = Int
```

This `<T>` is the same one the impl receiver names, seen from the other direction. When a type implements a generic interface once, the implementor determines the interface's type parameter, so the impl may leave it unwritten (`impl Iter for List<T>`, not `impl Iter<T> for List<T>`). A type that implements the interface at several type arguments writes them on each impl (§12 *Several instantiations for one type*).

The parameter earns a name where the implementor is unknown: an interface-typed parameter (`container: Container<T>`) or a bound (`I: Iter<T>`), abstracting over an arbitrary conformer and projecting its element type. The projection resolves by inference:

- `saw_any([10, 20, 30])` pins `I = List<Int>` and `T = Int` from the argument, because List's one impl of `Iter` makes the element type a function of the implementor.
- A type parameter that only a bound and the result name is projected the same way, wherever the call sits: `plus(Day(10), Days(4))` for `fn plus<L, R, Out>(lhs: L, rhs: R) -> Out where L: Add<R, Out>` is a `Day`, because `impl Add<Days, Day> for Day` is Day's impl of `Add` at `Days`.
- When the subject has several impls, the call's arguments and expected type choose among them. A bound they leave open is the error `` `Box` implements `Holds` at `Int` and `String`, and the call's arguments do not choose one for this bound: annotate them ``.

This is the multi-parameter interface encoding of associated types: there is no separate associated-type declaration or projection syntax (no `I::Item`).

### Foreign Types

The same `impl Iface for Type { ... }` form can implement an imported interface for a local type, a local interface for an imported type, or any combination where the orphan rule permits it:

```nomi
import users.User

interface Html {
    fn to_html(value: self) -> String
}

impl Html for User {
    fn to_html(user: User) -> String {
        "<span>${user.name}</span>"
    }
}
```

Any file that can see the impl calls it through the implementing type or the interface — `User.to_html(user)` or `Html.to_html(user)`. Coherence guarantees at most one `Html` impl for `User` program-wide, so there is never anything to disambiguate by location.

A std generic container is an imported type like any other, so an interface of the module's own may be implemented for it: generically (`impl Show for List<T> where T: Show`), at a partly concrete instance (`impl Show for Map<String, V> where V: Show`) or at a concrete one (`impl Sized for List<Int>`). The call `Show.show([[1], [2]])` takes the `List<T>` impl at `T = List<Int>`, whose `T.show` takes it again at `T = Int`.

A concrete instance beside a generic impl of the same interface over the same container is a duplicate impl. A std interface on a std container is an orphan impl, unless a type the module declares heads an input type argument (the orphan rule below).

An impl block is part of a program when its file is, and a file is part of a program when some file in the program imports it. Once it is, the impl applies everywhere in the program, including files that do not import its file. A file that holds only impls for types and interfaces declared elsewhere is brought in with an import that names nothing from it (`import html_impls`); that import is used when the program uses one of those impls (§14 *Unused imports are errors*). The standard library's impls are always part of the program.

**Orphan rule.** An `impl Iface for T { ... }` block must have either `Iface` or `T` declared in the current Nomi module (the directory tree rooted at `nomi.toml` + `go.mod`, per the module model in §14 and the [tooling reference](/tooling/modules-and-dependencies/)). A program outside any module is one module of its own, rooted at its project root ([tooling reference](/tooling/projects/#project-root-discovery)), so `impl Debug for Bool` in a lone script is an orphan impl too.

A third-party module that owns neither side cannot write the impl directly; the usual escape is a wrapper (newtype) the module owns. The whole-program collision check is the correctness backstop. The orphan rule is the hygiene layer that makes "two libraries both implementing `Display` for `Int`" unrepresentable.

**A local type argument.** An impl of a foreign interface for a foreign receiver is also allowed when a type the module declares heads one of the interface's type arguments, and that argument is an *input*. A unit library that declares `Rate` may write `impl Multiply<Rate, Decimal> for Decimal`, and then `d * rate` works wherever the impl is part of the program:

```nomi
import std/io

struct Rate {
    per_unit: Decimal
}

impl Multiply<Rate, Decimal> for Decimal {
    fn multiply(lhs: Decimal, rhs: Rate) -> Decimal {
        lhs * rhs.per_unit
    }
}

fn main() {
    rate = #Rate{per_unit: 4.25d}
    io.print(Decimal.to_string(12.5d * rate)) // 53.125
    io.print(Decimal.to_string(Decimal.multiply(2d, rate))) // 8.50
    io.print(Decimal.to_string(2d * 3d)) // 6: std's impl
}
```

A type argument is an input when the interface names its type parameter in a parameter type of one of its functions: `Rhs` in `Multiply<Rhs, Out>`, whose `multiply(lhs: self, rhs: Rhs) -> Out` takes it, and `T` in `Contains<T>`. One the interface names only in results, as `Multiply` names `Out`, is not. A type parameter named by both a parameter and a result is an input. The impl must also meet three conditions, which are Rust's (RFC 2451) narrowed to inputs:

- **The local type heads the argument.** `Rate` and `Rate<Int>` count; `List<Rate>` does not, since `List` is std's and std keeps the freedom to implement an interface generically over its own container in that position. The error says `` `Rate` is declared in this module but does not head the type argument `List<Rate>` ``.
- **No bare type parameter comes first.** Neither the receiver nor a type argument before the local one is a bare type parameter: `impl<T> Multiply<Rate, T> for T` would claim every type as its receiver, std's own included, and is the error ``its receiver is the bare type parameter `T` ``.
- **Not generic in that position.** `impl Contains<Tagged<T>> for List<T>` names no one concrete argument where the local type stands, and is the error ``the impl is generic in `Contains`'s type parameter `T` (`Tagged<T>`)``.

A local type in a result-only position is still an orphan impl: ``impl Multiply<Decimal, Rate> for Decimal`` is the error `` `Rate` stands in `Multiply`'s type parameter `Out`, which only results name ``. It would compete for calls that already exist: an unannotated `m * 2d` would have two results to choose between.

std's `Literal` admits no impl this way (``a typed literal's handler is chosen by its type alone``). A typed literal's handler is chosen by its type and not by an argument (§18 *Typed literals*), so a library's `impl Literal<Rate, ..> for Date` would take `Date"2024-01-01"` away from std's impl. Any other impl whose interface and receiver are both foreign is an orphan impl whose message says one of the three must be the module's own.

The rule keeps coherence because only the module that declares `Rate` can write an impl naming it. Another module may import `Rate`, but `Rate` is not its own, so its `impl Multiply<Rate, Decimal> for Decimal` is an orphan impl.

Two libraries can each add their own instantiation to one std interface and receiver, `Multiply<Rate, Decimal>` in one and `Multiply<Shares, Decimal>` in another. Both stand in one program beside std's `Multiply<Decimal, Decimal>`, because they name distinct concrete type arguments (§12 *Several instantiations for one type*). A call takes the impl its arguments choose, as for any receiver with several impls. Since the local type is an input, a new impl answers only calls that pass one.

An impl generic in that type argument beside them is the overlap error of that section. When the generic impl is std's, the error is reported at the program's impl: `impl Contains<Rate> for List<Rate>` beside std's `impl Contains<T> for List<T>` is ``overlapping impls: std's `Contains<T>` for `List` is generic in its type arguments, so it covers `Contains<Rate>`, which this impl implements``. Between two of the program's own impls the generic one reports it, as above.

The cost falls on the owner of the interface and the receiver: once such impls exist, adding an impl generic in that position overlaps them.

### Display and Debug

`Display` and `Debug` are stdlib interfaces with the same signature shape but *distinct function names*, distinguished by audience:

```nomi
pub interface Display {
    fn to_string(value: self) -> String
} // for users

pub interface Debug {
    fn inspect(value: self) -> String
} // for developers
```

The names differ deliberately so the two don't collide, leaving both freely callable type- or interface-qualified (`Point.to_string(p)` / `Display.to_string(p)`, `Point.inspect(p)` / `Debug.inspect(p)`). Dispatch sites:
- `${expr}` (string interpolation) and `io.print(expr)` — `Display.to_string(expr)`
- `io.inspect(expr)` — `Debug.inspect(expr)`

An impl that renders its own receiver through the function it defines never returns, and is a compile error at the rendering:

- In `impl Display for Foo`, `fn to_string(foo: Foo)` may not contain `"${foo}"`, `io.print(foo)`, `io.write(foo)`, `Display.to_string(foo)` or `Foo.to_string(foo)`.
- In `impl Debug for Foo`, `fn inspect(foo: Foo)` may not contain `io.inspect(foo)`, `dbg foo`, `Debug.inspect(foo)` or `Foo.inspect(foo)`.

A plain binding of the receiver (`same = foo`, then `"${same}"`) is the same value and the same error. Rendering a field (`"${foo.name}"`), another value of the type (`"${node.left}"` in a tree), or the receiver through the other interface is legal:

```
"${foo}" calls Display.to_string(foo), the function being defined, so it never returns
help: Debug.inspect(foo) renders its fields
```

The same holds for equality, ordering and hashing:

- In `impl Equatable for P`, `fn equal(a: P, b: P)` may not compare its own arguments with `==` or `!=`, or pass them to `Equatable.equal` or `P.equal`.
- In `impl Comparable for P`, `fn compare(a: P, b: P)` may not compare them with `<`, `>`, `<=` or `>=`, or pass them to `Comparable.compare` or `P.compare`.
- In `impl Hashable for P`, `fn hash(p: P)` may not pass `p` to `Hashable.hash` or `P.hash`.

Each dispatches back to the function being defined with the values it was given, so it calls itself forever. It is a compile error at the comparison, whose help says to compare the fields instead or to write `derive Equatable for P`. A plain binding of an argument is the same value. Comparing or hashing a field is legal, even a field of type `P`, as in a tree whose `equal` compares its children with `==`:

```
`a == b` calls P's `equal`, the function being defined, with its own arguments, so it calls itself forever
help: compare the fields instead (`a.field == b.field`), or write `derive Equatable for P`
```

The two interfaces have **opposite default policies**:

- **`Debug` is universal and automatic.** Every value can be passed to `Debug.inspect` with no derive and no hand-written impl. A declared type that doesn't supply an impl gets a structural one, byte-identical to `derive Debug`, so `io.inspect(x)` never fails for a missing impl. There is no `where T: Debug` bound to write: every type satisfies Debug, including bare type variables and interface existentials, so `Fragment<Display>` and `List<SomeInterface>` are inspectable. See §12 *Display and Debug* for precedence and the opaque and host rules.
- **`Display` stays opt-in.** A type must supply an `impl Display for T { ... }` block or `derive Display`; without one, rendering a value of it is a compile error: `"${p}"` reports ``no impl of `Display` for `P` ``, and `io.print(p)` reports ``P does not implement Display (required by `where T: Display`)``.

The result is a two-tier story: **Debug = universal floor (always available), Display = curated human form (opt-in).**

#### Custom types

**Debug is always available** for custom types (auto-synthesized — see §12 *Display and Debug*); the table below describes how each construct gets its rendering. **Display** must be opted into.

| Construct | Display source | Debug source |
|---|---|---|
| `struct T {...}` | `impl Display for T { fn to_string(...) }`, or `derive Display` (else errors) | auto-synthesized structural impl, unless overridden by `impl Debug for T { fn inspect(...) }`, or `derive Debug` |
| `enum E { ... }` | same | same |
| `type T Foo` (distinct, all flavors) | same | same |
| `opaque struct/enum/type` | only the owning file can declare or derive an impl; outside callers depend on what the file exposes | auto default is **name-only** `<opaque T>` (never structural — would leak hidden internals); the owning file may write `impl Debug` plus `fn inspect(...)`, or `derive Debug`, for richer output |
| `host type T` (declared) | `impl Display for T { fn to_string(...) }` (else errors) | auto default is the **bare type name** `T` (internals are host-side, nothing structural to render), including for a Go-handle value; `impl Debug for T { fn inspect(...) }` overrides, wherever the value is nested |
| `interface I` (existential value) | runtime dispatches on the concrete type; concrete must have a Display impl | runtime dispatches on the concrete type, which always has Debug |

`derive Display` synthesizes a structural impl mirroring `derive Debug`'s shape:

- **Struct**: `#TypeName{f1: Display(v1), f2: Display(v2), ...}`, `#TypeName{}` for empty.
- **Enum (bare variant)**: `VariantName`.
- **Enum (positional arity n)**: `VariantName(Display(p0), Display(p1), ...)` — no enum-name prefix, matching how `derive Debug` formats variants. The arity is the declaration's: a payload declared as a tuple type (`Node #(Tree, Tree)`) has one per element and renders flat, `Node(Leaf(1), Leaf(2))`, as its flat call form builds it; any other payload has arity 1, so a type parameter that holds a tuple renders it with its own parentheses, `Some(#(1, 2))`, in a user enum (`Has T`) as in `Maybe`.
- **Enum (struct payload)**: `#VariantName{f: Display(v), ...}`, unqualified like the other variants.
- **Enum (embedded variant)**: bare delegation to the embedded value's Display.
- **Distinct primitive**: `TypeName(Display(inner))`.
- **Distinct tuple**: `#TypeName(Display(inner.0), Display(inner.1), ...)`, the named tuple literal.
- **Distinct over a map, vector or set**: the call form around the inner value, `Kvs(%{"a" => 1})`, `Path(#[1, 2])`, `Tags(%["a"])`.
- **Distinct zero-sized**: bare `TypeName`.

The `derive Debug` entry uses the same shape with Debug on each nested value. Concrete consequence: a type without a `String` field gets byte-identical output from `derive Display` and `derive Debug`; with a String field, Display has unquoted strings, Debug has quoted.

#### Non-structural value kinds — Debug placeholders, no Display

Some runtime value kinds have no declaration to render structurally. Because Debug is universal, `io.inspect` on them yields a deterministic placeholder (no addresses, test-stable) rather than an error; they have no **Display**, so interpolating or printing one is an error:

| Kind | `Debug.inspect` (`io.inspect`) | `Display` (`${...}` / `io.print`) |
|---|---|---|
| Function / builtin values | `<function>` | errors — no meaningful Display |
| `Task` / `Sender` / `Receiver` | `<task>` / `<channel>` | errors |
| `Context` | `<context>` | errors |
| Lazy `Iter` (an adapter or constructor result such as `Iter.map(xs, f)` or `Iter.from(0)`, before materializing) | `<iter>` | errors |

Iters are lazy by design. Rendering the elements would have to consume the iterator (observable cost and state change, and no end for an infinite one), so inspecting one prints `<iter>` and leaves it unconsumed: it still yields every element afterwards. The placeholder is the same nested in a container (`[<iter>]`) and in a failed assertion's `values:` row. To see the elements, materialize first with `Iter.to_list(it)` and inspect the result.

An `Iter<T>` position holding a source rather than a pipeline (`fn show(xs: Iter<Int>)` called with `[1, 2]`) holds that source, so it inspects as that value: `[1, 2]`. The same holds for a Range (`1..=3`), a value of a type with its own `impl Iter` (`#Countdown{from: 3}`), and a collection of declared values (`[#Point{x: 1, y: 2}]`).

For a declared type, the compile error names the type that lacks an impl, so the fix (add an `impl Display for T { ... }` block or `derive Display`) is clear from the message. A function value has no Display, and the error says so (``no impl of `Display` for `(Int) -> Int`; a function value has no `Display` ``). A tuple or anonymous struct is Display exactly when each part is, so `"${#(1, f)}"` reports the function and `"${#(1, p)}"` reports `p`'s type when it has no impl.

> **Status: not yet implemented.** For a lazy `Iter`, `"${it}"` and
> `io.print(it)` pass the type checker; the program is then refused before it
> runs with a "not supported yet" error ([tooling reference](/tooling/when-code-cannot-run-yet/)) rather than a type error.

Two separate interfaces with distinct function names — `Display` with `to_string`, `Debug` with `inspect` — but **opposite default policies**: Debug is the universal floor (always available), Display is the curated, opt-in human form.

- **`Display`**: user-facing presentation, **opt-in**. Format is a UI choice, so authors usually hand-write per type. Used by string interpolation `${value}` and by `io.print` (both dispatch through `Display.to_string`). Derivable via `derive Display` (§12 *`derive` — Compile-time impl synthesis*); the synthesized form is the structural shape with strings unquoted, a convenience rather than a substitute for a hand-written presentation impl. A type with no Display impl errors at the dispatch site.
- **`Debug`**: structural representation, **universal and automatic**. Every value is `Debug.inspect`-able with no derive or hand-written impl. The compiler synthesizes a structural impl at compile time (no reflection; byte-identical to `derive Debug`) for every declared type that doesn't supply one.
  - So `io.inspect(x)` never errors for a missing impl, and there is no `where T: Debug` bound to write: Debug is satisfied by every type, so generics and interface existentials like `Fragment<Display>` inspect freely.
  - Used by explicit `Debug.inspect(value)` calls and by `io.inspect`.

**Precedence** (highest first): an explicit hand-written `impl Debug` > explicit `derive Debug` > auto-synthesized structural impl. Auto-synthesis fires only for types lacking *any* explicit Debug, so an override always wins.

**Opaque rule.** The auto Debug default for an `opaque struct/enum/type` is **name-only** (`<opaque T>`), never structural — a structural default would leak exactly the internals `opaque` exists to hide. The owning file opts into richer output by writing a `Debug.inspect` function or `derive Debug` (a deliberate structural override of the name-only default; see §12 *Opaque types*).

**Host type rule.** A declared `host type` also gets a name-only default, rendered as the **bare type name** (`True`, not an `<...>`-marked form). The declaration has no payload shape the compiler can see, the same shape as a zero-sized distinct, and those inspect as their bare name (`type Expired` → `Expired`). The bare name makes `embeds`-variant delegation come out right: an enum embedding a zero-sized host singleton (`Bool`'s `embeds True`) inspects as the variant name, and a bare singleton value bound out of an `embeds` pattern inspects the same way. A sibling `impl Debug for T` overrides the default, like anywhere else (`Int`, `Decimal`, `Dynamic`, …).

The rule is the same for a host type whose values are opaque Go handles (std's `Regex`, a user's `go`-bound or embedder-provided `host type`): its Debug is its own `impl Debug` when it declares one, at the top level and nested in a struct, payload, tuple or collection, and otherwise its bare type name. `Regex` declares one that renders the typed literal that builds it (`` Regex`\d+` ``, or `` Regex"a`b" `` when the pattern holds a backtick); a handle type that declares none inspects as its bare name.

**Non-structural value kinds.** Value kinds with no declaration to render — function/builtin values, `Task`, a channel half, `Context`, a lazy `Iter` — get deterministic Debug placeholders (`<function>`, `<task>`, `<channel>`, `<context>`, `<iter>`); `Unit` is a declared `host type` and inspects as its bare name, `Unit`; Display on them still errors. (Tuples and anon structs render structurally via language intrinsics.) See §12's "Non-structural value kinds" table.

**Same-named types.** Dispatch is keyed by a type's nominal identity (declaring file, name), so two types that share a name — a user `enum Direction` and `std/comparable.Direction`, or a `Point` in each of two files — each keep their own Debug impl, like any other impl.

The two export *different* function names — `Display.to_string` and `Debug.inspect` — so a value implementing both is called unambiguously either way: `Point.to_string(p)` for the Display form, `Point.inspect(p)` for the Debug form (type- or interface-qualified). This is why neither needs disambiguation despite being the most widely-implemented pair.

This is the Rust split (`std::fmt::Display` vs `std::fmt::Debug`) in Nomi's call conventions, except Nomi makes Debug *universal*, as Go's `%v` and Python's `repr` are, through compile-time synthesis rather than runtime reflection.

Stdlib ships hand-written `impl Debug` impls for primitives and containers (`Int`, `Float`, `String`, `List`, `Vector`, `Map`, `Set`, `Range`, …); `Bool` rides the auto path like any other non-customizing type (the auto enum impl renders its `embeds` variants as the bare variant name, coinciding with Display). For `Int`/`Float`/`Bool` the format coincides with Display since the literal source matches the user-facing form, while `Debug.inspect("hello")` returns `"hello"` (quoted, escaped) where `Display.to_string("hello")` returns `hello` (bare).

### Derive

Deriving an interface is its own declaration, `derive Iface for Type`
(§12 *`derive` — Compile-time impl synthesis*, §12). Nomi has no decorators: an `@name` line is a parse error
(`` `@uses` is not supported: Nomi has no decorators ``).

### `derive` — Compile-time impl synthesis

> **Limitations.** Interface-typed fields (existentials) are not checked at the `derive` site, since the checker cannot know the concrete type at run time; a missing inner impl surfaces at run time as "no impl found".
>
> The derived Hashable mix is `* 31 + h`, as Java's string hash is. It is fine for in-process bucketing, but collisions are easy to construct: `Hashable.hash(#Point{x: 0, y: 31}) == Hashable.hash(#Point{x: 1, y: 0}) == 31`.

> **`derive Debug` is redundant.** Debug is **universal and automatic** (§12 *Display and Debug*): the compiler synthesizes a structural Debug impl, byte-identical to `derive Debug`, for every declared type that lacks one. You never need to write `derive Debug`. The only reason to write `impl Debug` is to *override* the default, for example a **structural** override on an opaque type, whose default is the name-only `<opaque T>` (see Opaque types below). `derive Debug` stays valid as the explicit form of what happens automatically; the examples in this section keep it for illustration.

> **Same-file constraint.** A `derive Iface for Type` declaration must sit in the **same file and scope as the type's declaration** — an `impl Iface for Type { ... }` block can't be derived, and a cross-file derive is rejected (structural derivation reads the type's fields/variants, which live with the declaration). The derivable protocols are `Equatable`, `Hashable`, `Comparable`, `Display`, `Debug`, `ToJson`, `FromJson`, and `Variants`.

A `derive Iface for Type` declaration instructs the compiler to synthesize that interface's impl based on the type's structure. Write one derive declaration per interface. The synthesized impls are byte-identical to hand-written ones:

```nomi
struct Point {
    x: Int
    y: Int
}

derive Equatable for Point
derive Hashable for Point
derive Debug for Point
```

is equivalent to writing the impls out by hand:

```nomi
struct Point {
    x: Int
    y: Int
}

impl Equatable for Point {
    fn equal(a: Point, b: Point) -> Bool {
        a.x == b.x and a.y == b.y
    }
}

impl Hashable for Point {
    fn hash(p: Point) -> Int {
        Hashable.hash(p.x) * 31 + Hashable.hash(p.y)
    }
}

impl Debug for Point {
    fn inspect(p: Point) -> String {
        "#Point{x: ${Debug.inspect(p.x)}, y: ${Debug.inspect(p.y)}}"
    }
}

```

The user never writes the synthesized functions; they exist at compile time and dispatch like any other impl.

#### Derive args and scope

Imports cover the names the file's **visible text** writes, and a `derive Comparable for Point` declaration *names* `Comparable` in the source. So each derived interface resolves through ordinary scope. It counts as a use of the protocol name, go-to-definition on it jumps to the interface declaration, and naming a protocol that isn't in scope is a compile error pointing at the line with the exact import to add (``` `Comparable` is not in scope — import `std/comparable.Comparable` ```).

Derive options are visible text too: `derive ToJson for User with #ToJson.Options{rename_all: Json.Case.Camel}` keeps the owner imports for `ToJson` and `Json` live; importing `Json.{self, Case.Camel}` and writing `rename_all: Camel` keeps both `Json` and the imported variant live instead.

Prelude-exported protocols are in scope automatically for user files; protocols that are not in the prelude, such as `ToJson` and `FromJson`, are imported explicitly. `Debug` is the one exemption: it is compiler-known universally (§12 *Display and Debug*), so `derive Debug for Type` carries no scope requirement.

Names that only the **synthesized** code uses never need an import in the deriving file: `Ordering` and its variants, `True` and `False`, the interface-qualified recursive calls (`Equatable.equal(...)`, `Comparable.compare(...)`, …), and the std functions a body calls (`derive FromJson` uses `Map.get` without the file importing `std/maps`). A file deriving a protocol imports exactly the protocol names its `derive Iface for Type` declarations write. Hand-written `impl Display for T { ... }` blocks still require `Display` in scope.

#### v1 derivable protocols

| Protocol | Synthesis rule |
|----------|---------------|
| `Equatable` | Pairwise field equality with `==` short-circuiting on first false. For enums: variants must match before payload comparison. |
| `Hashable` | Left-fold mix `Hashable.hash(value.f0) * 31 + Hashable.hash(value.f1) * 31 + ...` over each field. For enums: variant tag (declaration index) is mixed in via the same `* 31 + h` chain ahead of the payload hashes. Collision-prone for small-int patterns; see callout. |
| `Comparable` | Lexicographic by field declaration order, short-circuiting on first non-equal. For enums: earlier-declared variant < later-declared, ties broken by payload comparison. |
| `Debug` | Structural string in literal-shape form. For struct `#Point{x: 3, y: 4}` → `"#Point{x: 3, y: 4}"`. For enum `Shape.Circle(5.0)` → `"Circle(5.0)"` (the variant, with no enum-name prefix). |
| `Display` | Same structural shape as `Debug`, but nested `String` values render **unquoted** — `#C{name: bob}` where Debug emits `#C{name: "bob"}`. A convenience default; authors usually hand-write a `Display.to_string` function for real user-facing presentation (see below). |
| `ToJson` | Struct fields encode as JSON object keys; distinct wrappers encode through their inner value; enums encode as strings for bare variants and externally-tagged objects for payload variants. To JSON text, `Json.encode_as(value)` converts and encodes in one call. `#ToJson.Options{rename_all: ...}` controls generated field keys with a `Json.Case` variant. |
| `FromJson` | Struct fields decode from JSON objects, with missing `Maybe<T>` fields as `None` and missing defaulted fields from their declaration defaults; distinct wrappers decode through their inner value; enums decode what derived `ToJson` writes (below). `#FromJson.Options{rename_all: ...}` controls expected field keys with a `Json.Case` variant. |
| `Variants` | Enums only, and only an enum without type parameters whose variants all carry no data. `variants()` takes no argument and returns a `List` of every variant in declaration order, the order derived `Comparable` ranks them in: `derive Variants for Coin` gives `Coin.variants() == [Coin.Penny, Coin.Nickel, Coin.Dime, Coin.Quarter]`. Generic code calls it through a bound (`T.variants()` with `where T: Variants`). Deriving it for a struct, a distinct type, a generic enum, or an enum with a variant that carries data is a compile error at the derive that names the reason (`` `derive Variants for Shape`: variant `Shape.Circle` carries data, and `Variants` lists only variants that carry none; ... ``). |

A derived `FromJson` decodes an enum from what derived `ToJson` writes: a bare variant from the string of its name, and a payload variant from an object whose key is its name (an array for a tuple payload, an object of the fields for a struct variant). A mismatch is an error naming the variant and field that did not match.

Callers name the `FromJson` target with the implementing type (`User.from_json(value)`), an explicit type argument on the interface (`FromJson.from_json<User>(value)`), or an expected type (`user: User = FromJson.from_json(value)?`). From JSON text, `Json.decode_as` decodes and converts in one call, named the same ways (`Json.decode_as<User>(text)`, `user: User = Json.decode_as(text)?`), and its error, `Json.Error`, holds either step's.

`Display` **is** derivable: `derive Display` synthesizes the same structural shape as `derive Debug`, except nested strings render unquoted (`#C{name: bob}` where Debug emits `#C{name: "bob"}`). It is a convenience for throwaway output and for generic code that needs *some* `Display` impl to satisfy a bound.

Real user-facing presentation usually wants a per-type choice rather than the structural dump, so authors typically hand-write a `Display.to_string` function instead. This is the split Rust draws between `Debug` (derived) and `Display` (hand-written), except Nomi also lets you derive `Display` when the structural form is good enough.

#### Field-type requirements

`derive Iface for Type` where the type's fields don't themselves implement `Iface` is a compile error at the derive site (not deep in synthesized code). E.g., `derive Equatable for Wrapper` on a `struct Wrapper` with `id: User` requires `User: Equatable`.

#### Generic types

A derive on a generic type synthesizes the needed interface bound implicitly:

```nomi
struct Box<T> {
    value: T
}

derive Debug for Box<T>
```

synthesizes `impl Debug for Box<T> { fn inspect(b: Box<T>) -> String { ... } }`. For most protocols the implied `T: Iface` bound is real (calling errors at the call site if it isn't satisfied) — but **`T: Debug` is vacuous**: Debug is universal (§12 *Display and Debug*), so every `T` satisfies it and `Debug.inspect(box)` always type-checks. (For `Equatable`/`Hashable`/`Comparable`/`Display` derives the implied bound on `T` is still enforced.)

#### Distinct types

`derive Iface for Type` on a distinct type delegates to the inner type:

```nomi
type Id Int

derive Hashable for Id
```

produces `Hashable.hash(Id(n))` = `Hashable.hash(n)`.

#### Opaque types

The `derive` entry is permitted on `pub opaque` types. Opacity describes the *construction surface* the file hides; an author writing `derive Debug` on an opaque type opts in to exposing structural output through Debug, as part of the file's API. The `Equatable`/`Hashable`/`Comparable` derives don't leak structure (their outputs are `Bool` / `Int` / `Ordering`); `Debug` does, by the author's choice.

The automatic Debug default for an opaque type is **name-only** (`<opaque T>`, §12 *Display and Debug*), so the universal floor never leaks hidden internals. Writing `derive Debug` (or a hand-written `Debug.inspect` function) on an opaque type is therefore a deliberate **structural override** of that default. The explicit form means something here, unlike on a non-opaque type where it is redundant. The stdlib keeps `derive Debug` on `int.NonZeroInt` and `int.PositiveInt` for this reason: without it `NonZeroInt(5)` would inspect as `<opaque NonZeroInt>`.

Spec note: `derive Debug` on a type with sensitive fields (tokens, passwords, credentials) leaks those fields through Debug output. Hand-write a `Debug.inspect` function and redact rather than relying on the derive.

#### Host types

The `derive` entry on a declared `host type` is the author's **assertion that the type has trivial structure**: a zero-sized singleton with exactly one inhabitant (the `True`/`False` shape). The declaration has no payload shape the compiler can see, so the synthesized bodies are constants:

- `Equatable.equal` returns `True`, `Comparable.compare` returns `Equal`, and `Hashable.hash` returns `0`. All values are equal and hash equally, so the equals/hash agreement law holds.
- `Debug` and `Display` derives render the bare type name, as universal Debug's host-type default does (§12 *Display and Debug*), so `derive Debug` on a host type is the explicit spelling of what happens automatically.
- There are no field-type requirements to check.

A **value-carrying** host type (such as `Instant`) would get wrong impls from these constant bodies, by rule. Such a type hand-writes host-backed impls (`host fn` items satisfying `impl` entries), as every such stdlib type does.

#### Manual + derive collision

Combining a `derive Iface for Type` declaration and a manual `impl Iface for Type { ... }` block for the same type is a compile error. This catches the bug where the user added a manual impl but forgot to remove the corresponding derive. Mitigate by removing one of the two.

#### Customization

There is only the per-entry derive and its `with` options. There is no per-field exclude or rename, and no user-definable derive.

### Derive interaction with visibility

Structural derivation introduces no visibility of its own. A `derive Iface for Type` declaration produces an impl whose visibility is inherited from `Iface`, identical to a hand-written conformance for that interface (per §14 *Visibility* / §12).

(Interface impls themselves are `impl Iface for Type { ... }` blocks; their visibility rule lives in §12.)

### Derive targets — summary

Attached test prompts may attach to declarations and contribute runnable test
cases. Structural derivation is requested with the `derive Iface for Type`
declaration (§12 *`derive` — Compile-time impl synthesis* / §12): it targets `struct`, `enum`, distinct `type`, and
`host type` declarations.

### Interface values

A value of interface type may hold any implementor, and an interface
requires nothing of its implementors but its own functions; there are no
supertraits. So the interfaces a value of type `Scale` can be used at are
`Scale` itself, `Debug`, `Equatable` and `Hashable`. Every type has a
`Debug`, and equality and hashing need nothing of the implementor (below).
Using any other one on it (`Display.to_string(other)`, `"${other}"`, `a <
b`, `Iter.sort(scales)`, a generic call whose bound names another interface,
or the same through a `List<Scale>`) is an error at the use, `` `other` is a
`Scale`, and Scale does not require Display of its implementors ``, whose
hint writes a type parameter bounded by both: `fn f<T>(other: T) -> String
where T: Scale and Display`. `Comparable` is never satisfied, since two
values of different types have no order, and its error says so: `` `a` is a
`Scale`, and Scale does not require Comparable of its implementors: values
of different types have no order ``.

`==` and `!=` on two values of interface type compare the values they hold,
and a `Set` element or a `Map` key of interface type (`Set<Scale>`,
`Map<Scale, Int>`, `Map<List<Scale>, Int>`) matches by the same rule. Two
values held as different concrete types are unequal: a `Point` and a `Spot`
with the same fields, an `Int` and a `String`, a `List<Int>` and a
`List<String>` (each empty), or a value of an enum with an `embeds` variant
and a value of the struct it embeds. Two values of one concrete type compare
as `==` on that type does (§5 *Equality and Ordering Semantics*): through its hand-written `impl Equatable`
when it has one, structurally otherwise. Hashing follows the type's
hand-written `impl Hashable`, as a key of that type does (`Map<K, V>`).
This holds for std's `Display` and `Debug` as for an interface of your own:
two empty lists of different element types held as `Display` are two
values, and an `embeds` enum's value held as `Display` renders through the
enum's `impl Display`, not the one of the struct it embeds.

A value of interface type, a generic interface's instance (`Has<Int>`)
included, therefore satisfies an `Equatable` or `Hashable` bound with that
meaning: `List.contains(scales, s)`, `Iter.contains`, `Iter.chunk_by` with
an interface-valued key, `Iter.to_set`, a function of your own `where T:
Equatable` or `where T: Hashable` given a `Scale`, and a `derive Equatable`
or `derive Hashable` on a struct with a `Scale` field each compare and hash
the held values that way. `Equatable.equal(a, b)` on two `Scale` values is
`a == b`, and `Hashable.hash(s)` is the hash a `Set<Scale>` gives `s`, so two
values `==` calls equal hash alike. An `Iter<T>` value is the exception: it
is a function and has no equality (§5 *Equality and Ordering Semantics*).

A call through the interface on such a value needs nothing but the receiver
to be the implementor. `Sized.same(e)` with `fn same(x: self) -> self`, a
result holding `self` (`#(self, self)`), a second `self` argument, or a
parameter holding `self` values (`xs: List<self>`) would each need the
implementor's own type, which a `Sized` value does not name, so each is an
error at the argument, `` `Sized.same` cannot be called on `e`, a `Sized`:
its result is `self`, the implementor's own type, and a `Sized` value does
not say which implementor it holds ``, with a hint naming a type parameter
bounded by `Sized`. A function with no `self` parameter
(`fn make(n: Int) -> self`) called through the interface is an error unless
where the result goes names the implementor (`p: Pot = Sized.make(1)`) or
the call is in one of the interface's own defaults: `` `Sized.make` has no
`self` parameter, so this call does not say which implementor of Sized runs
``. This is the rule Rust calls object safety. Through the implementing type
(`Pot.same(p)`) or a bounded type parameter (`T.same(t)`) every one of these
calls is fine.

A generic function that instantiates itself at an ever-growing type
(`fn grow<T>(x: T)` calling `grow(#Box{inner: x})`) has no finite set of
instantiations, so it is a compile error at the call that grows the type
(§4 *Generics*).

Heterogeneous collections have two spellings, and both are supported. Use an
enum with pattern matching when the alternatives are a closed, known set;
use an interface-typed collection when the set is open and callers supply their
own conforming types (§4).

## 13. Iteration

Nomi has two iteration mechanisms: **stdlib higher-order functions** for collection processing, and **bare `loop`** for stateful or stateless infinite loops. Both support `break` for early exit and `continue` to skip to the next iteration.

### Iter Interface

The single iteration protocol is `Iter<T>`, defined in `std/iter`. It is pure protocol — three functions, no algorithms:

```nomi
interface Iter<T> {
    fn each_while(collection: self, yield: (T) -> Bool) -> Bool

    // Some(n) if this iterator can report its length without consuming it
    // (a type that stores its count); None otherwise (lazy pipeline) or for an
    // unbounded source. Iter.count consults it for an O(1) count.
    open fn known_count(_collection: self) -> Maybe<Int> {
        None
    }

    // True if this iterator never ends on its own, so a terminal that must
    // reach its end could never answer. False means it may end.
    open fn is_infinite(_collection: self) -> Bool {
        False
    }
}
```

`each_while` walks the collection and pushes each element to `yield`. Returning `False` from `yield` asks the source to stop, and `each_while` itself answers `True` when the source ran out and `False` when a consumer stopped it. That single Bool is the whole early-termination mechanism: `Iter.take(3)` over an infinite source stops it by refusing a fourth element, and `find`/`any`/`all`/`first` stop at the first decisive one.

Because `each_while` reads a value it never mutates, Nomi iterators are replayable. The exceptions are a stream's iterators (`Reader.lines`, `Reader.chunks`, `io.lines`), which read the stream as they run ([std/io](/reference/io/#standard-streams)).

An `Iter<T>` is an ordinary value: a binding, a parameter or result, a struct field, a tuple or record part, a `Some`/`Ok` or enum payload, a list element and a closure capture can all hold one. Holding it runs nothing, and each consumer runs it from its start, so a field read twice with `Iter.to_list` yields the same list twice.

Any source can enter a position declared `Iter<T>` (a `List`, `Vector`, `Set`, `Map`, `String`, `Bytes`, `Maybe`, range, or a user type that implements `Iter`), and it keeps its own `known_count` there: `Iter.known_count(xs)` for an `xs: Iter<Int>` holding `[1, 2, 3]` is `Some(3)`. `List`, `Vector`, `Map`, `Set`, `Maybe` and bounded ranges whose element type can count steps override `known_count`; everything else inherits the `None` default.

**Infinite iterators.** `is_infinite` says that an iterator never ends. These answer `True`:

- `Iter.repeat`, `Iter.from`, and `Iter.iterate` (whose step cannot `break`);
- `Range.from` and `Range.naturals` (an Int has no largest value, so they never end);
- `Range.step_by` of an unbounded range whose step moves;
- `Iter.cycle` of a source that is infinite or knows a non-zero count.

A user type answers `False` unless its `impl Iter` writes `is_infinite`. The adapters carry the answer when the pipeline is built, so it costs nothing per element:

| Adapter | Infinite when |
|---|---|
| `map`, `filter`, `drop`, `drop_while`, `with_index`, `intersperse`, `scan`, `chunk_by`, `flat_map` | the source is, unless the callback can `break` |
| `chunks(n)` | the source is and `n > 0` |
| `cycle` | the source is, or knows a count above zero |
| `concat(a, b)` | either is |
| `zip(a, b)` | both are |
| `take`, `take_while` | never |

`filter` of an infinite source stays infinite even when nothing passes, since driving it to its end never finishes either way. `flat_map` is infinite only through its outer source: an inner iterator is not known until it runs. When in doubt the answer is `False`, so a pipeline that might end is never refused. `Iter.take(n)` also answers `known_count`: `n` over an infinite source, and the lesser of `n` and the source's count when it has one.

A terminal that has to reach the end of its source asks `is_infinite` before taking anything from it and traps on `True` (§11 *Traps, `Maybe` and `Result`*), naming the terminal the program called and the source that never ends, at the program's own line:

```text
line 3: `Iter.to_list` of an infinite iterator (`Iter.repeat`) never finishes; limit it with `Iter.take` or `Iter.take_while`
```

Those terminals are `to_list`, `to_vector`, `to_set`, `to_map`, `count`, `last`, `reverse`, `flatten`, `transpose`, `permutations`, `combinations`, `sort`, `sort_by`, `sort_with`, `partition`, `group_by`, `frequencies`, `min`, `max`, `min_by`, `max_by`, `sum`, `String.join`, `Maybe.values`, `Result.partition`, `Task.spawn_all`, `Supervisor.spawn_all`, and `reduce`, `each` and `map_reduce` when their callback cannot `break`.

The terminals that may stop early do not trap: `first`, `find`, `any`, `all`, `contains`, `get`, `is_empty`, `each_while`, `Maybe.collect`, `Result.collect`, and a `reduce`, `each` or `map_reduce` whose callback can `break`. An iterator that never ends without saying so (a user type that does not write `is_infinite`, a `take_while` whose predicate never fails) still runs until it is stopped.

When the whole pipeline is written where the terminal is, the checker reports the trap as a compile error instead, with the same words, at the terminal and naming the source:

```nomi
fn coins(coin: Int) -> List<Int> {
    coin
    |> Iter.repeat()
    |> Iter.to_list() // error: `Iter.to_list` of an infinite iterator (`Iter.repeat`) never finishes; ...
}
```

The check follows the rules above through pipes, nested calls (`Iter.to_list(Iter.map(Iter.from(0), f))`) and local bindings whose value is such a pipeline, through any number of them (`xs = Iter.from(0)`, then `ys = Iter.map(xs, f)`, then `Iter.sum(ys)`).

- It reads only what the source spells: a `Range.from`, `Range.step_by` of a `Range.from` or of `Range.naturals` by a literal step other than 0, `Iter.chunks` with a literal size above 0, and `Iter.cycle` of an infinite source or of a non-empty list, vector, set or map literal.
- A callback with `break` or `continue` in it, or one it cannot see into, ends the check, as `take` and `take_while` do.
- A parameter, a field, a `once`, a function's result and a user `impl Iter` are not followed; the run-time trap still catches them.

Editors offer to put `|> Iter.take(todo)` before such a pipe stage.

Implementing it means walking your own structure and stopping as soon as `yield` says to:

```nomi
impl Iter for Tree {
    fn each_while(t: Tree, yield: (Int) -> Bool) -> Bool {
        case t {
            .Leaf ->
                True

            .Node(left, value, right) ->
                if each_while(left, yield) {
                    if yield(value) {
                        each_while(right, yield)
                    } else {
                        False
                    }
                } else {
                    False
                }
        }
    }
}
```

**`zip` is the one adapter push cannot express directly.** Two sources must advance in lockstep, and only one of them can own the loop. `Iter.zip` therefore pulls its right operand one element at a time (like Go's `iter.Pull`), which costs a coroutine handoff per element. It is the only place that cost is paid, and it buys `zip` over sources that are unbounded on either side.

### Collection Iteration

**Every generic iteration op is an `Iter` owner function** over any `Iter<T>`: `Iter.map`, `Iter.filter`, `Iter.reduce`, `Iter.each`, `Iter.find`, `Iter.count`, `Iter.sort`, `Iter.reverse`, and the rest. The adapters (`map`/`filter`/`reject`/`take`/`drop`/`flat_map`/…) are **lazy**: they return new iterators that fuse, building no intermediate collection.

The terminals (`reduce`/`each`/`find`/`any`/`all`/`is_empty`/`count`/`sort`/…) and materializers (`to_list`/`to_vector`/`to_set`/`to_map`/`reverse`) **consume** the iterator. There are no eager collection-adapter functions: to get a container back from a chain, append an explicit materialize step. An `Iter<String>` is joined into one `String` with `String.join`.

```nomi
// transform (lazy — materialize with Iter.to_list)
names = Iter.map(users, .name) |> Iter.to_list()

// accumulate (terminal)
total = Iter.reduce(items, fn acc = 0, item -> acc + item.value)

// side effects (terminal)
Iter.each(items, fn item -> io.print(item.name))

// iterating a map (each step is a #(key, value) tuple)
Iter.each(ages, fn #(k, v) -> io.print("${k}: ${v}"))
```

The one rule: **generic over any iterable → `Iter.X`; specific to a container's structure → that container's owner.** A `List` back from a `List` is always the explicit `Iter.map(xs, f) |> Iter.to_list()` — the lazy adapter plus a visible materialize step is what makes the cost (one allocation) explicit at the call site. Container-specific ops that read or rebuild structure live on the relevant owner: `Map.map_values`, `Set.union`, `List.concat`, `Vector.get`, `String.split`, `Map.size`/`Set.size`, and native `String.reverse`.

**A collection is an `Iter`; an `Iter` is not a collection.** A `List<T>`, `Set<T>`, `Vector<T>` or `Map<K, V>` stands wherever an `Iter<T>` is expected. An `Iter<T>` where a collection is expected (an annotation, an argument, a field, a list element, a result) is a type error at the expression, `type mismatch: expected List<Student>, got Iter<Student>`, whose help names the materializer to append: `|> Iter.to_list()`, `Iter.to_set`, `Iter.to_vector` or `Iter.to_map`. The same holds for every interface: a value of an interface type never stands where one of its implementers is expected.

### Generic vs. container-specific

Nomi separates iteration by one rule:

> **Generic over any iterable → `Iter.X`. Specific to a container's structure → that container's owner.**

1. **Generic ops** live on `Iter` over any `Iter<T>` — every transform, filter, reduce, sort, count, index access, and materializer. The adapters (`map`/`filter`/`take`/…) are lazy: each returns a new iterator so pipelines fuse without building intermediate collections. The terminals (`reduce`/`find`/`sort`/`count`/…) and materializers (`to_list`/`to_vector`/`to_set`/`to_map`/`reverse`) consume the iterator. Strings are joined with `String.join`, which takes any `Iter<String>`.
2. **Container-specific ops** stay on the container owner — exactly the work a generic adapter can't express because it reads or rebuilds the container's structure: `Map.map_values`/`map_keys`/`merge`/`get`/`put`/`size`, `Set.union`/`intersection`/`difference`/`insert`/`size`, `List.concat`/`head`/`tail`/`remove_at`/`remove`, `Vector.get`/`push`/`set`/`concat`/`length`, `String.split`/`replace`/`slice`/`join`, native `String.reverse`.

There are **no eager collection-adapter functions** (`List.map`, `Set.filter`, … don't exist): to get a container back from a chain, append an explicit materialize step — `Iter.map(xs, f) |> Iter.to_list()`, `Iter.filter(s, p) |> Iter.to_set()`. The cost (one allocation) is then visible at the call site.

### Custom Iters

Any type can implement `Iter<T>` and immediately work with every `Iter` owner function. Implement `each_while` to walk your own structure, pushing each element to `yield` and stopping as soon as it returns `False`:

```nomi
// File: countdown.nomi
pub struct Countdown {
    remaining: Int
}

impl Iter for Countdown {
    fn each_while(c: Countdown, yield: (Int) -> Bool) -> Bool {
        if c.remaining <= 0 {
            True
        } else {
            if yield(c.remaining) {
                each_while(#Countdown{remaining: c.remaining - 1}, yield)
            } else {
                False
            }
        }
    }
}

pub fn new(n: Int) -> Countdown {
    #Countdown{remaining: n}
}

```

Once `Iter<T>` is implemented, every `Iter` owner function works on it. Non-terminal ops still return iterators — materialize with `Iter.to_list` (or a similar terminal) when you need a concrete value:

```nomi
countdown.new(5) |> Iter.map(fn n -> n * 10) |> Iter.to_list() // [50, 40, 30, 20, 10]

countdown.new(4) |> Iter.filter(fn n -> n > 2) |> Iter.to_list() // [4, 3]

countdown.new(3) |> Iter.sum() // 6

countdown.new(5)
|> Iter.filter(fn n -> n % 2 == 0)
|> Iter.map(fn n -> "${n} bottles")
|> Iter.to_list()
// ["4 bottles", "2 bottles"]
```

A chain of lazy adapters fuses into one pass, and `break`/`continue` inside an adapter's callback propagate through the fused pipeline to the consuming terminal.

### `loop`

`loop` lives on `Iter` in `std/iter` — the canonical spelling is `Iter.loop(...)`, and `import std/iter.Iter.{loop}` restores the bare form. It sits beside the iterator algorithms because it speaks the same `break`/`continue` callback protocol, even though it has no collection input and threads state instead. The callback takes the current state and returns the next state. Lambda default parameters provide the initial state:

```nomi
countdown = Iter.loop(fn n = 5 -> {
    if n == 0 { break n }
    n - 1
})
```

The callback's type is `(S) -> S`: one parameter for the current state, returning the next state. The next state is the callback's result, never an operand of `continue`: bare `continue` starts the next round with the state unchanged, and `continue #(i + 1, s)` is rejected rather than read as a new state. A stateless loop's `continue` is the next round of a read loop; a loop with a state and no effect whose `continue` is reached runs forever, as any loop that reaches no `break` does.

The default value (`n = 5`) provides the initial state and pins the type `S`. The initial state may be given by name instead, `from:`, with any callback: `Iter.loop(step, from: 5)` over a named function, or `Iter.loop(fn n -> …, from: 5)`. This is the same rule as `Iter.reduce`'s: exactly one of `from:` and the parameter's default gives the initial state.

- A callback with neither is a compile error at the callback, "`Iter.loop` needs a starting state", whose help names both spellings: a lambda whose parameter has no default (`Iter.loop(fn n: Int -> …)`) and a function value (`Iter.loop(step)`).
- Both is "`Iter.loop` has two starting states: `from:` and the default of the callback's parameter", at `from:`.
- `from:` beside a stateless callback is "a stateless `Iter.loop` takes no starting state".
- A starting state written positionally (`Iter.loop(step, 5)`) is "`Iter.loop` takes its starting state by name".

`break value` exits the loop and produces the final value. The state type and the break type are the same type `S` — `break "hello"` inside `Iter.loop(fn n = 5 -> …)` is a compile error.

Bare `break` stops the loop with the current state, the value the callback's parameter holds on this iteration: in `Iter.loop(fn n = 5 -> …)` it is `break n`. This is the iter-callback rule, stop with what has accumulated so far, and in `loop` the state is what has accumulated. A binding in the body that shadows the parameter does not change it: the loop answers the state the iteration started with.

A stateless callback (`fn ->`) has state `Unit`. The loop answers `Unit`, every `break` in it is a bare `break` (or `break Unit`), and the body's result is `Unit`. `break 0` or a body ending in `n + 1` inside `Iter.loop(fn -> …)` is a compile error; to end with a value, give the loop a state (`Iter.loop(fn n = 0 -> …)` and `break n`).

```nomi
// Echo lines until "quit" or the end of the input.
Iter.loop(fn -> {
    Ok(Some(line)) = io.read_line() else { break }
    if line == "quit" { break }
    io.print(line)
})
```

```nomi
// Read an opening balance. The end of the input keeps the account as it is.
account = Iter.loop(fn account = #Account{} -> {
    io.print("What is the starting balance?")
    Ok(Some(input)) = io.read_line() else { break }

    case parse_amount(input) {
        Ok(amount) ->
            break #{..account, balance: amount}

        Err(msg) -> {
            io.print(msg)
            account
        }
    }
})
```

```nomi
// retry with attempts counter: the state is the attempts made and the
// last result, and the loop answers both
#(_, result) = Iter.loop(fn state: #(Int, Result<Data, String>) = #(0, Err("not tried")) -> {
    #(attempts, _) = state

    case fetch(url) {
        Ok(data) -> break #(attempts, Ok(data))
        Err(_) when attempts >= 3 -> break #(attempts, Err("gave up"))
        Err(e) -> #(attempts + 1, Err(e))
    }
})

// reading input
lines = Iter.loop(fn lines = [] -> {
    case io.read_line() {
        Ok(Some("")) -> break lines
        Ok(Some(line)) -> [line, ..lines]
        _ -> break lines
    }
})
```

Multiple state values use a tuple parameter with destructuring in the body:

```nomi
import std/io

// Newton's method — converge on square root
fn square_root(n: Float) -> Float {
    #(_, guess) = Iter.loop(fn state = #(n / 2.0, 0.0) -> {
        #(guess, prev) = state

        if Float.equal_within(guess, prev, 0.0001) { break state }

        next = (guess + n / guess) / 2.0
        #(next, guess)
    })

    guess
}

fn main() {
    io.inspect(square_root(2.0)) // 1.4142156862745097
}
```

`return` inside the body exits the callback lambda (the nearest function boundary), not the enclosing function — consistent with Nomi's no-non-local-returns rule.

A loop whose callback holds no `break` of its own never finishes. A `break` inside a lambda or a nested `fn` in the body belongs to that callback, and `return value` and `continue` only go round again, so nothing ends the loop but a trap, the cancellation of its task or the end of the process. That is how a worker loop is written (§16 *Periodic task*). The loop still has its state type `S`, a value it never produces. A statement after it is unreachable code (`unreachable code after a loop that never breaks`). A binding of it, or an operand holding it, is legal, and nothing after it runs.

### Named Functions as Callbacks

Named functions with plain return types pass directly as callbacks — a `(T) -> R` function is exactly what an iteration function expects:

```nomi
fn double(x: Int) -> Int {
    x * 2
}

// These are equivalent:
doubled = Iter.map(numbers, fn x -> x * 2) |> Iter.to_list()

doubled = Iter.map(numbers, double) |> Iter.to_list()
```

A named function may use `break` and `continue` in its body; the return type stays the plain value type:

```nomi
fn sum_valid(total: Int, value: Int) -> Int {
    if value < 0 { continue }
    if total > 1000 { break total }
    total + value
}

result = Iter.reduce(values, sum_valid, from: 0)
```

Nomi has no non-local control flow. `return`, `break` and `continue` each leave only the function they are written in. `return value` hands a value back to the caller; `continue`, `break` and `break value` hand a signal back to the iteration function that called the callback. There are no exceptions.

Using the keywords makes the function **iter-sensitive**, and so it is used in one way only: passed as an iteration callback itself, positional, by name or piped (`Iter.map(xs, keep)`, `Iter.find(xs, f: is_big)`, `xs |> Iter.map(keep)`). A fold or a loop takes its starting value by name, `from:` (§13 *Iter Interface*, *Starting values*, and *`loop`* below): `Iter.reduce(values, sum_valid, from: 0)`, `Iter.loop(step, from: 0)`. The iteration function calls it, so its signal reaches the iteration function.

Any call of it is a compiler error at the call, since the signal would cross the caller's boundary too: as the whole body of a callback lambda (`fn x -> keep(x)`) or a capture (`&keep(&1)`), after a binding, in an `if` or `case` arm, as an argument or an operand, from another function, in a `defer` or a `concurrent` block, or outside every callback. Naming the function as a value (`f = keep`, `apply(keep, 1)`, `[keep]`) is an error too.

The error suggests passing the function, in a call its parameters fit: the iteration whose callback holds the call when the function fits that callback, otherwise `Iter.map` for one parameter, or `Iter.reduce` with `from:` for two whose first parameter's type is its result's:

```text
`keep` uses `continue`, so it cannot be called: pass it as an iteration callback itself, as in `Iter.map(xs, keep)`
`add_until_zero` uses `break`, so it cannot be called: pass it as an iteration callback itself, as in `Iter.reduce(xs, add_until_zero, from: <start>)`
```

Inside a callback the help is "to decide in this callback instead, return a `Maybe` or an enum from `keep` and write `continue` here". To decide inside a callback, have the helper answer a `Maybe` or an enum, and write the `continue` in the callback:

```nomi
import std/io

fn score(n: Int) -> Maybe<Int> {
    if n < 0 { None } else { Some(n * 2) }
}

fn main() {
    doubled =
        Iter.map([3, -1, 4], fn n -> {
            Some(s) = score(n) else { continue }
            io.print("kept ${s}")
            s
        })
        |> Iter.to_list()

    io.inspect(doubled) // [6, 8]
}
```

A `break` or `continue` written in a lambda or capture that is not itself an iteration callback, in a nested `fn`, or directly in a `concurrent` block has no iteration to act on, and is a compiler error too. An iter-sensitive function may be `pub`: which of `break` and `continue` a function uses is part of how other files may use it, and each file's uses are checked as the declaring file's are.

Summary:

- `continue` — skip this element. Never takes a value: `continue <expr>` is a compile error. In `Iter.loop`, `continue` goes round again with the state unchanged; to go round with a new state, make it the callback's result.
- `break` — stop, return what's accumulated so far. In `Iter.loop` that is the current state.
- `break value` — `return value` then stop: `value` is this element's result for the operation (the accumulator for `reduce`, the emitted element for `map`, the keep/drop decision for `filter` — `break True` keeps the element, `break False` drops it), then iteration stops.
- `break` and `continue` control the iteration. `return` exits the nearest function boundary (the callback lambda).
- Same semantics everywhere — no special cases for specific functions: `break value` is uniformly `return value` then stop, and a callback result already means whatever that operation makes of it (output element, accumulator, decision) on the normal path too.

### Iteration is built from three primitives

Iteration in Nomi composes from a closed set of primitives. There is no user-defined-iteration-function escape hatch — and we haven't found one we'd need:

- **The `Iter` interface** — implement `each_while` (push each element to a `yield` callback until it returns `False`) on a type, and every `Iter` owner function (`Iter.map`, `Iter.reduce`, `Iter.take_while`, …) applies to values of that type.
- **`Iter.loop`** — general state-threading; covers anything you'd reach for an imperative loop. Its starting state is the callback lambda's parameter default or `from:` (`Iter.loop(step, from: 0)`).
- **Composing existing iter ops via pipes** — `Iter.filter`, `Iter.take_while`, `Iter.reduce`, and the rest chain freely.

Every generic iteration op is an `Iter` owner function. The call sites that accept `break`/`continue` are a closed list: the iter-family functions plus `Iter.loop`. The signal `break`, `continue` and `return` send has no surface spelling and is not a Nomi type (see "`break` and `continue` in Callbacks" above).

### Compared to Recursion

Recursion is stack-safe in Nomi (see Tail-call optimization below), so the choice between `loop` and explicit recursion is purely ergonomic. `loop` replaces patterns that would otherwise need helper functions with accumulators:

**Parsing args — recursive (needs helper):**

```nomi
fn parse_args(args: List<String>) -> Config {
    parse_args_acc(args, config.default())
}

fn parse_args_acc(args: List<String>, config: Config) -> Config {
    // private helper
    case args {
        [] ->
            config

        ["--port", value, ..rest] ->
            parse_args_acc(
                rest,
                Struct.update(config, #{port: String.to_int(value) |> Maybe.with_default(8080)}),
            )

        ["--verbose", ..rest] ->
            parse_args_acc(rest, Struct.update(config, #{verbose: True}))

        [_, ..rest] ->
            parse_args_acc(rest, config)
    }
}
```

**Parsing args — loop:**

```nomi
fn parse_args(args: List<String>) -> Config {
    #(_, config) = Iter.loop(fn state = #(args, config.default()) -> {
        #(args, config) = state

        case args {
            [] ->
                break state

            ["--port", value, ..rest] ->
                #(
                    rest,
                    Struct.update(
                        config,
                        #{port: String.to_int(value) |> Maybe.with_default(8080)},
                    ),
                )

            ["--verbose", ..rest] ->
                #(rest, Struct.update(config, #{verbose: True}))

            [_, ..rest] ->
                #(rest, config)
        }
    })

    config
}
```

### Summary

- **Stdlib functions** (`Iter.map`, `Iter.reduce`, `Iter.each`, `Iter.find`, etc.) — collection iteration. `break` and `continue` work in callbacks.
- **`Iter.loop(fn state = init -> ...)`** — stateful infinite loops (I/O, retries, state machines, channel consumption). `break` and `continue` work here too.
- **Direct recursion** — naturally recursive structures (trees, divide-and-conquer, mutual recursion) where the problem itself branches.
- `continue` — skip this element. Never takes a value.
- `break` — stop, return what's accumulated so far (the current state in `Iter.loop`). `break value` includes one final value before stopping.
- Same semantics everywhere — no special cases for specific functions.
- `break` and `continue` control the iteration, `return` exits the nearest function boundary (the callback lambda).
- Tail calls run in constant stack space (see Tail-call optimization below). `loop` and explicit tail recursion are equivalent in stack behavior — the choice between them is purely ergonomic.

The `Iter` operations are listed in [std/iter](/reference/iter/).

## 14. Files, modules and imports

> **Terminology.** A **file** is a single `.nomi` source file — the
> unit of import, scope, and visibility (`pub`). A **file API object** is the
> qualifier bound by a path-only import, such as `request` from
> `import http/request`. A **Nomi module** is the directory tree rooted at
> `nomi.toml` + `go.mod` — what ships together and what the orphan rule
> operates on. Nomi modules are backed by Go modules for dependency mechanics;
> when this spec needs to refer to that Go fact explicitly it writes
> "Go module."
>
> **Module boundaries.** Within a Nomi module, file paths map to import
> paths, child files compose, and cyclic imports between files work.
> Across modules, an import prefixes the producing module's short name
> (declared in its `nomi.toml`), `internal/` directories enforce a
> sub-tree access barrier, and cross-module dependencies resolve through
> `go.mod`'s `require`/`replace`. A file may also prefix its own module's
> short name (`import my_app/models/user` inside `my_app`). An import that
> is the short name alone is an ordinary path: inside module `sqlite`,
> `import sqlite` names `sqlite.nomi` at the module root. From another
> module, a dependency's short name alone names the file of that name at
> the dependency's root: `import sqlite` is `import sqlite/sqlite` when
> module `sqlite` holds `sqlite.nomi`, and binds `sqlite` either way. A
> dependency's name wins over a file of the same name in the importing
> module. A module with no such file is imported by path (`import
> sqlite/driver`), and its short name alone names no file. Entry-point
> declarations live in `nomi.toml`'s `[module].entry_points`. The orphan
> rule (§12) applies at this boundary.

Everything lives in a file. A file is an import source, a visibility unit, and a file API object. The import path is derived from the file path — no file declaration needed. Exported items inside that file are top-level declarations (`pub fn`, `pub once`, `pub struct`, `pub enum`, etc.) or members of type/interface owner blocks. Importers either bind the file API object (`import http/request`, used as `request.get(...)`) or name selected exported items explicitly (`import http/request.get`, used as `get(...)`).

Inside a file, the final path segment is also available as that file's implicit file API alias when no top-level declaration already uses the name. In `std/float.nomi`, attached tests and implementation code can call `Float.to_string(...)` without importing `std/float`; in `main.nomi`, `fn main` owns the name, so no implicit `main` file alias is introduced.

```nomi
// File: users.nomi
pub struct User {
    name: String
    age: Int
}

pub fn new(name: String, age: Int) -> User {
    #User{name, age}
}
```

### File Naming

The file path is the import path. snake_case is used for file names:

- `users.nomi` → import path `users`
- `users/helpers.nomi` → import path `users/helpers`
- `http/request.nomi` → import path `http/request`

Slash-separated import paths map to directory structure. No declaration, no mismatch — rename the file to rename the import path.

### Referencing sibling modules

Files import other files by path. A path-only import binds the final path segment as a file API object; `as` may rename that qualifier locally:

```nomi
// File: http.nomi
import {
    http/request
    http/response as res
}

pub fn handle(req: HttpRequest) -> HttpResponse {
    parsed = request.parse(req)
    res.build_from(parsed)
}
```

### Import forms

**Path separator rule:** Import-path segments are separated by `/`, mirroring the file layout under `std/` and any user package tree.

- A path-only import binds the final path segment as a file API object (`import http/request` binds `request`).
- A dot after the path imports a single selected item (`import task_parser.parse`).
- A brace selector after a path or owner imports several children from that left-hand side (`import std/maps.{self, Map}`, `import shape.Shape.{Circle, Rectangle}`).
- Braces select names from a file; a path cannot be grouped. `import std/{io, regex.Regex}` is a syntax error at the `{`. Several files go in an import block, one path per line.
- A selector list cannot hold another: `import shapes.{self, Shape.{Circle, Square}}` is a syntax error at the inner `{`. The two lists are two entries of an import block, `shapes` and `shapes.Shape.{Circle, Square}`.
- Between the path and the selected names, only PascalCase segments are owners, since an owner is a type. A lowercase segment written after a dot, with more after it, is a path segment, so `import std.io.print` is `import std/io.print`, and `nomi fmt` writes it with `/`.

**Two forms — bare statements and the block.** An import may be written as a bare per-line statement or, when several are imported together, grouped in a brace block:

```nomi
// Single file API import — binds `request`.
import http/request

// Single selected value import — binds `parse`.
import task_parser.parse

// Multiple imports — the idiomatic form is a brace block, newline-separated,
// one entry per line (the analog of Go's `import ( ... )`). No commas.
import {
    std/lists.List
    std/maps.{self, Map}
    http/request
}
```

Both forms are valid syntax, but the formatter canonicalizes them:

- Consecutive imports with no blank line between them combine into a single sorted block.
- Same-module statements merge (`import std/calendar.Date` + `import std/calendar.Months` become `import std/calendar.{Date, Months}`) unless the two bind a name twice. The entries of a block written as one stay as written.
- A lone import stays bare.
- A blank line between imports means "keep separate": it is kept as a group boundary, so distinct groups (stdlib and project) stay in distinct blocks.
- Comments inside a block are kept.
- The block always renders multiline; it never collapses onto a single line.

The block is therefore the canonical form for two or more grouped imports. Import-block entries are newline-separated; commas only separate children inside a `.{...}` selector.

```nomi
// Stdlib imports — use `std/` prefix (combined into one block)
import std/io

io.print("hello")

// Prelude types need no import
List.head([1, 2, 3])

// User file imports — bind a file API object or name exported items explicitly
import {
    auth
    http/request.get
}

get("https://example.com")

auth.validate(token)

// Specific imports — use unqualified names.
import users.{User, Role}

u = #User{name: "Alice", age: 30}

r = Role.Admin

// Bind a file API object and a selected type from the same file.
import std/supervisors.{self, Supervisor}

// Owner selector variant import — lift specific enum variants by selecting
// them through the enum type (PascalCase segment) at the import site.
// Required when bareness is wanted; flat selective variant imports are rejected.
import shape.Shape.{Circle, Rectangle}
import std/maybe.Maybe.{Some as Just, None as Nothing}

c = Circle(5.0) // bare-callable variant constructor

m = Just(42)

// `self` inside a brace list lifts the LHS of the brace group in
// addition to the named items. One line replaces the two-line
// "import the type, then select variants from it" idiom.
import std/calendar.Disambiguation.{self, Earlier, Later}
//     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^  ^^^^^^^^^^^^^^^^^^^^^
//     select from Disambiguation;     self binds Disambiguation;
//                                     Earlier/Later lift as variants
//     same end state as:
//       import std/calendar.Disambiguation
//       import std/calendar.Disambiguation.{Earlier, Later}
// `self` can also bind the file API object while selecting items from it:
import std/calendar.{self, Date}
//     ^^^^^^^^^^^^  ^^^^^^^^^^
//     binds calendar; selects Date
// File-level functions can be imported bare with a dotted selector:
import task_parser.parse
//            ^^^^^
//            lifts parse as bare
import std/io.{self, print}

//             ^^^^  ^^^^^
//             binds io; lifts print as bare
command = parse("done 42")
```

Name collisions between specific imports are a compiler error.

- Unused imports are a compiler error (see *Unused imports are errors* below)
- `as` aliases work on imported items: `import std/maybe.Maybe.Some as Just`
- File API aliases use `as`: `import http/request as req`, then `req.get(...)`.
- Stdlib files use the `std/` prefix: `import std/io`, `import std/iter`. The `std/` prefix names the standard library and prevents user modules from shadowing stdlib names. `std` alone, like the short name of any module with no file of that name at its root, is a directory and names no file: `import std` and `import std.io` (which selects `io` from a file `std`) are errors whose hint spells `import std/io`.
- Variants must come through their enum. `import shape.Circle` (a flat selective variant import) is rejected with a clear error pointing at the owner selector form (`import shape.Shape.Circle`) or the qualified form (`import shape.Shape` then `Shape.Circle`). The owner selector path makes the originating enum visible at the import line, so cross-module collisions are caught at the import rather than silently shadowed.
- Every user file is preceded conceptually by the imports listed in `std/prelude.nomi` (see §14 *Prelude* for details). The prelude brings in:
  - the primitives `Int`, `Float`, `Decimal`, `String`, `Unit`, `Infallible`, `Byte`, `Bytes`, `Codepoint`, `List`, `Vector`, `Map` and `Set`, and `Bool` (with its `True`/`False` variants) from `std/bool`;
  - the `Maybe`/`Some`/`None` and `Result`/`Ok`/`Err` enums;
  - the `Range` struct, so range literals like `1..=10` resolve everywhere;
  - the core interfaces `Add`, `Subtract`, `Multiply`, `Divide`, `BitwiseAnd`, `BitwiseOr`, `BitwiseXor`, `BitwiseNot`, `ShiftLeft`, `ShiftRight`, `Comparable`, `Display`, `Equatable`, `Hashable`, `Discrete`, `Iter`, `Steppable`, `Struct`, `Distinct`, `Summable`, `Productable`, `Contains`, `Variants`, plus universal `Debug`;
  - `Ordering`, `Type`, and the application lifecycle types `Startup` and `Context`.

  Owner functions on those types need no import (`Iter.map`, `String.trim`, `Map.get`, `Result.is_ok`). The prelude exports no file API objects, so a file-level function needs its file imported (`import std/io` for `io.print`). An owner function on a type outside the prelude needs that type imported (`import std/assertions.AssertionFailure` for `AssertionFailure.format`).

  The `std/literals` cluster (`Literal`/`Fragment`) and helper types such as `Assertable` and `AssertionFailure` are not in the prelude. The prelude exports no bare functions: bare names are types, interfaces and variant constructors only. Anything not listed must be imported explicitly. Stdlib files do not receive the prelude; they import their dependencies by hand.
- Imports may appear inside a function body. A nested `import` binds names in the enclosing block's scope only and shadows any file-level binding of the same name. A nested import has no per-call cost.

```nomi
fn shout(message: String) {
    import std/io.print

    print(String.uppercase(message))
}
```

Import statements must appear at the top of the file, before any declarations. Inside a function body, imports must precede any other statement, and nested function bodies follow that rule recursively. Mid-block imports are rejected with an analysis error to keep "what does this name mean?" answerable by reading the top of the enclosing scope.

### Explicit item imports

A path-only import binds the final path segment as a file API object. To bind one
exported item directly, append the item after a dot; to bind several, use a
brace selector:

```nomi
import {
    http/client
    http/client.get
    http/request.Request
}

req = Request.parse(raw)

client.timeout()

response = get(req)
```

`X.Y` has no file-lookup fallback. `X` is a value or an imported qualifier such
as a file API object, type, enum, struct, or interface. If a top-level function
is imported directly, it is called bare; if a file is imported path-only, its
members are reached through that qualifier.

### Prelude

One stdlib file, `std/prelude.nomi`, has a special role: it lists the imports every user file gets implicitly. It is a regular Nomi file containing only a `pub import` block, with no special syntax. §14 lists what it brings in. The set is kept minimal:

- File API objects are left out. Importing `String` into the prelude does not import `strings`, importing `Map` does not import `maps`, and importing `Iter` does not import `iter`. Type-qualified calls such as `String.uppercase`, `Map.get`, `Iter.map` and `Context.root` use the prelude types directly. File-qualified calls such as `io.print` require the file import (`import std/io`).
- `Ordering`'s `Less`/`Equal`/`Greater` variants are left out. `derive Comparable`'s synthesized body names them qualified (`Ordering.Less`), so nothing depends on the bare names being in scope.
- The `std/literals` cluster (`Literal`/`Fragment` and the `Fragment` variants) and assertion-authoring types such as `Assertable`/`AssertionFailure` are left out. Only authors of typed literals and assertions name them, and they import them explicitly.
- The prelude exports no bare functions. Anything else must be imported explicitly.

Stdlib files themselves do not receive the prelude; each imports its dependencies by hand. A stdlib file's `//!` prompts are part of the file and see the file's scope, as its bodies do: a prompt that writes a bare `False` or `Some` needs the file to import it (`import bool.Bool.False`). `nomi test`, `nomi check`, the language server and the reference editors all check a prompt in that scope.

Batteries-included philosophy (like Go): minimize the need for third-party dependencies. The stdlib, one file per module, each imported as `std/<name>`:

| Module | What it holds |
|---|---|
| `int`, `float`, `decimal`, `bool`, `unit`, `code_points` | Primitives: `Int` (bit counts, 64-bit modular arithmetic, `NonZeroInt`/`PositiveInt`), `Float` (special values, rounding), `Decimal` and `RoundingMode`, `Bool`, `Unit`, `Codepoint` |
| `bitwise` | The interfaces behind the bitwise operators: `BitwiseAnd`, `BitwiseOr`, `BitwiseXor`, `BitwiseNot`, `ShiftLeft`, `ShiftRight` (prelude) |
| `bits` | `Bits`, a bit pattern with a ``Bits`10xx_xxxx` `` typed literal: `matches` and `field` ([std/bits](/reference/bits/)) |
| `strings`, `bytes`, `matcher` | `String` (grapheme-based text, `NormalForm`), `Byte`, `Bytes`, and `Matcher`, what String's search functions accept |
| `lists`, `vectors`, `maps`, `sets`, `ranges` | `List`, `Vector`, `Map`, `Set`, `Range` and their container-specific owner functions |
| `iter` | The `Iter` interface and every generic iteration owner function, plus `Iter.loop` |
| `maybe`, `results` | `Maybe` (an `Iter` of zero or one elements), `Result`, `Infallible` |
| `add`, `subtract`, `multiply`, `divide`, `comparable`, `equatable`, `hashable`, `discrete`, `steppable`, `variants`, `display`, `debug`, `structs`, `type` | The core interfaces, `Ordering`, `Direction`, and `Type<T>` |
| `io` | Standard output and error (`print`, `write` with no trailing newline, `inspect`, `eprint`, `ewrite`), `read_line` and `lines`, the stream types `Reader` and `Writer` with the standard streams as values, `File` (reads and writes at a position), `Error`, and `capture` and `replay`, which run a function against given input and collect what it prints (§17); *Standard streams* below |
| `fs`, `path` | Files and directories by path (`read_text`, `write_text` with a `WriteMode`, `lines`, `with_reader`, `with_writer`, `list`, `walk`, `glob`, `metadata`, symlinks, `open_file`, `within`, ...), and paths as `String`s with `/` on every system; *Files* below |
| `fs_testing` | `fs_testing.run`, which runs a function against an in-memory sandbox, and the conformance rules every file system std/fs reaches keeps (§17) |
| `process` | `Exit`, what a `main` or a boot returns in its `Err` to choose the exit status (§15, *Entry callbacks*) |
| `tasks`, `channels`, `supervisors`, `timer`, `context`, `startup` | Structured concurrency (§16), `timer.sleep`, `Context` (§15 *Context*), `Startup` (§15 *Scoped application fields*) |
| `duration`, `instant`, `calendar` | `Duration`, `Instant` (`Instant.now`), and the civil date-time types ([std/calendar](/reference/calendar/)) |
| `random` | Pure, seeded random generation ([std/random](/reference/random/)) |
| `locale`, `plural`, `localize` | `Locale` with a ``Locale`pt-BR` `` typed literal, CLDR fallback chains and negotiation; `PluralCategory` and CLDR's cardinal and ordinal plural rules; `Localize` and `NumberParseError`, for the locale-aware `format`, `format_percent` and `parse_in` functions of `Int`, `Float` and `Decimal` and `String.join_list` ([std/int](/reference/int/#formatting-numbers-for-a-reader)) |
| `collation` | `Collator`, `Strength` and `CaseFirst`: ordering strings as a locale orders them (the Unicode Collation Algorithm with CLDR's tailorings) and their sort keys; `String.uppercase_in`, `lowercase_in` and `fold_case` are in `strings` ([std/collation](/reference/collation/)) |
| `json`, `toml`, `dynamic` | `Json` with `ToJson`/`FromJson` and their derives, `Json.decode_as<T>(text) -> Result<T, Json.Error>` from JSON text to a typed value in one call (`Json.Error` is `Decode Json.DecodeError` or `Shape Json.ShapeError`) and `Json.encode_as<T>(value) -> String` back to compact JSON text, the `Toml` typed literal, `Dynamic` for untyped host data |
| `regex` | `Regex`, with a ``Regex`...` `` typed literal. A `Regex` is a `Matcher`, so `String.contains`, `String.find`, `String.find_all`, `String.split` and the other search functions take one; `String.captures` and `String.captures_all` take only a `Regex` and answer its capture groups as its capture type (`Regex<#(String, Maybe<String>)>`, [std/regex](/reference/regex/#capture-types)), and `String.replace` with a `Regex` expands `$1` in its replacement |
| `literals` | `Literal` and `Fragment`, for typed-literal authors (§4 *Strings*) |
| `assertions`, `testing` | `AssertionFailure`, `Assertable`, `testing.check`, test `Clock` (§17) |
| `compiler` | The compiler as a library: `check`, `run`, `hover` |

Not in the stdlib: math functions beyond the numeric types' own (no trigonometry or logarithms), cryptography and networking (no HTTP client or server; bind a Go package with `gopkg`, as Host And Foreign Declarations above describes).

### Cyclic imports between user files

Cyclic imports between user files are permitted. Names resolve across the whole program, so import order never matters, and a child file can import its parent (and vice versa) for type and function-signature references:

```
http.nomi           // imports http/request, http/response
http/request.nomi   // imports http.HttpRequest
http/response.nomi  // imports http.HttpResponse
```

This is the layout for configuration patterns where a parent file both defines a shared type and dispatches to environment-specific child files that consume that type.

Real value cycles in `once` bindings, where forcing one binding transitively reads its own in-progress value, are caught at evaluation time and reported as cyclic-binding errors (see §6 *Bindings*).

### File Rules

- One import source per file, derived from the file path (no declaration)
- An import path that names no file is a compile-time error at the path, in every import form, whether or not the file uses the import: `import lib` with no `lib.nomi` reports ``no module `lib`: no file lib.nomi in this file's directory``.
  - The message names the directory searched, relative to the importing file. A hint names a sibling file the path is a misspelling of, or a file inside a directory the path names (`sub` is a directory, not a file).
  - `import std/x` with no standard library module `x` is the same error.
  - When `go.mod` requires a module the Go module cache does not hold ([tooling reference](/tooling/modules-and-dependencies/#dependencies)), the hint names it and says to run `nomi fetch`.
  - When the path's first name is neither a file nor a directory there and is no misspelling of one, and the project's `go.mod` has no `require` line for a module of that name, the message says so too: ``no module `csvdata`: no file csvdata.nomi in this file's directory, and go.mod has no `require` line for `csvdata` ``. Its hint says to run `nomi add`: with the directory when exactly one directory under the project root (three levels down at most) or beside it holds a Nomi module of that name (`` run `nomi add ../csvdata` to add the module in that directory ``), and with a module path or a directory otherwise.
  - A `replace` of the name with no `require` gives `` go.mod replaces `csvdata` with ../csvdata but does not require it; run `nomi add ../csvdata` ``.
  - A module `go.mod` requires whose directory has no `nomi.toml` is ``no module `csvdata`: go.mod replaces `csvdata` with ./generators/csvdata, which has no nomi.toml``.
- A selected name the file does not export is an error at the name: `file 'std/io' has no exported name 'nosuchname'`.
- The `/`-joined segments always name the file: `import utils/inner.Thing` needs `utils/inner.nomi`, and is not a lookup of `inner` inside `utils.nomi`.
- Files cannot be reopened or split across files
- Importing `http` does not import `http/request` — each must be imported separately. A facade file can flatten this for its own consumers by re-exporting the items they need (`pub import http/request.{Request, get}` in `http.nomi` lets consumers write `import http.{Request, get}`); it cannot re-export the file `request` itself (see §14 *Re-exporting imported names*).
- Visibility rules apply: declarations carrying `pub` are public, everything else is private (see §14 *Visibility*)

### Unused imports are errors

An imported item that no visible text in the file uses is a compile-time error: it fails `nomi run` and `nomi check` and shows in the editor. Nomi has no warning tier; the rule is an error by design, and editors offer a quick fix that removes the import. `nomi fmt` does not prune imports: layout is the formatter's job, semantics are the compiler's.

- The granularity is the imported item. In `import std/comparable.{Comparable, Ordering}` with `Ordering` dead, the error names `Ordering` at its own position: `imported name 'Ordering' is unused — remove it from the import`.
- An aliased item is used through its alias.
- `self` in a brace list is its own item, used if and only if the parent name it binds is referenced.
- Any reference resolving to the imported name counts as a use: expressions, patterns, type annotations, `impl Iface for Type { ... }` blocks, `where` bounds (`where T: Comparable`), `derive Iface for Type` declarations, and typed-literal tags (`Date"..."` uses `Date`).
- A re-exported item (`pub import mod.{a}`) is used by definition.
- Names appearing only in comments or doc-comment ` ```nomi ` examples are not uses.
- A dot-shorthand pattern (`.Some(v)`) resolves through the scrutinee's type, not through scope, so it does not keep a variant import alive.

An import of a whole project file (`import html_impls`) also puts that file's impl blocks into the program (§12 *Foreign Types*). So it is used, even when nothing in the file names it, when the program uses one of those impl blocks: a call that resolves to one of its functions (`User.to_html(u)`, `Html.to_html(u)`), or a conformance the program requires of the `(type, interface)` pair it implements (a `where` bound, an interface-typed parameter, an operator, an interpolation). The use may be anywhere in the program, not only in the importing file.

Two kinds of impl do not count:

- An impl for a type the imported file itself declares. A value of that type can only come from naming something in that file, so another import already brings the file in.
- A call from inside the imported file to its own impl.

An import of a standard-library file is never used this way, since the standard library's impls are always in the program.

### Re-importing a prelude name is an error

The prelude (§14 *Prelude*) already puts its exports in scope in every non-stdlib file, so `import std/iter.Iter` binds `Iter` to exactly the symbol the file already had. Writing it is inert text, and doing so is a compile-time error at the item's own position: `imported name 'Iter' is already in scope from the prelude — remove it from the import`. This is distinct from the unused-import error above — the import may be heavily *used* (`Iter.loop(...)`); what it cannot be is load-bearing.

The rule is derived from `prelude.nomi`, not a curated list, and only fires where the prelude is in scope. Four shapes are therefore never redundant:

- a whole-file import (`import std/strings`), which binds a file API object — the prelude deliberately exports none, so `strings.foo` needs it;
- an aliased item (`import std/iter.Iter as It`), which establishes a new name;
- a drill-through the prelude stops short of — `import std/iter.Iter.{loop}` binds bare `loop`, and `import std/comparable.Ordering.{Less}` binds bare `Less`; the prelude exports only the owners;
- a same-named item from a different module, since identity is compared through the resolved declaration rather than the spelling.

A `self` item under a prelude type (the `self` in `import std/maybe.Maybe.{self, None}`) binds that type and is redundant like the plain item.

Stdlib modules receive no prelude and are exempt by construction: their explicit imports are load-bearing.

Editors offer *Remove redundant prelude import* as a quick-fix, and the fix-all-on-save action prunes these alongside unused imports. The formatter does not: `nomi fmt` is layout-only and runs without analysis, while this rule needs the prelude scope.

### Visibility

Each declaration may carry the optional `pub` modifier. `pub` makes the declaration visible to other files; without it, the declaration is private. Private means visible only within the declaring file.

```nomi
import std/maybe.Maybe

pub fn parse_input(s: String) -> Result<Config, Error> {
    ...
}

pub struct Config {
    host: String
    port: Int
}

pub enum Error {
    Malformed {line: Int}
    Truncated
}

fn validate_internal(c: Config) -> Bool {
    ...
} // private
```

A file qualifies the declarations it exports. Other files import the file and call through its file API object (`io.print(...)`, `#io.Error.NotFound{...}`). The file API object is only a qualifier: `io` alone, as a statement, a bound value or an argument, is the error `` `io` is a file, not a value ``. Inside the defining file, sibling declarations remain bare (`Error`, `print`).

Plain imports are lexical aliases only. An item imported with `pub import` is re-exported by the current file and becomes part of its public surface; a file itself is never re-exported, so a file's public surface is its own declarations and the items it lists.

```nomi
pub enum Error {
    NotFound {path: String}
}

pub fn print(value: String) -> Unit {
    ...
}
```

Rules:

- **Placement.** `pub` is the leftmost modifier on a declaration. Order: `pub [opaque] <keyword> <name> ...`.
- **Applicable to.** `fn`, `struct`, `enum`, `type` (distinct), `interface`, `typealias`, `once`, `host fn`, `host type`, and `import` (a re-export; see below). Structs, enums, and distinct types may also take `opaque` after `pub`: `pub opaque struct Name { ... }`, `pub opaque enum Name { ... }`, or `pub opaque type Name InnerType` (primitive-distinct).
- **Not applicable to.** Interface implementation functions (inherit visibility from the implemented interface), struct fields (inherit from the struct), enum variants (inherit from the enum), and anything declared inside a body, a function's, a lambda's, a test's or a `once` initializer's, which is always block-scoped: `pub` there is the error `` `pub` applies to top-level declarations only ``.
- **Not `export`.** `export fn` (§7, *Exported Functions*) makes a function callable from outside the program, which is a different thing from visible to other files; the two do not combine.
- **Root-level public functions are file API.** A file can publish root-level `pub fn` and `pub host fn`; callers reach them through the imported file API object (`users.find(...)`, `io.print(...)`). Functions and `once`s declared in an `impl` block are not file API: they are reached through their owner (`Duration.seconds(1)`, `Money.zero_usd`, `Int.to_string(n)`, `Display.to_string(n)`), and a file-qualified spelling such as `duration.seconds(1)` is an error that names the owner.
- **Private declarations are invisible to other files.** No other file can name a private function, type or interface in any spelling: a call (`other.helper()`), a type annotation or type argument (`x: other.Hidden`, `List<other.Hidden>`), a struct literal or pattern head (`#other.Hidden{v: 1}`), an enum variant or constructor (`other.Color.Red`), an interface bound or `impl other.Shape for ...` header, or a selective import (`import other.Hidden`). A file-qualified spelling is the error "file 'other' has no member 'Hidden'", and an import is "'Hidden' is private and cannot be imported".
- **A private type may still be a type argument.** A file may pass its own private type as the type argument of another file's public generic (`other.ident(#Point{x: 1})`, `#other.Span{start: p, stop: q}`): only the declaring file names the type.
- **Std's internals.** A std file's private declaration is std's own, and so are the internal modules `std/message_format` and `std/money_format`, the host functions behind std/message and std/money. A program naming one is the error `` `message.compiled` is internal to std/message `` (`` `std/money_format` is internal to std/money `` for an import), and the reference does not list them. The function a `message` or `noun` declaration expands into (§18 *Messages*) reaches std/message's private constructors through a hidden import no source can name.
- **No renames at the declaration site.** A declaration is published under its own name. An imported name is re-exported under its local name, the alias when it has one, by `pub import` (see *Re-exporting imported names* below).
- **Opaque qualifier.** `pub opaque struct`, `pub opaque enum`, and `pub opaque type Name InnerType` publish the type's *type name* while keeping its construction surface (constructor, destructuring, field access) private. Applies only to types with a representation — using `opaque` on functions, type aliases, interfaces, `once` bindings, or zero-sized `type` declarations is rejected. See §4 *Opaque distinct types*.
- **Interface implementation functions inherit interface visibility.** A function inside an `impl Iface for Type { ... }` block has no per-function `pub` marker. If the interface is `pub`, other files can call the implementation functions; if the interface is private, those functions stay private too. See §12 for the private-wrapper pattern when you want a public interface's defaults only inside the file.
- **Struct fields and enum variants are not separately publishable.** Field access follows the struct's visibility; enum variant visibility follows the enum.

Keywords are always lowercase: `pub`, `export`, `opaque`, `once`, `fn`, `struct`, `enum`, `interface`, `impl`, `for`, `type`, `typealias`, `as`, `todo`, `unreachable`.

PascalCase is a compiler-enforced style rule for type names (`type`, `interface`, `typealias`) and enum variants — it is not a visibility mechanism.

Struct fields are always snake_case — there is no per-field visibility. Enum variant visibility follows the enum.

### Visibility Consistency

A `pub` declaration must not expose private types. The compiler enforces this — it is an error for any of the following:

- A `pub` function's parameter or return type to reference a private type
- A `pub` struct's field type to reference a private type
- A `pub` sum type to embed a private type
- A `pub` interface's function signatures to reference a private type
- A `pub` type alias to reference a private type
- A `pub once` binding's type to reference a private type, whether the annotation writes it or the value's inferred type holds it (`pub once items = [#Secret{value: "x"}]` is the error `public once binding exposes private type Secret`); a type declared inside a body is private to it (`public once binding exposes private type Box, which is declared inside a body`)

```nomi
struct Secret {
    value: String // private — no `pub` modifier on the struct
}

pub enum Wrapper {
    embeds Secret
}

pub fn leak() -> Secret {
    ...
} // error — public function returns private type

pub struct Container {
    data: Secret
}
```

This prevents private types from leaking into the public API. If a type appears in a public signature, it must itself be public.

**Relaxation for opaque types.** When a distinct type is declared `pub opaque type <name> InnerType`, its wrapped representation (the inner type, struct fields, or enum variant payloads) may be private. Outside callers can't reach the representation through the construction surface — that's blocked by the opacity check — so a private wrapped type doesn't leak. This enables the "public handle, private internals" idiom: a type that's reference-able by name but whose shape is hidden. Non-opaque distinct types are still subject to the standard rule above. See §4 *Opaque distinct types*.

### Re-exporting imported names

A file or module can re-export items it imports, making them part of its own public surface. This is opt-in: an `import` is private by default, and `pub import` makes every item the statement selects public, under its local name.

```nomi
// Every selected item, re-exported under its imported name.
pub import std/io.{print, write}

// An aliased item is re-exported under its alias.
pub import other.{Helper as Helpr, Thing}

// An owner type and its variants, re-exported together.
pub import std/bool.Bool.{self, False, True}

// A block re-exports every entry.
pub import {
    add.Add
    lists.List
}
```

Rules:

- **Items only, never a file.** A facade publishes exactly the items it lists. Re-exporting a file is a compile-time error at the `pub`, in every spelling: `pub import leaf`, `pub import leaf as lf`, and a brace list whose `self` is the file (`pub import std/io.{self, Error}`) all report `` `leaf` is a file, and a file cannot be re-exported ``, with a hint to list the items or have importers import the file directly.
  - `self` after an owner type (`Bool.{self, False, True}`) is the type, not a file, and re-exports like any item.
  - A file a facade imports is not one of its items either: `import facade.{leaf}` is the error `` `leaf` is a file that `facade` imports, not an item it exports; import `leaf` directly ``.
- **The whole statement.** `pub` re-exports every item the statement selects, and in a block every entry. A file that re-exports some items and imports others privately writes two statements, an `import { ... }` and a `pub import { ... }`; `nomi fmt` groups each run of imports into those two blocks, the private one first.
- **One name per item.** A re-exported item is public under its local name: the `as` alias when there is one, the imported name otherwise. Importers of the file see the same name the file itself uses.
- **No globbing.** There is no `import path.*` form. Each re-exported name is enumerated. This keeps the public surface explicit and prevents upstream changes from silently expanding a downstream module's API.
- **Visibility.** A re-exported name's upstream definition must already be public — `pub import other.{private_thing}` errors at the import site, since `private_thing` isn't reachable to begin with.
- **Imported names only.** `pub import` applies only to imported names. To expose a local definition under a different name, rename it or write a wrapper.

### Member access is fail-loud

Accessing a member the value's resolved type does not have is a **compile-time error**, never a silent fallthrough that traps at runtime. The rule holds for every value kind, and you may access only the members the static type *guarantees*:

- **A value of a concrete type** — `p.field` on a struct, anonymous struct, primitive, list, map, enum, tuple, or function — must name a field that type declares. A missing field (a typo, `#Point{x, y}` accessed as `p.z`) is a compile error: `struct 'Point' has no field 'z'`. A function of the type is not a field: where `impl HasName for Person` writes `fn name`, `p.name` is `struct 'Person' has no field 'name'`, and its hint names the call, `Person.name(p)` or `HasName.name(p)`.

  Tuples index by position: `pair.0`, `pair.1`. Indices chain left to right, so `nested.1.0` is `(nested.1).0`. An index is decimal digits with no leading zero; `pair.01`, `pair.1_0` and `pair.0x1` are parse errors.
- **A value of interface type** (an existential) has no fields, because an interface declares functions only. `s.x` on a `Struct`-typed value is `interface 'Struct' has no field 'x'`. A value the interface requires is read through a function requirement, `HasName.name(n)` (§12 *Requiring a Value*). Only the interface's name qualifies its functions: `n.name` is `interface 'HasName' has no field 'name'` even though `HasName` declares `fn name`, bare, as a function value or called.
- **A value of type-parameter type** `T` has no fields, bounded or not. `x.name` on `T: HasName` is ``type parameter `T` has no field 'name'``; call the bound's function, `T.name(x)`.
- **A type qualifier** (`Type.member`) must name a real member of that type: an interface function, a constructor, or (for enums) a variant. A missing member is a compile error (`type 'List' has no member 'empty'`, `enum 'Maybe' has no variant 'Bogus'`), for both the call form `Type.member(...)` and a bare value `Type.member`. `empty` or `new` on `Map`, `Set` or `Vector` adds a hint naming the collection's empty literal (`write the empty map as %{}`). Members of imported types are checked the same way: `User.to_string(user)` on an imported `User` is checked, not merely tolerated.

Only members the static type can prove present are reachable; an unresolved member is reported where it is written. The lone exception is a value whose type is still being inferred (an unresolved type variable) — that defers rather than erroring, since inference resolves it first.

Resolution rules per `X`:

1. **`X` is a value binding (local, parameter, `once`, or local function name):** `X.Y` is field access on the value of `X`. If `X`'s type has no field `Y` — including types like functions and primitives that don't support field access at all — the expression is an error ("not supported" or "no such field"), full stop. The compiler does not silently divert to a file of the same name, because file paths are not bound as values.
2. **`X` is an imported file API object, type, or interface name:** `X.Y` is qualified resolution (`Y` must be a public member of that imported container).

Projects, `nomi.toml`, dependencies and the `nomi` command are in the [tooling reference](/tooling/).

## 15. Program execution

### Entry Point

Nomi programs can be run in two ways, file mode and project mode; a script is file mode. Each is described in the [tooling reference](/tooling/commands/#running-a-program).

#### Entry callbacks

`fn main` takes no parameters. A top-level `fn main` that declares any is a compile error over its parameter list, `` `main` takes no parameters ``; its help says a program reads its arguments in `fn boot(startup: Startup)` as `startup.args` (§15 *Scoped application fields*).

It returns `Unit` (with or without the annotation) or `Result<Unit, E>` for any `E`. Any other declared return type is a compile error at the annotation, `` `main` must return `Unit` or `Result<Unit, E>` ``, because a run would drop the value; its help says to print the value with `io.print` and return `Ok(Unit)`.

A `main` that returns `Err(e)` fails the program: `nomi run` (and an executable from `nomi build`) prints `error: ` followed by `e`'s text to stderr and exits with status 1. The text is `Display.to_string(e)` when `e`'s type implements `Display`, so a `String` prints as itself without quotes, and `Debug.inspect(e)` otherwise. An `Err` holding an `AssertionFailure`, which a failed `assert` in `main` returns, prints as that failed assertion instead. A `main` that returns `Unit` or `Ok(Unit)` exits 0.

```
fn main() -> Result<Unit, String> {
    Err("config file not found")
}
```

prints `error: config file not found` to stderr and exits 1.

To choose the exit status, `main` returns std/process's `Exit`, a struct with the fields `code: Int = 1` and `message: String = ""`, in its `Err`. A `main` declared `-> Result<Unit, Exit>` that returns `Err(e)` prints `e.message` and a newline to stderr when it is not empty, with no `error: ` before it, and exits with `e.code`; an `Exit` with code 0 exits 0, its message printed all the same. A code outside 0 to 255 is a trap, `exit code 300 is outside 0 to 255`, and exits 1.

The same holds for an entry boot declared `-> Result<App, Exit>` that returns `Err`: main does not run and the program exits with the code. Before the program exits, supervised tasks drain and boot's deferred calls run, as when `main` returns `Ok`, so the message prints after them.

Only std's `Exit` does this: a program's own type named `Exit` is an ordinary error and prints with `error: `. There is no function that exits on the spot; returning `Exit` through `?` ends the program from anywhere `main` calls. A test checks an exit as a value: `assert main() == Err(#Exit{code: 2, message: "usage: count <file>"})`.

```
import std/process.Exit

fn main() -> Result<Unit, Exit> {
    Err(#Exit{code: 2, message: "usage: count <file>"})
}
```

prints `usage: count <file>` to stderr and exits 2.

`fn boot` is optional and belongs to the same entry file as `fn main` (§15 *Scoped application fields*). A program with no boot runs under a root context and publishes no application fields.

```nomi
// simplest — no env reach
import std/io

fn main() {
    io.print("Hello, world!")
}
```

```nomi
// with error handling — boot reads the arguments; main may fail
import std/io

struct App {
    name: String
}

fn boot(startup: Startup) -> Result<App, String> {
    Ok(#App{name: List.head(startup.args) |> Maybe.with_default("world")})
}

fn main() -> Result<Unit, String> {
    if App.name == "" { return Err("the name is empty") }

    io.print("Hello, ${App.name}!")
    Ok(Unit)
}
```

```nomi
// app-backed program — fn boot returns Ok(Config), including its Context field.
// Code reads fields as `Config.logger` and `Config.port`.
import std/io

interface Logger {
    fn log(logger: self, level: String, message: String)
}

type StdoutLogger

impl Logger for StdoutLogger {
    fn log(_logger: StdoutLogger, level: String, message: String) {
        io.print("[${level}] ${message}")
    }
}

struct Config {
    context: Context
    deployment: String = "prod"
    port: Int = 8080
    logger: Logger
}

fn run() {
    Logger.log(Config.logger, "INFO", "running")
}

fn boot() -> Result<Config, String> {
    Ok(#Config{context: Context.root(), logger: StdoutLogger})
}

fn main() {
    Logger.log(Config.logger, "INFO", "starting on port ${Config.port}") // [INFO] starting on port 8080
    run() // [INFO] running
}
```

`fn boot() -> Result<Config, String>` declares its application type
explicitly, as the `Ok` type of its result. `Config` is an ordinary
developer-defined struct, and helpers that construct it use ordinary
return-type checking. A `group` runs the same boot by naming it on its `boot`
line (§17).

### Scoped application fields

An entry file, one that defines `fn main`, may define a boot, either
`fn boot() -> Result<App, E>` or `fn boot(startup: Startup) -> Result<App, E>`,
for any error type `E`. A boot that needs no startup input takes no parameter.
Boot builds the application value, an ordinary struct, and returns it in `Ok`,
or returns `Err` when the program cannot start. A boot that cannot fail still
returns a `Result`, so adding a step that can fail never changes its
signature, and `?` works in its body as in any function that returns a
`Result`. The struct name is not reserved, and no interface implementation is
required. The struct in the `Ok` of an entry boot of the project is an
*application type*. It may declare at most one top-level field of
the nominal `std/context.Context` type, under any name. Boot receives no
context: one that wants a Context field builds it with `Context.root()` or a
deriver such as `Context.with_timeout(Context.root(), d)`. An application
with no Context field runs under the root context. A boot that returns an
anonymous record publishes fields no read can name.

`Startup` from `std/startup` holds immutable snapshots of the process
environment and arguments:

```nomi
pub struct Startup {
    env: Map<String, String> = %{}
    args: List<String> = []
}
```

Helpers receive startup inputs as ordinary arguments. Environment lookup is
`Map.get(startup.env, name)`. Startup is not itself an ambient value. A test
builds one as an ordinary struct, naming only the inputs it sets: `#Startup{}`
is empty, and `#Startup{args: ["-v"]}` has arguments and an empty env.

The runtime calls a boot that takes no parameter with no arguments, and passes
the process's Startup to a boot that takes one. The parameter may have a
default, `fn boot(startup: Startup = #Startup{}) -> Result<App, E>`. The runtime always
passes the real Startup, so the default serves only a `group`'s `boot`
line that passes none (§17).

```nomi
struct App {
    logger: Logger
    execution: Context
}

fn boot() -> Result<App, String> {
    Ok(#App{logger: Stdout, execution: Context.root()})
}

fn audit() {
    with App.logger = #PrefixedLogger{tag: "audit"}
    with App.execution = Context.with_timeout(App.execution, Duration.seconds(3))
    work()
}
```

The boot's signature is checked. A boot that takes anything but no parameter
or one `Startup` (two parameters, or a parameter of another type such as
`Context`) is
`` boot must be `fn boot() -> Result<App, E>` or `fn boot(startup: Startup) -> Result<App, E>`, taking no parameter or one Startup and returning the application struct in a Result ``;
one that returns anything but a `Result` of a struct, the struct bare included,
is `` boot must return `Result<App, E>`: the application struct, or the error that stops the program ``
at its result annotation, with help that names the `Result` to declare and the
`Ok(...)` to wrap the value in; a struct with two Context
fields is `an application struct may have at most one Context-typed field`. A
`fn boot` in a file without `fn main` is
`` `boot` belongs in an entry file, one that defines `fn main`; a `group` names an entry's boot with `boot entry.boot(startup)` ``.
An entry boot is not an ordinary function. The one place code calls it is a
`group`'s `boot` line; a call or reference anywhere else is
`` entry-point boot cannot be called or captured as an ordinary function; a `group` calls it on its `boot` line ``.
A test file that names a boot imports its entry file, so a boot that tests run
is `pub`, and so is the struct it returns.

`App.field` reads one top-level field of the published application value. The
read names the application type, so a file that reads a field imports the type
as it imports any other name. `T.field` is an application-field read only when
`T` is an application type, which the checker learns from the entry boots in
the project: the entry file's own, and those of the entry files it imports. On an application type, `App.field` always names the
field: an application type may not declare an inherent function or `once` with
a field's name. On any other type, `Type.member` keeps its owner-qualified
meaning.

`with App.field = expr` is a statement that replaces one field. The
replacement lasts from that line to the end of the enclosing block, the extent
a `defer` registered on the same line would have, and it reaches every
function called in that extent. However the block exits (reaching its end,
`return`, `?`, or a failure), the previous value comes back. The value must
have the field's declared type, and a `.Variant` value resolves against it. A
struct-literal value needs no parentheses: `with App.store = #FakeStore{}`.

Several fields are replaced by several `with` lines. Each value is evaluated
when its line runs, so a later line reads the fields an earlier line replaced:

```nomi
fn in_region() {
    with App.region = "eu"
    with App.endpoint = "https://${App.region}.example.com"
    sync()
}
```

A `with` works in any block: a function body, an `if` or `case` arm, a block
statement, a lambda's body, a test body, or a group's `setup`. It has no value
and takes no block. To limit an override to part of a function, put the `with`
line and the code it governs in a block statement, or move them into a helper
function:

```nomi
fn publish_quietly() {
    {
        with App.logger = Silent
        warm_cache()
    }

    publish()
}
```

There is no whole-application override and no nested-field override. Replace a
structured field with an immutable update such as
`with App.database = #{..App.database, host: "localhost"}`.

The parser and checker reject the other shapes. A comma after the value is
`` a `with` statement replaces one field; write one `with` line per field ``. A
`{` after the value on the same line is
`` `with` is a statement and takes no block: the override lasts to the end of the enclosing block ``.
A target that is not an application field is
`` `with` replaces an application field, such as `MyApp.logger`; `Point.x` is not one ``,
and a value of the wrong type is `` `App.port` replacement expects Int, got String ``.

An override changes the fields in force; it does not change values already
computed. A closure reads the fields in force when it is called, not when it was
created, so a closure returned from a function after a `with` line does not
carry that override. A task spawned with `Task.spawn` takes a snapshot of the
fields in force when it is spawned. String interpolation is `${...}`,
including `${App.port}`.

```nomi
import std/io

struct App {
    greeting: String
}

fn boot() -> Result<App, String> {
    Ok(#App{greeting: "hello"})
}

fn greet() -> String {
    "${App.greeting}, world"
}

fn quiet_greeter() -> () -> String {
    with App.greeting = "psst"
    io.print(greet()) // psst, world
    fn -> greet()
}

fn main() {
    later = quiet_greeter()
    io.print(later()) // hello, world
}
```

Each entry's `main` runs under its file's boot, or none. Each test runs under
its group's `boot` line (§17), or none. A boot may return any application type,
but it must return the type named by every application-field read reachable
from the code it runs: the `main` or test body, a group's `setup`, and every
function they call, across files and through the callbacks and lambdas they
run. A mismatch is an error at the boot that names the read and where it is,
for example
`` this test boots `Fake`, but code it runs reads `MyApp.logger` (server.nomi:2) ``;
with no boot it is reported at the `main` or the test
(`` this program has no boot, but code it runs reads `App.port` (main.nomi:9) ``).
Reads of two application types reachable from one boot are an error at that
boot. Code that reads no application field runs under any boot, or none.

The runtime publishes application fields only after boot succeeds. Direct or
indirect reads of them during a boot are rejected, and so are reads in a group
`boot` line's argument, which runs before the boot it calls
(`` boot runs before any application field is published, but code it runs reads `App.port` (main.nomi:4) ``).
The runtime identifies a custom context field by declared type, so a field
named `execution` is read and replaced as `App.execution` and receives the
same context protections.

Direct outer-body boot defers run after main and owned task shutdown. Test boot
and setup defers run after the individual test and owned work. Helpers and
nested blocks retain ordinary block-scoped cleanup. Initialization failure
skips main or setup/body, shuts down started work, and runs all registered
cleanup. Deferred calls retain evaluated arguments and the scoped environment at
registration; cleanup failures do not hide the initial failure or prevent
remaining cleanup.

A boot that returns `Err(e)` is that failure. `main` does not run, the cleanup
boot registered with `defer` runs (most recent first), and the program fails as
one whose `main` returned `Err(e)` does (§15 *Entry Point*): `nomi run`, an executable from
`nomi build` and a `.nomic` file print `error: ` followed by `e`'s text to
stderr and exit with status 1, the text being `Display.to_string(e)` when `e`'s
type implements `Display` and `Debug.inspect(e)` otherwise. A program with
exported functions answers that error in place of the booted program (§7 *Exported Functions*). In
a `group`, a boot that returns `Err` fails each test it serves before the
test's body runs, with the report of a `?` that ended the test early: the
`boot` line, and the `Err` it returned (§17). A trap in boot is a fault, as a
trap anywhere is.

```nomi
import std/io

struct App {
    name: String
}

fn name_from(args: List<String>) -> Result<String, String> {
    case List.head(args) {
        Some(name) -> Ok(name)
        None -> Err("pass a name")
    }
}

fn boot(startup: Startup) -> Result<App, String> {
    defer io.print("boot cleanup")
    name = name_from(startup.args)?
    Ok(#App{name})
}
```

Run with no arguments, a program with this boot prints `boot cleanup` and
then `error: pass a name` on stderr, and exits 1; its `main` does not run.

### Context

A **Context** is an opaque, per-life value carrying deadline information and execution-scoped metadata through a call chain. Unlike dependency handlers such as `Logger` or `Clock`, Context is short-lived: one context per request, per worker, or per sub-life the program defines. A deadline is the only state a Context carries; a task being stopped — `Task.cancel`, a supervisor drain, shutdown — travels on task ownership and is acted on at the safe points described in §16, never written back onto the Context value.

Context is installed independently of the application struct and read through its Context field, `Config.context` below:

```nomi
import std/duration.Duration

struct Config {
    context: Context

    port: Int = 8080
}

fn boot() -> Result<Config, String> {
    Ok(#Config{context: Context.root()})
}

fn handler(req: Request) -> Response {
    with Config.context = Context.with_timeout(Config.context, Duration.seconds(30))
    do_expensive_work(req)
}
```

What makes Context special is that user code cannot construct one from scratch: only the language runtime, `Context.root()`, and the `Context.with_*` derivers produce Context values. Boot receives no context; it builds the one it returns, usually from `Context.root()`, and that Context field is installed for main. Embedder cancellation and inherited deadline floors remain effective when scoped context values are replaced.

#### Why `context` is a field and not ambient

Access to the context field is dynamically scoped: a `with App.context = …` override reaches a deep callee through intermediate functions that never mention the field, and no signature anywhere declares it. So naming the field is not what restricts who can read the context, and it should not be described as if it were.

What the field buys is that the **rebind has a syntactic home**. The statement `with App.context = next` is one place, evaluated once where it is written, and it is where the deadline floor is pinned and a single Go context is derived for the blocking operations that observe it — the timer sleep, both channel halves, task await and outcome, the cancellation probe, the scope wait, the supervisor flush, and the batch semaphore. Deriving per read instead would allocate a context and a timer for every element of an iterator pipeline, which is the constraint that decides this.

An ambient spelling would have to reproduce that scope form with no field to name. A block-taking function (`Context.scope(next) { … }`) would take a lambda, and `return` is lambda-scoped, so a function could not return out of the scoped region. `with` is a statement in an ordinary block, so a `return` after it returns from the function, and the override ends with the block.

Boot’s declared return type defines the available application fields, and code that reads one names that type.

#### Context Values

Context values are for request- or execution-scoped metadata that should follow the current unit of work: trace IDs, auth subjects, request IDs, or similar metadata that crosses API boundaries. They are **not** the dependency/capability mechanism; use ordinary payload fields such as `App.store` and `App.logger` for dependencies. A locale is not a context value either: a function whose output depends on one takes a `Locale` argument, and an application keeps the current one in an application field ([std/locale](/reference/locale/#how-code-gets-a-locale)).

Values are addressed by their Nomi type:

```nomi
type TraceId String

with App.context = Context.with_value(App.context, TraceId("trace-123"))

case Context.value(App.context, TraceId) {
    Some(TraceId(id)) -> Logger.info(App.logger, "trace ${id}")
    None -> Logger.info(App.logger, "no trace")
}
```

The value's Nomi type is the context key. `Context.with_value` returns a child context with the value associated to its type; parent contexts are not mutated. `Context.value(context, T)` walks from the current context to its ancestors and returns the nearest value of type `T`. In that second argument position, `T` is a contextual `Type<T>` witness: a bare type name becomes a value only because the function expects `Type<T>`. The type should usually be a domain type (`trace.Id`, `Auth.Subject`) rather than a raw scalar, so unrelated metadata cannot collide on `String`.

The usual pattern is to wrap a context value in a tiny file so callers do not traffic in the low-level `Context.value(context, T)` form:

```nomi
// trace.nomi
pub type Id String

pub fn with_id(context: Context, id: Id) -> Context {
    Context.with_value(context, id)
}

pub fn id(context: Context) -> Maybe<Id> {
    Context.value(context, Id)
}
```

The standard streams, files and the `Context` type's functions are in [std/io](/reference/io/), [std/fs](/reference/fs/) and [std/context](/reference/context/).

## 16. Concurrency

Structured concurrency — every concurrent task has an explicit owner. No fire-and-forget. Full immutability means no data races — channels only pass immutable values.

Layer 1 covers the foundational primitives: `concurrent { }` blocks, `Task.spawn` / `Task.await` / `Task.await_all` and `Task<T>` in `std/tasks`, the `std/channels` module, and `timer.sleep`. Layer 2 is named supervisors: `std/supervisors` owns long-lived background work with restart policies, shared concurrency bounds, and shutdown draining.

### concurrent

`concurrent` is a keyword that creates a structured-concurrency scope. It is a block expression (not a function call) — its value is the last expression in the block. Control flow inside the block is lambda-scoped: `return`, `?`, `break` and `continue` exit the block, not the enclosing function. Any non-normal exit cancels every task still running in the block before propagating outward. All tasks are guaranteed to complete (or be cancelled) before the block returns.

A failed `assert` or `refute` in the block's own body exits the block the same way, as `Err(AssertionFailure)`, so a block holding one must produce `Result<_, AssertionFailure>`; any other block value is a compile error at the assertion. Inside a test, a block that is the body's final value then fails the case with the assertion's report.

A spawned task's body is a lambda, and an assertion in a lambda is a compile error. Assert in a `fn` that returns `Result<_, AssertionFailure>` and spawn that: the failure is the task's `Completed(Err(...))`, which the code that awaits it handles. This is Go's rule that a test fails only from its own goroutine (`t.FailNow` from another one is invalid), and Rust's, where a panic in a spawned thread reaches the test only through `join`.

```nomi
result = concurrent {
    user = Task.spawn(fn -> fetch_user(42))
    order = Task.spawn(fn -> fetch_order(101))
    Ok(#(Task.await(user)?, Task.await(order)?))
}
// only reached when both tasks are done
```

### Task

`Task<T>` is the opaque handle returned by `Task.spawn`. It carries a single type parameter — the body's return type. Errors-as-values via `Result<T, E>` are the universal Nomi idiom, so a fallible task body returns `Result<T, E>` and `Task.await(t)?` propagates errors the same way `fetch_user(42)?` does. Besides `Task.await`, a handle can be cancelled with `Task.cancel` and inspected with `Task.outcome` (see *Failures And Restarts* below).

`Task<T>` lives in `std/tasks`; import it with `import std/tasks.Task`. Task operations are owner functions on `Task`: `Task.spawn(...)`, `Task.await(...)`, `Task.spawn_all(...)`, `Task.await_all(...)`, `Task.outcome(...)`, and `Task.cancel(...)`.

### Task.spawn

`Task.spawn(body)` spawns `body` (a zero-parameter function value, conventionally written as a lambda: `fn -> expr`) as a parallel task in the enclosing `concurrent { }` block. The body runs concurrently with the code that spawned it; values captured from the enclosing scope are shared immutably. Returns `Task<T>` where `T` is the body's return type.

```nomi
concurrent {
    user = Task.spawn(fn -> fetch_user(42)) // Task<Result<User, String>>
    order = Task.spawn(fn -> fetch_order(101)) // Task<Result<Order, String>>
    ...
}
```

For work that doesn't return `Result`, the task type is the body's return type directly:

```nomi
concurrent {
    sums = Task.spawn(fn -> Iter.map(numbers, fn n -> n * 2) |> Iter.to_list()) // Task<List<Int>>
    ...
}
```

### Task.await

`Task.await(task)` blocks until a task completes and returns its value (`T` from `Task<T>`). For a `Task<Result<T, E>>`, use `Task.await(t)?` to propagate errors:

```nomi
// ? propagates the task's Err, cancels siblings, exits the concurrent block with Err
u = Task.await(user)?

// case — handle the result explicitly, no cancellation
u = case Task.await(user) {
    Ok(val) -> val
    Err(_) -> default_user
}

// return — translate to a custom error, cancel siblings, exit
u = case Task.await(user) {
    Ok(val) -> val
    Err(e) -> return Err("fetch_user failed: " + e)
}
```

### Static guarantees

The compiler enforces three structural rules. Together they rule out leaked tasks:

1. **`Task.spawn` is legal only inside the dynamic extent of a `concurrent { }` block.** This reaches transitively: `Task.spawn(fn -> helper())` where `helper` itself calls `Task.spawn` is fine if the chain bottoms out inside a `concurrent` block. Calls to `Task.spawn` outside any block are rejected at compile time.
2. **Every `Task<T>` value must be consumed by `Task.await`.** A bound Task whose value is never awaited (or explicitly discarded with `_ = Task.await(t)`) is rejected. Discarding the raw Task with `_ = t` is also rejected because it skips the wait.
3. **`Task<T>` values cannot escape their enclosing `concurrent` block.** No `return t`, no `Sender.send(ch.sender, t)`, no storing in a struct field reachable past the block boundary. Tasks are block-local.

### Error propagation

Errors from tasks are values (`Result`), not exceptions. The programmer controls handling per-await:

```nomi
concurrent {
    a = Task.spawn(fn -> fetch_user(42))
    b = Task.spawn(fn -> fetch_order(101))

    // propagates? Err and cancels b as cleanup
    u = Task.await(a)?

    // case handles the error — b is not affected
    o = case Task.await(b) {
        Ok(val) -> val
        Err(_) -> default_order
    }

    Ok(#(u, o))
}
```

### Cancellation visibility

Cancellation has two sources, and both stop the work at its next safe point.

- **Internal cancellation** — the `concurrent { }` block exits non-normally (via `?`, `return`, `break`, or `continue`) and cancels every still-running sibling as cleanup. This is invisible to user code: the cancelled task's body stops executing at the next safe point and unwinds silently. There is no `finally` and no exception type; immutability means there's nothing to clean up at the value level.
- **Ancestor cancellation** — the active app context fires because of an earlier `with App.context = Context.with_timeout(App.context, d)` override or because the embedder cancels the runtime root. A passed deadline is observed the same way: the work under it stops at its next safe point and unwinds, a task settling `Cancelled` and the main line ending with the deadline's error.

A **safe point** is every function call (a tail call included), every loop iteration (an `Iter.loop` step, and each element an iteration passes along, including one with no callback that the runtime drives), and every operation that waits (`timer.sleep`, `Sender.send`, `Receiver.receive`, `Task.await`, a read of standard input).

A task that was cancelled, or whose deadline has passed, stops at the first safe point it reaches, so pure computation stops too. The stop unwinds exactly as a stop in a wait does, running deferred calls on the way out. A single call into Go (a host function or a Go binding) is not interrupted partway; the work stops at the next safe point after it returns. A program must not depend on which safe point a stop lands on.

Put `with App.context = Context.with_timeout(App.context, d)` before a `concurrent` block to give the whole block a deadline:

```nomi
fn fetch_both() {
    with App.context = Context.with_timeout(App.context, Duration.milliseconds(50))

    concurrent {
        a = Task.spawn(fn -> slow_call())
        b = Task.spawn(fn -> slow_call())
        _ = Task.await(a)
        _ = Task.await(b)
    }
}
```

Exceeding that deadline is not a value the block hands back. The work unwinds at its next safe point and everything after it in the deadline's region, the rest of the block holding the `with` line, is skipped. A check written after the `concurrent` block in the same block cannot report the timeout: it sits inside the region the deadline covers and unwinds along with the work. To observe which happened, put the deadline inside a spawned task and read `Task.outcome` from outside the region the deadline covers.

### Forward compatibility

Context is what concurrency (§16) is built on. Each `concurrent` block derives its own context from the active app context, and every task inherits it. The operations that wait (`timer.sleep`, `Sender.send`, `Receiver.receive`) also wait on the context's done channel, so cancellation and deadlines reach across task boundaries.

Put `with App.context = Context.with_timeout(App.context, d)` before the work, in the block that holds it, to give it a deadline. There is no `with_cancel` handle for cancelling explicitly.

### Channels

Typed FIFO channels for inter-task communication, held as their two halves. The `std/channels` module exports the whole channel, the halves, and the operations.

`Channel<T>` is a struct of a `Sender<T>` and a `Receiver<T>`. The halves are what you hand out; the whole channel is what its creator keeps:

```nomi
import std/channels.{Channel, Receiver, Sender}

ch: Channel<Int> = Channel.unbuffered() // every send is a rendezvous

buffered: Channel<Int> = Channel.buffered(4) // up to 4 pending values

producer: Sender<Int> = buffered.sender

consumer: Receiver<Int> = buffered.receiver
```

Buffered or not is a choice about coupling rather than a size, which is why it is two constructors and not a capacity that may be zero: `Channel.buffered` requires a capacity of at least 1, and `Channel.unbuffered` takes none. There is no `Channel.new` — there is no third thing a channel could be.

`Sender.send` returns `Result<Unit, ChannelClosed>` — fails if the channel was closed at send time. `Receiver.receive` returns `Maybe<T>` — `Some(value)` when data is available, `None` when the channel is closed and drained:

```nomi
Sender.send(ch.sender, value) // Result<Unit, ChannelClosed>

Receiver.receive(ch.receiver) // Maybe<T>

Sender.close(ch.sender) // signals no more values will be sent
```

There is deliberately no `Channel.send` or `Channel.receive`. Operations reachable from the whole channel would let the split be bypassed, and being bypassable is the only way it could fail to pay.

**`close` lives on `Sender` alone.** Closing says nothing more is coming, which is a producer's statement to make; a consumer closing what it reads ends the stream for every producer still writing, and it reads like ordinary cleanup right up until it isn't. Giving a worker a `Receiver<T>` rather than a `Channel<T>` is what makes that unwritable rather than merely discouraged.

Both halves name the same underlying channel — the direction is static, enforced by which of the two a function accepts, and there is nothing at runtime keeping them apart.

Channel operations respond to cancellation: a blocked `send` or `receive` inside a `concurrent` block whose context fires unwinds by the silent internal-cancellation path. Ancestor cancellation surfaces through the block's `await` on the main line (see "Cancellation visibility" above).

`ChannelClosed` is a zero-sized distinct type:

```nomi
type ChannelClosed
```

Channels live independent of any specific `concurrent` block: create one inside a block, return it out, and consume it from a later block. A channel's memory is reclaimed once no reference to it remains.

#### Example: producer/consumer pipeline

Each worker takes the half it needs, so the consumer cannot send and neither producer nor consumer can close behind the other's back:

```nomi
import {
    std/channels.{Channel, Receiver, Sender}
    std/io
    std/tasks.Task
}

fn produce(out: Sender<Int>, n: Int) -> Unit {
    case Sender.send(out, n) {
        Ok(u) -> u
        Err(_) -> io.print("send failed")
    }
}

fn consume(inbox: Receiver<Int>) -> Int {
    Iter.loop(fn sum: Int = 0 -> {
        case Receiver.receive(inbox) {
            Some(v) -> sum + v
            None -> break sum
        }
    })
}

fn main() -> Unit {
    ch: Channel<Int> = Channel.buffered(4)

    total = concurrent {
        p1 = Task.spawn(fn -> produce(ch.sender, 10))
        p2 = Task.spawn(fn -> produce(ch.sender, 20))
        p3 = Task.spawn(fn -> produce(ch.sender, 30))
        cons = Task.spawn(fn -> consume(ch.receiver))

        // Wait for all producers, then close so the consumer's loop
        // terminates on the drained-channel None.
        Task.await(p1)
        Task.await(p2)
        Task.await(p3)
        Sender.close(ch.sender)
        Task.await(cons)
    }

    io.print("total=" + Display.to_string(total)) // total=60
}
```

### Supervision

Long-lived background work is owned by named `Supervisor` values from `std/supervisors`. A supervisor is a set of tasks sharing one policy: a required `max_running` bound, a shutdown budget, and a restart policy. Supervisors are created during `boot` and are usually stored on the active app value.

```nomi
import {
    std/duration.Duration
    std/supervisors.Supervisor
}

struct Config {
    context: Context
    audit: Supervisor
    notify: Supervisor
}

fn boot() -> Result<Config, String> {
    Ok(#Config{
        context: Context.root(),
        audit: Supervisor.new(max_running: 4, shutdown_timeout: Duration.seconds(30)),
        notify: Supervisor.new(max_running: 50),
    })
}
```

`max_running:` is required because there is no default concurrency bound that is safe for an unknown downstream. `shutdown_timeout:` defaults to a runtime budget suitable for ordinary background work; set it explicitly when a supervisor owns unusually slow or disposable work.

Creating a supervisor is boot-only. A constructor called from `boot` may create one, so server/domain types can own their own supervisors, but ordinary request code cannot allocate new program-wide task groups.

#### Spawning Under A Supervisor

`Supervisor.spawn(supervisor, body)` starts a task under that supervisor and returns immediately with a `Task<Unit>`. Supervisor-owned task bodies must return `Unit`: nobody is required to await the handle, so a returned value would have no reliable owner.

```nomi
fn handle_order(id: Int) -> Response {
    response = build_response(id)
    _ = Supervisor.spawn(App.audit, fn -> record_audit(id, response))
    response
}
```

The returned handle is optional extra control. You can ignore it with `_ =`, cancel it with `Task.cancel(handle)`, inspect it with `Task.outcome(handle)`, or wait for it with `Task.await(handle)`. Dropping the handle leaks nothing because the supervisor drains its work during shutdown.

For batches, `Supervisor.spawn_all(supervisor, source, f)` mirrors `Task.spawn_all` but uses the supervisor's own `max_running` bound:

```nomi
_ = Supervisor.spawn_all(App.notify, users, send_welcome)
```

#### Flushing And Shutdown

`Supervisor.flush(supervisor)` waits for all currently outstanding work under that supervisor. The program also drains supervisors automatically when `main` returns or the process receives `SIGINT`/`SIGTERM`.

```nomi
fn finish_batch() -> Unit {
    _ = Supervisor.spawn(App.audit, fn -> record_audit(1, "accepted"))
    _ = Supervisor.flush(App.audit)
}
```

Supervisors drain concurrently; shutdown takes as long as the slowest supervisor that still has work, bounded by that supervisor's own timeout. When a budget expires, remaining work is cancelled and abandoned. A second interrupt exits immediately.

#### Failures And Restarts

Task failures that are not returned values are observable through `Task.outcome`. `std/tasks` distinguishes:

```nomi
enum Outcome<T> {
    Completed T
    Cancelled
    Failed Failure
}
```

A body returning `Err(e)` is still `Completed(Err(e))`; it produced a value. `Failed` is for a trap, breakage the program did not plan for (§11 *Traps, `Maybe` and `Result`*).

Supervisors can restart failed work according to their restart policy. Cancellation is not a failure, so cancelling a task does not fight shutdown or restart loops.

#### Concurrency Scenarios

Every concurrent task in Nomi is either owned by a `concurrent` block or by a supervisor. No orphaned work.

**Parallel fetch** — fire N requests, collect results. `concurrent` + `Task.spawn`/`Task.await`:

```nomi
concurrent {
    user = Task.spawn(fn -> fetch_user(id))
    order = Task.spawn(fn -> fetch_order(id))
    u = Task.await(user)?
    o = Task.await(order)?
    Ok(build_response(u, o))
}
```

**Producer/consumer pipeline** — multiple producers feed a channel, one consumer processes:

```nomi
concurrent {
    ch = Channel.buffered<Page>(10)

    producers =
        Iter.map(urls, fn url -> {
            Task.spawn(fn -> {
                url
                |> fetch()?
                |> parse()?
                |> then &Sender.send(ch.sender, &1)
                |> Result.map_err(fn _ -> "channel closed")
            })
        })
        |> Iter.to_list()

    consumer = Task.spawn(fn -> {
        Iter.loop(fn acc = Ok(0) -> {
            case Receiver.receive(ch.receiver) {
                None ->
                    break acc

                Some(page) -> {
                    count = acc?
                    database.save(db, page)?
                    Ok(count + 1)
                }
            }
        })
    })

    _ = Task.await_all(producers)
    Sender.close(ch.sender)
    Task.await(consumer)
}
```

**Long-running/background work** — enqueue audit, email, or periodic work under a named supervisor:

```nomi
fn handle_signup(user: User) -> Response {
    _ = Supervisor.spawn(App.notify, fn -> send_welcome(user))
    #Response{status: 202}
}
```

**Periodic task** — poll an API, clean up stale data, or drain an outbox:

```nomi
fn outbox_worker() -> Unit {
    Iter.loop(fn -> {
        drain_pending(App.outbox)
        timer.sleep(Duration.seconds(1))
    })
}
```

**Request-scoped concurrency inside background work** — a supervisor owns the background task; a nested `concurrent` block owns per-request parallelism inside that task.

Waiting on several event sources through one channel is shown in [std/channels](/reference/channels/#multiplexing).

## 17. Tests

Tests can live at file scope in any `.nomi` file, including files whose names end in
`_test.nomi`. Test declarations
are inert during ordinary `nomi run` loading and execute only under
`nomi test`. How `nomi test` finds, selects, times and reports tests is in
the [tooling reference](/tooling/running-tests/).

The syntax is declaration-shaped:

```nomi
test "new user" {
    user = users.new("Alice", 30)
    assert user.name == "Alice"
}

group "defaults" {
    setup #{name: "No Name"}

    test "default user", #{name} {
        user = users.default()
        assert user.name == name
    }
}
```

`test "name" { ... }` is one executable test case. `group "name" { ... }`
groups tests. A `test` is declared at the top level of a file or in a
`group`, and a `group` at the top level. One inside a body (a function's, a
lambda's, a test's, an attached test's or a `once` initializer's) is the error
`` a `test` is declared at the top level of a file or in a `group`; it cannot be nested inside a body ``,
or `` a `group` is declared at the top level of a file; it cannot be nested inside a body ``. A group's `setup` produces a value, and a test receives it
through a pattern after the test's name (`test "default user", #{name}` above).
`group` is a keyword only at the top level and before the group's name
string; anywhere else it is an ordinary name, so `group = Iter.group_by(...)`, a
parameter or a field named `group` work as written. A top-level `group {`
is a group with its name missing,
`` a `group` needs a name; name the group for what its tests share, such as `group "dates" { ... }` ``.
A group's parts are described after attached tests, below.

A test must be able to fail, so its body holds at least one `assert`,
`refute` or `subtests` statement; a test without one is
`test block must contain at least one assert or refute`, and an attached
test without one is `attached test must contain at least one assert or refute`.

An attached test uses a docs-flavored `//!` prompt immediately before the
declaration it exercises. It is discovered and run by `nomi test` like an
ordinary test declaration, and the body is type-checked in the following
declaration's lexical scope. Its lines hold what a `test` block's body holds,
`subtests` included. Contiguous `//!` lines form one attached test; a
physical blank source line starts a separate attached test. Its `//!`
starts the line, after nothing but indentation; a `//!` after code on its
line is a parse error. The grammar:

```
attached-test      = attached-test-line+
attached-test-line = "//!" [statement]
```

For example:

```nomi
//! assert Int.to_string(42) == "42"
//! assert Int.to_string(-7) == "-7"
//
host fn to_string(n: Int) -> String

//! assert answer() == 42
//
fn answer() -> Int {
    42
}
```

Put setup before ordinary `assert` / `refute` statements, and keep related
assertions in the same attached test.

A `group` holds at most one `clock` line, at most one `boot` line, at
most one `setup`, and its `test` blocks. Each part is optional, and the lines
may appear in any order, before, between or after the tests: they run in a
fixed order whatever their position (below). `nomi fmt` places them first, in
the order they run: `clock`, `boot`, `setup`, then the tests in source order.
Groups do not nest; a `group` inside a `group` is
`` a `group` cannot contain another `group`; write a sibling group instead ``.
A second `clock`, `boot` or `setup` is a parse error, such as
`` a `group` has at most one `setup` line ``.

The `boot` line calls an entry's boot (§15 *Scoped application fields*). The call is an ordinary call
checked against the boot's signature: `boot server.boot()` calls a boot that
takes no parameter or whose parameter has a default, and
`boot server.boot(startup)` passes a `Startup` to one that takes it. Most tests
need no startup input, so a boot that reads startup usually defaults its
parameter to `#Startup{}`. A test file reaches the boot by importing its entry
file:

```nomi
// server.nomi
import std/io

pub interface Mailer {
    fn send(mailer: self, to: String) -> Result<Unit, String>
}

pub type SmtpMailer

impl Mailer for SmtpMailer {
    fn send(_mailer: SmtpMailer, to: String) -> Result<Unit, String> {
        io.print("smtp: welcome ${to}")
        Ok(Unit)
    }
}

pub struct App {
    mailer: Mailer
    sender: String
}

pub fn boot(startup: Startup = #Startup{}) -> Result<App, String> {
    sender = Map.get(startup.env, "SENDER") |> Maybe.with_default("noreply")
    Ok(#App{mailer: SmtpMailer, sender})
}

pub fn welcome(to: String) -> Result<Unit, String> {
    Mailer.send(App.mailer, to)
}

fn main() {
    _ = welcome("ada@example.com")
}
```

```nomi
// test_support.nomi
pub fn startup() -> Startup {
    #Startup{env: %{"SENDER" => "ada"}}
}
```

```nomi
// server_test.nomi
import {
    server
    server.App
    server.Mailer
    test_support
}

type FakeMailer

impl Mailer for FakeMailer {
    fn send(_mailer: FakeMailer, to: String) -> Result<Unit, String> {
        if to == "" {
            Err("no address")
        } else {
            Ok(Unit)
        }
    }
}

group "welcome" {
    boot server.boot()

    setup {
        with App.mailer = FakeMailer
        "ada@example.com"
    }

    test "sends through the installed mailer", to {
        assert server.welcome(to)
    }

    test "falls back to the default sender" {
        assert App.sender == "noreply"
    }
}

group "configured sender" {
    boot server.boot(test_support.startup())

    test "reads the booted sender" {
        assert App.sender == "ada"
    }
}
```

A group does not define its own boot: a `fn boot` inside a `group` is
`` a `group` does not define `fn boot`; it names an entry's boot on a `boot` line, such as `boot server.boot(startup)` ``,
and a `boot` line that calls anything but an entry's boot is
`` `boot` in a `group` calls an entry's boot, the `fn boot` of a file that defines `fn main`, such as `boot server.boot(startup)`; `make_app` is not one ``.
A test outside a group, or in a group with no `boot` line, runs with no boot
and cannot read application fields.

`setup expr`, or `setup { ... }` with statements before its final value,
produces the value the group's tests receive. It may be any value; a setup
whose last line is a statement, such as a `with` line, produces `Unit`. One
whose last line is `assert x` or `refute x` produces what `ok = assert x`
binds, and a test binds a `Unit` setup value as any `Unit` binding does.
`return value` inside a setup ends the setup, not the test, with that value,
as it ends a function; the setup's type is the type its final value and every
`return` agree on. A test
binds the value with a pattern after its name: a name
(`test "loads rows", db`), a tuple (`test "pair", #(left, right)`), or a record
(`test "default user", #{name}`). A test with no pattern ignores the value. The
pattern must match every value of the setup's type; a refutable pattern such as
`Some(n)` or a literal is
`a test's pattern must match every setup value; bind it with a name or an irrefutable pattern and match it in the body`.
Setup-local bindings do not reach the tests; return what a test should see.

Each test starts fresh. Its clock is selected, the `boot` line's call runs and
its application value is published, then `setup` runs, then the test's body.
Nothing carries from one test to the next. A `with` line in `setup` stays in
force for the body of the test it serves, so `setup` is where a group installs
fakes. `defer` statements in boot and in setup run when that test finishes,
after its body and its owned work:

```nomi
group "store" {
    setup {
        db = sqlite.open("tasks.tsv")?
        defer sqlite.close(db)
        db
    }

    test "loads rows", db {
        assert Store.count(db) == 0
    }
}
```

A `with App.field = value` line in a test body replaces an application field
for the rest of that body; callees that read `App.field` see the replacement.

A `group` may declare its clock on a `clock` line: `clock Clock.Virtual`,
or `clock Clock.System` (the default), with `Clock` imported from
`std/testing`. Under a virtual clock, time moves only when every task in the
test is blocked, so a test that sleeps or waits on a deadline costs nothing and
takes the same path on every run, and work that can never finish is reported
as a deadlock rather than hanging. Waiting on something outside the program
(reading input, a real network call) never lets a virtual clock move, so it is
reported as a deadlock too.

Assertions are language forms, not functions:

```nomi
test "membership" {
    assert "admin" in roles
    refute "banned" in roles
}
```

`testing.check(expr)` accepts the same subjects as `assert` and returns
`Result<Subject, AssertionFailure>` instead of propagating failure. Bool
subjects return their successful shape (`True`); `Result<T, E>`,
`Maybe<T>`, and custom `Assertable` subjects return the original subject value
on success. An `Assertable` value succeeds when its `failure` function returns
`None` and fails with custom details when it returns `Some(AssertionDetails)`.

```nomi
import std/testing

passed = testing.check(user.name == "Alice")

failed = testing.check(user.name == "Grace")

assert passed == Ok(True)

refute failed
```

A test body, or a `group`'s `setup` block, whose final value is
`Err(AssertionFailure)` fails with that failure's report, so a body ending in
`testing.check(total == 10)` fails like one ending in `assert total == 10`.
The rule reaches through a final `if`, `case` or block to the arm that ran. A
body whose final statement is itself an assertion (`assert`, `refute`,
`assert pattern = value`) is judged by the assertion, not by its value.

`return` in a test body ends the case, as it ends a function: the body's
pending deferred calls run and the case passes. `return value` makes `value`
the body's final value, so `return testing.check(total == 10)` fails the case
when the check fails, and any other value is discarded.

A failed assertion's report lists the operands it compared under `values:`,
each with its value. A value reads structurally there: a String is quoted,
a struct's fields are sorted by name, and a type's `impl Display` is not
consulted. A value whose type has a hand-written `impl Debug` reads as that
impl renders it, at any depth, as `dbg` prints it; a derived or universal
`Debug` does not change the row. A literal operand has no row, since the
assertion line already shows it, and neither does a function named by its
own name (`main` would read `<func: main>`). A name bound to a function
keeps its row, which says which function it holds (`g = <func: double>`).

When `assert a == b` fails and both operands are Strings, at least one of
them holding a line break, the report shows a line diff in place of their
two rows. The left operand is the actual value and the right the expected
one, so write the value under test on the left. The diff's header names
the two sides. Each row is a marker column, `│`, then the line's text as it
is: `-` marks a line only the expected side has, `+` a line only the actual
side has, and a blank marker a line both have. When the expected side is a
`"""` literal written in the file, each of its lines also carries, left of
the marker, the line of the file it is written on; a line only the actual
side has carries no number. A changed empty line reads `(empty line)`.
More than three unchanged lines away from a change collapse to
`... N lines match ...`. A changed line ending in whitespace ends in `$` (a
trailing tab reads `\t`), a carriage return reads `\r`, and when only one
side ends in a newline the other's last line is followed by
`\ no newline at end`. Since the diff shows the expected literal's lines,
the assertion above it writes that literal collapsed: `""" lines 8-10 """`
names the lines of the file it spans, or `""" ... """` when its lines are
not numbered (an interpolated value holding a line break changed their
count). A literal with no diff after it is shown whole:

```text
  line 7: assertion failed
    assert output == """ lines 8-10 """
    expected """ ... """ (-) and actual output (+) differ

         8   │ balance?
         9 - │ Your balance: 500
        10 - │ bye
             │ \ no newline at end
           + │ Your balance is 500
           + │ bye  $
             │ ($ ends a line that ends in whitespace)
```

A failed `refute a == b` or `assert a != b` means the two were equal, so it
has no diff. On a terminal the `-` rows are red, the `+` rows green, and the
line numbers and `(empty line)` dim.

An `Assertable` can ask for that diff itself: an `AssertionDetails` with
both `actual` and `expected` set, and different, shows a line diff of the
two in place of its `actual:` row.

A report that shows a line diff has no `values:` row for a String the diff
already shows: one equal to either side, line for line, with trailing
whitespace and final newlines set aside. So a failed replay prints no row
for its script, even one that interpolates a value, and when no row is
left the `values:` heading goes too.

`assert` and `refute` can wrap pipelines. Put the keyword at the head so the
whole pipeline is the assertion subject:

```nomi
assert "Ada Lovelace"
    |> String.contains("Ada")

refute "Grace Hopper"
    |> String.contains("Ada")
```

`assert expr` and `refute expr` propagate `AssertionFailure` to the nearest
enclosing test or `Result`-returning function. Bool assertions return the
successful shape: `assert` expects and returns `True`, while `refute` expects
and returns `False`. Result assertions validate shape without extracting:
`assert result` requires `Ok(_)`, while `refute result` requires `Err(_)`.
Maybe assertions mirror the same shape: `assert maybe` requires `Some(_)`,
while `refute maybe` requires `None`. Custom `Assertable` subjects succeed by
returning their original subject value after `Assertable.failure(...)` returns
`None`. An assertion stands as a statement or as a binding's value (`ok = assert
x`), and is not an operand: `not assert x` passes when `x` holds and is then
`False`, so it is the error `` `assert` cannot be an operand of `not` ``, whose help
suggests `refute x` or `assert not x`. An assertion on either side of a binary
operator other than `|>` is the same error. Anywhere else a value is needed,
an assertion is the error `` `assert` cannot be used as a value here ``: as
another assertion's subject (`assert assert x`), a call's argument, a
collection element, inside parentheses (`ok = (assert x)`), a condition or
scrutinee, a returned value, or the head of a pipe (`(assert x) |> f()`; put
the keyword before the whole pipeline instead). A case arm's body may be an
assertion, as a statement may. Its value is the same wherever it stands:
`ok = { assert x }`, an `if` or `case` arm ending in `assert x` whose value
is bound, `ok: Bool = assert x` and `Some(n) = assert m else { ... }` all
bind what `ok = assert x` binds, and `_ = assert x` judges `x` and discards
it. A failure exits the nearest enclosing test or `Result`-returning
function as a statement assertion's does, so in `main` (which then returns
`Result<Unit, AssertionFailure>`) it ends the program with the report.

Assertions may also bind through a pattern. The pattern uses the same language
as ordinary destructuring and `case` arms. The right-hand side is evaluated
normally; the pattern must match, and a mismatch is reported as an assertion
failure:

```nomi
assert [left, right] = pair

assert Err(Error.InvalidFormat(reason)) = Date"not-a-date"
```

In tests, use `?` when a fallible value is setup for the rest of the test.
The test runner reports the `?`'s source and returned value if setup exits
early. Use a pattern assertion when the returned shape is itself part of the
test's claim, such as `assert Err(Error.InvalidFormat(_)) = Date.parse(text)`.
A `?` or an assertion in a `group`'s `setup` block behaves the same
way: the setup runs inside each case it serves, so an early exit there fails
that case with the same report, and none of the case's body runs.

`subtests rows, pattern { body }` runs one test's body over a table of rows.
`rows` is anything an `Iter` accepts (a `List`, `Vector`, `Set`, a `Map`,
whose rows are its `#(key, value)` pairs, a `Range` or an `Iter`), and the body
runs once per row, in order, with `pattern` bound to the row. The pattern
must match every row, as a test's setup pattern must; a refutable one is
`` a `subtests` pattern must match every row; bind it with a name or an irrefutable pattern and match it in the body ``,
and rows that are not iterable are
`` `subtests` runs its body once per element of what it is given, which must be something `Iter` accepts, such as a List, a Range or an Iter; got Int ``.

```nomi
test "determines palindromes" {
    cases = [#("abba", True), #("abc", False), #("x", True)]

    subtests cases, #(line, known_palindrome) {
        assert is_palindrome(line) == known_palindrome
    }
}
```

A failed assertion in the body ends that row only, and the next row runs.
After the last row, when any row failed, the statement fails as one
assertion does, with a report that lists each failed row: the row rendered
as a `values:` row renders a value, then that row's own assertion report,
then the count. Rows that pass are not listed: a test whose rows all pass
prints its one `ok` line with the number of rows it ran,
`ok palindrome_test.nomi :: determines palindromes (3 cases)` (`(1 case)` for
one row). Were the second row above `#("abc", True)`, the test would report:

```text
FAIL palindrome_test.nomi :: determines palindromes
  subtest #("abc", True): line 5: assertion failed
    assert is_palindrome(line) == known_palindrome
    values:
      line
        = "abc"
      is_palindrome(line)
        = False
      known_palindrome
        = True
  1 of 3 subtests failed
```

A row's final statement whose value is `Err(AssertionFailure)` fails the
row, as it fails a test body, so a row may end with a helper that asserts:

```nomi
fn check_row(line: String, known_palindrome: Bool) -> Result<Unit, AssertionFailure> {
    assert is_palindrome(line) == known_palindrome
    Ok(Unit)
}

test "determines palindromes" {
    subtests [#("abba", True), #("abc", False)], #(line, known_palindrome) {
        check_row(line, known_palindrome)
    }
}
```

`subtests rows, pattern, name { body }` names each row. `name` is any
expression of type `String`, written after the pattern and a comma. It is
evaluated once per row, after the pattern binds and before the body runs, in
the scope of the pattern's bindings and the enclosing test's, so it may read
a column (`description`) or build a name from several
(`` "${a} + ${b}" ``). A binding that only the name reads counts as used. A
name of another type is
`` the name of a `subtests` row must be a String, got Int ``.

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

A failed row's report shows its name, rendered as a String literal, where the
rendered row would be; the rest of the report is unchanged. Two rows may share
a name, and each failed one is listed under it. Were `is_leap_year(2000)`
`False`, the test above would report:

```text
FAIL leap_test.nomi :: leap years
  subtest "year divisible by 400 is leap year": line 8: assertion failed
    assert is_leap_year(year) == expected
    values:
      year
        = 2000
      is_leap_year(year)
        = False
      expected
        = True
  1 of 2 subtests failed
```

`_` and a `_`-prefixed name discard a column with or without a name, so a
description column may still be left out of a pattern
(`subtests cases, #(_, year, expected) { ... }`). The name runs on its own,
before its row, so `return`, `break`, `continue`, `?` and an assertion
written directly in it are errors, such as
``` `?` cannot be used in the name of a `subtests` row: the name is evaluated on its own, before the row runs ```.
A name that traps fails its row, and the row's body does not run. That row is
reported under the rendered row, with the header
`its name trapped:` and the trap's text, without the trap's own `line N:`
when the trap is on the name's line, then the name as written:

```text
  subtest 0: line 12: its name trapped: division by zero
    "${10 / n}"
```

The name ends where the body's `{` begins. A struct literal starts with `#`,
so it stands in a name as anywhere else:
`subtests pairs, #(x, y), #Point{x, y} |> Point.describe { ... }`.

A `subtests` statement is its test's assertion, so its body must be able to
fail a row: one with no `assert` or `refute` of its own (outside a lambda or
a nested `fn`) whose final value is not a `Result<_, AssertionFailure>`, in
any arm of a final `if` or `case`, is
`` `subtests` body must contain an assert or refute, or end each row with a Result<_, AssertionFailure> ``. A trap in a row (a division by zero, a `case`
with no arm, a `todo`) is not caught: it fails the test as a trap anywhere in
it does, and the rows after it do not run.

`subtests` is a statement, and its value is `Unit`. It stands where a
statement assertion may, and its failure leaves the same way: it fails a test
body, and in a function returning `Result<_, AssertionFailure>` the function
returns `Err(failure)`, whose `keyword` is `"subtests"`, whose `reason` is the
count line (`2 of 3 subtests failed`), and whose `subtests` field lists each
failed row as a `SubtestFailure` with its `row` and its `failure`;
`AssertionFailure.format` renders the same report. Anywhere an assertion is
not allowed, `subtests` is the same error with `subtests` named in it: in a
function with any other result
(`` `subtests` can return AssertionFailure, but the enclosing function returns Int ``),
in a lambda, in a `once` initializer or a default. It cannot be written in a
`group`'s `setup`
(`` `subtests` cannot be used in a `setup`: a setup builds the value each test binds ``),
or inside another `subtests` body
(`` `subtests` cannot be written inside another `subtests` body: each row of the outer statement is one case ``).

A row is not a function, and every row runs to its end, so `return`, `break`,
`continue` and `?` written directly in the body are errors, such as
`` `return` cannot be used in a `subtests` body: a row is not a function, and each row runs to its end ``
and `` `?` cannot be used in a `subtests` body: a row is not a function, so there is nothing to return the Err or None to ``.
Inside a lambda or a nested `fn` in the body they leave that, as anywhere.

Each row a test runs is a case in the `test result:` totals. A test that runs
`subtests` counts as many cases as rows it ran, the rows of several
statements summed, and a test with none counts one. A failed row is a failed
case and a passing row a passed one, so a test of 9 rows of which 1 failed
adds `8 passed, 1 failed`. A failure outside every row (an assertion after the
rows, a trap in a row, which stops the rows after it) is one more case, and it
failed. A test that cannot run counts one blocked test, whatever its rows. In
`nomi test --format json` each test record carries its `cases` count, a failed
one its `failed_cases`, and the summary counts cases. `--line`, an editor's
test lens and the debugger still treat the test as one test. A breakpoint in
the body stops once per row, in a frame of its own.

`subtests` is a keyword only where a statement starts with it, an expression
starts on its line, and a comma follows that expression. Anywhere else it is
an ordinary name: `subtests = rows`, `subtests(2)` and a function named
`subtests` keep working.

That makes assertions usable in production code as runtime checks as well as in
tests. Inside `nomi test`, a failed assertion stops that test and reports the
failure; other discovered tests continue to run. `nomi test` exits nonzero if
any test file fails to load, any test case fails, or the VM cannot run a case
(it is reported `BLOCKED`; see the [tooling reference](/tooling/when-code-cannot-run-yet/)). Test names must be unique
within a file by their full path, including enclosing test groups. A
`test` or `group` name that is empty or only whitespace is a compile error.
Assertion failures carry observed values for comparison operands, predicate-call
arguments, and pipeline stages where available, so ordinary Nomi expressions can
produce useful test reports without a separate assertion-helper API for each
operation.

### Testing

Tests use the same language mechanisms as application code. A `group`
runs the entry's boot on its `boot` line with a `Startup` the test builds,
replaces fields with `with Config.field = value` lines in `setup` or in a test
body, and uses `defer` for temporary databases, files, or servers that must
close when each test finishes:

```nomi
// main_test.nomi
import {
    app.Config
    main
}

group "limited app config" {
    boot main.boot(#Startup{env: %{"NOMI_ENV" => "test"}})

    test "handles connection limit" {
        assert Config.max_connections == 2
    }
}
```

A test's standard input and output are captured with `io.capture` and `io.replay` ([std/io](/reference/io/)), and its files with [std/fs_testing](/reference/fs_testing/).

## 18. Typed literals and keyword declarations

### Typed literals

**The `Literal` interface.** A type backs its literal by implementing the compiler-known `Literal` interface (imported from `std/literals`, alongside `Fragment`):

```nomi
pub opaque struct Date {
    // ...fields...
}

impl Literal for Date {
    fn from_fragments(fragments: List<Fragment<String>>) -> Result<Date, ParseError> {
        ...
    }
}

type Sql

impl Literal for Sql {
    fn from_fragments(fragments: List<Fragment<Display>>) -> Query {
        ...
    }
}
```

- The prefix is the type's own name; it appears at use sites as `<Type>"..."`.
- `from_fragments` is supplied by an implementation of the compiler-known `Literal` interface for the prefix type. It is reached through typed-literal syntax (`Sql"..."`), not called as an ordinary file function.
- The contract is `from_fragments(List<Fragment<I>>) -> R` with the impl free to choose `I` (the per-slot value interface) and `R` (the literal's static type). `Literal` is declared `interface Literal<I, R>`; the impl pins both — `I` in the parameter position, `R` in the return.
- The body is just a function body — no special semantics, no hidden parameters.

**The prefix is a type already in scope.** There is no separate module for literal prefixes: the use site `<Type>"..."` resolves `<Type>` to a type by ordinary name lookup, and that type's `(Literal, <Type>)` impl supplies the handler.

- A *domain type* makes the use site read as a constructor (`Date"2026-05-04"` builds a `Date`, exactly like `Date.new(...)` would).
- A *zero-sized `type Sql`* gives a DSL a dedicated stateless value type (`Sql"SELECT ..."`).

Imports work like any other type: `import std/calendar.DateTime` brings the type, and its `Literal` impl comes with it, like a `Display` impl. Collisions between an imported prefix type and a local definition raise the regular cross-name diagnostic.

**Prefix resolution at the use site.** Adjacency decides: `Date"..."` is a typed literal, and `Date "..."` is a type reference next to an unrelated string. At each `<Type>"..."` site, `<Type>` must resolve to a type with a `(Literal, <Type>)` impl. If `<Type>` isn't a type, or the type has no `Literal` impl, the error is at the prefix's position (parallel to "`T` has no `Display` impl").

**A tag type declares `from_fragments` exactly once, and a second declaration is an error at the use site.** Elsewhere the language chooses between two interfaces that share a function name by reading the call: an interface-qualified call names the one it means. A typed literal names no method (`from_fragments` is fixed by this section), so there is nothing to read, and the language rejects rather than picking. Both spellings of the clash are rejected:

```nomi
type Pick

impl Literal for Pick {
    fn from_fragments(fragments: List<Fragment<String>>) -> String {
        ...
    }
}

impl Pick {
    pub fn from_fragments(fragments: List<Fragment<String>>) -> String {
        ...
    }
} // error here, at `from_fragments`, and at `Pick"..."`

interface Other {
    fn from_fragments(fragments: List<Fragment<String>>) -> Int
}

impl Other for Pick {
    fn from_fragments(fragments: List<Fragment<String>>) -> Int {
        ...
    }
} // error at `Pick"..."`
```

The diagnostic points at the tag, names the rival declaration's line, and says which block to change. It is a rule about the LITERAL and not about the declarations: the second program is legal so long as nothing writes `Pick"..."`. The first is also an error at the inherent `from_fragments`, since a type's own function may not share a name with one of its impls' functions (§12 *Function Name Collisions*).

**The rule follows from the desugaring rather than adding to it.** Written by hand, `Pick.from_fragments([...])` with the second interface present is already rejected by §12 *Function Name Collisions*' ambiguity check, which can suggest a fix a literal cannot use (`qualify by interface, e.g. Literal.from_fragments(...)`). With the inherent block present, the declaration itself is rejected. Otherwise the sugar would be the only form that picked where its own desugaring refuses. In Go, two methods of one name on one type cannot be written at all.

**Desugaring.** A typed literal is the type name, whether it is raw, and its interleaved static and dynamic body parts. At evaluation it desugars to the type-qualified call into the type's handler:

```text
<Type>.from_fragments(fragments: List<Fragment<I>>): R
```

where `Fragment` is the `std/literals` ADT:

```nomi
pub enum Fragment<T> {
    Static String
    Dynamic T
}
```

Nothing in the `std/literals` cluster is in the prelude: not the `Literal` interface, the `Fragment` type, or its `Static`/`Dynamic` variants. Handler authors are the only ones who name them, so they import them: `import std/literals.{Fragment, Literal}` for the interface and type, plus `import std/literals.Fragment.{Static, Dynamic}` to pattern-match the variants. Every other program only uses `<Type>"…"`, so the words are not reserved globally as `Some`, `None`, `Ok` and `Err` are.

Each `${expr}` slot in the body becomes a `Dynamic(value)`; intervening literal text becomes a `Static(text)`. The fragment list always alternates `Static, Dynamic, Static, Dynamic, ..., Static` — the leading and trailing `Static` are present even when empty, so consumers can rely on the alternation.

For example, `Joiner"name: ${name}, age: ${age}"` desugars to a call equivalent to:

```nomi
Joiner.from_fragments(
    [Static("name: "), Dynamic(name), Static(", age: "), Dynamic(age), Static("")]
)
```

**Signature contract.** The compiler verifies at each typed-literal site that the prefix type's handler is:

```nomi
fn from_fragments(fragments: List<Fragment<I>>) -> R
```

- `I` is the per-literal value-type interface — the constraint each `Dynamic` slot's value must satisfy. Common choices: `Display` for stringifying-then-parsing handlers, `Bindable` for SQL parameter binding, `Safe` for HTML escaping. Concrete (non-interface) `I` is allowed too — `Fragment<String>` accepts only String-typed slots.
- `R` is the handler's result. For fallible parsing it is typically `Result<T, E>`; for builders it is the produced domain value (`Html`, `Query`, ...). A double-quoted literal's type is `R`. A backtick literal's type is `R` too, except when `R` is `Result<T, E>`: then it is `T` (see "Raw typed literals are checked at compile time" below).

At each `${expr}` slot, the compiler checks that the slot expression's type implements `I`; a mismatch is a type error pointing at the offending slot. The interface in `List<Fragment<I>>` is used as an existential: slot values are heterogeneous per element, each implementing `I` in its own way (see §4 on interface-as-existential).

**Coherence.** A typed-literal handler is an ordinary interface impl, so the impl rules apply unchanged. There is at most one `(Literal, <Tag>)` impl program-wide (the coherence check), and the orphan rule requires either `Literal` or the tag type to be declared in the implementing package. A type argument the package declares does not admit a `Literal` impl, as it admits other impls (§12, *Foreign Types*): the handler is chosen by the tag alone, so a second impl for a tag would take its literals away from the first.

**Raw typed literals.** A backtick delimiter disables `${...}` parsing inside the body. The body becomes a single `Static` fragment containing the verbatim text — no `Dynamic` slots. The same handler signature applies. Useful when `${...}` or backslashes appear literally in the embedded language.

**Raw typed literals are checked at compile time.** A raw body never interpolates, so the handler's input is fixed text. When the handler can fail (it returns `Result<T, E>`), the compiler runs it while checking the program, and the literal's type is `T`:

- `Ok(v)`: the literal is a `T`. `` Regex`\d+` `` is a `Regex<Unit>`, so it needs no `?`, and `` once letters = Regex`[A-Za-z]+` `` works at the top level of a file.
- `Err(e)`: the literal is a compile error at the literal, carrying the handler's message (the `Display` rendering of `e`, or its `Debug` rendering when `E` has no `Display`): `` Regex`[` `` is ``typed literal Regex`[` is invalid: error parsing regexp: missing closing ]: `[` ``.
- A handler that reaches an effect (output, files, the clock, tasks, an app field), or that does not finish within the compiler's step limit, cannot be run at compile time, and the literal is a compile error saying so. Write such a literal with double quotes and handle its `Result`.

```nomi
import {
    std/io
    std/regex.Regex
}

once letters = Regex`[A-Za-z]+`

fn main() {
    digits: Regex<Unit> = Regex`\d+`
    io.print(String.find_all("order 66, aisle 7", digits)) // [66, 7]
    io.print(String.find_all("ab 12 cd", letters)) // [ab, cd]
}
```

A `?` on a backtick literal checked at compile time is the ordinary `` `?` requires a Result or Maybe `` error, whose hint says the literal is already a `T` and to remove the `?`.

A pattern of `std/bits` is one such literal, checked where the program is checked:

```nomi
import std/bits.Bits

once continuation = Bits`10aa_aaaa`

fn payload(byte: Int) -> Maybe<Int> {
    Bits.field(continuation, byte)
}
```

The quote style alone decides this. A double-quoted typed literal keeps its handler's result type, interpolated or not: `Date"2026-05-04"` and `Date"${year}-05-04"` are both `Result<Date, Error>`, built when the program runs. A handler that cannot fail (returns `T` itself) gives the same type in both forms.

A `Regex` literal is the one whose type the compiler computes from its text. With no `${...}` its pattern is known, so `Regex"(\\d+)"` is a `Result<Regex<String>, String>`, while `Regex"room ${n}"` is a `Result<Regex<List<Maybe<String>>>, String>`, the type of a regex compiled while the program runs ([std/regex](/reference/regex/#capture-types)).

At run time a backtick literal still calls its handler, once per literal site: the first evaluation builds the value and later evaluations reuse it, so a literal in a loop is not rebuilt on each iteration. The handler is pure and its input fixed, so the run finds the `Ok` the compiler found.

**Indentation and `${...}` rules.** Triple-quoted typed literals follow the same leading-newline strip, min-indent baseline, trailing-newline strip rules as plain triple-quoted strings (see "Triple-quoted strings" above). The `${expr}` interpolation and `\${` escape rules from "String Literals" above also apply unchanged inside non-raw typed-literal bodies.

**Worked example: `std/calendar`.** The canonical demonstration. `std/calendar` defines an opaque `Date` type whose `Literal` impl's `from_fragments` takes `List<Fragment<String>>` and returns `Result<Date, Error>`:

```nomi
// std/calendar.nomi (excerpt; stdlib files import each other with bare paths)
import literals.{Fragment, Literal}

pub opaque struct Date {}

impl Literal for Date {
    fn from_fragments(fragments: List<Fragment<String>>) -> Result<Date, Error> {
        body = Iter.reduce(fragments, fn acc = "", frag -> {
            case frag {
                .Static(s) -> acc + s
                .Dynamic(v) -> acc + v
            }
        })

        Date.parse(body)
    }
}
```

At the use site:

```nomi
import {
    std/calendar.Date
    std/io
}

fn main() {
    case Date"2026-05-04" {
        Ok(d) -> io.print("year=${Date.year(d)}")
        Err(_) -> io.print("parse failed")
    }

    month_str = "07"

    case Date"2026-${month_str}-04" {
        Ok(_) -> io.print("ok")
        Err(_) -> io.print("err")
    }
}
```

`Date` is opaque, so outside callers can't bypass parsing. Because parsing is fallible, a double-quoted `Date"…"` is a `Result<Date, Error>` at the use site above; callers match it with `case` or unwrap it with `?`. A backtick `` Date`2026-05-04` `` is checked at compile time and is a `Date`.

The `Literal` conformance makes `Date` itself the tag; `from_fragments` is the fixed function name. The same shape (opaque type, fallible parse, `Display` or a domain interface for slots) applies to `Time`, `NaiveDateTime`, `OffsetDateTime` and `DateTime`, and to user-defined cases like `Url`, `Regex` or `Json`.

**Worked example: `Box` (a domain type as its own tag).** A user-defined type backs a tag by implementing `Literal`:

```nomi
import {
    std/io
    std/literals.{Fragment, Literal}
}

pub struct Box {
    contents: String
}

impl Literal for Box {
    fn from_fragments(fragments: List<Fragment<String>>) -> Box {
        body = Iter.reduce(fragments, fn acc = "", frag -> {
            case frag {
                .Static(s) -> acc + s
                .Dynamic(v) -> acc + v
            }
        })

        #Box{contents: body}
    }
}

fn main() {
    b = Box"hello" // reads as a constructor; no separate tag binding
    io.print(b.contents) // hello
}
```

**Tooling.** Editors may use the tag identifier to highlight the body with an embedded grammar (e.g. Zed via tree-sitter `injections.scm`). The tag-to-grammar mapping is editor-side and not part of the language definition; the compiler treats every tag as opaque.

### Keyword Declarations

A top-level declaration that starts with a keyword and a name is a
**keyword declaration**, read by one rule whatever the keyword:

```
[pub] keyword name [(params)] [-> type] [raw body]
```

Each part after the name may be left out: `message cart_items(count: Int)
`...`` and `noun item `...`` fit it. A keyword and a name in a row start
nothing else at the top of a file, and a line break between them ends a
statement. The name is snake_case: `message Hi` is `` the name of a
`message` is snake_case, not the type name `Hi` ``, and a name before a type
name starts no declaration, so `pub strct Point` is `` `strct` declares
nothing: a type is declared with `struct`, `enum` or `type` ``. The body is
a backtick raw string.

The keyword decides what the declaration means. `message` and `noun` are
the keywords Nomi knows (§18, *Messages* and *Nouns and agreement*). Their
body is MessageFormat 2 and takes no tag (`` a `message` body is
MessageFormat 2 text and takes no tag: remove `Mf2` ``). Any other keyword
is the error `` unknown declaration keyword `database` ``. `nomi fmt`
prints each part that was written.

Nomi has no macros. Code a library would generate from data, such as
functions from SQL queries or an enum from a list of words, is written by a
tool the library ships (`nomi tool`, [tooling reference](/tooling/commands/)) into ordinary `.nomi`
files that a program imports and commits.

### Messages

Text a person reads is declared once, in the program's source language,
with `message`, and translated in catalogs, one TOML file per locale. The
text is [MessageFormat 2](https://www.unicode.org/reports/tr35/tr35-messageFormat.html)
(MF2), the Unicode standard stable since CLDR 47, so translation tools read
it.

```nomi
/// How many items the cart holds.
pub message cart_items(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} item in your cart}}
    * {{{$count} items in your cart}}
    `
```

`message` and `noun` declarations follow the general rule for keyword declarations (§18 *Keyword Declarations*).

#### The declaration

A `message` declares a function of the same name whose parameters are the
message's and whose result is a `Message` (`std/message`). It is called like
any function of its file, `cart.cart_items(3)`, and takes a doc comment and
`pub`. It writes no `-> type`. Its body is the text in the source locale,
`[i18n].source_locale` (English unless the manifest says otherwise).

A `Message` is locale-free: it holds which message and its arguments, and
`Message.format(message, locale)` writes it in a locale. Libraries return
messages and leave the formatting to the code that knows the reader's
locale. Two messages are equal when they are the same declaration with equal
arguments, `Debug` shows `cart.cart_items(3)`, and `Message` implements
`Localize`, so a message passed to another message is formatted in the same
locale.

The functions MF2 text formats with are the stable `:string`, `:number`,
`:integer`, `:percent` and `:currency`, the draft `:date`, `:time` and
`:datetime`, and four of Nomi's own, in the `nomi:` namespace MF2 gives a
function an implementation adds (a tool that does not know one still parses
the text):

| Function | Parameter type | Options |
|---|---|---|
| `:integer` | `Int` | `select`, `useGrouping`, `minimumIntegerDigits` |
| `:number`, `:percent` | `Int`, `Float`, `Decimal` | those, `minimumFractionDigits`, `maximumFractionDigits` |
| `:string` | `String`, an enum whose variants carry nothing | none |
| `:currency` | `Money` (std/money) | `currencyDisplay` (`symbol`, `narrowSymbol`, `code`, `name`) |
| `:date` | `Date`, `NaiveDateTime`, `DateTime` | `style` (`full`, `long`, `medium` when left out, `short`) |
| `:time` | `Time`, `NaiveDateTime`, `DateTime` | `style` (`short` when left out) |
| `:datetime` | `Date`, `Time`, `NaiveDateTime`, `DateTime` | `dateStyle`, `timeStyle`, or the fields `weekday`, `era`, `year`, `month`, `day`, `hour`, `minute`, `second`, `fractionalSecondDigits`, with `hourCycle` |
| `:nomi:noun` | `Noun` | `case` (a case of the locale's language, `nominative` when left out), `count` (a whole number or an `Int` parameter, 1 when left out) |
| `:nomi:gender` | `Noun` | none |
| `:nomi:list` | `List<String>` | none |
| `:nomi:weekday` | `Date` (std/calendar) | none |

`:currency` writes an amount as `Money.format` does. `:date` and `:time`
write a value at a style, and `:datetime` at its `dateStyle` and
`timeStyle` or by the fields its options name, as a skeleton
(`weekday=long month=long day=numeric` is `MMMMEEEEd`; `hour=numeric` is `j`,
and `hourCycle` makes it `h` or `H`); with neither it writes the date at
`medium` and the time at `short`. A field the value lacks is an error at the
option (`` en: `hour` names a time of day, and `$day` is a `Date`, which has
none ``), and so are styles beside fields. None of these selects: a
selector by one is an error, whose help points to `:nomi:weekday`.

`:nomi:list` writes the list as `String.join_list` joins it in the locale and
selects by its length, as a plural selector of an `Int` does. `:nomi:weekday`
only selects, by the date's day of the week: its keys are `monday` through
`sunday`, and a selector that names one day needs all seven. A placeholder
that writes it is an error. `:nomi:noun` and `:nomi:gender` are below.

`select` is `plural` (the default), `ordinal` or `exact`; `useGrouping` is
`auto`, `always`, `never` or `min2`. A placeholder with no function, `{$name}`,
writes its value with `Localize`, so its type must implement `Localize`
(`Int`, `Float`, `Decimal`, `String` and `Message` do). An enum selected or
written with `:string` reads as its variant's name (`Shipped`), whatever its
`Debug` says. `:offset` and `:unit` are each `` `:offset` is not supported
yet ``.

#### Nouns and agreement

A message often has to agree with a noun: in Polish "Your book has shipped"
is "Twoja książka została wysłana" and "Your laptop has shipped" is "Twój
laptop został wysłany", because the possessive, the auxiliary and the
participle follow the noun's gender. A `noun` declaration names such a
thing as a value of std/message's `Noun`:

```nomi
pub noun book `.input {$count :integer} .match $count one {{book}} * {{books}}`

/// Sent when a parcel leaves the warehouse.
pub message has_shipped(product: Noun) `Your {$product :nomi:noun} has shipped.`
```

The declaration takes no parameters and no `-> type`; its body is its form in
the source locale, MF2 over one implicit `$count: Int`, how many things the
text names. `shop.book` is the noun, a `Noun` a message takes as an argument
and a struct may hold. Its catalog entry, in the same catalog as the file's
messages, gives the `source` it was translated from, its `gender` where the
language's nouns have one, and a form per grammatical case, each MF2 over
`$count`:

```toml
[book]
source = '''.input {$count :integer} .match $count one {{book}} * {{books}}'''
gender = "feminine"
nominative = '''.input {$count :integer} .match $count one {{książka}} few {{książki}} many {{książek}} * {{książki}}'''
genitive = '''.input {$count :integer} .match $count one {{książki}} few {{książek}} many {{książek}} * {{książki}}'''

[has_shipped]
source = '''Your {$product :nomi:noun} has shipped.'''
text = '''
.input {$product :nomi:gender}
.match $product
feminine {{Twoja {$product :nomi:noun} została wysłana.}}
inanimate {{Twój {$product :nomi:noun} został wysłany.}}
* {{Twoja przesyłka została wysłana.}}
'''
```

The genders and cases a language has are CLDR's grammatical features:
Polish has `animate`, `inanimate`,
`personal`, `feminine` and `neuter`, and seven cases; English has neither, so
an English noun has only its `nominative`, the form the declaration gives. A
language CLDR lists no cases for has the `nominative` alone.

`{$product :nomi:noun}` writes the noun's form for `case` and `count` in the
locale of the message's text. `.input {$product :nomi:gender}` selects by its
gender there; a placeholder with no function, `{$product}`, and `Localize`
write its `nominative` for one thing. A noun is formatted only through a
message or `Localize`, never by `Display`. Two nouns are equal when they are
the same declaration, and `Debug` shows `shop.book`.

The set of nouns is closed: every `Noun` is a declaration in a file the
program reaches, so agreement is checked over the whole program, as
coherence is. A message may be given any noun, so in each locale every noun
must have every form any message there asks for, and every selector on
gender needs an arm for every gender any noun there has. A product's own name
read at run time, such as a title from a database, is a `String`; passing one
where a `Noun` is wanted is the type error `` expected Noun, got String ``,
whose hint says a noun is a declaration. A message writes such a name with a
`String` parameter, in a sentence that does not agree with it.

A `noun` must be declared in a source locale whose language has no
grammatical gender: the declaration has no place to give one.

#### What the compiler checks

Every check is an error, at the declaration, in its text, or in the catalog
entry it is about:

1. **Completeness.** Every message has text in every locale `locales`
   lists: in that locale's catalog, or in a listed ancestor's on its CLDR
   fallback chain (`pt-PT` may leave out what `pt` says), or because the
   source locale is that ancestor. A locale in `partial_locales` may leave a
   message out, and the message then shows in the source locale.
2. **No stray entries.** A catalog entry that names no message of its file
   (`` pl: `ghost` is not a message of cart.nomi ``), a catalog file whose
   Nomi file does not exist, and a catalog directory for a locale `[i18n]`
   does not list, or for the source locale, whose text is the declarations'.
3. **Parameters.** Every variable a text reads is a parameter or a variable
   the text declares (`` pl: `$cnt` is not a parameter of `cart_items` ``),
   and the source text uses every parameter.
4. **Types.** Each function takes the type its row above names, and an
   unannotated placeholder's type implements `Localize`.
5. **Plural arms.** A plural selector has an arm for every category the
   locale's rules select for the operand's type, except `other`, which `*`
   covers: for an `Int` English needs `one`, and Polish `one`, `few` and
   `many`. An English-shaped Polish translation is
   `` pl: `cart_items` has no `few` arm; 2, 3 and 4 select `few` in Polish ``.
   A key that is not one of the locale's categories (or a number) is an
   error, and a `Float` is no plural operand: its category depends on the
   digits it shows, which a `Decimal` keeps.
6. **Enum selectors.** A `:string` selector over an enum has an arm for each
   variant and no other key, as `case` does.
7. **Freshness.** An entry's `source` is the declaration's current text,
   compared as MF2 data models, so layout and the order of declarations do
   not count. A stale entry in `locales` is an error:

   ```
   pl: `cart_items` was translated from an older English text
     was: {$count :integer} items
     now: {$count :integer} items in your cart
   help: update the translation, then accept it with the quick fix or `nomi messages accept pl cart_items`
   ```

   In `partial_locales` a stale entry counts as missing: the message shows
   in the source locale, never in a translation of the old meaning.
8. **MF2 validity**, including MF2's mandatory variant whose keys are all
   `*`, kept even where the other arms cover every value, so catalogs stay
   valid MF2 for other tools.
9. **Agreement.** Every noun has a translation in every listed locale, as a
   message does, recording its `source`, with no `text`. Its entry has a
   `gender` exactly when the language's nouns have one, and it is one CLDR
   lists (`` pl: `masculine` is not a gender in Polish ``); every other key
   is a case of the language (`` pl: `genetive` is not a case in Polish, nor
   a key of a noun's entry ``), the `nominative` is there, and each form has
   the plural arms the locale needs. A `case=` names a case of the language
   (`` en: `genitive` is not a case in English ``). Over the whole program,
   every noun has each form some message in the locale asks for
   (`` pl: `laptop` has no `genitive` form, which `sold_out` asks for ``, at
   the noun's entry), and each selector on gender has an arm for every gender
   some noun has there, naming the noun that has it
   (`` pl: `has_shipped` has no `personal` arm; the noun `staff.courier` is
   personal in Polish ``). A selector on gender in a language with none is
   `` en: English nouns have no grammatical gender, so `has_shipped` cannot
   select on `$product`'s ``.

`nomi messages accept <locale> <message>` records a message's current text as
a translation's `source`, once the translation says what it says.

The library modules built on typed literals and messages, for dates and times, random values, locales and formatting, UUIDs, SQL and bit patterns, are documented in the [standard library reference](/reference/).

## 19. Host declarations and Go bindings

### Host And Foreign Declarations

Stdlib types and functions are declared in `.nomi` files using the `host` keyword. This tells the compiler the signature exists but the implementation is provided by the runtime (Go host):

```nomi
/// An integer of any size.
host type Int

/// Returns the absolute value of n.
host fn abs(n: Int) -> Int
```

- `host type Name` — declares a host-provided type with no user-visible fields or body. Host operations live as file/module `host fn` declarations or impl-block items. Derives are sibling `derive Iface for Name` declarations. Manual interface implementations live in sibling `impl Iface for Name { ... }` blocks.
- `host fn name(params) -> ReturnType` — declares a function signature with no body (implementation is host-provided). Also legal as an impl-block item, where the host key is derived as `module.Type.function`.
- Host declarations can have doc comments (`///`) like any other declaration.

#### `host` declarations and embedders

Every std declaration is a bare `host fn` / `host type`, so importing any std module, Go-backed ones such as `std/regex` included, needs no Go toolchain (see "The rule: `host` for the standard library, `go` for user FFI" below). A user's own Go binding is declared in Nomi source with `gopkg` and `go alias.Symbol`; there is no Go-side registration function.

A Go program that embeds Nomi answers the `host fn`s its program declares from a host table passed to `vmhost.Load` (`vmhost.WithHosts`).

- A plain `host type` in such a program is an opaque handle. The table's functions create and read its values, which Nomi code passes around and stores and reads only through those functions. The type itself needs no registration.
- A table answers each function by its declaration's key: its name in the entry file, `module.name` in a sibling file.
- A program's own host functions never answer a standard library call, nor the reverse, even when a file of the program shares a Go-backed std module's name: a project's `regex.nomi` may bind a Go function named `compile` and use it beside `std/regex`'s.

#### Binding Go packages: `gopkg` and `go`

User-facing Go interop binds ordinary Go packages through `gopkg` declarations. A declaration such as `gopkg "example.com/app/ffi" as ffi` introduces a compile-time package handle whose import path is resolved by Go's normal module machinery.

- The path must be a valid Go import path.
- A Go standard library package (`gopkg "strings"`) needs no `go.mod` and no Go package of the project's own: its source is the Go toolchain's, and a script binding only the standard library runs from a directory with no `go.mod` at all. A package internal to the standard library (`internal/abi`) is a check error, since no other module may import it.
- Any other path must be provided by the nearest `go.mod` above the declaring file: a package of the project's own module, or a package of a module that `go.mod` requires or replaces.
- Any other path is a check error at the path, such as `gopkg "callback:= f(s": not a valid Go import path: invalid char ':'`, or one naming the project's module for a path outside all of those.
- A file held in memory rather than on disk (a sibling an embedder passes with the source it loads, such as a tour example's tab) has no `go.mod` above it. Its bindings are answered by the host table its program is loaded with, and one the table does not answer is a load error naming it.
- A `gopkg` is a top-level declaration, as the bindings that use it are. One inside a body is the error `` a `gopkg` declaration belongs at the top level of a file, beside the `go` bindings that use it; it cannot appear inside a body ``.

A Go type binding must be opaque. It may stay private as a raw implementation handle (`opaque type RawConn go ffi.Conn`) behind a Nomi facade, or be public as an opaque foreign type (`pub opaque type Regex go ffi.Regex`) when the module deliberately commits to that Go-backed representation. Public opaque foreign types can be named and passed across the module boundary but cannot be constructed, unwrapped or inspected structurally.

A Go function binding maps an exported Go function into a local Nomi function name: `fn open_raw(path: String) -> Result<RawConn, String> go ffi.OpenRaw`. The alias in `go alias.Symbol` must be one a `gopkg` declaration of the same file introduces; any other is a check error at the alias.

#### How Nomi types project to Go

Go binding signatures project Nomi types to Go types:

| Nomi | Go |
|---|---|
| `String` | `string` |
| `Bool` | `bool` |
| `Int` | `int64`; also `int`, the sized signed widths, the unsigned widths other than `uint8`, and `*big.Int` |
| `Byte` | `uint8` |
| `Float` | `float64`; also `float32` |
| `Bytes` | `[]byte` |
| std/io's `Reader` | `io.Reader` or `io.ReadCloser` |
| std/io's `Writer` | `io.Writer` or `io.WriteCloser` |
| `Duration` | `time.Duration` |
| `Instant` | `time.Time` |
| `List<T>` | `[]T` |
| `Map<K, V>` | `map[K]V` |
| `Maybe<T>` | `*T` (except `*big.Int`, which is `Int`) |
| a declared Nomi struct | a Go struct with the matching exported fields |
| `Dynamic` | a Go empty interface (`any`, `interface{}`, or a named type over one), or `rt.Dynamic` |
| a bound opaque Go type | its Go pointer type |
| a callback `(A, ...) -> R` | `func(A, ...) R` |

The rules behind the rows:

- **Int.** An Int is exact at any size, so every narrowing to a fixed-width Go integer is range-checked rather than truncated. An Int past the width traps at the call, naming the Go function and its parameter. A Go `uint64` past 2^63 - 1 is an exact Int, and `*big.Int` holds any Int.
- **Byte.** `Byte` is its own Nomi type, so an `Int` does not fill a `uint8` parameter and a `Byte` does not fill an `int64` one.
- **Float.** A `float32` slot is range-checked. `NaN` and `±Inf` cross unchanged, and `NaN` stays reflexive under Nomi's equality, so it remains usable as a map key.
- **Streams.** A Go stream a function returns becomes a `Reader` or `Writer` over it; a `Writer` hands it each write as it is made. Either is closed through the Go value's `Close` when it has one. A stream passed to Go is read or written through the handle's own buffer and lock, so Go reads what the program would read next and writes in order with it. The Go type must be the interface itself: a function that answers a concrete type such as `*gzip.Reader` is bound through a Go function that answers `io.Reader`, and a type that is both, such as `io.ReadWriter` or `net.Conn`, has no projection.
- **Instant.** An `Instant` is nanoseconds since the Unix epoch, so a `time.Time` outside that window traps at the call rather than wrapping. An `Instant` returns to Go as UTC. The projection carries no zone and no monotonic reading, so two round-tripped times are `Equal`, not `==`.
- **Map.** The projected key must be a valid Go map key. A Nomi `Map` iterates in a defined order and a Go map has none, so a Go map projects with its keys in ascending order: strings and numbers in their natural order, `false` before `true`, a struct by its exported fields in declaration order. A Go key type with no such order, such as a pointer or an interface, is refused at the binding. Two keys that would collapse into one on either side fail the conversion rather than drop an entry.
- **Structs.** Field names are snake_case by default, overridable with a `nomi:"..."` tag. The Nomi type identity always comes from the declaration at that position (the `host fn`'s declared return type, or the declared parameter type of the Nomi function being called), never from the Go type: `Point` and `Vec` are one Go shape, and a struct with no identity misses every impl keyed on it. So the two names need not agree: a Go `func(Row) bool` binds a Nomi `(RawRow) -> Bool`, and only the fields are compared, at every depth.

  The Go struct may be the bound package's, or one of another package it imports that the project's `go.mod` provides, named directly (`model.User`) or through an alias the bound package declares (`type Cell = core.Cell`). A struct of a Go standard library package crosses only from a bound standard library package.
- **Dynamic.** A Go empty interface holds the value the `Dynamic` wraps. A `Dynamic` from `Json.to_dynamic` holds the shapes `encoding/json` decodes into: `map[string]any`, `[]any`, `string`, `float64` or `int64`, `bool`, `nil`. `rt.Dynamic` from `github.com/nomi-language/nomi/rt` is the `Dynamic` itself. Nothing else takes a `Dynamic`: a Go `int64` slot does not; declare the type the Go value has.
- **Aliases.** A Go type alias (`type ID = core.ID`, `type Check = func(string) bool`) is its target and projects as the target does.
- **Enums.** A user-declared `enum` has no Go projection. The only enums that cross are `Result`, `Maybe` and `Bool`, as a trailing Go `error`, `*T` and `bool`. They are matched on the stdlib type's own identity: a same-named type from another module is a different type and is rejected rather than projected as the stdlib one.
- **Results.** The return position is driven by the Go signature. Counting the non-`error` results as `N`, `N == 0` projects to `Unit`, `N == 1` to that value, and `N >= 2` to the tuple `#(A, B, ...)`. An optional trailing `error` wraps whatever that produced in `Result<_, String>`: `error` alone is `Result<Unit, String>`, `#(T, error)` is `Result<T, String>`, and `#(A, B, error)` is `Result<#(A, B), String>`. `N` is uncapped, so a Go function that returns several values needs no carrier struct.
- **Tuples** project one way only. A tuple in parameter position is rejected because Go has no tuple type to bind it to; a plain Go struct against a Nomi struct of the same shape carries several values in both directions.

Bindings are checked against Go source before the program loads: the project's own packages, packages reached through a local `replace` or a required module in the Go module cache, the packages a bound package's signatures and struct fields name, and bound standard library packages (read from the toolchain's GOROOT with this platform's build constraints).

The check finds missing bound names, generic Go functions (a binding needs one concrete signature, so bind a non-generic Go function that calls the generic one) and signature mismatches. An unsupported projected shape fails before program load with a diagnostic that points back to the binding declaration.

A distinct type, opaque or not, crosses as its inner type does, at every depth: `type Id Int` crosses as `int64` (or any Go integer width an `Int` takes), `type Ids List<Int>` as `[]int64`, a distinct over a struct as a Go struct with that struct's fields, and `type Outer Inner` over `type Inner Int` as `int64`. That holds in a parameter, a result, a `List`, `Maybe`, `Map` or `Result`, a tuple, a struct field, and a callback's own parameters and result. The value Go returns is wrapped in the declared distinct again.

So `Duration` and `Instant` (both `opaque type ... Int` in the stdlib) have a second legal Go spelling beside `time.Duration` and `time.Time`: an `int64` slot carries either one. A marker (`type Expired`, no inner type) holds no value and has no Go projection.

The projection is checked in the forward direction only. For each declared Nomi type, the check computes the Go type it projects to and compares that with the Go type actually bound, read from the bound Go declaration's signature:

- a scalar by its row of the table above;
- `Dynamic` against a Go empty interface or `rt.Dynamic`;
- a `List`, `Maybe`, `Map`, `Result`, tuple or callback by its structure;
- an opaque binding by the Go type it binds;
- a struct of the binding's file field by field;
- a distinct type declared in the binding's file, and std's `Duration` and `Instant`, through its inner type.

The check does not read the declarations of another file. A name declared there fills a Go struct slot on trust, its fields held to the Go struct's when the binding is built, and fills no other slot, so a binding that passes a distinct of another file declares it in that file.

The inverse direction is not checked: a Go type does not determine the Nomi type it must be (`int64` is `Int` and equally every distinct over `Int`; a Go struct is any Nomi struct with matching fields), so an inverse check would reject declarations that work.

Disagreements the forward rule proves are rejected at load, naming both sides and what the declaration projects to: a declared `String` against a Go `int64`, a `Dynamic` against a Go `int64`, or a `type Name String` against a Go `int64`, in a parameter, a return, a tuple element, a `Result` payload, a struct field, or a callback's own argument or return.

**The rule: `host` for the standard library, `go` for user FFI.** Every
declaration in `std/` whose implementation is Go writes `host fn` or
`host type`, whatever Go package that implementation lives in. `fn f(x: T) -> U
go pkg.Sym` is the spelling a USER writes to bind their own Go code, alongside
`gopkg "import/path"`.

`host` means the implementation is outside Nomi and the standard library owns it; where the Go code sits, and why std does not use the `go` spelling, is in [`implementation-notes.md`](implementation-notes.md#why-std-uses-host-rather-than-go).

Each stdlib file is an ordinary file reached with a `std/` import path: `import std/io` binds the `io` file API object, `import std/calendar.{self, Date}` binds the file and a type, and `import std/io.print` binds one function bare. Owner functions on a prelude type (`String.length`, `Map.get`) need no import.

Building and running a program with Go bindings is in the [tooling reference](/tooling/go-bindings/).
