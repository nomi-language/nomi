# Nomi Lang

This is the public static documentation site for Nomi. It is an Astro
Starlight site with client-side runnable examples powered by the Nomi VM built
to WASM, the tree-sitter grammar, and the same hover/highlight assets used
by the editor integration.

## Local Development

From the repository root:

```sh
make start-tour
```

Open <http://localhost:4321/>.

Use Node 22.23.4 or newer, the oldest Node Astro 7 runs on. The repository
`Makefile` prepends Homebrew's Node 22 path by default on macOS; in other
environments, make sure `node` and `npm` already point at Node 22.23.4 or
newer.

## Production Build

From the repository root:

```sh
make deploy-tour
```

The deployable static site is written to:

```text
tour/dist
```

That directory is the only thing a static host needs to serve. It includes the
Astro/Starlight HTML, the generated stdlib reference, the `/nomi/` runtime
assets, and the `_headers` file copied from `public/_headers`, plus
`sitemap-index.xml` / `sitemap-0.xml`.

The Nomi wasm ships gzipped, as `/nomi/nomi.wasm.gz` (about 18.5 MiB), and
`run-worker.js` decompresses it in the browser with `DecompressionStream`.
Cloudflare Pages refuses any file over 25 MiB, and the uncompressed module is
about 77 MiB. The site does not depend on the host setting `Content-Encoding`.
`npm run build` ends with `check-dist.mjs`, which fails the build if any file
in `dist/` is over 25 MiB or if an uncompressed `nomi.wasm` is in it.

The build copies the committed grammar artifact at
`tree-sitter-nomi/tree-sitter-nomi.wasm`. After changing the Tree-sitter
grammar, regenerate that file locally before deploying:

```sh
make build-tour-grammar-wasm
make deploy-tour
```

Commit the updated `tree-sitter-nomi/tree-sitter-nomi.wasm` along with the
grammar source changes before pushing.

## How the site runs examples

