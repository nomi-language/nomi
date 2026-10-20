---
title: "Locales & Formatting"
description: "Write numbers, prices, percentages and lists the way a reader's language writes them, pick that language from what the reader asked for, and read numbers they type."
---

People write the same number in different ways. An American writes
`1,299.50`, a German writes `1.299,50`, and a French reader writes
`1 299,50`. Lists and plurals differ too. A **locale** names one of these
ways of writing: a language, and sometimes a country or region, such as
English as written in Britain.

The standard library has what you need to write text for a reader's locale:

- [`std/locale`](/reference/locale/) has the `Locale` type.
- [`std/plural`](/reference/plural/) tells you which plural form a number
  needs.
- [`std/localize`](/reference/localize/) has the `Localize` interface and the
  error you get when a typed-in number can't be read.
- `Int`, `Float`, `Decimal` and `String` have functions that format numbers,
  read numbers back, and join lists.

The rules for every locale come from
[CLDR](https://cldr.unicode.org/), a shared collection of locale data kept by
the Unicode project. Nomi never guesses the locale. Every function whose
result depends on one takes the locale as an argument.

The examples in this chapter come from a shop's order page: how many items
are in the cart, what they cost, and who else is looking at an item.

## `Locale`

A [`Locale`](/reference/locale/) is written as a short code called a
language tag. `en` is English, `pt-BR` is Portuguese as written in Brazil, and
`en-GB` is English as written in Britain. The language comes first, then the
region.

When you know the locale while writing the program, write it as a literal
with backticks, `` Locale`pt-BR` ``. When it comes from outside, such as a
web address or a setting, use `Locale.parse`. The `LANG` environment
variable on Linux and macOS uses a different spelling, such as
`pl_PL.UTF-8`. `Locale.from_posix` reads that spelling.

```nomi-run
import std/locale.Locale

fn main() {
    brazil = Locale`pt-BR`

    dbg brazil
    dbg "${brazil}"
    dbg Locale.parse("EN-gb")
    dbg Locale.parse("pt_BR")
    dbg Locale.from_posix("pl_PL.UTF-8")
    dbg Locale.fallbacks(Locale`es-MX`)
    Unit
}

```
<!-- expect
dbg line 6: brazil = Locale`pt-BR`
dbg line 7: "${brazil}" = "pt-BR"
dbg line 8: Locale.parse("EN-gb") = Ok(Locale`en-GB`)
dbg line 9: Locale.parse("pt_BR") = Err(#Underscore{suggestion: "pt-BR"})
dbg line 10: Locale.from_posix("pl_PL.UTF-8") = Ok(Locale`pl-PL`)
dbg line 11: Locale.fallbacks(Locale`es-MX`) = [Locale`es-MX`, Locale`es-419`, Locale`es`]
-->

`Locale.parse` fixes the capital letters, so `EN-gb` becomes `en-GB`.
Putting a locale in a string gives its code. `pt_BR`, with an underscore, is
the `LANG` spelling, so `Locale.parse` turns it down and suggests `pt-BR`.
`Locale.from_posix` accepts it and ignores the `.UTF-8` at the end.

When Nomi has no rules for a locale, it uses the nearest one that it has.
`Locale.fallbacks` shows the order it tries. Mexican Spanish (`es-MX`) falls
back to Latin American Spanish (`es-419`), then to Spanish (`es`).

The compiler checks a backtick literal, as
[Typed Literals](/typed-literals/#backtick-literals-are-checked-at-compile-time)
explains, so a misspelled code is caught before the program runs.
``Locale`pt_BR` `` gives this error:

```text
typed literal Locale`pt_BR` is invalid: a locale tag separates subtags with `-`, not `_`: write `pt-BR` (Locale.from_posix reads a POSIX value)
```

The check is only about spelling. Whether the program has the data for a
locale is a separate question, answered in the
[last section](#which-locales-a-program-carries).

### Picking the reader's locale

A browser tells each website which languages its reader prefers, best first.
The shop has pages in only a few languages. `Locale.negotiate` picks the one
that suits the reader best, or a default when none comes close:

```nomi-run
import std/locale.Locale

once shop = [Locale`en`, Locale`de`, Locale`pl`, Locale`pt`]

fn page_locale(wanted: List<Locale>) -> Locale {
    Locale.negotiate(wanted, shop, Locale`en`)
}

fn main() {
    dbg page_locale([Locale`pt-BR`, Locale`en-US`])
    dbg page_locale([Locale`de-AT`])
    dbg page_locale([Locale`ja`, Locale`pl`])
    dbg page_locale([Locale`ja`])
    Unit
}

```
<!-- expect
dbg line 10: page_locale([Locale`pt-BR`, Locale`en-US`]) = Locale`pt`
dbg line 11: page_locale([Locale`de-AT`]) = Locale`de`
dbg line 12: page_locale([Locale`ja`, Locale`pl`]) = Locale`pl`
dbg line 13: page_locale([Locale`ja`]) = Locale`en`
-->

A reader from Brazil gets Portuguese, and a reader from Austria gets German.
The third reader wants Japanese first. The shop has no Japanese, so they get
their second choice, Polish. The last reader wants only Japanese and gets the
default, English.

## Where the locale lives

A program usually keeps the reader's locale in an
[app field](/capabilities-and-context/). You can call the field anything;
`locale` is the usual name. `boot` sets a default. Code that handles one
request replaces it with a `with` line, which lasts until the request is
done. The functions that format text don't read the field themselves, so
pass it to them:

```nomi-run
import {
    std/io
    std/locale.Locale
}

struct App {
    locale: Locale
}

struct Request {
    path: String
    accept: List<Locale>
}

once shop = [Locale`en`, Locale`de`, Locale`pl`]

fn boot() -> App {
    #App{locale: Locale`en`}
}

fn main() {
    [
        #Request{path: "/cart", accept: [Locale`de-AT`, Locale`en`]},
        #Request{path: "/cart", accept: [Locale`ja`]},
    ]
    |> Iter.each(handle)
}

fn handle(request: Request) {
    reader = Locale.negotiate(request.accept, shop, App.locale)
    with App.locale = reader

    total = cart_total(1299.50d)
    io.print("${request.path} in ${App.locale}: ${total}")
}

fn cart_total(total: Decimal) -> String {
    Decimal.format(total, App.locale)
}

```
<!-- expect
/cart in de: 1.299,50
/cart in en: 1,299.50
-->

`accept` stands in for the list of languages a browser sends. In a real
program, `boot` would take the default from the `LANG` environment variable
with `Locale.from_posix`. A library can't see your app fields, so a library
function that writes text for people should take a `Locale` argument.

## Plural forms

English has two forms of a noun for counting: "1 item" and "2 items". Other
languages have more. Polish has three for whole numbers: "1 produkt",
"2 produkty" and "5 produktów". The form doesn't just grow with the number,
either: 22 uses the same form as 2, "22 produkty".

CLDR gives each form a name, such as `one`, `few`, `many` or `other`.
`PluralCategory.cardinal` tells you which form a number needs in a locale:

```nomi-run
import {
    std/io
    std/locale.Locale
    std/plural.PluralCategory
}

fn main() {
    [1, 2, 5, 22]
    |> Iter.each(fn n -> {
        en = PluralCategory.cardinal(n, Locale`en`)
        pl = PluralCategory.cardinal(n, Locale`pl`)
        io.print("${n} in the cart: en ${en}, pl ${pl}")
    })

    [1, 2, 3, 4, 11, 12, 21, 22]
    |> Iter.each(fn n -> {
        category = PluralCategory.ordinal(n, Locale`en`)
        io.print("ordinal ${n}: ${category}")
    })
}

```
<!-- expect
1 in the cart: en one, pl one
2 in the cart: en other, pl few
5 in the cart: en other, pl many
22 in the cart: en other, pl few
ordinal 1: one
ordinal 2: two
ordinal 3: few
ordinal 4: other
ordinal 11: other
ordinal 12: other
ordinal 21: one
ordinal 22: two
-->

`PluralCategory.ordinal` does the same for positions: 1st, 2nd, 3rd, 4th.
English has a twist here as well: 11th and 12th, then 21st and 22nd.

These names tell you which form to use, not the words themselves. Choosing
the words is the job of messages, which a later section covers.

Count with an `Int` or a `Decimal`. A `Decimal` keeps the digits you wrote,
and they change the form: English says "1 item" but "1.0 items", so `1.0d` is
`other`. A `Float` doesn't keep track of its digits, so it can't be used as
a count. Turn it into a `Decimal` first.

## Numbers

`Int.format`, `Float.format` and `Decimal.format` write a number the way a
reader of a locale expects. `format_percent` writes a fraction as a
percentage, so `0.15` becomes `15%`. Use `Decimal` for prices, so the cents
stay exact. Showing the currency with a price comes in a later release; these
examples print the amount on its own.

```nomi-run
import {
    std/io
    std/locale.Locale
}

fn main() {
    sold = 1234567
    price = 1299.50d
    discount = 0.15d

    [
        Locale`en`,
        Locale`de`,
        Locale`fr`,
        Locale`hi`,
        Locale`ar-EG`,
        Locale`ar-EG-u-nu-latn`,
    ]
    |> Iter.each(fn locale -> {
        count = Int.format(sold, locale)
        amount = Decimal.format(price, locale)
        off = Decimal.format_percent(discount, locale)
        io.print("${locale}: ${count} sold, ${amount}, ${off} off")
    })
}

```
<!-- expect
en: 1,234,567 sold, 1,299.50, 15% off
de: 1.234.567 sold, 1.299,50, 15 % off
fr: 1 234 567 sold, 1 299,50, 15 % off
hi: 12,34,567 sold, 1,299.50, 15% off
ar-EG: ١٬٢٣٤٬٥٦٧ sold, ١٬٢٩٩٫٥٠, ١٥٪؜ off
ar-EG-u-nu-latn: 1,234,567 sold, 1,299.50, 15‎%‎ off
-->

German swaps the comma and the dot. French separates thousands with a thin
space that never breaks across lines. Hindi groups digits in twos after the
first three, so a million is `12,34,567`. Egyptian Arabic uses Arabic digits.
Adding `-u-nu-latn` to a locale keeps its punctuation but uses the digits
0 to 9.

Putting a number in a string, as in `"${sold}"`, always gives `1234567`.
That text often ends up in web addresses, headers or CSV files, which a
program reads, so it must not change from reader to reader.

Each format function takes options as named arguments:

- `Int.format`: `grouping` turns the thousands separators on or off, and
  `min_digits` pads with zeros.
- `Float.format`: `min_fraction` and `max_fraction` set how many digits come
  after the decimal point, and `grouping` works as for `Int`.
- `Float.format_percent`: `max_fraction`.

A `Float` with too many digits is rounded; a tie rounds to the even digit. A
`Decimal` is never rounded, so every digit it has is shown.

```nomi-run
import std/locale.Locale

fn main() {
    rating = 4.8125

    dbg Float.format(rating, Locale`de`, max_fraction: 1)
    dbg Float.format(4.5, Locale`de`, min_fraction: 2)
    dbg Float.format_percent(0.256, Locale`en`)
    dbg Int.format(1234567, Locale`en`, grouping: False)
    dbg Int.format(7, Locale`en`, min_digits: 2)
    dbg Int.format(1234, Locale`pl`)
    Unit
}

```
<!-- expect
dbg line 6: Float.format(rating, Locale`de`, max_fraction: 1) = "4,8"
dbg line 7: Float.format(4.5, Locale`de`, min_fraction: 2) = "4,50"
dbg line 8: Float.format_percent(0.256, Locale`en`) = "26%"
dbg line 9: Int.format(1234567, Locale`en`, grouping: False) = "1234567"
dbg line 10: Int.format(7, Locale`en`, min_digits: 2) = "07"
dbg line 11: Int.format(1234, Locale`pl`) = "1234"
-->

Polish leaves four-digit numbers alone, so `1234` has no separator, but
`12345` is written `12 345`.

## Reading numbers people type

When a reader types a quantity or a price, read it with `parse_in` and the
same locale you used to show numbers to them. The locale matters: `1.200`
means twelve hundred in German but one point two in English.

```nomi-run
import {
    std/io
    std/locale.Locale
}

fn main() {
    dbg Int.parse_in("1.200", Locale`de`)
    dbg Int.parse_in("1200", Locale`de`)
    dbg Decimal.parse_in("49,90", Locale`pl`)
    dbg Int.parse_in("1,200", Locale`de`)
    dbg Int.parse_in(" 3 ", Locale`en`)
    dbg Int.parse_in(" 3 ", Locale`en`, lenient: True)

    case Int.parse_in("2.5", Locale`en`) {
        Ok(n) -> io.print("quantity ${n}")
        Err(e) -> io.print("not a quantity: ${e}")
    }
}

```
<!-- expect
dbg line 7: Int.parse_in("1.200", Locale`de`) = Ok(1200)
dbg line 8: Int.parse_in("1200", Locale`de`) = Ok(1200)
dbg line 9: Decimal.parse_in("49,90", Locale`pl`) = Ok(49.90d)
dbg line 10: Int.parse_in("1,200", Locale`de`) = Err(#Unexpected{at: 1, text: ","})
dbg line 11: Int.parse_in(" 3 ", Locale`en`) = Err(#Unexpected{at: 0, text: " "})
dbg line 12: Int.parse_in(" 3 ", Locale`en`, lenient: True) = Ok(3)
not a quantity: unexpected `.` at 1
-->

By default `parse_in` is strict, but it still accepts a few things people
type without thinking:

- a number without its thousands separators;
- an ordinary space where the locale uses a special one;
- the digits 0 to 9 in a locale that writes other digits.

Anything else gives a
[`NumberParseError`](/reference/localize/#enum-numberparseerror), which says
what went wrong and where. `at` counts characters from the start of the text.

`lenient: True` accepts more: separators in any position, spaces around the
number, a leading `+`, and a percent sign on either side.
`Decimal.parse_in` keeps the digits the reader typed, so `49,90` becomes
`49.90d`. `Decimal.parse_percent_in` reads `15 %` as `0.15d`.

## Lists

The page shows who else is looking at an item. `String.join_list` joins the
names the way the reader's language joins them:

```nomi-run
import {
    std/io
    std/locale.Locale
}

fn main() {
    watching = ["Anna", "Ben", "Chloé"]

    [Locale`en`, Locale`en-GB`, Locale`pl`, Locale`ja`]
    |> Iter.each(fn locale -> {
        io.print("${locale}: ${String.join_list(watching, locale)}")
    })

    dbg String.join_list(["Anna", "Ben"], Locale`en`)
    dbg String.join_list(["S", "M", "L"], Locale`en`, style: .Or)
    dbg String.join_list(["S", "M", "L"], Locale`pl`, style: .Or)
    dbg String.join_list(watching, Locale`en`, width: .Short)
    dbg String.join_list(["2 kg", "300 g"], Locale`en`, style: .Unit)
    Unit
}

```
<!-- expect
en: Anna, Ben, and Chloé
en-GB: Anna, Ben and Chloé
pl: Anna, Ben i Chloé
ja: Anna、Ben、Chloé
dbg line 14: String.join_list(["Anna", "Ben"], Locale`en`) = "Anna and Ben"
dbg line 15: String.join_list(["S", "M", "L"], Locale`en`, style: .Or) = "S, M, or L"
dbg line 16: String.join_list(["S", "M", "L"], Locale`pl`, style: .Or) = "S, M lub L"
dbg line 17: String.join_list(watching, Locale`en`, width: .Short) = "Anna, Ben, & Chloé"
dbg line 18: String.join_list(["2 kg", "300 g"], Locale`en`, style: .Unit) = "2 kg, 300 g"
-->

American English puts a comma before "and" and British English doesn't.
Polish uses "i" for "and" and "lub" for "or".

The `style` argument
([`ListStyle`](/reference/strings/#enum-liststyle)) says what the list means:

- `And`, the default: all of the items.
- `Or`: one of the items.
- `Unit`: the parts of one amount, such as a weight.

The `width` argument ([`ListWidth`](/reference/strings/#enum-listwidth))
chooses `Wide` (the default), `Short` or `Narrow`. To join numbers, format
each number first, then join the strings.

## `Localize`

A type can describe itself in two ways. [`Display`](/reference/display/)
gives text that is the same for everyone, used by `"${...}"` and in logs.
[`Localize`](/reference/localize/#interface-localize) gives text for a
reader in a given locale. Its one function is `localize(value, locale)`.
`Int`, `Float` and `Decimal` implement it with their `format` function, and
a `String` gives itself back. Give your own type both when it is shown to
programs and to people:

```nomi-run
import {
    std/io
    std/locale.Locale
    std/localize.Localize
}

struct Weight {
    grams: Int
}

impl Display for Weight {
    fn to_string(w: Weight) -> String {
        "${w.grams}g"
    }
}

impl Localize for Weight {
    fn localize(w: Weight, locale: Locale) -> String {
        kilograms = Int.to_float(w.grams) / 1000.0
        "${Float.format(kilograms, locale, max_fraction: 2)} kg"
    }
}

fn main() {
    parcel = #Weight{grams: 1250}

    io.print("order-1042,${parcel}")
    io.print("en: ships at ${Localize.localize(parcel, Locale`en`)}")
    io.print("de: ships at ${Localize.localize(parcel, Locale`de`)}")
}

```
<!-- expect
order-1042,1250g
en: ships at 1.25 kg
de: ships at 1,25 kg
-->

The first line is a CSV row for another program, so it uses `Display`. The
other two are for people, so they use `Localize` with each reader's locale.

## Which locales a program carries

List the locales your program supports in `nomi.toml`:

```toml
# nomi.toml
[i18n]
locales = ["en", "de", "pl"]
```

The program then carries the CLDR data for those locales only.
`Locale.available()` returns them, in the order you wrote them. A program
without an `[i18n]` section carries every locale CLDR has. That includes a
single script outside any project, and the examples on this page:

```nomi-run
import std/locale.Locale

fn main() {
    dbg Iter.contains?(Locale.available(), Locale`pl`)
    dbg Iter.count(Locale.available())
    Unit
}

```
<!-- expect
dbg line 4: Iter.contains?(Locale.available(), Locale`pl`) = True
dbg line 5: Iter.count(Locale.available()) = 765
-->

Using a locale you didn't list isn't an error. Nomi follows its fallbacks to
the nearest listed locale. If none matches, it uses CLDR's basic rules, which
look like English: `1,234,567`. For example, with `de` and `pl` listed,
`de-CH` (Swiss German) is formatted as German, and `fr` gets the basic rules.

The data is small. Each locale adds a few hundred bytes to a built program,
and `nomi build` keeps only the parts the program uses.

The next chapter, [FFI & Dynamic](/ffi-and-dynamic/), shows how Nomi calls
Go code, and how to handle a value whose shape you don't know yet with
[`Dynamic`](/reference/dynamic/).
