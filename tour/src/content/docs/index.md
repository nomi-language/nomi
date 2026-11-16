---
title: Nomi Lang
description: A friendly, statically typed language that catches mistakes before your program runs.
# The wordmark carries the NAME, so the <h1> carries the PITCH rather than
# repeating it: a mark reading "NOMI" above a heading reading "Nomi Lang" is
# the same word twice. `title` above still supplies the browser tab, the
# sidebar label and the image's alt text, so the name is not lost anywhere
# the mark cannot be seen.
hero:
  title: "A friendly language that catches mistakes before your program runs."
  tagline: "Statically typed, with values that never change. No null, no unchecked division, no forgotten case: what can still stop a program while it runs is a short, named list."
  image:
    alt: Nomi Lang
    light: ../../assets/nomi-wordmark.svg
    dark: ../../assets/nomi-wordmark-dark.svg
  # The three ways in, one per reader: new to programming, new to Nomi,
  # and coming from a language they know. Install is for a reader already
  # convinced.
  actions:
    - text: First Steps
      link: /learn/values/
      variant: primary
    - text: Language Tour
      link: /introduction/
      variant: secondary
    - text: Coming from…
      link: /coming-from/
      variant: secondary
    - text: Install
      link: /tooling/install/
      variant: minimal
---

Here is a small Nomi program. Every example on this site runs in your
browser, and runs again as you edit it:

```nomi-run
fn age_of(name: String) -> String
    ages = {"Ada" => 36, "Bo" => 7}

    case Map.get(ages, name)
        Some(age) -> "${name} is ${age}"
        None      -> "no age for ${name}"
    end
end

fn main()
    dbg age_of("Ada")
    dbg age_of("Cy")
end
```
<!-- expect
dbg line 11: age_of("Ada") = "Ada is 36"
dbg line 12: age_of("Cy") = "no age for Cy"
-->

`Map.get` can't promise an age, since the name might not be in the map, so
it gives back a `Maybe`: `Some(age)` or `None`. Delete the `None` line and
the program won't run: Nomi says the `case` is missing `None`. Every program
gets that check, before any of it runs.

## Why Nomi

- **No surprises at run time.** There is no null. A lookup that can miss
  gives back a `Maybe`, a `case` must handle every case, and `/` won't
  divide by a whole number that might be zero. What can still stop a
  program is [a short list](/pattern-matching/#what-can-fail-at-run-time),
  most of it asked for in the code with `!` or `todo`.
- **Values never change.** A value you hold can't change behind your back.
  To "change" one, you make a new one.
- **Pipes.** `prices |> Iter.filter(on_sale) |> Iter.sum()` reads in the
  order the steps happen.
- **Tests beside the code.** `test` blocks are ordinary Nomi, next to what
  they test, and `nomi test` runs them.
- **One file to ship.** `nomi build` writes one executable that needs
  nothing installed, for your platform or another, or a web page that runs
  the program in the browser.
- **Go when you need it.** A program can [call Go libraries](/calling-go/)
  for what the standard library doesn't have.

## Where to start

- **[First Steps](/learn/values/)** if you have never programmed: eighteen
  short lessons, each one idea and a small task you check in the page.
- **[Language Tour](/introduction/)** if you program already: the whole
  language, a chapter at a time.
- **[Coming from…](/coming-from/)** if you know a particular language well:
  a page per language on how its ideas look in Nomi.
- **[Install Nomi](/tooling/install/)** to run it on your own machine. The
  source is on [GitHub](https://github.com/nomi-language/nomi).

:::note[Design Status]
Nomi is very early. This site is the main place to try the language while the
design is still being worked out. Expressions, types, pattern matching,
imports, interfaces, derives, tests, collections and control flow are the most
used and tested parts. Concurrency, calling Go, and module management are
newer.
:::
