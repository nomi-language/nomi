# Test harnesses

This file holds what the tests of the workspace hold the implementation to, how
CI and Windows run them, and what each golden file holds; `AGENTS.md` points
here and keeps the per-change verification rules.

A crate's unit tests are beside its code, and its harnesses are the test
binaries of its `tests` directory. The doc comment at the top of a test binary
says what it holds, what its inputs are and which variables it reads. This file
says which there are and how to run them.

Every command here is run from the repository root. A test that runs programs is
run with `--release`. The release profile links slowly, so set
`CARGO_PROFILE_RELEASE_LTO=off` first:

```sh
export CARGO_PROFILE_RELEASE_LTO=off
```

`-- --nocapture` has a test print its counts, and what it left out.

| What is held | Where |
|---|---|
| What a recorded program prints | `rust/nomi-cli/tests/expect` ("Golden files") |
| What a crate answers for a committed input | `tests/cases` of the crate ("Committed cases") |
| A rule, over inputs that a generator makes | The fuzz targets ("Fuzz targets") |
| What a command prints, writes and exits with | `rust/nomi-cli/tests/commands`, `live`, `repl`, `sockets` ("The command") |
| The checker's errors, over small programs | `rust/nomi-check/tests/std`, `rust/nomi-compile/tests/refusals.rs` ("The compiler") |
| What an editor is told | `rust/nomi-lsp/tests` ("The language server") |
| What a debugger shows | `rust/nomi-vm/tests/debugging.rs`, `rust/nomi-dap/tests` ("The debugger") |
| Programs on a page and under a WASI host | `rust/nomi-cli/tests/web`, `wasi` ("WebAssembly") |
| The site | `rust/nomi-cli/tests/expect`, `rust/nomi-docgen/tests` ("The site") |
| The packages below `lib` | `rust/nomi-cli/tests/lib_packages.rs` |
| The documents, the scripts and a release | `rust/nomi-repo` ("The repository's own checks") |

## Golden files

A golden file holds what a program must print, byte for byte, with its exit
status and how many cases it has. `rust/nomi-cli/tests/expect` owns them all: it
compiles each program with a record, runs it and compares.

| Source | What it has a record of | Where it is |
|---|---|---|
| `corpus` | Each Nomi file below `tests/` | `testdata/expectations/corpus.expect` |
| `stdlib` | Each module of std with tests | `testdata/expectations/stdlib.expect` |
| `failure` | Each fixture that fails on purpose | `testdata/expectations/failure.expect` |
| `tour` | What each block of a tour page prints | `testdata/expectations/tour.expect` |
| `reference` | Each page of the stdlib's reference with an editor (a `//!` prompt as its page renders and runs it) | `testdata/expectations/reference.expect` |
| `pages` | What each block of a page shows | The page, in a comment after the block |
| `harvest` | Small programs, each for one rule of the checker, the builder or the engine | `rust/nomi-cli/tests/harvest` |

`NOMI_EXPECT` says which records are checked, and without it none is. `all` is
every one:

```sh
NOMI_EXPECT=all cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture programs_print_what_is_recorded
```

A part is a source, a source and the start of its records' names, or a source
and how many of its records to take from the whole of it. Several have spaces
between:

```sh
NOMI_EXPECT='corpus:02-testing/ stdlib:lists failure tour:40' cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture programs_print_what_is_recorded
```

A record of `tour` is named by its page and the line that the block starts on,
one of `pages` by the page (`pages:book/`, `pages:files.md`), one of `reference`
by the module (`reference:bytes/cursor`), and one of `harvest` by its file and
its own name (`harvest:vmhost/todo`).

With `NOMI_REGENERATE_EXPECTATIONS=1` the harness writes the records that
`NOMI_EXPECT` names and leaves the others of the file as they are.
`scripts/refresh-records.sh` does that and keeps the output in a log. The rules
for a changed record are in `AGENTS.md` ("Golden files"). `NOMI_EXPECT_DIR`
names a directory with copies of the files to use in their place.

- A file that is not written as its records are, such as one with a transcript
  that was edited by hand, fails `the_files_are_what_their_records_are_written_as`,
  which reads every file in each run.
- The records of `failure` are the list of its fixtures. A new one is added by
  its name, written: `NOMI_EXPECT=failure:<file>.nomi`.
