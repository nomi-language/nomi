---
title: "Locales & Formatting"
description: "Write numbers, prices, dates, percentages and lists the way a reader's language writes them, sort names as it orders them, pick that language from what the reader asked for, read numbers they type, and translate a program's text with messages."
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
- [`std/collation`](/reference/collation/) has `Collator`, which sorts
  strings the way a language orders them.
- [`std/money`](/reference/money/) has `Money`, an amount in a
  [`Currency`](/reference/currency/), which formats as a price.
- The dates and times of [`std/calendar`](/reference/calendar/) format for a
  locale, and so does a [`Duration`](/reference/duration/).
- [`std/message`](/reference/message/) has `Message`, the text a `message`
  declaration makes, which is translated into each locale.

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

These names tell you which form to use, not the words themselves.
[Messages](#messages) choose the words.

Count with an `Int` or a `Decimal`. A `Decimal` keeps the digits you wrote,
and they change the form: English says "1 item" but "1.0 items", so `1.0d` is
`other`. A `Float` doesn't keep track of its digits, so it can't be used as
a count. Turn it into a `Decimal` first.

## Numbers

`Int.format`, `Float.format` and `Decimal.format` write a number the way a
reader of a locale expects. `format_percent` writes a fraction as a
percentage, so `0.15` becomes `15%`. Use `Decimal` for prices, so the cents
stay exact. These examples print the amount on its own;
[Money](#money) shows it with its currency.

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

## Money

A price is an amount and a currency. [`std/money`](/reference/money/) has
`Money`, which holds both: a `Decimal` amount and a
[`Currency`](/reference/currency/). `Money.format` writes a price the way a
reader of a locale expects, with the currency's symbol in the right place.

```nomi-run
import {
    std/currency.Currency
    std/io
    std/locale.Locale
    std/money.Money
}

fn main() {
    price = #Money{amount: 1299.5d, currency: Currency`EUR`}

    [Locale`en`, Locale`de`, Locale`pl`, Locale`fr`, Locale`ja`]
    |> Iter.each(fn locale -> io.print("${locale}: ${Money.format(price, locale)}"))

    dbg "${price}"
    dbg Money.format(#Money{amount: 1500d, currency: Currency`JPY`}, Locale`ja`)
    Unit
}

```
<!-- expect
en: €1,299.50
de: 1.299,50 €
pl: 1299,50 €
fr: 1 299,50 €
ja: €1,299.50
dbg line 14: "${price}" = "1299.5 EUR"
dbg line 15: Money.format(#Money{amount: 1500d, currency: Currency`JPY`}, Locale`ja`) = "￥1,500"
-->

The euro sign comes before the amount in English and after it in German,
Polish and French, with a space that never breaks. CLDR also knows how many
digits each currency has after the decimal point. The euro has two, so
`1299.5` becomes `1,299.50`. The yen has none.

Putting a `Money` in a string, as in `"${price}"`, gives the amount and the
code: `1299.5 EUR`. Like a number in a string, it is the same for every
reader.

### Currencies

`` Currency`EUR` `` names a currency by its ISO 4217 code, the three letters
banks use. The compiler checks the code, so a typo is an error before the
program runs:

```console
error: typed literal Currency`ERU` is invalid: `ERU` is not an ISO 4217 currency: a custom currency names its minor digits, as Currency`ERU:2`
```

A shop may also count in something that isn't money in a bank: loyalty
points, or a coin with eight digits after the point. A **custom currency**
has its own code and says how many digits it has, as in `` Currency`PTS:0` ``
or `` Currency`BTC:8` ``. `Currency.custom` makes one from values the
program reads at run time. A custom currency can't reuse an ISO code.

`display:` picks how the currency is shown: its symbol (the default), its
narrow symbol, its code, or its name.

```nomi-run
import {
    std/currency.Currency
    std/locale.Locale
    std/money.Money
}

fn main() {
    usd = #Money{amount: 5d, currency: Currency`USD`}
    dbg Money.format(usd, Locale`en-CA`)
    dbg Money.format(usd, Locale`en-CA`, display: .Narrow)
    dbg Money.format(usd, Locale`en`, display: .Code)
    dbg Money.format(usd, Locale`en`, display: .Name)

    points = #Money{amount: 1200d, currency: Currency`PTS:0`}
    dbg Money.format(points, Locale`de`)
    dbg Currency.custom("BTC", 8)
    dbg Currency.custom("EUR", 2)
    Unit
}

```
<!-- expect
dbg line 9: Money.format(usd, Locale`en-CA`) = "US$5.00"
dbg line 10: Money.format(usd, Locale`en-CA`, display: .Narrow) = "$5.00"
dbg line 11: Money.format(usd, Locale`en`, display: .Code) = "USD 5.00"
dbg line 12: Money.format(usd, Locale`en`, display: .Name) = "5.00 US dollars"
dbg line 15: Money.format(points, Locale`de`) = "1.200 PTS"
dbg line 16: Currency.custom("BTC", 8) = Ok(Currency`BTC:8`)
dbg line 17: Currency.custom("EUR", 2) = Err(#IsoCode{code: "EUR"})
-->

Canadian English writes `US$` for the US dollar, since `$` alone would mean
the Canadian dollar. `.Narrow` drops the `US`, for a page where the
currency is clear. A custom currency has no symbol or name in CLDR, so it
is always shown by its code.

### Adding and rounding

`+`, `-` and `*` by an `Int` work on `Money`, and so does `Iter.sum`. The
amounts are `Decimal`s, so nothing is lost to rounding:

```nomi-run
import {
    std/currency.Currency
    std/locale.Locale
    std/money.Money
}

fn main() {
    eur = Currency`EUR`
    book = #Money{amount: 12.5d, currency: eur}
    pen = #Money{amount: 2.35d, currency: eur}

    total = Iter.sum([book * 2, pen])
    dbg Money.format(total, Locale`en`)

    third = #Money{amount: Decimal.divide(total.amount, 3d, 6, .HalfEven), currency: eur}
    dbg Money.format(third, Locale`en`)
    dbg Money.format(Money.round(third), Locale`en`)
    Unit
}

```
<!-- expect
dbg line 13: Money.format(total, Locale`en`) = "€27.35"
dbg line 16: Money.format(third, Locale`en`) = "€9.116667"
dbg line 17: Money.format(Money.round(third), Locale`en`) = "€9.12"
-->

Adding a price in euros to one in złoty would give a number with no
meaning, so it stops the program:

```text
Money.add: the amounts are in two currencies, EUR and PLN
```

Convert one amount first, with a rate your program gets from somewhere it
trusts.

`Money.format` shows every digit the amount has, so a third of `€27.35`
shows six digits. `Money.round` rounds an amount to its currency's digits.
It rounds a tie to the even digit unless you pass another `mode:`, such as
`.HalfUp`.

### Reading prices people type

`Money.parse_in` reads a price in a locale, in a currency you name. It works
like `parse_in` for numbers, and gives the same
[`NumberParseError`](/reference/localize/#enum-numberparseerror) when it
can't read the text.

```nomi-run
import {
    std/currency.Currency
    std/locale.Locale
    std/money.Money
}

fn main() {
    eur = Currency`EUR`
    pl = Locale`pl`

    dbg Money.parse_in("12,50 €", pl, eur)
    dbg Money.parse_in("12,50", pl, eur)
    dbg Money.parse_in("12,50", pl, eur, lenient: True)
    dbg Money.parse_in("12,50 zł", pl, eur)
    dbg Money.parse_in("12,505 €", pl, eur)
    Unit
}

```
<!-- expect
dbg line 11: Money.parse_in("12,50 €", pl, eur) = Ok(#Money{amount: 12.50d, currency: Currency`EUR`})
dbg line 12: Money.parse_in("12,50", pl, eur) = Err(#Unexpected{at: 5, text: ""})
dbg line 13: Money.parse_in("12,50", pl, eur, lenient: True) = Ok(#Money{amount: 12.50d, currency: Currency`EUR`})
dbg line 14: Money.parse_in("12,50 zł", pl, eur) = Err(#WrongCurrency{expected: Currency`EUR`, found: "zł"})
dbg line 15: Money.parse_in("12,505 €", pl, eur) = Err(#TooManyFractionDigits{max: 2})
-->

By default the price must have the currency's symbol, written where the
locale writes it. `lenient: True` also accepts the amount alone. A price in
another currency is an error, and so is a price with more digits than the
currency has.

## Dates and times

An American writes October 20 as `10/20/26`, a German as `20.10.26`, and a
Pole writes the month's name in the genitive: `20 października`. The types in
[`std/calendar`](/reference/calendar/) (`Date`, `Time`, `NaiveDateTime` and
`DateTime`) each have a `format` that writes them for a locale. `style:`
picks how long the text is: `.Short`, `.Medium` (the default for a date),
`.Long` or `.Full`.

```nomi-run
import {
    std/calendar.Date
    std/io
    std/locale.Locale
}

fn main() {
    ships = Date`2026-10-20`

    [Locale`en`, Locale`en-GB`, Locale`de`, Locale`pl`, Locale`ja`]
    |> Iter.each(fn locale -> {
        long = Date.format(ships, locale, style: .Long)
        short = Date.format(ships, locale, style: .Short)
        io.print("${locale}: ${long} | ${short}")
    })
}

```
<!-- expect
en: October 20, 2026 | 10/20/26
en-GB: 20 October 2026 | 20/10/2026
de: 20. Oktober 2026 | 20.10.26
pl: 20 października 2026 | 20.10.2026
ja: 2026年10月20日 | 2026/10/20
-->

A time is written with the clock the locale uses. A `DateTime` takes a style
for each half, as `date:` and `time:`:

```nomi-run
import {
    std/calendar.{DateTime, Time}
    std/locale.Locale
}

fn main() {
    closes = Time`17:30:00`
    dbg Time.format(closes, Locale`en`)
    dbg Time.format(closes, Locale`de`)

    order = DateTime`2026-10-20T17:30:00+02:00[Europe/Warsaw]`
    dbg DateTime.format(order, Locale`en`)
    dbg DateTime.format(order, Locale`pl`, date: .Full, time: .Long)
    Unit
}

```
<!-- expect
dbg line 8: Time.format(closes, Locale`en`) = "5:30 PM"
dbg line 9: Time.format(closes, Locale`de`) = "17:30"
dbg line 12: DateTime.format(order, Locale`en`) = "Oct 20, 2026, 5:30 PM"
dbg line 13: DateTime.format(order, Locale`pl`, date: .Full, time: .Long) = "wtorek, 20 października 2026 17:30:00 GMT+2"
-->

`.Long` and `.Full` times show the offset from UTC, here two hours.

### Choosing the fields

A style decides which fields appear. To choose them yourself, say what you
want with a **skeleton**: a few letters, one per field, in any order.
`MMMM` is the month's full name, `EEEE` the weekday's, `d` the day of the
month, and `y` the year. CLDR then finds the order and punctuation each
locale uses for those fields.

```nomi-run
import {
    std/calendar.{Date, DateFields}
    std/io
    std/locale.Locale
}

fn main() {
    ships = Date`2026-10-20`

    [Locale`en`, Locale`de`, Locale`pl`, Locale`fr`, Locale`ja`]
    |> Iter.each(fn locale -> {
        day = Date.format_fields(ships, locale, DateFields`MMMMEEEEd`)
        month = Date.format_fields(ships, locale, DateFields`yMMM`)
        io.print("${locale}: ${day} | ${month}")
    })
}

```
<!-- expect
en: Tuesday, October 20 | Oct 2026
de: Dienstag, 20. Oktober | Okt. 2026
pl: wtorek, 20 października | paź 2026
fr: mardi 20 octobre | oct. 2026
ja: 10月20日火曜日 | 2026年10月
-->

The skeleton is a `DateFields` for a `Date`, a `TimeFields` for a `Time`,
and a `DateTimeFields` for both. The compiler checks its letters, so a time
field in a `DateFields` is an error. When the skeleton is written out in the
program, as here, `nomi build` works out each locale's pattern ahead of
time, so the built program carries only those patterns.

### Fixed patterns

A file name, a log line or another program's input needs a date that is the
same for every reader. A `DatePattern` spells out the exact layout, with
`yyyy` for the year, `MM` for the month and `dd` for the day:

```nomi-run
import std/calendar.{Date, DatePattern, DateTimePattern, NaiveDateTime}

fn main() {
    ships = Date`2026-10-20`
    dbg Date.to_string_with(ships, DatePattern`yyyyMMdd`)
    dbg Date.to_string_with(ships, DatePattern`dd/MM/yyyy`)
    dbg Date.parse_with("20/10/2026", DatePattern`dd/MM/yyyy`)

    stamp = DateTimePattern`yyyy-MM-dd_HHmmss`
    dbg NaiveDateTime.to_string_with(NaiveDateTime`2026-10-20T17:30:05`, stamp)
    Unit
}

```
<!-- expect
dbg line 5: Date.to_string_with(ships, DatePattern`yyyyMMdd`) = "20261020"
dbg line 6: Date.to_string_with(ships, DatePattern`dd/MM/yyyy`) = "20/10/2026"
dbg line 7: Date.parse_with("20/10/2026", DatePattern`dd/MM/yyyy`) = Ok(2026-10-20)
dbg line 10: NaiveDateTime.to_string_with(NaiveDateTime`2026-10-20T17:30:05`, stamp) = "2026-10-20_173005"
-->

`to_string_with` writes a date in the pattern, and `parse_with` reads one
back. A fixed pattern holds numbers only. A month's name belongs to a
language, so the compiler refuses it and points you to a skeleton:

```console
error: typed literal DatePattern`dd MMM yyyy` is invalid: invalid format: `MMM` writes the month's name, which is a word of a language: a fixed pattern writes numbers, the same in every locale; write it for a reader with a skeleton and a locale, as Date.format_fields(date, locale, DateFields`yMMMd`)
```

### Reading dates people type

`Date.parse_in` reads a date written in a locale's style, `.Short` unless you
pass another. It is strict by default, like `parse_in` for numbers, except
that it accepts a day or month written without its leading zero.
`lenient: True` also accepts the other year length, and spaces around the
date.

```nomi-run
import {
    std/calendar.Date
    std/locale.Locale
}

fn main() {
    de = Locale`de`
    dbg Date.parse_in("20.10.26", de)
    dbg Date.parse_in("4.5.26", de)
    dbg Date.parse_in("4.5.2026", de)
    dbg Date.parse_in("4.5.2026", de, lenient: True)
    dbg Date.parse_in("31.2.26", de)
    dbg Date.parse_in("Oct 20, 2026", Locale`en`, style: .Medium)
    Unit
}

```
<!-- expect
dbg line 8: Date.parse_in("20.10.26", de) = Ok(2026-10-20)
dbg line 9: Date.parse_in("4.5.26", de) = Ok(2026-05-04)
dbg line 10: Date.parse_in("4.5.2026", de) = Err(InvalidFormat("unexpected `2` at 6 after the date"))
dbg line 11: Date.parse_in("4.5.2026", de, lenient: True) = Ok(2026-05-04)
dbg line 12: Date.parse_in("31.2.26", de) = Err(InvalidValue("month 2 of 2026 has no day 31"))
dbg line 13: Date.parse_in("Oct 20, 2026", Locale`en`, style: .Medium) = Ok(2026-10-20)
-->

A date that doesn't exist, such as 31 February, is an error even when it is
written correctly.

### Durations and "3 days ago"

`TimeUnit.format_relative` writes a time relative to now: "in 3 days", or
"yesterday" when the language has a word for it. `Duration.format` writes a
length of time, such as how long delivery takes.

```nomi-run
import {
    std/calendar.TimeUnit
    std/duration.Duration
    std/io
    std/locale.Locale
}

fn main() {
    [-1, 3, -3]
    |> Iter.each(fn n -> {
        en = TimeUnit.format_relative(n, Locale`en`, TimeUnit.Day)
        de = TimeUnit.format_relative(n, Locale`de`, TimeUnit.Day)
        pl = TimeUnit.format_relative(n, Locale`pl`, TimeUnit.Day)
        io.print("${n}: ${en} | ${de} | ${pl}")
    })

    [2, 5, 22]
    |> Iter.each(fn n -> io.print(TimeUnit.format_relative(n, Locale`pl`, TimeUnit.Week)))

    delivery = Duration.minutes(90)
    io.print(Duration.format(delivery, Locale`en`))
    io.print(Duration.format(delivery, Locale`pl`))
    io.print(Duration.format(delivery, Locale`en`, width: .Narrow))
}

```
<!-- expect
-1: yesterday | gestern | wczoraj
3: in 3 days | in 3 Tagen | za 3 dni
-3: 3 days ago | vor 3 Tagen | 3 dni temu
za 2 tygodnie
za 5 tygodni
za 22 tygodnie
1 hour, 30 minutes
1 godzina i 30 minut
1h 30m
-->

Polish needs three forms here too: `2 tygodnie`, `5 tygodni`,
`22 tygodnie`. `width: .Narrow` gives the short form a timer shows.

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

## Sorting names

The shop's staff page lists customers by name. `Iter.sort` puts strings in
the order of their bytes, which suits no language: every name that starts
with an accented letter comes after `Z`. Each language also has its own
alphabet. German puts `Ä` with `A`, Swedish puts `Å`, `Ä` and `Ö` after
`Z`, and Polish puts `Ś` after `S` and `Ż` after `Z`.

A [`Collator`](/reference/collation/) compares strings the way readers of
one language order them. Make one for the locale, then sort with its
`compare`:

```nomi-run
import {
    std/collation.Collator
    std/io
    std/locale.Locale
}

fn main() {
    customers = ["Zorn", "Żak", "Śliwa", "Sowa", "Öberg", "Abel", "Åberg", "Ärlig"]

    [Locale`de`, Locale`sv`, Locale`pl`]
    |> Iter.each(fn locale -> {
        by_name = Collator.new(locale)
        sorted = Iter.sort_with(customers, &Collator.compare(by_name, &1, &2))
        io.print("${locale}: ${String.join(sorted, ", ")}")
    })

    io.print("bytes: ${String.join(Iter.sort(customers), ", ")}")
}

```
<!-- expect
de: Abel, Åberg, Ärlig, Öberg, Śliwa, Sowa, Żak, Zorn
sv: Abel, Śliwa, Sowa, Żak, Zorn, Åberg, Ärlig, Öberg
pl: Abel, Åberg, Ärlig, Öberg, Sowa, Śliwa, Zorn, Żak
bytes: Abel, Sowa, Zorn, Ärlig, Åberg, Öberg, Śliwa, Żak
-->

In German, `Śliwa` sorts as if it were `Sliwa`, so it comes before
`Sowa`. In Polish, `Ś` is a letter of its own after `S`, so `Śliwa` comes
after `Sowa`. Make a collator once and use it for the whole sort.

A collator compares a string letter by letter first. Accents count only
when the letters are the same, and case only when the accents are the
same too. `Collator.new` takes arguments that change this:

- `strength` ([`Strength`](/reference/collation/#enum-strength)) says how
  fine a difference counts. `Primary` compares letters only, so `muller`
  and `Müller` are equal.
- `numeric: True` compares a run of digits by its value, so `order-9`
  comes before `order-10`.
- `case_first` puts upper case before lower case, or after it.
- `ignore_punctuation: True` skips spaces and punctuation unless the strings
  are otherwise the same.

Some languages have more than one order. The locale's tag picks one:
`de-u-co-phonebk` is the German phone book order, which sorts `ü` as `ue`.

```nomi-run
import {
    std/collation.Collator
    std/locale.Locale
}

fn main() {
    de = Collator.new(Locale`de`)
    dbg Collator.compare(de, "Muller", "Müller")

    loose = Collator.new(Locale`de`, strength: .Primary)
    dbg Collator.compare(loose, "muller", "Müller")

    phonebook = Collator.new(Locale`de-u-co-phonebk`)
    dbg Iter.sort_with(["Muller", "Müller", "Mueller"], &Collator.compare(phonebook, &1, &2))

    orders = Collator.new(Locale`en`, numeric: True)
    dbg Iter.sort_with(["order-10", "order-9", "order-100"], &Collator.compare(orders, &1, &2))

    dbg String.to_upper_in("istanbul", Locale`tr`)
    dbg String.to_lower_in("KIRMIZI", Locale`tr`)
    Unit
}

```
<!-- expect
dbg line 8: Collator.compare(de, "Muller", "Müller") = Less
dbg line 11: Collator.compare(loose, "muller", "Müller") = Equal
dbg line 14: Iter.sort_with(["Muller", "Müller", "Mueller"], &Collator.compare(phonebook, &1, &2)) = ["Mueller", "Müller", "Muller"]
dbg line 17: Iter.sort_with(["order-10", "order-9", "order-100"], &Collator.compare(orders, &1, &2)) = ["order-9", "order-10", "order-100"]
dbg line 19: String.to_upper_in("istanbul", Locale`tr`) = "İSTANBUL"
dbg line 20: String.to_lower_in("KIRMIZI", Locale`tr`) = "kırmızı"
-->

To sort many strings, or to keep an order in a database, compute each
string's `Collator.sort_key` once. Keys compare as the collator compares
the strings, so `Iter.sort_by(names, &Collator.sort_key(c, &1))` sorts the
same way.

Upper and lower case also depend on the language. `String.to_upper` and
`String.to_lower` follow one rule for every language. Turkish has a dotted
`İ` and a dotless `ı`, so `String.to_upper_in` and `String.to_lower_in`
take the locale. To match text without regard to case, compare the
results of `String.fold_case`.

## `Localize`

A type can describe itself in two ways. [`Display`](/reference/display/)
gives text that is the same for everyone, used by `"${...}"` and in logs.
[`Localize`](/reference/localize/#interface-localize) gives text for a
reader in a given locale. Its one function is `localize(value, locale)`.
`Int`, `Float`, `Decimal`, `Money`, `Duration` and the calendar types
implement it with their `format` function, and a `String` gives itself
back. Give your own type both when it is shown to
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

## Messages

So far the words around each number have been English, written into the
program. A shop that sells in Poland needs the whole sentence in Polish,
and Polish doesn't just swap the words: "3 items" is "3 produkty" but
"5 items" is "5 produktów". A **message** is a piece of text for people,
written once in the program's own language, with a translation for each
other language kept beside the code.

A message has three parts:

- Its **declaration** in Nomi: a name, typed parameters, and the text in
  the **source locale**, the language the program is written in (English
  unless you say otherwise).
- Its **translations**, one per locale, in **catalogs**: one TOML file per
  locale for each Nomi file that declares messages.
- `Message.format`, which writes the message in a reader's locale.

The text uses [MessageFormat 2](https://www.unicode.org/reports/tr35/tr35-messageFormat.html), a
Unicode standard for translatable text, so translators and their tools can
read it.

### Declaring a message

Here is the cart badge as a message:

```nomi
/// The cart badge, such as "3 items in your cart".
pub message cart_count(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} item in your cart}}
    * {{{$count} items in your cart}}
    `
```

It reads like this:

- `message cart_count(count: Int)` declares a function, `cart_count`, that
  takes an `Int` and returns a [`Message`](/reference/message/). It is
  called like any other function of its file: `cart.cart_count(3)`.
- The text goes in backticks. Inside it, `$count` is the parameter.
- `.input {$count :integer}` says how to read `$count`: as a whole number.
  `:integer` is a **function**, MessageFormat's word for what turns a
  value into text.
- `.match $count` chooses one of the lines below it by the number's plural
  form, from [Plural forms](#plural-forms). Each line is a **variant**: a
  **key**, such as `one`, then its text in `{{...}}`.
- `*` matches anything no other key matches. Every `.match` must have one.
- `{$count}` inside a variant writes the number, formatted for the
  reader's locale.

English needs only `one` and `*`.

### Translations live in catalogs

The Polish translation of `cart.nomi`'s messages goes in
`locales/pl/cart.toml`: the catalog directory, then the locale, then the
Nomi file's own path with `.toml` at the end. Each message is a table named
after it, holding two strings:

- `text` is the translation.
- `source` is the English text the translation was made from. It lets the
  compiler tell when the English has changed since.

`nomi.toml`'s `[i18n]` section lists the locales the program supports.

This example runs in the browser as a small project of four files; each tab
is one file. Edit the Polish and run it again:

```nomi-run
// FILE: main.nomi
import {
    std/io
    std/locale.Locale
    std/message.Message
    cart
}

fn main() {
    [1, 2, 5, 22]
    |> Iter.each(fn n -> {
        badge = cart.cart_count(n)
        en = Message.format(badge, Locale`en`)
        pl = Message.format(badge, Locale`pl`)
        io.print("${en} | ${pl}")
    })
}

// FILE: cart.nomi
/// The cart badge, such as "3 items in your cart".
pub message cart_count(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} item in your cart}}
    * {{{$count} items in your cart}}
    `

// FILE: locales/pl/cart.toml
[cart_count]
source = '''
.input {$count :integer}
.match $count
one {{{$count} item in your cart}}
* {{{$count} items in your cart}}
'''
text = '''
.input {$count :integer}
.match $count
one {{{$count} produkt w koszyku}}
few {{{$count} produkty w koszyku}}
many {{{$count} produktów w koszyku}}
* {{{$count} produktu w koszyku}}
'''

// FILE: nomi.toml
[module]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
1 item in your cart | 1 produkt w koszyku
2 items in your cart | 2 produkty w koszyku
5 items in your cart | 5 produktów w koszyku
22 items in your cart | 22 produkty w koszyku
-->

The Polish needs `few` (2 to 4, 22 to 24, and so on) and `many` (0, 5 to 21,
25 to 31, and so on) besides `one`. Its `*` variant is for fractions, which an
`Int` never has, so this program never shows it. It still has to be there.

`cart.cart_count(n)` doesn't make any text yet. It makes a `Message`: which
message, and its arguments. `Message.format` picks the text for the locale
and fills it in. So a function can return a `Message` without knowing who
will read it, and the code that knows the reader's locale formats it.

### Choosing words by an enum

A message can also choose by an enum. `:string` reads an enum value as the
name of its variant, and `.match` then needs a variant for every one:

```nomi
/// Where the customer's order is.
pub message order_status(status: Status) `
    .input {$status :string}
    .match $status
    Pending {{Your order is waiting to ship}}
    Shipped {{Your order is on its way}}
    Delivered {{Your order was delivered}}
    * {{Your order is on its way}}
    `
```

The `*` variant can't be reached here, since the three keys cover every
`Status`. MessageFormat still requires it, so that other tools can read the
text.

### Lists, and messages inside messages

A placeholder with no function, such as `{$name}`, writes its value with
[`Localize`](#localize) in the message's locale, so any type that implements
`Localize` can be a parameter. A `Message` implements `Localize` too, so one
message can hold another.

A list of names needs more than that. `:nomi:list` takes a `List<String>`,
joins it the way the reader's language joins a list (from [Lists](#lists)),
and lets `.match` choose by how many items there are. That is how the verb
can agree with the number of people.

`:nomi:list` is one of Nomi's own functions. Their names start with `nomi:`,
which is how MessageFormat marks a function a program adds, so other tools
still read the text.

The full cart page puts these together:

```nomi-run
// FILE: main.nomi
import {
    std/io
    std/locale.Locale
    std/message.Message
    cart
}

fn main() {
    lines = [
        cart.cart_count(3),
        cart.order_status(.Shipped),
        cart.watching(["Anna", "Ben", "Chloé"]),
        cart.greeting("Anna", cart.cart_count(22)),
    ]

    [Locale`en`, Locale`pl`]
    |> Iter.each(fn locale -> {
        lines |> Iter.each(fn line -> io.print(Message.format(line, locale)))
    })
}

// FILE: cart.nomi
import std/message.Message

/// Where an order is.
pub enum Status {
    Pending
    Shipped
    Delivered
}

/// The cart badge, such as "3 items in your cart".
pub message cart_count(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} item in your cart}}
    * {{{$count} items in your cart}}
    `

/// Where the customer's order is.
pub message order_status(status: Status) `
    .input {$status :string}
    .match $status
    Pending {{Your order is waiting to ship}}
    Shipped {{Your order is on its way}}
    Delivered {{Your order was delivered}}
    * {{Your order is on its way}}
    `

/// Other shoppers looking at the same item.
pub message watching(people: List<String>) `
    .input {$people :nomi:list}
    .match $people
    one {{{$people} is watching this item}}
    * {{{$people} are watching this item}}
    `

/// A greeting before the cart badge.
pub message greeting(name: String, cart: Message) `{$name}, you have {$cart}`

// FILE: locales/pl/cart.toml
[cart_count]
source = '''
.input {$count :integer}
.match $count
one {{{$count} item in your cart}}
* {{{$count} items in your cart}}
'''
text = '''
.input {$count :integer}
.match $count
one {{{$count} produkt w koszyku}}
few {{{$count} produkty w koszyku}}
many {{{$count} produktów w koszyku}}
* {{{$count} produktu w koszyku}}
'''

[order_status]
source = '''
.input {$status :string}
.match $status
Pending {{Your order is waiting to ship}}
Shipped {{Your order is on its way}}
Delivered {{Your order was delivered}}
* {{Your order is on its way}}
'''
text = '''
.input {$status :string}
.match $status
Pending {{Zamówienie czeka na wysyłkę}}
Shipped {{Zamówienie zostało wysłane}}
Delivered {{Zamówienie zostało dostarczone}}
* {{Zamówienie zostało wysłane}}
'''

[watching]
source = '''
.input {$people :nomi:list}
.match $people
one {{{$people} is watching this item}}
* {{{$people} are watching this item}}
'''
text = '''
.input {$people :nomi:list}
.match $people
one {{{$people} ogląda ten produkt}}
few {{{$people} oglądają ten produkt}}
many {{{$people} oglądają ten produkt}}
* {{{$people} oglądają ten produkt}}
'''

[greeting]
source = '''{$name}, you have {$cart}'''
text = '''{$name}, masz {$cart}'''

// FILE: nomi.toml
[module]
name = "shop"
entry_points = ["main"]

[i18n]
source_locale = "en"
locales = ["en", "pl"]
catalogs = "locales"
```
<!-- expect
3 items in your cart
Your order is on its way
Anna, Ben, and Chloé are watching this item
Anna, you have 22 items in your cart
3 produkty w koszyku
Zamówienie zostało wysłane
Anna, Ben i Chloé oglądają ten produkt
Anna, masz 22 produkty w koszyku
-->

What each line shows:

- **The badge.** One English plural becomes three Polish forms.
- **The order status.** Each variant of `Status` gets its own sentence.
- **The watchers.** The names are joined in each locale's way: English puts
  a comma before "and", Polish uses "i". The verb follows how many people
  there are: one person "ogląda" (is watching), more "oglądają". Polish
  needs `one`, `few` and `many` here, as it does for any count.
- **The greeting.** The cart badge inside it is formatted in the same
  locale as the greeting, so the Polish reads "22 produkty".

A locale the program has no translation for gets the English text. A
locale near one it has gets that one's: `pl-PL` shows the Polish.

### Words that agree with a noun

When a parcel ships, the shop says "Your book has shipped." In Polish the
words around "book" change with it:

| English | Polish |
|---|---|
| Your book has shipped. | Twoja książka została wysłana. |
| Your laptop has shipped. | Twój laptop został wysłany. |
| Your phone case has shipped. | Twoje etui zostało wysłane. |

"Your", "has" and "shipped" all follow the noun's **gender**: "książka"
(book) is feminine, "laptop" is masculine, and "etui" (phone case) is
neuter. English never shows this, so one English sentence becomes three
Polish ones.

A **noun** declaration names a thing a message can talk about. Its text is
the English word, as a small message whose `$count` says how many there
are:

```nomi
pub noun book `
    .input {$count :integer}
    .match $count
    one {{book}}
    * {{books}}
    `
```

`shop.book` is then a value of type `Noun`, which a message takes as a
parameter like any other. The catalog gives each noun's Polish **gender**
and its **forms**. A form is the word as the sentence needs it: Polish
writes "książka" (book) as the subject, but "Brak książek" (no books) after
"brak". Grammar calls these forms **cases**: the plain one is the
`nominative`, and the one after "brak" is the `genitive`.

A message uses two functions with a noun:

- `{$product :nomi:noun}` writes the noun. `case=` picks the form, and
  `count=` how many, so `{$product :nomi:noun case=genitive count=5}` is
  "książek".
- `.input {$product :nomi:gender}` lets `.match` choose by the noun's
  gender, so each gender gets its own sentence.

Here are the shipping notice and an out-of-stock line in English and
Polish:

```nomi-run
// FILE: main.nomi
import {
    std/io
    std/locale.Locale
    std/message.Message
    shop
}

fn main() {
    [shop.book, shop.laptop, shop.phone_case]
    |> Iter.each(fn product -> {
        shipped = shop.has_shipped(product)
        en = Message.format(shipped, Locale`en`)
        pl = Message.format(shipped, Locale`pl`)
        io.print("${en} | ${pl}")
    })
    io.print(Message.format(shop.sold_out(shop.book), Locale`pl`))
    io.print(Message.format(shop.sold_out(shop.laptop), Locale`pl`))
}

// FILE: shop.nomi
import std/message.Noun

pub noun book `
    .input {$count :integer}
    .match $count
    one {{book}}
    * {{books}}
    `

pub noun laptop `
    .input {$count :integer}
    .match $count
    one {{laptop}}
    * {{laptops}}
    `

pub noun phone_case `
    .input {$count :integer}
    .match $count
    one {{phone case}}
    * {{phone cases}}
    `

/// Sent when a parcel leaves the warehouse.
pub message has_shipped(product: Noun) `Your {$product :nomi:noun} has shipped.`

/// Shown on a category page that has nothing in stock.
pub message sold_out(product: Noun) `No {$product :nomi:noun count=2} left.`

// FILE: locales/pl/shop.toml
[book]
source = '''
.input {$count :integer}
.match $count
one {{book}}
* {{books}}
'''
gender = "feminine"
nominative = '''
.input {$count :integer}
.match $count
one {{książka}}
few {{książki}}
many {{książek}}
* {{książki}}
'''
genitive = '''
.input {$count :integer}
.match $count
one {{książki}}
few {{książek}}
many {{książek}}
* {{książki}}
'''

[laptop]
source = '''
.input {$count :integer}
.match $count
one {{laptop}}
* {{laptops}}
'''
gender = "inanimate"
nominative = '''
.input {$count :integer}
.match $count
one {{laptop}}
few {{laptopy}}
many {{laptopów}}
* {{laptopa}}
'''
genitive = '''
.input {$count :integer}
.match $count
one {{laptopa}}
few {{laptopów}}
many {{laptopów}}
* {{laptopa}}
'''

[phone_case]
source = '''
.input {$count :integer}
.match $count
one {{phone case}}
* {{phone cases}}
'''
gender = "neuter"
nominative = '''etui'''
genitive = '''etui'''

[has_shipped]
source = '''Your {$product :nomi:noun} has shipped.'''
text = '''
.input {$product :nomi:gender}
.match $product
feminine {{Twoja {$product :nomi:noun} została wysłana.}}
inanimate {{Twój {$product :nomi:noun} został wysłany.}}
neuter {{Twoje {$product :nomi:noun} zostało wysłane.}}
* {{Twoja przesyłka została wysłana.}}
'''

[sold_out]
source = '''No {$product :nomi:noun count=2} left.'''
text = '''Brak {$product :nomi:noun case=genitive count=5}.'''

// FILE: nomi.toml
[module]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Your book has shipped. | Twoja książka została wysłana.
Your laptop has shipped. | Twój laptop został wysłany.
Your phone case has shipped. | Twoje etui zostało wysłane.
Brak książek.
Brak laptopów.
-->

Some things to notice:

- Polish splits the masculine three ways: `personal` for people,
  `animate` for animals, and `inanimate` for things such as a laptop. The
  genders and cases each language has come from CLDR, and
  `Locale.genders` and `Locale.cases` list them.
- "etui" never changes, so its forms are plain text with no `.match`.
- The `*` variant of `has_shipped` reads "Your parcel has shipped". It is
  never reached here, since the three other keys cover every noun.
- English has no genders and no cases, so the English text just writes the
  noun.

The compiler holds every noun to every message. A message can be given any
noun the program declares, so in each locale:

- Every noun has a `gender` the language has.
- Every noun has each form a message asks for. Adding `sold_out` means
  every Polish noun needs a `genitive`.
- A `.match` on gender has a variant for every gender the program's nouns
  have. Declare a courier, "kurier", which is `personal`, anywhere in the
  program, and `has_shipped` fails until it has a `personal` variant:

```console
error: pl: `has_shipped` has no `personal` arm; the noun `staff.courier` is personal in Polish
```

A `Noun` is always a declaration, so the compiler knows the whole list. A
product's own name read from a database, such as "The Pragmatic
Programmer", is a `String`. Passing it where a `Noun` goes is an error:
nothing says what its gender is. Write such a name with a plain `{$title}`
in a sentence that doesn't need to agree with it, or behind a declared noun
("Your book has shipped").

### Prices and dates in messages

A message takes a `Money` and the calendar types like any other value.
`{$total :currency}` writes a price as `Money.format` does, and
`:date`, `:time` and `:datetime` write dates and times. `:datetime` takes
either `dateStyle` and `timeStyle`, or the fields to show, as in
`weekday=long month=long day=numeric`.

Polish says "on Wednesday" as "w środę": the preposition "w", then the
weekday in the accusative case. Before `wtorek` (Tuesday) it writes "we",
since "w wtorek" is hard to say. `{$date :nomi:weekday}` lets the
translation choose a variant by the day of the week:

```nomi-run
// FILE: main.nomi
import {
    std/calendar.Date
    std/currency.Currency
    std/io
    std/locale.Locale
    std/message.Message
    std/money.Money
    order
}

fn main() {
    lines = [
        order.order_total(#Money{amount: 12.5d, currency: Currency`EUR`}),
        order.ships_on(Date`2026-10-20`),
        order.ships_on(Date`2026-10-21`),
    ]

    [Locale`en`, Locale`pl`]
    |> Iter.each(fn locale -> {
        lines |> Iter.each(fn line -> io.print(Message.format(line, locale)))
    })
}

// FILE: order.nomi
import {
    std/calendar.Date
    std/money.Money
}

/// The order's total, in its currency.
pub message order_total(total: Money) `Total: {$total :currency}`

/// The day the order ships.
pub message ships_on(date: Date) `Ships {$date :datetime weekday=long month=long day=numeric}`

// FILE: locales/pl/order.toml
[order_total]
source = '''Total: {$total :currency}'''
text = '''Razem: {$total :currency}'''

[ships_on]
source = '''Ships {$date :datetime weekday=long month=long day=numeric}'''
text = '''
.local $day = {$date :nomi:weekday}
.match $day
monday {{Wysyłka w poniedziałek, {$date :datetime month=long day=numeric}}}
tuesday {{Wysyłka we wtorek, {$date :datetime month=long day=numeric}}}
wednesday {{Wysyłka w środę, {$date :datetime month=long day=numeric}}}
thursday {{Wysyłka w czwartek, {$date :datetime month=long day=numeric}}}
friday {{Wysyłka w piątek, {$date :datetime month=long day=numeric}}}
saturday {{Wysyłka w sobotę, {$date :datetime month=long day=numeric}}}
sunday {{Wysyłka w niedzielę, {$date :datetime month=long day=numeric}}}
* {{Wysyłka: {$date :datetime weekday=long month=long day=numeric}}}
'''

// FILE: nomi.toml
[module]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Total: €12.50
Ships Tuesday, October 20
Ships Wednesday, October 21
Razem: 12,50 €
Wysyłka we wtorek, 20 października
Wysyłka w środę, 21 października
-->

The compiler checks the types here as well. `:currency` on a `Decimal` is
an error, since a `Decimal` has no currency, and so is `:date` on a `Time`.

### What the compiler checks

The compiler reads the catalogs with the program and holds each
translation to its message. Every one of these is an error:

- A locale in `locales` has no translation of a message or a noun.
- A catalog entry names no message or noun, or a catalog belongs to no
  Nomi file.
- A text uses a parameter the message doesn't have. The English text must
  use every parameter, so a translator can see what each one is for.
- A function is used on the wrong type, such as `:integer` on a `String`.
- A plural `.match` is missing a form the locale needs, or an enum
  `.match` is missing a variant.
- A noun has no gender, or lacks a form a message asks for, or a `.match`
  on gender is missing a gender, as in
  [Words that agree with a noun](#words-that-agree-with-a-noun).
- A translation was made from an older English text.

A Polish `cart_count` with no `few` variant gives this error:

```console
error: pl: `cart_count` has no `few` arm; 2, 3 and 4 select `few` in Polish
  --> locales/pl/cart.toml:10:8
   |
10 | .match $count
   |        ^^^^^^
```

The error says which numbers would have used the missing form, so you can
check the fix.

When the English changes, every translation of the old English may now say
the wrong thing. Say the badge changes "cart" to "bag" in its `*` variant.
The Polish entry's `source` still holds the old text, so the compiler shows
both:

```console
error: pl: `cart_count` was translated from an older English text
  was:
        .input {$count :integer}
        .match $count
        one {{{$count} item in your cart}}
        * {{{$count} items in your cart}}
  now:
        .input {$count :integer}
        .match $count
        one {{{$count} item in your cart}}
        * {{{$count} items in your bag}}
 --> locales/pl/cart.toml:2:1
  |
2 | source = '''
  | ^^^^^^^^^^^^ (through line 7)
  = help: update the translation, then accept it with the quick fix or `nomi messages accept pl cart_count`
```

The text is compared as a message, not letter by letter, so changing only
spaces or line breaks makes nothing stale. Once the translator has updated
the Polish, `nomi messages accept pl cart_count` records the new English as
its `source`, and the error goes away.

The editor helps with each of these. Hovering a message shows its text in
every locale, and hovering a noun its gender and forms. In a catalog, the
editor completes message and noun names, parameter names after `$`, the
keys a `.match` needs (genders included), a noun's genders and cases, and
the case after `case=`. Its quick fixes add a missing translation (a copy
of the English with every form the locale needs, ready to translate), add
missing variants (a missing gender too), add the forms a noun lacks, and
accept a stale translation once it is updated.

### Fixing a translation without a new build

A translator may fix a typo after the program has shipped. A web app can
fetch the fixed text from a translation service and use it at once, with
`Catalog.load`. The text is a catalog, like the files in `locales/`, except
that each entry names its file too: `[cart.cart_count]` rather than
`[cart_count]`, because one catalog can hold the messages of every file.

```nomi
import {
    std/io
    std/locale.Locale
    std/message.{Catalog, Message}
    cart
}

fn refresh(text: String) -> Catalog {
    #(catalog, rejected) = Catalog.load(text, Locale`pl`)
    Iter.each(rejected, fn r -> io.print("${r.locale} ${r.key}: ${r.reason}"))
    catalog
}

fn badge(catalog: Catalog) -> String {
    cart.cart_count(3) |> Message.format(Locale`pl`, catalogs: [catalog])
}
```

`Message.format` takes the loaded catalogs as `catalogs`. It looks there
first, and uses the program's own text for any message they don't have.

`Catalog.load` checks every entry the way the compiler checks the files in
`locales/`: the message exists, the `source` is the current English, the
text uses only the message's parameters, and it has every form Polish
needs. An entry that fails is left out, and the message keeps the text the
program was built with. `load` returns each entry it left out with the
reason the compiler would give, so a bad translation never reaches a
reader. A Polish entry with no `few` form is left out with the reason
`` `cart_count` has no `few` arm; 2, 3 and 4 select `few` in Polish ``.

### The `[i18n]` settings

`nomi.toml`'s `[i18n]` section takes four settings:

- `source_locale`: the language of the `message` declarations' own text.
  It is `"en"` when left out.
- `locales`: the locales the program supports. Each must have every
  message, in its own catalog or in a nearer locale's: `pt-PT` (Portugal's
  Portuguese) may leave out what `pt` already says.
- `partial_locales`: locales that may leave messages out. A missing or
  stale message shows in the source locale instead. This suits a
  translation that is still being written.
- `catalogs`: the directory that holds a directory of catalogs per locale.
  It is `"locales"` when left out.

```toml
# nomi.toml
[i18n]
source_locale = "en"
locales = ["en", "pl", "pt", "pt-PT"]
partial_locales = ["de"]
catalogs = "locales"
```

With this, `cart.nomi`'s catalogs are `locales/pl/cart.toml`,
`locales/pt/cart.toml`, `locales/pt-PT/cart.toml` (which may be left out)
and `locales/de/cart.toml`. English has no catalog: its text is in the
declarations.

A fifth setting, `web_embedded`, is for programs that run in a browser. It
is described in [Locales in the browser](#locales-in-the-browser).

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

A locale you didn't list still formats. Nomi follows its fallbacks to the
nearest listed locale. If none matches, it formats in the source locale,
the language the program is written in. For example, with `en` and `de`
listed, `de-CH` (Swiss German) is formatted as German, and `fr` as English:
`October 20, 2026`. If the source locale isn't listed either, Nomi uses
CLDR's basic rules, which write bare forms such as `2026 M10 20`.

Writing such a locale as a literal, ``Locale`fr` ``, is a compile error,
since the program would never format in it. A locale from a reader's
settings is parsed while the program runs, and falls back as above.

`nomi build` keeps only the parts of the data the program uses. Numbers,
plurals and lists add under a kilobyte per locale. Dates add about 3 KB
more. Money adds 10 to 18 KB, since it carries the symbol and name of every
currency in use. Sorting adds the order every language starts from, about
265 KB, and a few hundred bytes for most locales (27 KB for Japanese).
The Chinese and Korean
orders are 160 to 250 KB each, so a program carries them only when it
lists `zh` or `ko`; without them, Chinese and Korean sort in the basic
order.

### Locales in the browser

A site may offer twenty languages, but each visitor reads one. So
`nomi build --web` puts only some locales in `app.wasm`: the source locale,
or the ones `web_embedded` lists. Every other locale goes in its own file,
`locales/pl.nomil` for Polish, beside `app.wasm`. The file holds Polish
numbers and lists, and the Polish translations.

```toml
# nomi.toml
[i18n]
locales = ["en", "pl", "de"]
web_embedded = ["en"]
```

The program loads a locale before it shows a page in it:

```nomi
import std/locale.{LoadError, Locale}

fn choose_language(locale: Locale) -> Result<Unit, LoadError> {
    try Locale.load(locale)
    with App.locale = locale
    render_page()
    Ok(Unit)
}
```

`Locale.load` fetches the file and waits for it. The rest of the page keeps
working meanwhile. If the network fails, `load` returns an error that names
the locale. A file from an older build is refused too, since its text may
not fit the new program.

Text formatted in Polish before the file arrives comes out in the source
locale, English here, numbers and dates included, rather than failing. Loading first keeps a
page from mixing the two. Outside the browser every listed locale is in the
program, and `Locale.load` returns `Ok(Unit)` at once.

The next chapter, [FFI & Dynamic](/ffi-and-dynamic/), shows how Nomi calls
Go code, and how to handle a value whose shape you don't know yet with
[`Dynamic`](/reference/dynamic/).
