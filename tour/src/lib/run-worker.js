// Web Worker that runs Nomi programs off the main thread, so a runaway program
// (e.g. `loop {}`) in an editable tour example never freezes the page — the main
// thread enforces a timeout by terminate()-ing this worker.
//
// Protocol (per request id):
//   in:  { id, source }                      // run
//        { id, source, files }               // run a multi-file source; files names its Nomi tabs
//        { id, op: "format", source }           // formatter
//        { id, op: "formatTestBody", source }   // formatter for test bodies
//        { id, op: "hover", source, line, col } // LSP hover (1-based pos)
//        { id, op: "hover", source, file, line, col } // hover in tab `file` of a multi-file
//                                                      // source, pos in that tab's own text
//        { id, op: "complete", source, file, line, col } // completions at the cursor in tab
//                                                      // `file`, pos as for hover
//        { id, op: "stdlibTest", module, context, source } // run stdlib reference test
//        { id, op: "sem", source }           // semantic tokens alone, no run
//        { id, op: "sem", source, files }    // the same for a multi-file source
//        { id, source, files, tools }        // run tools ([{ module, name }]) first
//        { id, source, mode: "tests" }       // run only the tests (a lesson that draws and has tests)
//        { id, source, mode: "frame", goal } // run main on a screen that closes at once (a goal
//                                            // lesson where the page cannot draw), and compare
//                                            // its first frame with goal
//        { op: "draw", pictures }            // run a block's pictures, each
//                                            // { id, source, canvas, files?, image?, goal?, later? },
//                                            // a program on canvas, an OffscreenCanvas (none for a
//                                            // program that only hands over a sound), until it
//                                            // ends or stops, all on one clock; image names the
//                                            // image the build staged for it (stagePictures);
//                                            // with goal (and later) its frames are compared with
//                                            // the goal's, beside a goal that moves with those of
//                                            // the picture that runs the solution
//        { op: "display", id, call, args }   // the page's call to picture id's run: key(code,
//                                            // down), pointer(x, y), button(down), pads(list)
//                                            // of the controllers, letGo(),
//                                            // resize(width, height) of its canvas in device
//                                            // pixels, pause() and resume() as the reader
//                                            // pauses it or loses sight of it and as it goes
//                                            // on, seek(tick), stop()
//        { op: "still", key, frame, canvas } // draw a recorded frame's text on canvas, and keep it:
//                                            // a frame the build recorded no still list for
//                                            // (tour-client.mjs's stillOf), as under the dev server
//        { op: "forget", key }               // that picture shows another canvas now
//   out: { id, kind: "start" }               // the run starts: the wasm and any module
//                                            // it imports are loaded
//        { id, kind: "sem", semtokens, frame } // analyzer tokens and frame lines (semOf)
//                                            // — computed first, ({ file: ... } for a
//                                            // multi-file run); a picture run from its
//                                            // staged image has none
//        { id, kind: "loading" }             // a picture run from its staged image ended,
//                                            // and its tests wait for the compiler to load
//        { id, kind: "run", output, error, stage, written } // so a hanging run still highlights;
//                                            // written: the files the tools wrote, by path;
//                                            // stage: where it failed ("compile", "run",
//                                            // "tests"; cmd/nomi-wasm's stages), or ""; after a
//                                            // "frame" run, compared: { frame, matches, difference }
//        { id, kind: "frame", tick, output? } // a drawing run drew the frame of tick (the
//                                            // page's tick readout and frame budget);
//                                            // output: what the program wrote at that
//                                            // tick, "" for nothing, present on the run's
//                                            // first frame and when it differs from the
//                                            // last one posted
//        { id, kind: "sounds", event }       // a drawing run's sounds changed: event is
//                                            // { tick, reset, stop, start }, the sounds to
//                                            // stop by id and those to start, each
//                                            // { id, began, voices } (sound.mjs); after a
//                                            // seek, reset, and start lists all that sound
//        { id, kind: "sound", voices, seconds } // a drawing run's program handed its screen
//                                            // one sound alone (std::sound's play): voices
//                                            // as a "sounds" event's start[i].voices carry
//                                            // them (sound.mjs's playSound), seconds the
//                                            // sound's length; a second replaces the first
//        { id, kind: "drawn" }               // a drawing run's main returned; its tests run
//                                            // (again after "loading", as they start)
//        { id, kind: "compared", compared }  // a drawing run with a goal: how its frames
//                                            // compare, { frame, matches, difference, tick };
//                                            // beside a goal that moves, a match and then
//                                            // perhaps a difference
//        { id, op: "format", output, error }  // formatter reply
//        { id, op: "hover", markdown }        // hover reply
//        { id, op: "complete", items, cut }   // completion reply: the items nomiCompleteIn
//                                            // answers, cut when it capped the list
//        { id, op: "sem", semtokens, frame }  // semantic tokens and frame lines reply
//   out: { type: "ready" }                   // the compiler loaded, queued work flushed
//        { type: "exited" }                  // the Go runtime stopped; replace this worker
//
// Two Go instances run here, each loaded the first time a message needs it
// (hold). The compiler (cmd/nomi-wasm, nomi.wasm.gz) answers every message
// but a still frame, a picture's run and the page's calls to it. A block's
// pictures run on the drawing runner (cmd/nomi-draw, nomi-draw.wasm.gz),
// loaded the first time a page draws: the runner runs each picture's
// program from its image on the picture's canvas. A recorded frame the
// page draws itself from the list the build recorded for it
// (tour-client.mjs's replayStill), and asks the runner here only for one
// with no list (the dev server builds none). The
// image of a program the reader has not changed is the one the build
// staged (prehighlight.mjs, stagePictures); any other the compiler
// compiles (nomiBuildPicture). A program with tests has them run by the
// compiler once its main has returned (nomiPictureEnd). So a page whose
// blocks show their recorded frames and the tokens the build staged
// (tour-client.mjs's requestSem) loads neither module, and one that plays
// the programs as written never loads the compiler, whose heap is about
// 300 MB and more than a phone
// gives a tab. A js/wasm program has one thread, so a program drawing in
// the compiler made each collection mark all of its heap on the program's
// own thread, a third of a second every few seconds; the runner's heap is
// the program's own.
//
// Classic worker (importScripts) loaded from this file's own directory, so the
// relative fetches resolve against /nomi/.
//
// DO NOT "FIX" THIS LINE FROM A HEADLESS-BROWSER OBSERVATION. `./wasm_exec.js`
// is correct per spec: importScripts resolves against the worker's own
// location, which is this file's URL. It has now been changed twice on
// evidence that did not survive checking, and the second attempt is why this
// paragraph exists.
//
// The omp headless browser REPLACES `Worker` with a wrapper — measured, not
// guessed: `Worker.toString()` reports `[native code]` while
// `Worker.prototype.constructor === Worker` is FALSE, and `navigator.webdriver`
// reports false under CDP. The wrapper fetches the script into a blob, so
// inside the worker `self.location.href` is `blob:http://…/<uuid>` even when
// the worker was constructed from an ordinary http URL, and the error's
// `filename` still reports the http URL. A blob is not a usable base, so under
// that browser EVERY specifier fails — bare, `./`, `/nomi/…`, and
// `new URL("wasm_exec.js", self.location.href)` alike. That is a property of
// the instrument and says nothing about a real browser.
//
// So the runnable blocks CANNOT be verified with the headless browser, and a
// `worker error:` seen there is not evidence. Verify with a real browser, or
// not at all.
importScripts("./wasm_exec.js"); // sets self.Go
// The in-memory file system Go's `os` reads and writes, where a block that
// names modules is written as its files (go-memfs.js). After wasm_exec.js,
// whose fs stub it fills in.
importScripts("./go-memfs.js");