- `pages` and `tour` are of the same blocks. A page whose lines move needs its
  records in `tour.expect` written too. [tour.md](tour.md) has the rules for a
  page. The page of the cheat sheet is read from `docs/cheatsheet.md` and written
  there.
- A record of `harvest` holds its program and the command that runs it.
  Each line of `differ.txt` there is a record whose answer the command does not
  give yet, with the reason. The check fails on a record that differs and is not
  listed, and on a listed one that comes out. With no line, every record comes
  out.

### Why the output is committed

Two runs that are compared with each other agree when both have the same
mistake. A committed record is what the repository says that a program prints, so
a change of behavior shows in the diff of the commit that makes it, whichever
part of the compiler or the engine it came from.

The check says that something changed. It does not say that the recorded output
is right. So the commit that changes a record says why it changed, for each
record or each cause. A record that is written again to turn a red test green,
with no reason, is how a golden file goes wrong.

- A record has the whole transcript and not only a hash of it, so that a diff
  can be read. The hash is there too, and a transcript edited by hand does not
  agree with it.
- The text of a failure is what a user reads most closely and what other tests
  look at least. So each file counts its failing records, and the source
  `failure` is of programs that fail on purpose.
- The count of cases is recorded, so a file that comes to run fewer tests fails.
- A program that the compiler or the engine cannot run has no answer to record.
  It fails the check, and a file that would hold it is not written.

### What a record leaves out

- The path of the checkout, which is `<root>` in a record, and the directory that
  a program of `harvest` runs in, which is `<dir>`.
- What a module of std prints to its standard error, in `stdlib`.
- Times and colors. A run has no color (`NOMI_COLOR`), one seed for its hashes
  (`NOMI_HASH_SEED`), and nothing kept of an earlier run
  (`NOMI_ARTIFACT_CACHE`), so that two runs print the same bytes.

Each of these says that a part of the output is not behavior, so the list stays
short. A program whose output differs from run to run for another reason, such as
the order in which its tasks end, is the program to change.

### The programs of the specification

`the_programs_of_the_specification_run`, in the same test binary, runs each
complete program of `docs/spec.md` and requires that it ends well. It requires
the same output of the program under a debugger that stops it nowhere, and from
the image that `nomi build` attaches, unless the build refuses the program for a
`todo` or a `dbg`. It has no records, and runs whatever `NOMI_EXPECT` says.

## Committed cases

The directory `cases` in a crate's `tests` holds inputs with the answers that the
crate must give. These crates have one: `nomi-num`, `nomi-text`, `nomi-regex`,
`nomi-locale`, `nomi-phrase`, `nomi-zones`, `nomi-crypto`, `nomi-report`,
`nomi-syntax`, `nomi-format`, `nomi-host`, `nomi-project`, `nomi-effects`,
`nomi-dap`, `nomi-image`, `nomi-vm`, `nomi-docgen`, `nomi-lsp` and `nomi-cli`.

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-num
```

A test that fails prints the case, what the crate answered and what the file
has.

Most cases are a line of JSON each. A text in one is written as it is, in single
quotes: `'zażółć\n'`, with the escapes `\n`, `\r`, `\t`, `\'`, `\\`, `\u{41}`, and
`\xff` for a byte that is no part of UTF-8 (`rust/nomi-text/tests/json/mod.rs`).
To add a case, write its line. An operation that the test does not know needs an
arm in it, and the test fails until it has one.

Where an input is a whole text, the file has the form that
`rust/nomi-syntax/tests/sources/mod.rs` describes: a name, the text and its
answers. The lexer, the parser and the formatter have such cases in `texts.txt`,
and so have the commands, the sessions of the REPL, the generated pages, the
debugger's scripts and the language server. `files.txt` beside a `texts.txt`
holds digests of the repository's own Nomi files and Markdown blocks and of their
answers. Its answers are those of the text with that digest, so when a listed file
or block is edited, moved or deleted, the test fails and names the file. Then write
the cases again. A text that no line of `files.txt` names is no input. To add one,
add a line with `0` for its digest, `-` for each answer and its name, and write the
cases again.

Where a change to the standard library, to its data or to a rule is meant to
change answers, write the crate's cases again and read the diff:

```sh
NOMI_CASES_WRITE=1 cargo test --release --manifest-path rust/Cargo.toml -p <crate>
```

It rewrites each answer that differs with the crate's own and leaves every other
line as it is. In `files.txt` it writes the digest that each text has now too, and
leaves out a text that is gone. A changed answer needs a named reason in the
commit, as a changed record does. When the digest of an
answer moves and that of its text does not, the crate's behavior has changed.