A ` ```nomi-run ` block becomes a live editor. The authoring rules (fence
words, expect blocks, the Examples pages) are in the repository's
`docs/contributing/tour.md`. The Go side is documented in the packages that run blocks:
`vmhost.LoadMarked` and `vmhost.BlockFiles` (a block's files, data files,
packages and sibling projects), `vmhost.ToolMarked` (`tool:` steps),
`internal/tourpackages` (the `lib/` packages the tour links) and
`cmd/nomi-docgen` (the stdlib reference's editors). This section is the
browser side.

**Recorded output.** A page runs nothing when it loads. Until a block's
first run its output panel shows its expect block, over the files as the
block holds them, and its editor shows the analyzer's tokens the build
staged for it (below, "Staged tokens"). The build carries the expect text in the page beside the block's
code (`src/lib/rehype-shiki.mjs`, empty for a block with no expect block).
The reader's first edit runs the block. A `manual` block runs only on its
Run button, labeled "Recorded output. Press Run to run it." until then, and
a block that draws runs only on its picture's button, Play for an
animation. A
`no-run` block runs when it scrolls into view, as a stdlib reference example
does. A `predict` block (`data-nomi-predict`) holds its panel, the record
and a block's picture, behind "What will this do? Decide, then look." and
a Show me button, with its editors read-only, until the reader presses the
button (`holdForPrediction`); then it is an ordinary block, and a block
that draws draws its recorded frame only then. What the page says after
a predict block, up to the next heading, gives the answer, so the build
holds it in a `.nomi-predict-answer` (`holdAnswer` in `rehype-shiki.mjs`)
that the page hides until Show me. The panel shows the record
as a run's output. An error block's record
whose first line names a file, line and column is a compile error, shown
under the heading "Didn't compile" with no output. Any other is a run that
stopped: its failure is its last line, or its last two when the last is
`exit status N`, and closes the output as a line of its own ("Stopped at line
9: ..."). That split is `showRecorded` in `src/lib/tour-client.mjs`, which
vmhost's `recordedFailure` mirrors. After an edit, the run's answer names
the stage that failed (`compile`, `run` or `tests`, from `cmd/nomi-wasm`),
and the panel shows it the same way; `TestTourWasmAnswersTheTourBlocks`
holds each error block's stage to its record's shape.
A run that printed nothing and did not fail marks the panel `is-silent`
(`showOutput`, and the static view for an empty record), and under a
picture a silent panel shows no Output section (`tour.css`).
`astro.config.mjs` passes a hash of `rehype-shiki.mjs` as the plugin's
option, so an edit to it clears Astro's cache of rendered pages.

**Frame lines.** A `frame` block (`data-nomi-framed`) mutes the lines
every program has: its imports, the line that opens `fn main` and the line
of main's `end`. The wasm finds them in the parsed file
(`highlight.FrameLines`) and answers them with the tokens, `{ tokens,
frame }` from `nomiSemTokens`, and per tab from `nomiSemTokensIn`, which the
worker posts with its `sem` message. `editorLayer` in
`src/lib/tour-client.mjs` gives each character of those lines the class
`nomi-frame` (`render`'s `frameLines`), which `tour.css` draws at
`--tour-frame`'s opacity, the least that keeps the line's keywords, names
and types at 3:1 against the editor's background. Between answers, and
while the code does not parse (a frame of null), it keeps the last answer's
lines, carried onto the edited text by the lines before and after the edit
(`carryLines`), and the line the cursor is on is never muted.
`prehighlight.mjs` mutes them in the built page (a static view's `<pre>`
keeps `data-nomi-framed` for it), and the editor mutes them from its first
paint with the answer the build staged; under `astro dev` a block shows them
unmuted until the worker answers. A frame lesson's solution mutes its frame
too, asking the worker when the page has not baked it.

**The build's threads.** `prehighlight.mjs` runs the built pages on
several threads, each with a wasm of its own, taking one page at a time
from a queue, the largest first: as many as the machine has cores, up to
6, since each holds the compiler's heap (`NOMI_PREHIGHLIGHT_WORKERS` sets
the count). Within a thread a block's answers are remembered by its text,
since the book shows one program many times. Its output is the same files
whatever the count. Its last two lines say how long it took on how many
threads, the seconds spent highlighting and building images, and the
five slowest pages.

**Staged tokens.** A page that is only read never loads the compiler
(`nomi.wasm.gz`, whose heap grows past 200 MB once it has analyzed a
block). `prehighlight.mjs`, at `npm run build`, asks the staged wasm what
each `nomi-run` block's editor would ask before the reader edits it
(`semRequest` in `highlight.mjs`: the block's text, a block of several
files stitched back from its tabs), writes the answer, `{ tokens, frame }`,
to `nomi/sem/<hash>.json` (the hash the first 16 hex digits of the SHA-256
of the source asked about) and names the hash on the block's `<pre>`
(`data-nomi-sem`). `requestSem` in `tour-client.mjs` is the one place that
decides: while the source is the one the page was built with, the answer is
that file, fetched before the editor's first paint; once the reader has
changed it, or when the page names none (the dev server) or the file does
not load, the worker answers. A program the page can draw before the
reader edits it, a block that draws or the solution of a goal lesson
whose goal moves (each marked `data-nomi-draws`), has its image staged
too: what `nomiBuildPicture` answers for the source the page sends to
draw, in `nomi/image/<hash>.gz`, the hash of that source, named by
`data-nomi-image` on its `<pre>`. The file is gzipped: a 4-byte
little-endian length, that much JSON (`{ dir, tests, image, files }`,
the image's and each data file's length), then the image's bytes and each
file's (`stagedPicture`). The page sends the name with each picture, and
the worker's `stagePictures` is the one place that decides: while the
picture's source hashes to that name, it fetches the file and hands the
image to the drawing runner; when the source differs or the file does not
load, the compiler compiles it. A program with tests loads the compiler
once its main has returned, compiles it again for its key and runs the
tests (`testPicture`), within the page's load budget (`{ kind: "loading"
}`). The worker loads the compiler the first time a message needs it,
which a still frame and a picture run from its image do not, so a page's
first compiler load is the reader's first edit, run, Check, hover or
completion, the end of a program with tests, or a block that runs when it
scrolls into view (a `no-run` block, a stdlib reference example).

Each recorded frame the page shows before a run, a block's first frame
and a goal lesson's goal, has its still list too: `prehighlight.mjs`
loads the staged drawing runner beside the compiler and calls its `still`
on a recording 2D context of the frame's stage at one pixel to a unit
(`drawingRunner`, `recordingContext`), which keeps each method call and
property set in order, `{ size, names, calls }`. The runner reads nothing
from the context but its canvas's width and height; any other read stops
the build. The list goes on the element that carries the frame, the
hidden frame span or the solution's `data-nomi-goal`, as `data-nomi-still`:
its JSON, or for one over 64 KB (`STILL_INLINE`) the hash of the frame's
text, its list staged as `nomi/still/<hash>.json`. The site's largest is
about 18 KB, so every list is in its page. `replayStill` in
`tour-client.mjs` draws a list at the canvas's size: each `setTransform`
mapped from the recorded canvas to the canvas, as the runner fits a
stage, and through the canvas's `OffscreenCanvas`, as a run draws, so a
run's first frame lands on the same pixels. A page that is only read
fetches neither wasm. `tour/test/staged-tokens.test.mjs`,
`staged-pictures.test.mjs` and `replayed-stills.test.mjs` hold this.

A block that sounds (`data-nomi-sound`, below) has its sound staged the
same way: `prehighlight.mjs` builds the source its editor asks about with
`nomiBuildPicture`, runs it in the drawing runner with no canvas
(`drawingRunner`'s `sound`), and keeps the sound the program hands over,
`{ voices, seconds }`, on the block's `<pre>` as `data-nomi-voices`: its
JSON, or for one over `STILL_INLINE` the hash of the source, the JSON
staged as `nomi/sound/<hash>.json`. A program the runner leaves running,
or one that fails, stops the build. The book's sounds take 116 to 243
bytes each, so every one is in its page, and a page whose sounds are
played as written fetches neither wasm. `test/sound-player.test.mjs`
holds this.

**Blocks that draw.** A block whose expect block has a `first frame:`
section draws: `rehype-shiki.mjs` marks it `data-nomi-draws` and carries
the frame's text beside the record. A section with a `later frame:` line,
the frame the program showed at the recording screen's last tick, marks
an animation, a program still running then (`data-nomi-animates`). A
section that ends with a `reads input` line marks a game, a program that
reads its input (`data-nomi-reads-input`): the doctest writes it when a
file of the program outside std reads a field of std::canvas's `Input` or
calls `canvas.next_input` (`Program.ReadsInput` in `vmhost/display.go`).
A `sounds:` line after the frames opens the sounds the program started,
one per line with its tick, which the doctest compares and the page does
not use. `splitFrame` cuts those lines and the `reads input` line, so no
frame holds them. `drawingStage` in `tour-client.mjs`
puts a picture in its output panel, a canvas shaped like the stage the
frame's first line names, as wide as the panel and sized in device
pixels. Pictures run in the drawing runner (`cmd/nomi-draw`), a second
Go module in the worker, `nomi-draw.wasm.gz`, which links the VM and no
front end. The worker loads it the first time the page draws, so a page
whose pictures only show their recorded frames never fetches it. A
program drawing in the compiler's
module, whose heap holds about 300 MB of compiler state, paused for a
third of a second at each collection, every few seconds; the runner's
heap is the program's own. Before any run the page draws the recorded
frame on the picture from the still list the build recorded with the
runner's `still` (above, "Staged tokens"): a static view's pictures as
soon as `tour-client.mjs` starts, before any block becomes an editor,
and each picture its editor builds (`drawingStage`'s `still`). A frame
with no list, which is every frame under `astro dev`, the worker draws
with the runner's `still` (`{ op: "still" }`). The picture's button hands a
fresh canvas to the worker as an `OffscreenCanvas` (`{ op: "draw",
pictures }`, each picture `{ id, source, canvas, image }`). A picture
whose program the reader has not changed runs from the image the build
staged (above, "Staged tokens"); the compiler compiles any other to the
image `nomi build` would make (`nomiBuildPicture`). The runner's `draw`
starts each one on its own goroutine, all on one clock
(`stdcanvas.Clock`), and returns. When a program with tests has ended,
the compiler, loaded then if it was not, runs them (`nomiPictureEnd`), so
each run's end arrives as a plain run's answer, its tests' report
included. One block's pictures run at a time. While the canvas has focus every key but Escape reaches the
program (`{ op: "display", id }`), and the keys that scroll the page do not
scroll it unless Ctrl, Cmd or Alt is held; Escape and leaving it give the
keys back, and leaving it lets go of every key and the button. A click
focuses it, and the pointer and its main button are the program's. A
worker cannot read the game controllers, so while a picture runs the page
reads them (`navigator.getGamepads`, `listenPads`) at each animation
frame while the browser lists one, and sends each standard-mapped one's
index, mapping, axes and buttons (`pads(list)` among the `display` calls)
when they differ from what it sent last; the display reads them
(internal/stdcanvas package doc, "Controllers"). A browser lists a
controller only once a button on it is pressed, and with no Gamepad API
the page reads none. An edit, or another block's pictures starting, ends
the run, leaving its last frame.

Every picture but a game's has a coordinate grid over its canvas (`stageGrid`): a
faint line at each multiple of 100 inside the stage, the two through the
origin a little stronger, numbered along the bottom edge for x and the
left edge for y, with the origin at the center and y growing up
(`gridLines` and `stagePoint` in `src/lib/highlight.mjs`). The page draws
it, not the program, so the canvas, the worker, recorded frames and a
goal lesson's comparison never see it. It is HTML laid in the canvas's
grid cell at the canvas's size, so it scales with the canvas, the large
view included, and follows the stage the frame names. Its lines and
numbers are white at low opacity, blended by difference
(`mix-blend-mode`), which keeps them faint but visible on a black, a
white or a saturated picture; on a mid-gray one they all but vanish. It
takes no pointer events. While the grid shows, the picture's heading
reads the point under the pointer, `x 120, y -80`, and nothing while the
pointer is elsewhere (`pointerPlace`); it listens on the picture, so the
program's own listeners keep every event, and it takes only the title's
spare room. A Grid button, an icon, in the heading of each picture but a goal
lesson's goal turns the grid and the readout off and on for every picture
on the page (the root's `nomi-grid-off` class and each button's
`aria-pressed`). The grid is on until the reader turns it off, and the
page keeps that choice in `localStorage` (`nomi-grid`); a page whose
storage throws keeps it for the page. A game's picture has no grid, no
readout and no Grid button, whatever the choice, and neither has its
static view. `test/picture-grid.test.mjs` holds the client to this.

A picture with a program of its own, and no goal beside it, has a Full
screen button in its heading (`fullButton`): it asks the browser to show
the stage, the heading, canvas and control, on the whole screen
(`requestFullscreen`), and the stage carries `is-full` while it is, which
tour.css lays out with the canvas as large as the screen's height allows.
The run's canvas changes size as in any resize, and has the keys. The
button, or the browser's Escape, shows the page again. A browser that
shows no element full screen gets no button.

A still picture's button is Run. It reads Stop once the program has run
for 400 ms (`STOP_AFTER_MS`), so a picture that is drawn and done never
shows it, and a click ends a run in flight whatever the button reads. An animation has a time control under its canvas
instead (`timeControl`), there from the start and in the static view of a
block of several files: one button, a slider, and the tick of the frame
shown ("tick 0"). The worker reports each frame drawn with its tick
(`{ kind: "frame", tick }`). The button reads Play: it starts the program,
then reads Pause while the program goes. From the start to the run's
first frame it reads "Starting…" (`is-starting`), since the worker
fetches or compiles the program before it draws, a second or two for a
long one;
through that wait the canvas shown before lies over the run's own
(`keep`, `is-kept`), so the picture never goes blank. Pause holds the program
(`pause()` among the `display` calls) and reads Play until the reader
lets it go on (`resume()`). The slider sets the program's time
(`seek(tick)`): the display runs the program again from its start when
the tick is earlier, passes the ticks up to it at once with the input
this run saw at each, draws that tick's frame alone and holds the program
there (internal/stdcanvas package doc, "Seeking"); before the program has
started, the slider starts it held at that tick. One seek is out at a
time: while it waits for its frame the control shows the newest tick the
slider asked for, and only that one is sent next. The slider spans
`TIME_SPAN_TICKS`, 1000, or reaches the furthest tick the run has shown
when that is later, and its arrow keys step one tick. A game's control
is its button alone, the slider and the tick hidden (`keyed`): a game's
course is the reader's, a seek back plays it again from tick 0, and it
runs past any span a slider reads well at. A block marked as a game is
keyed from before any run, in its static view too, and in every run.
Any other run is keyed once the reader gives it a key (a key the canvas
sends the program, so any but Escape), until the next start, which
covers a block the reader edits into a game. An animation has no Stop: after
an edit ends its run the control stays at the tick shown, and the next
Play starts the program from tick 0. While the canvas is out of the
window or the page is hidden, the page pauses the program too, and it
goes on from where it was when the canvas is in sight again, unless the
reader paused it. The page gives the first frame and the tests the run
budget, and between frames `FRAME_BUDGET_MS`, past which it replaces the
worker and says the program stopped responding. No budget runs while the
program is paused or held by a seek, and the one it was in starts again
whole when it goes on.

A game's picture that is not running starts on a press of the picture
(`startable`, the stage's `data-startable` attribute, which gives it a
pointer cursor), as its Play button does, and, while the picture is on
screen, on a press of South or Start on a controller (`PAD_START_BUTTONS`);
one picture takes each such press. The press starts the program and is not
sent to it, so a start screen that asks for a tap gets the next one: a
run holds back each controller button held at its first read until it is
let go.

A drawing run sounds through the runner's `sounds(event)` callback, which
the worker posts as `{ id, kind: "sounds", event }` when what sounds
changes. `event` holds the display's `tick`, the sound ids to `stop`, and
the sounds to `start`, each with the tick it `began` at and its voices (a
wave or noise, its frequency and glide, its volume and loudness curves);
after a seek it carries `reset`, and `start` lists all that should sound.
`src/lib/sound.mjs` plays a sound's voices on any `BaseAudioContext`, so
`test/sound.test.mjs` renders them offline. The page has one
`AudioContext`, made or woken by the press that starts a run
(`wakeAudio`); a browser that makes none plays nothing. `drawingStage`'s
`sounds` anchors the event's tick 30 ms after the context's now at a run's
first event, at the first after a pause, at a reset, and when a tick's
anchored time has already passed, and starts each sound at the anchor plus
its ticks since the anchor's, so sounds keep their spacing however late a
frame came; a sound begun before the event's tick is heard from that far
into it. A stop ends a sound, and a pause (the button, the picture out of
sight, the page hidden), a seek, the run's end, an edit and another block's
pictures starting end them all (`hush`, from `settle` and `ends`); a paused
run starts none. A picture whose run has sounded gets a Mute button
beside Full screen (`muteButton`), which turns the context's master gain
down and up for every picture and keeps the choice in `localStorage`
(`nomi-muted`). `test/picture-sound.test.mjs` holds the page to this with
a faked worker and a faked `AudioContext`.

The record chooses the control a picture starts with, and each run then
moves it to what the program does (`useControl` in `drawingStage`). A
picture with the Run button whose run draws a frame past tick 0 (`{ kind:
"frame", tick }` with a tick above 0, which `stage.shown` hears) gets the
time control at that frame, during the run: the same canvas and the same
run, the control playing and at the tick shown. The reader can then pause,
play and seek that run, since every drawing run keeps the input it answers
(`Record` in cmd/nomi-draw's `draw`), and the next start is the control's
Play. A picture with the time control whose run ends on its own, with no
error, having drawn tick 0 alone gets the Run button back. A stopped run,
a failed one, or one that drew nothing, changes nothing. This is how a reader who edits a still
picture into an animation meets Play and the slider. A goal lesson's
pictures keep the control their goal gives them, and so does a picture in
a browser without `OffscreenCanvas`. `test/control-follows.test.mjs` holds
the client to this.

An animation's output panel shows what its program wrote at the tick on
screen: from the answer of that tick's input up to its frame, and for tick
0 everything before the first frame. The Go side keeps the run's output a
tick at a time (`pageScreen.NextInput` in `cmd/nomi-draw/draw.go`) and hands
each frame drawn its tick's output, so the frame of a tick a seek asked for
comes with that tick's output alone, not the replayed ticks'. The worker
adds it to the frame's message only when it is not the output it sent last
(`{ kind: "frame", tick, output }`), and the page renders it only when it
is not what the panel shows. Once the run has printed anything the panel
stays in place, empty at a tick with no output, through the run's end,
whose output is its last tick's and what came after; a run that never
prints leaves it silent. A still picture's panel shows the run's output
when it ends, and a goal lesson's shows only the reader's program's.

A lesson that draws and has tests checks its
tests alone (`nomiRun`'s mode `tests`). A goal lesson, one with no tests,
gets a second picture, "Goal", beside its own, "Yours" (`.nomi-goal-pair`
in `tour.css`): `rehype-shiki.mjs` carries the frame section after its
` ```nomi-solution ` fence as the solution's `data-nomi-goal`, and the
worker draws it as it draws any recorded frame. A goal that moves ends
that section with a `later frame:` line and the frame the solution showed
at the recording screen's last tick, which the solution carries as
`data-nomi-goal-later`. A goal lesson has no Check. A goal that stands
still leaves the Run on "Yours" its one button. A goal that moves gives
the pair one time control, under both pictures, and no Run: its Play
runs the reader's program and also plays the solution on "Goal", its
code still hidden, as a second picture of the same `draw` message. The
two programs pass their ticks together, and the control holds and seeks
both. Input goes only to the reader's picture, and a click on "Goal"
gives the keys to "Yours". The solution gets the reader's input at each
tick too (`stdcanvas.Browser.Follow`), so a game's goal follows the
reader's steering.
The reader's drawing run carries the goal (`{ goal, later }` in its
picture), and the runner's `draw` posts how the run compares with it
(`{ kind: "compared" }`) as soon as that is known. Beside a goal that
stands still it compares the run's first frame with the goal's
(`stdcanvas.CompareSeen`), at that frame. Beside a goal that moves it
compares the frame each program draws at a tick with the other's at that
tick (`stdcanvas.InStep`): it posts a difference at the first tick whose
frames differ, or a match once they have been the same through the
recording screen's last tick, and after a match it goes on and posts the
first difference too. A run that ends with nothing posted is compared as
it ended with the goal's recorded frames (`stdcanvas.Watch`, an empty
frame when it showed none). `drawOnStage` hands each answer to the lesson
bar: done, or "Not yet: your picture is not the same as the goal." and a
sentence naming the first difference, which for a picture that starts
right begins "It starts right, but a moment later", or after a match
"Not yet. It matched the goal at first, but at tick 41:" and that
sentence; an error the run ends with replaces it. A run that differs from
a goal that moves plays on beside it, and the reader holds or seeks the
two with the time control to compare them. Without `OffscreenCanvas` the picture says so and has
a Run button, which runs the tests, or for a
goal lesson runs main on the recording screen (`nomiRun`'s mode
`frame`), which compares the run's first frame, and its frame at the
last tick when the goal moves, with the goal's recorded ones
(`stdcanvas.CompareSeen`) and answers with the run's end. A block of several files gets the same picture (`drawOnStage` runs
either kind), so a block that draws can show its `nomi.toml`.

