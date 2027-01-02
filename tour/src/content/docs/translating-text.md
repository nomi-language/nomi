---
title: "Translating Text"
description: "Declare the text people read as phrases, translate it in catalogs the compiler checks, and let each language choose its own plural forms and words."
---

A **phrase** is text for people. You write it once in the program's own
language, and each other language gets a translation in a file beside the
code. The compiler checks that no translation is missing or out of date.

## Declaring a phrase

A `phrase` declaration has a name, parameters and its text in backticks.
Inside the text, `{$name}` is the parameter `name`. This example is a project
of four files, one to a tab, and translates its phrase into Polish:

```nomi-run
// FILE: main.nomi
import
    std::io
    shop
end

fn main()
    hello = shop.greeting("Anna")
    io.print(Phrase.format(hello, Locale"en"))
    io.print(Phrase.format(hello, Locale"pl"))
end

// FILE: shop.nomi
/// Shown at the top of the page after signing in.
phrase greeting(name: String) `Welcome back, {$name}`

// FILE: locales/pl/shop.toml
[greeting]
source = '''Welcome back, {$name}'''
text = '''Witaj ponownie, {$name}'''

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Welcome back, Anna
Witaj ponownie, Anna
-->

`shop.greeting("Anna")` makes no text yet. It makes a
[`Phrase`](/reference/phrase/), which holds the phrase and its arguments, and
`Phrase.format` writes it in a locale. So a function can return a `Phrase`
without knowing who will read it.

The text is written in
[MessageFormat 2](https://www.unicode.org/reports/tr35/tr35-messageFormat.html),
a Unicode standard for translatable text, which translators' tools read too.

## Catalogs

A **catalog** is a TOML file that holds one locale's translations of one Nomi
file. The Polish for `shop.nomi` is in `locales/pl/shop.toml`, and the Polish
for `orders/cart.nomi` would be in `locales/pl/orders/cart.toml`. Each phrase
is a table with two strings:

- `text` is the translation.
- `source` is the English text that was translated. It lets the compiler tell
  when the English has changed since.

`[i18n]` in `nomi.toml` lists the program's locales. Formatting a phrase for a
locale near a listed one uses the listed one, so `pl-PL` shows the Polish. A
locale with no listed relative shows the English. The
[`[i18n]` reference](/tooling/projects/#i18n) has the other settings, such as a
source language other than English and a locale whose translation is still
being written.

## Plural forms

"3 items" is "3 produkty" in Polish, and "5 items" is "5 produktów". A text
that changes with a number has a `.match`:

```nomi-run
// FILE: main.nomi
import
    std::io
    cart
end

fn main()
    Iter.each([1, 2, 5, 22], fn n ->
        badge = cart.cart_count(n)
        en = Phrase.format(badge, Locale"en")
        pl = Phrase.format(badge, Locale"pl")
        io.print("${en} | ${pl}")
    end)
end

// FILE: cart.nomi
/// The cart badge, such as "3 items in your cart".
phrase cart_count(count: Int) `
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
[package]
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

- `.input {$count :integer}` says how to read `$count`, as a whole number.
  `:integer` is a **function**, MessageFormat's word for what turns a value
  into text.
- `.match $count` chooses one of the lines below it. Each line is an **arm**:
  a key, such as `one`, then its text in `{{...}}`.
- `*` matches anything no other key matches. Every `.match` must have one.

The keys are **plural categories**. CLDR, the source of Nomi's locale data,
says which numbers take which category in each language. The size of the
number doesn't decide it: in Polish, 22 takes the same form as 2.

| Category | English | Polish |
|---|---|---|
| `one` | 1 | 1 |
| `few` | | 2 to 4, 22 to 24, 32 to 34, ... |
| `many` | | 0, 5 to 21, 25 to 31, ... |
| `other` (`*`) | everything else | fractions, such as 1.5 |

The Polish text has an arm for `*`, as every `.match` does, though no `Int`
is a fraction. A `Decimal` can be a count as well. A `Float` can't, since
English says "1 item" but "1.0 items", and a `Float` doesn't keep its digits.

Write the phrase as one line, and the editor's refactor **Add plural forms**
writes the `.input`, the `.match` and the arms your language needs.

## What the compiler checks

The compiler reads the catalogs with the program and holds each
translation to its phrase. A Polish `cart_count` with no `few` arm gives this
error:

```console
error: pl: `cart_count` has no `few` arm; 2, 3 and 4 select `few` in Polish
  --> locales/pl/cart.toml:10:8
   |
10 | .match $count
   |        ^^^^^^
```

A phrase with no Polish entry is an error too, and so is an entry with no
phrase, or a text that names a parameter the phrase doesn't have. The editor's
quick fixes add what is missing, ready to translate. The spec has
[every check](/spec/typed-literals-and-keyword-declarations/#what-the-compiler-checks).

### When the English changes

When the English changes, the translation may say the wrong thing. The
catalog's `source` still holds the old text, so the compiler shows both:

```console
error: pl: `greeting` was translated from an older English text
  was: Welcome back, {$name}
  now: Hello again, {$name}
 --> locales/pl/shop.toml:2:1
  |
2 | source = '''Welcome back, {$name}'''
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  = help: update the translation, then accept it with the quick fix or `nomi phrases accept pl greeting`
```

Once the translator has updated the Polish, this records the new English as
its `source`, and the error goes away:

```console
$ nomi phrases accept pl greeting
```

## Choosing words by an enum

A `.match` can choose by an enum as well. `:string` reads the value as its
variant's name, and the `.match` needs an arm for every variant, and `*`:

```nomi
enum Status
    Pending
    Shipped
end