- For `nomi-image` it compiles each program again. The walks of `nomi-effects`
  are of those images, so that crate comes after it.
- `nomi-docgen` has the digest of each module of std in its cases, and fails for an
  edited one as `files.txt` does.
- What `nomi-lsp`'s `not_yet.txt` has, and a `defect` of `nomi-cli`'s
  `commands.txt`, are what the crate does not answer, and are written by hand.
- The answers over locale data come from CLDR, those over time zones from their
  database, and those over text from Unicode, so a new version of one changes
  some.
- Answers of the language server, of `nomi mcp` and of the reference have the
  documentation, the names and the places of std's declarations, so a change of
  std changes some.

What differs from crate to crate:

- `nomi-host` (`rust/nomi-host/tests/cases.rs`): `calls.txt` has calls of the
  pure host functions, each with its answer or its fault's text. An argument that
  no text can hold, such as a Regex, is written as the call that makes it.
  `files.txt` has scripts of file operations, each on the disk, on a sandbox of
  `std::fs::testing` or on a directory that `fs.within` confines it to, and ends
  with all that its file system holds. A script of the disk is played on a sandbox
  and on a confined directory too, which must answer as the disk did, and
  `a_path_has_one_answer` asks each of them for many operations on many paths. The
  functions with an effect are held by recorded programs and by unit tests.
- `nomi-crypto`: a key, a signature, a ciphertext or a stored hash that is made at
  random has no answer to compare. The crate must read what is recorded and what
  it makes itself. Its crate doc says which functions are exact.
- `nomi-image`: an image must decode and encode back to the same bytes. The unit
  tests build an image that holds every record and check that truncated and
  corrupt bytes are errors.
- `nomi-project`: the projects of `projects.txt` must load to the same packages or
  errors, and the commands of `packages.txt` (`nomi add` and its like) must print
  the same and leave the same files. Nothing asks another machine: the recorded
  answers stand in for the module proxy, and `git` is a script. A new check of a
  manifest gets a project there.
- `nomi-effects`: `projects.txt` has a project for each rule of the lists, with
  `=== <name>` before it and `--- <path>` before each file. `reports.txt` has what
  `nomi effects` and the other commands say of each, and `walks.txt` which
  functions a program can reach.

### Data that is generated

`nomi-cldr` writes the locale data in `rust/nomi-locale/data` from CLDR's files,
which are in `rust/nomi-cldr/data`. Its crate doc has the command and the steps
for a new release. `the_data_is_what_the_sources_give`
(`rust/nomi-cldr/tests/data.rs`) fails while the data is not what the files give.
The other tests there hold the data to the files through what reads it: each of
CLDR's sample numbers selects its plural category, and each locale resolves to
its own records. `rust/nomi-cldr/tests/collation.rs` runs CLDR's conformance
tests over the root collation. `rust/nomi-cldr/tests/icu.rs` compares every
collation type with ICU on macOS in about four minutes, which a new release of
CLDR needs once:

```sh
cc -O1 -o <file> rust/nomi-cldr/tests/icuoracle.c -licucore
NOMI_ICU_ORACLE=<that file> cargo test --release --manifest-path rust/Cargo.toml -p nomi-cldr --test icu -- --nocapture
```

These tables are committed, and nothing in the tree writes them: Unicode's
classes, cases and widths (`rust/nomi-text/src/tables.rs`,
`rust/nomi-regex/src/tables.rs`, `rust/nomi-host/src/tables.rs`,
`rust/nomi-host/src/text_tables.rs`), the subtags of languages
(`rust/nomi-locale/src/tables.rs`), the languages' English names
(`rust/nomi-phrase/src/names.rs`) and the time zone database
(`rust/nomi-zones/src/zones.bin`).

## Fuzz targets

A fuzz target is a rule and the inputs that it holds the rule to. In each, a
panic breaks the rule too. A target is an ordinary test: it replays its saved
inputs, the ones that once broke the rule, and then makes new ones, each from its
number.