A `build` block is the program a chapter's steps change, and each line
after it that reads `<!-- edit here -->`, before the next build block, is
a step's place. `rehype-shiki.mjs` (`editPlace`) puts the block in a
`div.nomi-edit-place` and makes each marker an empty one, both named by
the block's number on the page (`data-nomi-build`), each with a header,
"Your program", and a row for the program's tabs, both hidden, so without
a script the block stays where it was written, with its code, and neither
shows. The client shows every place's header and holds the block open in
at most one place (`holds` in `tour-client.mjs`, the class `is-held`).
Every other place has the row under its header, with the program's first
lines under it, fading out. The block starts collapsed where it was
written: that place has the block but does not hold it, so its header
reads "Your program so far", the row and the lines come first, and under
them is the block's picture, with its Play and time control, which run
the program as written, or as edited once the reader has. Its recorded
output is put away with the code (the panel's `is-recorded`, which the
built page's panel carries, `showRecorded` sets and a run's `showOutput`
clears), so a run's output
or error shows there. tour.css puts the code and the file tree away under
`@media (scripting: enabled)`, so the code does not show before the
client runs. A press anywhere on a row and its lines opens the block
there: `bringBuild` moves the block's widget, the same nodes, into the
pressed place, or leaves it in the place it is collapsed in, and it opens
downward from the height the place showed (at once under reduced motion).
As `openModal` moves it into the large view, the text, the open tab, the
cursor, the output and a run in flight stay with it, its canvas keeps
drawing, and its observers keep watching it there. A block not enhanced
yet is enhanced first. The widget is scrolled into view when its top is
not, and its editor takes focus. A place the block leaves shows its row
again, the place it was written in too, and stays "Your program".
`test/build-block.test.mjs` holds the build and the client to this.

