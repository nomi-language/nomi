---
title: Nomi Lang
description: A friendly, statically typed language that catches mistakes before your program runs.
# The splash template gives the home page the whole width: no sidebar and no
# table of contents. Every other page keeps both, with Home first in the
# sidebar.
template: splash
# The tab would read "Nomi Lang | Nomi Lang": the page's title and the site's
# are the same words.
head:
  - tag: title
    content: Nomi Lang
next: false
prev: false
# The wordmark carries the NAME, so the <h1> carries the PITCH rather than
# repeating it: a mark reading "NOMI" above a heading reading "Nomi Lang" is
# the same word twice. `title` above still supplies the browser tab, the
# sidebar label and the image's alt text, so the name is not lost anywhere
# the mark cannot be seen.
hero:
  title: "A friendly language that catches mistakes before your program runs."
  tagline: 'No runtime errors, and effects you can check.'
  image:
    alt: Nomi Lang
    light: ../../assets/nomi-wordmark.svg
    dark: ../../assets/nomi-wordmark-dark.svg
  # The Language Tour for a reader who programs already, Coming from… for
  # one who knows another language well, Learn Programming, the book, for
  # one who has never programmed. "Pick your way in" below has the same
  # three in the same order, and says who each is for.
  actions:
    - text: Language Tour
      link: /tour/
      variant: secondary
    - text: Coming from…
      link: /coming-from/
      variant: secondary
    - text: Learn Programming
      link: /book/
      variant: secondary
---

<!-- The home page's sections are plain HTML around Markdown, styled in
tour.css under "Home page". A blank line after each opening tag lets the
Markdown inside it render, the live example included. -->

<!-- The install box under the hero's buttons: a tab group as
crates/nomi-docgen writes one for docs/install.md's first step, with
the same key, so a system chosen here is chosen there too. -->

<div class="nomi-home-install">

<div class="nomi-tabgroup" data-tabs="os">

<div class="nomi-tabpanel" data-tab="macOS">

<p class="nomi-tablabel">macOS</p>

```console
$ curl -fsSL https://nomi-lang.org/install.sh | sh
```

</div>

<div class="nomi-tabpanel" data-tab="Linux">

<p class="nomi-tablabel">Linux</p>

```console
$ curl -fsSL https://nomi-lang.org/install.sh | sh
```

</div>

<div class="nomi-tabpanel" data-tab="Windows">

<p class="nomi-tablabel">Windows</p>

```console
PS> irm https://nomi-lang.org/install.ps1 | iex
```

</div>

</div>

<p class="nomi-home-install-more"><a href="/tooling/install/">More ways to install</a></p>

</div>

<div class="nomi-home-waves" aria-hidden="true"><span></span><span></span><span></span></div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Reads in order</p>

## Data flows down the page

Nomi is written to be read, by a person or by a coding agent. A pipe passes
a value to the next step, so the code reads in the order it runs. The steps
are lazy: nothing is computed until `Iter.sum` asks for it, and no list is
built in between.

Values never change: `{..order, paid: True}` makes a new order and leaves
`cart` as it was.

You can edit most examples on this site. Change one and it runs in your
browser.

</div>

```nomi-run
struct Order
    price: Int
    paid:  Bool
end

fn main()
    cart = [
        Order{price: 4, paid: True},
        Order{price: 9, paid: False},
    ]

    settled =
        cart
        |> Iter.map(fn order -> {..order, paid: True})
        |> Iter.to_list()

    dbg total_paid(cart)
    dbg total_paid(settled)
end

fn total_paid(orders: List<Order>) -> Int
    orders
    |> Iter.filter(fn order -> order.paid)
    |> Iter.map(fn order -> order.price)
    |> Iter.sum()
end
```
<!-- expect
dbg line 17: total_paid(cart) = 4
dbg line 18: total_paid(settled) = 13
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Control flow</p>

## Early exits, nothing mutable

`return`, `break` and `continue` work as they do in a language with
loops, and no value ever changes.