| Test binary | The rule |
|---|---|
| `rust/nomi-format/tests/fuzz.rs` | The formatted text parses to the same tree, has the same comments, formats to itself, and gets the same errors from the checker. |
| `rust/nomi-compile/tests/fuzz.rs` | A program that is refused has an error with a place. One that is accepted has a type for each value and no function that is left out. |
| `rust/nomi-vm/tests/fuzz.rs` | The engine runs what is lowered to an end of the program's own, and a program that has to end does so within a number of steps. It does the same when each update makes a new value, and from the image that `nomi build` writes. |
| `rust/nomi-vm/tests/fuzz_templates.rs` | An `Html` literal has the same tags and attributes whatever text is in its slots. |
| `rust/nomi-cli/tests/fuzz.rs` | After each edit of a file of a project, `nomi check` and `nomi test` say the same with the records of earlier runs as with none. |
| `rust/nomi-phrase/tests/fuzz.rs` | The pieces that an editor colors in a message are in order, share nothing, and are whole characters. |
| `rust/nomi-lsp/tests/fuzz.rs` | Four rules of the language server, below. |

The inputs of the first three are programs that a generator writes by their
types, and the programs of the repository, laid out another way or with a
mistake. Those of the language server and of the command are edits of the
projects below `tests/`: a new text of a file, then that text without a stretch
of it, with a character typed there, and with a block of its lines pasted. The
four rules of the server:

- After each edit of a program there is an answer to each request, and none is of
  an error inside the server.
- After each edit of a file of a project, the server says of every file, and
  answers, what a server that starts then does.
- So it does when a file changes, in the editor or on the disk, after the
  project's program is checked and before its other files are open.
- The check of an edited file alone, which the server publishes first, says
  nothing that the check of the whole program does not.

`NOMI_FUZZ` says how many inputs a target makes, 60 without it, or which, as
`5000..9000`:

```sh
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-format --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-compile --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-vm --test fuzz -- --nocapture
NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-lsp --test fuzz -- --nocapture
NOMI_FUZZ=1000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test fuzz -- --nocapture
NOMI_FUZZ=5000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-vm --test fuzz_templates -- --nocapture
NOMI_FUZZ=1000000 cargo test --release --manifest-path rust/Cargo.toml -p nomi-phrase --test fuzz -- --nocapture
```

`make fuzz` gives each target `FUZZTIME`, one after another.

Each prints how many inputs came to each class. One that breaks the rule is
written to `rust/target/tmp/fuzz/<Target>/` in the form of a saved input. Made
small and moved to `rust/nomi-syntax/tests/fuzz/saved/<Target>/`, it is replayed
from then on. The targets share `rust/nomi-syntax/tests/fuzz/`: the reader of
saved inputs, the loop, the generators, the seeds and the projects. A saved edit
has the name of the project and of the file after their numbers, since the
numbers move as `tests/` grows.

`GAPS` in the formatter's target lists the breaks that are known, and a test
fails for an entry that breaks nothing.

## The compiler

What the checker says of a whole program is held by the records: those of
`harvest` are mostly programs that are rejected. Beside them:

- `rust/nomi-check/tests/std` has small programs for the errors
  (`rust/nomi-check/tests/std/errors.rs`), what an import names, what unification
  answers and what answers for an interface.
- `no_cut_text_panics` (`rust/nomi-check/tests/std/hunt.rs`) cuts one tracked Nomi
  file in five at up to 40 of its tokens, checks each text, asks `nomi-query`
  about its end, and fails on a panic. A text that overflows the stack ends the
  test process, and the thread it names is `<file>:<bytes>`, the text to cut
  again. The sample is the same in every run.
- `rust/nomi-check/tests/std/broken.rs` holds what is said of a file with syntax
  errors, and texts that nest 20,000 deep.
- `rust/nomi-compile/tests` holds what the compiler refuses (`refusals.rs`), what a
  build does with the functions that a program asks for (`lowering.rs`), and an
  expression compiled for a frame of a program (`expression.rs`).
  `rust/nomi-compile/tests/kept.rs` counts the programs that `nomi check` and
  `nomi test` check again.
- `every_code_is_explained` (`rust/nomi-mcp/tests/explanations.rs`) fails when the
  checker or the parser has a diagnostic code without a text in
  `rust/nomi-mcp/src/explanations.txt`, but for the three of the hints that
  `nomi check --hints` adds.
- `cargo run --manifest-path rust/Cargo.toml -p nomi-image --bin nomi-image-dump --
  <image>` prints an image's modules, and how many of each instruction and
  terminator it holds.

## The command

The binary of `nomi-cli` is called `nomi-rs` in the target directory. The tests of
the command run it. They run the engine that `NOMI_ENGINE_BIN` names, or else
build it.