/// Where the customer's order is.
phrase order_status(status: Status) `
    .input {$status :string}
    .match $status
    Pending {{Your order is waiting to ship}}
    Shipped {{Your order is on its way}}
    * {{Your order is on its way}}
    `
```

## Lists, and phrases inside phrases

`:nomi:list` joins a `List<String>` the way the reader's language
[joins a list](/locales-and-formatting/#lists), and lets `.match` choose by
how many items there are. So the verb can agree with the number of people. It
is one of Nomi's own functions, whose names start with `nomi:`.

A placeholder with no function, such as `{$name}`, writes any value whose
type has [`Localize`](/locales-and-formatting/#localize). A `Phrase` has it
too, so one phrase can hold another, here `{$news}`:

```nomi-run
// FILE: main.nomi
import
    std::io
    shop
end

fn main()
    alone = shop.watching(["Anna"])
    group = shop.watching(["Anna", "Ben", "Chloé"])

    Iter.each([Locale"en", Locale"pl"], fn locale ->
        io.print(Phrase.format(alone, locale))
        io.print(Phrase.format(shop.greeting("Dana", group), locale))
    end)
end

// FILE: shop.nomi
/// Other shoppers looking at the same item.
phrase watching(people: List<String>) `
    .input {$people :nomi:list}
    .match $people
    one {{{$people} is watching this item}}
    * {{{$people} are watching this item}}
    `

/// A greeting before a piece of news.
phrase greeting(name: String, news: Phrase) `Hi {$name}: {$news}`

// FILE: locales/pl/shop.toml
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
source = '''Hi {$name}: {$news}'''
text = '''Cześć {$name}: {$news}'''

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Anna is watching this item
Hi Dana: Anna, Ben, and Chloé are watching this item
Anna ogląda ten produkt
Cześć Dana: Anna, Ben i Chloé oglądają ten produkt
-->

## Prices and dates in phrases

`{$total :currency}` writes a `Money` as `Money.format` does, and `:date`,
`:time` and `:datetime` write dates and times. `:datetime` takes the fields to
show:

```nomi-run
// FILE: main.nomi
import
    std::calendar.Date
    std::io
    std::money.Money
    order
end

fn main()
    summary = order.summary(Money"27.35 USD", Date"2026-10-20")
    io.print(Phrase.format(summary, Locale"en"))
    io.print(Phrase.format(summary, Locale"pl"))
end

// FILE: order.nomi
import
    std::calendar.Date
    std::money.Money
end

/// The last line of an order.
phrase summary(total: Money, ships: Date) `
    Total: {$total :currency}, ships {$ships :datetime weekday=long month=long day=numeric}
    `

// FILE: locales/pl/order.toml
[summary]
source = '''Total: {$total :currency}, ships {$ships :datetime weekday=long month=long day=numeric}'''
text = '''Razem: {$total :currency}, wysyłka: {$ships :datetime weekday=long month=long day=numeric}'''

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Total: $27.35, ships Tuesday, October 20
Razem: 27,35 USD, wysyłka: wtorek, 20 października
-->

The [`std::phrase` reference](/reference/phrase/#functions-in-a-text) lists
every function, the types it takes and its options.

## Nouns

When a parcel ships, the shop says "Your book has shipped." In Polish the
words around "book" change with it: "Twoja książka została wysłana", but
"Twój laptop został wysłany". "Your", "has" and "shipped" all follow the
noun's **gender**: "książka" (book) is feminine and "laptop" is masculine.

A `noun` declaration names a thing a phrase can talk about, and its catalog
entry gives the noun's gender and its forms. The translation of a phrase then
chooses an arm by the gender with `:nomi:gender`, and writes the noun with
`:nomi:noun`:

```nomi-run
// FILE: main.nomi
import
    std::io
    shop
end

fn main()
    Iter.each([shop.book, shop.laptop], fn product ->
        shipped = shop.has_shipped(product)
        en = Phrase.format(shipped, Locale"en")
        pl = Phrase.format(shipped, Locale"pl")
        io.print("${en} | ${pl}")
    end)
end

// FILE: shop.nomi
noun book `
    .input {$count :integer}
    .match $count
    one {{book}}
    * {{books}}
    `

noun laptop `
    .input {$count :integer}
    .match $count
    one {{laptop}}
    * {{laptops}}
    `

/// Sent when a parcel leaves the warehouse.
phrase has_shipped(product: Noun) `Your {$product :nomi:noun} has shipped.`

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

[has_shipped]
source = '''Your {$product :nomi:noun} has shipped.'''
text = '''
.input {$product :nomi:gender}
.match $product
feminine {{Twoja {$product :nomi:noun} została wysłana.}}
inanimate {{Twój {$product :nomi:noun} został wysłany.}}
* {{Twoja przesyłka została wysłana.}}
'''

// FILE: nomi.toml
[package]
name = "shop"
entry_points = ["main"]

[i18n]
locales = ["en", "pl"]
```
<!-- expect
Your book has shipped. | Twoja książka została wysłana.
Your laptop has shipped. | Twój laptop został wysłany.
-->

`inanimate` is the Polish masculine for things, and `nominative` the noun's
basic form. A product name read from a database is a `String`, not a `Noun`,
so it goes in a sentence that doesn't need to agree with it. The
[`Noun` reference](/reference/phrase/#struct-noun) covers genders, cases and
what the compiler checks about them.

## What a build carries

A program carries the locale data of only the locales `[i18n]` lists
([A program's locale data](/tooling/building/#a-programs-locale-data)). A
browser build puts only the source locale in the page's first download, so a
page calls `Locale.load` before it shows another
([Locales in the browser](/tooling/building/#locales-in-the-browser)).

[JSON & Dynamic](/json-and-dynamic/) is next. It reads and writes data that
other programs made.