In a callback, [`continue` skips an element and `break` stops the
iteration](/tour/iteration-and-loops/#break-and-continue-in-iter-callbacks),
keeping the total so far. `return` leaves a function early.

</div>

```nomi-run
fn main()
    prices = [30, 0, 50, 40, 20]

    // Skip free items; stop before the total passes 100.
    spent = Iter.reduce(prices, 0, fn total, price ->
        if price == 0 then continue
        if total + price > 100 then break
        total + price
    end)

    dbg spent
    dbg label(0)
    dbg label(250)
end

fn label(price: Int) -> String
    if price == 0 then return "free"
    if price > 100 then return "expensive"

    "fair"
end
```
<!-- expect
dbg line 11: spent = 80
dbg line 12: label(0) = "free"
dbg line 13: label(250) = "expensive"
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Tests</p>

## Tests beside the code

A `//!` line above a function is a
[test attached to it](/tour/testing/#attached-tests), and it doubles as an
example of how to call it. A longer test is a
[`test` block](/tour/testing/) in the same file.

`nomi test` runs both. A test with no effects is
[not run again](/tooling/running-tests/#unchanged-tests) until the code it
reaches changes.

</div>

```nomi-run
//! assert initials("Ada Lovelace") == "AL"
//
fn initials(name: String) -> String
    name
    |> String.split(" ")
    |> Iter.map(fn word -> String.slice(word, 0, 1))
    |> String.join("")
end

test "one word gives one letter"
    assert initials("Ada") == "A"
end
```
<!-- expect
ok initials //! test line 1
ok one word gives one letter
test result: ok. 2 passed, 0 failed
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Pattern matching</p>

## Match on shape, miss nothing

A [`case`](/tour/pattern-matching/) takes a value apart by its shape: `.Card`
binds the text it carries, and `when` adds a condition to an arm.

It also has to cover every possibility. This one forgets `Cash`, so Nomi
won't run the program and says what is missing. Add the arm and it runs.

There is no null and there are no exceptions. A lookup that can miss gives
back an
[`Option`](/tour/pattern-matching/#optiont-and-resultt-e), and a call that can
fail gives back a [`Result`](/tour/pattern-matching/#optiont-and-resultt-e),
so both outcomes are cases you have to cover. The tour lists
[what can still stop a program](/tour/runtime-failures/#where-a-run-can-still-stop).

</div>

```nomi-run error
enum Payment
    Card String
    Transfer (String, Int)
    Cash
end

fn main()
    dbg describe(.Card("4242"))
    dbg describe(.Transfer("Acme", 5))
end

fn describe(payment: Payment) -> String
    case payment
        .Card(last4)                        -> "card ${last4}"
        .Transfer(bank, days) when days > 2 -> "slow: ${bank}"
        .Transfer(bank, _)                  -> "from ${bank}"
    end
end
```
<!-- expect
main.nomi:13:5: non-exhaustive case on Payment: missing Cash
main.nomi:13:5: help: add an arm for each missing variant, or a `_` arm
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Types with rules</p>

## A type can carry its rule

A [`subtype`](/tour/validated-types-and-subtypes/#subtypes) is the values of another
type that a rule allows. A literal is checked when the program compiles:
change `8080` to `0` and it won't run. A value known only when the program
runs, such as text a user typed, goes through `option_from`, which gives back
an `Option`.

Nomi comes with `PositiveInt`, `NonZeroInt`, `NonEmptyString`,
`NonEmptyList` and more, and the library uses them. `/` takes a divisor
that cannot be zero, so `share` needs no check of its own.

</div>

```nomi-run
subtype Port Int
    when fn p -> p >= 1 and p <= 65535
end

fn main()
    dbg serve(8080)
    dbg port_from("70000")
    dbg share(120, 4)
end

fn serve(port: Port) -> String
    "listening on ${port}"
end

fn port_from(text: String) -> Option<Port>
    text |> String.to_int() |> Option.flat_map(Port.option_from)
end

fn share(total: Int, people: PositiveInt) -> Int
    total / people
end
```
<!-- expect
dbg line 6: serve(8080) = "listening on 8080"
dbg line 7: port_from("70000") = None
dbg line 8: share(120, 4) = 30
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">App fields</p>

## One place wires the program

[`boot`](/tour/app-fields/) builds one value that holds what the program needs
everywhere: settings, a database, a logger. The struct's name is yours;
here it is `Shop`. Any function reads a field as `Shop.tax_percent`. The
compiler passes the value along, so you don't hand it down through every
caller.

App fields are arguments, [not globals](/tour/app-fields/#app-fields-are-not-globals),
and nothing is assigned. `with` gives the rest of its block, and the
functions it calls, a value of its own. Nothing outside the block sees it,
and the earlier value is back when the block ends. That is how a
[test swaps a real service for a fake](/tour/app-fields/#testing-code-that-reads-app-fields),
with no mocking library.

</div>

```nomi-run
struct Shop
    tax_percent: Int
    currency:    String
end

fn boot(_startup: Startup) -> Result<Shop, String>
    Ok(Shop{tax_percent: 8, currency: "USD"})
end

fn main()
    dbg price_tag(200)

    with Shop.tax_percent = 20
    dbg price_tag(200)
end

fn price_tag(price: Int) -> String
    total = price + price * Shop.tax_percent / 100

    "${total} ${Shop.currency}"
end
```
<!-- expect
dbg line 11: price_tag(200) = "216 USD"
dbg line 14: price_tag(200) = "240 USD"
-->

</div>

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Effects</p>

## It knows what is pure

The compiler knows which functions only compute and which can touch files,
the network or the clock. This project's `nomi.toml` allows output and
nothing else, so the file read in `saved_rate` is a compile error.

A call that can do more than compute is drawn bold, here and in your
editor, and hovering it says which effects it has. `discount` stays plain:
it only computes.

The same knowledge lets `nomi test`
[skip pure tests whose code did not change](/tooling/running-tests/#unchanged-tests),
and lets a project
[hold a dependency to no effects](/tour/effects/#what-a-dependency-may-do).
[Effects](/tour/effects/) in the tour has the rest.

</div>

```nomi-run error
// FILE: main.nomi
import
    std::fs
    std::io
end

fn main()
    io.print("${discount(200, True)} ${saved_rate()}")
end

fn discount(price: Int, loyal: Bool) -> Int
    if loyal then price * 9 / 10 else price
end

fn saved_rate() -> String
    "rate.txt"
    |> fs.read_text()
    |> Result.with_default("0")
    |> String.trim()
end

// FILE: nomi.toml
[package]
name = "pricing"
entry_points = ["main"]

[effects.self]
effects = ["std::io"]
```
<!-- expect
main.nomi:16:8: this package's own code has the effect std::fs, and [effects.self] allows it only std::io
main.nomi:16:8: help: reached from `main`; `main` calls `saved_rate`
main.nomi:16:8: help: add "std::fs" to effects under [effects.self] in nomi.toml, or remove the call
-->

</div>

<div class="nomi-home-section">

<p class="nomi-home-kicker">The rest</p>

## At a glance

Nomi is for web services and command-line tools. It manages memory for you,
runs on its own virtual machine, and comes with a
[standard library](/std/) that covers HTTP, SQL, JSON, dates and
money.

<div class="nomi-home-features">
<div class="nomi-home-feature">
<h3>Types that stay out of the way</h3>
<p><a href="/tour/functions-and-lambdas/">Functions</a> and type declarations state their types, and bindings are inferred. <a href="/tour/interfaces-and-dispatch/">Interfaces</a>, <a href="/tour/generics/">generics</a>, <a href="/tour/structs-enums-distinct/#tuples">tuples</a>, <a href="/tour/structs-enums-distinct/">distinct types</a>, and <a href="/tour/typed-literals/">typed literals</a> such as <code>Url"…"</code>, checked before the program runs.</p>
</div>
<div class="nomi-home-feature">
<h3>One file to ship</h3>
<p><code>nomi build</code> writes one executable that needs nothing installed, for your platform or another.</p>
</div>
<div class="nomi-home-feature">
<h3>Tools that come with it</h3>
<p><a href="/tooling/formatting/"><code>nomi fmt</code></a> lays every file out one way, with no settings to argue over. A language server, a <a href="/tooling/editors-and-debugger/#debugging">debugger</a> and a REPL are built in. So is <a href="/tooling/editors-and-debugger/#coding-agents-nomi-mcp"><code>nomi mcp</code></a>, which gives a coding agent the compiler as tools.</p>
</div>
</div>

</div>

<div class="nomi-home-section">

<p class="nomi-home-kicker">Where to start</p>

## Pick your way in

<div class="nomi-home-paths">
<a class="nomi-home-path" href="/tour/">
<span class="nomi-home-path-for">You program already</span>
<span class="nomi-home-path-name">Language Tour</span>
<span class="nomi-home-path-what">The whole language, a chapter at a time, every example runnable.</span>
</a>
<a class="nomi-home-path" href="/coming-from/">
<span class="nomi-home-path-for">You know a language well</span>
<span class="nomi-home-path-name">Coming from…</span>
<span class="nomi-home-path-what">Rust, Go, Elixir, TypeScript, Python, Kotlin, Swift or Ruby, mapped onto Nomi.</span>
</a>
<a class="nomi-home-path" href="/book/">
<span class="nomi-home-path-for">You have never programmed</span>
<span class="nomi-home-path-name">Learn Programming</span>
<span class="nomi-home-path-what">A book from the very beginning. Every chapter has programs you run and change in the page, and over the book you build one game.</span>
</a>
</div>

<p class="nomi-home-aside"><a href="/tooling/install/">Install Nomi</a> to run it on your own machine. The source is on <a href="https://github.com/nomi-language/nomi">GitHub</a>. Working with an AI agent? Give it the <a href="/cheat-sheet/">cheat sheet</a> or <a href="https://nomi-lang.org/llms-full.txt">llms-full.txt</a>.</p>

</div>