`rust/nomi-cli/tests/cases/commands.txt` has command lines, each with what `nomi`
does for it: its standard output, its standard error, its exit status, and the
files it leaves behind or removes. `each_line_does_what_its_case_has`
(`rust/nomi-cli/tests/commands/main.rs`) runs each. A new flag or message gets a
line.

- A line can hold steps to take while a command runs, which is how `--watch` is
  held: text to wait for, a file to replace, SIGINT.
- `programs.rs` beside the test holds the small programs that the lines name.
- Of what `--profile` prints a case has the shape, with no times.
- A command keeps no passes there, but in a line that sets `NOMI_ARTIFACT_CACHE`
  to nothing. A line that sets `NOMI_DEBUG_ARTIFACT_CACHE` has what is said of
  each record of the cache, as `told`.
- No request leaves the machine. A line that names a package names one of
  `example.com`, which `NOMI_TEST_PACKAGE_HOSTS` puts at a port of this machine
  where nothing listens, and so is `NOMI_RELEASE_BASE_URL`. Each line has a
  package cache and a home directory of its own.
- A line whose answer is a known mistake has the reason, as `defect`, in place of
  an answer, and is not run.
- `NOMI_BUILD_ONLY=<text>` runs only the lines that hold the text.

`rust/nomi-cli/tests/live` holds what a command does while it runs: a program or
a session at a pseudo-terminal, signals to a run, to a run of tests and to a
built executable, tests past their limit, sockets that a program is started with,
and standard input that comes a piece at a time. `rust/nomi-cli/tests/sockets`
runs programs that use sockets against a peer in the test, a raw socket where the
property is of the octets: requests and answers, WebSockets, TLS, datagrams, and
the order in which a program's scope ends. The tests of both wait for a line, for
octets or for the end of the process, and never for a guessed time.
On Windows a terminal is a pseudoconsole, and a test stops a program with
Ctrl-Break, at a terminal too. Ctrl-C can be off for a process, and is then off
for what it starts, as on a CI runner. What needs another signal, `std::signals`
or a socket that a program is started with is left out there, and so is the test
of color: a pseudoconsole writes sequences of its own in place of the program's.

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test live
cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test sockets
```

`rust/nomi-cli/tests/cases/repl.txt` has scripts, each of the lines that someone
types, with what a session says, and `a_session_says_what_its_case_has`
(`rust/nomi-cli/tests/repl/main.rs`) requires it. A change to what the REPL prints
or takes gets a script. `NOMI_REPL_ONLY=<text>` runs only the scripts whose names
hold the text. A script has no terminal, so the tests of the editor of a line
(`rust/nomi-cli/src/repl/editor/tests.rs`) type keys at it and check the line, the
history file and what a terminal shows.

`rust/nomi-cli/tests/cases/mcp.txt` has a conversation with `nomi mcp`: the files
of a project, the edits between requests, and each request with its answer, where
`<project>` is the project's directory.

`rust/nomi-cli/tests/images` builds each program of its directory `programs` and
runs it. It must print what `nomi run` prints, and its compiled program has at most
as many bytes as the list beside it says.

No test asks a real host for a release. The tests of a downloaded engine and of
`nomi upgrade` have a host of releases at a port of this machine
(`rust/nomi-compile/tests/release/mod.rs`). What only a release carries for Zed
and VS Code comes from the files that `NOMI_BUILD_ZED_WASM` and `NOMI_BUILD_VSIX`
name when cargo builds `nomi-cli`, and `NOMI_BUILD_RELEASE=v0.0.1` builds a `nomi`
that takes itself for that release's.

To run `nomi editor install` by hand elsewhere than in your own directories,
clear `XDG_CONFIG_HOME` and `XDG_DATA_HOME` too, since they come before `HOME`.

### The packages below `lib`

`rust/nomi-cli/tests/lib_packages.rs` runs `nomi test` on each package below `lib`
that has tests, and `nomi effects --check` on every package. Each is a test of its
own, by the package's name. The four that start PostgreSQL or MinIO print that
they were not run when its programs are not on `PATH`. A new package with tests
gets a line in `packages!`; `each_package_with_tests_is_run` fails until it does.

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test lib_packages -- --nocapture
```

## The language server

