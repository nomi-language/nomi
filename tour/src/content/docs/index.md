---
title: Nomi Lang
description: A runnable introduction to the Nomi language.
# The wordmark carries the NAME, so the <h1> carries the DESCRIPTION rather than
# repeating it — a mark reading "NOMI" above a heading reading "Nomi Lang" is the
# same word twice. `title` above still supplies the browser tab, the sidebar
# label and the image's alt text, so the name is not lost anywhere the mark
# cannot be seen. The h1 text is this page's own `description`, not new copy.
hero:
  title: A runnable introduction to the Nomi language.
  image:
    alt: Nomi Lang
    light: ../../assets/nomi-wordmark.svg
    dark: ../../assets/nomi-wordmark-dark.svg
  # The three ways in, one per reader: new to programming, new to Nomi,
  # and coming from a language they know.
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
---

Nomi is a statically typed language where every value is immutable. Most
code is written as expressions: `if`, `case` and blocks all produce values.

This site is the language tour and the public reference. You can edit and run
every example in your browser: change this one, and it runs again as you
type.

```nomi-run
fn greet(name: String) -> String
    "Hello, ${name}!"
end

fn main()
    dbg ["Ada", "Grace"] |> Iter.map(greet) |> Iter.to_list()
end
```
<!-- expect
dbg line 6: ["Ada", "Grace"] |> Iter.map(greet) |> Iter.to_list() = ["Hello, Ada!", "Hello, Grace!"]
-->

## Where to start

- **[First Steps](/learn/values/)** if you have never programmed: eighteen
  short lessons, each one idea and a small task you check in the page.
- **[Language Tour](/introduction/)** if you program already:
  the whole language, a chapter at a time, each building on the one before.
- **[Coming from…](/coming-from/)** if you know a particular language well:
  a page per language on how its ideas look in Nomi.

## Nomi at a glance

- **Types checked before it runs.** A mistake such as adding a number to
  a piece of text is caught before any of the program runs.
- **Values never change.** To "change" a value, you make a new one, so a
  value you hold can't change behind your back.
- **Every case handled.** A `case` must cover every shape a value can
  take, and a value that might be missing is a `Maybe`, never a null.
- **Pipes.** `x |> f()` lets data flow from top to bottom, in the order the
  steps happen.
- **Tests built in.** `test` blocks sit beside your code, and `nomi test`
  runs them.

The [Introduction](/introduction/) to the Language Tour has the longer
list.

:::note[Design Status]
Nomi is very early. This site is the main place to try the language while the
design is still being worked out. Expressions, types, pattern matching,
imports, interfaces, derives, tests, collections and control flow are the most
used and tested parts. Concurrency, calling Go, and module management are
newer.
:::