// A visitor's program can stop the Go runtime in this worker. A deadlock ("all
// goroutines are asleep") or an allocation past the module's 1 GiB memory cap
// makes Go exit; a JS exception thrown out of a Go call (a RangeError when
// recursion outruns the engine's stack) leaves Go mid-function, which ends in
// a fatal error later. Every later call on the instance then fails, and before
// this handling it failed as `Cannot read properties of undefined`. Now the
// request that stopped the runtime is answered with Go's own fatal line, the
// worker posts `exited`, and the page replaces it and re-sends anything queued.
//
// wasm_exec.js installs its `fs` shim because nothing here defines one, and Go
// writes a fatal error to fd 2 through the shim's writeSync, message first and
// then every goroutine's trace. Keep the head of what one call writes.
let stderrHead = "";
const stderrDecoder = new TextDecoder("utf-8");
const shimWriteSync = globalThis.fs.writeSync;
globalThis.fs.writeSync = function (fd, buf) {
  if (fd === 2 && stderrHead.length < 4096) stderrHead += stderrDecoder.decode(buf);
  return shimWriteSync.call(this, fd, buf);
};

// ready: the compiler is loaded. dead: it stopped, or could not load.
let ready = false;
let dead = false;
let warmed = false;
const queue = [];

// The wasm is staged gzipped (nomi.wasm.gz): Cloudflare Pages refuses files
// over 25 MiB and the uncompressed module is about 77 MiB. It is decompressed
// here, not by the host. The gzip magic is checked first so that a host which
// does add `Content-Encoding: gzip` (the browser then hands over the already
// decompressed module) still works. The drawing runner is staged the same
// way (nomi-draw.wasm.gz), and so are the programs' images
// (image/<hash>.gz).
async function fetchStaged(name) {
  const r = await fetch("./" + name);
  if (!r.ok) throw new Error(`fetch ${name}: HTTP ${r.status}`);
  const buf = await r.arrayBuffer();
  const head = new Uint8Array(buf, 0, Math.min(2, buf.byteLength));
  if (head[0] !== 0x1f || head[1] !== 0x8b) return buf;
  const stream = new Blob([buf]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Response(stream).arrayBuffer();
}

const go = new Go();
// Every collection stops the world. Under js/wasm the Go runtime has one
// thread and no preemption, so its background mark worker runs only when a
// run yields, and a run never does: a collection's mark progresses only
// through the allocations' assists. When the runtime's GC CPU limiter
// switches those off, which a busy or throttled machine makes it do, the
// heap grows without bound until the run hits the 1 GiB cap. A
// stop-the-world collection marks at its trigger, so the heap stays near
// twice what is live. vmhost's node driver sets the same.
//
// GOGC=25 has the collector run when the heap is a quarter over what was
// live, where Go's default lets it double. Wasm memory never shrinks, so
// every peak is kept. Measured under Node on 2026-12-23 over 27 blocks of six
// pages: the wasm memory peaks at 241 MB with it and 320 MB without, the
// first block that loads std takes 2.8 s where it took 2.0 s, and later
// blocks take the same time.
go.env = { GODEBUG: "gcstoptheworld=1", GOGC: "25" };
// On a phone or tablet (the page says so, tour-client.mjs's smallDevice) the
// compiler's heap aims under 200 MiB, where it aims under 700 MiB elsewhere
// (cmd/nomi-wasm's softMemoryLimit). Measured under Node on 2026-12-23 over
// 27 blocks of six pages: the wasm memory peaks at 237 MB with this limit
// and 320 MB without, at the same speed. About 190 MB is live after one
// block that imports much of std, so a limit of 150 MiB stalls.
if (self.location.search === "?small") go.env.GOMEMLIMIT = "200MiB";

// loadCompiler loads the compiler. A compiler that cannot load is dead, and
// the page, told so, fails what it waits on and replaces this worker.
async function loadCompiler() {
  try {
    const { instance } = await WebAssembly.instantiate(await fetchStaged("nomi.wasm.gz"), go.importObject);
    go.run(instance); // registers self.nomiRun + self.nomiSemTokens, then parks
    ready = true;
    postMessage({ type: "ready" });
  } catch (err) {
    dead = true;
    postMessage({ type: "error", error: String(err) });
  }
}

// A message that needs the compiler or the drawing runner while it loads
// holds every message after it in queue, so the page's calls reach a run
// in the order it sent them.
let holding = false;

onmessage = (e) => {
  if (holding) {
    queue.push(e.data);
    return;
  }
  handle(e.data);
};

// hold puts msg back at the head of the queue until loading, the load of
// what it needs, settles, and then handles the queue.
function hold(msg, loading) {
  holding = true;
  queue.unshift(msg);
  loading.finally(() => {
    holding = false;
    flush();
  });
}

// flush handles the messages queued while the compiler or the drawing
// runner loaded.
function flush() {
  while (queue.length && !holding) handle(queue.shift());
}

// runner is the drawing runner, { go, api } with api its nomiDrawRunner,
// once loaded, and null before and after it stopped. runnerFailure is why
// it could not load, which every later picture answers.
let runner = null;
let runnerFailure = "";

// loadRunner loads the drawing runner (cmd/nomi-draw). Its runtime stops
// the collector's world as the compiler's does, for the same reason.
async function loadRunner() {
  const rgo = new Go();
  rgo.env = { GODEBUG: "gcstoptheworld=1" };
  const { instance } = await WebAssembly.instantiate(await fetchStaged("nomi-draw.wasm.gz"), rgo.importObject);
  const loaded = { go: rgo, api: null };
  // A runtime that stops between calls, in a tick of a run, ends that run.
  rgo.run(instance).then(() => runnerStopped(loaded, ""));
  loaded.api = self.nomiDrawRunner;
  runner = loaded;
}

// callGo runs one exported Go function of instance g, the compiler unless
// given, and returns { value }, or { failure } when the call stopped the
// runtime or threw out of it. A compiler that did is dead, and the page
// replaces this worker; a drawing runner that did is dropped, its runs
// ended, and the next picture loads another.
function callGo(fn, g = go) {
  let value;
  let thrown = null;
  stderrHead = "";
  try {
    value = fn();
  } catch (err) {
    thrown = err;
  }
  if (!g.exited && thrown === null) return { value };
  let failure;
  if (!g.exited) failure = "the program stopped the Nomi runtime: " + String(thrown);
  else {
    const lines = [/^runtime: out of memory.*$/m, /^fatal error: .*$/m]
      .map((re) => re.exec(stderrHead)?.[0])
      .filter(Boolean);
    failure = "the program stopped the Nomi runtime:\n" + (lines.join("\n") || "the runtime exited with no message");
  }
  if (g === go) dead = true;
  else if (runner?.go === g) runnerStopped(runner, failure);
  return { failure };
}

// runnerStopped drops the drawing runner r, whose runtime stopped or a
// call threw out of, and ends each run it held with failure, or with the
// runtime's last words when it stopped between calls.
function runnerStopped(r, failure) {
  if (runner !== r) return;
  runner = null;
  if (!failure) {
    const lines = [/^runtime: out of memory.*$/m, /^fatal error: .*$/m]
      .map((re) => re.exec(stderrHead)?.[0])
      .filter(Boolean);
    failure = "the program stopped the Nomi runtime:\n" + (lines.join("\n") || "the runtime exited with no message");
  }
  for (const run of drawing.values()) {
    run.ended = true;
    dropPicture(run);
    postMessage({ id: run.id, kind: "run", output: "", error: failure, stage: "run", written: {} });
  }
  drawing = new Map();
}

function handle(msg) {
  // A message queued behind the one that stopped the runtime gets no answer
  // here; the page re-sends it to the replacement worker.
  if (dead) return;
  handleOne(msg);
  if (dead) postMessage({ type: "exited" });
}

// A block that draws runs on in the drawing runner after its draw returns:
// its mains wait for each tick (cmd/nomi-draw's draw.go). drawing holds its
// pictures' runs by id, { id, key, events }, until each reports its end:
// key is the compiler's for the picture (nomiBuildPicture), and events are
// the functions the page's "display" messages for that id call
// (stdcanvas.Browser.Events). One block's pictures run at a time; the
// runner's draw stops the ones before.
let drawing = new Map();

// The canvases showing a still frame, by the page's key for each picture.
const stills = new Map();

function handleOne(msg) {
  // A block's pictures first look for the images the build staged for
  // them (stagePictures). Every message but a still frame, the page's
  // calls to a picture's run and pictures that all have their images
  // waits for the compiler, and a picture or a still frame for the drawing
  // runner; every message after it waits with it (hold).
  if (msg.op === "draw" && !msg.staged) {
    msg.staged = true;
    hold(msg, stagePictures(msg.pictures));
    return;
  }
  if (!ready && needsCompiler(msg)) {
    hold(msg, loadCompiler());
    return;
  }
  if ((msg.op === "draw" || msg.op === "still") && !runner && !runnerFailure) {
    hold(
      msg,
      loadRunner().catch((err) => {
        runnerFailure = "the Nomi drawing runner failed to load: " + String(err);
      }),
    );
    return;
  }
  if (msg.op === "display") {
    const call = drawing.get(msg.id)?.events?.[msg.call];
    if (typeof call === "function") callGo(() => call(...msg.args), runner.go);
    return;
  }
  if (msg.op === "still") {
    // A block that draws shows its recorded first frame until the reader
    // runs it, drawn as the program draws it (the runner's still), here
    // when the build recorded no still list for it. The worker keeps
    // the canvas, by the page's key for its picture, so that it is not
    // collected while the page shows it, and draws the frame again when
    // the browser gives the canvas back a drawing context it had taken
    // away (a GPU reset, a tab long in the background), after which the
    // canvas is blank.
    const still = { canvas: msg.canvas, frame: msg.frame };
    const draw = () => {
      if (!runner) return;
      const r = callGo(() => runner.api.still(still.canvas.getContext("2d"), still.frame), runner.go);
      if (!r.failure && r.value) console.warn("nomi: a recorded frame does not draw: " + r.value);
    };
    if (runnerFailure) console.warn("nomi: " + runnerFailure);
    stills.set(msg.key, still);
    still.canvas.addEventListener?.("contextrestored", () => {
      if (stills.get(msg.key) === still && !dead) draw();
    });
    draw();
    return;
  }
  if (msg.op === "forget") {
    // The page put another canvas in that picture's place.
    stills.delete(msg.key);
    return;
  }

  if (msg.op === "format" || msg.op === "formatTestBody") {
    const r = callGo(() =>
      msg.op === "format" ? self.nomiFormat(msg.source) : self.nomiFormatTestBody(msg.source),
    );
    const res = r.failure ? { output: "", error: r.failure } : r.value;
    postMessage({ id: msg.id, op: "format", output: res.output, error: res.error });
    return;
  }

  if (msg.op === "hover") {
    const r = callGo(() =>
      msg.file
        ? self.nomiHoverIn(msg.source, msg.file, msg.line, msg.col)
        : self.nomiHover(msg.source, msg.line, msg.col),
    );
    postMessage({ id: msg.id, op: "hover", markdown: (!r.failure && r.value) || "" });
    return;
  }

  // A wasm without nomiCompleteIn answers no completions.
  if (msg.op === "complete") {
    const r =
      typeof self.nomiCompleteIn === "function"
        ? callGo(() => self.nomiCompleteIn(msg.source, msg.file, msg.line, msg.col))
        : { value: "" };
    let answer = { items: [], cut: false };
    if (!r.failure && r.value) {
      try {
        const v = JSON.parse(r.value);
        answer = { items: Array.isArray(v.items) ? v.items : [], cut: !!v.cut };
      } catch (_) {}
    }
    postMessage({ id: msg.id, op: "complete", ...answer });
    return;
  }

  // A block asks for its tokens when the page loads: its output panel shows
  // its recorded output until the reader edits it (or presses Run).
  if (msg.op === "sem") {
    const { semtokens, frame } = semOf(msg, msg.source);
    postMessage({ id: msg.id, op: "sem", semtokens, frame });
    return;
  }

  // The first run lowers the whole standard library (nomiWarm), which
  // tokens, hovers and the formatter never need, so a page that is only
  // read never pays for it. It happens before the run's start, inside the
  // page's load allowance, not the run's budget.
  const runs = msg.op === "draw" ? msg.pictures : [msg];
  if (!warmed && needsCompiler(msg)) {
    const w = callGo(() => self.nomiWarm());
    if (w.failure) {
      for (const r of runs) {
        postMessage({ id: r.id, kind: "sem", semtokens: r.files ? {} : [] });
        postMessage({ id: r.id, kind: "run", output: "", error: w.failure, written: {} });
      }
      return;
    }
    warmed = true;
  }
  if (msg.op === "draw") {
    drawPictures(msg.pictures);
    return;
  }
  if (msg.op === "end") {
    if (msg.waited) postMessage({ id: msg.id, kind: "drawn" });
    testPicture(msg.run, msg.res);
    return;
  }

  // The run starts here, after the loads it waited for: the page's status
  // says "Loading Nomi" before this and "Running" after.
  postMessage({ id: msg.id, kind: "start" });

  // A ```nomi-run tool:<module>/<name> block's tools run first, each on the
  // source the one before left, as a reader runs `nomi tool` before `nomi
  // run`: the files they write replace the block's (posted back as
  // `written`, for the page's tabs), and what they print comes before the
  // run's output. A tool that fails is the run's failure.
  let source = msg.source;
  let printed = "";
  const written = {};
  for (const t of msg.tools || []) {
    const r = callGo(() => self.nomiTool(source, t.module, t.name));
    const res = r.failure ? { output: "", error: r.failure, stage: "run" } : r.value;
    printed += res.output;
    if (res.error) {
      postMessage({ id: msg.id, kind: "sem", semtokens: msg.files ? {} : [] });
      postMessage({ id: msg.id, kind: "run", output: res.stage === "compile" ? "" : printed, error: res.error, stage: res.stage || "", written });
      return;
    }
    source = res.source;
    Object.assign(written, res.files);
  }

  // Run. Semantic tokens first: analysis always terminates, so even a program
  // that then hangs in nomiRun gets full (analyzer-refined) highlighting.
  // A multi-file source's tokens are each tab's, from one analysis of the
  // whole program, which the hovers that follow reuse.
  const sem = semOf(msg, source);
  postMessage({ id: msg.id, kind: "sem", semtokens: sem.semtokens, frame: sem.frame });

  const r = sem.failure
    ? sem
    : callGo(() =>
        msg.op === "stdlibTest"
          ? self.nomiRunStdlibTest(msg.module, msg.source, msg.context || "")
          : self.nomiRun(source, msg.mode || "", msg.goal || "", msg.later || ""),
      );
  // A program that stops the Go runtime (the memory cap, the engine's
  // stack) stopped while it ran; analysis that does is no stage of it.
  const res = r.failure ? { output: "", error: r.failure, stage: sem.failure ? "" : "run" } : r.value;
  const output = res.stage === "compile" ? "" : printed + res.output;
  const answer = { id: msg.id, kind: "run", output, error: res.error, stage: res.stage || "", written };
  if (msg.mode === "frame") answer.compared = comparedOf(res);
  postMessage(answer);
}

// semOf asks the wasm for source's tokens and frame lines (nomiSemTokens,
// or nomiSemTokensIn for msg's tabs), as a "sem" message carries them:
// semtokens, and frame, the lines a ```nomi-run frame block draws muted
// (null for a file that does not parse), each by its tab's file name for
// a multi-file source. failure is the call's, which leaves no tokens and
// no frame.
function semOf(msg, source) {
  const r = callGo(() => (msg.files ? self.nomiSemTokensIn(source, ...msg.files) : self.nomiSemTokens(source)));
  let semtokens = msg.files ? {} : [];
  let frame = msg.files ? {} : null;
  if (!r.failure) {
    try {
      const answer = JSON.parse(r.value);
      semtokens = answer.tokens ?? semtokens;
      frame = answer.frame ?? frame;
    } catch (_) {}
  }
  return { failure: r.failure, semtokens, frame };
}

// comparedOf is how what a run shows compares with a goal lesson's goal,
// from the answer of a "frame" run or a drawing run's compared call
// (stdcanvas.Verdict.Answer).
function comparedOf(c) {
  return { frame: c.frame || "", matches: !!c.matches, difference: c.difference || "", tick: c.tick || 0 };
}

// needsCompiler is whether msg waits for the compiler: every message but
// a still frame and the page's calls to a picture's run, and a block's
// pictures unless each has the image the build staged.
function needsCompiler(msg) {
  if (msg.op === "draw") return msg.pictures.some((p) => !p.built);
  return msg.op !== "still" && msg.op !== "forget" && msg.op !== "display";
}

// stagePictures gives each picture whose image the build staged (image,
// the hash of the source it was built from) and whose source is still
// that one the answer nomiBuildPicture gave for it then (built), read from
// image/<hash>.gz (readPicture). A picture the reader has changed, or
// whose file does not load, gets none, and the compiler compiles it.
async function stagePictures(pictures) {
  await Promise.all(
    pictures.map(async (p) => {
      if (!p.image) return;
      try {
        if ((await hashOf(p.source)) !== p.image) return;
        p.built = readPicture(await fetchStaged(`image/${p.image}.gz`));
      } catch (_) {}
    }),
  );
}

// hashOf is the name prehighlight.mjs stages source's image under: the
// first 16 hex digits of its SHA-256.
async function hashOf(source) {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(source));
  return [...new Uint8Array(digest, 0, 8)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// readPicture reads a staged image (prehighlight.mjs's stagedPicture) as
// nomiBuildPicture answers it, without a key: { image, files, dir, tests }.
function readPicture(buf) {
  const bytes = new Uint8Array(buf);
  const size = new DataView(buf).getUint32(0, true);
  const head = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + size)));
  let at = 4 + size;
  const take = (n) => bytes.subarray(at, (at += n));
  const image = take(head.image);
  const files = {};
  for (const [path, n] of head.files) files[path] = take(n);
  return { image, files, dir: head.dir, tests: head.tests };
}

