# The tour and stdlib reference

This file holds how the tour, its runnable blocks and the generated
reference, spec, style, tooling and examples pages are written and built,
and the checks on doc examples and fences; `AGENTS.md` points here.

`tour/` is an Astro Starlight site. Chapters are `src/content/docs/*.md`,
listed in `astro.config.mjs`'s sidebar. Plain ` ```nomi ` blocks are
highlighted only. A ` ```nomi-run ` block is doctested and becomes a live
editor; put what its page shows, its output and then its tests' report, in a
hidden `<!-- expect ... -->` block right after the fence. Two harnesses hold a
page to its blocks by the rules below, one with each compiler:
`TestTourDoctests` (`vmhost`), and `rust/nomi-cli/tests/expect/pages.rs`, where
a page is a record of the source `pages`
([harnesses](harnesses.md#golden-files)). Each writes the expect blocks from
the runs with `NOMI_REGENERATE_EXPECTATIONS=1`:

```sh
NOMI_EXPECT=pages:files.md cargo test --release --manifest-path rust/Cargo.toml -p nomi-cli --test expect -- --nocapture
go test ./vmhost -run TestTourDoctests
```

The page shows the expect block as the
block's output and runs nothing until the reader edits it. It colors the
block from the analyzer's answer the production build staged for it
(`prehighlight.mjs`), so a page that is only read never loads the
compiler, which loads on the reader's first edit, run, check, hover or
completion; under the dev server it asks the compiler. A block without
`error` whose run stops fails the doctest, and so does one the VM cannot
run. A fence may carry these words after `nomi-run`, and any other fails
the doctest:

- **`error`**: the block fails on purpose, to compile or while it runs. Its
  expect block holds what the tour shows, the compile error or the output
  and then the failure (`error: div by zero`). The doctest fails if the block runs to the
  end, and if the page could not tell the failure from the output in the
  record: it must be one line, or a process exit's message and `exit status
  N`.
- **`no-run`**: output that reads the clock. It must compile and is not run
  by the doctest; the page runs it when it scrolls into view.
- **`compile-only`**: a block a browser cannot run, such as one that listens
  on a port. It must compile and is never run; the page shows it as a plain
  highlighted block with no editor or output.
- **`manual`**: an expensive run (a tool runs first, or it computes a lot).
  The page runs it only on Run, with a 60-second budget instead of 6, and
  labels its expect block, which it needs, as recorded output until then. It
  combines with `error`. Make a slow block cheaper before making it manual:
  with `NOMI_TOUR_RUN_BUDGET=1` the tests of the site's bundle fail a run over
  half its budget.
- **`predict`**: the reader predicts the output. The page shows the code and,
  in place of the output or picture, "What will this do? Decide, then look."
  and a Show me button, which reveals the expect block as the block would
  have shown it; the editor is read-only until then. What the page says
  after the block, up to the next heading, is hidden until then too, so
  the answer and its explanation go there. It needs an expect
  block, combines with a block that draws, and with none of `lesson`,
  `error`, `no-run`, `compile-only` and `manual`.
- **`build`**: the program a chapter's steps change, an editable block like
  any other. It starts with its code collapsed: where it was written the
  page shows a header, "Your program so far", the program's tabs and its
  first lines, fading, and under them the block's picture, with its Play.
  Its recorded output is put away with the code; a run's output, an error
  included, shows. A press on the tabs or lines opens the editor there.
  Each line after the block that reads exactly `<!-- edit here -->`,
  before the next build block, is a step's place: the page shows a header there, "Your program", and joined under it the
  program's tabs and first lines, a press on which brings the block's editor, with its picture and
  output, to that place under the header, and leaves the tabs and lines where it was. What the reader
  typed and a run in flight move with it. A ` ```nomi-step ` fence right
  after a marker, with only blank lines between, is the program after that
  step: the build block's files in the same order, differing only in Nomi
  files, with no expect block. The page keeps it hidden in the marker's
  place, and while the editor is there the header shows "Reset to this step", which asks and
  then types the step's program into the editor as an edit. Without a
  script no button shows
  and the block stays where it was written, its code shown. A build block with no marker is a
  whole program the page shows collapsed (the book's last page). The doctest fails a marker with
  no build block above it on its page, and a step fence that follows no build block's marker or does
  not compile. It combines with none of `lesson`, `predict`, `compile-only`
  and `error`.
- **`frame`**: the editor mutes the lines every program has, the frame:
  each line of an import declaration, the line that opens `fn main` and the
  line of its closing `end`, in each Nomi file (`highlight.FrameLines`, which
  the wasm answers with the tokens). The rest, `main`'s body included, is
  drawn as usual, and so is the line the cursor is on. It combines with
  every other word, and a lesson's solution follows its lesson. The doctest fails a block with no `fn main`.
- **`read-only:<glob>`** (repeatable, `path.Match` over the `// FILE:`
  path): data files the example only names. The doctest fails a marked file
  the run reads, an unmarked data file it never reads, and a glob that
  matches nothing. A read is one that the program makes of the file's
  contents, or the compiler for an `embed`; a listing, metadata and an open
  that fails are none. The Rust harness counts the reads of the block's
  tools too.
- **`tool:<package>/<name>`** (repeatable): runs `nomi tool <package> <name>`
  in the block's project before each run, as a reader runs `sqlkit generate`
  before `nomi run`.
- **`lesson`**: a task the reader finishes (`tour/src/content/docs/learn/`
  and `tour/src/content/docs/book/`). It is one file or several
  (`// FILE:` sections, as in any block): its Nomi files hold the code,
  and in a lesson with tests one of them holds the `test` blocks that check
  it, with a comment saying the tests need no change. A lesson with tests
  runs only on its Check button and has no expect block. Its
  ` ```nomi-hint ` fences, if any (plain text, none empty, all in a row
  right after the block), and a ` ```nomi-solution ` fence (the lesson's files,
  solved, in the same `// FILE:` form) follow it, and the page reveals them
  on request: the hints one at a time, each under the last ("Show a
  hint", then "Show another hint" while one is left), then the solution,
  a solution of several files as tabs like the lesson's own.
  The doctest requires the solution (and a ` ```nomi-bug ` fence) to hold
  the lesson's files in the same order and to differ from them only in
  Nomi files, the starter to compile and fail a test, the solution to pass
  every test, and the solution to change one side of the file that holds
  the tests (its first Nomi file with a `test` line): the code before the
  first `test` line, or, in a lesson whose mistake is in a test, the tests
  from that line on (`vmhost/tour_lesson_test.go` and
  `rust/nomi-cli/tests/expect/pages/lessons.rs`). A lesson whose starter has no `test`
  block is a goal lesson, and draws: its panel shows two pictures, "Goal"
  and "Yours", and has one button, the Run on "Yours": it runs the program
  there, live, and its first frame passes when it is the same steps as
  the goal's (`stdcanvas.Compare`), else the lesson bar names the first
  difference. The goal is the solution's first frame,
  recorded in an expect block after the ` ```nomi-solution ` fence as a
  `first frame:` section, written by the same regeneration. When the
  solution is still running then, the section ends with a `later frame:` line
  and the frame it showed at the recording screen's last tick. The doctest,
  and a browser that cannot draw, judge a run by those two frames
  (`stdcanvas.CompareSeen`). Such a lesson has no Run: its one button is
  the Play of the time control under both pictures, which plays the
  solution on "Goal" too, its code still hidden, the two programs in step
  on the same input, the reader's, and the control holds and seeks both.
  The page judges the reader's frame at each tick by the solution's at
  that tick (`stdcanvas.InStep`): a picture that starts right and then
  differs gets "It starts right, but a moment later" and the difference,
  one the same through the recording's last tick passes, and one that
  passes and differs later gets "It matched the goal at first, but at tick
  N" and the difference. A run that differs plays on beside the goal, and
  the reader holds or seeks the two with the control to compare them.
  The doctest requires the starter and the solution to
  compile and draw different first frames or different later ones, and
  refuses a goal lesson with a ` ```nomi-bug ` fence. A
  ` ```nomi-bug ` fence after a lesson
  (the lesson's files with a mistake planted in their code and no tests,
  never shown) makes the reader write the tests: Check runs them on the
  lesson's code, where all must pass, then after the bug's code in the
  file that holds them, where one must fail. There the starter and
  solution share everything but the tests instead, and the
  doctest requires the starter's tests to pass on both and the solution's
  to catch the bug. A lesson's run that does not compile shows a
  plain note for its first error from `tour/public/lesson-notes.json`;
  `TestLessonNotesMatchTheirErrors`, and `pages/notes.rs` in the Rust
  harness, compile each note's example and require its first error to find
  that note first, so reword a message and its note's match together. The
  program of `book/the-finished-game.md` is held to be the last one of the
  book's chapters, file for file.

A block draws when its program reaches std::canvas's crossings of the
`display` class (it calls std::canvas's `show`, `run` or `animate`, or the
`play` package's `game`; `Program.Presents` in `vmhost/display.go`); no
fence word says so. The doctest runs it on a recording
screen, 30 ticks
of nothing held and then closed, and its expect block holds its output
and tests' report,
then a `first frame:` line and the first frame it presented: its stage, as
a `Stage` value, then one step per line, as std::picture's `Step` values.
A program still running at the screen's last tick, an animation, has in
the section a `later frame:` line and the frame it showed then. A program
that starts a sound has, after its frames, a `sounds:` line and each sound
it started, in order, one per line: the tick it started at and the sound
as std/canvas/host's `Playing` value
(`tick 10: Playing{began: 10, voices: [Voice{...}]}`), so the doctest
fails when a block's sounds change; one that starts none has no `sounds:`
line. A program
that reads its input, a game, ends the section with a `reads input` line:
a file of its own or of a package it links reads a field of
std::canvas's `Input` or calls `canvas.next_input`, as the checker
recorded it (`Program.ReadsInput` in `vmhost/display.go`). An
animation's output in the block is what it wrote at tick 0, before it
first asked for input, since its page shows each tick's output with that
tick's frame. The build finds
the block by that section (`rehype-shiki.mjs`): the page gives it a
picture above its output, shaped like that stage and showing that frame,
which the page draws from what the worker's drawing did to draw it at
`npm run build` (`tour/prehighlight.mjs`), so a page that is only read
loads no wasm (`tour/README.md`, "Staged tokens").
The page draws a faint coordinate grid over every picture but a game's
and reads the point under the pointer in its heading, until the reader
turns both off with the picture's Grid button (`tour/README.md`, "Blocks
that draw"). A game's picture has no grid, readout or Grid button.
While a game's program is not running, a press on its picture starts it,
as its Play button does, and is not sent to the program.
A picture with a program has a Full screen button beside its heading,
which shows the picture and its control alone on the whole screen; a run
goes on across the change.
The program runs only on the picture's button, drawing on an
OffscreenCanvas, in the worker's module (`rust/nomi-web`); one block's pictures
run at a time. A still picture's button is Run, which reads Stop once the
program has run for 400 ms, so a picture drawn and done never shows it;
the button or an edit ends a run and leaves its last frame. An
animation has a time control under its canvas instead, from the start:
one button, the tick of the frame shown ("tick 0"), and a slider that
sets the program's time. The button reads Play, and Pause while the
program goes: Play starts the program or lets it go on, and Pause holds
it. From a run's start to its first frame, while the page fetches or compiles the
program, it reads "Starting…" and the picture shown before stays on
screen. The slider shows the frame of the tick chosen and holds the program
there, and before the program has started it starts it held there. For
an earlier tick the program runs again from its start and passes the
ticks up to it at once, with the input it saw at each (internal/stdcanvas
package doc, "Seeking"). A game's control is its button alone, from
before any run, and so is any other run's once the reader gives it a key,
until the next start. The record only chooses the control a picture
starts with: a run that draws a frame past tick 0 gets the time control
there and then, and a run that ends on its own at tick 0 with no error
gets Run back, but in a goal lesson. An animation's output panel shows what the
program wrote at the tick on screen, a sought tick's alone, and once the
run has printed the panel stays in place, empty at a tick with no output
(`tour/README.md`, "Blocks that draw"). An animation has no Stop: an
edit ends its run, and so does another block's pictures starting, and
the next Play starts it from tick 0. While its picture is out of the window or the page
is hidden, the program is paused at its next input, with the keys let go,
and it goes on from there when the picture is in sight again, unless the
reader paused it. Instead of the run budget, a running program that draws
no frame for 2 seconds is stopped, a budget that waits through a pause or
a seek and starts again after it.
A lesson may draw: Check runs its
tests alone, a goal lesson's picture's button compares its frames, and
its expect block holds only the frame section. A block
that draws has no `manual` or `tool:` word.
A program that draws may sound too: `canvas.run` and `animate` take
one more function, `sound:`, which answers what is
sounding as std::sound's `Playing` values, and `canvas.sounding` says it
to the display (internal/stdcanvas package doc). The browser display
tells the page what started and stopped, and the page plays it with the
browser's audio (`tour/src/lib/sound.mjs`), in time with the program's
ticks, silent while the program is paused or sought. A picture whose
program has sounded has a Mute button, and the choice is kept
(`tour/README.md`, "Blocks that draw"). The recording screen counts a
sound as started by the rule the browser display tells a start by, and
its record holds each one (the `sounds:` lines above); the page draws
nothing from them.
A block whose program hands its screen one sound with std::sound's
`play`, and draws nothing, is a sound and not a picture: its expect block
holds its output and tests' report, then a `sound:` line, the sound's
length (`seconds: 0.2`) and its voices, one per line, as std/canvas/host's
`Voice` values, and no frame section. A block that draws and plays a
sound fails the doctest. The page shows such a block with a sound player
in a picture's place (`tour/src/lib/sound-player.mjs`): its notes, its
wave, a time axis, and Play, Loop, the time and Mute. `npm run build`
stages the voices the program hands over on the block's element
(`tour/prehighlight.mjs`), so a page whose sounds are played as written
loads no wasm. Once the reader edits the program, Play runs it in the
worker, which hands the sound to the page
(`tour/src/lib/run-worker.js`'s `sound` message; `tour/README.md`,
"Blocks that sound").

`tour/src/content/docs/play-demo.md`, a page no sidebar lists, holds one of
each kind.

A block runs on an in-memory file system. A `// FILE:` section that is not
Nomi source or `nomi.toml` is a data file the block starts with. A file
that is not text is a section marked `// FILE: <path> (base64)`, whose
lines hold its bytes in standard base64; the editor shows its tab as one
read-only line with its size, and `read-only:` and the data-file rules
apply to it as to any data file. The generated sections of a linked package
carry the files its `embed` declarations name this way. A
`nomi.toml` section in a directory under the block's root, or a root
`nomi.toml` with a `[dependencies]` table, makes the block a project of
packages; with no root `nomi.toml` and a `nomi.toml` in two or more
top-level directories, it is a block of sibling projects. A block's entry is its first
file with a `fn main`, else its first Nomi file that declares tests, else
its first Nomi file. The tour gives a block the files of a `lib/` package
it links (`tourpackages.Packages`) from the package's directory, which
`lib/embed.go` embeds, so an edit there reaches the next build. A block that imports a linked package names it in its `nomi.toml`, as
a reader's project would: `play = { dir = "tour_packages/play" }`, the
package's place in the block's file system, where the tour puts its files,
in `TestTourDoctests` as on the page. A block with no such entry fails, and
the message gives the lines to add, on every page: the beginners' book's
blocks show their `nomi.toml` tab too. How blocks of packages,
sibling projects and the linked packages run is in the
[`internal/tourpackages` package doc](../../internal/tourpackages/doc.go); the live editor's
layout is in [`tour/README.md`](../../tour/README.md).

The stdlib reference (`src/content/docs/reference/`, gitignored) is generated
by `cmd/nomi-docgen` from `///` doc comments and `//#` module comments in
`std/*.nomi`. Edit those comments, never the generated pages. `docgen` does not
prune: after renaming or removing a stdlib module, delete its old reference
page. Each `//!` prompt becomes a live editor, except one that reaches an
effect class a page lacks (a socket, a name lookup, a
process), which docgen finds by the walk `nomi build` checks a target with
and shows as highlighted code with a note, as a `compile-only` tour block
is shown; no list names them. The tests of the site's bundle
([harnesses](harnesses.md#the-sites-bundle)) run every live editor through the
staged module.

The Specification section (`src/content/docs/spec/`, gitignored) is generated
from `docs/spec.md`, one page per numbered chapter named after its heading
(`## 12. Interfaces, implementations and derive` is
`/spec/interfaces-implementations-and-derive/`), by `go run ./cmd/nomi-docgen
-spec docs/spec.md tour/src/content/docs/spec`, which
`scripts/build-tour-wasm.sh` runs. Edit the spec, never the pages. A `§N`
or `§N *Heading*` reference becomes a link, and `TestSpecReferencesResolve`
(`cmd/nomi-docgen`) fails on one that names no chapter, heading or bold
lead-in there. Chapters are numbered and their sections are not, so a
citation names a heading (`§7 *Closures*`). Outside the spec, every `spec §N`
and `§N *Heading*` citation in `docs/*.md` and in Go, Rust and Nomi comments is
held to the spec by `rust/nomi-repo/tests/repo/citations.rs`, and those outside
Rust by `internal/docscheck`'s `TestSpecCitations_*` too, so a renumbered or
retitled spec fails there until its citations move.

The Writing Nomi section (`src/content/docs/writing/`, gitignored) is
generated from `docs/style.md`, one page per `## Topic` with its numbered
rules, by `go run ./cmd/nomi-docgen -style docs/style.md
tour/src/content/docs/writing`, which `scripts/build-tour-wasm.sh` runs; a
`§N` there links rule N, `spec §N` the spec page, and
`TestStyleReferencesResolve` fails on one that resolves to nothing.

The Tooling section (`src/content/docs/tooling/`, gitignored) is generated
from `docs/tooling.md` the same way, one page per `##` section, by `go run
./cmd/nomi-docgen -tooling docs/tooling.md tour/src/content/docs/tooling`,
and `TestToolingReferencesResolve` holds its links.

`rust/nomi-docgen/tests/links.rs` makes the four generated sections and holds
the links of their documents, of the tour's pages and of the keyword hovers to
pages and ids that the site has, and the sidebar's list of std modules to the
reference's pages. `TestTourLinksResolve` (`cmd/nomi-docgen`) and the tests
beside it do the same in Go:

```sh
cargo test --release --manifest-path rust/Cargo.toml -p nomi-docgen --test links -- --nocapture
```

The Examples section (`src/content/docs/examples/`, committed) is generated
from `tests/exercism/<slug>/` by `go run ./cmd/nomi-docgen -examples
tests/exercism tour/src/content/docs/examples`, which
`scripts/build-tour-wasm.sh` also runs. Edit the exercise, then regenerate
the pages and tour.expect; `TestExamplePagesAreCurrent` fails while a page is
stale, missing or left over. A page holds NOTES.md's title, first paragraph
and `## Choices`, and the exercise's files, solution first, with the tests'
report as its expect block; a `Run: manual` line under `Subject:` makes the
block manual. NOTES.md's `## Friction` section logs what made the exercise
harder than it should be. It is never published. The generator checks it
(known tags, `None.` for no item, no item that says `Fixed:`, since a fix
deletes the item), and a Choices line may not point at it.

Needs Node 22.23.4 or newer (Astro 7's minimum). `NODE22_BIN` in the Makefile defaults to Homebrew's path;
override it elsewhere.

```sh
make start-tour                           # wasm build + dev server at http://localhost:4321/
make deploy-tour                          # production build into tour/dist
go test ./vmhost -run TestTourDoctests    # run every nomi-run block
```

`make deploy-tour` rebuilds the wasm bundle and runs `npm run build`, which
runs `prehighlight.mjs` (colors every Nomi block in the built HTML,
stages each runnable block's analyzer answer in `nomi/sem/`, and records each
recorded frame's still list beside it, all with the staged module) and ends with `csp-audit.mjs` (the built HTML must match
`public/_headers`' hash-pinned CSP) and `check-dist.mjs` (no file over
25 MiB); the tour's tests
run in `make check-full`, not here. Deployment settings are in
`tour/README.md`. Re-run `scripts/build-tour-wasm.sh` after changing tour
content, the grammar, client JS, stdlib doc comments, `std/`, or the Rust
compiler or engine. With `--module` it builds and stages the module alone.

The module needs Rust with the target `wasm32-wasip1` (`rustup target add
wasm32-wasip1`). A first build takes about four minutes, and one after a change
to a crate about two.

## Examples and the formatter

Examples are held to the formatter too, since the tour's editors format an
example once the reader edits it. `rust/nomi-repo/tests/repo/layout.rs`, and
`TestDocExamplesAreFormatted` (`vmhost`) with Go's formatter, fail for every
block of Nomi (`nomi`, `nomi-run`, `nomi-solution`, `nomi-step`; per `// FILE:`
file, Nomi files only) in the tour, `docs/`, `README.md`, `CONTRIBUTING.md` and
`tests/README.md`, every ```` ```nomi ```` fence in a std `///` or `//#` comment,
and every std `//!` prompt as its reference editor formats it, that `nomi fmt`
would change. A fragment with `...` is formatted with each `...` held by an
identifier of the same width; a block that does not parse even so is skipped
and counted in the log. With `NOMI_FORMAT_DOC_EXAMPLES=1` each writes the
formatted text into the sources, except a `//!` prompt's; a moved line in a
tour block moves the `dbg line N` of its expect block and its tour.expect key.

## Fence languages

`TestEveryFenceHasALanguageTheSiteRenders` (`internal/docscheck`) and
`rust/nomi-repo/tests/repo/fences.rs` fail
for a fence in authored Markdown or a std doc comment with no language,
or one `tour/src/lib/rehype-shiki.mjs` gives no form. The forms: `nomi`
for code; `console` for commands (with a `$` prompt) and anything a
terminal prints, diagnostics and test reports included; `tree` for a
directory listing; `gomod` and `toml` for go.mod and nomi.toml; `text`
for anything else that is not code. A file only GitHub renders uses
`sh` for commands to copy.
