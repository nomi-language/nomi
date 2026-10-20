---
title: "Locales & Formatting"
description: "Write numbers, prices, percentages and lists the way a reader's language writes them, pick that language from what the reader asked for, and read numbers they type."
---

A shop's order page shows the same facts to every customer: how many items
are in the cart, what they cost, and who else is watching an item. How those
facts are written depends on the reader. An English reader sees
`1,299.50`, a German one `1.299,50`, and a Polish reader counts "2 produkty"
but "5 produktów".

Nomi keeps this in a few standard library modules:

- [`std/locale`](/reference/locale/) has `Locale`, which names the reader's
  language, script and region.
- [`std/plural`](/reference/plural/) has CLDR's plural rules.
- [`std/localize`](/reference/localize/) has the `Localize` interface and the
  error that number parsing reports.
- `Int`, `Float`, `Decimal` and `String` have the functions that format and
  parse numbers and join lists for a locale.

All of the data comes from one pinned release of
[CLDR](https://cldr.unicode.org/), the Unicode project's collection of
locale data. Nothing reads a locale behind your back. Every function whose
output depends on one takes it as an argument.

## `Locale`

A [`Locale`](/reference/locale/) holds a BCP 47 language tag such as `pt-BR`.
Write a fixed one as a backtick typed literal. Text from somewhere else, such
as a query parameter, goes through `Locale.parse`, and a POSIX value such as
the `LANG` environment variable goes through `Locale.from_posix`:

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

Parsing puts the tag in its canonical spelling, so `EN-gb` and `en-GB` are
the same locale. Interpolating a locale gives the tag. `pt_BR` is how POSIX
writes it, and `Locale.parse` refuses it with an error that suggests the tag.
`Locale.from_posix` reads that spelling and drops the `.UTF-8` codeset.

`Locale.fallbacks` is the chain that locale data is looked up along, nearest
first. Mexican Spanish falls back to Latin American Spanish (`es-419`) before
plain Spanish.

A backtick literal is checked when the program is checked, as the
[Typed Literals](/typed-literals/#backtick-literals-are-checked-at-compile-time)
chapter explains. ``Locale`pt_BR` `` does not compile:

```text
typed literal Locale`pt_BR` is invalid: a locale tag separates subtags with `-`, not `_`: write `pt-BR` (Locale.from_posix reads a POSIX value)
```

The check is about the tag's spelling. It does not ask whether the program
carries data for the locale; the [last section](#which-locales-a-program-carries)
covers that.

### Picking the reader's locale

A browser sends the languages its reader prefers, best first. The shop has
pages in a few languages. `Locale.negotiate` picks the shop locale that
serves the reader best, or the default when none is close enough:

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

A Brazilian reader gets the shop's Portuguese and an Austrian one its German.
The third reader prefers Japanese, which the shop lacks, so their second
choice wins. The matching is CLDR's, so it knows which languages are close
to each other.

## Where the locale lives

An application keeps the current locale in an
[app field](/capabilities-and-context/). Any name works; `locale` is the
convention. `boot` sets the default, and a request handler replaces it with
a `with` line for the rest of the request. Formatting functions still take
the locale as an argument, so the code that formats reads `App.locale` and
passes it on:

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

`accept` stands for the languages a browser sends in its `Accept-Language`
header. A real `boot` would read the default from the environment, for example
`Map.get(startup.env, "LANG")` through `Locale.from_posix`. A library cannot
read your app fields, so a library function that formats text takes a
`Locale` parameter.

## Plural categories

"1 item" and "2 items" use different forms of the noun. English has two
forms. Polish has three for whole numbers: "1 produkt", "2 produkty",
"5 produktów", and "22 produkty" again. CLDR names these forms with plural
categories, and `PluralCategory.cardinal` gives the category a count selects
in a locale:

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

`PluralCategory.ordinal` is the category of a position. English writes 1st,
2nd, 3rd and 4th, but 11th and 12th, and then 21st and 22nd again.

Turning a category into the right word is what messages do, and they come
in a later section. This section shows the categories themselves.

A count is an `Int` or a `Decimal`. A Decimal's visible digits count, so
`1.0d` is `Other` in English ("1.0 items"). A `Float` is not a count, because
its category depends on how many digits are shown; round it to a `Decimal`
first.

## Numbers

`Int.format`, `Float.format` and `Decimal.format` write a number as a reader
of a locale writes it, and `format_percent` writes a fraction as a
percentage. A price is a `Decimal`, so it keeps its cents. Formatting money
with its currency comes later; the examples here print the amount alone.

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

Each locale has its own separators and its own spaces: French groups with a
narrow no-break space, and German puts a no-break space before `%`. Hindi
groups by lakhs, so a million is `12,34,567`. Egyptian Arabic writes
Arabic-Indic digits. The `-u-nu-latn` extension on the tag asks for Latin
digits in the same locale.

`Display` does none of this. `"${sold}"` is `1234567` in every locale,
because interpolated text goes into URLs, headers and CSV files, where it
must not change with the reader.

The options are named arguments. `Int.format` takes `grouping` and
`min_digits`, `Float.format` takes `min_fraction`, `max_fraction` and
`grouping`, and `Float.format_percent` takes `max_fraction`. A `Float` is
rounded half to even; a `Decimal` keeps every digit it has.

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

Polish groups only from five digits, so `1234` stays as it is and `12345`
is `12 345`.

## Parsing input

A quantity or a price the reader types comes back through `parse_in`, which
reads the text the matching formatter writes. It never guesses the locale:
`1.200` is twelve hundred in German and one point two in English.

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

Parsing is strict by default. It allows a few things a reader does without
thinking: leaving out the group separators, typing an ordinary space where
the locale writes a special one, and typing ASCII digits in a locale that
writes others. Anything else is a
[`NumberParseError`](/reference/localize/#enum-numberparseerror) that says
where the text went wrong: `Unexpected`, `Grouping` for a separator where the
locale puts none, `Empty`, or `OutOfRange`. `at` counts characters from the
start of the text.

`lenient: True` also accepts separators anywhere, space around the number, a
leading `+`, and a percent sign on either side. `Decimal.parse_in` keeps the
digits the reader typed, so `49,90` is `49.90d`, and
`Decimal.parse_percent_in` reads `15 %` as `0.15d`.

## Lists

The page lists the people watching an item. `String.join_list` joins items
as a reader of the locale lists them:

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

American English puts a comma before "and", British English does not, and
Polish writes "i". The `style` is
[`ListStyle`](/reference/strings/#enum-liststyle): `And` (the default) means
all of the items, `Or` one of them, and `Unit` the parts of one measure. The
`width` is [`ListWidth`](/reference/strings/#enum-listwidth): `Wide` (the
default), `Short` or `Narrow`. To join numbers, format each one first, then
join the strings.

## `Localize`

[`Localize`](/reference/localize/#interface-localize) is how a type reads in
a locale, as `Display` is how it reads in a log line. Its one function is
`localize(value, locale)`. `Int`, `Float` and `Decimal` implement it with
their `format`, and `String` returns itself. A type of your own implements
both when it has both kinds of reader:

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

Keep the two apart. Interpolation uses `Display`, which is the same for
every reader, so it is safe in URLs, headers and CSV rows. Text a person
reads goes through `Localize` or a `format` function with the reader's
locale.

## Which locales a program carries

A program carries the CLDR data of the locales its `nomi.toml` lists under
`[i18n]`:

```toml
# nomi.toml
[i18n]
locales = ["en", "de", "pl"]
```

`Locale.available()` lists them, in that order. A program with no `[i18n]`
table, such as a script outside any project or the examples on this page,
carries every locale CLDR has data for:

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

A locale the program does not list is not an error. It is looked up along
its fallback chain among the listed locales, then in CLDR's root data. With
`de` and `pl` listed, `de-CH` formats as `de`, and `fr` formats as root,
which writes `1,234,567`. Each listed locale adds a few hundred bytes,
compressed, to a built program, and `nomi build` keeps only the parts of the
data the program uses.

The next chapter, [FFI & Dynamic](/ffi-and-dynamic/), shows how Nomi calls
Go code, and how to handle a value whose shape you don't know yet with
[`Dynamic`](/reference/dynamic/).
