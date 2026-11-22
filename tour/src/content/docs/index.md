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
  tagline: "Statically typed, with values that never change. No null, no exceptions, no forgotten case."
  image:
    alt: Nomi Lang
    light: ../../assets/nomi-wordmark.svg
    dark: ../../assets/nomi-wordmark-dark.svg
  # One way in here; "Pick your way in" below holds all three, one per
  # reader. Install is for a reader already convinced.
  actions:
    - text: First Steps
      link: /learn/values/
      variant: primary
    - text: Install
      link: /tooling/install/
      variant: minimal
---

<!-- The home page's sections are plain HTML around Markdown, styled in
tour.css under "Home page". A blank line after each opening tag lets the
Markdown inside it render, the live example included. -->

<div class="nomi-home-showcase">

<div class="nomi-home-showcase-text">

<p class="nomi-home-kicker">Try it</p>

## A missing case is an error

`Map.get` can't promise an age, since the name might not be in the map, so
it gives back a `Maybe`: `Some(age)` or `None`.

Delete the `None` line, and Nomi won't run the program. It says:

> non-exhaustive case on Maybe: missing None. Add an arm for each missing
> variant, or a `_` arm.

The `//!` line above `age_of` is a test attached to it, and the last lines
of the output are its report.

You can edit most examples on this site. Change one and it runs in your
browser.

</div>

```nomi-run
//! assert age_of("Bo") == "Bo is 7"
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
dbg line 12: age_of("Ada") = "Ada is 36"
dbg line 13: age_of("Cy") = "no age for Cy"
ok age_of //! test line 1
test result: ok. 1 passed, 0 failed
-->

</div>

<div class="nomi-home-section">

<p class="nomi-home-kicker">The language</p>

## At a glance

Nomi is for web services and command-line tools. It is garbage collected
and runs on its own virtual machine.

<div class="nomi-home-features">
<div class="nomi-home-feature">
<h3>It knows what is pure</h3>
<p>The compiler knows which functions only compute and which can touch files, the network or the clock. <code>nomi test</code> <a href="/tooling/running-tests/#unchanged-tests">skips pure tests whose code did not change</a>, and <code>nomi.toml</code> can <a href="/modules-and-imports/#the-effects-a-project-may-have">hold a dependency to no effects</a>.</p>
</div>
<div class="nomi-home-feature">
<h3>No surprises at run time</h3>
<p>No null. A lookup that can miss gives back a <code>Maybe</code>, a <code>case</code> has to cover every possibility, and <code>/</code> won't divide by an Int that might be zero. <a href="/pattern-matching/#what-can-fail-at-run-time">What can still stop a program</a>.</p>
</div>
<div class="nomi-home-feature">
<h3>One file to ship</h3>
<p><code>nomi build</code> writes one executable that needs nothing installed, for your platform or another.</p>
</div>
<div class="nomi-home-feature">
<h3>Tests beside the code</h3>
<p>An <a href="/testing/#attached-tests">attached test</a> is a <code>//!</code> line above the function it checks, like the one in the example above. Longer tests go in <code>test</code> blocks in the same file, and <code>nomi test</code> runs both.</p>
</div>
<div class="nomi-home-feature">
<h3>A web service out of the box</h3>
<p>An <a href="/http/">HTTP server</a> with typed routes and checked HTML templates, <a href="/databases/">SQL checked against your schema</a>, <a href="/background-work/">background jobs</a>, and <a href="/reference/">the rest of the library</a>.</p>
</div>
<div class="nomi-home-feature">
<h3>Tools that come with it</h3>
<p><a href="/tooling/formatting/"><code>nomi fmt</code></a> lays every file out one way, with no settings to argue over. A language server, a <a href="/tooling/editors-and-debugger/#debugging">debugger</a>, a REPL and an <a href="/tooling/editors-and-debugger/#coding-agents-nomi-mcp">MCP server for coding agents</a> are built in.</p>
</div>
</div>

</div>

<div class="nomi-home-section">

<p class="nomi-home-kicker">Where to start</p>

## Pick your way in

<div class="nomi-home-paths">
<a class="nomi-home-path is-primary" href="/learn/values/">
<span class="nomi-home-path-for">New to programming, or to types</span>
<span class="nomi-home-path-name">First Steps</span>
<span class="nomi-home-path-what">Seventeen short lessons from the very start, each with a task you check in the page. Good too if types, values that never change or <code>Maybe</code> are new to you.</span>
</a>
<a class="nomi-home-path" href="/introduction/">
<span class="nomi-home-path-for">You program already</span>
<span class="nomi-home-path-name">Language Tour</span>
<span class="nomi-home-path-what">The whole language, a chapter at a time, every example runnable.</span>
</a>
<a class="nomi-home-path" href="/coming-from/">
<span class="nomi-home-path-for">You know a language well</span>
<span class="nomi-home-path-name">Coming from…</span>
<span class="nomi-home-path-what">Rust, Go, Elixir, TypeScript, Python, Kotlin, Swift or Ruby, mapped onto Nomi.</span>
</a>
</div>

<p class="nomi-home-aside"><a href="/tooling/install/">Install Nomi</a> to run it on your own machine. The source is on <a href="https://github.com/nomi-language/nomi">GitHub</a>. Working with an AI agent? Give it the <a href="/cheat-sheet/">cheat sheet</a> or <a href="/llms-full.txt">llms-full.txt</a>.</p>

</div>

<div class="nomi-home-section">

:::note[Design Status]
Nomi is very early. This site is the main place to try the language while the
design is still being worked out. Expressions, types, pattern matching,
imports, interfaces, derives, tests, collections and control flow are the most
used and tested parts. Concurrency and module management are newer.
:::

</div>