A ` ```nomi-step ` fence right after a marker, with only blank lines
between, is the block's program after that step. `rehype-shiki.mjs`
(`stepAfter`) takes it out of the page's flow into the marker's place, a
hidden `div[data-nomi-step]` after the row, and leaves one anywhere else
as a plain code block. While the widget is in a place with one, or in the
place it was written in, whose program is the block as written, the place's
header has "Reset to this step" at its right (`offerStep` in
`tour-client.mjs`). One press makes it read "Are you sure?"; Escape, leaving
the button or moving the widget takes that back. A second press types each
of the step's files into the editor of its name
(`typeText`, the path Tab's indent takes), so the editor paints, analyzes
and runs it as an edit, and focuses the editor.
`test/step-program.test.mjs` holds the build and the client to this.

**Blocks that sound.** A block whose program hands the page one sound
with std::sound's `play` records a `sound:` section in its expect block:
a `seconds: N` line, the sound's length, and a line per voice, which the
doctest compares. `splitFrame` in `rehype-shiki.mjs` cuts the section
from the output and marks the block `data-nomi-sound` with the length,
and the block shows a sound player (`src/lib/sound-player.mjs`) in its
output panel where a picture would be, the static view of a block of
several files included (`playerShell`). `tour-client.mjs` only builds it
for the block (`soundOn`) and gives it the page's `AudioContext`, Mute
button and one-at-a-time rule (`activeStage`): a player that plays
stops the picture or player that played before, and a picture that
starts stops it.

The player is DOM over one canvas the page draws, in the site's colors
(tour.css's `.nomi-player`), with the heading "Sound". The canvas holds a
notes row, a bar per voice placed by its start and length, higher pitches
higher at even steps per semitone over the pitches the sound uses, named
as std::pitch names a note (`A4`, `C#5`, `261.5hz`) or `noise` in the
muted color, a sliding voice slanted to its end; and under it the wave,
the sound rendered once through `sound.mjs` on an `OfflineAudioContext`
(mono, the page's context's rate, the sound's length), as each pixel
column's lowest and highest sample (`peaks`). A short sound shows its
wave's shape, a long one its loudness. The wave renders when the player
nears the viewport; a browser with no `OfflineAudioContext` gets the
notes alone (`is-notes-only`). Under the canvas are a time axis of 3 to
8 round labels (`axisTicks`), and Play, Loop and the time (`0.12s /
0.20s`). A screen reader hears the notes' names from a hidden line.

Play schedules the voices with `playSound` 30 ms ahead on the audio clock
and moves the playhead from the context's time each animation frame; at
the end the playhead goes back to the start. With Loop pressed, each pass
is scheduled 250 ms before the last one ends, so the sound repeats with
no gap. Pause holds the place. A click or a drag on the canvas, which is
a slider (`role="slider"`; the arrow keys step a twentieth of the sound,
Home and End go to its ends), moves the place, and a sound that was
playing goes on from there. Space anywhere in the player but on a button
plays and pauses.

The sound comes from the build while the block reads as written
(`builtSem`'s `sound`). Under `astro dev`, and once the reader has changed
the program, Play reads "Starting…" and runs the program in the worker
as a picture runs (`{ op: "draw" }` with no canvas): the compiler builds
it, and the runner posts the sound it hands over (`{ id, kind: "sound",
voices, seconds }`), which the player draws and plays. A run that fails
shows its error where a picture's does, and one that hands over no sound
says so in the player's heading. `test/sound-player.test.mjs` holds the
player to this with the real worker and a faked `AudioContext`, and
`test/sound-player-parts.test.mjs` its pure parts.

**Hints and solutions.** A lesson's ` ```nomi-hint ` fences, none, one
or several in a row right after its block, and its ` ```nomi-solution `
fence reach the page hidden (`rehype-shiki.mjs`). The lesson bar
(`lessonOf` in `tour-client.mjs`) has "Show a hint", which shows the
first hint. While a hint is left the button reads "Show another hint" and
shows the next one under those already shown; after the last it reads
"Show the solution". The row of buttons moves to just under the last hint
shown, and each hint stays shown. `test/lesson-hints.test.mjs` holds the
client to this.

**Packages.** A block that imports a package the tour links (`play`,
`sqlite`) names it in its `nomi.toml` tab with a `dir` entry,
`play = { dir = "tour_packages/play" }`, and the wasm puts the package's
files there (`internal/tourpackages`). A block that imports one with no
entry does not compile, on any page, and the message gives the lines to
add. That tab has a table besides `[package]`, so `readOnlyReason` leaves
it editable.

**The worker.** `src/lib/run-worker.js` runs the Nomi wasm. It lowers the
standard library (`nomiWarm`, `vmhost.Warm`) before its first run, inside the
page's load allowance (`LOAD_BUDGET_MS`) and outside the run's budget; tokens,
hovers and the formatter need only the analysis, so a page that is only read
never lowers it. The wasm reaches nothing outside the worker: std/fs goes to
an in-memory file system (`src/lib/go-memfs.js`), and the stdlib has no
networking module there. A std::wasm module, such as the SQLite driver's
engine, runs on the browser's own WebAssembly engine, which the worker
allows to compile a module of any size synchronously (internal/stdwasm
package doc, "Engines"); `'wasm-unsafe-eval'` covers it. Memory is capped
at 1 GiB and call depth at 1,000.
The worker starts the wasm with `GODEBUG=gcstoptheworld=1`, for the reason its
comment gives: js/wasm has one thread and no preemption, so without it a busy
machine lets the heap grow without bound.

**The live editor.** A block of up to four files, none under a directory,
picks files from a tab strip; a larger one, or one with a file under a
directory, from a file tree beside the editor. Every runnable block has an
"Open large" button that moves the editor itself into a modal `<dialog>` and
back, so its edits and output carry over. In the large view a block's files
can be split into two groups of tabs, and the output can move below the code.
A block that is a solution and its test opens the first time, in a large view
at least 1100px wide, with the two side by side. A file is editable only when
an edit can change what the block prints (`readOnlyReason`): a
`nomi.toml` whose only table is `[package]`, data
files a `read-only:` word marks, and binary files are locked. A binary
file is a `// FILE: <path> (base64)` section: its tab shows one line with
its size, the run sends the section's base64 as the block holds it, and
the static rendering keeps the base64 in the page, hidden, since the
editor reads its source from there. Highlighting, hovers, completion and
runs use the same grammar, queries, analyzer and VM the editors use,
compiled to wasm. Completion (`attachCompletion`) asks after the reader
types a `.` or a name's character and pauses, or on Ctrl+Space, and its
list takes Up, Down, Enter, Tab and Esc only while it is open, so with it
closed every key does what it does without it.
Each file is highlighted in its own language (`fileLanguage` in
`src/lib/highlight.mjs`): Nomi by the grammar, a `nomi.toml` or catalog as
TOML, JSON as JSON, and anything else (data) uncolored.

**Before the editor opens.** A block becomes an editor when it nears the
window, after the page has loaded the grammar. Until then a block of
several files is in the page as the editor's first view, built by
`staticView` in `rehype-shiki.mjs` for the dev server and the production
build alike: the editor's box and classes, its tab strip or file tree with
the open file marked, the file the editor opens on (`firstFile` in
`highlight.mjs`, which the editor calls too), and the output panel with
the block's picture, with its grid and its Grid button shown pressed (a
game's with neither, and its time control's button alone), and
recorded output, or a predict block's question in their place. A reader
who turned the grid off sees it go when the script loads. Its `<code>` holds the block's whole text with every other
line in hidden spans, and the editor reads its source from there. So the
editor takes the room its view took, and nothing below the block moves; a
lesson's view keeps the room of the bar that goes under the editor in its
bottom margin. `tour/test/static-view.test.mjs` measures it. With no
script the reader sees the open file and the other files' names. The
production build colors the shown file (`prehighlight.mjs`, through
`renderFiles`), each file in its own language. A block of one file is a
plain code block until its editor opens, which adds the bar above it and
the output panel below it.

**Copy buttons.** Every code block has one Copy button, made by
`copyButton` in `src/lib/tour-client.mjs`: a static block's at its top
right, shown on hover, on focus and always on a touch screen, and a live
editor's in its controls, where it copies the open file as edited. A
` ```console ` block copies only its commands, which `rehype-shiki.mjs`
picks out (each line after a `$ ` or PowerShell `PS> ` prompt, without
it, and the lines a trailing `\` continues) and carries as
`data-nomi-commands`; a console block of output alone and a ` ```tree `
block get no button, and any other block copies its text as written. A
browser that will not let the page write the clipboard shows no button.
In the install page's steps and the home page's install box the command
box is larger and its button always shows.

**Tab groups.** `docs/install.md`, `docs/tooling.md` and `docs/style.md`
may hold a tab group: `<!-- tabs: <key> -->` on a line of its own, a
`**Label**` paragraph opening each tab, and `<!-- end tabs -->`. GitHub
shows the tabs one after another, each under its label. `cmd/nomi-docgen`
(`tabs.go`, which states the rules and refuses a malformed group) writes
each group as a `div.nomi-tabgroup` with its key in `data-tabs` and a
`div.nomi-tabpanel` per tab with its label in `data-tab`; the home page
writes the same markup by hand for its install box. Without JavaScript
every panel shows under its label. With it, `tabGroup` in
`src/lib/tour-client.mjs` gives the group the tab strip a multi-file
editor has (`tabsNav`: arrow keys, Home and End). A choice is kept per key
in `localStorage` and every group with that key follows it, on this page
and later ones; with none kept, an `os` group opens on the reader's system
(`detectOS`), so its labels are `macOS`, `Linux` and `Windows`. The panels
share one grid cell and the strip's row is held from first paint, so
choosing a tab moves nothing below the group. The install page's numbered
steps are `## 1. Install` headings in `docs/install.md`, which docgen
writes as an ordered list. `test/tab-groups.test.mjs` holds the client to
this in headless Chrome.

**Tests.** `npm --prefix tour test` loads recorded, manual, unrecorded, predict
and build blocks into headless Chrome with a fake worker and holds them to the rules
above, and holds a multi-file block's files to their languages (`test/`; the
Chrome tests skip without Chrome or the staged `public/nomi/`).