// buildPicture is the compiler's answer for a picture's source
// (nomiBuildPicture), or a run's answer when the call stopped the runtime.
function buildPicture(source) {
  const b = callGo(() => self.nomiBuildPicture(source));
  return b.failure ? { output: "", error: b.failure, stage: "run" } : b.value;
}

// dropPicture tells the compiler a run it compiled ended with no tests
// run, and it keeps nothing for it.
function dropPicture(run) {
  if (!dead && run.key != null) callGo(() => self.nomiPictureEnd(run.key));
}

// drawPictures starts a block's pictures (a "draw" message's), each a
// program on its canvas, together on one clock (the drawing runner's
// draw), which returns while the programs wait for their next tick. A
// picture with its staged image (built) starts from it, and keeps the
// tokens the page has. Any other's tokens come first, as a run's do, then
// the compiler compiles it (nomiBuildPicture); one whose analysis stopped
// the runtime, or that does not compile or cannot run there, ends there
// with the answer the compiler gave. A run's end comes later, through
// done (endPicture), after which the "run" answer a plain run posts
// follows, its tests' report included. done can come before draw
// returns, for a goal that is no frame. Each frame drawn posts its tick,
// and the output the program wrote at that tick when it is not the output
// the run posted last, so a program that prints nothing, or the same at
// every tick, posts no text after its first frame. A change in what a run
// sounds posts the runner's event for it (sounds), and a sound the program
// hands over alone posts it with its length (sound). A goal lesson's run
// (goal, and later for a goal that moves) also posts how what it shows
// compares with the goal: once, or beside a goal that moves a match and
// then perhaps a difference.
function drawPictures(pictures) {
  const starting = [];
  for (const p of pictures) {
    postMessage({ id: p.id, kind: "start" });
    const sem = p.built ? {} : semOf(p, p.source);
    postMessage({ id: p.id, kind: "sem", semtokens: sem.semtokens, frame: sem.frame });
    if (sem.failure) {
      postMessage({ id: p.id, kind: "run", output: "", error: sem.failure, stage: "", written: {} });
      continue;
    }
    if (runnerFailure) {
      postMessage({ id: p.id, kind: "run", output: "", error: runnerFailure, stage: "run", written: {} });
      continue;
    }
    const built = p.built ?? buildPicture(p.source);
    if (!built.image) {
      postRun(p.id, built);
      continue;
    }
    starting.push({ p, built });
  }
  if (!starting.length) return;
  // A run keeps what its end needs: the compiler's key for a program it
  // compiled, and the source and whether it has tests.
  const runs = starting.map(({ p, built }) => ({
    id: p.id,
    key: built.key ?? null,
    source: p.source,
    tests: !!built.tests,
    events: null,
    ended: false,
    output: null,
  }));
  const r = callGo(
    () =>
      runner.api.draw(
        starting.map(({ p, built }, i) => ({
          image: built.image,
          files: built.files,
          dir: built.dir,
          context: p.canvas ? p.canvas.getContext("2d") : null,
          goal: p.goal,
          later: p.later || "",
          page: {
            presented(tick, output) {
              if (output === runs[i].output) {
                postMessage({ id: p.id, kind: "frame", tick });
                return;
              }
              runs[i].output = output;
              postMessage({ id: p.id, kind: "frame", tick, output });
            },
            sounds(event) {
              postMessage({ id: p.id, kind: "sounds", event });
            },
            sound(played) {
              postMessage({ id: p.id, kind: "sound", voices: played.voices, seconds: played.seconds });
            },
            drawn() {
              postMessage({ id: p.id, kind: "drawn" });
            },
            compared(c) {
              postMessage({ id: p.id, kind: "compared", compared: comparedOf(c) });
            },
            done(res) {
              runs[i].ended = true;
              if (drawing.get(p.id) === runs[i]) drawing.delete(p.id);
              // The compiler runs the tests once the runner's call has
              // returned, not inside it.
              queueMicrotask(() => endPicture(runs[i], res));
            },
          },
        })),
      ),
    runner.go,
  );
  if (r.failure) {
    for (const run of runs) {
      if (run.ended) continue;
      dropPicture(run);
      postMessage({ id: run.id, kind: "run", output: "", error: r.failure, stage: "run", written: {} });
    }
    return;
  }
  // The runner's draw stopped the pictures before; the page sends them
  // nothing more.
  drawing = new Map();
  runs.forEach((run, i) => {
    if (run.ended || !r.value[i]) return;
    run.events = r.value[i];
    drawing.set(run.id, run);
  });
}

