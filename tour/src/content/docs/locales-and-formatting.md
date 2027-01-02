---
title: "Locales & Formatting"
description: "Write numbers, prices, dates, durations and lists the way a reader's language writes them, read what people type, pick the reader's locale, and sort names as their language orders them."
---

An American writes `1,299.50` and a German writes `1.299,50`. A **locale**
names one such way of writing: a language, and sometimes a region. This page
writes numbers, dates and lists for a locale, and reads back what people
type.

Nomi never guesses the locale. Every function whose result depends on one
takes the locale as an argument. The rules for each locale come from
[CLDR](https://cldr.unicode.org/), a shared collection of locale data kept
by the Unicode project.

## Numbers

A [`Locale`](/reference/locale/) is written as a short code called a
language tag, in a typed literal: `Locale"en-US"` is English as written in the
United States, `Locale"de"` is German, and `Locale"pt-BR"` is
Portuguese as written in Brazil. The language comes first, then the region.
`Locale` is in the prelude, so it needs no import.

`Int.format`, `Float.format` and `Decimal.format` write a number the way a
reader of a locale expects. `Float.format_percent` and
`Decimal.format_percent` write a fraction as a percentage, so `0.15`
becomes `15%`. `Money.format` writes a price, as
[Money](/money/#showing-an-amount-to-a-reader) shows.

```nomi-run
import std::io

fn main()
    sold = 1234567
    price = 1299.50d
    discount = 0.15d

    [
        Locale"en-US",
        Locale"de",
        Locale"fr",
        Locale"hi",
        Locale"ar-EG",
        Locale"ar-EG-u-nu-latn",
    ]
    |> Iter.each(fn locale ->
        count = Int.format(sold, locale)
        amount = Decimal.format(price, locale)
        off = Decimal.format_percent(discount, locale)
        io.print("${locale}: ${count} sold, ${amount}, ${off} off")
    end)
end
```
<!-- expect
en-US: 1,234,567 sold, 1,299.50, 15% off
de: 1.234.567 sold, 1.299,50, 15 % off
fr: 1 234 567 sold, 1 299,50, 15 % off
hi: 12,34,567 sold, 1,299.50, 15% off
ar-EG: ١٬٢٣٤٬٥٦٧ sold, ١٬٢٩٩٫٥٠, ١٥٪؜ off
ar-EG-u-nu-latn: 1,234,567 sold, 1,299.50, 15‎%‎ off
-->

German swaps the comma and the dot. French separates thousands with a thin
space that never breaks across lines. Hindi groups digits in twos after the
first three, so 1,234,567 is `12,34,567`. Egyptian Arabic uses Arabic
digits. Adding `-u-nu-latn` to a locale makes it use the digits 0 to 9 and
the separators that go with them.

Putting a number in a string, as in `"${sold}"`, always gives `1234567`.
That text often ends up in web addresses, headers or CSV files, which a
program reads, so it must not change from reader to reader.

`fraction:` sets how many digits follow the point.
`Float.format(4.8125, Locale"de", fraction: 0..=1)` writes at least 0 and at
most 1, so it gives `4,8`. [`Int.format`](/reference/int/#intformat),
[`Float.format`](/reference/float/#floatformat) and
[`Decimal.format`](/reference/decimal/#decimalformat) list every option.

## Dates and times

An American writes October 20 as `10/20/26`, and a German as `20.10.26`.
The types in [`std::calendar`](/reference/calendar/) (`Date`, `Time`,
`NaiveDateTime` and `DateTime`) each have a `format` that writes them for a
locale. `style:` picks how long the text is: `.Short`, `.Medium` (the
default for a date), `.Long` or `.Full`.

```nomi-run
import
    std::calendar.{Date, DateTime}
    std::io
end

fn main()
    ships = Date"2026-10-20"
    order = DateTime"2026-10-20T17:30:00-04:00[America/New_York]"

    Iter.each([Locale"en-US", Locale"de"], fn locale ->
        io.print(Date.format(ships, locale, style: .Full))
        io.print(Date.format(ships, locale, style: .Short))
        io.print(DateTime.format(order, locale))
        io.print(DateTime.format(order, locale, date: .Long, time: .Long))
    end)
end
```
<!-- expect
Tuesday, October 20, 2026
10/20/26
Oct 20, 2026, 5:30 PM
October 20, 2026, 5:30:00 PM GMT-4
Dienstag, 20. Oktober 2026
20.10.26
20.10.2026, 17:30
20. Oktober 2026, 17:30:00 GMT-4
-->

A time is written with the clock the locale uses: `5:30 PM` in American
English and `17:30` in German. `Time.format` writes a time on its own. A
`DateTime` takes a style for each half, as `date:` (`.Medium` by default)
and `time:` (`.Short`). `.Long` and `.Full` times show the offset from
UTC, here four hours behind.

### Choosing the fields

A style decides which fields appear. To choose them yourself, write a
**skeleton**: letters for each field, in any order. The number of
letters sets the width: `MMMM` is the month's full name and `MMM` its short
name. `EEEE` is the weekday's name, `d` the day of the month and `y` the
year. CLDR gives the order and punctuation each locale uses:

```nomi-run
import
    std::calendar.{Date, DateFields}
    std::io
end

fn main()
    ships = Date"2026-10-20"

    Iter.each([Locale"en-US", Locale"de"], fn locale ->
        day = Date.format_fields(ships, locale, DateFields"MMMMEEEEd")
        month = Date.format_fields(ships, locale, DateFields"yMMM")
        io.print("${locale}: ${day} | ${month}")
    end)
end
```
<!-- expect
en-US: Tuesday, October 20 | Oct 2026
de: Dienstag, 20. Oktober | Okt. 2026
-->

The skeleton is a `DateFields` for a `Date`, a `TimeFields` for a `Time`,
and a `DateTimeFields` for both. The compiler checks its letters, so a time
field in a `DateFields` is an error.

## Durations and relative time

`TimeUnit.format_relative` writes a time relative to now: "in 3 days", or
"yesterday" when the language has a word for it. `Duration.format` writes a
length of time:

```nomi-run
import
    std::calendar.TimeUnit
    std::duration.Duration
    std::io
end

fn main()
    Iter.each([Locale"en-US", Locale"pl"], fn locale ->
        io.print(TimeUnit.format_relative(-1, locale, .Day))
        io.print(TimeUnit.format_relative(3, locale, .Day))
        io.print(Duration.format(Duration.minutes(90), locale))
    end)
end
```
<!-- expect
yesterday
in 3 days
1 hour, 30 minutes
wczoraj
za 3 dni
1 godzina i 30 minut
-->

`width: .Narrow` writes the duration as `1h 30m`.

## Lists

`String.join_list` joins a list of strings the way the reader's language
joins them:

```nomi-run
import std::io

fn main()
    watching = ["Anna", "Ben", "Chloé"]

    Iter.each([Locale"en-US", Locale"en-GB", Locale"pl"], fn locale ->
        io.print("${locale}: ${String.join_list(watching, locale)}")
    end)

    dbg String.join_list(["S", "M", "L"], Locale"en-US", style: .Or)
end
```
<!-- expect
en-US: Anna, Ben, and Chloé
en-GB: Anna, Ben and Chloé
pl: Anna, Ben i Chloé
dbg line 10: String.join_list(["S", "M", "L"], Locale"en-US", style: .Or) = "S, M, or L"
-->

American English puts a comma before "and", and British English doesn't.
`style:` takes a [`ListStyle`](/reference/strings/#enum-liststyle): `And`,
the default, `Or`, or `Unit` for the parts of one amount, such as `2 lb, 3
oz`.

## Reading what people type

When a reader types a quantity, a price or a date, read it with `parse_in`
and the same locale you used to show it to them. The locale matters:
`1.200` means twelve hundred in German but one point two in English.

```nomi-run
fn main()
    dbg Int.parse_in("1.200", Locale"de")
    dbg Int.parse_in("1200", Locale"de")
    dbg Decimal.parse_in("49,90", Locale"de")
    dbg Int.parse_in("1.200", Locale"en-US")
    dbg Int.parse_in(" 3 ", Locale"en-US")
    dbg Int.parse_in(" 3 ", Locale"en-US", lenient: True)
end
```
<!-- expect
dbg line 2: Int.parse_in("1.200", Locale"de") = Ok(1200)
dbg line 3: Int.parse_in("1200", Locale"de") = Ok(1200)
dbg line 4: Decimal.parse_in("49,90", Locale"de") = Ok(49.90d)
dbg line 5: Int.parse_in("1.200", Locale"en-US") = Err(Unexpected{at: 1, text: "."})
dbg line 6: Int.parse_in(" 3 ", Locale"en-US") = Err(Unexpected{at: 0, text: " "})
dbg line 7: Int.parse_in(" 3 ", Locale"en-US", lenient: True) = Ok(3)
-->

By default `parse_in` takes the digits, with or without the locale's
separators, and nothing around them. Its error says what it found and where:
`at` counts characters from the start of the text. `lenient: True` accepts
more, such as spaces around the number.
[`Int.parse_in`](/reference/int/#intparse_in) lists what each way takes.

`Money.parse_in` reads a [price](/money/#reading-what-people-type) the same
way. `Date.parse_in` reads a date written in a locale's style, `.Short`
unless you pass another:

```nomi-run
import std::calendar.Date

fn main()
    us = Locale"en-US"

    dbg Date.parse_in("10/20/26", us)
    dbg Date.parse_in("10/20/2026", us, lenient: True)
    dbg Date.parse_in("2/31/26", us)
    dbg Date.parse_in("Oct 20, 2026", us, style: .Medium)
end
```
<!-- expect
dbg line 6: Date.parse_in("10/20/26", us) = Ok(2026-10-20)
dbg line 7: Date.parse_in("10/20/2026", us, lenient: True) = Ok(2026-10-20)
dbg line 8: Date.parse_in("2/31/26", us) = Err(InvalidValue("month 2 of 2026 has no day 31"))
dbg line 9: Date.parse_in("Oct 20, 2026", us, style: .Medium) = Ok(2026-10-20)
-->

American English writes the year with two digits in a short date, so a
four-digit year needs `lenient: True`. A date that doesn't exist, such as
February 31, is an error.

## The reader's locale

The examples so far wrote each locale in the program. A real program learns
the reader's locale while it runs.

### Reading a locale from text

`Locale.parse` reads a language tag, such as one in a web address.
`Locale.from_posix` reads the spelling of the `LANG` environment variable on
Linux and macOS:

```nomi-run
fn main()
    dbg Locale.parse("EN-us")
    dbg Locale.parse("pt_BR")
    dbg Locale.from_posix("pl_PL.UTF-8")
    dbg Locale.fallbacks(Locale"es-MX")
end
```
<!-- expect
dbg line 2: Locale.parse("EN-us") = Ok(Locale"en-US")
dbg line 3: Locale.parse("pt_BR") = Err(Underscore{suggestion: "pt-BR"})
dbg line 4: Locale.from_posix("pl_PL.UTF-8") = Ok(Locale"pl-PL")
dbg line 5: Locale.fallbacks(Locale"es-MX") = [Locale"es-MX", Locale"es-419", Locale"es"]
-->

When Nomi has no rules for a locale, it uses the nearest one that it has.
`Locale.fallbacks` shows the order it tries. Mexican Spanish (`es-MX`) falls
back to Latin American Spanish (`es-419`), then to Spanish (`es`).

### Picking the reader's locale

A browser tells each website which languages its reader prefers, best first,
and a site has pages in only a few languages. `Locale.negotiate` picks the
one that suits the reader best, or a default when none comes close:

```nomi-run
once shop = [Locale"en", Locale"de", Locale"pl", Locale"pt"]

fn main()
    dbg page_locale([Locale"pt-BR", Locale"en-US"])
    dbg page_locale([Locale"de-AT"])
    dbg page_locale([Locale"ja", Locale"pl"])
    dbg page_locale([Locale"ja"])
end

fn page_locale(wanted: List<Locale>) -> Locale
    Locale.negotiate(wanted, shop, Locale"en")
end
```
<!-- expect
dbg line 4: page_locale([Locale"pt-BR", Locale"en-US"]) = Locale"pt"
dbg line 5: page_locale([Locale"de-AT"]) = Locale"de"
dbg line 6: page_locale([Locale"ja", Locale"pl"]) = Locale"pl"
dbg line 7: page_locale([Locale"ja"]) = Locale"en"
-->

A reader from Brazil gets Portuguese, and a reader from Austria gets German.
The third reader wants Japanese first. The shop has no Japanese, so they get
their second choice, Polish.

### Where the locale lives

A program usually keeps the reader's locale in an
[app field](/app-fields/). `boot` sets a default, and the code that handles
one request replaces it with a `with` line, which lasts until the request is
done. Std's format functions don't read the field, so pass `App.locale` to
them, as `cart_total` does:

```nomi-run
import std::io

struct App
    locale: Locale
end

fn boot(_startup: Startup) -> Result<App, String>
    Ok(App{locale: Locale"en"})
end

fn main()
    io.print(cart_total(1299.50d))
    show_cart(Locale"de")
end

fn show_cart(reader: Locale)
    with App.locale = reader
    io.print(cart_total(1299.50d))
end

fn cart_total(total: Decimal) -> String
    Decimal.format(total, App.locale)
end
```
<!-- expect
1,299.50
1.299,50
-->

A library can't see your app fields, so a library function that writes text
for people takes a `Locale` argument.

## Sorting and case

`Iter.sort` puts strings in the order of their bytes, which is no language's
order: every name that starts with an accented letter comes after `Z`. Each
language also has its own alphabet. German puts `Ä` with `A`, Swedish puts
`Å`, `Ä` and `Ö` after `Z`, and Polish puts `Ś` after `S` and `Ż` after `Z`.

A [`Collator`](/reference/collation/) compares strings the way readers of
one language order them. Make one for the locale, then sort with its
`compare`:

```nomi-run
import
    std::collation.Collator
    std::io
end

fn main()
    customers = ["Zorn", "Żak", "Śliwa", "Sowa", "Öberg", "Abel", "Åberg", "Ärlig"]

    Iter.each([Locale"de", Locale"sv", Locale"pl"], fn locale ->
        by_name = Collator.new(locale)
        sorted = Iter.sort_with(customers, fn a, b -> Collator.compare(by_name, a, b))
        io.print("${locale}: ${String.join(sorted, ", ")}")
    end)

    io.print("bytes: ${String.join(Iter.sort(customers), ", ")}")
end
```
<!-- expect
de: Abel, Åberg, Ärlig, Öberg, Śliwa, Sowa, Żak, Zorn
sv: Abel, Śliwa, Sowa, Żak, Zorn, Åberg, Ärlig, Öberg
pl: Abel, Åberg, Ärlig, Öberg, Sowa, Śliwa, Zorn, Żak
bytes: Abel, Sowa, Zorn, Ärlig, Åberg, Öberg, Śliwa, Żak
-->

In German, `Śliwa` sorts as if it were `Sliwa`, so it comes before `Sowa`.
In Polish, it comes after. `Collator.new` takes
[options](/reference/collation/), such as `numeric: True`, which puts
`order-9` before `order-10`.

Upper and lower case depend on the language too. Turkish writes the capital
of `i` as `İ`, so `String.uppercase_in("istanbul", Locale"tr")` is
`İSTANBUL`. `String.uppercase` follows one rule for every language. To match
text without regard to case, compare the results of `String.fold_case`.

## `Localize`

A type can describe itself in two ways. [`Display`](/reference/display/)
gives text that is the same for everyone, used by `"${...}"` and in logs.
[`Localize`](/reference/localize/#interface-localize) gives text for a
reader in a given locale. Its one function is `localize(value, locale)`.
`Int`, `Float`, `Decimal`, `Money`, `Duration` and the calendar types
implement it with their `format` function, and a `String` gives itself
back. Give your own type both when it is shown to programs and to people:

```nomi-run
import
    std::io
    std::localize.Localize
end

struct Weight
    grams: Int
end

impl Display for Weight
    fn to_string(w: Weight) -> String
        "${w.grams}g"
    end
end

impl Localize for Weight
    fn localize(w: Weight, locale: Locale) -> String
        kilograms = Int.to_decimal(w.grams) / 1000d
        "${Decimal.format(kilograms, locale)} kg"
    end
end

fn main()
    parcel = Weight{grams: 1250}

    io.print("order-1042,${parcel}")
    io.print("en-US: ships at ${Localize.localize(parcel, Locale"en-US")}")
    io.print("de: ships at ${Localize.localize(parcel, Locale"de")}")
end
```
<!-- expect
order-1042,1250g
en-US: ships at 1.25 kg
de: ships at 1,25 kg
-->

The first line is a CSV row for another program, so it uses `Display`. The
other two are for people, so they use `Localize` with each reader's locale.

[Translating Text](/translating-text/) is next. It translates whole
sentences, and uses `Localize` to put values into them.
