---
title: "Building & Shipping"
description: "Build a Nomi program into an executable, a web page, or a WebAssembly module another program runs."
---

`nomi run` runs a program while you work on it. When you want to give the
program to someone else, `nomi build` packages it. This page covers each
way to package it, starting with the most common. The tooling reference's
[Building](/tooling/building/) page lists every flag and every file each
build writes.

## Executables

```console
$ nomi build app.nomi                        # writes ./app
$ nomi build app.nomi --target linux/amd64   # for another platform
```

`nomi build` writes one executable file. It needs nothing else installed to
run, because it holds both your program and the [Nomi VM](/introduction/#the-nomi-vm)
that runs it. `--target` builds for another platform.
[Executables](/tooling/building/#executables) lists what `nomi build`
refuses and where it finds the VM for each target.

You can also build the program without the VM:

```console
$ nomi build --no-vm app.nomi                # writes app.nomic
```

`app.nomic` is small, about 1 KB for hello world, because it holds only the
code your program uses. To run it, you need the VM: `nomi-vm app.nomic`, or
`nomi run app.nomic`. `nomi build-vm` writes `nomi-vm` for you.

A `.nomi` file can also run as a script. Make its first line
`#!/usr/bin/env nomi` and make the file executable. Then `./hi.nomi a b`
runs it, the same as `nomi run hi.nomi a b`. [Scripts](/tooling/commands/#scripts-nomi-file)
says how a script finds the files it imports.

## Embedded files

Some programs need files of their own, such as web pages, templates or
database migrations. An `embed` declaration puts them in the executable, so it
still needs no other file. The pattern names them from the package's
directory:

```nomi-run
// FILE: main.nomi
import
    std::embed.Files
    std::io
end

embed site `static`

fn main()
    io.print(Files.paths(site))
    io.print(must Files.read_text(site, "static/index.html"))
end

// FILE: static/index.html
<h1>Hello</h1>

// FILE: static/style.css
h1 { color: teal }
```
<!-- expect
[static/index.html, static/style.css]
<h1>Hello</h1>
-->

[Embedded files](/spec/typed-literals-and-keyword-declarations/#embedded-files)
has the pattern rules, and [std::embed](/reference/embed/) the `Files` API.

## Web pages

```console
$ nomi build app.nomi --web                  # writes a folder
```

This writes a folder you can put on any static web host. Opening its page
runs your program in the browser, the way the examples on this site run. The
folder holds:

- `app.wasm`: your program and the VM, as WebAssembly
- `nomi.js`: the JavaScript that runs it
- `nomi.d.ts`: TypeScript types for `nomi.js`
- `index.html`: the page

While you work, `nomi run --web app.nomi` serves the page at
`http://localhost:8000/`, or the next free port (`--port` picks one). Each
time you save, it rebuilds and reloads the page. If the build fails, the
error shows on the page until you fix it. `--open` opens the page in your
browser.

To use your own page, scripts or images, put them in a folder named `web/`
at your project's root, beside `nomi.toml`, or beside the program when it is
in no project. Both commands include it, and a `web/index.html`
replaces the generated page. Your page runs the program with `run` from
`nomi.js`.

A page has no disk, so a program's files are in memory. The page hands
them to `run`, by path, as text or bytes, and `run` returns every file the
program left when it ends:

```js
import { run } from "./nomi.js";

const { exitCode, files } = await run("./app.wasm", {
  files: { "data/prices.csv": csvText },
});
const report = new TextDecoder().decode(files["report.txt"]);
```

`nomi build --web` notes when a program uses files, since in the browser it
sees only the ones `files` gives it. Every option `run` takes, and what the
folder holds, is in
[A program in the browser](/tooling/building/#a-program-in-the-browser).

## Calling Nomi from a page

A page can also call functions in your program, as often as it likes. Mark
each function the page may call with `export`:

```nomi-run no-run
import std::json.{FromJson, ToJson}

struct Game
    word:    String
    guesses: List<String>
end

derive ToJson for Game
derive FromJson for Game

export fn new_game(word: String) -> Game
    Game{word:, guesses: []}
end

export fn guess(game: Game, letter: String) -> Game
    {..game, guesses: [letter, ..]}
end
```

Values go between JavaScript and Nomi as JSON, so each type they use derives
`ToJson` and `FromJson`. A program like this needs no `main`.

Build it with `nomi build game.nomi --web`, or serve it with
`nomi run --web game.nomi`. Then your page loads it and calls its functions.
A Nomi struct arrives as a plain JavaScript object, and you pass it back the
same way:

```js
import { load } from "./nomi.js";

const nomi = await load("./app.wasm");
let game = await nomi.call("new_game", "pipeline");
game = await nomi.call("guess", game, "e"); // { word: "pipeline", guesses: ["e"] }
```

If a call fails, its promise rejects with the Nomi error, and the next call
still works. The folder's `nomi.d.ts` lets your editor check each `call`
against the Nomi function.

Renaming an exported function, or changing its parameters, breaks the page,
and the compiler can't tell you. To keep that risk in one place, put the
exported functions in a small file of their own that calls your other code.

## WebAssembly runners

A command-line program can also run as WebAssembly outside a browser.
`nomi build --target wasip1/wasm app.nomi` writes one module that holds the
program and the VM. Node, wasmtime and other WASI runners run it, with the
directories they open for it.

A program written in another language can load Nomi code and call its
exported functions. A Rust program links the crate `nomi-embed`, and other
hosts load the VM as WebAssembly. [Embedding](/tooling/embedding/) covers
both.

This is the last page of the Language Tour. The Libraries group is next. Its
pages show the standard library at work, starting with
[Input & Output](/input-and-output/). The [Standard Library](/reference/)
reference covers every module.