// endPicture ends run, whose main the drawing runner ran and which ended
// as res says, { output, error }. A program with no tests ends with its
// main, and the run's answer is posted as nomiPictureEnd answers one: its
// output, and a main that failed as the stage "run". One with tests waits
// for the compiler, which runs them (testPicture), behind any message
// waiting before it. A compiler not loaded and warmed yet, as after a run
// from a staged image, loads within the page's load budget ("loading"),
// and the tests' budget starts again with them ("drawn").
function endPicture(run, res) {
  if (dead) return;
  if (!run.tests) {
    postRun(run.id, res.error ? { output: res.output, error: res.error, stage: "run" } : { output: res.output, error: "" });
    return;
  }
  const msg = { op: "end", id: run.id, run, res, waited: !(ready && warmed) };
  if (msg.waited) postMessage({ id: run.id, kind: "loading" });
  if (holding) queue.push(msg);
  else handle(msg);
}

// testPicture runs the tests of run, whose main ended as res says, on its
// output (nomiPictureEnd), and posts the run's answer. A run from a staged
// image has no program in the compiler, which compiles its source again
// for the key.
function testPicture(run, res) {
  let key = run.key;
  if (key == null) {
    const built = buildPicture(run.source);
    if (!built.image) {
      postRun(run.id, built);
      return;
    }
    key = built.key;
  }
  const r = callGo(() => self.nomiPictureEnd(key, res.output, res.error));
  postRun(run.id, r.failure ? { output: "", error: r.failure, stage: "run" } : r.value);
}

// postRun posts res, a run's answer { output, error, stage }, for run id.
function postRun(id, res) {
  const output = res.stage === "compile" ? "" : res.output;
  postMessage({ id, kind: "run", output, error: res.error, stage: res.stage || "", written: {} });
}