`rust/nomi-lsp/tests/cases/questions.txt` has programs, each with questions and
what the server says to them, and `the_answers_are_those_of_the_cases`
(`rust/nomi-lsp/tests/answers/cases.rs`) requires those answers. The module's doc
has the form. `not_yet.txt` beside it has questions that the server does not
answer as it should, with the right answers, and
`what_is_not_yet_answered_is_still_not` fails when one gets its answer. A change
to a hover, a completion, a rename or a code action gets a question there.

`rust/nomi-lsp/tests/session` holds the server to what comes between requests:
sequences of edits, opens, closes and files that something else writes. `Session`
in `main.rs` is the editor. Most sessions run the binary over its standard
streams. `Session::here` has the server in the test's process, for what is said
once it has nothing left to do and for a request that does not wait. A test waits
for a message, and never for a time.

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-lsp --test session
```

`rust/nomi-lsp/tests/early.rs` holds what the server says of an edited file before
it has checked the program. It removes a line from files of the repository and
requires that everything said early is also said of the whole program. A plain
run takes about 24 edits. `NOMI_LSP_EARLY=1` takes all 1,100, in half a minute,
and is for a change to `diagnostics::needs_others` or a new kind of problem.

The fuzz targets of the server are above.

## The debugger

`rust/nomi-vm/tests/debugging.rs` runs scripts of a debugger's actions over
programs: it sets breakpoints, steps, starts a call again, goes back, and compares
the stops, the stacks and the variables. `rust/nomi-vm/tests/cases/scripts.txt`
has each program, its script and what is seen. It speaks the debugger's protocol
to `nomi-engine debug` (nomi-vm crate doc, "The debugger's protocol").

`rust/nomi-dap/tests/conversations.rs` holds each recorded conversation with an
editor against the `nomi-dap` binary and requires the same answers and events,
with what is typed in the program's terminal. The programs are in
`rust/nomi-dap/tests/testdata`. In a case `$HERE` stands for
`rust/nomi-dap/tests` and `$ROOT` for the checkout.
`rust/nomi-dap/tests/differs.txt` lists each step that comes out otherwise than it
is recorded, and why, and the write mode leaves such a step as it is.

## Embedding

`rust/nomi-embed/tests/programs.rs` loads programs as a Rust program does and
calls them, and the examples in the crate's docs run. The crate without its
features is the engine alone, which no other test builds:

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-embed --no-default-features
```

## WebAssembly

The engine is built as three modules, which `rust/link-wasm.rs` links: `nomi-page`
is the one that `nomi build --web` writes, `nomi-vm` the command of a WASI host,
and `nomi-reactor` the one whose host calls what a program exports:

```sh
cargo build --release --manifest-path rust/Cargo.toml --target wasm32-wasip1 -p nomi-page -p nomi-vm -p nomi-reactor
```

`rust/nomi-cli/tests/web` builds folders with `nomi build --web` and reads them,
runs their programs under Node, and asks `nomi run --web` for its pages.
`rust/nomi-cli/tests/wasi` builds programs with `--target wasip1/wasm`, runs the
modules under Node's WASI, and drives a reactor through
`rust/nomi-compile/assets/nomi-wasi.js`. What that prints is `reactor.txt`.

Both build the modules unless `NOMI_ENGINE_WEB`, `NOMI_ENGINE_WASI` and
`NOMI_ENGINE_REACTOR` name them. Without the target `wasm32-wasip1` the tests
check nothing and say so, and without Node those that need it do. No browser is
opened, and nothing tests a picture on a real canvas.

`cargo test --manifest-path rust/Cargo.toml -p nomi-wasm` holds `std::wasm`: how a
module is read, its traps and the calls that wait for an import. The modules it
runs are in `rust/nomi-wasm/testdata`, each beside its text.

## The site

`nomi-web` is the compiler, the engine and the editors' help as one WebAssembly
module, which the site's pages run. `scripts/build-tour-wasm.sh` builds it and
stages it in `tour/public/nomi`, with the scripts that load it
(`tour/src/lib/engine`). `rust/nomi-cli/tests/expect/bundle.rs` loads the staged
module under Node, and holds it to every block of the tour, to the editors of the
stdlib's reference, to the answers of a hover, a completion and a run that draws,
and to the tests of the sqlite driver. It holds the staged scripts to those of the
tree too. With no `tour/public/nomi` or no `node` these tests run nothing, and
`NOMI_REQUIRE_TOUR_WASM=1` makes that a failure. With `NOMI_TOUR_RUN_BUDGET=1` a
block fails that runs for more than half of the time its page gives it:

