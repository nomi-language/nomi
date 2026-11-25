# Nomi tooling reference

This reference covers the `nomi` command and the files around a program:
the commands and their flags, `nomi.toml`, effects lists, packages and
dependencies, the test runner, the formatter, what each kind of build
writes, environment variables, and the editor and debugger support. What
the language does is in the [specification](spec.md), and the standard
library's types and functions are in the [standard library
reference](/reference/). To install `nomi`, see [Installing
Nomi](install.md).

## Commands

`nomi` is the one tool: it runs, checks, tests, formats and builds Nomi
programs, and manages a project's dependencies. This page lists the
commands and covers running a program, the REPL, `nomi check` and the
caches. The pages after it cover projects, effects, dependencies, tests,
formatting and builds.

### The `nomi` command

`nomi help` lists the commands. `nomi help <command>`, `nomi <command>
--help` and `nomi <command> -h` print one command's usage.

| Command | What it does |
|---|---|
| `nomi run <file>` | Run a program ([Running a program](#running-a-program)). |
| `nomi <file>` | Run a script, as `nomi run` does ([Scripts](#scripts-nomi-file)). |
| `nomi` | Start the REPL ([The REPL](#the-repl)). |
| `nomi check <path>` | Check a program without running it ([Checking](#checking-nomi-check)). |
| `nomi test [path]` | Run tests ([Running tests](#running-tests)). |
| `nomi fmt [-w\|-l\|-d\|-check] [paths]` | Format source ([Formatting](#formatting)). |
| `nomi effects [path]` | Print the effects a program has, and write or check the lists that allow them ([`nomi effects`](#nomi-effects)). |
| `nomi build <file>` | Write an executable ([Executables](#executables)), a browser folder with `--web` ([A program in the browser](#a-program-in-the-browser)), or a `.nomic` file with `--no-vm` ([Compiled programs and `nomi-vm`](#compiled-programs-and-nomi-vm)). |
| `nomi build-vm` | Write `nomi-vm`, or with `--reactor` the WASI reactor, with no program in it ([Compiled programs and `nomi-vm`](#compiled-programs-and-nomi-vm)). |
| `nomi new`, `nomi init` | Start a package ([Starting a project](#starting-a-project-nomi-new-and-nomi-init)). |
| `nomi add`, `nomi remove`, `nomi update`, `nomi fetch`, `nomi outdated` | Change, fetch and list dependencies ([Add, update and remove dependencies](#add-update-and-remove-dependencies)). |
| `nomi tool <package> <name>` | Run a package's tool ([Tools](#tools-nomi-tool)). |
| `nomi types <paths>` | Write TypeScript declarations for the JSON a backend's types become ([TypeScript types](#typescript-types-nomi-types)). |
| `nomi phrases accept <locale> <phrase>` | Mark a translation current ([`[i18n]`](#i18n)). |
| `nomi editor install <editor>` | Set up Helix, Neovim, VS Code or Zed ([Setting up an editor](#setting-up-an-editor-nomi-editor)). |
| `nomi lsp` | The language server an editor starts ([The language server](#the-language-server)). |
| `nomi dap` | The debugger an editor starts ([Debugging](#debugging)). |
| `nomi mcp` | The compiler as tools for a coding agent ([Coding agents](#coding-agents-nomi-mcp)). |
| `nomi cache [clean\|prune [name]]` | List the caches and their sizes, empty them, or remove what nothing has used for a while ([Clearing the caches](#clearing-the-caches-nomi-cache)). |
| `nomi help [command]` | List the commands, or print one's usage. |
| `nomi version` | Print the version, as `nomi --version` does. |

`nomi version` prints the commit and the platform, such as `nomi
53a8955203fa (darwin/arm64)`. A release prints its tag before the commit
([Distribution](#distribution) says which builds are releases).

At a workspace's root, `nomi check`, `nomi test`, `nomi effects` and
`nomi fmt` with a mode flag act on every member, and `nomi run`, `nomi
build`, `nomi tool` and `nomi types` list the members to name
([Workspaces](#workspaces)).

### Running a program

`nomi run <file> [args]` runs the file's top-level `fn main`, which need
not be `pub`. Every word after the file is the program's own argument.

```console
$ nomi run app.nomi
```

A file in a directory of its own needs no configuration file. That
directory is the project root, and every import resolves from it
([Project root discovery](#project-root-discovery)):

```tree
my_project/
├── app.nomi  # declares fn main; import math works
├── math.nomi  # import path math
└── models/
    └── user.nomi  # import path models::user
```

In a package (a directory with a `nomi.toml`), the file must be one of the
package's entry points. `nomi run <dir>` runs a package's one entry point
([Project layout](#project-layout)).

One engine runs every Nomi program: a VM, under `nomi run`, `nomi test`,
the REPL, a built executable and the tour's editors. The compiler checks
the program and compiles its functions to bytecode for the VM, not to
native code.

A program whose functions a host calls (spec §7 *Exported Functions*)
has no `main`. `nomi run` refuses it and says to build it with `nomi
build --web` or `--target wasip1/wasm` ([Calling exported
functions](#calling-exported-functions)).

Before the file, `nomi run` takes `--watch`, `--profile`, `--offline`
([Add, update and remove dependencies](#add-update-and-remove-dependencies))
and `--all-calls` ([When it is checked](#when-it-is-checked)), or `--web`
and its flags ([A program in the browser](#a-program-in-the-browser)).
`nomi run <file.nomic>` runs a compiled program ([Compiled programs and
`nomi-vm`](#compiled-programs-and-nomi-vm)).

#### Running again on every change: `--watch`

`nomi run --watch <file> [args]` runs the program, then runs it again
each time a file it is built from changes:

- It watches the entry, every file the entry imports (not the standard
  library's) and the project's `nomi.toml`, checking them every 250 ms.
  It works out the files again on each run, so a file the program starts
  importing is watched from then on.
- Once a burst of saves has settled, it stops the run if it is still
  going, prints `<file> changed; running again` on standard error, and
  runs the program again with the same arguments.
- A stopped run stops at its next call or loop iteration, or stops
  waiting on input, a timer, a channel or a task. What it would still
  have written is dropped.
- A program that fails to compile is reported as `nomi run` reports it,
  and the next change runs it again.

The program reads standard input as under `nomi run`. A read still
waiting when a file changes ends with the run, and a line typed while the
program restarts goes to the new run. Ctrl-C stops the run and exits with
status 130. A compiled program (`.nomic`) has no source to watch and is
refused. Embedded files are not watched: a change to one is picked up at
the next run.

#### Where the time goes: `--profile`

`nomi run --profile <file> [args]` runs the program and, when it ends,
prints on standard error where its time went, by Nomi function:

```console
nomi profile: 2.68s sampled over 2.68s, one sample every 1ms
garbage collector: 0.70s of CPU over 51 cycles, on threads beside the program

    self            total          function
   1.43s   53.1%    1.63s   60.6%  prefix_reversed  fannkuchredux.nomi:39
   0.37s   13.7%    2.00s   74.3%  flips  fannkuchredux.nomi:50
   0.20s    7.5%    0.20s    7.5%  List.concat  (host)
   0.18s    6.9%    0.18s    6.9%  insert_at  fannkuchredux.nomi:59
   0.14s    5.0%    0.45s   16.9%  next  fannkuchredux.nomi:89
   0.13s    4.8%    2.68s  100.0%  walk  fannkuchredux.nomi:105
   ...
```

- A function's self time is spent in its own code. Its total time adds
  what the functions it calls spent.
- A second table, after the functions, names the lines the time was
  spent at.
- A lambda is `<lambda>` at its line and column. A std function written
  in Nomi is marked `std`, and a function the runtime implements, such as
  `Map.get` or `String.join`, is marked `(host)`.

`--profile=<file>` also writes the profile to `<file>` in pprof's format,
a gzipped `profile.proto`, which any pprof viewer reads: `pprof -http=:
<file>` shows it as a call graph and a flame graph. `NOMI_PROFILE`
profiles an executable `nomi build` wrote ([Environment
variables](#environment-variables)).

What the numbers mean:

- The VM takes a sample every millisecond, at the program's next call or
  loop iteration and when a host function returns. So a profile measures
  wall time: a call that waits for input, a timer or a task is charged
  with its wait.
- A function that ends in a tail call is replaced on the stack by the
  function it calls, and drops out of the profile. A tail call into a std
  function, such as an `Iter` pipeline at the end of a function, keeps
  the caller under it.
- A caller is shown by its function, not the line it called from.
- The garbage collector runs on threads beside the program, so its time
  is a total, not a share.
- A profiled run is a few percent slower. A run without `--profile` pays
  nothing.

### Scripts: `nomi <file>`

`nomi <file> [args]` is `nomi run <file> [args]`. With a shebang line
(spec §2 *Shebang line*), a file runs as a command:

```console
$ cat hi.nomi
#!/usr/bin/env nomi
import std::io

fn main()
    io.print("hi")
end
$ chmod +x hi.nomi
$ ./hi.nomi a b
hi
```

The operating system runs `./hi.nomi a b` as `nomi ./hi.nomi a b`. Every
argument after the file, flags included, is the program's own. `boot`
reads them as `startup.args` (spec §15 *Scoped application fields*), here
`["a", "b"]`.

`nomi` reads its first argument this way:

1. A command name, such as `test`, is the command.
2. An argument that ends in `.nomi` is a file, whether or not it exists.
   So `nomi test.nomi` runs that file, and a missing `x.nomi` is reported
   as a missing file.
3. Any other argument is a file when it exists and starts with `#!`.
4. Anything else is an unknown command.

A script runs exactly as `nomi run` would run it, with the same project
root discovery. A script alone in a directory such as `~/bin` is its own
project, and sibling scripts do not affect it unless it imports them. A
`.nomi` script inside a package must be listed in `entry_points`, unless
it is one of the package's tools under `tools/`.

**Scripts without `.nomi`.** A file without the extension is a program
when it starts with `#!`, so a command can be named like any other:

```console
$ head -1 ~/bin/greet
#!/usr/bin/env nomi
$ greet world        # runs as nomi /home/me/bin/greet world
```

`nomi run`, `nomi check`, `nomi test` and `nomi build` accept such a file
by path. These rules keep a command on `PATH` working the same wherever
it is:

- Its project root is its own directory. Root discovery looks for
  `nomi.toml` or `main.nomi` there and nowhere above, so a `main.nomi` in
  a home directory or a package around the script never changes it.
- It imports `.nomi` files from its own directory and below, so `import
  greeting` reads `greeting.nomi` beside it. Nothing above it is read.
- Its module name is the file name, so a `greet.nomi` beside `greet` is a
  different file, which `import greet` would read.
- In a package, a script in a subdirectory is not an entry point and
  needs no `entry_points` line. One beside the package's `nomi.toml` is,
  and is listed by its bare name.
- `nomi check` and `nomi test` on a directory look only at `.nomi` files.

### The REPL

`nomi` with no arguments starts the REPL. Each input is compiled as one
more file of the session's program, and runs on one live VM:

- An input sees the declarations and bindings of the inputs before it.
- An earlier input is never checked, compiled or run again, so an input
  takes as long in a long session as in a new one. A later input reads
  the value an earlier binding computed, and a closure keeps the value it
  captured.
- An input that fails to check, faults or is blocked prints its error
  and changes nothing.

An input may be any declaration a file may hold: `fn`, `host fn`, a type,
an interface, an `impl` or `derive`, an `import`, `once`, `embed`, `test`
and `group`, and `phrase` and `noun` declarations. An input continues
onto the next line while a `{`, `(` or `[` is open, while a body it opens
has no `end` yet, while the line ends in an operator, a pipe or a comma,
and while a backtick or `"""` string is open.

**Redefining.** Redefining a function affects later inputs only. So does
a `phrase`, `noun` or `embed`: an earlier function keeps the one it was
written against. Redeclaring a type with a different declaration also
affects later inputs only. Earlier values, functions and impls keep the
old type, and a later input that names the type gets the new one, which
starts with no impls. When the two meet in an error, each is named by the
input that declared it: `equality type mismatch: Point (input 5) vs Point
(input 3)`. Redeclaring a type exactly as it is keeps it. Redefining an
impl replaces it everywhere.

**One file.** The inputs of a session are one file to `private` and
`opaque`. A later input calls an earlier input's `private` function,
reads its `private` once, and builds, reads and destructures its opaque
types. A position the REPL shows, in an error, a `dbg`, a `todo` or a
failed assertion, is a line of the input it was typed in, counted from
that input's first line.

The REPL is not a project, so its source locale is `en` and it reads no
catalogs, as a file run outside a project does.

### Checking: `nomi check`

`nomi check <path>` checks a program and compiles it without running it.
It exits 1 when it finds an error.

```console
$ nomi check main.nomi
error: List<Int> has no field 'len'
 --> main.nomi:5:20
  |
5 |     io.print("${xs.len()}")
  |                    ^^^
  = help: Nomi has no method calls: write `List.length(xs)`
```

The path is a file or a directory:

- A test file is checked as `nomi test` loads it: each case is compiled
  and none runs. A directory's test files, and a package's test files
  beside its entries, are checked with the rest.
- In a directory without `entry_points`, a file another file there
  imports is checked through that importer, as `nomi run` loads it, and
  listed as `ok <file> (through <importer>)`. A file nothing there imports
  is checked on its own.
- A failed check of a directory prints `FAIL <file>` for each file that
  holds errors, with its errors below it. That includes a file the program
  imports and a phrase catalog. An error two programs share is printed
  once.

A file that does not parse reports every syntax error it holds in one
run: the first error of each declaration, and the first of each statement
inside a body. A statement after a damaged one is read on its own, so one
mistake gives one error. Type errors are reported once the file parses.

Code the compiler cannot compile yet is reported as an error at its
source ([When code cannot run yet](#when-code-cannot-run-yet)).

| Flag | What it does |
|---|---|
| `--format full` | Each error with its source lines. The default. |
| `--format short` | Each error as one `path:line:col: message` line. `NOMI_DIAGNOSTICS=short` does this for every command. |
| `--format json` | JSON Lines on standard output, for a tool or an agent ([below](#checking-nomi-check)). |
| `--hints` | Also report the hints the editor shows. |
| `--offline` | Fetch no dependency ([Add, update and remove dependencies](#add-update-and-remove-dependencies)). |
| `--all-calls` | Print every call the effects lists refuse ([When it is checked](#when-it-is-checked)). |

`--hints` reports, each as a `hint:` line that fails no file:

- a `value as Type` whose value has the type without it (code
  `redundant-ascription`);
- an operand in a field's new value that reads the field's current value
  by its path, which `..` writes (code `restated-current-value`);
- a call that returns an `Option` the value's refinement answers for
  sure: `List.first(names)` for a `NonEmptyList` `names`, whose
  `NonEmptyList.first(names)` is the element (code `plain-counterpart`).

**JSON.** `--format json` writes one record per error, one per file
checked, and a summary last, as `nomi test --format json` does:

```json
{"type":"diagnostic","file":"/abs/main.nomi","line":5,"col":12,"end_line":5,"end_col":15,"start_byte":54,"end_byte":57,"severity":"error","message":"List<Int> has no field 'len'","hints":["Nomi has no method calls: write `List.length(xs)`"],"fix":{"title":"Call `List.length`","edits":[{"line":5,"col":9,"end_line":5,"end_col":9,"start_byte":51,"end_byte":51,"text":"List.length("},{"line":5,"col":11,"end_line":5,"end_col":16,"start_byte":53,"end_byte":58,"text":""}]}}
{"type":"file","file":"/abs/main.nomi","status":"failed"}
{"type":"summary","files":1,"failed":1,"diagnostics":1}
```

| Field | What it holds |
|---|---|
| `file` | The absolute path, or `std/<module>.nomi` for an error in the standard library. |
| `line`, `col`, `end_line`, `end_col` | The span. Lines and columns are 1-based, a column counts bytes, and the end is one past the last byte. A span that is a point has no end. |
| `start_byte`, `end_byte` | The same span as 0-based byte offsets into the file. |
| `severity` | `error`, `warning` or `hint` (below). |
| `code` | The diagnostic's class, when it has one, such as `unused-import`, `undefined-variable` or `missing-field`. `nomi mcp`'s `explain` tool lists every code and says what each means. |
| `args` | When present, what the message names that a tool acts on, in the order the code's explanation gives: an `undefined-variable`'s name. |
| `message` | The error's text. |
| `hints` | The `help:` lines. |
| `related` | Other places the error names, each with its own `file`, span and `message`. A refused effect in a dependency's file lists each place in the project's own code that leads there ([The errors](#the-errors)). |
| `fix` | When present, the rewrite the error knows. Its `edits` replace each span's text with `text` (an empty span inserts), applied together. A fix whose edits are in another file names it as its `file`. |

- An `error` stops the program. A `warning` fails no file and is not
  counted in the summary: an `embed` pattern whose folder does not exist
  yet (code `embed-missing`), a string that writes `$name` where a value
  named `name` is in scope, with the fix that writes `${name}` (code
  `dollar-interpolation`), or a type parameter the style guide writes as
  an interface value, with the fix that does (code
  `interface-value-parameter`, from `nomi check` only). A `hint` appears
  only under `--hints` and fails no file either.
- Source written as another language writes it (`let x = 1`, `xs.len()`,
  `match`, `Point{x: 1}`, `nil`) carries a fix, which the editor offers as
  a quick fix. A call the effects lists refuse carries a fix in
  `nomi.toml`.
- A `"type":"file"` record's `status` is `ok` or `failed`. A file checked
  through an importer names the importer as `through`.

The exit status is the same as in text mode.

### When code cannot run yet

The compiler cannot yet compile every program the checker accepts. A
program that reaches such code fails before its first effect, and the
error says where:

- `nomi run` prints an error at the code the compiler stopped at, with
  its source line and any hint, such as ``this call to `skip_odd` is not
  supported yet, so `fn evens` cannot run``, and exits 1. Its last hint
  says the gap is in Nomi, not in your program, and links the issue
  tracker.
- `nomi check` reports the same errors, for everything `main` or a test
  reaches, without running anything.
- `nomi test` runs every test it can and reports each one it cannot as
  `BLOCKED <file> :: <test> <path>:<line>:<col>: <message>`, with any hint
  on the line below. The location is in the file that holds the code: a
  module the test imports, or for a standard library module's tests, the
  std file the test reaches. The summary adds `, K blocked`, and the exit
  status is nonzero.
- A run stopped for another reason, such as a host function no host table
  answers or a VM limit, prints `BLOCKED <file> [<function>] <reason>`.

A program the checker rejects is never blocked. `nomi test` fails the
file with the errors `nomi check` reports, including an error in another
standard library module that a std module's tests reach.
`NOMI_DEBUG_LOWERING=1` adds the compiler's own reason to each of these
errors as a hint, which helps a bug report.

### Tools: `nomi tool`

A package can ship programs for its users to run, such as a code
generator. `nomi tool <package> <name> [args]` runs the program
`tools/<name>.nomi` at that package's root, with the arguments after the
name:

```console
$ nomi tool sqlkit generate
```

- `<package>` is the current package's own `[package].name`, or the name
  the current `nomi.toml`'s `[dependencies]` gives a dependency.
- A tool is an ordinary program. It runs in the current directory with
  the same access to files, the network and output that `nomi run` gives,
  and only when someone runs it.
- A tool is an entry point without being listed in `entry_points`
  ([Project layout](#project-layout)).
- A dependency's tool builds with the current project's dependencies: its
  packages at the versions the project takes, and the project's `dir`
  entries. The tool's own `[dependencies]` say which packages it needs,
  and its own `dir` entries are not read.

The tool finds `<package>`, the name the project gives its package, in
`NOMI_TOOL_PACKAGE` in its `startup.env`. It reads its settings from the
project's `nomi.toml` in the table of that name, and code it generates
imports the package's files by it. So a project with `db = { repo =
"github.com/nomi-language/nomi", subdir = "lib/sql/sqlkit", ... }` writes
its settings under `[db.database.main]`, runs `nomi tool db generate`, and
gets code that imports `db::sqlkit` and `db::runtime`.

sqlkit's generator ([Databases](/databases/)) writes ordinary `.nomi`
files a program commits. A generator passes its text through
`compiler.format` ([std::compiler](/reference/compiler/)) before writing
it, so `nomi fmt -check` finds the files formatted.

### TypeScript types: `nomi types`

`nomi types <paths> [-o <file>]` writes TypeScript declarations for the
JSON a Nomi backend's types become, so a frontend written in TypeScript
shares its API's shapes:

```console
$ nomi types models.nomi api -o ../web/src/api-types.ts
```

- Each path is a `.nomi` file or a directory. A directory names every
  `.nomi` file under it except those of another package (a directory with
  its own `nomi.toml`).
- The output declares each struct, enum, distinct type and `typealias`
  those files declare that becomes JSON (it derives `ToJson` or
  `FromJson`, or implements `ToJson` by hand) and is public or internal.
  So an application, which writes no `pub`, gets its types.
- It also declares every type those reach, in any file, std types and
  `private` ones included, each once, in the order they are reached. A
  `private` type nothing else reaches is not written.
- The output goes to standard output, or to the file `-o` names.
- The files are checked as `nomi check` checks their project: in each of
  its programs that loads one of them, so a file that reads an
  application field is checked under the entry whose `fn boot` returns the
  application. An error stops the command with its diagnostics. A path
  whose files declare no such type is an error.

The command writes types only: no client, fetch wrapper or validation.

A type maps to the JSON its `ToJson` writes. A type that derives
`FromJson` and has no `ToJson`, such as a request body, maps to the JSON
its `FromJson` reads.

| Nomi | TypeScript |
|---|---|
| `Int`, `Float` | `number` |
| `String` | `string` |
| `Bool` | `boolean` |
| `Decimal` | `string`, its exact digits (`"12.50"`) |
| `Uuid` | `string`, lowercase 8-4-4-4-12 hex |
| `Instant` | `string`, RFC 3339 in UTC |
| `Date`, `Time`, `NaiveDateTime` | `string` (`YYYY-MM-DD`, `HH:MM:SS[.fff]`, `YYYY-MM-DDTHH:MM:SS[.fff]`) |
| `List<T>`, `Vector<T>`, `Set<T>` | `T[]` |
| `Map<String, V>` | `Record<string, V>` |
| `Option<T>` | `T \| null`; a field is always present, and optional (`title?: T \| null`) in a type only `FromJson` reads |
| a field with a default | its type; optional (`plan?: string`) in a type only `FromJson` reads |
| a `Presence<T>` field | an optional property of `T`: `name?: string`, and `bio?: string \| null` for `Presence<Option<String>>` |
| `Presence<T>` outside a field | `T \| null` |
| a struct | an `interface` of its fields under their JSON keys, `rename_all` applied |
| an enum | a union: a bare variant's name as a string, `{ Variant: payload }` for the others, a tuple payload as `[A, B]` |
| a distinct type | a `type` of its inner type |
| `typealias A B` | `type A = B` |
| a generic type | a generic `interface` or `type`: `Page<T>`, referred to as `Page<User>` |
| a type whose `ToJson` is written by hand, in any file | `unknown`, with a comment that says so |

**Numbers.** An `Int` is a `number` because `JSON.parse` reads every JSON
number as one, so an Int past 2^53 loses precision in JavaScript. An app
that sends such Ints, such as 64-bit IDs, should send them as `String`s.

**Optional properties.** A derived `FromJson` reads a missing key as
`None` for an `Option` field, as the default for a field with one, and as
`Absent` for a `Presence` field. A derived `ToJson` leaves out the key of
an `Absent` field. So:

- a `Presence` field is optional in every declaration;
- an `Option` field or a field with a default is optional in a type only
  `FromJson` reads;
- in a type with `ToJson`, an `Option` field is always present, even when
  the type derives `FromJson` too.

A type only `FromJson` reads says so in its JSDoc comment.

**Generic types.** A generic type is declared once for every use, so a
field whose type is a type parameter cannot follow the argument. When
some use the command reaches puts a `Presence` at that parameter,
directly (`Slot<Presence<String>>`) or through another generic type, the
property is optional (`value?: T`) in a type with `ToJson`, which leaves
the key out for `Absent`. In a type only `FromJson` reads it stays
required: each use's `FromJson` takes the key, and a `Presence` there
reads `null` as `Absent`.

**Names.** A declaration takes its Nomi name. When two files each declare
a type of one name, each is prefixed with its file's name (`ModelsUser`,
`OrdersUser`), and with its directories' when the files share a name. A
Nomi type named `Record` is prefixed too, since the declarations use
TypeScript's own `Record`. A `///` comment on a type becomes its JSDoc
comment.

### The artifact cache

`nomi run`, `nomi check`, `nomi test` and `nomi build` keep each program
they check and compile in the artifact cache. The next command over the
same files reads it and checks and compiles nothing: an unchanged program
of 50,000 lines runs in about 0.06 s instead of 2 s. A program is kept only
when it checks with no error and every part a run or its tests reach can
run, so a command that reads one prints exactly what it would otherwise.

The cache is `<user cache>/nomi/artifacts`, where `<user cache>` is
`~/Library/Caches` on macOS, `~/.cache` on Linux and `%LocalAppData%` on
Windows. `NOMI_ARTIFACT_CACHE` names another directory, and
`NOMI_ARTIFACT_CACHE=off` keeps and reads nothing.

A kept program is used only while the files its build can read are as
they were:

- the `.nomi` files it loads;
- `nomi.toml`, the other `.toml` files (phrase catalogs) and `nomi.lock`,
  in its project and its dependencies;
- the files under a folder an `embed` pattern names;
- any `nomi.toml`, `main.nomi`, `nomi-workspace.toml` or `nomi.lock` above
  the project.

A `.nomi` file the program does not load changes it only by being added
or removed, since that can change what an import names. Any such change,
or a different build of `nomi`, builds the program again. After an edit to
`.nomi` files alone, it checks and compiles only the files the edit
reaches. An edit to another test file of the same project leaves a test
file's kept program as it is. Other files, such as what a run writes,
change nothing, and a file saved with the same text is not a change. The
`NOMI_` variables' settings are part of what is kept, so a command with
other settings builds again.

The cache holds three directories:

| Directory | What it holds | Removed when |
|---|---|---|
| `programs` | Kept programs. | Nothing has read it for five days. The next command that keeps a program looks, at most once an hour. |
| `wasm` | The machine code of each WebAssembly module a program compiled with `wasm.compile`, one directory per module by the SHA-256 of its bytes, so a later process reads the code instead of compiling the module again. | Nothing has compiled the module for two weeks. A later compile looks, at most once a day. |
| `std` | Each build of `nomi`'s standard library artifacts. A `nomi` built from source writes them on its first run. | A day after the last command of that build read them, when another build writes its own. |

`NOMI_DEBUG_ARTIFACT_CACHE=1` says on standard error, for each command,
whether it read a kept program and why not, and whether it kept one.
`nomi cache clean artifacts` empties the cache.

### Clearing the caches: `nomi cache`

`nomi` keeps four caches. `nomi cache` prints each one's directory and the
size of what it holds, or `empty`:

```console
$ nomi cache
packages   /Users/me/Library/Caches/nomi/packages   2.1 MiB
artifacts  /Users/me/Library/Caches/nomi/artifacts  184.3 MiB
runners    /Users/me/Library/Caches/nomi/builds     41.0 MiB
std        /Users/me/.cache/nomi/std                1.2 MiB
```

| Cache | Directory | What it holds |
|---|---|---|
| `packages` | `<user cache>/nomi/packages`, or `NOMI_PACKAGE_CACHE` | Each repository fetched for a project's dependencies, read-only ([Dependencies](#dependencies)). |
| `artifacts` | `<user cache>/nomi/artifacts`, or `NOMI_ARTIFACT_CACHE` | Kept programs, compiled WebAssembly and the standard library's artifacts ([The artifact cache](#the-artifact-cache)). |
| `runners` | `<user cache>/nomi/builds`, or `NOMI_RUNNER_CACHE_ROOT` | The `nomi-vm` runners `nomi build` builds, unpacks or downloads ([Executables](#executables)). |
| `std` | `~/.cache/nomi/std`, or `$NOMI_STD_CACHE_ROOT/std` | The standard library's source the language server writes for go-to-definition ([The language server](#the-language-server)). |

`nomi cache clean` removes what every cache holds, and `nomi cache clean
<name>` what one holds. Each cache's directory stays, and each line says
what was removed. Use it, not `rm -rf`, which cannot remove the package
cache's read-only repositories.

```console
$ nomi cache clean packages
packages  /Users/me/Library/Caches/nomi/packages  removed 2.1 MiB
```

A later command rebuilds what it needs: a fetch fetches its packages
again, and the first command of a `nomi` built from source rebuilds the
standard library's artifacts.

Each cache also removes, from time to time, what nothing has used for a
while: a package, a runner or a compiled module after two weeks, a kept
program after five days, a build's standard library artifacts after a
day, and a version of the standard library's source two weeks after a
language server last used it. `nomi cache prune` applies those rules to
every cache at once, and `nomi cache prune <name>` to one. Each line says
how many entries it removed and their size, or `nothing old enough`. Use
`prune` to free space and keep what recent commands use, and `clean` to
start over.

```console
$ nomi cache prune
packages   /Users/me/Library/Caches/nomi/packages   removed 3 entries, 1.4 MiB
artifacts  /Users/me/Library/Caches/nomi/artifacts  removed 41 entries, 96.0 MiB
runners    /Users/me/Library/Caches/nomi/builds     nothing old enough
std        /Users/me/.cache/nomi/std                removed 1 entry, 1.2 MiB
```

`clean` and `prune` refuse, before removing anything, a directory a cache
variable names that holds something the cache does not write, such as a
project or a home directory: `nomi cache clean: /Users/me holds
/Users/me/notes.txt, which the packages cache does not write, so
NOMI_PACKAGE_CACHE may name a directory that is not the cache. Nothing was
removed`.

## Projects

A package is a directory tree with a `nomi.toml` at its root. This page
covers starting one, how its files are laid out, how a command finds a
file's project root, and every table and key `nomi.toml` holds. The
effects tables have [their own page](#effects-lists), and
`[dependencies]` is covered under [Packages and
dependencies](#packages-and-dependencies).

### Starting a project: `nomi new` and `nomi init`

```console
$ nomi new hello
wrote hello/nomi.toml, hello/main.nomi and hello/AGENTS.md
next: cd hello && nomi run main.nomi
```

`nomi new <name> [dir]` starts a package in `dir`, or in a new directory
named `name` when `dir` is left out. It writes:

- `nomi.toml`, with the `name`, `entry_points = ["main"]`, and as `nomi`
  the release of the `nomi` that wrote it ([The nomi a package
  needs](#the-nomi-a-package-needs)). A `nomi` built from source has no
  release and leaves `nomi` out.
- `main.nomi`, a program that prints `hello`.
- `AGENTS.md`, for coding agents: it names the commands and links the
  [cheat sheet](https://nomi-lang.org/cheatsheet.md).

A `main.nomi` or `AGENTS.md` already there is kept. It prints what it
wrote and the next command to run.

A name is lowercase letters, digits and `_`, not starting with a digit,
which is the form an import path starts with: `hello_world`, not
`hello-world`. It may not be `std`. A package does not say where it is
published, since a project that depends on it names its repository
([Distribution](#distribution)). So `nomi new` refuses a repository as
its argument:

```console
$ nomi new github.com/you/hello
nomi new: "github.com/you/hello" is not a package name: a name is lowercase letters, digits and _, not starting with a digit, such as hello_world; a package names no repository: a project that depends on it names the repository it is published in
```

`nomi new` also refuses a directory that holds a `nomi.toml` already. It
writes nothing when it refuses.

`nomi init <name>` makes the current directory a package. It writes a
`nomi.toml` as `nomi new` does, with `entry_points` listing every file
under the directory with a top-level `fn main`. Tools, test files, hidden
directories and directories with their own `nomi.toml` are skipped. With
no such file and no tools, `entry_points` is `["main"]`. It writes no
source file, refuses a directory that holds a `nomi.toml` already, and
asks for a name when none is given.

```console
$ nomi init shop
wrote nomi.toml
next: nomi run app.nomi
```

### Project layout

Every file under a package's root belongs to the package, in any
directory, and sees the other files' declarations that are not `private`
(spec §14 *Visibility*). A directory with its own `nomi.toml` is another
package.

```tree
my_project/
├── nomi.toml  # name, entry points and dependencies
├── nomi.lock  # the fetched dependencies' versions, commits and hashes
├── main.nomi  # an entry: fn main and an optional fn boot
├── tools/
│   └── seed.nomi  # a tool, run by nomi tool my_app seed
├── math.nomi  # a library file (no fn main)
└── models/
    └── user.nomi
```

```console
$ cd my_project
$ nomi run main.nomi        # runs the entry main.nomi
$ nomi run .                # the same: entry_points lists one file
$ nomi tool my_app seed     # runs tools/seed.nomi
```

**Entry points.** `entry_points` in `nomi.toml` lists the files with a
`fn main`, by their path from the root without `.nomi` (`"main"`,
`"cli/admin"`). Each entry point must have exactly one `fn main`, and
every other file must have none. A file with a `fn main` that is not
listed is an error that says to add it.

**Tools.** Every `.nomi` file under `tools/` is a tool and an entry point
without being listed: `nomi tool <package> <name>` runs it ([Tools](#tools-nomi-tool)).
Test files there are not tools, and neither are files under a directory
named `internal` there, which is where a tool's helpers go. Listing a
tool in `entry_points` is allowed and changes nothing.

**A directory in place of a file.** `nomi run`, `nomi run --watch`,
`nomi run --web` and `nomi build` take a package's directory in place of
a file when `entry_points` lists one file (tools are not counted). When it
lists several, the error names each and asks for one. A directory with no
`nomi.toml`, or with an empty `entry_points`, is refused: `nomi run: <dir>
is a directory; name the program's .nomi file`.

### Project root discovery

A command and the editor find a file's project root by walking up from
the file:

1. The first directory with a `nomi.toml` is the root, and the file
   belongs to that package.
2. Otherwise, the first directory with a `main.nomi` is the root.
3. Otherwise, the file's own directory is the root.

Imports resolve from the root. So a file in a subdirectory, such as
`app/prod.nomi`, imports `types.nomi` one directory up when the
directory above holds `main.nomi` or `nomi.toml`.

`nomi run`, `nomi test`, `nomi check`, the language server and the other
tools share this rule, so a file opened in an editor resolves its imports
to the files `nomi run` loads. In the editor, the walk stops at the
folder the editor opened and never goes above it. For a script without
`.nomi`, the walk stops at its own directory ([Scripts](#scripts-nomi-file)).

### `nomi.toml`

`nomi.toml` is what a package says about itself: its name, its entry
points and its dependencies. `nomi.lock` beside it records the version,
commit and hash of each dependency fetched for it ([`nomi.lock`](#nomilock)).
`nomi new`, `nomi init`, `nomi add`, `nomi remove`, `nomi update` and
`nomi fetch` write them, and a project commits both.

```toml
# nomi.toml
[package]
name = "shop"
nomi = "v0.0.1"
entry_points = ["main"]

[dependencies]
markdown = { repo = "github.com/owner/markdown", version = "v0.3.0" }
sqlite = { repo = "github.com/nomi-language/nomi", subdir = "lib/sql/sqlite", version = "v0.0.1" }
helpers = { dir = "../helpers" }
```

Every table and key `nomi.toml` accepts:

| Table | Key | What it holds |
|---|---|---|
| `[package]` | `name` | The package's own name. Its own files may start an import path with it (`import shop::orders`), and `nomi add` gives the package this name by default in a project that adds it. Required in a dependency. |
| | `nomi` | The lowest `nomi` release the package's source needs. Optional ([The nomi a package needs](#the-nomi-a-package-needs)). |
| | `entry_points` | The files with a `fn main`, other than tools ([Project layout](#project-layout)). |
| `[dependencies]` | one key per dependency | The name the package's files import the dependency by, and where it comes from: `repo` with `version` or `commit` and an optional `subdir`, or `dir`, or both ([Dependencies](#dependencies)). An entry may also hold `effects` and `effects_in_tests` ([The tables](#the-tables)). |
| `[i18n]` | `locales` | The locales every phrase is translated into, whose CLDR data the program carries ([`[i18n]`](#i18n)). |
| | `partial_locales` | Locales whose catalogs may leave a phrase out. |
| | `source_locale` | The language of `phrase` declarations' own text. `en` when left out. |
| | `catalogs` | The catalog directory under the package root. `locales` when left out. |
| | `web_embedded` | The locales a browser build puts in `app.wasm` ([Locales in the browser](#locales-in-the-browser)). |
| `[money]` | `custom_currencies` | The custom currencies the package's literals may write ([`[money]`](#money)). |
| `[effects.self]` | `effects`, `effects_in_tests`, `entries_required` | The effects the package's own code may have ([The tables](#the-tables)). |
| `[effects.self.modules]` | one key per module | The effects one module's own file may have. |
| `[effects.dependencies]` | `effects`, `effects_in_tests`, `entries_required` | The most effects any dependency may have. A dependency's own `nomi.toml` needs none of this. |

A `[dependencies]` key is lowercase letters, digits and `_`. It may not be
`std` or the package's own name, and two keys may not name one package.
An entry no file imports is allowed: a package uses one to ask for a
higher version of a repository it reaches through a dependency
([Dependencies](#dependencies)).

**Tools' tables.** A top-level table named for the package itself, or for
a key of its `[dependencies]`, belongs to that package's tools, which
read it by that name ([Tools](#tools-nomi-tool)). A dependency's own
`[package].name` names no table unless the project's key for it is the
same.

**Errors.** Any other table or key is an error at its line, naming the
nearest key when one is close in spelling:

```console
$ nomi check main.nomi
error: [package] has no key `entry_point`; did you mean `entry_points`?
 --> nomi.toml:3:1
  |
3 | entry_point = ["main"]
  | ^^^^^^^^^^^^^^^^^^^^^^
```

In the `[effects]` tables the error says what each key holds, and a key
directly under `[effects]` is an error that names the two tables. A value
a key refuses, such as a locale tag in `[i18n]` or a currency in `[money]`,
is an error at the line that writes it, and text that is not TOML at the
line the TOML reader stops on.

Every `nomi.toml` a build reads is held to these rules: the project's,
each dependency's at any depth, whether named by `dir` or fetched, and
each workspace member's. A dependency's `[effects]`, `[i18n]` and
`[money]` tables are checked as the project's are, though only
`[effects.self]` means anything while it is a dependency. In a
dependency's `nomi.toml`, its tools' tables are those named for its own
`[package].name` or a key of its own `[dependencies]`.

A `nomi.toml` with an error stops `nomi check`, `run`, `test`, `build`
and the language server before they check anything, with that one error,
whose code is `manifest`. Imports resolve through `nomi.toml`, so the
files' own errors would only follow from it. The error is at its line in
the file it is in, as an error in a Nomi file is, and `--format json`
gives that file and line.

- For a dependency's `nomi.toml`, the error is in that file, with a note
  at the `[dependencies]` entry that names the package. For a
  dependency of a dependency the note also names the project's entry the
  build reached it through, and for a workspace member it is at the
  workspace's `members` entry.
- A fetched package's file is its place in the package cache. The note
  names the repository, directory and version it came from and says the
  file is not yours to edit, with no fix to apply.
- The language server shows the error in the file it is in at its line.
  A dependency's is also in the project's `nomi.toml` at the entry that
  leads to the package, and a member's in `nomi-workspace.toml` at the
  member's entry. Each open Nomi file the error stops shows it on its
  first line, naming the file and line. A fix the error carries is
  offered in each of those places and edits the manifest.

### `[i18n]`

`[i18n]` names the locales whose CLDR data the program carries ([A
program's locale data](#a-programs-locale-data)) and how its phrases are
translated (spec §18 *Phrases*):

```toml
# nomi.toml
[i18n]
source_locale = "en"
locales = ["en", "pl", "pt", "pt-PT"]
partial_locales = ["de"]
catalogs = "locales"
```

| Key | What it holds |
|---|---|
| `locales` | The locales every phrase is translated into. A locale here must have a translation of every phrase. |
| `partial_locales` | Locales whose catalogs may leave a phrase out, which then shows in the source locale. Needs `locales`. The program carries their data too. |
| `source_locale` | The locale a `phrase` declaration's own text is in. `en` when left out. |
| `catalogs` | The directory under the package root that holds a directory of catalogs per locale. `locales` when left out. It must stay under the root. |
| `web_embedded` | The locales a browser build compiles into `app.wasm` ([Locales in the browser](#locales-in-the-browser)). The source locale when left out. Needs `locales`, and each entry must be in `locales` or `partial_locales`. |

Each locale is a BCP 47 tag, read as `Locale.parse` reads one and kept in
its canonical spelling (`"PL"` is `pl`), in the order written, which is
the order `Locale.available()` returns. A program with no `[i18n]` table
carries every locale. Each of these is an error that `nomi check`, `nomi
run` and the editor report:

- an empty list;
- an entry that is not a tag, such as `"pt_BR"`, whose error suggests
  `pt-BR`;
- a tag listed twice once spelled canonically, or a partial locale that
  repeats one in `locales`;
- `und`, CLDR's root, which every program carries;
- a tag for which neither CLDR nor any parent of it but root has data,
  such as `qaa`.

The program carries the data of one pinned CLDR release, 48.2. Each
translation is an entry in a catalog: a TOML file at the declaring file's
path under the catalog directory, in a directory per locale. So
`shop/cart.nomi`'s Polish catalog is `locales/pl/shop/cart.toml`. What a
catalog holds is in [std::phrase](/reference/phrase/).

`nomi phrases accept <locale> <phrase>` marks a locale's translation of a
phrase current. It records the phrase's text as it is now as the source
the translation was made from. Run it once the translation says what the
current text says. `<phrase>` is the name of a `phrase` declaration, or
`path/to/file:name` when two files of the package declare a phrase of
that name.

### `[money]`

`[money]` lists the custom currencies ([std::currency](/reference/currency/))
the package's source may write as a literal:

```toml
# nomi.toml
[money]
custom_currencies = ["PTS:0", "BTC:8"]
```

Each entry is a custom currency as its literal writes it: the code, a
colon and the number of minor digits. It must be one `Currency.custom`
accepts. Each of these is an error:

- an entry with no digits (`"PTS"`);
- a malformed code (`"pts:0"`);
- an ISO 4217 code (`"EUR:2"`);
- digits that are not a whole number from 0 to 18 written without
  leading zeros (`"PTS:19"`, `"PTS:00"`);
- an entry listed twice.

A package with no `[money]` table, or an empty list, writes no custom
currency literal. The table is the package's own: a dependency's literals
are governed by the dependency's `nomi.toml`, and the application's list
does not reach them.

## Effects

A function is pure, or it has effects: it reads or changes something
outside the program, such as files, the network or the clock. A project
can list in `nomi.toml` the effects its program may have. `nomi check`,
`run`, `test` and `build` then refuse a program that has more, before it
runs. `nomi effects` prints the effects a program has and writes the
lists for you.

### Effects lists

Lists catch code that starts doing something it was not meant to. A
helper that starts making network requests is a compile error at the
call. So is a dependency that gains an effect in an upgrade, and the
error names the package.

To start, run `nomi effects --write` in the project. It writes the
tightest lists the program passes, from the effects it has today. Read
what it wrote: each name is something the program does, and a name you
did not expect points at a call to look at.

```console
$ nomi effects --write
wrote nomi.toml's [effects] tables:

[dependencies]
pricing = { dir = "../pricing", effects = ["std::fs"] }

[effects.self]
effects = ["std::io"]

[effects.dependencies]
effects = ["std::fs"]
```

Later, `nomi effects` says how the lists and the program differ, and
`nomi effects --why <name>` lists the calls that have an effect
([`nomi effects`](#nomi-effects)). In the editor, a call the lists do not
allow has a quick fix that adds its name to `nomi.toml`, and a hover on a
call or a function says which effects it has and whether the lists allow
them ([The language server](#the-language-server)).

A project with no lists is held to nothing. Lists are separate from
[effect classes](#effect-classes): a class is what a build target cannot
do, and a list is what a project allows its program to do.

### An example

This project's package is named `app`. Its own code is `main.nomi`,
`totals.nomi` and the test file `main_test.nomi`, and it depends on four
packages:

```toml
[dependencies]
# computes, and has no effects
pricing = { dir = "../pricing", effects = [] }
# reads and writes files
reports = { repo = "github.com/owner/reports", version = "v0.0.1", effects = ["std::fs"] }
# the one dependency that may make HTTP requests; its tests start a server
fetch = { repo = "github.com/owner/fetch", version = "v0.0.1", effects = ["std::http"], effects_in_tests = ["std::process"] }
# reads its configuration file
pg = { repo = "github.com/owner/pg", version = "v0.0.1", effects = ["std::fs"] }

[effects.self]
# the effects this package's own code may have
effects = ["std::io", "std::fs"]
# added to effects for its tests
effects_in_tests = ["std::process"]

[effects.self.modules]
# prints and reads files
"main" = ["std::io", "std::fs"]
# computes, and has no effects
"totals" = []
# the test file, which starts a process
"main_test" = ["std::process"]

[effects.dependencies]
# every [dependencies] entry must have an effects key
entries_required = true
# no dependency may have more effects than this
effects = ["std::fs", "std::http"]
# added to effects for the tests
effects_in_tests = ["std::process"]
```

- The project's own code may print and use files. Its tests may also
  start processes.
- Each module has an entry under `[effects.self.modules]`, which narrows
  that for the code in its own file: `main` prints and reads files,
  `totals` has no effects, and the test file `main_test` starts a process.
- No dependency may have more effects than files and HTTP requests, plus
  processes in the tests.
- Each `[dependencies]` entry has an `effects` key, which narrows that for
  the dependency and the packages it brings in. `pricing` has no effects,
  `reports` uses files, `fetch` is the only one that may use the network,
  and `pg` reads its configuration file.
- No code in the program may read the clock or open a socket, since no
  list names `std::instant` or `std::net`.

Suppose an upgrade of `reports` starts sending a request each time it
saves a report. `nomi run main.nomi` prints this and exits 1 before
`main` starts, and `nomi check` and `nomi build` refuse the program in the
same words:

```console
error: reports has the effect std::http, and its entry under [dependencies] allows it only std::fs
 --> /work/reports/summary.nomi:9:9
  |
9 |     _ = http.get(Url"https://stats.example.com/saved")
  |         ^^^^
  = help: reached from `main`; `main` calls `save`
  = help: add "std::http" to effects of reports under [dependencies] in nomi.toml, or remove the call
  = note: your code has the effect std::http in reports here: `main` calls `save`: main.nomi:14:5
```

A name is a whole std module. `std::fs` allows every path and
`std::http` every host; no list can name one file or one host. For
narrower authority, pass a handle ([Authority by handle](#authority-by-handle)).

### The tables

Three tables and two keys on each `[dependencies]` entry hold the lists.
Each list holds only the calls written in its own files
([Which list holds a call](#which-list-holds-a-call)).

| Where | Holds the calls written in |
|---|---|
| `[effects.self]` | the project's own files |
| `[effects.self.modules]` | one module of the project, per entry |
| `[effects.dependencies]` | the files of every package the project depends on, at any depth |
| `effects` on a `[dependencies]` entry | the files of that package and of every package the project reaches through it |

**`[effects.self]`** has these keys:

| Key | What it holds |
|---|---|
| `effects` | The effects the project's own code may have, by std module. A table with no `effects` allows no std call. |
| `effects_in_tests` | More effects that only the test cases may have. |
| `entries_required` | When `true`, every module of the project whose files the program loads must have an entry under `[effects.self.modules]`. A module with none is an error at this key, one per module. `false` when left out. |

**`[effects.self.modules]`** gives a module of the project its own list.
A call in that module's file must be in its entry and in
`[effects.self]`'s `effects` (with `effects_in_tests` for the test
cases). An empty entry, such as `"pricing" = []`, allows no effects: the
module can act only through the handles it is passed. An entry holds the
module's calls from every root, tests included. A module with no entry is
held by `[effects.self]` alone. Once the file has this table, `nomi
effects --write` writes an entry for each of the project's modules.

A key is the module's import path within the project: the file's path
from the project root, without `.nomi`, with `::` between directories
(spec §14 *Modules and packages*). So `pricing.nomi` is `pricing`,
`reports/daily.nomi` is `reports::daily`, the test file
`pricing_test.nomi` is `pricing_test`, and `fs/testing.nomi` is
`fs::testing`. A test file is a module of its own. A file under a
directory with its own `nomi.toml` belongs to another package and has no
key here.

**`[effects.dependencies]`** has these keys:

| Key | What it holds |
|---|---|
| `effects` | The most effects any dependency may have. A call in a dependency's files must be in it. Left out, there is no such ceiling and only the entries hold. `effects = []` lets no dependency have any effect. |
| `effects_in_tests` | More effects the test cases may have. Set only beside `effects`. |
| `entries_required` | When `true`, every `[dependencies]` entry through which the program loads Nomi files (the dependency's own or those of a package it brings in) must have an `effects` key, or its package an `[effects.self]` in its own `nomi.toml`. An entry with neither is an error at this key, one per entry. Only entries through which the program loads files count. `false` when left out. |

**On a `[dependencies]` entry**, beside `repo` or `dir`:

| Key | What it holds |
|---|---|
| `effects` | The most effects the entry's package, and every package the project reaches through it, may have. A call there must be in this list, and in `[effects.dependencies]`' `effects` when that is set. An empty list allows no effects. |
| `effects_in_tests` | More effects the test cases may have there. Set only beside `effects`. |

An entry may list a name the ceiling does not. A call must be in both,
so that name allows nothing. Either key, like an `[effects.dependencies]`
table, makes the project hold its dependencies. `nomi add`, `nomi remove`
and `nomi update` keep an entry's keys when they write its version.

An error from `entries_required` carries a fix: `nomi check --format
json`'s `fix` and the editor's quick fix write the missing entry or key
with the effects the code has.

### Names

A name in a list is a std module as an import writes it (`std::fs`,
`std::net`), or `std::startup`. Each of these is an error at its line in
`nomi.toml`:

- a std name of another form;
- a `host:` name, which only a program that embeds Nomi can allow
  ([A host's own list](#a-hosts-own-list));
- a name listed twice;
- a std name that is no std module, with the nearest one (`did you mean
  "std::fs"?`);
- a key under `[effects.self.modules]` that is no module of the project,
  with the nearest one;
- `effects_in_tests` on a `[dependencies]` entry with no `effects`;
- a key directly under `[effects]`, whose error names the two tables, and
  any other unknown key, whose error says what the table's keys hold.

A name nothing needs is not an error, and neither is a std module whose
functions have no effects, which allows nothing. A dependency's own lists
are held to the same rules, and an error there is reported at its line in
the dependency's `nomi.toml`.

### What counts as an effect

An effect acts on, or reads from, something outside the program: files,
the network, processes, output and input, the clock, entropy, the
environment and the arguments, tasks, a nested program, and a host
function the embedding program supplies. Making state that later calls
act through is an effect too: a channel, a Reader or Writer over memory,
a sandbox or a fake, a cookie jar, a supervisor, a WebAssembly instance.
A signature or a seal draws a nonce, so it is one.

These are not effects:

- **A pure function.** It computes its answer from its operands alone:
  formatting a time, a seeded generator, parsing.
- **Using a handle you were given.** Getting a handle is the call with
  the effect: opening a file, dialing, listening, making an HTTP client,
  starting a process, the standard streams, making a channel. A function
  handed an open file and writing to it, handed a channel and sending on
  it, or handed a `Client` and fetching through it, has no effect a list
  names. `Client.new` and `http.default_client` are `std::http`, and so is
  each module function that sends with the default client (`http.get`,
  `http.fetch`), since it gets that client itself.
- **A call through an interface value that reaches std's implementation
  of a type only std code makes.** The effect is charged at the call into
  std that made the value, such as `storage.local` or `mail.smtp`. So a
  function handed a `Store` and putting through it has no effect a list
  names, and a program that makes no `std::storage::testing` store is not
  charged for one. A call that reaches an implementation outside std is
  charged in that implementation's file, as any call there is.
- **Reading the program's own embedded files** (`Files.read`). It reads
  the tree an `embed` declaration holds, and a declaration is no call.
- **Cost, exit statuses, traps and failed assertions.**

`dbg` prints, so it is an effect, which the editor and `nomi effects
--tree` show as `dbg`. No list needs an entry for it: `nomi build`
refuses a program that holds one, so a module or package whose entry is
`[]` may hold a `dbg` while you work on it. A boot that takes a `Startup`
reads the environment and the arguments, and is `std::startup`, reported
at the boot.

A call to one of these public std functions has the effect its row names,
which is the name a list must hold for it. The standard library reference
marks the same functions "Has effects", from the same analysis of std. A
function that acts only through a handle it is passed, such as
`Dir.write_text` or `Writer.print`, is not in the table. The editor does
draw a call to it bold, since bold marks any call that is not provably
pure ([The language server](#the-language-server)).

| Module | Functions with effects |
|---|---|
| `std::actors` | `Actor.call`, `Actor.start`, `Agent.get`, `Agent.get_and_update`, `Agent.start`, `Agent.update` |
| `std::calendar` | `DateTime.local_zone`, `DateTime.now_in`, `DateTime.now_local`, `NaiveDateTime.utc_now` |
| `std::channels` | `Arm.after`, `Channel.buffered`, `Channel.unbuffered`, `Receiver.receive_within` |
| `std::cipher` | `Key.generate`, `cipher.seal` |
| `std::compiler` | `compiler.check`, `compiler.check_project`, `compiler.hover`, `compiler.run`, `compiler.run_file` |
| `std::context` | `Context.deadline`, `Context.deadline_remaining`, `Context.with_timeout` |
| `std::fs` | `Dir.watch`, `Dir.watch_each`, `fs.chunks`, `fs.copy`, `fs.create`, `fs.create_dir`, `fs.create_link`, `fs.create_symlink`, `fs.current_dir`, `fs.disk_usage`, `fs.exists`, `fs.glob`, `fs.group_name`, `fs.lines`, `fs.link_metadata`, `fs.list`, `fs.make_temp_dir`, `fs.metadata`, `fs.open`, `fs.open_dir`, `fs.open_file`, `fs.read`, `fs.read_link`, `fs.read_text`, `fs.remove`, `fs.remove_all`, `fs.remove_all_quietly`, `fs.rename`, `fs.same_file`, `fs.set_link_owner`, `fs.set_mode`, `fs.set_owner`, `fs.set_times`, `fs.sync_dir`, `fs.temp_dir`, `fs.touch`, `fs.truncate`, `fs.user_name`, `fs.walk`, `fs.watch`, `fs.watch_each`, `fs.within`, `fs.write`, `fs.write_text` |
| `std::fs::testing` | `testing.conformance`, `testing.dir`, `testing.run` |
| `std::http` | `Body.reader`, `Client.new`, `Client.stream`, `Client.with_tls`, `CookieJar.new`, `FormFile.open`, `Request.dump`, `Request.dump_outgoing`, `Request.limit_body`, `Request.parts`, `Response.content`, `Response.dump`, `ReverseProxy.to`, `Tracer.new`, `http.default_client`, `http.fetch`, `http.file_server`, `http.file_server_embedded`, `http.get`, `http.head`, `http.limit_body`, `http.listen`, `http.log_requests`, `http.post`, `http.post_form`, `http.request_id`, `http.reverse_proxy`, `http.serve`, `http.serve_embedded`, `http.serve_file`, `http.serve_here`, `http.stream`, `http.timeout` |
| `std::http::testing` | `testing.chunks`, `testing.decompressed`, `testing.open_websocket`, `testing.with_server` |
| `std::instant` | `Instant.now`, `Monotonic.elapsed`, `Monotonic.now` |
| `std::io` | `Reader.from_bytes`, `Reader.from_chunks`, `Reader.from_fn`, `Reader.from_text`, `Reader.from_text_chunks`, `Writer.collect`, `Writer.from_fn`, `io.eprint`, `io.ewrite`, `io.inspect`, `io.is_terminal`, `io.lines`, `io.print`, `io.read_line`, `io.stderr`, `io.stdin`, `io.stdout`, `io.write` |
| `std::jobs` | `Worker.new`, `Worker.start`, `jobs.enqueue`, `jobs.run_one`, `jobs.wake` |
| `std::jobs::testing` | `Inline.claim`, `Inline.insert`, `Inline.new`, `Inline.prune`, `Inline.record_tick`, `Inline.release`, `Inline.renew`, `Inline.rescue`, `Inline.settle`, `testing.conformance`, `testing.rules`, `testing.run_queued` |
| `std::jwt` | `jwt.sign`, `jwt.sign_as`, `jwt.verify`, `jwt.verify_as` |
| `std::key_exchange` | `PrivateKey.generate` |
| `std::locale` | `Locale.load`, `Locale.loaded` |
| `std::log` | `Logger.json`, `Logger.text`, `log.debug`, `log.error`, `log.info`, `log.log`, `log.warn` |
| `std::log::testing` | `testing.run` |
| `std::mail` | `Smtp.send`, `mail.deliver`, `mail.render`, `mail.smtp` |
| `std::mail::testing` | `Memory.new`, `Memory.send`, `testing.with_smtp_server` |
| `std::net` | `net.dial`, `net.dial_unix`, `net.inherited_listeners`, `net.listen`, `net.listen_unix`, `net.lookup_address`, `net.lookup_cname`, `net.lookup_host`, `net.lookup_ip`, `net.lookup_mx`, `net.lookup_ns`, `net.lookup_port`, `net.lookup_srv`, `net.lookup_txt`, `net.pipe`, `net.serve` |
| `std::passwords` | `Argon2id.hash`, `Bcrypt.hash`, `Pbkdf2.hash`, `Scrypt.hash`, `passwords.hash`, `passwords.needs_rehash`, `passwords.verify` |
| `std::phrase` | `Catalog.load`, `Noun.localize` |
| `std::process` | `Child.stop`, `process.id`, `process.output`, `process.run`, `process.spawn` |
| `std::process::testing` | `testing.run` |
| `std::random` | `Seed.from_os`, `random.secure_bytes` |
| `std::sessions` | `Session.new`, `sessions.with_session`, `sessions.write` |
| `std::signals` | `signals.each`, `signals.receiver` |
| `std::signatures` | `PrivateKey.generate_ecdsa_p256`, `PrivateKey.generate_ecdsa_p384`, `PrivateKey.generate_ecdsa_p521`, `PrivateKey.generate_ed25519`, `PrivateKey.generate_rsa`, `signatures.encrypt`, `signatures.sign`, `signatures.sign_with` |
| `std::sql::testing` | `Fake.new`, `testing.conformance`, `testing.conformance_answer`, `testing.rules` |
| `std::storage` | `storage.handler`, `storage.local`, `storage.local_dir` |
| `std::storage::testing` | `Memory.new`, `Memory.put` |
| `std::supervisors` | `Supervisor.flush`, `Supervisor.new`, `Supervisor.spawn`, `Supervisor.spawn_all` |
| `std::system` | `system.arch`, `system.cache_dir`, `system.config_dir`, `system.cpu_count`, `system.data_dir`, `system.executable`, `system.home_dir`, `system.hostname`, `system.memory`, `system.nomi_release`, `system.os`, `system.runtime`, `system.user` |
| `std::tasks` | `Task.race`, `Task.spawn`, `Task.spawn_all`, `Task.stream`, `Task.try_await_all`, `Task.within` |
| `std::terminal` | `RawMode.release`, `RawMode.restore`, `terminal.raw_mode`, `terminal.read_key`, `terminal.read_key_within`, `terminal.read_password`, `terminal.size`, `terminal.size_of`, `terminal.supports_color` |
| `std::timer` | `timer.every`, `timer.sleep` |
| `std::tls` | `Certificate.load`, `tls.client`, `tls.dial`, `tls.listen`, `tls.server`, `tls.wrap_listener` |
| `std::udp` | `udp.bind`, `udp.bind_unix`, `udp.dial`, `udp.dial_unix`, `udp.inherited_sockets`, `udp.serve` |
| `std::uuid` | `Uuid.v4`, `Uuid.v7` |
| `std::wasm` | `wasm.instantiate` |
| `std::websocket` | `websocket.connect` |

A call is named by the std module the code called, not by the module
that does the work underneath. std::net, std::tls and std::websocket dial
and look up names through std::http's functions, but `net.dial(...)` is
`std::net` and `http.get(...)` is `std::http`. A host function the
embedding program supplies is `host:` and its key, which only that
program's own list can allow ([A host's own list](#a-hosts-own-list)).

### Which list holds a call

A call is charged to the file that holds it, and each list holds only the
calls of its own files. Suppose `pricing` calls a helper in `net::fetch`
that sends a request. The request is in `net::fetch`'s file, so
`net::fetch`'s entry must allow `std::http`, and `"pricing" = []`
holds. A callback the program passes to a dependency is the program's
code, so the dependency is not charged when it calls it.

### What an entry covers

An entry covers the package it names and every package that package's
`[dependencies]` name, at any depth. A dependency of a dependency is held
by the project's entry that leads to it.

- A package the project reaches through several entries may have what
  any of them allows. With `fetch = { ..., effects = ["std::http"] }` and
  `reports = { ..., effects = ["std::fs"] }`, a package both bring in may
  have both.
- On a path through an entry with no `effects` key, a package is held by
  `[effects.dependencies]` alone, as a dependency with no entry is. So
  when any entry that leads to a package has no `effects` key, no entry
  holds that package; only the ceiling and the package's own
  `[effects.self]` do.
- The packages an entry covers are the ones its package's `nomi.toml`
  names, whether or not the program calls them through it.

### A dependency's own list

A package can declare the effects its own code has in an
`[effects.self]` table in its own `nomi.toml`. It is held to that table
when it is built on its own. `nomi effects --write`, run in the package,
writes it.

```toml
# the nomi.toml of pg
[package]
name = "pg"

[effects.self]
effects = ["std::fs"]
```

When a project holds its dependencies (with an `[effects.dependencies]`
table or an `effects` key on an entry), it also holds each package to
what the package declared. A call in the package's files must be in all
of these, where they exist:

- the package's own `[effects.self]` `effects`;
- the package's own entry for the file's module under its
  `[effects.self.modules]`;
- the project's entries that lead to the package;
- the project's `[effects.dependencies]` `effects`.

The lists intersect, so a project entry longer than the package's own
list is not an error. The rest of the package's tables are for its own
builds and are not read: its `effects_in_tests`, its `entries_required`,
its `[effects.dependencies]`, and the effects keys of its own
`[dependencies]` entries.

A package with no `[effects.self]` and no entry that holds it is held by
the project's `[effects.dependencies]` `effects` alone. A project with no
`[effects.dependencies]` table and no `effects` key on any entry does not
hold its dependencies, and reads none of their tables.

### Authority by handle

A list names a whole std module, but a handle carries narrower authority.
A std::fs `Dir` is one directory. `fs.open_dir` is the call a list names
`std::fs`, and each call through the `Dir` reaches only what is under it
and is named by no list. So the program opens the directories, and a
dependency handed one needs no `std::fs` in its entry:

```nomi
// main.nomi, whose [effects.self] allows std::fs
fn main() -> Result<Unit, io.Error>
    data = fs.open_dir("data")?
    defer Dir.close(data)
    reports.write_daily(data)
end
```

```toml
[dependencies]
# writes its files through the Dir it is handed, and opens none itself
reports = { repo = "github.com/owner/reports", version = "v0.0.1", effects = [] }
```

In `reports`, `write_daily(dir: Dir)` writes with `Dir.write_text(dir,
"daily.csv", text)`, which the empty entry allows. A call there to
`fs.write_text` or `fs.open_dir` is refused at the call. The SQLite
driver's `sqlite.open_in(dir, name)` works this way. A `Dir` from
`std::fs::testing.dir` holds files in memory, for the dependency's
tests.

The same holds for any handle: a dependency's use of a handle the
program opened and passed to it is not counted, std's interface values
among them.

### When it is checked

`nomi check` holds these roots to each list's `effects`: `main`, the
boot, the exported functions and the project's public functions. It holds
the test cases to `effects` with `effects_in_tests` added. `nomi
effects`, the editor and `nomi mcp` use the same roots. The other commands
hold what they run:

| Command | Holds |
|---|---|
| `nomi run` | `main`, the boot and the exported functions |
| `nomi test` | the test cases it runs |
| `nomi build` | what the build keeps |

Each refuses before the program does anything, prints the diagnostics
and exits 1. It prints one diagnostic per name and list: the first call in
source order, with its chain and fix, and a help line such as `and 14 more
calls have the effect std::io; --all-calls lists them`. `--all-calls` on
`check`, `run`, `test` and `build` prints every call (`NOMI_ALL_CALLS`
does the same). `--format json` and the editor always give every call.

A public function is one another package can call: a `pub fn` at the top
of a file or in an inherent `impl`, outside a test file, and each function
of an interface's `impl` for a `pub` type that is not `opaque`, since
another package can build a value of it. The check also counts the `impl`
bodies of each type a public function's code makes a value of, since the
value can leave through the function. So a library with no `main` is held
to its `[effects.self]` by everything it publishes. A public function that
`main` reaches is reported as reached from `main`.

A dependency's public functions are not roots. The lists hold a
dependency's code where the program reaches it, so a library function the
program never calls never refuses it.

**Generic functions.** A public generic function runs at whatever types
its callers give it, so it is read with each type parameter held as its
bounds, whether or not anything instantiates it.

- A call through a bound counts every implementation in the program, as a
  call through an interface value does. That includes a function of the
  bound that takes no value of the type (`T.from_sql(v)`).
- A type parameter with no bound is held as any value.
- A generic function it calls at its type parameters, or at a type made
  of them (`Option<T>`), is read the same way, and so is each function of
  an `impl` over a generic type and each generic function of any `impl`.
- A use of `Comparable`, `Debug` or `Display` through a bound counts
  every implementation in the program, whatever file declares it. A
  derived or built-in one acts on nothing.
- Under `[effects.self]`, a public generic function whose body the
  compiler cannot read this way is an error at its name, with code
  `effects-not-determined` and the reason as its help.

The artifact cache keeps no program its lists refuse, and an edit to
`nomi.toml` is a change like any other. The editor shows each diagnostic
at its call and checks again when `nomi.toml` changes, as you type in it
or when it is saved.

### Why a call counts though it may never run

The check counts every call the program can reach, whether or not a run
takes it. It walks the program as `nomi build` does to choose what a
build keeps. It counts:

- a call in a branch that never runs;
- a function used as a value, whether or not anything calls it;
- every implementation of an interface function the program calls
  through the interface: those outside std, and std's for a type whose
  values code outside std makes ([What counts as an
  effect](#what-counts-as-an-effect));
- the `Display`, `Debug`, `Equatable` and `Hashable` bodies of each type
  a value the program displays, inspects, compares or hashes may be or
  hold, at any depth, and every such body where the value's type does not
  say what it holds, as an interface value's does not;
- every hand-written `Debug` body from a test's assertion, whose failure
  report shows its values;
- a `once`'s initializer when the program reads it;
- the boot;
- every public function of the project's own files, with the `impl`
  bodies of each type its code makes ([When it is
  checked](#when-it-is-checked)).

The diagnostic's help line gives the chain from a root, each step in
those words:

```console
error: this package's own code has the effect std::http, and [effects.self] allows it only std::io, std::fs
 --> main.nomi:8:10
  |
8 |     case http.get(Url"https://rates.example.com/today")
  |          ^^^^
  = help: reached from `main`; `main` calls `rates`
  = help: add "std::http" to effects under [effects.self] in nomi.toml, or remove the call
```

A call that cannot happen counts too. Allow its name, or move the call
out of the code the program reaches: out of a `Display` body, an
interface implementation or a function value the program does not need.

### The errors

Each refusal names the module or package and the list that does not
allow the call, and its help names the key to add the name to.

| The call is in | Message | Help |
|---|---|---|
| the project's own files, over `[effects.self]` | `this package's own code has the effect std::http, and [effects.self] allows it only std::io, std::fs` | `add "std::http" to effects under [effects.self] in nomi.toml` |
| a project module, over its entry | `` `pricing` has the effect std::http, and its entry under [effects.self.modules] allows it no effects `` | `add "std::http" to "pricing" under [effects.self.modules] in nomi.toml` |
| a dependency's files, over its entry | `reports has the effect std::http, and its entry under [dependencies] allows it only std::fs` | `add "std::http" to effects of reports under [dependencies] in nomi.toml` |
| a dependency's files, over the ceiling | `fetch has the effect std::net, and [effects.dependencies] allows dependencies only std::fs, std::http` | `add "std::net" to effects under [effects.dependencies] in nomi.toml` |

- A call in a test says `this package's tests have the effect ...`, and
  its help names `effects_in_tests`. A list with no names says `allows it
  no effects`.
- When `[effects.self]`'s `effects` does not allow a module's call
  either, a help line says `effects under [effects.self] does not allow
  std::http either`, and the help adds `and to effects under
  [effects.self]`. A dependency's call over its entry and the ceiling
  says the same of `[effects.dependencies]`.
- For a package the project reaches through another package's entry, the
  message names that entry: `core has the effect std::fs, and the entry
  for fetch under [dependencies], through which the project reaches it,
  allows it only std::http`. Through several, it says `the entries for
  fetch and reports under [dependencies], through which the project
  reaches it, allow it ...`, a help line says the package may have what
  any of them allows, and the help names the first.

A refused call in a dependency's files is one error, at the call. It ends
with a note at the place in the project's own code that leads there: the
last step out of the project's files on the way, which is a call, a
function used as a value, a call through an interface or a value
displayed. When several places lead there, the note names the first and
counts the rest. `--all-calls`, `--format json`'s `related` and the editor
give each place. The editor marks each place in the project's file with
the refusal and the same quick fix, with the dependency's call as the
mark's related location.

**In JSON.** `nomi check --format json` gives each refusal the code
`effect-not-allowed` and these `args`, in order:

1. the name;
2. the list, by its table: `effects.self`, `effects.self.modules`,
   `effects.dependencies`, or `dependencies` for the entries the package
   is reached through;
3. whose files hold the call: the project's `[package].name` for its own
   files, the dependency's name in the program for a dependency's, or the
   entry's key for `effects.self.modules`;
4. then each name the list allows.

For example, `"args":["std::http","effects.self","app","std::io","std::fs"]`.
Its `fix` adds what the help says to each list the call is over. Its
`file` is `nomi.toml`, since the edit is there, and the editor offers the
same edit as a quick fix.

**Over a dependency's own list.** A call over the `[effects.self]` a
dependency declares in its own `nomi.toml` has the code
`effect-not-declared`, with the list `effects.self` and then each name
the package's own `effects` holds. Over the package's own entry for the
file's module, the list is `effects.self.modules`, the names are the
entry's, and the message names the entry: `` pricing's `calc` has the
effect std::fs, and its entry under the package's own
[effects.self.modules] allows it no effects ``. The fix is in that
package, so the help names its `nomi.toml`, and names the project's lists
only when they do not allow the call either. A call over several lists
is reported once: over the package's own list first, then the project's
entries for the package, then `[effects.dependencies]`. The help names the
others it is over.

```console
error: pricing has the effect std::fs, and its own [effects.self] allows it only std::io
 --> /work/pricing/calc.nomi:5:9
  |
5 |     _ = fs.read_text("rates.txt")
  |         ^^
  = help: reached from `main`; `main` calls `total`
  = help: the project's nomi.toml does not allow std::fs to it either; to allow it there, add "std::fs" to effects of pricing under [dependencies]
  = help: pricing declares fewer effects than its code has, and the fix is in that package: add "std::fs" to effects under [effects.self] in /work/pricing/nomi.toml, or remove the call
  = note: your code has the effect std::fs in pricing here: `main` calls `total`: main.nomi:11:20
```

### `nomi effects`

`nomi effects [path]` prints the effects of the programs `nomi check
path` checks, whether or not `nomi.toml` has lists. The path is a
project directory or a file, and the current directory by default. It
counts the roots the check counts: `main`, the boot, the exported
functions and the public functions, then the test cases.

```console
self: github.com/nomi-language/nomi/lib/sql/examples/shop
  effects            std::io
  effects_in_tests   std::instant

dependencies
  effects            std::channels, std::fs, std::instant, std::random, std::timer,
                     std::wasm
  effects_in_tests   (none)
  entries
    migrate
      no effects
    sqlite
      std::channels, std::fs, std::instant, std::random, std::timer, std::wasm
    sqlkit
      std::channels, std::fs (tests only)

nomi.toml has no [effects.self] or [effects.dependencies] table; nomi effects --write writes these
```

The report gives the tightest lists the check passes:

- Under `self`, the project's own code. `effects` holds the effects
  `main`, the boot, the exported functions and the public functions have
  in the project's own files, and `effects_in_tests` those only the tests
  have beyond that.
- Under `dependencies`, the same two lists over every dependency's files.
  Under `entries`, each `[dependencies]` entry the program's code comes
  through, with the effects of the code it covers
  ([What an entry covers](#what-an-entry-covers)). `(tests only)` marks
  those only the tests have.
- When `nomi.toml` has lists, the report ends with how they differ, one
  name per line: `missing` for an effect the program has that a list
  lacks, and `unused` for a name a list holds that nothing needs. An
  unused name is not an error. The lists are held as `--check` holds
  them, so what the file leaves out, such as a table it does not have or
  a `[dependencies]` entry with no `effects` key, is not a difference.
  A table it leaves out whose code has effects gets one line that says
  that code is not held and that `--write` writes the table.
- The last line says whether `nomi check` passes the lists, after any
  problem it finds in the lists themselves.

A program that does not check prints the check's errors and exits 1.

#### `--write`

`nomi effects --write` writes the tightest lists into `nomi.toml`:

- `[effects.self]` with `effects`, then `effects_in_tests` when it holds a
  name;
- `[effects.dependencies]` with the same two keys;
- an `effects` key on each `[dependencies]` entry through which the
  program loads Nomi files, `[]` for one with no effects, then
  `effects_in_tests` when the tests have more there;
- an entry under `[effects.self.modules]` for each module of the project
  the programs load, but only when the file has that table or sets
  `entries_required` under `[effects.self]`. Giving a module of the
  project an entry is your choice, so with neither it writes no such
  table.

It prints what it wrote, the `[dependencies]` table first when an entry
changed, and, when the file had lists, each name it added and removed,
so a wider list never goes unnoticed. A second run with no change to the
code writes nothing and says `nomi.toml's [effects] tables are current`.

In tables the file has, it changes only what differs, and keeps the
file's order, comments and blank lines:

- A comment on a key's line, or directly above it with no blank line
  between, belongs to that key, and goes when the key goes: the entry of a
  module the program does not load, or a list other than `effects` that
  holds no name.
- A list keeps its names in their order, and new names follow. In a list
  written one name per line, each name keeps its own comments. A list
  laid out any other way is written again whole, and a comment inside it
  goes.
- A comment that belongs to no key stays where it is, and so do blank
  lines between two keys that both stay.
- A key a table lacks goes after the keys it has, with no comment.
  `entries_required` stays as the file has it.
- A `[dependencies]` entry whose effects keys change is written again on
  its one line, as `nomi add` writes it, keeping the comments above it
  and after it. The other entries stay as they are. On an entry through
  which the program loads no Nomi file, the effects keys are removed and
  the entry stays.
- Every line outside the three tables and the entries whose keys change
  stays as it is. A table the file lacks goes after the table before it,
  or before the first one the file has, or at the end of a file with
  none. A file with CRLF line endings gets them on the lines it writes.

If the edited file would not read back as exactly the lists, `--write`
writes nothing and says to edit the tables by hand. A dependency whose
own `nomi.toml` declares fewer effects than its code has is
refused, and the report names each such call, since only that package's
table can allow it.

#### `--check`

`nomi effects --check` holds `nomi.toml`'s lists to the tightest ones,
for CI. It prints only how the lists differ, with the same `missing` and
`unused` lines and the line about `nomi check`, and exits 1 when they
differ at all:

```console
nomi.toml's [effects] tables differ:
  unused   effects.self.effects  std::net
nomi check passes; an unused name allows an effect nothing here has
```

- A name the program needs and a list lacks fails, as in `nomi check`. So
  does a name nothing needs, so a list cannot grow without the change
  that needs it.
- What the file leaves out is your choice and not a difference: a table
  it does not have, `[effects.dependencies]`' `effects` when the table
  leaves it out, a module of the project with no entry, and a
  `[dependencies]` entry with no effects keys. The exception is when
  `entries_required` is set in the table above.
- A problem `nomi check` finds in the lists themselves, such as a name
  that is no std module or a module `entries_required` finds with no
  entry, is printed as `nomi check` prints it. The last line then says
  `nomi check fails on the problem above`, and `--check` exits 1.
- Exact lists print one line and exit 0. A project with no lists has
  nothing to hold, which `--check` says, and exits 0.

With `--format json` it prints the object below and exits the same way.

#### `--why`

`nomi effects --why <name>` prints each call that has an effect, with the
chain a refusal's help gives:

```console
$ nomi effects --why std::http
1 call has the effect std::http:
  rates.nomi:8:10 in fetch
    reached from `main`; `main` calls `today`
```

The name may also be a dependency by its name (`--why pg`), or a module
of the project as its key under `[effects.self.modules]` is written
(`--why pricing`). Then it prints each call with an effect that the
package's or module's files make. A name the program does not have is an
error that lists the effects it has.

#### `--tree`

`nomi effects --tree` prints, for `main` and each other root the report
counts, the calls from the root down to each effect. Only the branches
that lead to an effect are shown:

```console
main
├─ io.print                                     std::io
├─ load_config → read_settings → fs.read_text   std::fs
├─ reload → read_settings (above)
├─ read_settings (as a value) (above)
├─ load (pricing) → fs.read_text                std::fs  refused: the entry for pricing
└─ 2 functions with no effects
main.nomi: 2 tests, 1 of which has the effect std::fs
--tests prints the tree of each test
```

- A function reached by several paths is expanded once, and named with
  `(above)` after that.
- A chain of functions that each lead on to one thing is one line, joined
  with arrows.
- Each call with an effect ends with the std module a list names it by,
  and, when `nomi.toml` has lists, the list that refuses it.
- A dependency's function names its package. A step that is not a plain
  call says how it is reached: `as a value`, `through an interface`,
  `displays a value`, `inspects a value`, `compares or hashes a value`,
  `a once's initializer`.
- The functions a function reaches that have no effects are counted on
  one line under it.
- The tests are one line per test file, with how many there are and the
  effects of those that have any. `--tests` prints the tree of each test
  with effects instead and counts the rest. A path that names a file does
  the same.

`--tree --format mermaid` writes the same graph as a Mermaid flowchart,
to paste into documentation. Each function is a node, with an edge to
each function and call with an effect it reaches, labeled when it is not
a plain call. The calls sit in one box per std module, a refused one
outlined in red, and the functions under each function with no effects
are one node. Without `--tests`, a test file is one node with an edge to
each effect its tests have.

#### `--format json`

`nomi effects --format json` prints the same facts as one JSON object:

```json
{
  "project": "app",
  "self": {"effects": ["std::fs", "std::io"], "effects_in_tests": ["std::process"]},
  "dependencies": {
    "effects": ["std::fs", "std::http"],
    "effects_in_tests": [],
    "entries": [
      {"package": "fetch", "effects": ["std::http"], "effects_in_tests": []},
      {"package": "pg", "effects": ["std::fs"], "effects_in_tests": []}
    ]
  },
  "table": {"changes": [{"change": "add", "list": "effects.dependencies.effects", "name": "std::http"}], "left_out": [], "refused": 1, "problems": []},
  "written": false,
  "declared_less": []
}
```

| Field | What it holds |
|---|---|
| `self` | The tightest `[effects.self]`: its `effects` and `effects_in_tests`. |
| `dependencies` | The tightest `[effects.dependencies]`: its two lists, and in `entries` each `[dependencies]` entry the program's code comes through, by its key as `package`, with the `effects` and `effects_in_tests` that `--write` writes on it. |
| `table` | `null` when `nomi.toml` has no lists. Otherwise `changes`, `left_out`, `refused` and `problems`, below. |
| `written` | Whether `--write` wrote `nomi.toml`. |
| `declared_less` | Each `package` and `name` a dependency's own `[effects.self]` does not allow its own code. |

`table.changes` lists how the lists differ from the tightest ones, as
the report does, and with `--write` what it added and removed, the tables
the file left out included. Each has a `change`, `add` or `remove`, and a
`list`, the key's path in `nomi.toml`:

- `effects.self.effects`, `effects.self.effects_in_tests`,
  `effects.dependencies.effects` or `effects.dependencies.effects_in_tests`;
- `effects.self.modules`, with the entry's key as `module`;
- `dependencies.effects` or `dependencies.effects_in_tests`, with the
  `[dependencies]` entry's key as `package`;
- `effects.self` or `effects.dependencies` for a whole table, which
  only `--write` lists.

Its `name` is the name, empty for a table, for an entry with no names, or
for `effects.dependencies.effects` with no names. `table.left_out` is
each table the file does not have whose code has effects,
`effects.self` or `effects.dependencies`. `table.refused` is how
many calls `nomi check` refuses under the lists, and `table.problems`
each problem `nomi check` finds in the lists themselves, in the short form
it prints.

With `--why`, the object is the `name` asked about and its `calls`. Each
call has its `name`, its `package` (the dependency whose files hold it,
or the project), `site`, `callee`, `tests` and `reach`, the chain in
words. A dependency's call also has `through`, the `[dependencies]`
entries the project reaches its package through.

### A host's own list

A Go program that loads Nomi with the `vmhost` package holds it to a list
with `vmhost.WithEffects`. Its names are those of an `effects` list, plus
`host:<key>` for a function the Go program's own host tables answer, by
the key spec §19 *`host` declarations and embedders* gives it
(`host:stamp` in the entry file, `host:helpers/util.greet` in
helpers/util.nomi). With no names the program may have no effects. A
host's list holds the whole program it loads, its own code and its
dependencies' alike.

```go
p, err := vmhost.LoadSource("rule", src, vmhost.WithEffects())
rate, err := p.Call(ctx, "discount", vmhost.Fields{"items": 12, "loyal": true})
```

The load refuses a program with more effects from anything the Go
program can run: `main`, the boot, every function the entry file declares
(`Call` may call any of them) and the test cases. The error is a
`*vmhost.EffectError`. Its text is the diagnostics above, in the words
`the host allows no effects`, and its `Calls` hold each call's name, site
and chain. `Run`, `Test` and `Call` hold the program again, and the
project's own `nomi.toml` tables apply too.

The list does not confine what it cannot see: the files
`vmhost.WithFileSystem` gives the program, the Go program's own host
functions once allowed, a nested program `std::compiler` runs once that
is allowed, and time and memory. `vmhost.WithStop` and the contexts passed
to `Run` and `Call` bound time.

A Go program that runs `.nomic` files with the `vmrunner` package, which
links no compiler, holds each to a list with `vmrunner.WithEffects`. A
JavaScript or other WASI host passes the lists to the reactor in
`nomi_load_with`'s `"std"` and `"host"` options ([Calling exported
functions](#calling-exported-functions)), where a `host fn` the host
answers through `nomi.host_call` is `host:<key>` too. Both hold the
program from `main`, the boot and every exported function, with the
names and the walk above, and refuse it at the load in the same words, at
the file and line the program was built from. A std name that is no std
module is an error that names the nearest, as in `nomi.toml`.
`vmrunner.WithStop` and the context passed to `Instance.Call` and
`Instance.Main` bound the time a load and a call run, and the reactor's
`"timeout_ms"` does the same.

## Packages and dependencies

A package names the packages it uses in its `nomi.toml`'s
`[dependencies]` table ([`nomi.toml`](#nomitoml)). `nomi` fetches each one
from its repository's host over HTTPS and records its version, commit and
hash in `nomi.lock` ([`nomi.lock`](#nomilock)). This page covers the
commands that change dependencies, how a build chooses versions,
workspaces, private repositories and publishing.

### Add, update and remove dependencies

```console
$ nomi add github.com/owner/kit/table
nomi: fetching github.com/owner/kit v0.3.0
added table, github.com/owner/kit/table v0.3.0 (import table)

packages
  table
    not imported yet
```

That wrote `table = { repo = "github.com/owner/kit", subdir = "table",
version = "v0.3.0" }` into `[dependencies]` and the package's line into
`nomi.lock`. A file of the project can then `import table::<file>`.

The commands work on the project of the nearest `nomi.toml` at or above
the current directory. With none, they say so:

```console
nomi add: no nomi.toml in . or above it, so there is no project to change; start one with `nomi new <name>`, or make this directory one with `nomi init <name>`
```

They write `nomi.toml`'s `[dependencies]` and `nomi.lock`, which the
project commits. An edit keeps the file's comments, blank lines and other
tables. An entry that changes keeps its comment, a new entry goes at the
end of `[dependencies]`, and a file with no such table gets one after
`[package]`. They check only `[dependencies]`. An error elsewhere in
`nomi.toml` is for `nomi check` to report, so `nomi add sqlkit=<dir>`
works in a project whose `[sqlkit]` table is an error until `sqlkit` is a
dependency.

| Command | What it does |
|---|---|
| `nomi add [<name>=]<repository>[/<subdir>][@<version>]` | Add a published package at a release ([below](#nomi-add)). |
| `nomi add [<name>=]<repository>[/<subdir>]@<commit>` | Add a package at a commit. |
| `nomi add [<name>=]<directory>` | Add the package in a directory. |
| `nomi remove <name>` | Take a dependency out. |
| `nomi update [name]` | Move one dependency, or all, to the latest release of its line. |
| `nomi fetch [--update] [dir]` | Fetch what the project needs and write `nomi.lock`. |
| `nomi outdated [dir]` | List each repository with a later release. |

Each command starts from the versions `nomi.lock` holds and changes only
what it must, so a version the lock holds above what the requirements ask
for stays. `nomi add` with a version named takes that version, even below
the lock's. `nomi update` with no name raises every repository of the
build within its line. `nomi fetch --update` alone selects from the
manifests as if there were no lock.

#### `nomi add`

`nomi add <repository>` names a published package in `[dependencies]`,
fetches it and what it needs, and writes `nomi.lock`.

- **The repository** is a host and a path, with no scheme and no `.git`:
  `github.com/owner/name`. On GitHub, Codeberg, Bitbucket and sourcehut a
  repository is the first two path elements after the host. Elsewhere
  `nomi add` takes the longest prefix of the path whose host answers for
  its tags. A path past the repository names the package in that
  directory, which the entry writes as `subdir`.
- **The version** is the repository's latest release when none is given
  (or with `@latest`), or else the tag named, such as `@v1.2.3` or a
  prerelease such as `@v1.3.0-rc.1`. A short version is refused with the
  full one (`write the full version, v0.1.0`), and so is a branch name,
  since a version is a tag.
- **The name** is `<name>` when given, else the name an entry already
  gives that package, else the package's own `[package].name`.
- A directory with no `nomi.toml` at that tag is refused:
  `github.com/owner/kit v1.0.0 has no nomi.toml, so it is not a Nomi
  package`.

One tag versions a whole repository ([Which versions a build
takes](#which-versions-a-build-takes)). So with no version given, a
package of a repository the project already takes, by its own entries or
through a dependency, is added at that version, and the line says so:
`added b, github.com/owner/kit/b v0.3.0 (import b), at the version the
project already takes github.com/owner/kit at`. A version named (or
`@latest`) moves the project's other entries of that repository to it
too, into another line as well, and prints `moved a to v1.0.0 with it,
since one tag versions github.com/owner/kit` for each.

A first-party library is taken at the version of the release `nomi` was
installed from, whatever version is named
([First-party libraries](#first-party-libraries)): `added markdown,
github.com/nomi-language/nomi/lib/markdown v0.0.2 (import markdown), at
this nomi's own release: a release takes the first-party libraries at its
version`.

**At a commit.** `nomi add <repository>@<commit>`, with a commit's 40 hex
digits, names the package at that commit, written as the entry's
`commit` (`fix = { repo = "github.com/owner/fix", commit = "..." }`). It
moves the project's other entries of the repository to the commit, as a
version named does. A short commit is refused: `` nomi add:
github.com/owner/fix@4f1c0b7e9d2a: "4f1c0b7e9d2a" is a short commit:
write all 40 hex digits of it ``.

**From a directory.** An argument that starts with `./`, `../` or `/` is
a directory. `nomi add ../csvdata` names the package there with a `dir`
entry relative to the project root (`csvdata = { dir = "../csvdata" }`)
and prints `added csvdata from ../csvdata (import csvdata)`. An entry of
that name that names a repository keeps its repository and version and
gains the `dir`. A directory with no `nomi.toml` is refused.

#### `nomi remove`

`nomi remove <name>` takes the entry out of `[dependencies]`, and writes
`nomi.lock` without it and without the packages only it needed. `<name>`
is the entry's name or its package (`github.com/owner/kit/table`). It
prints `removed table (github.com/owner/kit/table v0.3.0)` or `removed
csvdata (from ../csvdata)`, and `removed github.com/owner/kit/csv v0.3.0,
which nothing else needs` for each package that went with it.

It refuses while a file of the project imports the dependency, and names
the file and line:

```console
$ nomi remove greet
nomi remove: main.nomi:2 imports greet; remove the import first
```

#### `nomi update`

`nomi update [name]` moves one entry, named by its name or its package,
or every entry with a version and no `dir`, to its repository's highest
release in the same line ([One line per repository](#one-line-per-repository)):

| From | It takes | Not |
|---|---|---|
| `v1.0.0` | the highest `v1.x.y` | `v2.0.0` |
| `v0.1.0` | the highest `v0.1.x` | `v0.2.0` |
| `v0.0.3` | nothing: each `v0.0.x` release is a line of its own | `v0.0.4` |

```console
$ nomi update
nomi: fetching github.com/owner/greet v0.2.3
nomi: fetching github.com/owner/strutil v1.1.0
github.com/owner/greet v0.2.0 -> v0.2.3
github.com/owner/strutil v1.0.0 -> v1.1.0 (only a dependency names it)

packages
  greet
    no effects
    no change
```

- It never takes a prerelease. An entry at a prerelease later than every
  release stays at it, and one at `v0.0.4-rc.1` moves to `v0.0.4` once
  that is out.
- The entries of one repository move together, since one tag versions
  the repository.
- With no name, it then raises each repository only a dependency names to
  its highest release in its line, and each one that version needs.
  `nomi.lock` records those versions, and no `nomi.toml` changes for
  them. With a name, it moves that entry alone.
- An entry at a commit has no later release. `nomi update` leaves it and
  says so: `fix is at commit 4f1c0b7e9d2a6c3b8e5f0a1d7c9b2e4f6a8d0c13,
  which nomi update leaves as it is`.
- A first-party library moves to the version of the release `nomi` was
  installed from, down from a later tag too, so `nomi.toml` states the
  version the build takes. From a `nomi` built from source it moves
  within its line like any other.

It prints each package of the build that changed, such as
`github.com/owner/strutil v1.1.0 (added: an updated package requires it)`
or `github.com/owner/strutil v1.0.0 (removed: nothing needs it any
more)`, or `every repository of the build is at the latest release of its
line` when nothing moved.

A repository the project names that has a release past its line gets one
line naming that release, as `nomi outdated` lists it, with the rule of
the line and the command that takes it: `` github.com/owner/kit has
v0.0.5, past the v0.0.3 the project takes; below v0.1.0 each release is a
line of its own, which nomi update does not leave: `nomi add
github.com/owner/kit@v0.0.5` takes it ``. From `v0.1.0` the rule reads
`below v1.0.0 each minor version is a line of its own`, and from `v1.0.0`
`from v1.0.0 each major version is a line of its own`. `nomi add
<repository>@<version>` is how a project crosses a line.

#### `nomi fetch` and `nomi outdated`

`nomi fetch [dir]` fetches the packages the project needs and writes
`nomi.lock`, keeping each version it holds. It prints `2 packages in the
package cache for .`. A later command with `--offline` then needs no
network.

`nomi fetch --update [dir]` selects the versions from the manifests
alone, as if there were no `nomi.lock`, and writes the lock. A repository
only a dependency names that `nomi update` raised returns to the highest
version a dependency asks for, and each version that goes down gets a
line: `github.com/owner/strutil v1.1.0 -> v1.0.0 (down: no package asks
for more)`.

`nomi outdated [dir]` lists each repository of the build, as `nomi.lock`
locks it, that has a later release than the one it is taken at:

```console
$ nomi outdated
repository                version  latest in its line  latest  reached
github.com/owner/greet    v0.2.3   v0.2.3              v0.3.0  direct
github.com/owner/strutil  v1.1.0   v1.1.0              v2.0.0  through greet
```

"Latest in its line" is what `nomi update` would take. "Reached" is
`direct` for a repository the project names, or `through` the packages
whose `[dependencies]` reach it. A repository taken at a commit is not
listed. With nothing behind, it prints `every repository of the build is
at its latest release`. It changes nothing and exits 0 either way. It
reads each repository's tags from its host every time, so it needs the
network and takes no `--offline`.

#### `--offline`

`--offline` on `run`, `test`, `check`, `build`, `effects`, `types`,
`add` and `fetch` fetches nothing. A package the cache lacks is an error
that names it: `package github.com/owner/greet v0.2.0 is not in the
package cache, and --offline forbids fetching it`.

A repository the package cache holds only part of is fetched again, once,
and the line that names it ends `(the cached copy was incomplete)`. `rm
-rf` of the cache leaves that state, since it removes the list of files
beside each repository and cannot remove the read-only repository itself.
`nomi cache clean packages` removes both ([Clearing the
caches](#clearing-the-caches-nomi-cache)). With `--offline`, a partial
copy is an error that says to run the command without `--offline`.

#### The effects of an added dependency

`nomi add` and `nomi update` then print the effects of each
`[dependencies]` entry they added or moved, as `nomi effects` prints them
under `entries` ([`nomi effects`](#nomi-effects)): the std modules that
the code of its package, and of the packages the project reaches through
it, may reach, or `no effects`.

```console
$ nomi add github.com/owner/files
nomi: fetching github.com/owner/files v1.2.0
added files, github.com/owner/files v1.2.0 (import files)

packages
  files
    std::fs

wrote effects = ["std::fs"] on files under [dependencies] in nomi.toml
nomi.toml's [effects] tables allow every effect the program has
```

- An entry through which no file is imported yet has no effects in this
  program, and prints `not imported yet`.
- `nomi update` names each entry through which the project reaches a
  package that moved, so a package only a dependency names is reported
  under the entry that brings it in. It adds what changed from the old
  version, one line each: `now also has the effect std::http`, `no longer
  has the effect std::fs`, or `no change`.
- When `nomi.toml` has effects lists ([Effects lists](#effects-lists)),
  the last line says whether they allow every call the program reaches,
  or how many calls `nomi check` refuses.
- When the project holds its dependencies and the added entry has no
  `effects` key, `nomi add` writes the tightest one on the entry, with
  `effects_in_tests` when the tests reach more, if `[effects.dependencies]`
  sets `entries_required = true`, and says so. Without that setting it
  prints the key it would write and that `nomi effects --write` writes it.
  An entry through which no file is imported yet gets its key from `nomi
  effects --write` once one is.
- When the project does not hold its dependencies, `nomi add` writes
  nothing to `nomi.toml` beyond the entry.
- If the program does not check, they print one line saying so in place
  of the effects, and the add or update stands.

### Dependencies

A `[dependencies]` entry names a package by `repo` and `version`, or
`repo` and `commit`, with `subdir` for a package that is not at the
repository's root; by `dir`; or by both:

```toml
[dependencies]
markdown = { repo = "github.com/owner/markdown", version = "v0.3.0" }
sqlite = { repo = "github.com/nomi-language/nomi", subdir = "lib/sql/sqlite", version = "v0.0.1" }
helpers = { dir = "../helpers" }
kit = { repo = "example.com/kit", version = "v1.2.0", dir = "../kit" }
fix = { repo = "github.com/owner/fix", commit = "4f1c0b7e9d2a6c3b8e5f0a1d7c9b2e4f6a8d0c13" }
```

| Key | What it holds |
|---|---|
| `repo` | A host and a path, with no scheme and no `.git`. |
| `version` | A tag of the repository: `vX.Y.Z`, or a prerelease `vX.Y.Z-...`. |
| `commit` | In place of `version`, a commit, all 40 hex digits of it. A short commit is an error that says to write all 40, and an entry with both `version` and `commit` is an error. |
| `subdir` | The package's directory in the repository: a slash path, never empty, `.` or with `..`. |
| `dir` | A directory relative to this `nomi.toml` that holds the package. |
| `effects`, `effects_in_tests` | The most effects the package may have ([The tables](#the-tables)). |

The package is that directory of the repository at that tag or commit,
and it must hold a `nomi.toml`. A dependency's `nomi.toml` is checked as
the project's is, every table, key and value of it, with its
`[package].name` required. An error in it stops the build with one
`manifest` error that names the entry leading to it ([`nomi.toml`](#nomitoml)).

**Names are the importer's.** The key is the name the package's own files
import the dependency by (`import sqlite::driver` reads `driver.nomi` at
that package's root; spec §14 *Modules and packages*). Each package's
files import through that package's own `[dependencies]`: a dependency's
files use the names its `nomi.toml` gives, never its consumer's. A
dependency's own `[package].name` is only the name `nomi add` gives it by
default, so two dependencies with the same own name can both be used
under different keys.

**A package the project does not name**, which only another dependency
needs, has the name the first package that reaches it gives it, with
`~2`, `~3` and so on added when another package, or a file or directory
at the project's root, already has that name. That name is the one
`nomi effects`' report and its errors use, and its `effects` key is on
the project's entry that brings it in ([What an entry
covers](#what-an-entry-covers)).

**`dir` is read where the directory is.** A `dir` entry applies in the
package being built (the project of `nomi run`, `test`, `check` or
`build`) and in every package loaded from a directory. There the
directory, relative to that package's own `nomi.toml`, holds the package.

- An entry with both a `repo` and a `dir` makes the directory stand for
  that package wherever another package requires it. So a project with
  only `sqlkit = { dir = "../nomi/lib/sql/sqlkit" }` also takes
  `migrate`, `postgres` and `sqlite` from the directories sqlkit's own
  `nomi.toml` names.
- The project's own entry for a package wins over a dependency's `dir`
  for it, whether that entry is a `dir` or a version.
- In a package fetched from its repository, a `dir` entry names the
  package in that directory of the same repository at the same tag:
  sqlkit's `sqlite = { dir = "../sqlite" }` is `lib/sql/sqlite` at
  sqlkit's version. So packages of one repository name each other with no
  version, in a checkout and fetched alike. A fetched package's `dir` that
  leaves its repository is an error: a package names a package of another
  repository by `repo` and `version`.

**Fetching.** `run`, `test`, `check` and `build` fetch what is missing,
and name each repository they fetch on a terminal (`nomi: fetching
github.com/owner/greet v0.2.0`). On the five hosts in
[Distribution](#distribution), a repository's tags come from git's smart
HTTP advertisement and its files from the host's archive of the tag: two
HTTPS requests, with no `git`. A commit comes from the host's archive of
the commit. Any other host is read through `git` ([Private
packages](#private-packages)).

**The package cache.** A repository at a tag is extracted once, whole,
into `<user cache>/nomi/packages/<host>/<path>@<tag>`, or under
`NOMI_PACKAGE_CACHE`, and every package of it is read from there
(`<user cache>` is `~/Library/Caches` on macOS, `~/.cache` on Linux,
`%LocalAppData%` on Windows). Its files are read-only. A package already
there is not fetched again, so a command whose `nomi.lock` is current and
whose packages are cached makes no network request. A repository nothing
has read for two weeks is removed by a later fetch, which looks at most
once a day.

**Verification.** Every package, fetched or already in the cache, is
checked against the commit and hash `nomi.lock` holds for it. A different
hash, or a tag that names another commit, is a `SECURITY ERROR`
([`nomi.lock`](#nomilock)), and a fetch that finds one installs nothing.

**The language server** reads only the package cache and never fetches.
An import of a package the project needs and the cache lacks is an error
whose hint says to run `nomi fetch`.

### Which versions a build takes

For each repository the build reaches, the version is the highest any
reached package's `[dependencies]` asks for, of any package in it, and at
least the version `nomi.lock` locks (in every command but `nomi fetch
--update`). Every package of the repository is taken at that one tag. Only
the selected versions' own `[dependencies]` are read, and the selection
repeats until no package asks for a higher version. With `nomi.lock`
current, the result is the lock's list.

#### One line per repository

Releases that may break each other are in different lines, and every
requirement on a repository must be in one line:

| Versions | Line | Example |
|---|---|---|
| `v1.0.0` and up | the major version | `v1`, `v2` |
| `v0.1.0` to `v1.0.0` | the minor version | `v0.1`, `v0.2` |
| below `v0.1.0` | the release itself | `v0.0.3` |

A prerelease is in the line of its release: `v0.0.4-rc.1` in `v0.0.4`'s,
`v0.2.0-rc.1` in `v0.2`, `v2.0.0-rc.1` in `v2`. So `v0.1.0` and `v0.1.3`
of one repository take `v0.1.3`, while `v0.1.0` and `v0.2.0`, or `v0.0.3`
and `v0.0.4`, are an error that names both requirements:

```console
hello requires github.com/owner/strutil v2.0.0 and github.com/owner/greet v0.2.0 requires github.com/owner/strutil v1.1.0: one tag versions a whole repository, so every requirement on it must be in one line: a major version from v1 on, a minor version from v0.1 on, and below v0.1 one release
```

A project whose dependency asks for another line of a repository than the
project does builds once one of them moves to the other's line: by `nomi
add <repository>@<version>`, or by a release of the dependency.

A build takes a repository at one point, so its requirements are all at
tags or all at one commit. A requirement at a commit and one at a tag,
anywhere in the graph, are an error that names both requirers, and so are
two different commits: `` app requires github.com/owner/fix v1.0.0 and
github.com/owner/kit v1.0.0 requires github.com/owner/fix at commit
4f1c0b7e9d2a6c3b8e5f0a1d7c9b2e4f6a8d0c13: a build takes a repository at
one point, so its requirements are all at tags or all at one commit ``.
Two requirements at the same commit are one. A fetched package's own
entries at a commit are read the same way.

#### Repositories only a dependency names

A repository the project reaches only through its dependencies is taken
at the highest version they ask for. It rises only when one of them asks
for more, or when `nomi update` raises it within its line. `nomi.lock`
alone records that raise, and every later command keeps it. Deleting
`nomi.lock`, or `nomi fetch --update`, returns the repository to the
highest version a dependency asks for.

A package that needs such a repository at a higher version names it in
its own `[dependencies]`, as any requirement is named:

```toml
[dependencies]
greet = { repo = "github.com/owner/greet", version = "v0.2.0" }
# needed at v1.1.0, though no file imports it
strutil = { repo = "github.com/owner/strutil", version = "v1.1.0" }
```

An entry no file imports is allowed. It is a requirement like any other,
for the package's consumers too: it must be in one line with the other
requirements on the repository, and not beside a commit.

#### First-party libraries

The packages under `lib/` of `github.com/nomi-language/nomi` (the SQLite
driver, sqlkit, Markdown and others) live in the compiler's own
repository, so they share the compiler's version. A library at one
release is written against that release's standard library.

- A release `nomi` takes them at its own version. Every requirement on
  `github.com/nomi-language/nomi`, from the project or from any package it
  fetches, at any version or line, resolves to that version and never
  conflicts with another. A version an entry names for a library is only
  advisory under a release, and `nomi.lock` records the version taken.
- A package that needs a newer compiler says so with `[package].nomi`
  ([The nomi a package needs](#the-nomi-a-package-needs)). So a package
  written for v0.0.2's libraries, fetched by v0.0.1, fails with that error
  and not with a version conflict.
- A `commit` entry for a library is taken at that commit, and beside a
  version entry for the repository it is the usual conflict.
- While `nomi.lock` takes the libraries at another version, as after
  installing a different release, `run`, `test`, `check` and `build` stop:
  `` nomi.lock has no entry for package
  github.com/nomi-language/nomi/lib/markdown v0.0.2: this nomi is release
  v0.0.2, and takes the first-party libraries at that version; run `nomi
  fetch` to add it ``.
- A library loaded from a `dir` entry is read from its directory. A
  `nomi` built from source takes the versions as written, and adds a
  library at the repository's latest release.

In a checkout of the compiler, a project reaches `lib/` by `dir`
entries.

### `nomi.lock`

`nomi.lock` beside `nomi.toml` locks the build. It has one line per
fetched package the project needs, sorted by repository and directory:

```text
# nomi.lock locks each package this project fetches: its repository, its
# directory there (. for the root), the tag (or `commit` for a package taken
# at a commit), the commit and the hash of its files. nomi fetch, add,
# remove and update write it; commit it.
github.com/owner/fix . commit 4f1c0b7e9d2a6c3b8e5f0a1d7c9b2e4f6a8d0c13 sha256:5d1e6a0f3c9b8e7d2a4f6c1b0e9d8a7f3c2b1a0e9f8d7c6b5a4f3e2d1c0b9a87 direct
github.com/owner/greet . v0.2.0 b59dd9377cf60b87eaf6825df22d7e32875e2d23 sha256:c02f53f71111860cd71831c5b9871bdb5d96af575fb40c3733eadec79e03ff10 direct
github.com/owner/kit csv v0.3.0 ecfeb371a6f410df58c279acc94dd013d841c73c sha256:fe3e9fed62198abf1023eb6a167b4388179529bd39358a0d4b5a2019212dde32
github.com/owner/kit table v0.3.0 ecfeb371a6f410df58c279acc94dd013d841c73c sha256:cc7cf8a18fb19398707c83c76b239ee7e02b5ad9ae899c6e63f1186d04872e30 direct
github.com/owner/strutil . v1.1.0 52bd494d04551f4b4025aba1e7387a8b14230e68 sha256:7ae190245d125b235bae549084a7642cd9cc3dd551ed9572f641dfe05fff7a72
```

Each line holds:

1. the repository;
2. the package's directory there, `.` for the root;
3. the selected version, or the word `commit` for a package taken at a
   commit (no tag can be that word, since a tag is a version `vX.Y.Z`);
4. the commit the tag named, or the commit itself;
5. the hash of the package's files;
6. `direct` when the project's `nomi.toml` names the package.

The hash is `sha256:` and the SHA-256 of a line `<sum>  <path>` for each
regular file in the package's directory, as `sha256sum` prints them,
sorted by path, each path from the package's directory. The repository,
the version and file modes are not part of it.

A package loaded from a directory, by the project's `dir` entry or by one
of a package loaded that way, has no line. So a project whose
dependencies are all directories gets no `nomi.lock`, and one already
there is written with no lines. A workspace member has none: the
workspace's `nomi.lock` locks every member's build ([Workspaces](#workspaces)).

**Who writes it.** `nomi fetch`, `nomi add`, `nomi remove` and `nomi
update` write it, from the versions the requirements select starting from
the ones it holds. So a version it holds above what the requirements ask
for stays until `nomi fetch --update` selects from the requirements
alone. `run`, `test`, `check` and `build` read it and never write it. They
fetch a package it locks that the cache lacks, and refuse one it does not
hold:

```console
$ nomi check main.nomi
error: nomi.lock has no entry for package github.com/owner/strutil v1.1.0; run `nomi fetch` to add it
 --> main.nomi:1:1
  |
1 | import std::io
  | ^^^^^^

error: no module `greet::greeting`: no file greeting.nomi in greet/
 --> main.nomi:2:8
  |
2 | import greet::greeting
  |        ^^^^^^^^^^^^^^^
  = help: the project needs package github.com/owner/strutil v1.1.0, which is not in the package cache; run `nomi fetch` to download it
```

A lock that disagrees with the requirements, as after editing `nomi.toml`
by hand, is an error in every command: a version in another line than a
requirement on that repository, or a tag where a requirement names a
commit or the reverse. In a workspace, every member's requirements count.
`nomi fetch --update`, or `nomi add` with a version of that repository,
selects it again:

```console
nomi.lock holds github.com/owner/kit at v2.0.0 and app requires github.com/owner/kit v1.0.0: one tag versions a whole repository, ...; `nomi fetch --update` selects again from the manifests
```

**When files do not match.** Files whose hash differs from their line
fail with `checksum mismatch` and a `SECURITY ERROR`, and nothing is
installed:

```console
$ nomi fetch
nomi: fetching github.com/owner/greet v0.2.0
nomi fetch: fetching github.com/owner/greet v0.2.0: verifying github.com/owner/greet v0.2.0: checksum mismatch
	files:     sha256:c02f53f71111860cd71831c5b9871bdb5d96af575fb40c3733eadec79e03ff10
	nomi.lock: sha256:d02f53f71111860cd71831c5b9871bdb5d96af575fb40c3733eadec79e03ff10

SECURITY ERROR
The files do not match the hash nomi.lock records for them. So the repository's tag, the host or nomi.lock has been changed. Nothing was installed
```

A tag that names another commit than its line is a `SECURITY ERROR` too
(`tag v0.2.0 names commit ..., and nomi.lock records ...`): the tag was
moved after the lock was written. Files in the package cache that do not
match their line are one as well, and the error says the cache or
`nomi.lock` has been changed.

### Workspaces

A workspace is several packages developed together with one `nomi.lock`.
Its root holds a `nomi-workspace.toml`, which names the packages that are
its members:

```toml
# nomi-workspace.toml
members = ["billing", "shop", "lib/*"]
exclude = ["vendor/*"]
```

```tree
store/
├── nomi-workspace.toml  # the members
├── nomi.lock            # the versions, commits and hashes every member takes
├── billing/
│   ├── nomi.toml
│   └── main.nomi
├── shop/
│   └── nomi.toml
├── lib/
│   ├── money/
│   │   └── nomi.toml
│   └── notes/           # no nomi.toml, so lib/* skips it
└── vendor/
    └── legacy/          # excluded: its own nomi.lock and versions
        ├── nomi.toml
        └── nomi.lock
```

| Key | What it holds |
|---|---|
| `members` | The members' directories, relative to this file. Required, with at least one entry. |
| `exclude` | Directories whose packages, and every package below them, are not members and stand on their own, relative to this file. |

Any other key or table is an error at its line, naming the nearest key
when one is close in spelling.

**Members.** An entry is a clean slash path below the workspace's root,
listed once. `*` matches within one path segment, and the matches are
sorted; no entry matches across segments. An entry with `*` skips a
directory with no `nomi.toml`, and an entry without one names a directory
that must hold one. Every member's `nomi.toml` is read with the workspace
and checked as any `nomi.toml` is, so a member in error stops the build
of every other member too, and the error names its `members` entry.

**Excluded packages.** `exclude` is for a package under the root that
cannot share the workspace's versions, such as vendored code, a test
fixture or a template. It stands on its own, with its own `nomi.lock`, as
if no `nomi-workspace.toml` were above it, and the workspace's commands do
not visit it. Its entries take the same forms as `members`'. An entry
with no `*` names a directory, which need not hold a `nomi.toml`, and an
entry that names a member, or a directory above one, is an error. A
member may name an excluded package by `dir`.

**Which workspace a package is in.** `nomi` walks up from the package's
root to the file system's root, and the nearest `nomi-workspace.toml`
decides; no file further up is read. With none, or a directory the walk
cannot read, the package stands on its own. The package is a member when
`members` names it, and on its own when `exclude` names it or a directory
above it. A package below the root that neither list names, at any depth,
is an error at its `nomi.toml` that says to add it to `members`, or to
`exclude` if it keeps a lock of its own. The error's fix adds it to
`members`.

**Rules.**

- The workspace root is not a package. A directory with both a
  `nomi-workspace.toml` and a `nomi.toml` is an error, and so is a member
  that holds a `nomi-workspace.toml`.
- The workspace's `nomi.lock` is beside `nomi-workspace.toml`, in the
  same form as a package's, and `direct` marks a package some member
  names. A member that holds a `nomi.lock` of its own is an error that
  says to delete it.
- An error in `nomi-workspace.toml` stops a member's `nomi check`, `run`,
  `test`, `build` and the language server with that one error at its
  line, whose code is `manifest`.
- A project outside the workspace that names a member by `repo` and
  `subdir` reads it as any package: the `nomi-workspace.toml` and
  `nomi.lock` published beside it are not read.

**One version of each repository.** Selection takes every member's
requirements together, as one project's ([Which versions a build
takes](#which-versions-a-build-takes)). So every member's build takes a
repository at one version: two members that need it at `v1.2.0` and
`v1.3.0` both take `v1.3.0`. Two members whose entries one build cannot
hold are an error that names both members and both entries: two lines of
one repository, a tag beside a commit, or one package taken from a
directory in one member and from its repository, or another directory, in
the other.

```console
$ nomi fetch
nomi fetch: workspace members billing and shop cannot share one build: billing ([dependencies] kit) requires example.com/kit v1.2.0 and shop ([dependencies] kit) requires example.com/kit v2.0.0: one tag versions a whole repository, so every requirement on it must be in one line: a major version from v1 on, a minor version from v0.1 on, and below v0.1 one release
```

**Each member is its own project.** A member's files import its
dependencies by the names its own `nomi.toml` gives them, and its entry
points, effects lists and tools are its own. `nomi check`, `run`, `test`,
`build` and `nomi tool` in a member work as in a package on its own, with
the versions the workspace's lock selects. So does the language server,
whose folder may be the member: the walk reads past it.

**Commands at the root.** At the workspace's root, with no path or with
the root named, these act on every member, in the order of the members'
directories, and on no excluded package and nothing else under the root:

| Command | Report |
|---|---|
| `nomi check` | An `ok` or `FAIL` line per file, with its path from the root. |
| `nomi test` | One summary of every member's tests. |
| `nomi fmt` with `-w`, `-l`, `-d` or `-check` | One list. With no flag and no path, `nomi fmt` formats standard input. |
| `nomi effects` | Each member's report under its directory, or one JSON object per member with `--format json`. |

A member that fails fails the run, and the others are checked too.
`nomi run`, `build`, `tool` and `types` name no single package there, so
they are an error that lists the members:

```console
$ nomi check
ok billing/main.nomi
$ nomi run
nomi run: . is a workspace's root, which is not a package; name a member's directory or program: billing, lib/money and shop
```

**Commands on the lock.** `nomi fetch`, `nomi update` and `nomi outdated`,
run at the root or anywhere in a member, act on the whole workspace.

- `nomi update` moves every member's entries and raises each repository
  only a dependency names, in the workspace's `nomi.lock`. `nomi update
  <name>` moves the entry of the member it runs in.
- `nomi add` and `nomi remove` in a member edit that member's `nomi.toml`
  and the workspace's `nomi.lock`. At the root, which is no package, they
  are an error that names the members.
- The workspace takes one version of a repository, so `nomi add
  <repository>@<version>` in a member moves every member's entry of that
  repository to the version, into another major version too, edits each
  of those members' `nomi.toml`, and says which. `nomi add` of a
  repository no other member names changes only the member it runs in.

```console
$ nomi add github.com/owner/kit@v2.0.0
added kit, github.com/owner/kit v2.0.0 (import kit)
moved kit in shop to v2.0.0 with it, since the workspace takes one version of github.com/owner/kit
```

**New members.** `nomi new <name>` under a workspace's root, and `nomi
init <name>` in a directory under it, add the new package's directory to
`members` when no entry names it yet, and say so. At the root itself,
which is no package, both are an error.

**In an editor.** The language server reads an open `nomi-workspace.toml`
as it reads a `nomi.toml`: its errors at their lines, completion of its
keys, and a hover on a `members` or `exclude` entry that names the package
directories it takes in. A hover on `[package]` or its `name` in a
member's `nomi.toml` names the workspace it is a member of, or says it is
excluded. The unlisted package's error carries the fix that adds it to
`members`. A change to `nomi-workspace.toml` or to the root's `nomi.lock`
checks the open members again. Helix, Neovim and VS Code send the file to
the server as they send `nomi.toml`.

### The nomi a package needs

Nomi makes no compatibility promise yet, so a package written for a later
`nomi` can fail on an earlier one with errors that have nothing to do with
the cause. A package says which release it needs in `[package]`:

```toml
[package]
name = "kit"
nomi = "v0.0.2"
```

When the running `nomi` is an older release, every command that reads the
package (`check`, `run`, `test`, `build`, `fetch`, `add`, `update` and
the language server) stops before checking anything. The one error names
the package, the release it needs and the one running. The package is the
project itself or a dependency, which the error names by its repository,
directory and version:

```console
$ nomi check main.nomi
error: package app (this project) needs nomi v0.0.2 or later, and this nomi is v0.0.1; install a newer nomi
 --> nomi.toml:3:1
  |
3 | nomi = "v0.0.2"
  | ^^^^^^^^^^^^^^^
```

- Its code is `nomi-version`. It is at the `nomi` line of the package's
  `nomi.toml`, for a dependency its file in the package cache. `nomi add` of such a package leaves
  `nomi.toml` as it was.
- The key is optional, and a package without it is never refused. There
  is no upper bound.
- A `nomi` built from source has no release, so it refuses no package and
  prints nothing about it.
- `nomi new` and `nomi init` write the key with the release of the `nomi`
  that runs them, and leave it out on a `nomi` built from source.

### Private packages

A private repository is read through `git`, which must be on `PATH`.
`nomi` uses `git` in two cases:

- One of the five known hosts ([Distribution](#distribution)) refuses a
  repository's tags or archive with 401, 403, 404 or 410, as it refuses a
  private repository.
- The repository is on any other host.

`nomi` runs `git ls-remote --tags https://<repo>`, then fetches the tag at
depth 1 into a temporary repository and runs `git archive` on it. A
package at a commit needs no tag listing: `git` fetches the commit by its
id at depth 1. A server serves a commit by its id when a branch or tag
reaches it and the server speaks git's protocol version 2 (which `git`
asks for and current servers speak), or sets
`uploadpack.allowReachableSHA1InWant`. One that does not, or a commit the
repository lacks, is an error that says so with `git`'s own message (``
the server of git.example.com/team/kit does not serve commit ... ``). Push
a branch or tag that reaches the commit, or take a tag.

`git` reads your own configuration, so your credential helper answers for
the repository and your `url.<base>.insteadOf` rules apply. `nomi` runs it
with `GIT_TERMINAL_PROMPT=0`, so it never asks for a password on the
terminal.

**Over SSH.** When `git` fails over HTTPS because it has no credentials
for the host, or the host refuses the ones it sent, `nomi` reads the
repository over SSH as `ssh://git@<repo>`, with your SSH key. Its tags
and files then both come over SSH, and so does every other repository on
that host for the rest of the command, with no HTTPS attempt first. `nomi`
adds `-o BatchMode=yes` to the ssh command `git` would run
(`GIT_SSH_COMMAND`, `core.sshCommand`, `GIT_SSH`, else `ssh`), so it
never asks for a passphrase and never accepts a host key it does not
know. Load your key into the SSH agent, and connect to the host once with
`ssh` to record its key. When SSH fails too, the error names the
repository and gives both of `git`'s messages:

```console
nomi add: fetching github.com/owner/private@v1.0.0: git could not read repository github.com/owner/private over HTTPS or over SSH:
	git ls-remote --tags https://github.com/owner/private: fatal: could not read Username for 'https://github.com': terminal prompts disabled
	git ls-remote --tags ssh://git@github.com/owner/private: git@github.com: Permission denied (publickey).
	    fatal: Could not read from remote repository.
	    ...
git reads a private repository over SSH with a key the host accepts, or over HTTPS with a credential helper (`git help credentials`)
```

`nomi` reads no token variable and no `.netrc` of its own, and looks up
no vanity path.

With no `git` on `PATH`, such a repository is an error that says it needs
`git`: `` repository github.com/owner/private was refused by github.com
(404 Not Found), as a private repository is, which nomi reads through git,
and git is not on PATH ``, or on another host, `` repository
git.example.com/team/kit is on git.example.com, a host nomi reads only
through git, and git is not on PATH ``.

### Distribution

To publish a package, push a version tag to its repository: `v1.2.3`, or
a prerelease such as `v1.3.0-rc.1`, which `nomi add` takes only when it is
named. There is no `nomi publish` command and no registry. Others add the
package by its repository, and by its directory there when it is not at
the root. A package's `nomi.toml` says nothing about where it is
published. `nomi` does not check that a release follows semantic
versioning.

**One tag versions the whole repository.** Several packages may share a
repository, each a directory with its own `nomi.toml`, and every one of
them is at the tag the repository is at. There are no tags per directory.
The packages name each other by `dir` entries, which need no version
([Dependencies](#dependencies)). A new major version is a tag such as
`v2.0.0` of the same repository. Below v1 a new minor version such as
`v0.2.0` starts a new line too, and below v0.1 every release does, so a
project takes `v0.0.4` after `v0.0.3` with `nomi add
<repository>@v0.0.4`, never with `nomi update` ([One line per
repository](#one-line-per-repository)).

**What a host serves.** A host must serve two things over HTTPS: the tag
advertisement of git's smart HTTP protocol, at
`https://<repo>.git/info/refs?service=git-upload-pack` (sourcehut's
without `.git`), which every git host serves, and an archive of a tag or a
commit, a `.tar.gz` with one top directory. `nomi` knows the archive URL
of five hosts, each with `<ref>` the tag, or the commit's 40 hex digits
for a package at a commit:

| Host | Archive of a tag or a commit |
|---|---|
| `github.com` | `https://github.com/<owner>/<repo>/archive/refs/tags/<tag>.tar.gz`, and `https://github.com/<owner>/<repo>/archive/<commit>.tar.gz` for a commit |
| `gitlab.com` | `https://gitlab.com/<path>/-/archive/<ref>/<name>-<ref>.tar.gz`, `<name>` the last element of `<path>` |
| `codeberg.org` | `https://codeberg.org/<owner>/<repo>/archive/<ref>.tar.gz` |
| `bitbucket.org` | `https://bitbucket.org/<owner>/<repo>/get/<ref>.tar.gz` |
| `git.sr.ht` | `https://git.sr.ht/~<user>/<repo>/archive/<ref>.tar.gz` |

A repository on any other host, a self-hosted Gitea or GitLab among them,
is read through `git` ([Private packages](#private-packages)), so a
package there needs `git` on its users' `PATH`.

Only regular files and directories are installed from an archive. A link,
symbolic or hard, is not installed: a package whose own directory holds
one is an error that names it, and a link elsewhere in the repository is
skipped. An archive that holds a device file or a path that escapes its
directory is refused.

**What to know about this way of publishing:**

- **The first fetch of a version trusts the host.** There is no checksum
  database. The first `nomi add` or `nomi fetch` of a version records the
  commit and hash it got in `nomi.lock`, and every later fetch, in any
  clone of the project, must match them. So `nomi.lock` catches a tag
  moved, or files changed, after that first fetch, but not a host that
  served the wrong files to it.
- **A version lives as long as its tag.** A repository or a tag deleted
  from its host cannot be fetched again. A machine whose package cache
  holds it builds on, and a fresh clone or an emptied cache fails:

  ```console
  $ nomi fetch
  nomi fetch: fetching github.com/owner/files v1.2.0: repository github.com/owner/files has no tag v1.2.0
  ```
- **Every package in one repository shares its version.** A release of
  one is a release of all of them, and a project takes them all at one
  tag.

**The first-party libraries** are directories of the compiler's
repository, `github.com/nomi-language/nomi`, under `lib/`, published this
way. A release of `nomi` is one tag of that repository (`v0.0.2`), so a
library's version is the running `nomi`'s: a release builds, adds and
updates the libraries at that tag, whatever version `nomi.toml` names
([First-party libraries](#first-party-libraries)). If the repository
lacks the tag, `nomi add` and `nomi update` stop and say the release was
published without it. A commit (`nomi add
github.com/nomi-language/nomi/lib/markdown@<commit>`) or a checkout
(`nomi add <directory>`) works.

**Which builds are releases.** A `nomi` is a release when it was
installed from a release archive, installed with `go install
github.com/nomi-language/nomi/cmd/nomi@v0.0.2`, or built with `go build`
in a clean checkout at a release tag. `nomi --version` names its tag. Any
other build is a `nomi` built from source, with no release version. It
takes the libraries at the versions written and adds one at the latest
release tag. While the repository has no release, `nomi add` of a library
says so: ``github.com/nomi-language/nomi has no release yet, so its
first-party libraries have no version to take; add one from a checkout
with `nomi add <directory>` ``.

## Running tests

`nomi test` runs the `test` blocks of a program. What a test is, and what
it may write, is in the specification's Tests chapter (spec §17). This
page covers how `nomi test` finds, runs and reports tests.

```console
$ nomi test
ok a_test.nomi :: adds
FAIL a_test.nomi :: fails
  line 6: assertion failed
    assert False
test result: FAILED. 1 passed, 1 failed
```

The exit status is nonzero when a test file fails to load, a test fails,
or a test is blocked ([When code cannot run yet](#when-code-cannot-run-yet)).

### Finding and selecting tests

`nomi test [path]` takes a file or a directory, the current directory by
default. A file runs the tests in that `.nomi` file, whatever its name. A
directory runs every `*_test.nomi` file under it, and every other `.nomi`
file that declares tests.

| Flag | Runs |
|---|---|
| `--line N` | The test whose declaration starts on line `N` or `N + 1`, in the file given. |
| `--run <regexp>` | The tests whose names the regular expression matches. |
| `--reaching <file>:<line>` | The tests whose code can run the function at that line. |
| `--all` | Every test, including unchanged ones ([Unchanged tests](#unchanged-tests)). |
| `--changed` | Skips unchanged tests that have effects too. |
| `--timeout <duration>` | Sets how long each test may run ([Timeouts](#timeouts)). |
| `--format json` | Reports as JSON Lines ([JSON Lines](#json-lines)). |
| `--watch` | Runs the tests again on every change ([`--watch`](#nomi-test---watch)). |

**`--line N`** selects a `test`, an attached `//!` test (any of its `//!`
lines), or a `group`, whose header line runs every test in it. In a
group's `subtests` block (spec §17 *Subtests in a group*), the block's
line runs the whole group, and a test's line runs that test once for
every row, each row a test of its own in the report: `todo api [sqlite] /
creates a todo`. When no test starts there, `nomi test` runs nothing and
exits nonzero with `no test at <file>:<N>` and the line the nearest test
starts on.

**`--run <regexp>`** matches the name the report prints after `<file> ::
`, in RE2 syntax as std::regex reads it:

| Test | Name |
|---|---|
| a test | `parses a date` |
| a test in a group | `dates / parses a date` |
| an attached test | `double //! test line 4` |
| a test in a group's `subtests` block | `todo api [sqlite] / creates a todo` |

The pattern matches anywhere in the name. So `--run 'creates'` runs that
test for every row, `--run '\[sqlite\]'` runs the sqlite row's tests, and
`--run '^dates / '` runs one group. The ` / ` between a group and its test
is part of the name, spaces included. A row whose tests all miss is never
booted. The rows of a `subtests` statement inside a test's body are
computed as the test runs, so they cannot be selected on their own: a test
that matches runs all its rows.

**`--reaching <file>:<line>`** selects the function declared at that
line, or the innermost one whose body holds the line, with every instance
of a generic one. A test reaches it when its body, its group's `boot` or
anything they call can call it, directly or through an impl a dispatch
may choose. This is the same walk that decides whether a test is
unchanged. Every test file under the path is loaded to answer it. Each
test that runs says whether it has effects (`"effects": true` in its JSON
record). A line no test reaches is the error `no test reaches
<file>:<line>`.

**Combining.** `--run` and `--line` both narrow: `--line 12 --run sqlite`
runs the test on line 12 for the sqlite row only. A file in which the
pattern selects no test is not loaded. The count, the summary line and
the exit status cover only the tests that ran. A pattern that selects
nothing is the error `no test matches --run "<regexp>"`, not an empty
pass. With `--format json`, each of these errors is a `"type":"file"`
failure record.

### `nomi test --watch`

`nomi test --watch [path]`, with any of the other flags, runs the tests,
then runs them again whenever a `.nomi` file under the path, or a file
the tests import, changes. It works as `nomi run --watch` does
([`--watch`](#running-again-on-every-change---watch)): tests still running
are stopped, `<file> changed; running again` is printed on standard
error, and a file that fails to compile is reported as `nomi test`
reports it. A test file added under the path is picked up by the next
run.

### Unchanged tests

`nomi test` does not run a test again when nothing it can run has changed
since it last passed. It reports the test as passed and unchanged, with
the cases it counted:

```text
ok a_test.nomi :: adds (unchanged)
ok a_test.nomi :: rounds (9 cases, unchanged)
test result: ok. 4216 passed, 0 failed; 3 ran, 4213 unchanged
```

When a test passes, the artifact cache keeps a fingerprint of everything
that decides its result: the code of every function it can reach, with no
source positions; the `once` values it reads; its group's `boot`, `setup`
and `clock`; the `--timeout`; the project's locales; and the build of
`nomi`. On the next run, a test with no effects whose fingerprint matches
is not run.

A test has no effects when everything it can reach computes its results
from its operands alone. Nothing it reaches writes output (`dbg`
included), reads input, the clock, files, the network or the system's
randomness, makes a channel or a task, or starts a process. Such a test's
result depends on its code alone, so unchanged code cannot pass one run
and fail the next.

- Reading a hash counts as an effect here. `String.hash`, or
  `Hashable.hash` of a String, a collection or a struct, is keyed by a
  seed each run draws, so the next run may hash the same value
  differently.
- An app field its group's `boot` publishes is not an effect, since the
  boot is part of the test's code.
- A test with effects always runs, since what it reads may have changed.
- Only a pass is kept. A test that failed, was blocked or timed out runs
  every time until it passes.
- A test is skipped after lines move above it, unless an assertion whose
  failure it reads as a value (a `testing.check`) moved, or a typed
  literal it reaches moved.

A file whose every selected test is unchanged and has no effects is not
loaded at all, as long as none of the files its program is built from
changed. Its tests are reported from what the cache kept, as they would
be if it were loaded. This starts with the second run after its program
last changed, since the first run decides each test on the program the
cache kept.

| To | Do |
|---|---|
| run every test, and keep what passes | `--all` |
| also skip an unchanged test that has effects | `--changed`. Its code is the code that passed, but the files, clock or network it reads may not be. |
| see why each test ran | `NOMI_DEBUG_ARTIFACT_CACHE=1`, which says on standard error: no stored pass, its effects, or which function's code differs; and for each file, that it was answered from the cache, or why it was loaded. |

A run with no cache (`NOMI_ARTIFACT_CACHE=off`, a fresh CI machine, the
browser) runs every test. A standard library module's tests always run.

### Timeouts

Each test may run for 10 seconds of wall-clock time, counting its group's
`clock`, `boot` and `setup` with its body. A `group` with `clock
Clock.Virtual` is held to real time too. `--timeout <duration>` changes
the limit, written as `30s`, `2m` or `500ms`, and `--timeout 0` removes
it.

A test still running when its limit passes is stopped, with the tasks it
started, and fails. The tests after it run as usual. Its failure is at
the line it was running in its own file, outside the standard library,
and lists where it was running, innermost call first, each as
`<path>:<line> in <function>` (a test body is named by its test):

```console
FAIL coins_test.nomi :: flips forever
  line 7: did not finish within 10s, so it was stopped
  it was running:
    coins_test.nomi:7 in flips
    coins_test.nomi:12 in flips forever
  help: `nomi test --timeout <duration>` sets how long a case may run (10s unless given), and `--timeout 0` removes the limit
```

- A `subtests` table is one test, so its rows share the limit.
- `nomi run` has no limit, and neither has a test run under the debugger
  (`nomi dap`), where a paused test must not time out.
- Work inside a single host function call cannot be stopped until the
  call returns.

**A virtual-clock test waiting outside the program.** A test under `clock
Clock.Virtual` that is still waiting on a socket or a process when its
limit passes cannot be stopped, since the virtual clock cannot wake such a
wait. The test fails, naming where it waits. No test after it starts in
that run, since a virtual-clock test beside it is not safe. `nomi test`
reports the tests before it, reports each test after it as not run, and
exits nonzero:

```console
FAIL server_test.nomi :: waits for a client
  did not finish within 10s and could not be stopped: it was waiting outside the program
  it was waiting at:
    std/net.nomi:545 in Listener.accept
  help: `nomi test --timeout <duration>` sets how long a case may run (10s unless given), and `--timeout 0` removes the limit
FAIL server_test.nomi :: answers
  did not run: a case before it was still waiting outside the program when its time ran out, and no other case can start beside it
```

Under the real clock the same wait is stopped like any other, and the
tests after it run.

**Deadlock.** A test whose every task waits for another of its tasks, on
either clock, fails at once rather than at its limit (spec §16
*Deadlock*). Its failure is at the line the test waits on, and lists each
task's wait, the test's own first:

```console
FAIL queue_test.nomi :: drains the queue
  line 9: every task is waiting, so none can run again:
    the test waits for a task to end at queue_test.nomi:9
    the task spawned at queue_test.nomi:6 waits to receive on a channel at queue_test.nomi:4
```

### Output

What a test writes while it runs (`io.print`, `io.write`, `io.inspect`
and `dbg`) is reported under the test, indented two spaces, for passing
tests too:

```console
ok a_test.nomi :: passes
  dbg line 4: 5 = 5
  printed
FAIL a_test.nomi :: fails
  dbg line 10: 6 = 6
  line 11: assertion failed
    assert False
```

- A test's output includes what its group's `boot` and `setup`, its body,
  the tasks it starts, and a `once` initializer it is the first to force
  write.
- A failing test's output comes before its failure. A test stopped early
  keeps what it wrote before stopping.
- Tests run one at a time, so outputs never interleave.
- `dbg` lines keep their color when the report is colored.
- In a test outside any `io.capture`, standard error is part of the
  test's output. Output inside an `io.capture` belongs to the capture, as
  anywhere, except `dbg`, which goes to the test.
- Output a task writes after its test has finished goes to standard
  output in text mode, and to standard error in JSON mode.
- An unchanged test does not run and writes nothing. It has no effects,
  so it had nothing to write.

### Line diffs

When `assert a == b` fails, both operands are Strings and at least one
holds a line break, the report shows a line diff in place of the two
values:

```console
  line 7: assertion failed
    assert output == """ lines 8-10 """
    expected """ ... """ (-) and actual output (+) differ

         8   │ balance?
         9 - │ Your balance: 500
        10 - │ bye
             │ \ no newline at end
           + │ Your balance is 500
           + │ bye  $
             │ ($ ends a line that ends in whitespace)
```

The left operand is the actual value and the right the expected, so put
the value under test on the left. Each row is a marker, `│`, then the
line as it is:

- `-` marks a line only the expected side has, `+` a line only the actual
  side has, and a blank marker a line both have.
- When the expected side is a `"""` literal in the file, each of its lines
  carries its line number in the file. A line only the actual side has
  carries none. The assertion line shows the literal collapsed, `"""
  lines 8-10 """`, or `""" ... """` when its lines cannot be numbered (an
  interpolated value with a line break changed their count).
- A changed empty line reads `(empty line)`.
- More than three unchanged lines away from a change collapse to `... N
  lines match ...`.
- A changed line that ends in whitespace ends in `$`, and a trailing tab
  reads `\t`. A carriage return reads `\r`. When only one side ends in a
  newline, the other's last line is followed by `\ no newline at end`.
- The report has no `values:` row for a String equal to either side line
  for line, with trailing whitespace and final newlines set aside. When no
  row is left, the `values:` heading goes too.

A failed `refute a == b` or `assert a != b` means the two were equal, so
it has no diff. An `Assertable` whose `AssertionDetails` sets `actual` and
`expected` to different values gets a line diff of the two in place of
its `actual:` row.

### JSON Lines

`nomi test --format json` reports as JSON Lines on standard output in
place of text (`--format text` is the default). Each test produces one
record, and a summary record comes last:

```json
{"type":"test","file":"/abs/path/a_test.nomi","line":14,"end_line":17,"name":"a_test.nomi :: fails","status":"failed","message":"  line 16: assertion failed\n    assert x == 4","error_line":16,"output":"dbg line 15: x = 3\n","report":"FAIL a_test.nomi :: fails\n  dbg line 15: x = 3\n  line 16: assertion failed\n    assert x == 4\n"}
{"type":"file","file":"/abs/path/b_test.nomi","name":"b_test.nomi","status":"failed","message":"...","report":"..."}
{"type":"test","file":"/abs/path/a_test.nomi","line":20,"end_line":22,"name":"a_test.nomi :: counts","status":"blocked","message":"a_test.nomi:9:20: this call to `skip_odd` is not supported yet, so `fn evens` cannot run","error_line":9}
{"type":"summary","passed":3,"failed":2,"blocked":1}
```

| Field | What it holds |
|---|---|
| `file` | The absolute path. |
| `line`, `end_line` | The declaration's first line, which `--line` matches, and its last. A tool should find a result by `file` and `line`: `name` is the report's label, and an attached test's label holds display wording and line numbers. |
| `name` | The label the text report prints. A test in a `subtests` block has one record per row, all at the test's `line`, each `name` carrying its row. |
| `status` | `passed`, `failed` or `blocked`. |
| `message` | The block the text report prints under a failing test, without color. Empty for a passing test. |
| `error_line` | The line the failure points at. Left out when there is none. |
| `output` | What the test wrote while it ran, without color. Left out when it wrote nothing. |
| `report` | What the text report prints for the record, trailing newline included: `ok <name>`, the `FAIL` line and its block, or the `BLOCKED` lines, each with the test's output under it. |
| `cases`, `failed_cases` | For a test that runs `subtests`, the rows it ran and the rows that failed (spec §17 *Subtests*). |
| `decided`, `effects` | Why the test ran or did not ([below](#json-lines)). |

- A `blocked` test is one the VM could not run ([When code cannot run
  yet](#when-code-cannot-run-yet)). Its `message` is the `BLOCKED` lines'
  text: for code the compiler could not compile, the error `nomi check`
  reports, as `<path>:<line>:<col>: <message>` with a
  `<path>:<line>:<col>: help: ...` line per hint, the path relative to the
  working directory when it is under it. Its `error_line` is that code's
  line when it is in the test's own file. A test that cannot run counts as
  one blocked test, whatever its rows.
- `report` is colored, with its source lines highlighted, when text mode
  would color standard output, which `NOMI_COLOR=always` forces even
  though standard output is a pipe. Otherwise it is plain. `message` is
  never colored. An editor shows `report` in an output panel and uses
  `message` for diagnostics.
- A `"type":"file"` record is a failure that stopped a whole file from
  running, such as a type error: the text report's `FAIL <file>: <error>`
  line. It has no `line`.
- The summary counts cases, not tests.
- When the artifact cache holds the program ([Unchanged tests](#unchanged-tests)),
  each passed or failed test's record carries `decided`: `unchanged` for a
  test that did not run, and for one that ran, why: `new` (no stored
  pass), `changed` (its code or settings differ), `moved` (an assertion
  whose failure is a value moved), `effects` (it has effects or reads a
  hash) or `all` (`--all`). `effects` is `true` for a test whose code can
  have effects or read a hash, as `--reaching` records also carry it. The
  summary counts the unchanged cases, which `passed` includes, as
  `unchanged`. These fields are left out when no cache was used or nothing
  was unchanged.

In JSON mode, standard output carries only records: a test's output is in
its record. The exit status is the same as in text mode.

`--line`, an editor's test lens and the debugger treat a test that runs
`subtests` as one test. A breakpoint in a `subtests` body stops once per
row, in a frame of its own.

### The test environment

**`NOMI_ENV`.** `nomi test` sets the environment variable `NOMI_ENV` to
`test` for the run, unless it is set already. Nothing else reads it: a
program the tests start reads it from `startup.env` as it reads any
variable. `nomi run` does not set it. A `boot` that a test group's `boot`
line calls gets the `Startup` that line builds, not the real environment,
so a test passes the variable itself: `boot boot(Startup{env:
{"NOMI_ENV" => "test"}})` ([App Fields, Defer &
Context](/app-fields/#settings-per-environment)).

**The working directory.** A test file's working directory is its package
root: the nearest directory at or above the file that holds a
`nomi.toml`, or the file's own directory when there is none. So a test
that reads its package's files by a relative path
(`fs.read_text("data/rates.csv")`) reads the same files wherever `nomi
test` runs.

## Formatting

`nomi fmt` gives every Nomi program one layout. It has no options. This
page covers the command and the layout rules it applies.

### Running `nomi fmt`

```console
$ nomi fmt -w .
```

`nomi fmt [paths]` formats each file, and each `.nomi` file under each
directory. With no flag it prints the result on standard output, and with
no path it formats standard input.

| Flag | What it does |
|---|---|
| `-w` | Writes the result to each file. |
| `-l` | Lists the files that would change, and exits 0. |
| `-check` | Lists the files that would change, and exits 1 when there are any. This is the check for a CI step. |
| `-d` | For each file that would change, prints a unified diff of the file against its formatted text, with three lines of context, and exits 0. A formatted file prints nothing. |

Editors format on save through `nomi lsp`. At a workspace's root, a flag
with no path formats every member ([Workspaces](#workspaces)).

`nomi fmt` indents 4 spaces per level and breaks lines at 100 columns. It
keeps a few layout choices of the author's, which Writing Nomi lists
([Let `nomi fmt` own the layout](/writing/files-and-layout/#1-let-nomi-fmt-own-the-layout)),
and decides the rest from the syntax and the width. It never changes the
text of a string, a template's markup included.

### Blank lines

- A statement that spans more than one line gets a blank line before it,
  unless it opens its block, and after it, unless it closes its block. A
  block's final expression counts as a statement.
- Whether a statement spans lines is decided as rendered at the block's
  indent, so a call that fits in a shallow block may break, and be set
  apart, in a deeper one.
- A `case`, a nested block, a triple-quoted string written across lines
  and a literal broken after its opening bracket always span lines.
- A stacked pipeline, or one broken because it does not fit, is set
  apart. One that fits on its line sits with its neighbors.
- A binding `else` is measured by its first line, so a run of one-line
  guards reads as one step. A binding `else` with arms is laid out as a
  `case`.
- One-line statements sit together, and a single blank line the author
  writes between them is kept.
- A blank line at the top or bottom of a block is removed, and a block's
  imports are followed by one.

### Strings and templates

A string is never split. A double-quoted one, typed (`Html"..."`) or not,
stays on its line however long. A triple-quoted one written on one line,
`Html"""<i>${n}</i>"""`, stays on one line when it fits, and is framed,
its body on lines of its own, when it does not.

A framed triple-quoted or multi-line backtick string's body and closing
delimiter share one indent, taken from the line the opening delimiter is
on. A literal that starts its line (a statement, a function's result, an
argument on a line of its own) puts them at that line's indent:

```nomi
fn footer() -> Html
    Html"""
    <footer class="site">
      <p>Made with Nomi</p>
    </footer>
    """
end
```

A literal that follows code on its line (after a binding's `=`, a struct
field's `:`, a map entry's `=>`, a case arm's or lambda's `->`, `return`,
or a declaration's header) puts them one level in, the way a broken
pipeline continues after `=`:

```nomi
fn page(name: String, avatar: Option<String>) -> Html
    title = Html"""
        <h1>${name}</h1>
        """

    case avatar
        Some(url) -> Html"""
            ${title}
            <img src="${url}" alt="">
            """

        None ->
            title
    end
end
```

- A case arm's or a lambda's literal stays on the `->` line.
- `nomi fmt` moves a body written at another indent to this one, with its
  closing delimiter, so the lines keep their nesting relative to each
  other and the string's value is unchanged.
- A `${...}` written on one line stays on one line, however long the line
  of text around it, since that text cannot break either. One whose
  expression spans lines, in a triple-quoted body, is laid out from the
  column of its `${`, so its lines stay with the text around it.

### Pipes

A pipe written on one line stays inline, and one written across lines
stays stacked, each `|>` aligned with the subject. An inline chain breaks
only when it overflows, and a stacked one is never joined. An
overflowing chain bound to a name moves under the binding, one indent in.
A pipeline with a `then` or `tap` stage is always stacked, since that
lambda's body ends at the next `|>`. The arms or branches of a `|> case`
or `|> if` stage sit one indent in from the line its `|>` is on.

### Values bound to a name

A value bound to a name (a local binding, a destructuring, a `once`), a
struct field's value in a literal and a field's default in a declaration
stay on the name's line when they fit there.

A value the grammar closes with `end` (an `if`, a `case`, a lambda, a
`begin` or `concurrent` block, with or without a `?` or `!` after its
`end`) that does not fit moves to the lines below, one indent in, so its
keyword and its `end` share a column. `nomi fmt` rewrites this:

```text
misses = if String.contains(game.word, letter) then
    game.misses
else
    game.misses + 1
end
```

as this:

```nomi
misses =
    if String.contains(game.word, letter) then
        game.misses
    else
        game.misses + 1
    end
```

- A value closed by a bracket (a struct literal, a call, a list or a map)
  stays on the name's line and breaks inside its brackets. So does a
  lambda whose body is a struct or triple-quoted literal, since it ends
  with the literal's closer.
- An overflowing pipeline moves under the name, as above.
- An `if` or a lambda that does not fit on the name's line but fits on
  one line below it is written there on one line.
- A binding `else` keeps its value on the binding's line, and so do a
  named argument, a map entry, a parameter's default, `return` and
  `assert`.

### Bodies, `if` and lambdas

A function's, a declaration's and a test's body always goes on the lines
below its header, one indent in, closed by `end` at the header's indent.
An empty one is `end` on the header's line.

- A guard (`if n < 0 then return 0`) and a binding `else` stay on one
  line whenever they fit, so a run of guards reads as a run of one-line
  statements.
- A two-branch `if` is written inline (`if c then a else b`) up to 50
  columns, or up to the line's width when its `else` is one atom such as
  `None`, `0`, `""` or `[]`. An inline `if` too wide for its line is
  written in block form.
- An `else if` chain is always in block form. So is a binding `else`
  whose statement holds an `if` or a `case`, so `else`, `return`, `if`
  and `then` never share a line.
- An inline `if` that something follows on its line, as a binary
  operator's left operand or a pipe's head, goes in parentheses. An `if`
  stage that another stage follows is written in block form.
- In a block `if`, `else` and `else if c then` start their own lines at
  the `if`'s indent.
- A single-expression lambda whose body is an `if` holding `break`,
  `continue` or `return` goes below the header, closed by `end`, as does a
  value-producing lambda body that does not fit. A call it ends closes
  with `end)`.
- A lambda body written below its `->` stays there, closed by `end`, even
  when it would fit on the header's line. So the layout does not change
  between one run of `nomi fmt` and the next.

### `case` arms

When every arm fits on one line as `pattern -> body` and no body is a
block, the arms sit on consecutive lines. Otherwise every arm breaks,
with one blank line between every two arms:

- a triple-quoted body keeps its `"""` on the pattern's line;
- any other body, a block's statements included, goes on the lines below
  the `->`, one indent in.

A triple-quoted body or a stacked pipeline breaks the arms as a block
does. A binding `else` with arms is laid out the same way. So the arms of
one `case` always share one layout. Blank lines the source puts between
arms are ignored, and a comment stays above its arm. A long `or` pattern
breaks after each `or`.

### Alignment

Consecutive one-line items of one construct line up:

- a `case`'s arms, with or without a subject, at their `->`;
- a struct declaration's fields, their types after `name:`
  (`at:       Place`); a default's `= value` is not a column of its own;
- a multi-line struct or record literal's fields, a multi-line call's
  named arguments and a multi-line parameter list's parameters, the value
  or type after `name:` (`name:   "goblin",`);
- a multi-line map literal's entries, at `=>`;
- rows: a multi-line list or argument list whose items are all tuples of
  one length, or all calls of one callee with one argument count, pads
  each column after its comma to the column's widest entry
  (`("Mei",    100),`), as a `subtests` table is written;
- comments that end consecutive lines of code at one indent;
- consecutive `once` declarations, at their `=`.

```nomi
struct Monster
    name:       String
    hit_points: Int = 10
end

fn label(n: Int) -> String
    case n
        0   -> "none"
        100 -> "a hundred"
        _   -> "some"
    end
end
```

A run of such items on consecutive lines at one indent aligns on its own.
A blank line, a comment line or an item over several lines ends the run,
so a `case` whose arms put their bodies below `->` aligns nothing.

Within a run, two neighboring items whose left parts are both at most 40
columns wide always align. Past that, an item starts a new section when
its left part is 2.5 times wider or narrower than the geometric mean of
its section's so far. Each section aligns on its own, so one long item
leaves the lines around it aligned. Rows have no such limit. Widths are
display columns, as line width is measured.

Alignment comes after the line breaks and never changes one: a run that
padding would take past 100 columns stays unaligned. Local bindings' `=`,
enum variants' payloads, one-line literals and pipelines are not aligned.

### Declarations and imports

- Declarations with bodies get a blank line between them.
- Bodyless declarations of one kind (`once`, `type`, `typealias`, `host
  type`, `host fn`, a run of `derive`s for one type) may sit together,
  and a blank line written within a kind is kept. Different kinds are
  separated by a blank line. A bodyless declaration with a doc comment
  stands apart.
- The same holds inside `impl` and `interface` blocks.
- Consecutive `derive`s for one type lose the blank lines between them.
- A test group's `clock`, `boot` and `setup` move to the top of the group,
  in that order.

A file's or block's imports are combined into one `import` block:
`import` alone on its line, one entry per line, and `end`, sorted with
`std::` paths first. A lone import stays bare.

- Separate `import` lines of one path merge into a selector list (`import
  std::calendar.{Date, Months}`). Two entries of one block do not.
- A comment line between two `import` statements keeps them apart, and
  each side is combined and sorted on its own.
- A file with both writes an `import` block and then a `pub import`
  block.
- An import inside a block moves to the top of that block.

### Other rules

**Tail `return`.** A `return` that is the last thing a function, lambda
or test body does is removed, including the last expression of each
branch of a tail `if` and each arm of a tail `case`. A bare `return` at
the end of a `Unit` body goes when an expression statement comes before
it. Two cases keep their `return value`s: a tail `if` or `case` in a test
body, since its branches' values need not share a type there, and a tail
`if` with no final `else`, since such an `if` is a statement and has no
value.

**Trailing commas.** A multi-line call has a trailing comma after its last
argument when it has more than one argument, and none when it has one.

**Struct literals and anonymous struct types** stay on one line when
short, and break one field per line, each with a comma, when long. The
break is made at the braces, so a long anonymous struct in a parameter's
type breaks itself, not the parameter list. An anonymous struct type or
variant written across lines keeps one field per line.

**Literals.** A literal written with a line break after its opening
bracket stays broken, its first element on the line below the bracket;
delete that line break to join it again. A list of number literals is
filled, as many elements to a line as fit; a list of other literals is
not. When literals (lists, maps, sets, struct literals) nest three deep,
the outermost breaks, and the ones inside it stay on one line when they
fit. A comment inside a bracketed list stays with its item, and a list
that holds a comment is written one item per line.

**Operators.** A long comparison or `and`/`or` chain breaks before the
operator, the right operand one indent in, and a broken chain puts each
operator on a line of its own. One space follows `not`, and parentheses
written around it or its operand stay. A `?` or `!` sits against its
expression.

**Comments.** A trailing comment is never moved to make room, so it may
run past 100 columns.

## Building

`nomi build` turns a program into something that runs without the
compiler: an executable, a WebAssembly module, a folder for a browser, or
a compiled program for a `nomi-vm` to run. This page covers each kind of
build, what a build carries with it, and how a host calls a program's
exported functions.

### Executables

```console
$ nomi build app.nomi
$ ./app
```

`nomi build <file> [-o <out>] [--target <os>/<arch>]` writes one
executable: the `nomi-vm` binary with the compiled program appended to
it, the way `deno compile` and `bun build --compile` work. At startup
`nomi-vm` reads the program from its own file and runs `main` exactly as
`nomi run` does: the same arguments, standard input, signal handling,
output and exit status. It skips the compiler, so a hello-world program
starts in a few milliseconds, and then runs on the same VM at `nomi run`
speed. It is not native code.

**The output.** The executable goes in the working directory, named after
the file without `.nomi`, unless `-o` names it. `nomi build <dir>` builds
the one entry point of a package's directory ([Project
layout](#project-layout)) and names the executable after the directory.
Beside the directory, that name is the directory itself, so `nomi build`
refuses it there and asks for `-o`.

**What it refuses.** `nomi build` refuses what `nomi run` would refuse,
with the same text, and writes nothing. It also refuses:

- a file without `fn main`, which has nothing to build, unless it has an
  `export fn` and the target is `wasip1/wasm` ([Calling exported
  functions](#calling-exported-functions));
- a test file;
- a program with a `todo` or a `dbg` in any of its files, whether or not
  a run would reach it (spec §11 *Unwritten code: `todo`* and spec §8
  *`dbg`*);
- a call its target cannot make ([Effect classes](#effect-classes)).

The `todo`s and `dbg`s are one list, in file and source order, under one
header that counts them. Each line is the position and the item: a `todo`
with its reason, a `dbg` with its operand cut after 40 characters with
`...`, and `|> dbg` for a pipe stage:

```console
nomi build: 1 todo and 2 dbgs remain:
  main.nomi:2:5 todo "parse the header"
  main.nomi:7:5 dbg total + 1000000000 + 2000000000 + 300000...
  main.nomi:8:18 |> dbg
```

**Targets.** `--target <os>/<arch>` picks the platform, such as
`linux/amd64`, `windows/amd64`, `js/wasm` or `wasip1/wasm`. Without it
the executable is for the platform `nomi` runs on. A release builds
executables for every platform, and a built executable needs nothing
else installed.

#### Where `nomi-vm` comes from

`nomi-vm` comes in two builds: the full one, and a lean one without the
network and WebAssembly modules, which `nomi build` uses for a program
that reaches neither. `nomi build` takes the first of these that it
finds:

1. For its own platform, a `nomi` from a release archive carries both
   builds, compressed, and unpacks the one a build needs into its cache
   the first time.
2. `nomi-vm` beside `nomi` (or beside the file a symlinked `nomi`
   resolves to), built for the target.
3. For a `nomi` not from a release archive, a source checkout of the
   compiler: it builds `nomi-vm` with `go build` and caches it. A `nomi`
   from `go install` and a development tree work this way.
4. A `nomi-vm` unpacked or downloaded earlier for this release and
   target.
5. A download of the platform's runners archive,
   `nomi_<version>_<os>_<arch>_runners.tar.gz`, from the release this
   `nomi` is. It is checked against the release's checksum file, and only
   that `nomi-vm` is extracted and cached. `nomi build` prints the URL it
   downloads, and with no network the error names it.

A prebuilt `nomi-vm` must come from the same commit as `nomi` and be the
build asked for. `nomi build` refuses a `nomi-vm` from another commit, or
a plain one where a program needs `nomi-vm-compiler`.

A program that imports `std::compiler` is appended to `nomi-vm-compiler`,
which links the compiler and has no lean build. A release ships it in an
archive of its own per target,
`nomi_<version>_<os>_<arch>_compiler.tar.gz`. Unpack it beside `nomi`, or
let `nomi build` download it.

A release keeps the runners it unpacks or downloads in the runner cache
(`nomi cache` lists it), one directory per release. A release's directory
that no build has used for two weeks is removed by a build of another
release, which looks at most once a day. If that release builds again,
it unpacks or downloads its runners again.

#### WebAssembly targets

A WebAssembly target, `js/wasm` or `wasip1/wasm`, writes `<name>.wasm` by
default. Nothing may follow a module's last section, so the program goes
inside the module.

**`wasip1/wasm`.** The module carries the program as one more active data
segment, which the WebAssembly engine writes into a 4 MiB area of the
`nomi-vm`'s own memory when it instantiates the module. The module reads
its program from there, so it needs no file access: `wasmtime run
hello.wasm` runs it, and so does a browser's WASI shim with no file
system. The area adds nothing to the file, but it raises the module's
declared initial memory by 4 MiB, to 12.3 MiB for the reactor without
the network and 15.8 MiB for the one with it. `nomi build` refuses a
program whose compiled form, embedded files included, is larger than the
area, and names the limit. A `wasip1/wasm` program with at least one
`export fn` is written as a WASI reactor instead of a command module
([From a WASI host](#from-a-wasi-host)).

**`js/wasm`.** The module carries the program in a custom section named
`nomi.image`, which every runtime skips. A module cannot read its own
sections, so it looks where its host can supply them: it uses
`globalThis.nomiImage` when a loader has set it to the section's bytes
(`new Uint8Array(WebAssembly.Module.customSections(module,
"nomi.image")[0])`), and otherwise reads the file argv[0] names through
the host's `fs`.

Beside a `js/wasm` module, `nomi build` writes `wasm_exec.js`, the
module's JavaScript support file, and `nomi-node.mjs`, which runs the
module under Node 22 or later with nothing else installed:

```console
$ node nomi-node.mjs hello.wasm [args...]
```

The words after the module are its `startup.args`, and Node's whole
environment is its `startup.env`, whatever their size. The loader sets
them as `globalThis.nomiArgs` and `globalThis.nomiEnv` before the module
starts. Go's js/wasm support file has room for 8 KiB of arguments and
environment, so only the module's path and the variables the Go runtime
reads as it starts (`GODEBUG`, `GOGC`, `GOMEMLIMIT` and `TMPDIR`) go
through it. `nomi.js` passes only the `env` its caller gives, the same
way.

The `js/wasm` build has the browser build's limits: its file system is
in memory, empty under Node, and a call nests at most 1,000 deep. A
command-line program that reads real files belongs on `wasip1/wasm`.

Every release ships a runners archive for each WebAssembly target. The
`js/wasm` archive also carries the `wasm_exec.js` its `nomi-vm` needs,
and the `wasip1/wasm` archive carries `nomi-vm-reactor` beside `nomi-vm`.

### Effect classes

A std host function that acts outside the program in a way some target
cannot has an effect class:

| Class | Calls |
|---|---|
| `files` | std::fs's |
| `processes` | std::process's |
| `network` | std::http's requests |
| `connect` | std::net's, std::tls's and std::udp's dials (a Unix socket's included) and std::net's name lookups |
| `listen` | a server, a listener or a bound datagram socket |

| Target | Has |
|---|---|
| your platform's executables | every class |
| `js/wasm` | `files` (in memory) and `network` (through the browser's `fetch`) |
| `wasip1/wasm` | `files` |

`nomi build` walks what `main`, the boot and the exported functions can
reach, and refuses a program that reaches a call of a class its target
lacks. It writes nothing, and lists each call in the program's own code
that reaches the class: the std function it calls (`fs.read_text`), the
host function that one reaches (`fs/host.read_text`), and the function
the call is reached from. A hint follows:

```console
$ nomi build p.nomi --target js/wasm
nomi build --target js/wasm: this program starts programs, which a js/wasm module cannot do:
  p.nomi:4:23: `process.output` calls `process/host.start` (reached from fn main)
hint: build for your platform without --target, or pass --allow-unsupported processes
      to build anyway; the calls then answer Err(.Unsupported{...})
```

The walk counts a call in a branch the program never takes, so
`--allow-unsupported <class>` (repeatable) builds anyway. Such a call
returns `Err(io.Error.Unsupported{operation:, target:})` when it runs; it
never traps. `--no-vm` names no target and is not checked.

- `nomi build --web` of a program that reaches `files` prints one line:
  `` nomi build --web: this program uses files; in the browser it sees
  only the files run's "files" option gives it ``.
- std::signals has no class. A program that receives signals builds for
  every target. Where no signal arrives (Windows, a browser, WASI),
  `signals.receiver` answers `Err(Unsupported)`, so a command-line tool
  subscribes where it can.
- A `wasip1/wasm` build of a program that compiles or runs a WebAssembly
  module with std::wasm is refused: `` nomi build: this program uses
  WebAssembly modules, which no runner for wasip1/wasm has; build it for
  another target ``. On the other targets the runner has std::wasm, and a
  program that reaches neither std::wasm nor the network gets the smaller
  runner with neither.

A class is about what a target can do. What a project lets its program
do, on any target, is an [effects list](#effects-lists).

### Embedded files

A program's `embed` declarations (spec §18 *Embedded files*) are read
when the program is compiled, so every build carries their files. An
executable, a WebAssembly module, a `--web` folder's `app.wasm` and a
`.nomic` hold the bytes in the compiled program, and read no file but
their own when they run. With the source tree deleted, a build serves
its pages and applies its migrations. Patterns name files from the
package root, as import paths do, whatever directory the declaring file is
in.

- **Reading.** A file's contents are read when the program reads that
  file, never all at once. A built executable or `.nomic` keeps the files
  after its code and maps them, so starting it costs the same however
  much it embeds, and a file it serves is paged in by the operating system
  rather than held in the program's memory. `nomi build` writes them from
  the files on disk without loading them whole.
- **Under `nomi run` and `nomi test`,** an embedded file is read from disk
  when the program reads it. A file that changed after the program was
  compiled stops the program with an error naming the file; run it again
  to embed the new contents. The REPL reads them from its working
  directory, and a tour example reads its `// FILE:` data files.
- **A missing folder.** A pattern whose folder or file does not exist yet,
  such as a frontend's `web/dist` before its first `npm run build`, is a
  warning in `nomi run`, `nomi check`, `nomi test`, the REPL and the
  editor. The program compiles with that path as an empty directory, and a
  read under it returns `NotFound`. `nomi build`, for every target,
  refuses it as an error, so a release never carries an empty frontend. A
  program with such a warning is not kept in the artifact cache, so each
  run reports it, and the run after the folder appears embeds its files.
- **Size.** Only the declarations a program reaches go into its build, so
  an `embed` nothing reads costs nothing. The files count toward the
  compiled program's size, so a `wasip1/wasm` module's 4 MiB limit
  includes them.

### Compiled programs and `nomi-vm`

`nomi build <file> --no-vm [-o <out>]` writes the compiled program alone,
`<name>.nomic` in the working directory by default. It needs no
`nomi-vm`, and the same file runs on every platform's `nomi-vm` and in a
reactor ([Loading a program into a reactor](#loading-a-program-into-a-reactor)).

- It records the program's exported functions, so a program with an
  `export fn` and no `fn main` builds too. `nomi-vm` and `nomi run` refuse
  to run such a program, with `` this program has no `fn main`; it is
  called through its exported functions ``, and exit 1.
- It refuses what `nomi build` refuses, with the same text.
- It takes no `--target` and no `--web`. A test file has no compiled
  program.

**Running one.** A `nomi-vm` with no program of its own takes one when it
starts:

```console
$ nomi-vm <program.nomic> [args...]
$ nomi-vm [-] [args...]          # the .nomic file framed on stdin
$ nomi-vm --version
$ nomi-vm --help
```

- Given a path, it reads the `.nomic` file there and passes the words
  after the path to the program as `startup.args`.
- Given no path, or `-`, it reads one `.nomic` file from the start of
  standard input, using the header's length, and reads nothing past its
  last byte. The rest of standard input is the program's own input, and
  the words after `-` are its arguments. So `cat app.nomic input.txt |
  nomi-vm` runs `app` over `input.txt`. Standard input is the way to hand
  a program to a host with no file system, such as a browser's WASI shim.
- A `wasip1/wasm` `nomi-vm` takes a path through a preopened directory
  (`wasmtime run --dir=. nomi-vm.wasm app.nomic`), and a `js/wasm` one
  under its loader reads a path through Node's `fs` (`node nomi-node.mjs
  nomi-vm.wasm app.nomic`). Either takes the program on standard input.
- A `nomi-vm` whose standard input is a terminal, empty or not a `.nomic`
  file prints its usage. A word starting with `-` other than these is a
  usage error.
- A `nomi-vm` that `nomi build` appended a program to runs that program
  and treats every argument as the program's, so `./app --version` passes
  `--version` to `app`.

`nomi run <file.nomic> [args...]` runs a compiled program in the `nomi`
process, as `nomi-vm` would, with `std::compiler`'s hosts linked. `nomi
run` recognizes a `.nomic` file by its first eight bytes, whatever its
name.

**Versions.** `nomi-vm` refuses a compiled program whose format version
differs from the one it reads, before it runs anything: `` app.nomic was
written by nomi v0.0.1 in program format 17, and this nomi-vm (nomi
v0.0.2) reads format 18 ``, followed by how to fix it. Programs written by
different versions of `nomi` in the same format run. It also refuses a
program with a flag it does not know, and a program that imports
`std::compiler` when it does not link that module's hosts. A damaged or
truncated file is an error naming it. All of these, and every usage
error, exit 1, as a failed program does.

**The file format.** A `.nomic` file is a header followed by the
program's image:

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | Magic: the bytes `NOMIC` and three zero bytes |
| 8 | 4 | The program format version, a little-endian u32 |
| 12 | 4 | Flags, a little-endian u32. Bit 0: the program imports `std::compiler`. Every other bit is zero. |
| 16 | 2 | `n`, the length of the next field, a little-endian u16 |
| 18 | `n` | The version of `nomi` that wrote it, in UTF-8, as `nomi --version` names it (the commit, or for a release, the tag and the commit) |
| 18 + `n` | 8 | `L`, the image's length, a little-endian u64 |
| 26 + `n` | `L` | The image, the same bytes `nomi build` appends to `nomi-vm` |

#### `nomi build-vm`

`nomi build-vm` writes a `nomi-vm` with no program in it, for running
`.nomic` files:

| Command | Writes |
|---|---|
| `nomi build-vm [--target <os>/<arch>] [-o <out>]` | `nomi-vm`, with `.exe` or `.wasm` as the target needs. For `js/wasm` it also writes `wasm_exec.js` and `nomi-node.mjs` beside it, and for `wasip1/wasm` it writes the command module. |
| `nomi build-vm --reactor [-o <out>]` | `nomi-vm-reactor.wasm`, the WASI reactor, which takes its program through `nomi_load` ([Loading a program into a reactor](#loading-a-program-into-a-reactor)). It writes `nomi-wasi.js` and `nomi-wasi.d.ts` beside it, creating their folder if needed. |

- `--no-network` writes the lean build, the one `nomi build` uses for a
  program that makes no network or WebAssembly call. It runs any other
  program, and refuses one that reaches the network or a WebAssembly
  module before running it.
- `--compiler` writes the build that links `std::compiler`'s hosts, which
  a compiled program importing `std::compiler` needs. It has no lean
  build, so `--compiler` and `--no-network` do not go together.
- The reactor exists only for `wasip1/wasm`, so `--reactor` with any
  other `--target` is a usage error.
- `nomi build-vm` takes no program file, and neither form takes `--no-vm`,
  `--web` or `--static`. A program with an `export fn` built with `nomi
  build --target wasip1/wasm` is already a reactor with that program
  inside it.

It gets the `nomi-vm` where `nomi build` gets one ([Where `nomi-vm` comes
from](#where-nomi-vm-comes-from)).

### A program in the browser

`nomi build <file> --web [-o <dir>] [--static <dir>]` writes a folder
that any static file host can serve, which runs the program's `main` in a
browser. The default folder is `<name>-web` in the working directory:

| File | What it is |
|---|---|
| `app.wasm` | The `js/wasm` module `--target js/wasm` writes, with its memory capped at 1 GiB. |
| `nomi.js` | An ES module: the loader and its `run` and `load` functions, with the js/wasm support file `wasm_exec.js` that its `nomi-vm` needs inside it. Each run starts this same file as its module worker. |
| `nomi.d.ts` | TypeScript declarations for `nomi.js` ([From a page](#from-a-page)). |
| `index.html` | A page that runs `main`, with an output pane and an input line. |
| `locales/<tag>.nomil` | For a program that lists its locales, one file per listed locale that `[i18n].web_embedded` leaves out ([Locales in the browser](#locales-in-the-browser)). |

The page needs a server, since a browser does not fetch modules from
`file:` URLs. `python3 -m http.server -d hello-web` serves one locally.
Serve `app.wasm` as `Content-Type: application/wasm`, compressed with
brotli or gzip (a hello world is 11 MB, 2 MB with brotli). Cloudflare
Pages, Netlify and Vercel do both themselves. Without that content type
the loader works, compiling from the whole response instead of
streaming it.

**The generated page.** `index.html` loads `nomi.js` with a `<script
type="module" src>` and no inline script, so it works under a strict
`script-src`. `nomi.js` mounts itself on every element with a
`data-nomi-program="app.wasm"` attribute: an output pane with standard
error in a distinct color, an input line that is enabled while the
program waits for a line (Enter sends it, Ctrl-D on an empty line ends
the input), the exit status, and a button that runs the program again. A
page that imports `run` itself needs no such element.

`nomi.js` runs `wasm_exec.js` only where a program runs: in the worker,
or on the page for a `worker: false` run. A page whose programs run in
workers gets none of the globals `wasm_exec.js` sets (`Go`, and `fs`,
`process` and `path` when missing). The worker is a file the host serves,
not a `blob:` URL, so a policy of `worker-src 'self'` allows it.

**Static files.** The static files are those of a `web/` folder: the one
at the root of the program's project, beside its `nomi.toml`, or for a
file outside a project, the one beside the file. `--static <dir>` names
another folder in its place. It must exist, while a missing `web/` folder
only means there are no static files.

- Every file under the folder is copied to the same path in the output,
  subfolders included (`web/img/logo.png` becomes `img/logo.png`), except
  files and folders whose names start with a dot.
- A static file wins over a generated one of the same name, so
  `web/index.html` replaces the generated page. Such a page loads
  `nomi.js` and calls `run` itself.
- A static `app.wasm` or `nomi.js` is refused, naming the file: `` nomi
  build --web: web/app.wasm: the build writes app.wasm, so a static file
  cannot have that name ``. So is a static file in `locales/` ending in
  `.nomil`, which the build writes, and an output folder inside the
  static folder.
- A rebuild replaces only the generated files and the static files it
  copies. Anything else in the output folder stays, such as a host's
  `_headers`, and so does a file copied by an earlier build whose source
  has been deleted from `web/`.
- A rebuild removes each locale file an earlier build wrote that it does
  not write. It also removes a `wasm_exec.js`, `nomi-web.js` or
  `nomi-worker.js` whose contents are exactly what an older `nomi build
  --web` wrote there, and leaves a file of that name with any other
  contents. A static file may have one of those names, and is copied like
  any other.

`--static` without `--web` is a usage error, and so is `--web` with a
`--target` other than `js/wasm`. A program that imports `std::compiler`
builds, and its `app.wasm` is larger because its `nomi-vm` links the
compiler; `nomi build` says how to serve a module over 20 MB.

#### Running it from a page

A page runs the program with `run`:

```js
import { run } from "./nomi.js";

const { exitCode, fatal } = await run("./app.wasm", {
  args: ["--verbose"],     // startup.args; default []
  env: { NAME: "x" },      // startup.env; default {}
  stdout: (text) => {},    // default: console.log, one call per line
  stderr: (text) => {},    // default: console.error, one call per line
  // or an async () => string | null; default: end of input
  stdin: "all of it\n",
  timeoutMs: 10_000,       // default: none
  signal: controller.signal,
  // where Locale.load fetches <tag>.nomil; default beside app.wasm
  locales: "./locales/",
  // the program's files, string or Uint8Array; default none
  files: { "data/prices.csv": csvText },
});
// files: every file in the program's file system when it ended, by
// path, as Uint8Array
```

- `run` fetches and compiles the module once per URL, and every later run
  of it reuses the compiled module.
- Each run gets a fresh instance in its own worker, so a page stays
  responsive while a program loops, and `timeoutMs` and `signal` can stop
  it. The run then resolves with exit code 124 (timeout) or 130 (abort)
  and a `fatal` text. `worker: false` runs on the page's own thread, one
  run at a time. A timeout or abort then resolves the run and drops its
  output, but cannot stop the program.
- Output reaches the callbacks as written, so a prompt written with
  `io.write` and no newline appears before the program waits for input.
- Standard input is a string, served and then ended; an async function,
  asked for one line at a time, with `null` ending the input; or absent,
  so `io.read_line` returns `Ok(None)` at once.
- The environment holds what `env` gives plus `NOMI_COLOR=never`, unless
  `env` sets it, so diagnostics carry no color codes. Nothing comes from
  the page's URL or cookies. Arguments and environment may be any size.
- The file system is in memory ([std::fs](/reference/fs/)). It starts with
  the files `files` gives, by path from its working directory `/work`.
  The run resolves with `files`, every file in it when the program ended,
  by the same paths (absolute for a file outside `/work`). A run stopped
  by `timeoutMs` or `signal` has no `files`.

The exit code is `nomi run`'s: 0, an `Exit`'s code (spec §15 *Entry
callbacks*), or 1 for a `main` returning any other `Err`, a trap or a
failed assertion. A deadlock among the program's tasks is the program's
fault, exit code 1, with its report (spec §16 *Deadlock*). When the
runtime itself stops (an allocation past the 1 GiB cap, or every
goroutine asleep in a wait that report does not cover), the run resolves
with exit code 2 and the runtime's own line, such as `fatal error: out of
memory`, as `fatal`.

The browser build's limits are those of `--target js/wasm`: the file
system is in memory, a call nests at most 1,000 deep, and no signal
arrives. The clock, `std::random`, tasks, channels and `sleep` work.
Tasks share the worker's one thread, so a task that never yields starves
the others.

#### Working on it: `nomi run --web`

`nomi run --web [--port N] [--open] [--static <dir>] <file>` serves the
program and rebuilds it as you edit:

- It builds the generated files into a temporary directory and serves
  them, with the static files served from where they are, by the same
  rules, precedence and refusals as `nomi build --web`.
- It serves on `http://localhost:<port>/`, on port 8000 or the next free
  one up to 8099 unless `--port` names one (`--port 0` takes any free
  port). It prints the URL, and `--open` also opens it in the default
  browser.
- It serves `app.wasm` as `application/wasm` and the locale files as
  `application/json`, and marks every response `Cache-Control: no-cache`.
- It watches the entry, every file the program loads and the project's
  `nomi.toml`, checking them every 250 ms, and rebuilds once a burst of
  changes has settled. The page reloads itself after a successful
  rebuild. It watches the static folder too, and a change there reloads
  the page without a rebuild.
- A failed build is printed on the terminal and shown over the page,
  which keeps running the last build that succeeded until the error is
  fixed. When the first build fails, the page shows the error alone. A
  static file given a generated name while the server runs is reported
  the same way and not served.
- Ctrl-C stops the server and removes the temporary directory.

Every `.html` page it serves, the generated one or a static one, gets one
more script, `/__nomi/dev.js`, added before its `</head>` (or at its end
when it has none). The script listens to the server-sent event stream
`/__nomi/events`. Each event is `{"build": n, "static": m, "error":
"..."}`, where `n` counts the successful builds and `m` the changes to
the static files, and a page reloads when either differs from the one it
was served at. `nomi build --web` writes none of this.

The browser program takes no arguments, so a word after the file is a
usage error. `--port`, `--open` and `--static` without `--web` are usage
errors too, and so is `--watch` with `--web`, since `--web` already
rebuilds on every change.

### Frontend builds

A JavaScript frontend's static build is embedded and served with
`http.file_server_embedded` ([Frontends](/frontends/#a-javascript-frontend)).
Each bundler needs three settings to match:

- the folder it writes, which the `embed` names and `Files.sub` makes the
  served root;
- a dev proxy that forwards `/api` to the Nomi server, so the page calls
  the API on its own origin;
- the paths of the files whose names carry a hash of their contents,
  which `immutable:` lists.

| Bundler | Output folder | Dev proxy | `immutable:` |
|---|---|---|---|
| Vite | `dist/` | `server.proxy` in `vite.config.ts` | `["assets/**"]` |
| webpack | `dist/` | `devServer.proxy` | `["assets"]`, with output named `assets/[name].[contenthash].js` |
| Angular | `dist/<project>/browser/` | `proxy.conf.json` | `["*-*.js", "*-*.css"]`, the hashed files at its root |
| Create React App | `build/` | `"proxy"` in `package.json` | `["static/**"]` |
| SvelteKit, static adapter | `build/` | `server.proxy`, as Vite | `["_app/immutable/**"]` |
| Next, `output: 'export'` in `next.config.js` | `out/` | none | `["_next/static/**"]` |

`http.file_server_embedded` sends a `.br` or `.gz` copy that sits beside
a file to a browser that accepts it. In Vite, a compression plugin (`npm
install -D vite-plugin-compression2`) writes those copies. A React app's
`web/vite.config.ts`, with the proxy to a Nomi server on port 8080:

```ts
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { compression } from "vite-plugin-compression2";

export default defineConfig({
  plugins: [react(), compression()],
  server: {
    proxy: { "/api": "http://localhost:8080" },
  },
});
```

### Calling exported functions

A program with exported functions (spec §7 *Exported Functions*) is
called by a host, a web page or a WASI runner, and needs no `fn main`.
`nomi check` and `nomi test` treat it as any program. Exported functions
are compiled whether or not `main` reaches them, so `nomi check` reports
an exported body the VM cannot run as it reports one `main` reaches.

`nomi build --web` and `nomi build --target wasip1/wasm` build it. `nomi
run`, and a plain `nomi build`, of such a program with no `main` is an
error:

```console
$ nomi run game.nomi
nomi run: game.nomi declares no `fn main`, so there is no program to run; its exported functions are called by a host, so build it for a page with `nomi build --web`, or as a WASI reactor with `nomi build --target wasip1/wasm`
```

#### From a page

`nomi build --web` records each exported function in the program it
builds, and `nomi.js` beside it loads the program once and calls the
functions any number of times:

```js
import { load } from "./nomi.js";

const nomi = await load("./app.wasm");
let game = await nomi.call("new_game", "pipeline");
game = await nomi.call("guess", game, "e");
```

- `load(url, options)` starts the program in its own worker and runs its
  `main` first when it has one, so `main` can print or force `once`
  values. Its output goes to `options.stdout` and `options.stderr`, as
  `run`'s does. It resolves when the functions can be called, and rejects
  with `main`'s failure when `main` fails.
- `call(name, ...args)` encodes the arguments as JSON, runs the function,
  and resolves with its decoded result. Calls run one at a time, in the
  order they are made, on the one program, so a `once` value an earlier
  call forced is not computed again.
- A call that traps, or whose argument its parameter's `FromJson`
  refuses, rejects with an `Error` whose message is the Nomi diagnostic
  (`` argument `game` of `guess(game: Game, letter: String): Game`:
  guesses: expected List<String>, got missing ``), and the next call runs
  normally. So does a call to a name the program does not export, whose
  error lists the exported names.
- `exports()` resolves with each exported function's name, parameters,
  result type and signature, and `close()` stops the worker.

`nomi.d.ts` declares `nomi.js` with a typed `call` overload for each
exported function, and a declaration for each type the functions name. A
type maps as [`nomi types`](#typescript-types-nomi-types) maps it, except
an `Int`, which is `number | bigint`, since `nomi.js` hands JavaScript an
Int past `Number.MAX_SAFE_INTEGER` as a BigInt.

#### From a WASI host

`nomi build --target wasip1/wasm` writes one of two module shapes, chosen
by the program. Either carries its program in its own linear memory, so
it needs no file access, no environment and no particular argv: a
browser's WASI shim with no file system, or any runner that only calls
its exports, runs it.

- **No `export fn`: a command module.** It exports `_start`, which runs
  `main` with WASI standard input, output and arguments, then exits.
- **At least one `export fn`: a reactor.** It exports `_initialize`,
  which the runner calls once (the WASI reactor convention), its
  `memory`, and a call interface over that memory. `nomi build` writes
  `nomi-wasi.js` and `nomi-wasi.d.ts` beside it ([`nomi-wasi.js`](#nomi-wasijs)).

A reactor's exports are the same for every program: a program's own
function names travel as data, in `nomi_call`'s name, rather than as
exports of their own.

| Export | Signature | Does |
|---|---|---|
| `nomi_alloc` | `(len: i32) -> i32` | Reserves `len` bytes and returns a pointer the runner writes into. |
| `nomi_call` | `(name_ptr, name_len, args_ptr, args_len: i32) -> i64` | Calls the exported function named by the UTF-8 name with the JSON array of arguments. Returns the result's pointer in the high 32 bits and its length in the low 32 bits. |
| `nomi_call_with` | `(name_ptr, name_len, args_ptr, args_len, opts_ptr, opts_len: i32) -> i64` | `nomi_call` with options, a JSON object ([Options](#options-effects-and-time-limits)). |
| `nomi_free` | `(ptr, len: i32)` | Releases a buffer from `nomi_alloc` or a result another export returned. |
| `nomi_main` | `() -> i32` | Runs `main` over WASI standard input, output and error, and returns the exit status `nomi run` would exit with. |
| `nomi_load` | `(ptr, len: i32) -> i64` | Boots the compiled program (`.nomic`) at `ptr` in a reactor that has none, or with `len` 0 the program built into the module. Returns its result as `nomi_call` does. |
| `nomi_load_with` | `(ptr, len, opts_ptr, opts_len: i32) -> i64` | `nomi_load` with options ([Options](#options-effects-and-time-limits)). |

Besides WASI's, the reactor imports one function, which the runner must
supply whatever the program declares: `nomi.host_call(key_ptr, key_len,
args_ptr, args_len: i32) -> i64`, through which the runner answers the
program's `host fn`s ([Host functions](#host-functions-the-runner-answers)).
A runner with none to answer passes `{ nomi: { host_call: () => 0n } }`
beside the WASI imports.

**Results.** A result is UTF-8 JSON: `{"ok": value}` on success, with
`null` for a `Unit` result, and `{"error": "diagnostic"}` on a trap, a
`FromJson` failure, or an argument list that is not a JSON array of the
right length. A name the program does not export is an error result
naming the exported functions. The module stays usable after an error.
`nomi_call` copies the name and the arguments before it runs anything, so
the runner may free them as soon as it returns. A result stays where it
is until `nomi_free` releases it.

A runner in JavaScript, after instantiating the module with its WASI
imports and `nomi.host_call`:

```js
wasi.initialize(instance);
const x = instance.exports;
const put = (text) => {
  const bytes = new TextEncoder().encode(text);
  const ptr = x.nomi_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
};
const [name, nameLen] = put("guess");
const [args, argsLen] = put(JSON.stringify([game, "e"]));
const result = x.nomi_call(name, nameLen, args, argsLen);
const packed = BigInt.asUintN(64, result);
x.nomi_free(name, nameLen);
x.nomi_free(args, argsLen);
const ptr = Number(packed >> 32n), len = Number(packed & 0xffffffffn);
const bytes = new Uint8Array(x.memory.buffer, ptr, len);
const answer = JSON.parse(new TextDecoder().decode(bytes));
x.nomi_free(ptr, len);
```

**Boot.** The program boots on the first `nomi_call` or `nomi_main`, and
every later call runs on that booted program, so a `once` value an
earlier call forced is not computed again. A boot that fails makes every
`nomi_call` return its error. `main` runs only when the runner calls
`nomi_main`, which it may do before, between or after calls. In a program
with no `fn main`, `nomi_main` writes `` this program has no `fn main`;
it is called through its exported functions `` to standard error and
returns 1. Calls run one at a time: the module has one thread, and tasks
a call starts make progress only while some export is running.

#### Loading a program into a reactor

A runner that runs many scripts can ship the reactor once and each script
as a small `.nomic` file ([Compiled programs and
`nomi-vm`](#compiled-programs-and-nomi-vm)). `nomi build-vm --reactor`
writes the reactor with no program of its own. The runner:

1. compiles the reactor once;
2. instantiates it for each script and calls `_initialize`;
3. writes the whole `.nomic` file, header included, into a buffer from
   `nomi_alloc`;
4. calls `nomi_load` with it.

`nomi_load` copies the bytes before it returns, boots the program, and
returns like `nomi_call`:

- `{"ok": ["add(a: Int, b: Int) -> Int", ...]}` on success: the
  program's exported functions as `export fn` declares them, without
  `export fn`, in declaration order. A program with only a `main` returns
  `{"ok": []}`.
- `{"error": "..."}` when the bytes are not a `.nomic` file (`` the loaded
  program: not a compiled Nomi program (.nomic) ``), are cut short or
  carry bytes after the program, are in a program format this reactor
  does not read (the text `nomi-vm` gives, [above](#compiled-programs-and-nomi-vm)),
  import `std::compiler` in a reactor that does not link its hosts, hold
  neither a `fn main` nor an `export fn`, or when the program's `boot`
  fails.

After a successful load, `nomi_call` and `nomi_main` work on the loaded
program exactly as on an embedded one. A failed load leaves the reactor
with no program, so the runner may load again. A reactor with no program
returns `nomi_call` with `` {"error": "this reactor has no program yet:
write a compiled program (.nomic) into memory from nomi_alloc and pass it
to nomi_load first"} ``, and `nomi_main` writes that text to standard
error and returns 1.

**One program per instance.** A second `nomi_load` after a successful one
is an error result, `` this reactor already loaded a program, and a
reactor runs one program for its life. To run another, instantiate the
module again ``, and the loaded program keeps running. A booted program
leaves state in the instance (its `once` values, the tasks it started,
the memory it grew), and nothing can return an instance to the state
`_initialize` left it in. Instantiating the compiled module again gives a
clean one cheaply, since the engine compiles a module once however many
instances it makes. A reactor `nomi build` embedded a program in refuses
`nomi_load` the same way: `` this reactor carries the program `nomi
build` embedded in it, so it loads no other. Load programs into a reactor
`nomi build-vm --reactor` writes, which carries none ``.

**Loading nothing.** `nomi_load` with a length of 0 loads nothing (`ptr`
is not read). In a reactor `nomi build` embedded a program in, it boots
that program, as the first `nomi_call` would, and returns as a load does:
the exported functions' signatures, or the boot's error. A runner calls
it to learn what it can call before it calls anything, and calling it
again returns the same. In a reactor with no program it is the error
result `` this reactor has no program built in: pass it a compiled
program (.nomic) ``, and the reactor stays ready for a load.

#### Options: effects and time limits

A runner that loads scripts it did not write passes options to
`nomi_load_with` and `nomi_call_with` as a JSON object in a buffer from
`nomi_alloc`, such as `{"std": ["std::io"], "timeout_ms": 500}`. An empty
buffer, or `{}`, is no options, so `nomi_load_with` with none is
`nomi_load`. A key the export does not take is an error result naming
it: `` nomi_load_with has no option "allow"; its options are "std",
"host", "host_calls" and "timeout_ms" ``.

| Option | Export | What it holds |
|---|---|---|
| `"std"` | `nomi_load_with` | The effects the program may have, named as an [effects list](#effects-lists)'s `effects` names them (`std::io`, `std::fs`, `std::startup`). An empty array allows no effects. Without the key, the program's std calls are not held. |
| `"host"` | `nomi_load_with` | The keys of the host functions linked into the runner that the program may call, each as its table registers it, without `host:` (`["lookup"]`). |
| `"host_calls"` | `nomi_load_with` | The keys of the program's own `host fn`s that the runner answers through `nomi.host_call` ([Host functions](#host-functions-the-runner-answers)). |
| `"timeout_ms"` | both | A whole number of milliseconds above 0: how long the boot and each call may run. |

**`"std"` and `"host"`.** The load refuses, before the program runs
anything, a program that has an effect the names do not allow from
`main`, the boot or any exported function. The error result names each
call at the file and line the program was built from, and says how it is
reached:

```console
greeter.nomi:4: this program has the effect std::io, and the host allows no effects
greeter.nomi:4: help: reached from `hello`
greeter.nomi:4: help: add "std::io" to the names the host passes to nomi_load_with's "std", or remove the call
```

- A name listed twice, a name of another form and a `host:` name in
  `"std"` are errors: a host function's key goes in `"host"`. So is a name
  that is no std module, in the words `nomi.toml`'s lists use: ``
  nomi_load_with's "std" names std::fss, which is not a std module (did
  you mean "std::fs"?) ``.
- A refusal names a host function's call as `host:lookup`. With `"std"`
  given and `"host"` not, no host function is allowed. `"host"` alone
  holds only host functions. A key that neither a linked table nor
  `"host_calls"` answers is an error.
- Listing a key in `"host_calls"` does not allow it: with `"std"` or
  `"host"` given, `"host"` must name it too.
- A refused load leaves no program, so the runner may load again.

**`"timeout_ms"`.** On `nomi_load_with` it bounds the boot, and it is the
bound of every later `nomi_call`, `nomi_call_with` and `nomi_main`. On
`nomi_call_with` it bounds that call in place of the load's. A call past
its bound stops: a computing program stops at its next call, loop
iteration or iteration element, a waiting one wakes, and the tasks the
call started stop with it.

- A stopped call returns `` {"error": "the call to `forever` was stopped
  after 500 ms, its timeout_ms"} ``, and `nomi_main` writes `` main was
  stopped after 500 ms, its timeout_ms `` to standard error and returns 1.
  A stopped load is `` the load was stopped after 500 ms, its timeout_ms
  `` and leaves no program.
- After a stopped call the program stays loaded and takes more calls. The
  stop unwinds only that call: what the boot built is untouched, a `once`
  value the call was computing is computed again by the next call that
  reads it, and a `once` value an earlier call computed is kept.
- The module reads the clock as the program runs, so a loop that never
  waits is stopped too, though the module has one thread.

Options for a program built into the module apply only when the call
that boots it is an empty `nomi_load_with`. After an earlier call has
booted it, they are an error result.

#### Host functions the runner answers

A program's own `host fn`s are answered by the runner that loads the
reactor, through the import `nomi.host_call(key_ptr, key_len, args_ptr,
args_len: i32) -> i64`, for the keys `nomi_load_with`'s `"host_calls"`
lists. A key is the one spec §19 *`host` declarations and embedders*
gives each `host fn`: `greet` in the entry file, `helpers/util.greet` for
`helpers/util.nomi`, and a dependency's file under the dependency's name.

- The reactor passes the UTF-8 key and the arguments as a JSON array,
  each encoded by its type's `ToJson`, as an exported function's result
  is.
- The runner writes its answer into a buffer it reserves with
  `nomi_alloc` from inside the import, and returns where it is as
  `nomi_call` does. The reactor reads the answer and releases the buffer.
- The answer is `{"ok": value}`, decoded by the result type's `FromJson`
  (`null` for a `Unit` result), or `{"error": "message"}`, which fails the
  Nomi call as a trap with that message, at the call's line (`line 36:
  the host refused boom`). That call returns its error result, and the
  program takes more calls. An answer that is neither, or a value the
  result type does not accept, fails the call the same way, saying so.
- A `host fn` that returns a `Result` takes it inside the envelope, as
  `ToJson` writes one: `{"ok": {"Ok": value}}` or `{"ok": {"Err":
  error}}`. The program handles that `Err` as a value, while `{"error":
  "message"}` traps.
- Each crossing is the effect `host:<key>`, held by `"host"` as a linked
  table's function is.

A runner in JavaScript answers them from a table of functions:

```js
const hosts = { greet: (name) => `hello, ${name}` };
let x; // the instance's exports, once it is instantiated
const read = (ptr, len) => new TextDecoder().decode(new Uint8Array(x.memory.buffer, ptr >>> 0, len));
const nomi = {
  host_call(keyPtr, keyLen, argsPtr, argsLen) {
    let answer;
    try {
      const args = JSON.parse(read(argsPtr, argsLen));
      answer = { ok: hosts[read(keyPtr, keyLen)](...args) ?? null };
    } catch (e) {
      answer = { error: e.message };
    }
    const bytes = new TextEncoder().encode(JSON.stringify(answer));
    const ptr = x.nomi_alloc(bytes.length) >>> 0;
    new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
    return BigInt(ptr) << 32n | BigInt(bytes.length);
  },
};
const instance = await WebAssembly.instantiate(module, { ...wasi.getImportObject(), nomi });
x = instance.exports;
```

It then loads the program with `{"host_calls": ["greet"]}` as
`nomi_load_with`'s options. The load fails, before anything runs:

- for a `host fn` that no linked table answers and `"host_calls"` does
  not list, naming its key: `` no host table of this runner answers
  greet, a `host fn` the program declares; list its key in
  nomi_load_with's "host_calls" ``;
- for a listed one whose signature has no JSON form: a parameter whose
  type has no `ToJson`, such as a function value (a host here cannot call
  back into Nomi), an opaque `host type` or a stream, or a result whose
  type has no `FromJson`. For example, `` nomi_load_with's "host_calls"
  lists "apply", and parameter `f` of host function `apply` cannot cross
  as JSON: `(Int) -> Int` does not implement `ToJson` ``. Only a Go
  program that embeds Nomi can answer such a function.

The reactor has one thread, so the runner's function runs synchronously
inside the Nomi call, and nothing can stop it partway: a `"timeout_ms"`
bounds the Nomi code around it, not the host function. A key the program
declares no `host fn` for is not an error, so one runner can list every
function it has for every script it loads.

`nomi build --no-vm` and `nomi build --target wasip1/wasm` of a program
with an `export fn` build a program whose `host fn`s no host table
answers, for its runner to answer. `nomi check`, `nomi run` and `nomi
test` refuse such a program, since they have no host to answer them.

#### `nomi-wasi.js`

`nomi build-vm --reactor` writes `nomi-wasi.js` beside the reactor, with
its TypeScript declarations in `nomi-wasi.d.ts`, and `nomi build --target
wasip1/wasm` writes both beside a reactor it embeds a program in. It is
the JavaScript host for the reactor: an ES module that runs in browsers
and in Node with no WASI library. It implements the WASI preview1 imports
the reactor needs (no preopened directories; an import it does not know
returns `ENOSYS`) and `nomi.host_call`. It offers:

- `loadRuntime(reactor)`, which compiles the module once;
- `runtime.load(nomic)`, which instantiates it, calls `nomi_load`, and
  resolves to a program whose `exports` are the load's signatures and
  whose `call(name, ...args)` JSON-encodes the arguments, calls
  `nomi_call`, and resolves with `ok` or rejects with an `Error` carrying
  `error`;
- `runtime.run(nomic, {stdin:, args:, env:})`, which loads into a fresh
  instance, calls `nomi_main`, and resolves with its exit status and
  output.

Both `load` and `run` take `std`, `host` and `timeoutMs`, which they pass
to `nomi_load_with` as `"std"`, `"host"` and `"timeout_ms"`:
`runtime.load(nomic, {std: [], timeoutMs: 500})`. They also take `hosts`,
an object from each `host fn`'s key to a function that takes its
arguments and returns its result as JSON values. They pass its keys as
`"host_calls"`, and their `nomi.host_call` calls the function, a thrown
Error failing the Nomi call with its message: `runtime.load(nomic,
{hosts: {greet: (name) => "hi, " + name}})`.

Without `nomic`, `load()` and `run()` call `nomi_load` with length 0, so
they use the program built into the module, and reject with that error
result on a reactor that has none. A `.nomic` handed to a reactor with a
program built in rejects with the refusal above. A WASI call is
synchronous, so a sleeping task blocks the calling thread for its
duration, with `Atomics.wait` where the thread may block and by spinning
elsewhere.

### A program's locale data

A program carries the CLDR data of the locales its `nomi.toml` lists
under `[i18n].locales` ([`[i18n]`](#i18n)), and nothing else. A program
with no `[i18n]` table, a script outside any project among them, carries
every locale CLDR has data for.

- A locale the program does not list formats as its nearest listed
  parent or else as the source locale, so it is not an error at run time.
  A `Locale"…"` literal of one is a compile error.
  [`Locale.available`](/reference/locale/#localeavailable) has the lookup
  rules.
- The grammatical genders and cases of each carried locale's nouns, which
  a `noun`'s catalog entries may give (spec §18 *Nouns and agreement*),
  are carried too.
- `nomi run`, `nomi test`, the REPL and a built program read the same
  data, so a program prints the same text under each.
- A built program carries the data in its image, cut to the parts it
  reaches. One that formats numbers and never lists items carries no list
  patterns, and one that reads no locale data carries none.
- The collation data ([std::collation](/reference/collation/)) is the
  root order, which a program that compares with a `Collator` carries
  once, and each carried locale's tailoring. The Chinese and Korean
  tailorings are carried only by a program that lists a locale whose
  collation chain reaches them. One that lists no locales sorts Chinese
  and Korean in the root order.

`std::calendar` carries the IANA time zone database (about 450 KB), so
zone lookups (`America/New_York`, `Asia/Tokyo`, …) work on every host
without the system's tzdata.

#### Locales in the browser

A site may offer many locales while each reader reads one, so `nomi build
--web` does not put them all in `app.wasm`:

- It compiles in the locales `[i18n].web_embedded` names (the source
  locale unless it says otherwise), with CLDR's root, every listed
  locale's plural rules and grammatical features, and every phrase's
  source text.
- It writes each other listed locale to `locales/<tag>.nomil` beside
  `app.wasm`: that locale's numbers and lists and its phrases' and nouns'
  translations, with those of each ancestor on its fallback chain that is
  not embedded either, so one file serves the locale (`pt-PT`'s holds
  `pt`'s too).
- Every listed locale is checked when the program is built, embedded or not.
- A program that lists no locales, a program with no phrases that formats
  nothing, and every other kind of build carry every locale in the
  program.

A program shows a page in such a locale only after
[`Locale.load`](/reference/locale/#localeload) has fetched its file,
which the calling task waits for. A file another build wrote, such as one
a browser cached from the last deploy, is refused: the image and its
files share a build id. Anywhere but a browser build, `Locale.load`
returns at once.

## Environment variables

These environment variables change how `nomi` and the programs it builds
behave.

**Output and diagnostics.**

| Variable | What it does |
|---|---|
| `NOMI_COLOR` | `always` (or `1`, `true`, `yes`, `force`) colors diagnostics and test reports even into a pipe. `never` (or `0`, `false`, `no`) never colors them. When it is unset, `NO_COLOR` or `TERM=dumb` turns color off, `CLICOLOR_FORCE` turns it on, and otherwise color goes only to a terminal. A program's `terminal.supports_color` follows the same rule. |
| `NOMI_DIAGNOSTICS` | `short` prints each diagnostic as one `path:line:col: message` line, for every command. |
| `NOMI_ALL_CALLS` | Any value prints every call the effects lists refuse, not the first of each name, as `--all-calls` does ([When it is checked](#when-it-is-checked)). |
| `NOMI_DEBUG_LOWERING` | Any value but `0` adds the compiler's own reason to each "not supported yet" error, which helps a bug report ([When code cannot run yet](#when-code-cannot-run-yet)). |
| `NOMI_DEBUG_ARTIFACT_CACHE` | `1` says on standard error whether each command read a kept program and why not, whether it kept one, and why each test ran ([The artifact cache](#the-artifact-cache)). |

**Running programs.**

| Variable | What it does |
|---|---|
| `NOMI_ENV` | `nomi test` sets it to `test` unless it is set ([The test environment](#the-test-environment)). Programs read it from `startup.env`. |
| `NOMI_PROFILE` | `1` profiles a run as `nomi run --profile` does and prints the table on standard error when it ends. A file name also writes the profile there in pprof's format, as `--profile=<file>` does ([`--profile`](#where-the-time-goes---profile)). It works for `nomi run` and for an executable `nomi build` wrote. |
| `NOMI_HASH_SEED` | Fixes the seed a run keys its hashes by, which it otherwise draws at random when it starts. Any text: the same text gives every run the same `Hashable.hash` of a String, a collection or a struct. `nomi` and a built program both read it. Use it to reproduce a run that printed a hash. A program that keeps a seed fixed lets whoever knows it choose keys that collide. |
| `LISTEN_PID`, `LISTEN_FDS`, `LISTEN_FDNAMES` | systemd's socket activation, which other service managers and restarting parents use too. When `LISTEN_PID` is the process's id, `net.inherited_listeners` and `udp.inherited_sockets` take the `LISTEN_FDS` sockets passed from descriptor 3 on, named by `LISTEN_FDNAMES`, in a program `nomi run` runs or one `nomi build` wrote. Not on Windows. |
| `NOMI_TOOL_PACKAGE` | `nomi tool <package> <name>` sets it to `<package>`, the name the project gives the tool's package. The tool reads its table in `nomi.toml` by that name, and code it generates imports the package by it ([Tools](#tools-nomi-tool)). |
| `NOMI_MAIN_PACKAGE` | `nomi tool` sets it to the project's directory, so the tool, and any process it starts, builds with the project's dependencies, not those its own package's `nomi.toml` names. |

**Caches.** `nomi cache` prints where each cache is ([Clearing the
caches](#clearing-the-caches-nomi-cache)).

| Variable | What it does |
|---|---|
| `NOMI_ARTIFACT_CACHE` | The directory of the artifact cache, in place of `<user cache>/nomi/artifacts`: kept programs, compiled WebAssembly modules (which a built program reads and writes too), and for a `nomi` built from source the standard library's artifacts, which a release embeds ([The artifact cache](#the-artifact-cache)). `off` keeps nothing. |
| `NOMI_PACKAGE_CACHE` | The directory of the package cache, in place of `<user cache>/nomi/packages`: each repository fetched for a project's dependencies, extracted at its tag, read-only ([Dependencies](#dependencies)). |
| `NOMI_RUNNER_CACHE_ROOT` | The directory that holds the `nomi-vm` runners `nomi build` builds, unpacks or downloads, in place of `<user cache>/nomi/builds`. |
| `NOMI_RUNNER_CACHE_MAX_ENTRIES` | How many runner directories that cache keeps before it removes the oldest, 256 unless set. Zero or less keeps every one. |
| `NOMI_STD_CACHE_ROOT` | The directory, in place of `~/.cache/nomi`, under whose `std` the language server writes the standard library's source for go-to-definition ([The language server](#the-language-server)). |

**Building runners from source.** These apply to a `nomi` built from
source, which builds `nomi-vm` itself ([Where `nomi-vm` comes
from](#where-nomi-vm-comes-from)).

| Variable | What it does |
|---|---|
| `NOMI_GO` | The `go` command, or a Go root, to build `nomi-vm` with, ahead of the `go` on `PATH` ([Installing Nomi](install.md)). |
| `NOMI_COMPILER_SOURCE` | A checkout of the compiler to build `nomi-vm` from, in place of the checkout or the version `nomi` was built from ([Installing Nomi](install.md)). |

## Editors and debugger

Editors work with Nomi through three servers in `nomi`: the language
server `nomi lsp`, which reports what `nomi check` reports
([Checking](#checking-nomi-check)) and formats on save with `nomi fmt`
([Formatting](#formatting)); the debugger `nomi dap`; and `nomi mcp`, the
compiler as tools for a coding agent. `nomi editor install <editor>` sets
up an editor. Each editor's README has the rest:
[VS Code](../editors/vscode/README.md),
[Neovim](../editors/nvim/README.md) and
[Helix](../editors/helix/README.md). The Zed extension is
[`editors/zed`](../editors/zed/extension.toml).

### Setting up an editor: `nomi editor`

`nomi` carries each editor's Nomi support and writes it where the editor
reads it, so the editor's files match the compiler's version and need no
clone of the repository:

```console
$ nomi editor install helix
$ nomi editor install nvim
$ nomi editor install vscode
$ nomi editor install zed
```

| Editor | What `install` does |
|---|---|
| `helix` | Writes the queries and the grammar's C into Helix's configuration directory (`~/.config/helix`, `$XDG_CONFIG_HOME/helix`, or `%AppData%\helix` on Windows), and Nomi's entries into its `languages.toml` between `# BEGIN NOMI HELIX SUPPORT` and `# END NOMI HELIX SUPPORT`, with the grammar's source pointing at that copy. Then it builds only Nomi's grammar with `hx --grammar build` and runs `hx --health nomi`. |
| `nvim` | Writes the plugin into `site/pack/nomi/start/nomi` in Neovim's data directory (`~/.local/share/nvim`, `$XDG_DATA_HOME/nvim`, or `%LocalAppData%\nvim-data` on Windows), and compiles the parser into it with `$CC`, else `cc`. |
| `vscode` | Installs the extension with `code --install-extension`. |
| `zed` | Writes the extension into `extensions/installed/nomi` in Zed's data directory (`~/Library/Application Support/Zed` on macOS, `~/.local/share/zed` or `$XDG_DATA_HOME/zed` on Linux, `%LocalAppData%\Zed` on Windows). Restart Zed to load it. |

- `nomi editor` with no words lists each editor, whether its support is
  installed and from which version, and where it goes.
- `nomi editor uninstall <editor>` removes what `install` wrote, and in
  Helix's `languages.toml` only the marked block.
- `--dry-run` on either prints every path it would write or remove and
  every command it would run, and changes nothing.
- When a step cannot run, because `hx`, a C compiler or `code` is
  missing, the rest is installed. The command says what is missing and
  the command to run again, and exits 1.
- Each install writes `nomi-version` into the directory it owns. Run it
  again after updating `nomi`.

The `nomi` in a release archive carries the VS Code extension and the Zed
extension's compiled WebAssembly. A `nomi` built from source carries
neither, since they are built with Node and with Rust. From a clone, `make
install-vscode` and `make install-zed` build them and install them the
same way.

The Zed install writes the layout Zed unpacks a registry extension into.
That layout is Zed's own, not a documented interface, and it is not known
whether Zed's extension update check removes an extension its registry
does not list. An `extensions/installed/nomi` that `nomi` did not write,
such as a dev extension's link or a registry install, is left alone
unless `install` is given `--force`.

**Settings an extension cannot make.** Neovim and Helix wrap comments at
`nomi fmt`'s 100 columns (`textwidth` and `text-width`). A Zed extension
cannot set a line length or indent guides, so these go in Zed's
`settings.json`:

- `"languages": { "Nomi": { "preferred_line_length": 100 } }` for
  "editor: rewrap";
- `"languages": { "Nomi": { "indent_guides": { "enabled": false } } }` to
  turn indent guides off;
- `"languages": { "TOML": { "language_servers": ["!nomi", "..."] } }` to
  stop Zed sending every TOML buffer to `nomi lsp`. Zed attaches a
  language server by language, not by path, and `nomi lsp` answers only a
  `nomi.toml` and a package's phrase catalogs.

### The language server

`nomi lsp` serves the Language Server Protocol on standard input and
output until the editor sends `exit` or closes its input. Every editor
starts it from the `nomi` on `PATH`, so it needs nothing else from the
install. It takes no argument but `--stdio`, the transport it always
uses, which VS Code's client adds. It logs to standard error.

It gives diagnostics, hover, go-to-definition, completion, rename and
code actions. Its diagnostics are `nomi check`'s, including code the
program reaches that type-checks but cannot be compiled to run yet. It
also reports each `todo` and `dbg` as a warning, and each string that
writes `$name` where a `name` is in scope, with a quick fix that writes
`${name}`.

**Go-to-definition into std** opens the module's file in its source
tree. Where there is none, as in an installed `nomi`, it opens a read-only
copy of this `nomi`'s standard library, written under
`~/.cache/nomi/std/<version>/` on every platform (`NOMI_STD_CACHE_ROOT`
replaces `~/.cache/nomi`). `nomi test`, `nomi check` and `nomi run` treat
a file of that copy as the module it copies, as they do the module's file
in the source tree. A file of another version's copy, or one changed
since it was written, is no module of this `nomi`'s, and each command
refuses it with one error that says so.

#### `nomi.toml` in the editor

Each editor sends a package's `nomi.toml` to the server, and keeps its
own TOML highlighting for it. The server checks the program against the
text as you type, saved or not.

- **Errors.** It reports in the file the errors `nomi check` reports
  there, each at its line: an unknown table or key, a list name of the
  wrong form or listed twice, a std name that is no std module with the
  nearest one, a key under `[effects.self.modules]` that is no module of
  the project with the nearest one, and `entries_required` naming a module
  with no entry or a `[dependencies]` entry with no `effects` key. The
  errors that need the program, such as an entry with no `effects` key,
  come from the programs of the Nomi files you have open.
- **Completion.** Inside every list of std names (`effects` and
  `effects_in_tests` in either table and on a `[dependencies]` entry, and
  an entry under `[effects.self.modules]`), it offers the std modules. As
  a key under `[effects.self.modules]` it offers each module of the
  project with its whole entry, the effects its own file has, as the fix
  for a missing entry writes it: `"pricing" = ["std::fs"]`. In a
  `[dependencies]` entry with no `effects` key, it offers the key with the
  effects the code the entry covers has: `effects = ["std::fs"]`. It
  offers the modules and entries the programs load files from, as
  `entries_required` counts them, and none the table already names.
- **Hover.** On a std name in a list it shows the calls that list holds
  it for, as `nomi effects --why` prints them, up to ten and a count of
  the rest: the project's own calls under `[effects.self]`, the
  dependencies' under `[effects.dependencies]`, the module's own under its
  entry, and those of every package a `[dependencies]` entry covers under
  its effects keys. A name none of them has says so, and find references
  lists the same calls. On a key under `[effects.self.modules]` it shows
  the effects that module's own file has, as `nomi add` prints them.
- **Unused names.** A std name that `nomi effects --check` reports unused
  is a hint at the name, saying why: nothing the list is for has the
  effect, only the tests have it, or `effects` already allows it to the
  tests. Its quick fix takes the name out, or moves it to
  `effects_in_tests` when only the tests have it.
- **Missing entries.** A module or `[dependencies]` entry that
  `entries_required` finds with no entry has a quick fix that writes it
  with the effects its code has, as `nomi add` writes a dependency's.

Completion, hover and the hints come from the effects of every program
`nomi check` checks in the project, as the Nomi files are saved, so they
wait for each of those programs to check.

**Quick fixes on a refused call.** On a call `nomi.toml`'s lists do not
allow ([Effects lists](#effects-lists)), the quick fix edits the key its
help names, keeping the file's comments as `nomi effects --write` does:

| Quick fix | Adds the name to |
|---|---|
| "Allow std::http for this package in nomi.toml" | `[effects.self]`'s `effects` |
| "Allow std::http for pricing in nomi.toml" | the entry of the project's module `pricing` |
| "Allow std::http for fetch in nomi.toml" | the `effects` of the `[dependencies]` entry for `fetch` |
| "Allow std::fs for dependencies in nomi.toml" | `[effects.dependencies]`' `effects` alone |

Each also adds to its table's `effects` when the call is over both. The
diagnostic clears once the edit is in the editor, before it is saved. A
call over a dependency's own list has no such fix, since the edit is in
that package. A refused call in a dependency's file is marked in the file
being checked at each of its calls that leads there (the places the
error's note names), with the call in the dependency as the mark's
related location and the same quick fix. The marks clear together. A file
that holds none of those places shows the error at its top.

#### Hover

On a keyword, hover shows the construct it starts, what it does there and
a link to the page that teaches it, following the place it stands in:
`as` in an import or a pattern, `case` as an expression or a pipe stage,
the function a `return` leaves, the iteration a `break` leaves, what a
`pub` publishes. Hover also states rules the text leaves implicit:

- an `if` without `else` says it is a statement and when its branch runs;
- a binding's `else` says when it runs and whether it must leave;
- the `[` or `{` of a collection literal says which collection it builds
  and what expected it;
- a punned `name:` shows both the field or parameter it labels and the
  binding it reads, and go-to-definition on it offers both;
- a value that converts to a wider type (a `List<Option<Int>>` where a
  `List<Display>` is expected) ends with what the conversion does at run
  time: one pass over a collection's elements, one match of an Option,
  Result or enum, a rebuild field by field, or a wrapper around a
  function. A conversion that leaves the value as it is says nothing;
- a typed literal (`Html"<p>${name}</p>"`) says what type it is, that it
  is not a `String`, what builds it and what each `${}` takes, and a hover
  on a slot's expression ends with what that slot takes.

**Effects in hover.** These lines say what a call or a function can do:

- A call that has an effect ([Effects lists](#effects-lists)) ends with
  the effect and whether `nomi.toml` allows it, naming the table: "Has
  effects: `std::http`, which `nomi.toml` allows in `[effects.self]`",
  "Has effects: `std::fs`, which `nomi.toml` allows in
  `[effects.dependencies]` and in the entry for `pricing`", or "Has
  effects: `std::fs`, which no table in `nomi.toml` holds". A read of a
  `once` whose initializer has an effect is such a place too: `io.stdout`
  ends with "Has effects: `std::io`", since its initializer asks for the
  standard output.
- A call that acts only through a handle it is passed ends with "Has
  effects on what it is passed.": `Writer.print(to, text)`,
  `Channel.send`, and a function that calls them with a writer it was
  given. A call through an interface value only some of whose
  implementations can act ends with "May have effects: `UserStore.find`
  is not pure in every implementation."
- A function of the program or of a dependency, at its name and at each
  call of it, ends with the effects it can have, and so does a `once` of
  the program, at its name and at each read of it. One effect is said in
  full, through the functions on the way: "Has effects: `std::fs` through
  `read_settings`, which `nomi.toml` allows in `[effects.self]`". Several
  are kept short: each one the lists refuse is said in full, four at most,
  and the rest follow in one line by name, "Also has effects: `std::fs`,
  `std::io`". `nomi effects --why` has the way to each. A call through an
  interface counts every implementation, as the check does. A generic
  function's name holds the effects any of its instances has, and a call
  of it those of that call's instance. A pure function has no line.
- The same places then say which app fields the function reads or
  replaces, itself or through what it calls: "Uses `App.limit`,
  `App.logger`", the first five by name and a count of the rest. An app
  field is an input, not an effect, so this line is information only: no
  table holds it and no mark shows it. A function that uses none has no
  line.

These lines come from the last compilation of an open file whose program
holds the code, which the server runs in the background after an open or
an edit. So they show in every file of the program, and in a dependency's
file too, once that compilation has finished. They cover every function
the program holds, not only those `main`, an export or a test reaches, so
a function you have just written that nothing calls shows its effects
too. Its calls are held to the tables outside tests, and none of them is
an error, since nothing runs it. A generic function that no call
instantiates, and a function of an `impl` block over a generic type, has
its line from its body read for every type, as the check reads it,
private or not. A body the compiler cannot compile yet has none. The
editors on nomi-lang.org show the same lines.

#### Bold calls

The server draws bold each call the compiler cannot show is pure: running
it can do something besides compute its result. It does this with the
semantic token modifier `effect`, on the name a call calls (`read_text`
in `fs.read_text(path)`, `print` in `Writer.print(to, text)`, `report` in
`report(io.stdout, 3)`), and on the name of a function whose body holds
such a call, where it is declared. So the mark climbs from the call
through every caller up to `main`.

A mark says the call can act, not that it does: `report(buffer, 3)` with
a writer into memory, as a test passes, is marked as `report(io.stdout,
3)` is. A call is marked when what it calls can reach a host function that
is not pure, a write through a handle it is passed included. This is the
rule `nomi test` uses to decide that a test is pure. A call through an
interface value counts every implementation the program has, and a call
passed a function counts that function (`Iter.each(xs, io.print)`). The
hover says which of the three it is: "Has effects: `std::fs`." for an
effect a list names, "Has effects on what it is passed." for a call that
acts only through a handle or a function it is given, and "May have
effects: `UserStore.find` is not pure in every implementation." for a call
through an interface some of whose implementations are pure.

What is not marked:

- the `dbg` keyword, since it shows the effect on its line. Its hover,
  after the keyword's text, says "Has effects: `dbg`.", with nothing about
  the lists, which need no entry for it. A call of a function that holds a
  `dbg` is marked, and so is that function's name;
- `assert`, `refute`, `todo`, `unreachable` and `?`, which stop the run or
  leave the function and act on nothing;
- a read, which gets a value rather than acting: a read of a `once`
  (`io.stdout`, whose hover names its effect), an app field, a parameter,
  and a function named as a value;
- a `once`'s name (the call in its initializer is marked) and a qualifier
  such as `fs`.

In `defer io.print("bye")` the mark is on `print`, as on any call.
Effects lists answer a different question, where a module or package may
obtain access. A module whose entry is empty can act through the handles
it is passed, and its calls are marked.

The marks arrive with the hover lines, when the background compilation
finishes, and the server then asks the editor for the tokens again. A
program with a compile error in a function or a test keeps the marks and
lines of every function and test that checks. The one with the error has
none, and a call of it says nothing of its effects until it compiles. An
error outside every function and test, such as in a type or an import,
leaves no marks until it is fixed.

Each editor extension draws the marks bold: Neovim with no setting, VS
Code in any theme that makes `markup.bold` bold, as the default themes do,
and Zed once semantic tokens are on ([Phrase catalogs in the
editor](#phrase-catalogs-in-the-editor) shows the setting). Helix does not
read semantic tokens. A theme that makes every function name bold shows
no mark at a declaration; the hover there says what the function can do.
To style the mark yourself, use the modifier's name:

- in VS Code, `"editor.semanticTokenColorCustomizations": { "rules": {
  "*.effect:nomi": { "underline": true } } }`;
- in Zed, a rule under `semantic_token_rules` with `"token_modifiers":
  ["effect"]` and `"underline": true` or `"font_weight": "bold"`;
- in Neovim, the highlight group `@lsp.mod.effect.nomi`.

The editors on nomi-lang.org draw the same marks bold.

#### Quick fixes and refactors

Quick fixes include:

- append `()` to a pipe stage that names a function without calling it;
- insert `then` before a lambda written as a pipe stage;
- insert `|> Display.to_string()` before a stage that takes a `String`
  when the piped value implements `Display`;
- put `|> Iter.take(todo)` before a terminal stage over an infinite
  iterator;
- write a tuple read by number by its ordinal, `t.0` as `t.first`;
- name a struct literal's values written without field names, in
  declaration order;
- add `else None` to an `if` without `else` whose branch is an `Option`,
  or write `_ = ` before a branch's value where a statement drops it;
- write missing functions, fields and `case` arms, each filled with
  `todo`, so the result checks;
- write a type parameter used once as a parameter's type, under one bound,
  as an interface value (`fn label<T>(value: T) where T: Named` becomes
  `fn label(value: Named)`), which the server reports as a hint.

"Remove type annotation" is offered on a field or parameter whose default
already has the written type (`limit: Int = 10` becomes `limit = 10`), and
"Add type annotation" writes the type a default gives (`limit = 10`
becomes `limit: Int = 10`). Neither is offered as a fix or run by
fix-all.

### Coding agents: `nomi mcp`

`nomi mcp` serves the Model Context Protocol on standard input and
output, so a coding agent can ask the compiler what an editor asks it. To
add it to Claude Code:

```console
$ claude mcp add nomi -- nomi mcp
```

Other clients take the same command in their MCP settings, as a `stdio`
server whose command is `nomi` and whose argument is `mcp`. The server
starts in the client's working directory, and a relative path in a tool's
arguments is read from there.

| Tool | Arguments | Returns |
|---|---|---|
| `check` | `path` | `nomi check --format json`'s records, as lists: `diagnostics` (each with its span, `hints` and any `fix`), `files` and `summary`, plus `ok`. |
| `type_at` | `file`, `line`, `col` | The hover text the language server shows there: a type, a signature, a doc comment. |
| `definition` | `file`, `line`, `col` | The `locations` the name there is declared at. |
| `references` | `file`, `line`, `col` | Every use of the name there, its declaration included. |
| `search_std` | `query`, `limit` | The standard library's public functions that match, each as a program calls it (`String.split`), with its signature and first doc paragraph. `limit` is 20 by default. |
| `run_tests` | `path`, `line`, `all`, `changed`, `unchanged` | `nomi test --format json`'s records, with `all` and `changed` as `--all` and `--changed`: `tests` that ran or failed, each with `decided` and `pure`; `unchanged_tests`, the count of tests a stored pass answered (listed in `tests` too with `unchanged`); `files` that failed to load; `summary` with `ran`, the cases that ran; and `ok`. |
| `tests_reaching` | `file`, `line`, `path`, `all`, `changed` | The tests under `path` (the working directory by default) whose code can run the function at that line, as `nomi test --reaching` finds and runs them: each with its file, line, name, outcome, `decided` and `pure`, then `summary` and `ok`. |
| `format` | `source` or `file` | The formatted text and whether it changed. It never writes the file. |
| `explain` | `code` | What a diagnostic's `code` means and how to fix it; with no code, the codes. |

- A position is a 1-based line and a 1-based byte column, as `check`
  reports them, and a location is a `file` with a span in the same form.
- A tool that fails returns its error as text with `isError` set, for the
  agent to read.
- A test is `pure` when its result depends on its code alone ([Unchanged
  tests](#unchanged-tests)), so after an edit that leaves its code as it
  was, it passes as it did. A large suite answers mostly
  `unchanged_tests`, such as 3 tests in `tests` and 4,213 unchanged, since
  an edit reaches few tests.
- `check`, `run_tests` and `tests_reaching` run `nomi check` and `nomi
  test` as child processes of the same `nomi`, and fetch the packages a
  project needs as those commands do. The other tools run in the server
  itself, reading each file from disk when a tool names it.

**Searching by signature.** A `search_std` query with `->` is a
signature, such as `String, String -> List<String>`:

- its parameters match in any order, and a parameter with a default may
  be left out;
- a single capital letter stands for any type: `List<T> -> Option<T>`
  finds `List.first`, and so does `List<Int> -> Option<Int>`;
- a query type also matches an interface it implements, so `List<T> ->
  Int` finds `Iter.count`, whose parameter is an `Iter<T>`, and
  `List<String> -> String` finds `String.join`. A result matches the
  interface a query asks for;
- a refinement matches where its base is asked for, so `List<T> -> Int`
  finds `Iter.count` though it returns a `NonNegativeInt`.

Exact matches come first, then generic ones, then ones through an impl or
a refinement's base. Any other query matches names and the text of doc
comments.

### Debugging

`nomi dap` is a Debug Adapter Protocol server that editors start: VS
Code's extension, Neovim through nvim-dap, Zed's extension and Helix's
`:debug-start` templates. It debugs a file's `main`, its tests, or the one
test `--line` would select, as `nomi run` and `nomi test` run them.

- **Breakpoints.** Line breakpoints, each with an optional condition, hit
  count (`5`, `>= 5`, `% 10`) or log message with `{expression}` parts. A
  breakpoint on a line with no statement lands on the next statement.
  Function breakpoints take a name as the call stack shows it
  (`transact`, `Account.deposit`, `Display.to_string for Card`), as code
  calls it (`Card.to_string`), `Display.to_string` for every impl, or
  file-qualified, and stop at its first statement in every instance of a
  generic function. The call stack, profiles, effect messages and `nomi
  effects` name an impl's function by its interface and the type it is
  for, `Display.to_string for Card`, and an inherent one as `Card.total`.
- **Exception stops.** A trap, a failed assertion and an `Err` returned
  from `main` stop by default. An uncaught task failure, where it reaches
  the `Task.await` that awaits it, can be turned on.
- **Stepping.** Step over, into and out, step into target (pick one call
  on the line, lambdas passed to `Iter` adapters included), pause, and
  restart frame. Stepping passes through the standard library unless the
  launch sets `justMyCode` to false.
- **Step back and reverse continue.** Going back replays the program from
  its start, supplying input, the clock, randomness and files from what
  the session recorded, so nothing is printed or read twice. A program
  that starts a task, a `concurrent` block, a supervisor or a channel
  cannot go back, and says why.
- **Inspecting.** The call stack shows a callback under the operation
  that called it (`main`, then `Iter.map`, then the lambda) and marks a
  frame a tail call replaced. Each frame's locals appear by their Nomi
  names, as a tree whose lists page. A struct's children are its fields,
  and a tuple's or a named tuple's are its items by the names that read
  them, `first`, `second` and on to `twentieth`. An item past the
  twentieth, which has no name, shows as `[20]`, its index counted from
  zero. A **Pipeline** scope shows each stage of the `|>` chain the frame
  is in, and inside `io.capture` or `io.replay` a **Captured output**
  scope shows what the code printed into the capture.
- **Evaluating.** Watches, hovers and the debug console evaluate Nomi in
  the selected frame. An expression with an effect (printing, files, the
  clock), or one that calls a function whose cost grows with its argument
  (`String.repeat`), is refused unless it ends with `// allow effects`,
  and a hover never runs one. An expression reads the app fields in force
  in the frame, which is no effect. Each evaluation stops after 1,000,000
  steps or 2 seconds.
- **Input and output.** With `console` set to `"integratedTerminal"` (the
  default for a program) the program reads and writes in the editor's
  terminal. With `"internalConsole"` (the default for tests) its output
  goes to the debug console and it reads end of input.

A launch configuration takes `mode` (`"run"` or `"test"`), `program`,
`line`, `args`, `cwd`, `env`, `console`, `justMyCode` and `stopOnEntry`.
The [VS Code README](../editors/vscode/README.md) has the table.

### Embedded files in the editor

Hover on an `embed` declaration's name, or on a use of it, shows its
patterns, how many files and bytes it holds, and the first files with
their sizes. Hover on one pattern shows what that pattern matched. Go to
definition on a pattern opens the file or folder it names, every match
for a glob. A pattern that matches nothing, or that a rule refuses, is a
diagnostic at the pattern: a warning when the path it names does not
exist yet, an error otherwise. The server finds the files without reading
them. It checks the declaration again when the declaring file changes,
not when a file it embeds is added or removed.

### Phrase catalogs in the editor

The language server reports a catalog's errors in the catalog file, open
or not, and checks again when a catalog changes. An editor attaches the
server to the TOML files under `[i18n].catalogs` and to `nomi.toml`; the
server serves no other TOML file.

- **Navigation.** Go to definition on a call of a phrase lands on its
  declaration, and go to implementations lists its catalog entries. Go
  to implementations on a noun lists its catalog entries too.
- **Hover.** On a phrase it shows its signature, its doc comment and its
  text in the source locale and in each listed and partial locale, naming
  the locale whose text a locale with no current translation shows. On a
  noun it shows its gender and forms in each locale.
- **Completion.** In a catalog it completes the file's phrase names in a
  table's header, the phrase's parameters after `$`, and a variant's
  keys: the plural categories the locale's rules select for the selector,
  the enum's variants, or the genders the module's nouns have. In a
  noun's entry it completes `gender` and the cases, the language's genders
  as its `gender`, and the cases after `case=`.
- **Quick fixes.** They add a listed locale's missing translation (the
  source text as `source`, and as `text` with every arm the locale needs),
  mark a stale translation current as `nomi phrases accept` does, add the
  plural, enum or gender arms a translation lacks, and add each form a
  noun lacks that the locale's phrases ask for, a copy of its nominative.

**Colors.** No editor ships a MessageFormat 2 grammar, so the server
colors the MF2 in a `phrase` or `noun` body and in a catalog's `source`,
`text` and form strings with semantic tokens: `.input`, `.local` and
`.match` as keywords, `$count` as a parameter (a `.local` as a variable),
`:integer` and the whole of `:nomi:noun` as functions, `count=` and
`case=` as properties, keys such as `one` and `*` and name literals such
as `genitive` as enum members, and the braces `{{`, `}}`, `{` and `}` as
operators. The text between them keeps the string color. A body with a
syntax error is colored up to the error. VS Code and Neovim show the
tokens with no setting. Zed shows them only with semantic tokens on,
`"languages": { "Nomi": { "semantic_tokens": "combined" } }` in its
settings, and for catalogs the same under `"TOML"`. Helix does not read
semantic tokens, so a body there stays one string.

**Hover inside MF2**, in a body and in a catalog alike:

- a `$name` shows the parameter with its type and comment, a noun's
  `$count` what passes it, and a `.local` the expression it names;
- a function such as `:integer` or `:nomi:noun` shows what it writes, the
  types it takes, how it selects under `.match` and its options, and an
  option such as `case=` what it does, with the cases of the text's
  locale;
- a variant key shows its plural category in the text's locale (the
  source locale in a body, the catalog's in a catalog) with example
  numbers, `few` in Polish being 2–4, 22–24, 32–34, …; an exact key such
  as `0` matches only that number; a gender key names the gender; and `*`
  lists the categories or genders it covers that no arm names;
- `.input`, `.local` and `.match` show one line each.

**Adding plural forms.** On a `phrase` whose text has no `.match`, the
refactor "Add plural forms for `$count`" is offered for each `Int`
parameter, and on a `noun` for its `$count`. It rewrites the text to
select on the parameter, with an arm for each plural category the source
locale's rules give a whole number and the catch-all, each holding the
old text for you to edit:

```nomi
phrase cart_items(count: Int) `
    .input {$count :integer}
    .match $count
    one {{{$count} items in your cart}}
    * {{{$count} items in your cart}}
    `
```

An existing `.input {$count ...}` stays. In a Polish project the arms are
`one`, `few`, `many` and `*`. In a catalog the same refactor rewrites the
translation or noun form under the cursor with that locale's categories.
## Output for tools

`nomi check`, `nomi test` and `nomi effects` take `--format json` and
write records for a tool or a coding agent. Standard output then carries
only the records, and the exit status is the same as in text mode.
`nomi mcp` answers with the same records ([Coding
agents](#coding-agents-nomi-mcp)).

### `nomi check --format json`

One JSON object per line: a record per error, one per file checked, and
a summary last.

```json
{"type":"diagnostic","file":"/abs/main.nomi","line":5,"col":12,"end_line":5,"end_col":15,"start_byte":54,"end_byte":57,"severity":"error","message":"List<Int> has no field 'len'","hints":["Nomi has no method calls: write `List.length(xs)`"],"fix":{"title":"Call `List.length`","edits":[{"line":5,"col":9,"end_line":5,"end_col":9,"start_byte":51,"end_byte":51,"text":"List.length("},{"line":5,"col":11,"end_line":5,"end_col":16,"start_byte":53,"end_byte":58,"text":""}]}}
{"type":"file","file":"/abs/main.nomi","status":"failed"}
{"type":"summary","files":1,"failed":1,"diagnostics":1}
```

| Field | What it holds |
|---|---|
| `file` | The absolute path, or `std/<module>.nomi` for an error in the standard library. |
| `line`, `col`, `end_line`, `end_col` | The span. Lines and columns are 1-based, a column counts bytes, and the end is one past the last byte. A point has no end. |
| `start_byte`, `end_byte` | The same span as 0-based byte offsets. |
| `severity` | `error`; `warning`, which fails no file and is not counted in the summary; or `hint`, only under `--hints`. |
| `code` | The diagnostic's class, such as `unused-import`. `nomi mcp`'s `explain` tool says what each code means. |
| `args` | When present, what the message names that a tool acts on, in the order the code's explanation gives. |
| `message` | The error's text. |
| `hints` | The `help:` lines. |
| `related` | Other places the error names, each with its own `file`, span and `message`. |
| `fix` | When present, the rewrite the error knows: `edits` that replace each span's text with `text`, applied together. An edit in another file names it as its `file`. |

A `"type":"file"` record's `status` is `ok` or `failed`, and a file
checked through an importer names it as `through`.

**Refused effects.** A call the effects lists refuse
([Effects](#effects)) has the code `effect-not-allowed`, its `file` is
`nomi.toml` (where its fix edits), and its `related` lists each place in
the project's own code that leads to it. Its `args` are:

1. the name, such as `std::http`;
2. the list: `effects.self`, `effects.self.modules`,
   `effects.dependencies`, or `dependencies` for the entries the package
   is reached through;
3. whose files hold the call: the project's `[package].name`, the
   dependency's name, or the module's key;
4. each name the list allows.

So `"args":["std::http","effects.self","app","std::io","std::fs"]`. A
call over the `[effects.self]` a dependency declares itself has the code
`effect-not-declared`, with the same `args`.

### `nomi test --format json`

One record per test, and a summary last:

```json
{"type":"test","file":"/abs/path/a_test.nomi","line":14,"end_line":17,"name":"a_test.nomi :: fails","status":"failed","message":"  line 16: assertion failed\n    assert x == 4","error_line":16,"output":"dbg line 15: x = 3\n","report":"FAIL a_test.nomi :: fails\n  dbg line 15: x = 3\n  line 16: assertion failed\n    assert x == 4\n"}
{"type":"file","file":"/abs/path/b_test.nomi","name":"b_test.nomi","status":"failed","message":"...","report":"..."}
{"type":"test","file":"/abs/path/a_test.nomi","line":20,"end_line":22,"name":"a_test.nomi :: counts","status":"blocked","message":"a_test.nomi:9:20: this call to `skip_odd` is not supported yet, so `fn evens` cannot run","error_line":9}
{"type":"summary","passed":3,"failed":2,"blocked":1}
```

| Field | What it holds |
|---|---|
| `file` | The absolute path. |
| `line`, `end_line` | The declaration's first line, which `--line` matches, and its last. Find a result by `file` and `line`, not by `name`. |
| `name` | The label the text report prints. A test in a `subtests` block has one record per row, all at the test's `line`. |
| `status` | `passed`, `failed` or `blocked` ([When code cannot run yet](#when-code-cannot-run-yet)). |
| `message` | What the text report prints under a failing or blocked test, never colored. Empty for a pass. |
| `error_line` | The line the failure points at, when there is one. |
| `output` | What the test wrote, when it wrote anything. |
| `report` | What the text report prints for the record. It is colored when text mode would color it (`NOMI_COLOR=always` forces it). |
| `cases`, `failed_cases` | For a test that runs `subtests`, the rows it ran and the rows that failed. |
| `decided` | Why the test ran: `new`, `changed`, `moved`, `effects` or `all`, or `unchanged` when it did not run ([Unchanged tests](#unchanged-tests)). Left out when no cache was used. |
| `effects` | `true` for a test whose code can have effects. |

A `"type":"file"` record is a failure that stopped a whole file, such as
a type error, and has no `line`. The summary counts cases, and
`unchanged` counts those a stored pass answered.

### `nomi effects --format json`

One object with the facts the text report prints ([`nomi
effects`](#nomi-effects)):

```json
{
  "project": "app",
  "self": {"effects": ["std::fs", "std::io"], "effects_in_tests": ["std::process"]},
  "dependencies": {
    "effects": ["std::fs", "std::http"],
    "effects_in_tests": [],
    "entries": [
      {"package": "fetch", "effects": ["std::http"], "effects_in_tests": []},
      {"package": "pg", "effects": ["std::fs"], "effects_in_tests": []}
    ]
  },
  "table": {"changes": [{"change": "add", "list": "effects.dependencies.effects", "name": "std::http"}], "left_out": [], "refused": 1, "problems": []},
  "written": false,
  "declared_less": []
}
```

| Field | What it holds |
|---|---|
| `self` | The tightest `[effects.self]`. |
| `dependencies` | The tightest `[effects.dependencies]`, and in `entries` each `[dependencies]` entry by its key as `package`, with the keys `--write` writes on it. |
| `table` | `null` when `nomi.toml` has no lists. |
| `table.changes` | How the lists differ from the tightest ones, or with `--write` what it changed: each a `change` (`add` or `remove`), a `list` (the key's path, such as `effects.self.effects`), a `name`, and the `module` or `package` for an entry. |
| `table.left_out` | Each table the file does not have whose code has effects. |
| `table.refused` | How many calls `nomi check` refuses under the lists. |
| `table.problems` | Each problem `nomi check` finds in the lists themselves. |
| `written` | Whether `--write` wrote `nomi.toml`. |
| `declared_less` | Each `package` and `name` a dependency's own `[effects.self]` does not allow its own code. |

With `--why`, the object is the `name` asked about and its `calls`, each
with `name`, `package`, `site`, `callee`, `tests`, `reach` (the chain in
words) and, for a dependency's call, `through`. At a workspace's root
there is one object per member.