## Cloudflare Pages

Cloudflare Pages settings:
```text
Framework preset: None
Build command: make deploy-tour
Build output directory: tour/dist
Root directory: /
```

Environment variables:

```text
NODE_VERSION=22
GO_VERSION=1.27.0
```

`GO_VERSION` should match the `go` line of `go.mod`. An older Go
still builds, because Go downloads the toolchain `go.mod` names
(`GOTOOLCHAIN=auto`), but that adds a download to every deploy.

The build command intentionally runs from the repository root because it needs
both the Go module at the root and the Astro site under `tour/`.

### Site origin

`astro.config.mjs` sets `site` from `SITE_URL`, defaulting to
`https://nomi-lang.org`, where the tour is served. It is not cosmetic:
`@astrojs/sitemap` (which Starlight registers automatically) skips itself with
only a build warning when `site` is unset, and the sitemap's URLs use it. Set
the variable only to build for another origin:

```text
SITE_URL=https://example.org
```

## Notes

The site is static, but the runnable examples need WASM. Keep
`public/_headers` in place so hosts that support the `_headers` convention apply
the CSP and security headers to the built site.

`public/_headers` is not advisory. `csp-audit.mjs` runs at the end of
`npm run build` and fails the build when the built HTML and the CSP disagree:
the policy allows inline `<script>` by sha256 hash rather than
`'unsafe-inline'`, and all nine hashes belong to Starlight boot scripts we do
not author. An upgrade that changes one of those scripts would otherwise
break the theme picker, mobile menu or sidebar state on the deployed site and
nowhere else. The failure prints the corrected `script-src` to paste in. Run
it standalone against any built directory with:

```sh
node csp-audit.mjs dist
```