```sh
NOMI_REQUIRE_TOUR_WASM=1 cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect bundle:: -- --nocapture
```

`rust/nomi-docgen/tests/pages.rs` holds the generated pages that are committed, the
Examples section and the cheat sheet's page, to what the generator writes. The
other pages are not in the repository, so a small set of documents and some
modules of std have the pages of each in `rust/nomi-docgen/tests/cases/pages.txt`.
`each_link_of_the_site_leads_to_a_place_that_it_has`
(`rust/nomi-docgen/tests/links.rs`) makes every page and follows each link between
them.

## CI and Windows

CI (`.github/workflows/test.yml`) runs on a push to `main` and on a pull
request. Every job but `windows` runs on Linux. The `rust` job builds every
crate, then runs `nomi test std`, `nomi test tests` and the steps `format`,
`lib`, `rust` and `repo` of `scripts/check-full.sh`. The `tour` job builds the
site's module and runs what `make test-tour` runs, and `vscode` runs the tests
of the VS Code extension. The `windows` job runs the tests of every crate on
Windows with `core.autocrlf` off, since golden files are compared byte for byte
and `nomi` carries the sources of std as they are checked out. The tests of the
grammar, the VS Code smoke test and the build of a whole release are not in it.

A test that cannot hold on Windows ([feature
status](../feature-status.md#platforms)) is left out there with `cfg(unix)`, and
a line of `rust/nomi-cli/tests/cases/commands.txt` by what `OF_UNIX` of
`rust/nomi-cli/tests/commands/main.rs` lists. The cases hold what
macOS answers, and `PLACES` of `commands/main.rs` has what another system says
in its place: where it keeps a user's files, and its words for an error. A test
gets the real path of a directory from `nomi_project::files::real` and never
from `canonicalize`, which starts a path with `\\?\` on Windows. A file URI goes
through `nomi-lsp`'s `uri` module, never `"file://" + path`.

A test binary that hangs is stopped by `scripts/check-full.sh` after
`TEST_TIMEOUT`, on a system with Perl, and by the job's limit in CI.

## The repository's own checks

The crate `rust/nomi-repo` has only tests, which hold what the repository says
of itself to what it is. `rust/nomi-repo/tests/repo/main.rs` lists them: the
marks of an unfinished merge, references to the spec, the tests, paths,
variables and commands that `AGENTS.md`, `CONTRIBUTING.md` and these guides
name, links between files, fences, the spec's examples, the layout of every
example, the scripts, the editors' generated queries, the committed module of
the grammar, what the grammar parses, the names that the queries use, and facts that two files both
state.
`rust/nomi-syntax/tests/outside.rs` holds the lists of words and the precedence
tables outside the compiler to the lexer's and the parser's. They run no Nomi
and take a few seconds:

```sh
cargo test --manifest-path rust/Cargo.toml -p nomi-repo --test repo
cargo test --manifest-path rust/Cargo.toml -p nomi-syntax --test outside
```

`rust/nomi-repo/tests/repo/grammar/programs.rs` holds the tree-sitter grammar to
the compiler's parser. `rust/nomi-repo/build.rs` compiles the committed
`parser.c` and `scanner.c`, and the test parses with both every tracked Nomi
file of `std/`, `lib/`, `tests/` and `benchmarks/`, and every `nomi` and
`nomi-run` block of `docs/` and the site's pages. Where the compiler's parser
accepts a text, the grammar's tree has no error. The two trees are not compared
beyond that. `exceptions.txt` beside it lists the disagreements that are known,
as `path: reason` or `path block N: reason`. A disagreement that is not listed
fails, and so does a line for one that is gone.

`rust/nomi-repo/tests/release/main.rs` lists what holds a release:
`scripts/install.sh` run against a server on this machine, in a home and with a
PATH of the test's own, the Homebrew formula, and the names that
`scripts/release.sh`, the release workflow and `nomi build` each have for the
archives. One test installs and uses a whole release, and checks nothing unless
`NOMI_RELEASE_DIST` names the directory that `scripts/release.sh` wrote:

```sh
export NOMI_RELEASE_DIST="$(mktemp -d)"
scripts/release.sh v0.0.0-dryrun
cargo test --manifest-path rust/Cargo.toml -p nomi-repo --test release
```

No test runs `scripts/install.ps1`, which needs PowerShell and a Windows archive.
