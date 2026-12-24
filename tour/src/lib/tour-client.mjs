// Client enhancer for the Starlight tour: finds runnable Nomi code blocks
// (Astro's syntax highlighting is off) and turns each into a live, editable,
// run-on-type example using the same analyzer and grammar as Zed:
//   syntax     web-tree-sitter (grammar + queries/highlights.scm) on this thread
//   semantics  the analyzer's tokens: the answer the build staged for a block
//              as written (requestSem), else from the Nomi wasm (async overlay)
//   run        debounced, in a Web Worker so a runaway program can't freeze the page.
//              A block shows its recorded output (its expect block, which the
//              build carries) until the reader edits it, and runs only then; a
//              ```nomi-run manual block runs only on its Run button. A block
//              with no record (```nomi-run no-run, a stdlib reference example)
//              runs when it scrolls into view. A block that draws shows its
//              recorded first frame on a picture above its output, drawn from
//              the still list the build recorded for it (replayStill), and runs
//              only on the picture's Run (drawingStage). A block whose
//              program hands the page one sound shows a sound player in
//              place of a picture, which plays the voices the build staged
//              and runs the program only once the reader has changed it
//              (sound-player.mjs). A ```nomi-run predict
//              block holds its record and picture back until the reader
//              presses Show me (holdForPrediction). A ```nomi-run build
//              block starts with its code collapsed, and its widget opens
//              in the place whose tabs the reader presses (bringBuild), and at a step that carries
//              its program offers that program (offerStep). A reference example that
//              reaches what a browser cannot do (a socket, a process)
//              arrives as a plain language-nomi block, only highlighted
//              (cmd/nomi-docgen's promptClassifier).
// A block of several files arrives as its editor's first view, built by
// rehype-shiki.mjs (staticView), which the editor replaces whole.
// Served statically from /nomi/ (no bundling); web-tree-sitter loads lazily
// when the first example scrolls into view, and the Nomi wasm when the reader
// first edits, runs, checks, hovers or completes (or a block that runs on
// view scrolls in), and the drawing runner when a picture first plays.
import {
  DEFAULT_STAGE,
  GOAL_LABEL,
  GRID_LABEL,
  OUTPUT_LABEL,
  PICTURE_LABEL,
  PREDICT_BUTTON,
  PREDICT_PROMPT,
  YOURS_LABEL,
  carryTokens,
  fileLanguage,
  fileTree,
  firstFile,
  gridLines,
  isSetupFile,
  render,
  renderData,
  semRequest,
  splitFiles,
  stageOf,
  stagePoint,
  stitchFiles,
  usesTree,
} from "./highlight.mjs";
import { FADE_SECONDS, playSound } from "./sound.mjs";
import { soundPlayer } from "./sound-player.mjs";

const ASSET = (f) => new URL(f, import.meta.url).href;
const DEBOUNCE_MS = 300;
// wasm cold-load allowance, from a run's request to its start. It covers the
// fetch and compile, and before the worker's first run its VM warm-up
// (nomiWarm, vmhost.Warm), which lowers the whole standard library once:
// measured at about a minute under Node on a loaded machine, so the budget is
// generous rather than tight.
const LOAD_BUDGET_MS = 120000;
// execution allowance once running. A VM run lowers the block before running
// it, measured at about 1.5 s under Node on a loaded machine.
// TestTourWasmAnswersTheTourBlocks fails a block whose run under Node takes
// more than half of it, since a browser runs the wasm slower than Node.
const RUN_BUDGET_MS = 6000;
// execution allowance for a ```nomi-run manual block, whose run is expensive
// and which runs only when the reader asks. The same test holds a manual
// block to half of it.
const MANUAL_RUN_BUDGET_MS = 60000;
// A block that draws has no run budget while its program draws: it runs
// until the reader stops it. From its first frame on, each frame starts this
// allowance again (the worker reports a few frames a second), and a program
// that presents none for this long is stopped, as one whose step never
// ends. Its first frame and its tests, after its main, get RUN_BUDGET_MS.
const FRAME_BUDGET_MS = 2000;
const TIMED_OUT = "execution timed out";
const STALLED = "this program stopped responding: a step took too long";
// A block that runs as the reader edits shows its run's status only when the
// run takes longer than this, so a fast run does not flicker.
const STATUS_DELAY_MS = 300;
const LOADING_STATUS = "Loading Nomi…";
const RUNNING_STATUS = "Running…";
const EDITOR_RENDER = Object.freeze({ showTrailingWhitespace: true });

// --- syntax engine (main thread), initialized once, lazily ---
let tsPromise = null;
function syntax() {
  if (!tsPromise) {
    tsPromise = (async () => {
      const { Parser, Language, Query } = await import(ASSET("web-tree-sitter.js"));
      await Parser.init({ locateFile: () => ASSET("web-tree-sitter.wasm") });
      const bytes = new Uint8Array(await (await fetch(ASSET("tree-sitter-nomi.wasm"))).arrayBuffer());
      const lang = await Language.load(bytes);
      const parser = new Parser();
      parser.setLanguage(lang);
      const query = new Query(lang, await (await fetch(ASSET("highlights.scm"))).text());

      // Vendored markdown pipeline for hover tooltips: marked parses
      // (CommonMark-compliant), DOMPurify sanitizes the resulting HTML
      // before innerHTML insertion. Hooked renderer routes Nomi code fences
      // through the tree-sitter highlighter so
      // signatures still render with the same colors Zed uses.
      const { marked } = await import(ASSET("marked.esm.js"));
      const DOMPurify = (await import(ASSET("purify.es.mjs"))).default;
      marked.use({
        renderer: {
          code(text, infostring) {
            const name = (infostring || "").trim().split(/\s+/)[0];
            if (!name || name === "nomi" || name === "nomi-run" || name === "nomi-test") {
              const caps = query.captures(parser.parse(text).rootNode);
              return `<pre class="nomi-tour">${render(caps, [], text)}</pre>`;
            }
            // Non-nomi fence — escape and emit a plain block.
            const esc = text.replace(/[&<>]/g, (c) => c === "&" ? "&amp;" : c === "<" ? "&lt;" : "&gt;");
            return `<pre><code>${esc}</code></pre>`;
          },
        },
      });
      return { parser, query, marked, DOMPurify };
    })();
  }
  return tsPromise;
}

// --- execution worker (shared per page), created lazily, killed on timeout ---
let worker = null;
const pending = new Map(); // reqId -> { id, msg, cbs, budget, loadTimer, runTimer, phase, paused } (track, budget)
const formatCbs = new Map(); // reqId -> { cb, msg }
const semCbs = new Map(); // reqId -> { cb, msg }
let reqSeq = 0;
let formatSeq = 0;

function ensureWorker() {
  if (worker) return;
  worker = new Worker(ASSET("run-worker.js") + (smallDevice() ? "?small" : ""));
  worker.onmessage = (e) => {
    const m = e.data;
    if (m.type === "ready") return;
    if (m.type === "exited") {
      // A program stopped the Go runtime in this worker (deadlock, the 1 GiB
      // memory cap, the engine's stack). Its own reply has already arrived;
      // replace the worker and re-send whatever else was waiting on it.
      restartWorker();
      return;
    }
    if (m.type === "error") {
      // The worker could not load the Nomi wasm at all. Without this
      // branch the request decays into the load-budget timer and surfaces as
      // "execution timed out", which hides an asset/build failure behind a
      // message about the program under edit.
      failAll("the Nomi wasm failed to load: " + m.error);
      return;
    }
    if (m.op === "format") {
      const f = formatCbs.get(m.id);
      if (f) {
        formatCbs.delete(m.id);
        f.cb(m.output, m.error);
      }
      return;
    }
    if (asks[m.op]) {
      answerAsk(m);
      return;
    }
    if (m.op === "sem") {
      const f = semCbs.get(m.id);
      if (f) {
        semCbs.delete(m.id);
        f.cb(m.semtokens, m.frame);
      }
      return;
    }
    const p = pending.get(m.id);
    if (!p) return;
    if (m.kind === "start") {
      // The worker has the wasm (and any module the run imports) and starts
      // the run.
      p.cbs.onStart?.();
      return;
    }
    if (m.kind === "sem") {
      // A picture run from its staged image has no tokens: the block
      // keeps the ones it has.
      clearTimeout(p.loadTimer);
      p.phase = "run";
      budget(p);
      if (m.semtokens !== undefined) p.cbs.onSem?.(m.semtokens, m.frame);
    } else if (m.kind === "frame") {
      // A block that draws drew a frame: its frame budget starts again.
      // output, when the worker sends it, is what the program wrote at
      // that tick; without it, the output of the frame before.
      p.phase = "frame";
      budget(p);
      p.cbs.onFrame?.(m.tick ?? 0, m.output);
    } else if (m.kind === "sounds") {
      // A drawing run's sounds changed (drawingStage's sounds).
      p.cbs.onSounds?.(m.event);
    } else if (m.kind === "sound") {
      // A drawing run's program handed over one sound (soundPlayer's sound).
      p.cbs.onSound?.(m.voices, m.seconds);
    } else if (m.kind === "loading") {
      // A picture run from its staged image ended, and its tests wait for
      // the compiler to load, within the load budget.
      clearTimeout(p.runTimer);
      p.phase = null;
      p.loadTimer = setTimeout(() => fail(m.id), LOAD_BUDGET_MS);
    } else if (m.kind === "drawn") {
      // Its main returned, and its tests run within the run budget.
      clearTimeout(p.loadTimer);
      p.phase = "tests";
      budget(p);
    } else if (m.kind === "compared") {
      // A goal lesson's drawing run compared what it showed with the goal.
      p.cbs.onCompared?.(m.compared);
    } else {
      clearTimeout(p.loadTimer);
      clearTimeout(p.runTimer);
      pending.delete(m.id);
      p.cbs.onRun?.(m.output, m.error, m.written, m.stage || "", m.compared);
    }
  };
  // A worker-level script error (a missing or broken `/nomi/` asset, so
  // `importScripts` or the wasm fetch throws before any message is sent) is
  // otherwise invisible: every in-flight request would time out instead.
  worker.onerror = (e) => {
    const where = e?.filename ? " (" + e.filename + ":" + (e.lineno ?? 0) + ")" : "";
    failAll("worker error: " + (e?.message || "unknown") + where);
  };
}

function killWorker() {
  if (worker) {
    worker.onerror = null;
    worker.terminate();
    worker = null;
  }
  for (const p of pending.values()) {
    clearTimeout(p.loadTimer);
    clearTimeout(p.runTimer);
  }
  pending.clear();
  formatCbs.clear();
  semCbs.clear();
}

// failAll reports one worker-wide failure to everything in flight, so a broken
// worker never masquerades as a slow program. Each pending run gets `reason`;
// pending formatter, hover and completion requests are released so the
// editor does not sit in its formatting state forever waiting on a worker
// that is gone.
function failAll(reason) {
  const runs = [...pending.values()];
  const formats = [...formatCbs.values()];
  killWorker();
  for (const p of runs) p.cbs.onFail?.(reason);
  for (const f of formats) f.cb("", reason);
  releaseAsks();
  redrawStills();
}

// restartWorker replaces the worker and re-sends every run and format request
// still waiting on it, so one block that has to be killed (a timeout) or that
// stopped the Go runtime does not silently drop the other blocks' requests
// queued behind it. A pending hover or completion is released; the next mouse
// move or key asks again.
function restartWorker() {
  const runs = [...pending.values()];
  const formats = [...formatCbs.entries()];
  const sems = [...semCbs.entries()];
  killWorker();
  releaseAsks();
  // The replacement loads the wasm again before it starts any of them. A
  // block that draws handed its canvas to the worker that is gone, so its
  // program ends with it.
  for (const p of runs) {
    if (p.msg.op === "draw") {
      p.cbs.onFail?.("Nomi restarted for another example, and this program stopped", "run");
      continue;
    }
    p.cbs.onLoading?.();
    post(p.msg, p.cbs, p.budget);
  }
  for (const [id, f] of formats) postFormat(id, f);
  for (const [id, f] of sems) postSem(id, f);
  redrawStills();
}

function fail(id, reason = TIMED_OUT) {
  const p = pending.get(id);
  if (!p) return;
  pending.delete(id);
  restartWorker(); // hard-kill the runaway; the replacement reloads the wasm
  p.cbs.onFail?.(reason, "run");
}

function post(msg, cbs, budget = RUN_BUDGET_MS) {
  ensureWorker();
  track(msg.id, msg, cbs, budget);
  worker.postMessage(msg);
}

// track waits for run id, sent in msg, within its budgets (budget).
function track(id, msg, cbs, budget) {
  const loadTimer = setTimeout(() => fail(id), LOAD_BUDGET_MS);
  pending.set(id, { id, msg, cbs, budget, loadTimer, runTimer: null, phase: null, paused: false });
}

// budget starts p's run timer again for the phase its run is in: "run"
// from its start, within p.budget, until it ends or, for a block that
// draws, presents its first frame; "frame" from each frame on, within
// FRAME_BUDGET_MS; "tests" once a drawing run's main has returned, within
// RUN_BUDGET_MS. Before its start (phase null) only the load budget runs.
// A paused drawing run (pauseBudget) presents nothing, so no timer runs
// while it is paused, until its tests.
function budget(p) {
  clearTimeout(p.runTimer);
  p.runTimer = null;
  if (p.phase === null || (p.paused && p.phase !== "tests")) return;
  const id = p.id;
  if (p.phase === "frame") p.runTimer = setTimeout(() => fail(id, STALLED), FRAME_BUDGET_MS);
  else p.runTimer = setTimeout(() => fail(id), p.phase === "tests" ? RUN_BUDGET_MS : p.budget);
}

// pauseBudget holds the run id's timer while its program is paused
// (paused), and starts its budget again whole when it goes on.
function pauseBudget(id, paused) {
  const p = pending.get(id);
  if (!p || p.paused === paused) return;
  p.paused = paused;
  budget(p);
}

// files names a multi-file source's Nomi tabs, whose semantic tokens the
// worker answers per tab ({ file: tokens }). Tools run in the block's
// project before the run (a ```nomi-run tool:<module>/<name> block), and
// the run's answer carries the files they wrote. A manual block's run gets
// the longer budget. mode "tests" runs the program's tests alone, as a
// lesson that draws and has tests checks them; mode "frame" runs its main
// on the recording screen of every tour run, as a goal lesson runs where
// the page cannot draw, and the answer compares what it shows with goal,
// the goal's first frame as text, and later, its later frame or null for
// a goal whose program has ended by then (cmd/nomi-wasm's nomiRun), which cbs.onRun
// hears as its fifth argument.
function dispatch(id, source, cbs, files, tools = [], manual = false, mode = "", goal = "", later = null) {
  const msg = files ? { id, source, files } : { id, source };
  if (tools.length) msg.tools = tools;
  if (mode) msg.mode = mode;
  if (mode === "frame") msg.goal = goal;
  if (mode === "frame" && later !== null) msg.later = later;
  post(msg, cbs, manual ? MANUAL_RUN_BUDGET_MS : RUN_BUDGET_MS);
}

// dispatchDraw runs a block's pictures, runs, together on one clock, each
// { id, source, canvas, cbs, files, image, goal, later }: a program on canvas, an
// OffscreenCanvas the worker takes (null for a program that hands over a
// sound and draws nothing), until it ends or the reader stops it
// (postDisplay). cbs.onFrame hears the tick of each frame it draws, with
// what the program wrote at that tick when that is not what the worker
// sent last (undefined otherwise), and
// cbs.onRun of its end. files names a multi-file source's Nomi tabs, as
// for a run. image names the image the build staged for the program as
// written (builtSem), which the worker runs while source is that program
// (run-worker.js's stagePictures). A goal lesson's run takes goal, the goal's first frame as
// text, and later, its later frame or null for a goal whose program has
// ended by then, and cbs.onCompared hears how what the run shows compares
// with the goal: once, or beside a goal that moves a match and then
// perhaps a difference (cmd/nomi-draw's draw.go).
function dispatchDraw(runs) {
  ensureWorker();
  const pictures = runs.map(({ id, source, canvas, files, image, goal, later }) => {
    const p = { id, source, canvas };
    if (files) p.files = files;
    if (image) p.image = image;
    if (goal != null) p.goal = goal;
    if (goal != null && later != null) p.later = later;
    return p;
  });
  const msg = { op: "draw", pictures };
  for (const r of runs) track(r.id, msg, r.cbs, RUN_BUDGET_MS);
  worker.postMessage(msg, runs.map((r) => r.canvas).filter(Boolean));
}

// postDisplay hands drawing run id what the reader does: key(code, down),
// pointer(x, y), button(down), pads(list) of the controllers (listenPads),
// letGo() or stop(), resize(width, height)
// for its canvas, pause() and resume() as the reader pauses it or loses
// sight of it and as it goes on, or seek(tick) (stdcanvas.Browser.Events).
// For a run that has ended the worker drops it.
function postDisplay(id, call, ...args) {
  if (!worker || id === null) return;
  worker.postMessage({ op: "display", id, call, args });
}

// postStill draws frame, a recorded frame's text, on canvas, an
// OffscreenCanvas the worker takes and keeps under key, the picture's,
// until the picture's next still or forgetStill.
function postStill(key, frame, canvas) {
  ensureWorker();
  worker.postMessage({ op: "still", key, frame, canvas }, [canvas]);
}

// forgetStill tells the worker a picture no longer shows its still.
function forgetStill(key) {
  worker?.postMessage({ op: "forget", key });
}

function dispatchStdlibTest(id, moduleName, context, source, cbs) {
  post({ id, op: "stdlibTest", module: moduleName, context, source }, cbs);
}

function postFormat(id, f) {
  ensureWorker();
  formatCbs.set(id, f);
  worker.postMessage(f.msg);
}

function requestFormat(source, cb, op = "format") {
  const id = "f" + ++formatSeq;
  postFormat(id, { cb, msg: { id, op, source } });
}

// requestSem answers a source's semantic tokens and frame lines without
// running it (a block before its first run), which cb hears as (tokens,
// frame); files names a multi-file source's Nomi tabs, as for a run.
// built is the answer the build staged for the block (builtSem), or null.
// While source is the text the page was built with, the answer is the
// staged one and the compiler is not loaded; once the reader has changed
// it, or when the page has none or it does not load, the worker answers.
let semSeq = 0;
function postSem(id, f) {
  ensureWorker();
  semCbs.set(id, f);
  worker.postMessage(f.msg);
}

function requestSem(source, files, cb, built = null) {
  const ask = () => {
    const id = "s" + ++semSeq;
    const msg = files ? { id, op: "sem", source, files } : { id, op: "sem", source };
    postSem(id, { cb, msg });
  };
  if (built?.source !== source) return ask();
  built.answer.then((a) => (a ? cb(a.tokens ?? (files ? {} : []), a.frame ?? (files ? {} : null)) : ask()));
}

// builtSem is what the build staged for a ```nomi-run block as the page
// holds it (prehighlight.mjs, which names its files on the block's <pre>,
// the <pre> in its static view for a block of several files): { source,
// answer, image }. For requestSem, source is the text the block's editor
// asks about before the reader edits it (semRequest of text, the block's
// text) and answer a promise of the analyzer's answer, the file
// data-nomi-sem names, { tokens, frame }, null when it does not load. For
// a block that draws, image is the hash data-nomi-image names, of the
// image of the program as written (dispatchDraw), and otherwise null. For
// a block that sounds, sound is the sound the program as written hands
// over, { voices, seconds }, from data-nomi-voices: its JSON, or the hash
// of a file staged as sound/<hash>.json, as a promise of it, null when it
// does not load; otherwise null. null for a page that names none (the dev
// server).
function builtSem(block, text) {
  const pre = block.matches("[data-nomi-sem]") ? block : block.querySelector("pre[data-nomi-sem]");
  if (!pre) return null;
  const answer = fetch(ASSET(`sem/${pre.dataset.nomiSem}.json`))
    .then((r) => (r.ok ? r.json() : null))
    .catch(() => null);
  const voices = pre.dataset.nomiVoices;
  const sound =
    voices === undefined ? null
    : voices.startsWith("{") ? JSON.parse(voices)
    : fetch(ASSET(`sound/${voices}.json`))
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null);
  return { source: semRequest(text).source, answer, image: pre.dataset.nomiImage ?? null, sound };
}

// --- hover and completion (the language server's answers via the worker) ---
// Each op keeps one request in flight across the page, the latest: an
// answer to an earlier one is dropped. A released request's callback hears
// null.
const asks = { hover: { seq: 0, id: null, cb: null }, complete: { seq: 0, id: null, cb: null } };
function askWorker(op, msg, cb) {
  ensureWorker();
  const a = asks[op];
  a.id = op + ++a.seq;
  a.cb = cb;
  worker.postMessage({ ...msg, id: a.id, op });
}
function answerAsk(m) {
  const a = asks[m.op];
  if (m.id !== a.id) return;
  const cb = a.cb;
  a.id = a.cb = null;
  cb?.(m);
}
function releaseAsks() {
  for (const a of Object.values(asks)) {
    const cb = a.cb;
    a.id = a.cb = null;
    cb?.(null);
  }
}

// With file, source is a multi-file source and (line, col) is a position in
// that tab's own text; the worker analyzes the whole program. line and col
// count from 1, col in characters.
function requestHover(source, line, col, cb, file) {
  const msg = { source, line, col };
  if (file) msg.file = file;
  askWorker("hover", msg, (m) => cb(m?.markdown || ""));
}

// requestCompletion asks for the completions at (line, col) in the tab file
// of source, a multi-file source, positions counted as requestHover counts
// them. cb hears the items, none when the worker has none. The page filters
// them as the reader types on, so a capped answer (cut) asks again only
// once none of them matches.
function requestCompletion(source, file, line, col, cb) {
  askWorker("complete", { source, file, line, col }, (m) => cb(m?.items || []));
}

// tabLabel writes a tab's file name into btn, a file under a directory
// (`csvdata/csvdata.nomi`, a module of its own in the block) with
// the directory muted, so the file's own name reads first.
function tabLabel(btn, name) {
  const slash = name.lastIndexOf("/");
  if (slash < 0) {
    btn.textContent = name;
    return;
  }
  const dir = document.createElement("span");
  dir.className = "nomi-tab-dir";
  dir.textContent = name.slice(0, slash + 1);
  btn.append(dir, document.createTextNode(name.slice(slash + 1)));
}

// A file in a live example is editable only when an edit can change what
// the example prints. readOnlyReason answers why a file is not, the
// tooltip its lock carries, or "" for an editable file: a nomi.toml whose
// only table is [package], and a data file the block's
// fence marks with a `read-only:<glob>` word (globs, from
// data-nomi-read-only), whose contents the program never reads. vmhost's TestTourDoctests holds a
// marked file to that: a run that reads one fails, and so does a run that
// never reads a data file left editable.
function readOnlyReason(file, lang, globs) {
  const base = file.name.slice(file.name.lastIndexOf("/") + 1);
  if (file.base64) return "A binary file; its tab shows only its size";
  if (base === "nomi.toml" && onlyModuleTable(file.body)) {
    return "Only names the module; an edit can't change the output";
  }
  if (globs.some((glob) => globMatch(glob, file.name))) return "Only its name matters to this example";
  return "";
}

// base64Placeholder is the one line a base64 file's tab shows: the size of
// the bytes its section holds.
function base64Placeholder(text) {
  const digits = text.replace(/[^A-Za-z0-9+/]/g, "").length;
  const bytes = Math.floor((digits * 3) / 4);
  return `(a binary file of ${bytes.toLocaleString("en-US")} bytes)`;
}

// onlyModuleTable reports whether a nomi.toml's only table header is
// [package]: comments, blank lines and the module's keys may surround it.
function onlyModuleTable(text) {
  return text.split("\n").every((line) => {
    const t = line.replace(/#.*$/, "").trim();
    return !t.startsWith("[") || t === "[package]";
  });
}

// globMatch is Go's path.Match, which the doctest matches a fence's
// `read-only:` glob with, over a file's path as its `// FILE:` line writes
// it: `*` is any run of characters but `/`, `?` one of them, `[...]` a
// class (`[^...]` its complement, `a-z` a range), and `\` escapes. A
// malformed glob matches nothing; the doctest rejects it.
function globMatch(glob, name) {
  let re = "^";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else if (c === "\\") {
      if (++i >= glob.length) return false;
      re += escapeRegExp(glob[i]);
    } else if (c === "[") {
      const end = glob.indexOf("]", i + 1);
      if (end <= i + 1) return false;
      let body = glob.slice(i + 1, end);
      let negate = false;
      if (body.startsWith("^")) {
        negate = true;
        body = body.slice(1);
        if (body === "") return false;
      }
      re += (negate ? "[^" : "[") + body.replace(/[\]\\^]/g, "\\$&") + "]";
      i = end;
    } else re += escapeRegExp(c);
  }
  try {
    return new RegExp(re + "$").test(name);
  } catch {
    return false;
  }
}

function escapeRegExp(c) {
  return c.replace(/[.*+?^${}()|[\]\\/-]/g, "\\$&");
}

const LOCK_ICON =
  '<svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">' +
  '<rect x="3" y="7" width="10" height="7.5" rx="1.5" fill="currentColor"/>' +
  '<path d="M5.25 7V5a2.75 2.75 0 0 1 5.5 0v2" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>';

// readOnlyMark is the muted lock a read-only file's tab, tree entry and
// path carry, so a file that can't be edited says so before it is
// clicked; its tooltip says why.
function readOnlyMark(reason) {
  const ro = document.createElement("span");
  ro.className = "nomi-ro";
  ro.setAttribute("role", "img");
  ro.setAttribute("aria-label", "Read-only");
  ro.title = reason;
  ro.innerHTML = LOCK_ICON;
  return ro;
}

// tabsNav lays a block's files out as a tab strip in its bar: one tab per
// file, each naming its pane, and the arrow keys, Home and End move along
// it. select(i, focus) shows file i's pane. A page's tab groups use it too
// (tabGroup), each panel a pane.
let tabSeq = 0;
function tabsNav(widget, bar, panes, first, select, controls = null) {
  const tabBar = document.createElement("div");
  tabBar.className = "nomi-tabs";
  tabBar.setAttribute("role", "tablist");
  bar.append(tabBar);
  // Each tab sits in a slot, so the open tab's move arrows (controls) can sit
  // beside it.
  const slots = [];
  const btns = panes.map((p, i) => {
    const slot = document.createElement("span");
    slot.className = "nomi-tab-slot";
    slot.setAttribute("role", "presentation");
    slots.push(slot);
    const btn = document.createElement("button");
    btn.className = "nomi-tab";
    btn.type = "button";
    btn.setAttribute("role", "tab");
    tabLabel(btn, p.file.name);
    if (p.readOnly) {
      btn.title = p.readOnly;
      btn.append(readOnlyMark(p.readOnly));
    }
    p.pane.setAttribute("role", "tabpanel");
    btn.id = `nomi-tab-${++tabSeq}`;
    if (!p.pane.id) p.pane.id = `${btn.id}-panel`;
    btn.setAttribute("aria-controls", p.pane.id);
    p.pane.setAttribute("aria-labelledby", btn.id);
    slot.append(btn);
    tabBar.appendChild(slot);
    btn.addEventListener("click", () => {
      activate(i);
      select(i, true);
    });
    return btn;
  });
  const activate = (i) => {
    btns.forEach((btn, j) => {
      const active = i === j;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-selected", String(active));
      btn.tabIndex = active ? 0 : -1;
    });
    if (controls) slots[i].append(controls);
  };
  // hide leaves out of the strip the file the split's second pane shows.
  const hide = (gone) => {
    slots.forEach((slot, k) => {
      slot.hidden = gone.includes(k);
    });
  };
  activate(first);
  tabBar.addEventListener("keydown", (ev) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, Home: 1, End: -1 }[ev.key];
    if (!step) return;
    const at = btns.indexOf(document.activeElement);
    if (at < 0) return;
    ev.preventDefault();
    // Home looks from before the first tab, End from after the last.
    let next = { Home: -1, End: btns.length }[ev.key] ?? at;
    do {
      next = (next + step + btns.length) % btns.length;
    } while (slots[next].hidden && next !== at);
    activate(next);
    select(next, false);
    btns[next].focus();
  });
  return { activate, hide };
}

// treeNav lays a block's files out as a tree in a column beside the editor:
// each directory a folder, open at first, setup files muted after the
// others. The bar names the open file. On a narrow screen the tree is a
// menu that the bar's file button opens.
let navSeq = 0;
function treeNav(widget, bar, panes, first, select, controls = null) {
  const nav = document.createElement("nav");
  nav.className = "nomi-tree";
  nav.id = "nomi-tree-" + ++navSeq;
  nav.setAttribute("aria-label", "Files");

  const menu = document.createElement("button");
  menu.type = "button";
  menu.className = "nomi-filemenu";
  menu.setAttribute("aria-expanded", "false");
  menu.setAttribute("aria-controls", nav.id);
  const path = document.createElement("span");
  path.className = "nomi-path";
  bar.append(menu, path);
  // The open file's move arrows sit after its name.
  if (controls) bar.append(controls);

  // Folders, from the files' paths, in the block's order (fileTree).
  const fileBtns = [];
  const build = (node, depth) => {
    const ul = document.createElement("ul");
    for (const [name, child] of node.dirs) {
      const li = document.createElement("li");
      const folder = document.createElement("button");
      folder.type = "button";
      folder.className = "nomi-tree-folder";
      folder.setAttribute("aria-expanded", "true");
      folder.style.setProperty("--depth", depth);
      folder.textContent = name + "/";
      const sub = build(child, depth + 1);
      folder.addEventListener("click", () => {
        const open = folder.getAttribute("aria-expanded") !== "true";
        folder.setAttribute("aria-expanded", String(open));
        sub.hidden = !open;
      });
      li.append(folder, sub);
      ul.append(li);
    }
    for (const i of node.files) {
      const p = panes[i];
      const li = document.createElement("li");
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "nomi-tree-file" +
        (isSetupFile(p.file.name) ? " is-setup" : "") +
        (p.readOnly ? " is-readonly" : "");
      btn.style.setProperty("--depth", depth);
      btn.textContent = p.file.name.slice(p.file.name.lastIndexOf("/") + 1);
      if (p.readOnly) {
        btn.title = p.readOnly;
        btn.append(readOnlyMark(p.readOnly));
      }
      btn.addEventListener("click", () => {
        activate(i);
        setOpen(false);
        select(i, true);
      });
      fileBtns[i] = btn;
      li.append(btn);
      ul.append(li);
    }
    return ul;
  };
  nav.append(build(fileTree(panes.map((p) => p.file.name)), 0));

  const activate = (i) => {
    fileBtns.forEach((btn, j) => {
      btn.classList.toggle("is-active", i === j);
      if (i === j) btn.setAttribute("aria-current", "true");
      else btn.removeAttribute("aria-current");
    });
    const p = panes[i];
    for (const el of [path, menu]) {
      el.textContent = "";
      tabLabel(el, p.file.name);
      if (p.readOnly) el.append(readOnlyMark(p.readOnly));
    }
    menu.setAttribute("aria-label", `File: ${p.file.name}. Choose another file`);
  };
  activate(first);

  // The narrow-screen menu: the tree drops down under the bar.
  const onOutside = (ev) => {
    if (!nav.contains(ev.target) && !menu.contains(ev.target)) setOpen(false);
  };
  const setOpen = (open) => {
    if (open === widget.classList.contains("is-tree-open")) return;
    widget.classList.toggle("is-tree-open", open);
    menu.setAttribute("aria-expanded", String(open));
    if (open) {
      const wr = widget.getBoundingClientRect();
      nav.style.top = bar.getBoundingClientRect().bottom - wr.top - widget.clientTop + "px";
      document.addEventListener("pointerdown", onOutside, true);
      (nav.querySelector(".nomi-tree-file.is-active") || nav.querySelector("button"))?.focus();
    } else {
      document.removeEventListener("pointerdown", onOutside, true);
    }
  };
  menu.addEventListener("click", () => setOpen(!widget.classList.contains("is-tree-open")));
  widget.closeFileMenu = () => {
    if (!widget.classList.contains("is-tree-open")) return false;
    setOpen(false);
    menu.focus();
    return true;
  };

  nav.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape" && widget.closeFileMenu()) {
      ev.preventDefault();
      ev.stopPropagation();
      return;
    }
    const btn = ev.target.closest("button");
    if (!btn) return;
    if (btn.classList.contains("nomi-tree-folder")) {
      const open = btn.getAttribute("aria-expanded") === "true";
      if ((ev.key === "ArrowLeft" && open) || (ev.key === "ArrowRight" && !open)) {
        ev.preventDefault();
        btn.click();
        return;
      }
    }
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp" && ev.key !== "Home" && ev.key !== "End") return;
    const shown = [...nav.querySelectorAll("button")].filter((b) => b.getClientRects().length > 0);
    const at = shown.indexOf(btn);
    if (at < 0) return;
    ev.preventDefault();
    const next = ev.key === "Home" ? 0
      : ev.key === "End" ? shown.length - 1
      : Math.min(shown.length - 1, Math.max(0, at + (ev.key === "ArrowDown" ? 1 : -1)));
    shown[next].focus();
  });
  widget.prepend(nav);
  return { activate };
}

// --- the large view: one shared <dialog> the widget is moved into ---
let modal = null;
function modalDialog() {
  if (modal) return modal;
  const dialog = document.createElement("dialog");
  dialog.className = "nomi-modal";
  dialog.setAttribute("aria-labelledby", "nomi-modal-title");
  const frame = document.createElement("div");
  frame.className = "nomi-modal-frame";
  const head = document.createElement("div");
  head.className = "nomi-modal-head";
  const title = document.createElement("h2");
  title.className = "nomi-modal-title";
  title.id = "nomi-modal-title";
  const close = document.createElement("button");
  close.type = "button";
  close.className = "nomi-modal-close";
  close.setAttribute("aria-label", "Close");
  close.title = "Close (Esc)";
  close.innerHTML = CLOSE_ICON;
  head.append(title, close);
  const body = document.createElement("div");
  body.className = "nomi-modal-body";
  frame.append(head, body);
  dialog.append(frame);
  document.body.append(dialog);
  modal = { dialog, title, body, current: null };

  close.addEventListener("click", () => dialog.close());
  // A click on the backdrop lands on the dialog itself, since the frame
  // fills it. A drag that starts in the editor and ends outside does not
  // count.
  let downOnBackdrop = false;
  dialog.addEventListener("pointerdown", (ev) => {
    downOnBackdrop = ev.target === dialog;
  });
  dialog.addEventListener("click", (ev) => {
    if (ev.target === dialog && downOnBackdrop) dialog.close();
    downOnBackdrop = false;
  });
  // Esc closes an open file menu first, then the view. From inside an
  // editor, the first Esc leaves the editor instead (tabKeys).
  dialog.addEventListener("cancel", (ev) => {
    if (escapeClaimed || modal.current?.widget.closeFileMenu?.()) ev.preventDefault();
  });
  dialog.addEventListener("close", closeModal);
  return modal;
}

// scrollState records where each scrolled element in root is scrolled to;
// moving an element out of the document and back resets its scroll.
function scrollState(root) {
  const state = [];
  for (const el of [root, ...root.querySelectorAll("*")]) {
    if (el.scrollTop || el.scrollLeft) state.push([el, el.scrollTop, el.scrollLeft]);
  }
  return () => {
    for (const [el, top, left] of state) {
      el.scrollTop = top;
      el.scrollLeft = left;
    }
  };
}

// blockTitle names a block in the large view by the heading of the section
// it is in.
function blockTitle(el) {
  for (; el && el !== document.body; el = el.parentElement) {
    for (let s = el.previousElementSibling; s; s = s.previousElementSibling) {
      const h = s.matches("h1, h2, h3, h4") ? s : [...s.querySelectorAll("h1, h2, h3, h4")].pop();
      if (h) return h.textContent.trim();
    }
  }
  return document.title;
}

// openModal moves the widget, not a copy of it, into the large view, so its
// edits, its run and its output carry over, and closeModal puts it back.
function openModal(widget, opener) {
  const m = modalDialog();
  if (m.current) return;
  hideTooltip();
  widget.closeFileMenu?.();
  const restoreScroll = scrollState(widget);
  const focused = widget.contains(document.activeElement) ? document.activeElement : null;
  const placeholder = document.createElement("div");
  placeholder.className = "nomi-modal-placeholder";
  placeholder.style.height = widget.offsetHeight + "px";
  widget.replaceWith(placeholder);
  m.title.textContent = blockTitle(placeholder);
  m.body.append(widget);
  widget.classList.add("is-modal");
  // The live dot and the formatting chip describe the whole example, so the
  // large view, whose editor may be split, shows them in the output's
  // header; closing it puts them back.
  const live = widget.querySelector(".nomi-live-controls");
  const head = widget.querySelector(".nomi-out-head");
  let liveHome = null;
  if (live && head) {
    liveHome = { parent: live.parentElement, next: live.nextSibling };
    head.append(live);
  }
  const place = head ? outPlaceButton(widget) : null;
  if (place) head.append(place);
  m.current = { widget, placeholder, opener, restoreScroll, live, liveHome, place };
  document.documentElement.classList.add("nomi-modal-open");
  m.dialog.showModal();
  // The editor's split, the output's place and then the bars, which measure
  // the panes, go in once the dialog is shown.
  widget.onModalOpen?.();
  const chosen = outPlace();
  widget.classList.toggle("nomi-out-below", chosen ? chosen === "below" : !!widget.pairedFiles?.());
  place?.refresh();
  addSplitters(widget);
  restoreScroll();
  editorOf(widget, focused)?.focus({ preventScroll: true });
}

// editorOf answers the editor a moved widget gives focus to: the one that
// had it, focused, or the one its open tab shows.
function editorOf(widget, focused) {
  return focused?.matches("textarea") ? focused : widget.querySelector(".nomi-editor:not([hidden]) textarea");
}

function closeModal() {
  const m = modal;
  if (!m?.current) return;
  // The page's view of the widget comes back scrolled as it was left.
  const { widget, placeholder, opener, restoreScroll, live, liveHome, place } = m.current;
  if (liveHome) liveHome.parent.insertBefore(live, liveHome.next);
  place?.remove();
  widget.classList.remove("nomi-out-below");
  hideTooltip();
  widget.closeFileMenu?.();
  m.current = null;
  widget.onModalClose?.();
  widget.classList.remove("is-modal");
  removeSplitters(widget);
  placeholder.replaceWith(widget);
  document.documentElement.classList.remove("nomi-modal-open");
  restoreScroll();
  opener.focus({ preventScroll: true });
}

// --- the output's place in the large view ---

// The output sits right of the code or below it, as the reader last chose,
// kept for the rest of the visit like the pane sizes. Until the reader
// chooses, it sits on the right, except below a solution and its test
// opened side by side (pairedFiles in splitPanes). Below, it spans the code
// (both groups of a split editor) but not the file tree. A narrow screen
// always stacks it, so the button hides there.
const OUT_PLACE_KEY = "nomi-out-place";
function outPlace() {
  try {
    return sessionStorage.getItem(OUT_PLACE_KEY);
  } catch {
    return null;
  }
}
function outPlaceButton(widget) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "nomi-move-btn nomi-out-place";
  const show = () => {
    const below = widget.classList.contains("nomi-out-below");
    const label = below ? "Move the output to the right" : "Move the output below the code";
    btn.setAttribute("aria-label", label);
    btn.title = label;
    btn.innerHTML = arrowIcon(MOVE_ARROWS[below ? "right" : "below"][1]);
  };
  btn.addEventListener("click", (ev) => {
    ev.stopPropagation();
    const below = !widget.classList.contains("nomi-out-below");
    try {
      sessionStorage.setItem(OUT_PLACE_KEY, below ? "below" : "right");
    } catch {}
    removeSplitters(widget);
    widget.classList.toggle("nomi-out-below", below);
    addSplitters(widget);
    show();
  });
  btn.refresh = show;
  return btn;
}

// --- resizing the large view's panes ---

// The sizes a reader chose, in pixels, kept for the rest of the visit: the
// file tree's width, and the output's width beside the code or its height
// below it.
const SPLIT_KEYS = { tree: "nomi-split-tree", out: "nomi-split-out", outh: "nomi-split-out-h" };
const SPLIT_PROPS = { tree: "--nomi-tree-w", out: "--nomi-out-w", outh: "--nomi-out-h" };
function savedSize(which) {
  try {
    const n = Number(sessionStorage.getItem(SPLIT_KEYS[which]));
    return n > 0 ? n : null;
  } catch {
    return null;
  }
}
function saveSize(which, px) {
  try {
    sessionStorage.setItem(SPLIT_KEYS[which], String(Math.round(px)));
  } catch {}
}

// clampSize keeps the tree between 8rem and 24rem, the output at least
// 12rem wide beside the code and the code at least 20rem wide between them;
// below the code, the output at least 6rem tall and the code at least 10rem.
function clampSize(widget, which, px) {
  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const rect = widget.getBoundingClientRect();
  if (which === "outh") return Math.max(6 * rem, Math.min(rect.height - 10 * rem, px));
  const tree = widget.querySelector('.nomi-split[data-split="tree"]') ? paneSize(widget, "tree") : 0;
  const out = widget.classList.contains("nomi-out-below") ? 0 : paneSize(widget, "out");
  const room = rect.width - 20 * rem - (which === "tree" ? out : tree);
  const min = which === "tree" ? 8 * rem : 12 * rem;
  const max = which === "tree" ? Math.min(24 * rem, room) : room;
  return Math.max(min, Math.min(max, px));
}
function paneSize(widget, which) {
  const pane = widget.querySelector(which === "tree" ? ".nomi-tree" : ".nomi-out-panel");
  if (!pane) return 0;
  const rect = pane.getBoundingClientRect();
  return which === "outh" ? rect.height : rect.width;
}
function setSize(widget, which, px) {
  const size = clampSize(widget, which, px);
  widget.style.setProperty(SPLIT_PROPS[which], size + "px");
  widget.querySelector(`.nomi-split[data-split="${which}"]`)?.setAttribute("aria-valuenow", String(Math.round(size)));
  return size;
}

// addSplitters puts a bar between the tree and the editor (when the block
// has a tree) and between the editor and the output: an upright bar when
// the output is beside the code, a flat one when it is below.
function addSplitters(widget) {
  const out = widget.classList.contains("nomi-out-below") ? "outh" : "out";
  const kinds = widget.classList.contains("nomi-has-tree") ? ["tree", out] : [out];
  for (const which of kinds) {
    const bar = document.createElement("div");
    bar.className = "nomi-split";
    bar.dataset.split = which;
    bar.tabIndex = 0;
    bar.setAttribute("role", "separator");
    bar.setAttribute("aria-orientation", which === "outh" ? "horizontal" : "vertical");
    bar.setAttribute("aria-label", which === "tree" ? "Resize the file list" : "Resize the output");
    widget.append(bar);
    bar.addEventListener("pointerdown", (ev) => {
      ev.preventDefault();
      bar.setPointerCapture(ev.pointerId);
      bar.classList.add("is-dragging");
      const move = (e) => {
        const rect = widget.getBoundingClientRect();
        const px = which === "tree" ? e.clientX - rect.left : which === "out" ? rect.right - e.clientX : rect.bottom - e.clientY;
        setSize(widget, which, px);
      };
      const up = (e) => {
        bar.releasePointerCapture(e.pointerId);
        bar.classList.remove("is-dragging");
        bar.removeEventListener("pointermove", move);
        bar.removeEventListener("pointerup", up);
        bar.removeEventListener("pointercancel", up);
        saveSize(which, paneSize(widget, which));
      };
      bar.addEventListener("pointermove", move);
      bar.addEventListener("pointerup", up);
      bar.addEventListener("pointercancel", up);
    });
    // Arrow keys move the bar 16px, 64px with Shift: Left and Right for an
    // upright bar, Up and Down for a flat one, always in the arrow's direction.
    const keys = which === "outh" ? ["ArrowUp", "ArrowDown"] : ["ArrowLeft", "ArrowRight"];
    bar.addEventListener("keydown", (ev) => {
      if (!keys.includes(ev.key)) return;
      ev.preventDefault();
      const step = (ev.shiftKey ? 64 : 16) * (ev.key === keys[0] ? -1 : 1);
      const now = paneSize(widget, which);
      saveSize(which, setSize(widget, which, which === "tree" ? now + step : now - step));
    });
  }
  for (const which of kinds) {
    const saved = savedSize(which);
    if (saved) setSize(widget, which, saved);
    else widget.querySelector(`.nomi-split[data-split="${which}"]`).setAttribute("aria-valuenow", String(Math.round(paneSize(widget, which))));
  }
}

function removeSplitters(widget) {
  for (const bar of widget.querySelectorAll(".nomi-split")) bar.remove();
  for (const prop of Object.values(SPLIT_PROPS)) widget.style.removeProperty(prop);
}

// --- splitting the large view's editor ---

// splitPanes lets a multi-file example show its files in two groups in the
// large view, each a pane with its own tabs. The open tab of a group carries
// arrows for the moves it can make: in a lone group of several files, right
// and down, which split the tab off into a new group on that side; in a
// split, one arrow pointing at the other group, which moves the tab there.
// A group that a move empties closes, and the example is one group again.
// (A group on the left or above would be the same split with the groups
// swapped.) A pane is the file's own editor moved between the two places,
// so its text, highlighting and listeners go with it. Leaving the large
// view and coming back keeps the split while the page is open; the inline
// editor, which grows to its code, never splits.
const MOVE_ARROWS = {
  right: ["Move {} to a pane on the right", "M6 3l5 5-5 5"],
  below: ["Move {} to a pane below", "M3 6l5 5 5-5"],
  left: ["Move {} to the pane on the left", "M10 3L5 8l5 5"],
  above: ["Move {} to the pane above", "M3 10l5-5 5 5"],
};
function arrowIcon(path) {
  return `<svg viewBox="0 0 16 16" width="12" height="12" aria-hidden="true"><path d="${path}" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
}
function moveArrows(sides, file, onMove) {
  const span = document.createElement("span");
  span.className = "nomi-move-controls";
  for (const where of sides) {
    const [label, path] = MOVE_ARROWS[where];
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "nomi-move-btn";
    btn.setAttribute("aria-label", label.replace("{}", file));
    btn.title = btn.getAttribute("aria-label");
    btn.innerHTML = arrowIcon(path);
    btn.addEventListener("click", (ev) => {
      ev.stopPropagation();
      onMove(where);
    });
    span.append(btn);
  }
  return span;
}
function splitPanes(widget, main, bar, editors, panes, first) {
  // a is the main group's open file; the second group holds the files in
  // second, b its open one, on side ("right" or "below").
  let a = first;
  let second = [];
  let b = -1;
  let side = null;
  let wrapper = null;
  let paneA = null;
  let other = null;
  let strip = null;
  let kept = null;
  const api = { nav: null };
  // The main group's arrows go in a slot nav gives them, beside its open tab.
  const controls = document.createElement("span");
  controls.className = "nomi-move-slot";

  const inMain = (j) => !second.includes(j);
  const mainCount = () => panes.length - second.length;
  // nextIn is the file a group opens when its own leaves: the next one in
  // the block that stays in the group, preferring one that is not a setup
  // file.
  const nextIn = (from, stays) => {
    let fallback = -1;
    for (let k = 1; k < panes.length; k++) {
      const j = (from + k) % panes.length;
      if (!stays(j)) continue;
      if (!isSetupFile(panes[j].file.name)) return j;
      if (fallback < 0) fallback = j;
    }
    return fallback;
  };

  const render = () => {
    panes.forEach((p, j) => {
      const inB = side && second.includes(j);
      const home = inB ? other : editors;
      if (p.pane.parentElement !== home) home.append(p.pane);
      p.pane.hidden = !(j === a || (inB && j === b));
    });
    api.nav?.hide?.(side ? second : []);
    api.nav?.activate(a);
    const mainSides = side ? [side] : panes.length > 1 ? ["right", "below"] : [];
    controls.replaceChildren(moveArrows(mainSides, panes[a].file.name, (where) => moveFromMain(where)));
    if (strip) {
      strip.replaceChildren();
      for (const j of second) {
        const slot = document.createElement("span");
        slot.className = "nomi-tab-slot";
        slot.setAttribute("role", "presentation");
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "nomi-tab" + (j === b ? " is-active" : "");
        btn.setAttribute("role", "tab");
        btn.setAttribute("aria-selected", String(j === b));
        btn.tabIndex = j === b ? 0 : -1;
        tabLabel(btn, panes[j].file.name);
        if (panes[j].readOnly) {
          btn.title = panes[j].readOnly;
          btn.append(readOnlyMark(panes[j].readOnly));
        }
        btn.addEventListener("click", () => {
          b = j;
          render();
          panes[j].ta.focus({ preventScroll: true });
        });
        slot.append(btn);
        if (j === b) {
          slot.append(moveArrows([side === "right" ? "left" : "above"], panes[j].file.name, () => moveFromSecond()));
        }
        strip.append(slot);
      }
    }
  };

  const build = (where) => {
    side = where;
    wrapper = document.createElement("div");
    wrapper.className = `nomi-panes is-${where}`;
    const divider = document.createElement("div");
    divider.className = "nomi-pane-divider";
    divider.tabIndex = 0;
    divider.setAttribute("role", "separator");
    divider.setAttribute("aria-orientation", where === "right" ? "vertical" : "horizontal");
    divider.setAttribute("aria-label", "Resize the split");
    const box = document.createElement("div");
    box.className = "nomi-pane-b";
    strip = document.createElement("div");
    strip.className = "nomi-tabs nomi-pane-bar";
    strip.setAttribute("role", "tablist");
    other = document.createElement("div");
    other.className = "nomi-editors";
    box.append(strip, other);
    // Each group is its tabs over its editor, so the two tab strips sit on
    // one row when the groups are side by side.
    paneA = document.createElement("div");
    paneA.className = "nomi-pane-a";
    editors.replaceWith(wrapper);
    paneA.append(bar, editors);
    wrapper.append(paneA, divider, box);
    resizable(divider);
  };
  const unbuild = () => {
    if (!side) return;
    side = null;
    second = [];
    b = -1;
    // The panes go home before the wrapper leaves, so none leaves with it.
    for (const p of panes) if (p.pane.parentElement !== editors) editors.append(p.pane);
    wrapper.replaceWith(bar, editors);
    wrapper = paneA = other = strip = null;
  };

  // moveFromMain moves the main group's open file: into a new group on that
  // side, or, while split, into the second group. A main group the move
  // empties hands the split's files back as one group.
  const moveFromMain = (where) => {
    const moved = a;
    if (!side) {
      build(where);
      second = [moved];
      b = moved;
      a = nextIn(moved, (j) => j !== moved);
    } else if (mainCount() === 1) {
      unbuild();
      a = moved;
    } else {
      second = [...second, moved];
      b = moved;
      a = nextIn(moved, (j) => inMain(j) && j !== moved);
    }
    render();
    panes[moved].ta.focus({ preventScroll: true });
  };
  // moveFromSecond moves the second group's open file into the main group,
  // and closes the second group when it empties.
  const moveFromSecond = () => {
    const moved = b;
    second = second.filter((j) => j !== moved);
    if (second.length === 0) unbuild();
    else b = nextIn(moved, (j) => second.includes(j));
    a = moved;
    render();
    panes[moved].ta.focus({ preventScroll: true });
  };

  // The divider moves by dragging, or by the arrow keys in steps of 5%
  // (20% with Shift); each pane keeps at least a fifth of the room.
  // --nomi-split-a is the main group's share.
  const resizable = (divider) => {
    const across = () => side === "right";
    const set = (frac) => {
      const f = Math.max(0.2, Math.min(0.8, frac));
      wrapper.style.setProperty("--nomi-split-a", `${(f * 100).toFixed(1)}%`);
      divider.setAttribute("aria-valuenow", String(Math.round(f * 100)));
    };
    const share = () => {
      const r = wrapper.getBoundingClientRect();
      const e = paneA.getBoundingClientRect();
      return across() ? e.width / r.width : e.height / r.height;
    };
    set(0.5);
    divider.addEventListener("pointerdown", (ev) => {
      ev.preventDefault();
      divider.setPointerCapture(ev.pointerId);
      divider.classList.add("is-dragging");
      const move = (e) => {
        const r = wrapper.getBoundingClientRect();
        set(across() ? (e.clientX - r.left) / r.width : (e.clientY - r.top) / r.height);
      };
      const up = (e) => {
        divider.releasePointerCapture(e.pointerId);
        divider.classList.remove("is-dragging");
        divider.removeEventListener("pointermove", move);
        divider.removeEventListener("pointerup", up);
        divider.removeEventListener("pointercancel", up);
      };
      divider.addEventListener("pointermove", move);
      divider.addEventListener("pointerup", up);
      divider.addEventListener("pointercancel", up);
    });
    divider.addEventListener("keydown", (ev) => {
      const back = across() ? "ArrowLeft" : "ArrowUp";
      const fwd = across() ? "ArrowRight" : "ArrowDown";
      if (ev.key !== back && ev.key !== fwd) return;
      ev.preventDefault();
      set(share() + (ev.shiftKey ? 0.2 : 0.05) * (ev.key === back ? -1 : 1));
    });
  };

  // pairedFiles answers whether the block is a solution and its test: two
  // Nomi files besides any setup file, one of which holds `test` or `group`
  // blocks, in a large view wide enough to show each at about 70 columns. A
  // file whose only tests are attached `//!` tests is a solution, not a test
  // to show beside one. Which files' tests run is the compiler's answer
  // (vmhost.LoadMarked), not this one. The large view opens such a block the first time with the solution on the left and the
  // test on the right, and the output below them.
  const PAIRED_MIN_WIDTH = 1100;
  const paired = () => {
    const code = panes.map((p, j) => j).filter((j) => !isSetupFile(panes[j].file.name));
    if (code.length !== 2 || !code.every((j) => panes[j].file.name.endsWith(".nomi"))) return null;
    const tests = code.filter((j) => /^(test|group)\s/m.test(panes[j].ta.value));
    if (tests.length !== 1) return null;
    if (widget.getBoundingClientRect().width < PAIRED_MIN_WIDTH) return null;
    return { solution: code.find((j) => j !== tests[0]), test: tests[0] };
  };
  widget.pairedFiles = () => side === "right" && !!paired();
  let opened = false;

  // Leaving the large view puts every file back in one group and keeps the
  // split, which the large view opens with again.
  widget.onModalOpen = () => {
    const first = !opened;
    opened = true;
    const pair = first && !kept ? paired() : null;
    if (pair) {
      build("right");
      second = [pair.test];
      b = pair.test;
      a = pair.solution;
      render();
      return;
    }
    if (!kept) return;
    const k = kept;
    kept = null;
    build(k.side);
    second = k.second;
    b = k.b;
    a = inMain(k.a) ? k.a : nextIn(k.a, inMain);
    render();
  };
  widget.onModalClose = () => {
    kept = side ? { side, second, b, a } : null;
    unbuild();
    render();
  };

  return Object.assign(api, {
    controls,
    // show opens file i where it sits: in the second group when it is
    // there (a file tree lists every file), else in the main group.
    show(i) {
      if (side && second.includes(i)) b = i;
      else a = i;
      render();
    },
    render,
  });
}

// SINGLE_FILE is the file a single-file block is, as its bar and the wasm
// (cmd/nomi-wasm's singleFile) name it.
const SINGLE_FILE = "main.nomi";

// Help tooltip for the live-indicator dot — same look as the LSP hover
// (it reuses showTooltip / hideTooltip). The dot itself is the pulsing
// accent indicator in the widget's top-right corner.
const LIVE_HELP_HTML =
  "<p><strong>Interactive code.</strong> Edits run automatically as you type.</p>" +
  "<p>Hover any identifier in the code for its signature and docs. Ctrl+Space lists what can go at the cursor.</p>" +
  "<p>Tab indents. Press Esc, then Tab, to move focus out of the editor.</p>";
// The same tooltip for a ```nomi-run manual block's Run button: the block
// runs only when asked.
const MANUAL_HELP_HTML =
  "<p><strong>Interactive code.</strong> This example takes a moment to run, so edits run when you press <strong>Run</strong> (or Ctrl+Enter).</p>" +
  "<p>Hover any identifier in the code for its signature and docs. Ctrl+Space lists what can go at the cursor.</p>" +
  "<p>Tab indents. Press Esc, then Tab, to move focus out of the editor.</p>";

// chipped wraps a static block's <pre> in the element that carries its
// language chip, so the chip stays put while the <pre> scrolls sideways.
function chipped(pre, chip) {
  const box = document.createElement("div");
  box.className = `nomi-chip nomi-chip-${chip}`;
  box.append(pre);
  return box;
}

// outputPanel builds the output area: a header holding its heading (and,
// for a ```nomi-run manual block, the Run button) over the <pre> a run
// writes into.
let panelSeq = 0;
function outputPanel(label) {
  const panel = document.createElement("div");
  panel.className = "nomi-out-panel";
  panel.setAttribute("role", "region");
  const head = document.createElement("div");
  head.className = "nomi-out-head";
  const title = document.createElement("span");
  title.className = "nomi-out-title";
  title.id = "nomi-out-" + ++panelSeq;
  title.textContent = label;
  panel.setAttribute("aria-labelledby", title.id);
  // A ```nomi-run manual block's note that the panel shows its recorded
  // output, not a run's.
  const note = document.createElement("span");
  note.className = "nomi-out-note";
  note.hidden = true;
  // A run's status while it is in flight: "Loading Nomi…" while the worker
  // loads, then "Running…" and the seconds since it started. The line is
  // hidden from screen readers; the live region beside it announces each
  // phase once, not each second.
  const status = document.createElement("span");
  status.className = "nomi-out-status";
  status.setAttribute("aria-hidden", "true");
  status.hidden = true;
  const statusText = document.createElement("span");
  const statusClock = document.createElement("span");
  statusClock.className = "nomi-out-clock";
  status.append(statusText, statusClock);
  const announce = document.createElement("span");
  announce.className = "nomi-sr-only";
  announce.setAttribute("role", "status");
  announce.setAttribute("aria-live", "polite");
  head.append(title, note, status, announce);
  const out = document.createElement("pre");
  out.className = "nomi-out";
  out.setAttribute("aria-live", "polite");
  panel.append(head, out);
  let current = null; // the run whose status shows
  const clearStatus = () => {
    if (!current) return;
    clearTimeout(current.timer);
    clearInterval(current.tick);
    current = null;
    status.hidden = true;
    statusText.textContent = "";
    statusClock.textContent = "";
    announce.textContent = "";
    out.classList.remove("is-dimmed");
  };
  return {
    panel,
    head,
    out,
    // beginRun shows a run's status after delay ms (at once for 0) and dims
    // the output it will replace. The answer's loading and started move it
    // between its phases, and end clears it; a later beginRun replaces it.
    beginRun(delay) {
      clearStatus();
      const run = { shown: false, startedAt: null, timer: null, tick: null };
      current = run;
      const paint = () => {
        if (!run.shown) return;
        const text = run.startedAt === null ? LOADING_STATUS : RUNNING_STATUS;
        if (statusText.textContent !== text) {
          statusText.textContent = text;
          announce.textContent = text;
        }
        const secs = run.startedAt === null ? 0 : Math.floor((Date.now() - run.startedAt) / 1000);
        statusClock.textContent = secs > 0 ? " " + secs + "s" : "";
      };
      const show = () => {
        run.shown = true;
        status.hidden = false;
        out.classList.add("is-dimmed");
        paint();
      };
      if (delay > 0) run.timer = setTimeout(show, delay);
      else show();
      return {
        loading() {
          if (current !== run) return;
          clearInterval(run.tick);
          run.startedAt = null;
          paint();
        },
        started() {
          if (current !== run) return;
          clearInterval(run.tick);
          run.startedAt = Date.now();
          run.tick = setInterval(paint, 1000);
          paint();
        },
        end() {
          if (current === run) clearStatus();
        },
      };
    },
    // setHeading names what the panel shows: "Didn't compile" over a
    // program's diagnostics (stage "compile"), the label over anything a
    // run printed, a run that stopped included.
    setHeading(stage) {
      const compile = stage === "compile";
      title.textContent = compile ? COMPILE_HEADING : label;
      title.classList.toggle("is-compile-error", compile);
    },
    setNote(text) {
      note.textContent = text || "";
      note.hidden = !text;
    },
  };
}

// The note over a ```nomi-run manual block's output before its first run,
// naming the button that runs it (runWord).
const recordedNote = (word) => "Recorded output. Press " + word + " to run it.";
const unrecordedNote = (word) => "Press " + word + " to run it.";

// runWord is the word on the button that runs a block: Play on a picture
// with a time control (drawingStage), else Run.
const runWord = (stage) => (stage?.control ? "Play" : "Run");

// The output panel's heading over a program that did not compile.
const COMPILE_HEADING = "Didn't compile";

// A compile error's first line: the file, line and column it is at.
const COMPILE_ERROR = /^[^\s:]+\.nomi:\d+:\d+: /;
// The last line of a process exit's failure, after its message.
const EXIT_STATUS = /^exit status (\d+)$/;

// showRecorded fills a block's output panel before its first run with the
// output its expect block records, which the build carries in a hidden span
// (rehype-shiki.mjs), as showOutput shows a run of the block as written.
// A ```nomi-run error block's record is a compile error, or the run's
// output and then its failure (internal/doctest's Shown), told apart by
// shape: a compile error's first line names a file, line and column, and
// a run's failure is its last line, or its last two when the last is `exit
// status N`. TestTourDoctests holds every error block to that split (its
// recordedFailure keeps the same rule). A manual block's panel, one with a
// button that runs it (button, the word on it, or null), says the output is
// recorded, and one with no record (null) shows only the note.
function showRecorded(panel, recorded, expectError, button, parser, query) {
  if (recorded === null) {
    panel.out.textContent = "";
    panel.setHeading("");
    panel.setNote(unrecordedNote(button ?? "Run"));
    return;
  }
  let output = recorded;
  let error = "";
  let stage = "";
  if (expectError) {
    const lines = recorded.split("\n");
    if (COMPILE_ERROR.test(lines[0])) {
      output = "";
      error = recorded;
      stage = "compile";
    } else {
      const n = lines.length >= 2 && EXIT_STATUS.test(lines[lines.length - 1]) ? 2 : 1;
      output = lines.slice(0, -n).join("\n");
      error = lines.slice(-n).join("\n");
      stage = "run";
    }
  }
  if (output) output += "\n";
  showOutput(panel, output, error, stage, parser, query);
  panel.setNote(button ? recordedNote(button) : "");
  // What the panel shows is the record, not a run's output: a build block
  // collapsed where it was written puts it away with its code (tour.css),
  // and the next showOutput, a run's, brings the panel back.
  panel.panel.classList.add("is-recorded");
}

// A ```nomi-run predict block asks the reader what it will do before it
// shows them. holdForPrediction puts PREDICT_PROMPT and a Show me button in
// its output panel in place of everything else there (the record
// showRecorded wrote, and a block's picture), and makes its editors
// read-only. Show me takes them away, gives the editors back, and calls
// reveal, which draws a block's picture once its canvas has a box. It also
// shows what the page says after the block, which the build holds in a
// .nomi-predict-answer after the block (rehype-shiki.mjs, holdAnswer).
function holdForPrediction(panel, editors, reveal) {
  const held = editors.filter((ta) => !ta.readOnly);
  for (const ta of held) ta.readOnly = true;
  const cover = document.createElement("div");
  cover.className = "nomi-predict";
  const prompt = document.createElement("p");
  prompt.textContent = PREDICT_PROMPT;
  const button = document.createElement("button");
  button.type = "button";
  button.className = "nomi-lesson-button";
  button.textContent = PREDICT_BUTTON;
  cover.append(prompt, button);
  panel.panel.classList.add("is-predicting");
  panel.panel.append(cover);
  button.addEventListener("click", () => {
    cover.remove();
    panel.panel.classList.remove("is-predicting");
    for (const ta of held) ta.readOnly = false;
    for (let at = panel.panel; at; at = at.parentElement) {
      const next = at.nextElementSibling;
      if (next?.classList.contains("nomi-predict-answer")) {
        next.classList.remove("is-held");
        break;
      }
    }
    reveal();
    // The button is gone, so focus moves to what it showed.
    panel.panel.tabIndex = -1;
    panel.panel.focus({ preventScroll: true });
  });
}

// recordedOf answers the recorded output a ```nomi-run block's <pre>
// carries ("" for a block that prints nothing), or null for a block the
// build gave none.
function recordedOf(pre) {
  const span = pre.querySelector("span[data-nomi-recorded]");
  return span ? span.textContent : null;
}

const EXPAND_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';
const CLOSE_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<path d="M3.5 3.5l9 9M12.5 3.5l-9 9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';

// Lines of code, the middle two indented: the Format button's icon.
const FORMAT_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<path d="M2.5 3.5h11M5.5 6.5h8M5.5 9.5h6M2.5 12.5h9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';
const FORMAT_LABEL = "Format the code (Shift+Alt+F)";

// A question mark in a ring: the keys hint's mark, drawn as the buttons
// beside it are.
const HINT_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<path d="M8 2a6 6 0 1 1 0 12a6 6 0 0 1 0-12M6.3 6.5a1.75 1.75 0 1 1 2.65 1.5c-.6.36-.95.75-.95 1.35M8 11.5v.01" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';

const RUN_LABEL = "Run this example. Edits run when you press Run or Ctrl+Enter.";

// attachControls adds the widget's controls to host: for a ```nomi-run
// error block (expectError) the "Expected error" badge, the live dot (a
// ```nomi-run manual block, onRun, has the Run button in its output
// header instead), and three icon buttons: Format (onFormat; a spinner
// takes its icon's place while a format runs), Copy, and the button that
// opens the widget in the large view. A block that draws (liveDot false)
// has no dot, and no Run button here unless it is a lesson with tests:
// its picture's Run button runs it (drawingStage).
function attachControls(widget, host, output, expectError = false, onRun = null, onFormat = null, liveDot = true) {
  const controls = document.createElement("div");
  controls.className = "nomi-live-controls";
  let dot;
  if (onRun) {
    dot = document.createElement("button");
    dot.type = "button";
    dot.className = "nomi-run-button";
    dot.textContent = "Run";
    dot.setAttribute("aria-label", RUN_LABEL);
    // While a run is in flight the button is disabled with aria-disabled,
    // not the disabled attribute, so it keeps the focus a press gave it.
    dot.addEventListener("click", () => {
      if (dot.getAttribute("aria-disabled") !== "true") onRun();
    });
    output.head.append(dot);
  } else {
    dot = document.createElement("span");
    dot.className = "nomi-live";
    dot.setAttribute("role", "note");
    dot.setAttribute("aria-label", "Interactive code: edits run automatically; hover any identifier for its signature.");
    dot.tabIndex = 0;
  }
  const show = () => showAnchoredTooltip(onRun ? MANUAL_HELP_HTML : LIVE_HELP_HTML, dot);
  dot.addEventListener("mouseenter", show);
  dot.addEventListener("mouseleave", scheduleHideTooltip);
  dot.addEventListener("focus", show);
  dot.addEventListener("blur", hideTooltip);
  let expectedBadge = null;
  if (expectError) {
    expectedBadge = document.createElement("span");
    expectedBadge.className = "nomi-expected-error";
    expectedBadge.textContent = "Expected error";
    expectedBadge.title = "This example fails on purpose.";
    controls.append(expectedBadge);
  }
  if (!onRun && liveDot) controls.append(dot);
  if (onFormat) {
    const formatter = document.createElement("button");
    formatter.type = "button";
    formatter.className = "nomi-formatting";
    formatter.setAttribute("aria-label", FORMAT_LABEL);
    formatter.title = FORMAT_LABEL;
    formatter.innerHTML = FORMAT_ICON;
    formatter.addEventListener("click", onFormat);
    controls.append(formatter);
  }
  // The Copy button copies the open file as edited: the editor last
  // focused, or the first one shown.
  let lastEditor = null;
  widget.addEventListener("focusin", (ev) => {
    if (ev.target.matches("textarea.nomi-src")) lastEditor = ev.target;
  });
  const openFile = () =>
    lastEditor && !lastEditor.closest(".nomi-editor").hidden
      ? lastEditor
      : widget.querySelector(".nomi-editor:not([hidden]) textarea.nomi-src");
  clipboardWritable.then((writable) => {
    if (writable) controls.insertBefore(copyButton("Copy", () => openFile().value), expandBtn);
  });
  const expandBtn = document.createElement("button");
  expandBtn.type = "button";
  expandBtn.className = "nomi-expand";
  expandBtn.setAttribute("aria-label", "Open large");
  expandBtn.title = "Open large";
  expandBtn.innerHTML = EXPAND_ICON;
  expandBtn.addEventListener("click", () => openModal(widget, expandBtn));
  controls.append(expandBtn);
  host.appendChild(controls);
  let formattingTimer;
  return {
    controls,
    // setRunning marks a manual block's Run button while its run is in
    // flight, and setStale while its code has changed since the last run.
    // While running the button says so and is disabled.
    setRunning(active) {
      if (!onRun) return;
      dot.classList.toggle("is-running", active);
      // A lesson's button reads Check when idle (dataset.idleLabel).
      dot.textContent = active ? "Running" : dot.dataset.idleLabel || "Run";
      dot.setAttribute("aria-label", active ? "Running" : dot.dataset.idleAria || RUN_LABEL);
      if (active) dot.setAttribute("aria-disabled", "true");
      else dot.removeAttribute("aria-disabled");
    },
    setStale(stale) {
      if (onRun) dot.classList.toggle("is-stale", stale);
    },
    setExpectedError(shown) {
      if (expectedBadge) expectedBadge.hidden = !shown;
    },
    setFormatting(active) {
      clearTimeout(formattingTimer);
      widget.classList.toggle("is-formatting", active);
    },
    flashFormatting() {
      clearTimeout(formattingTimer);
      widget.classList.add("is-formatting");
      formattingTimer = setTimeout(() => {
        widget.classList.remove("is-formatting");
      }, 1000);
    },
  };
}

// --- the picture of a block that draws ---
//
// A block whose program draws (std::canvas, or the play package) carries a
// frame section in its expect block, which TestTourDoctests writes and
// rehype-shiki.mjs turns into data-nomi-draws and the first frame's text.
// The block gets a picture above its output: a canvas shaped like the
// stage the recorded frame names, as wide as the block. Until the program
// runs it shows the recorded first frame, drawn from its still list
// (replayStill), or by the worker (the drawing runner's still) for a frame
// the build recorded no list for.
// Running hands a fresh canvas to the worker as an OffscreenCanvas (a
// canvas transfers once), where the program draws on it from Go.
//
// A still picture, one whose program draws and returns, has a Run button,
// which reads Stop until the program ends; Stop leaves its last frame
// showing. An animation, a program still running at the recording screen's
// last tick (its record holds a later frame, data-nomi-animates), has a
// time control under its canvas instead, there before anything runs
// (timeControl): one button, the tick of the frame shown ("tick 137") and
// a slider. The button reads Play until the program goes and Pause while
// it does: Play starts the program, or lets a held one go on, and Pause
// holds it. The slider sets the program's time: the picture shows the
// frame of the tick chosen and the program is held there
// (stdcanvas.Browser.Seek), and before the program has started it starts
// the program held at that tick. It spans TIME_SPAN_TICKS, or reaches
// the furthest tick the run has shown when that is later, and its arrow keys step one tick. A
// game's control is the button alone: a program that reads its input,
// which its record says (data-nomi-reads-input), from before any run, and
// any other once the reader gives its run a key, until the next start. An
// animation has no Stop: an edit ends its run, and so does another block's
// pictures starting, and the next Play starts it from tick 0.
//
// The record chooses only the control a picture starts with. A run on a
// picture with the Run button that draws a frame past tick 0 hands the
// picture the time control at that frame, playing; a run on one with the
// time control that ends on its own, with no error, having drawn tick 0
// alone gives it the Run button back (drawingStage's useControl). A goal
// lesson's pictures keep theirs.
//
// While the canvas is out of the window or the page is hidden the program
// is paused too, and it goes on when the canvas is in sight again, unless
// the reader paused it (drawingStage's settle). A program's sounds play
// while it goes, and stop when it pauses or its run ends; a picture whose
// run has sounded has a Mute button (muteButton). One block's pictures run at
// a time on a page. While the canvas has focus (a click gives it focus)
// every key but Escape goes to the program, and the keys that scroll the
// page do not, unless Ctrl, Cmd or Alt is held; Escape and leaving it give
// the keys back, and leaving it lets go of every key and the button. A goal
// lesson's panel has a second picture before it, the goal, which shows its
// frame. A goal that stands still leaves the reader's picture a Run button.
// When the goal moves, the pair has one time control, under both pictures,
// and its Play runs the solution on the goal's picture beside the reader's
// program, the two in step on one clock; the control holds and seeks both.
// The keys and the pointer go only to the reader's picture, and a click on
// the goal's gives the keys to the reader's. The goal's program gets what
// the reader's gets, tick for tick (stdcanvas.Browser.Follow), so a game's
// goal follows the reader's steering, and the two programs' frames are
// compared tick by tick.

// A picture shows a focus ring only when the Tab key moved the focus to it.
// The browser's own :focus-visible turns on at the first key pressed on a
// focused element, which for a picture is every key of a game.
if (typeof document !== "undefined" && document.addEventListener) {
  let tabbed = false;
  document.addEventListener("keydown", (e) => (tabbed = e.key === "Tab"), true);
  document.addEventListener("pointerdown", () => (tabbed = false), true);
  document.addEventListener("focusin", (e) => {
    if (e.target?.classList?.contains("nomi-stage-canvas")) e.target.classList.toggle("is-tabbed", tabbed);
  });
  document.addEventListener("focusout", (e) => {
    if (e.target?.classList?.contains("nomi-stage-canvas")) e.target.classList.remove("is-tabbed");
  });
}

// The keys, by KeyboardEvent.code, that scroll a page or move its focus,
// which do nothing else while the picture has the keys.
const SCROLL_KEYS = ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Space", "PageUp", "PageDown", "Home", "End"];
const STAGE_RUN_LABEL = "Run the program on its picture";
const STAGE_STOP_LABEL = "Stop the program";
// How long a still picture's program runs before its Run button reads Stop.
const STOP_AFTER_MS = 400;
const STAGE_PAUSE_LABEL = "Pause the program";
const STAGE_STARTING_LABEL = "The program is starting";
const STAGE_START_LABEL = "Play the program on its picture";
const STAGE_PLAY_LABEL = "Let the program go on from this tick";
const STAGE_TIME_LABEL = "The program's time, in ticks";
// A moving goal's canvas while the solution runs on it.
const GOAL_FOLLOWS_LABEL =
  "The picture the program should draw. Its program gets the keys your picture gets, and clicking it gives the keys to your picture.";
// The ticks a time slider spans: a little under 17 seconds. A run that has
// shown a later tick has a slider that ends at its furthest one.
const TIME_SPAN_TICKS = 1000;
// Run then runs the tests, or a goal lesson's comparison (drawOnStage).
const NO_OFFSCREEN_NOTE = "This browser cannot show the picture.";

// The picture whose program runs, or null.
let activeStage = null;

// --- controllers ---
// A worker cannot read the game controllers, so the page reads them
// (navigator.getGamepads) once an animation frame while a picture listens
// (listenPads) and the browser lists one, and hands each listener what it
// read: each controller as stdcanvas.Browser's pads takes it, { index,
// mapping, axes, values, pressed }, which the display reads (its package
// doc, "Controllers"). With none listed it reads again when the browser
// lists one (gamepadconnected), which it does once a button on it is
// pressed. A browser with no Gamepad API lists none.
const padListeners = new Set();
let padFrame = 0;

// The places of South and Start in the browser's standard mapping, which
// start a game's picture (drawingStage).
const PAD_START_BUTTONS = [0, 9];

// readPads answers each controller the browser lists now.
function readPads() {
  let pads = [];
  try {
    pads = navigator.getGamepads() ?? [];
  } catch {
    // A page whose Permissions-Policy refuses the gamepad feature.
  }
  const read = [];
  for (const pad of pads) {
    if (!pad || pad.connected === false) continue;
    read.push({
      index: pad.index,
      mapping: pad.mapping,
      axes: Array.from(pad.axes, Number),
      values: Array.from(pad.buttons, (b) => b.value),
      pressed: Array.from(pad.buttons, (b) => b.pressed),
    });
  }
  return read;
}

// pollPads hands each listener the controllers, hear(pads, claim), where
// claim answers true to the first listener that calls it at this read, and
// reads again at the next animation frame while one is listed.
function pollPads() {
  padFrame = 0;
  if (padListeners.size === 0) return;
  const pads = readPads();
  let claimed = false;
  const claim = () => !claimed && (claimed = true);
  for (const hear of [...padListeners]) hear(pads, claim);
  if (padListeners.size > 0 && pads.length > 0) padFrame = requestAnimationFrame(pollPads);
}

// wakePads reads the controllers at the next animation frame, when a
// picture listens and no read is due.
function wakePads() {
  if (!padFrame && padListeners.size > 0) padFrame = requestAnimationFrame(pollPads);
}

// listenPads has hear hear the controllers at each read (pollPads) until
// the function it answers is called.
function listenPads(hear) {
  if (typeof navigator === "undefined" || typeof navigator.getGamepads !== "function" || typeof requestAnimationFrame !== "function") {
    return () => {};
  }
  padListeners.add(hear);
  wakePads();
  return () => padListeners.delete(hear);
}
if (typeof addEventListener === "function") addEventListener("gamepadconnected", wakePads);

// The pictures whose still frame the worker draws, one the build recorded
// no still list for (stillOf). A still's canvas goes to the worker, and a
// worker that is replaced (restartWorker, failAll) may not have drawn it
// yet, so each is drawn again on the worker that follows (drawingStage's
// redraw).
const stillStages = new Set();
let stageSeq = 0;
function redrawStills() {
  for (const stage of [...stillStages]) stage.redraw();
}

// frameOf answers the first frame a block that draws records (its text), or
// null for a block that draws nothing.
function frameOf(pre) {
  return pre.dataset.nomiDraws === "1" ? pre.querySelector("span[data-nomi-frame]")?.textContent ?? "" : null;
}

// --- recorded frames, drawn by the page ---
// The build records what the drawing runner's still does to draw each
// frame a page shows before a run (prehighlight.mjs's drawingRunner): a
// still list, { size, names, calls }, the calls and property sets it made
// on a 2D context of a canvas size[0] by size[1] pixels. Each sits on the
// element that carries its frame, a block's hidden frame span or a goal
// lesson's solution (data-nomi-goal), as data-nomi-still: the list's JSON,
// or the hash of one the build staged as still/<hash>.json. The page draws
// a frame from its list (replayStill) with no worker and no runner, so a
// page that is only read loads neither wasm. A frame with no list (the dev
// server builds none) is drawn by the worker, with the runner's still.

// stillLists is each frame's data-nomi-still by the frame's text, read
// once, before any block's editor replaces the element that carries it.
const stillLists = new Map();
for (const el of document.querySelectorAll("[data-nomi-still]")) {
  stillLists.set(el.dataset.nomiGoal ?? el.textContent, el.dataset.nomiStill);
}

// stillOf answers the still list of text, a frame's text, as a promise of
// it for one the build staged, or null when the build recorded none.
function stillOf(text) {
  const carried = stillLists.get(text);
  if (carried === undefined) return null;
  if (typeof carried !== "string") return carried;
  const list = carried.startsWith("{")
    ? JSON.parse(carried)
    : fetch(ASSET(`still/${carried}.json`))
        .then((r) => (r.ok ? r.json() : null))
        .catch(() => null);
  stillLists.set(text, list);
  return list;
}

// canvasSize is c's box in device pixels, or its own size before it has a
// box: the size a still is drawn at and a run's canvas is handed over at,
// so a run's first frame lands on the still's pixels.
function canvasSize(c) {
  const box = c.getBoundingClientRect();
  const dpr = globalThis.devicePixelRatio || 1;
  if (!(box.width > 0 && box.height > 0)) return [c.width, c.height];
  return [Math.max(1, Math.round(box.width * dpr)), Math.max(1, Math.round(box.height * dpr))];
}

// replayStill draws list, a still list or a promise of one (stillOf), on
// c, sized to canvasSize: each call and set as the runner made it, with
// each setTransform first mapped from the recorded canvas to c, the
// recorded size scaled to fit and centered, as the runner fits a stage. It
// draws through c's OffscreenCanvas where the browser has one, since a
// run draws on one and a canvas's own context draws some edges otherwise
// (Chrome's antialiased clip), so a run's first frame lands on these
// pixels. A context the browser takes away and gives back is drawn again.
function replayStill(c, list) {
  if (typeof list?.then === "function") {
    list.then((l) => l && replayStill(c, l));
    return;
  }
  const { size, names, calls } = list;
  [c.width, c.height] = canvasSize(c);
  const target = typeof c.transferControlToOffscreen === "function" ? c.transferControlToOffscreen() : c;
  const draw = () => {
    const ctx = target.getContext("2d");
    const k = Math.min(target.width / size[0], target.height / size[1]);
    const x = (target.width - k * size[0]) / 2;
    const y = (target.height - k * size[1]) / 2;
    for (const [i, ...args] of calls) {
      const name = names[i];
      if (name.endsWith("=")) ctx[name.slice(0, -1)] = args[0];
      else if (name === "setTransform") {
        const [a, b, cc, d, e, f] = args;
        ctx.setTransform(k * a, k * b, k * cc, k * d, k * e + x, k * f + y);
      } else ctx[name](...args);
    }
  };
  draw();
  target.addEventListener("contextrestored", draw);
}

// The pictures of the page's blocks as they arrive, a block of several
// files laid out as its editor's first view (rehype-shiki.mjs's
// staticView), show their frames before any block becomes an editor: each
// canvas's place gets a canvas with its frame drawn from its list. A goal
// lesson's pair is the goal's picture and then the reader's. A predict
// block's picture waits for the reader's answer.
for (const view of document.querySelectorAll(".nomi-interactive.is-static[data-nomi-draws='1']")) {
  if (view.dataset.nomiPredict === "1") continue;
  const goal = view.dataset.nomiLesson === "1" ? lessonOf(view).goal : null;
  const frames = [...(goal !== null ? [goal] : []), frameOf(view)];
  view.querySelectorAll("div.nomi-stage-canvas").forEach((place, i) => {
    const list = i < frames.length ? stillOf(frames[i]) : null;
    if (!list) return;
    const c = document.createElement("canvas");
    c.className = place.className;
    c.style.cssText = place.style.cssText;
    place.replaceWith(c);
    replayStill(c, list);
  });
}

// timeControl builds the time control of a picture whose program runs on,
// an animation's or a moving goal lesson's pair (the section above): its
// button, then the slider and the readout. show draws it for the state
// given; the picture listens to its parts.
function timeControl() {
  const el = document.createElement("div");
  el.className = "nomi-stage-control";
  const button = document.createElement("button");
  button.type = "button";
  button.className = "nomi-hold-button";
  const slider = document.createElement("input");
  slider.type = "range";
  slider.className = "nomi-stage-time";
  slider.min = "0";
  slider.step = "1";
  slider.setAttribute("aria-label", STAGE_TIME_LABEL);
  const readout = document.createElement("span");
  readout.className = "nomi-stage-tick";
  el.append(button, slider, readout);
  return {
    el,
    button,
    slider,
    // show draws the control at tick, its slider reaching max unless the
    // reader holds it (dragging), its button reading Pause while the
    // program goes (playing) and Play while it is held (started) or has
    // not started. From a run's start to its first frame (starting) the
    // button reads Starting…: the page compiles the program first, which
    // takes a second or two for a long one. A run the reader has given a key (keyed) has no
    // slider and no tick: its course is the reader's, a seek would play it again from
    // its start, and a game goes on past any span a slider reads well at.
    show({ tick, max, playing, started, starting, dragging, keyed }) {
      slider.hidden = readout.hidden = keyed;
      readout.textContent = "tick " + tick;
      button.textContent = starting ? "Starting…" : playing ? "Pause" : "Play";
      button.classList.toggle("is-held", !playing);
      button.classList.toggle("is-starting", starting);
      button.setAttribute(
        "aria-label",
        starting ? STAGE_STARTING_LABEL : playing ? STAGE_PAUSE_LABEL : started ? STAGE_PLAY_LABEL : STAGE_START_LABEL,
      );
      if (!dragging) {
        slider.max = String(max);
        slider.value = String(tick);
      }
      slider.setAttribute("aria-valuetext", "tick " + tick);
    },
  };
}

// A picture's coordinate grid: a line at each multiple of GRID_STEP inside
// the stage, numbered along its bottom and left edges (gridLines), drawn by
// the page over the canvas and not by the program, so the canvas, its
// frames and a goal lesson's comparison never hold it. Beside it the
// picture's heading reads the point under the pointer ("x 120, y -80").
// The grid is shown on every picture of the page or on none: a Grid button
// on each picture but a goal lesson's goal turns it on and off everywhere
// (the root's nomi-grid-off class, which tour.css reads, and each button's
// aria-pressed). It is on until the reader turns it off, and that choice is
// kept in localStorage. A picture whose program reads its input, a game,
// has no grid, no readout and no Grid button, whatever the choice.
// rehype-shiki.mjs's static view draws the same grid and button.
const GRID_STORE = "nomi-grid";
let gridShown = true;
try {
  gridShown = localStorage.getItem(GRID_STORE) !== "off";
} catch {
  // No storage: the grid is on.
}

// showGrid shows the grid on every picture (shown) or hides it, and keeps
// the choice.
function showGrid(shown) {
  gridShown = shown;
  try {
    if (shown) localStorage.removeItem(GRID_STORE);
    else localStorage.setItem(GRID_STORE, "off");
  } catch {
    // The choice holds for this page.
  }
  markGrid();
}

// markGrid marks the page and every Grid button with whether the grid shows.
function markGrid() {
  document.documentElement.classList.toggle("nomi-grid-off", !gridShown);
  for (const b of document.querySelectorAll("button.nomi-grid-button")) b.setAttribute("aria-pressed", String(gridShown));
}
markGrid();

// gridButton builds a picture's Grid button.
function gridButton() {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "nomi-grid-button";
  b.textContent = GRID_LABEL;
  b.title = "Show or hide the grid";
  b.setAttribute("aria-pressed", String(gridShown));
  b.addEventListener("click", () => showGrid(!gridShown));
  return b;
}

// fullButton builds a picture's Full screen button, which shows stage, the
// picture with its heading and its control, alone on the whole screen, and
// shows the page again; a browser's own Escape does that too. A run goes
// on across the change: its canvas's new size reaches it as any other does
// (wire). It answers null where a browser shows no element full screen.
const FULL_LABEL = "Show the picture on the whole screen";
const FULL_BACK_LABEL = "Show the picture in the page";
function fullButton(stage) {
  const enter = () => stage.requestFullscreen ?? stage.webkitRequestFullscreen;
  if (typeof enter() !== "function") return null;
  const shown = () => (document.fullscreenElement ?? document.webkitFullscreenElement ?? null) === stage;
  const b = document.createElement("button");
  b.type = "button";
  b.className = "nomi-full-button";
  const mark = () => {
    stage.classList.toggle("is-full", shown());
    b.setAttribute("aria-pressed", String(shown()));
    b.title = shown() ? FULL_BACK_LABEL : FULL_LABEL;
    b.setAttribute("aria-label", b.title);
  };
  mark();
  b.addEventListener("click", () => {
    const done = shown() ? (document.exitFullscreen ?? document.webkitExitFullscreen).call(document) : enter().call(stage);
    // A browser that refuses leaves the picture where it is.
    done?.catch?.(() => {});
  });
  for (const type of ["fullscreenchange", "webkitfullscreenchange"]) {
    document.addEventListener(type, () => {
      mark();
      // The picture has the keys on the whole screen, as after Play.
      if (shown()) stage.querySelector("canvas.nomi-stage-canvas:not(.is-kept)")?.focus({ preventScroll: true });
    });
  }
  return b;
}

// A drawing run's sounds (run-worker.js's "sounds") play on one
// AudioContext for the page, made or woken inside the press that starts a
// run (wakeAudio), since a browser lets a page sound only after a press; in
// a browser that makes none the pictures are silent. Every sound goes
// through the context's master GainNode, which the Mute button turns down
// and up for every picture on the page, and the choice is kept in
// localStorage for every page. A muted sound still plays into the master,
// so one unmuted mid-sound is heard. drawingStage's sounds schedules a
// run's sounds (sound.mjs's playSound).
const MUTE_STORE = "nomi-muted";
const MUTE_WORD = "Mute";
const MUTE_TITLE = "Turn the sound off or on";
// A tick of a drawing run, in seconds.
const TICK_SECONDS = 1 / 60;
// How far after an event's arrival its tick is heard, in seconds, so the
// sounds it starts are scheduled before they begin.
const SOUND_LEAD_SECONDS = 0.03;
let muted = false;
try {
  muted = localStorage.getItem(MUTE_STORE) === "on";
} catch {
  // No storage: the sound is on.
}
let audio = null; // { context, master } once made

// wakeAudio makes the page's AudioContext, or wakes it, inside a press.
function wakeAudio() {
  try {
    if (!audio) {
      const Context = globalThis.AudioContext ?? globalThis.webkitAudioContext;
      if (typeof Context !== "function") return;
      const context = new Context();
      const master = context.createGain();
      master.gain.value = muted ? 0 : 1;
      master.connect(context.destination);
      audio = { context, master };
    }
    if (audio.context.state !== "running") audio.context.resume()?.catch?.(() => {});
  } catch {
    // A browser that refuses a context leaves the pictures silent.
  }
}

// mute turns the sound off (on) or on for every picture, and keeps the
// choice.
function mute(on) {
  muted = on;
  try {
    if (on) localStorage.setItem(MUTE_STORE, "on");
    else localStorage.removeItem(MUTE_STORE);
  } catch {
    // The choice holds for this page.
  }
  if (audio) {
    const gain = audio.master.gain;
    const now = audio.context.currentTime;
    gain.cancelScheduledValues(now);
    gain.setValueAtTime(gain.value, now);
    gain.linearRampToValueAtTime(on ? 0 : 1, now + FADE_SECONDS);
  }
  for (const b of document.querySelectorAll("button.nomi-mute-button")) b.setAttribute("aria-pressed", String(muted));
}

// muteButton builds a picture's Mute button.
function muteButton() {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "nomi-mute-button";
  b.textContent = MUTE_WORD;
  b.title = MUTE_TITLE;
  b.setAttribute("aria-pressed", String(muted));
  b.addEventListener("click", () => mute(!muted));
  return b;
}

// stageGrid builds the grid over a canvas whose stage is shape, [width,
// height]: a line for each of gridLines, which carries its number.
function stageGrid(shape) {
  const g = document.createElement("div");
  g.className = "nomi-stage-grid";
  g.setAttribute("aria-hidden", "true");
  g.style.setProperty("--stage-width", String(shape[0]));
  g.style.setProperty("--stage-height", String(shape[1]));
  for (const line of gridLines(shape)) {
    const s = document.createElement("span");
    s.className = "nomi-grid-" + line.axis + (line.value === 0 ? " is-origin" : "");
    s.style[line.axis === "x" ? "left" : "top"] = line.at + "%";
    s.textContent = String(line.value);
    g.append(s);
  }
  return g;
}

// pointerPlace answers the point of the stage of shape that pointer event e
// is over on canvas c ("x 120, y -80"), or "" off the canvas's drawing.
function pointerPlace(c, shape, e) {
  if (!(c.clientWidth > 0 && c.clientHeight > 0)) return "";
  const box = c.getBoundingClientRect();
  const left = (e.clientX - box.left - c.clientLeft) / c.clientWidth;
  const top = (e.clientY - box.top - c.clientTop) / c.clientHeight;
  if (left < 0 || left > 1 || top < 0 || top > 1) return "";
  const [x, y] = stagePoint(shape, left, top);
  return `x ${x}, y ${y}`;
}

// drawingStage builds a block's picture, titled label. launch(canvases)
// starts the program on canvases[0], an OffscreenCanvas, and a partner's
// on canvases[1], or with no OffscreenCanvas in this browser (null) runs
// its tests, and answers the runs' ids, this picture's first; the block
// calls ended(id, clean) when a run reports its end, clean with no error,
// and shown(id, tick) for each frame it draws. Every picture has the grid
// and the pointer's readout, one with a launch and no partner a Full
// screen button (fullButton), and one with a launch a Grid button (the
// section above). A picture whose run has sent a sound gets a Mute button
// before its Full screen button, and keeps it (muteButton). With no launch
// the picture only shows frames, and has no button: a goal lesson's goal, whose grid the reader's picture's Grid
// button reaches. With readsInput, a program that reads its input (the
// block's data-nomi-reads-input), the picture has no grid, no readout and
// no Grid button, and its time control is keyed from the start, the
// button alone. With animates the picture's program runs on, and the
// picture has a time control (timeControl, stage.control) in place of a
// Run button; without it, a Run button that reads Stop while the program
// runs. With follows the control changes with what a run does
// (useControl): a run that draws a frame past tick 0 gets the time
// control, there and then, and a run that ends on its own with no error,
// having drawn tick 0 alone, gets the Run button back. partner, a picture
// with no launch, is a goal that moves: starting lends its canvas to the
// solution's program (lend, follow), which runs beside this one's, in
// step, and this picture's time control reaches both; the block puts the
// control under the two.
function drawingStage(frame, launch, label = PICTURE_LABEL, partner = null, animates = false, follows = false, readsInput = false) {
  const el = document.createElement("div");
  el.className = "nomi-stage";
  const head = document.createElement("div");
  head.className = "nomi-out-head";
  const title = document.createElement("span");
  title.className = "nomi-out-title";
  title.textContent = label;
  const note = document.createElement("span");
  note.className = "nomi-out-note";
  note.hidden = true;
  const where = document.createElement("span");
  where.className = "nomi-stage-where";
  // The Grid button sits beside the title, before the pointer's place it
  // turns on and off, and away from the Run button at the heading's end.
  // A picture played with keys has neither.
  // A picture with a program of its own, and no goal beside it, has a Full
  // screen button after them.
  const full = launch && !partner ? fullButton(el) : null;
  head.append(title, ...(readsInput ? [] : [...(launch ? [gridButton()] : []), where]), ...(full ? [full] : []), note);
  el.append(head);
  const supported =
    typeof OffscreenCanvas === "function" &&
    typeof HTMLCanvasElement === "function" &&
    typeof HTMLCanvasElement.prototype.transferControlToOffscreen === "function";
  // A picture whose program runs on has the time control, where a browser
  // can show the picture; any other with a program has the Run button.
  // control is the time control once the picture has had one, and moving
  // whether it is the one the picture shows (useControl).
  let control = null;
  let moving = false;
  const button = document.createElement("button");
  button.type = "button";
  button.className = "nomi-run-button";
  let canvas = null;
  let grid = null; // the grid over the canvas
  let shape = DEFAULT_STAGE; // the stage the canvas shows
  // kept is the canvas of the picture shown before a run, laid over the
  // run's own until its first frame: the page compiles the program before
  // it draws, and through that wait the reader sees the picture they
  // pressed Play on, not a blank one.
  let kept = null;
  const unkeep = () => {
    kept?.remove();
    kept = null;
  };
  const keep = (before, over) => {
    if (!before) return;
    before.className = "nomi-stage-canvas is-kept";
    before.removeAttribute("tabindex");
    before.removeAttribute("aria-label");
    before.setAttribute("aria-hidden", "true");
    over.after(before);
    kept = before;
  };
  // fresh puts a new canvas in the old one's place, since a canvas is
  // handed to the worker once, shaped like the stage of text, a frame's
  // text, and draws the grid over it for that stage, but on a picture
  // played with keys.
  const fresh = (text = frame) => {
    unkeep();
    const c = document.createElement("canvas");
    c.className = "nomi-stage-canvas";
    const named = stageOf(text);
    if (named) {
      [c.width, c.height] = named;
      for (const e of [c, control?.el]) {
        e?.style.setProperty("--stage-width", String(named[0]));
        e?.style.setProperty("--stage-height", String(named[1]));
      }
    }
    if (launch) {
      c.tabIndex = 0;
      c.setAttribute("aria-label", "The program's picture. While it runs, Play or a click gives it the keys, and Escape gives them back.");
    } else {
      c.setAttribute("aria-label", "The picture the program should draw.");
    }
    if (canvas) canvas.replaceWith(c);
    else el.append(c);
    canvas = c;
    const now = named ?? DEFAULT_STAGE;
    if (readsInput) shape = now;
    else if (!grid || now[0] !== shape[0] || now[1] !== shape[1]) {
      shape = now;
      const g = stageGrid(shape);
      if (grid) grid.replaceWith(g);
      else c.after(g);
      grid = g;
    }
    return c;
  };
  fresh();
  // The readout names the point of the stage under the pointer, and
  // nothing while the pointer is elsewhere. It listens on the picture, not
  // the canvas, and takes nothing from the program's own listeners.
  if (!readsInput) {
    el.addEventListener("pointermove", (e) => {
      where.textContent = e.target === canvas ? pointerPlace(canvas, shape, e) : "";
    });
    el.addEventListener("pointerleave", () => (where.textContent = ""));
  }
  // handOver sizes c's drawing buffer to its box and transfers it.
  const handOver = (c) => {
    [c.width, c.height] = canvasSize(c);
    return c.transferControlToOffscreen();
  };
  let runId = null; // this picture's run in flight, or null
  let stopped = false; // whether the page stopped that run, whose end is still to come
  let unwire = null;
  let paused = false; // whether the display holds the programs
  let held = false; // whether the reader paused them (Pause, the slider)
  let away = false; // whether the reader cannot see the picture
  let tick = 0; // the tick of the frame the canvas shows
  let furthest = 0; // the furthest tick this run has shown
  let sought = null; // the tick a seek asked for, until its frame is drawn
  let next = null; // the newest tick the slider asked for while that seek was out
  let dragging = false; // whether the reader holds the slider
  let keyed = false; // whether the reader has given this run a key
  // live answers whether the picture's run goes on: started and not stopped.
  const live = () => runId !== null && !stopped;
  // A game's picture that is not running starts on a press of the picture
  // itself, as its Play button does: its start screen asks for a key or a
  // tap, and the program must be running to hear one. The press starts
  // the program and is not sent to it.
  const startable = () => !!launch && readsInput && supported && !live();
  el.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || !startable() || !(e.target instanceof HTMLCanvasElement)) return;
    e.preventDefault();
    stage.start();
  });
  // So does a press of South or Start on a controller, while the picture is
  // on screen: one picture takes each press (listenPads' claim). The
  // press is not sent to the program, whose first read of the controllers
  // holds back every button held then (wire). A button held when the
  // picture comes on screen starts nothing until it goes down again.
  if (launch && readsInput && supported && typeof IntersectionObserver === "function") {
    let unlisten = null;
    let before = null; // whether each controller held South or Start at the last read, by index
    new IntersectionObserver((entries) => {
      const on = entries.at(-1).isIntersecting;
      if (on === (unlisten !== null)) return;
      if (!on) {
        unlisten();
        unlisten = before = null;
        return;
      }
      unlisten = listenPads((pads, claim) => {
        const now = new Map(pads.filter((p) => p.mapping === "standard").map((p) => [p.index, PAD_START_BUTTONS.some((b) => p.pressed[b])]));
        const pressed = before !== null && [...now].some(([index, down]) => down && !before.get(index));
        before = now;
        if (pressed && startable() && claim()) stage.start();
      });
    }).observe(el);
  }
  // runs is the runs this picture's controls reach: its own, and its
  // partner's while that runs.
  const runs = () => [runId, partner?.running() ?? null].filter((id) => id !== null);
  // The run's sounds that play, by their ids, each playSound's; anchor is
  // { tick, time }, the run's tick that stands at that time of the page's
  // AudioContext, or null until the run's next sounds event sets it.
  const sounding = new Map();
  let anchor = null;
  let muter = null; // the Mute button, once a run has sounded
  // hush stops the run's sounds and drops its anchor.
  const hush = () => {
    for (const sound of sounding.values()) sound.stop();
    sounding.clear();
    anchor = null;
  };
  // wire sends what the reader does on c to the run: its size, and when
  // keys is c the keys, the pointer and whether the reader can see it. A
  // partner's canvas sends no input: keys is the canvas whose run reads
  // the keys, and a click on c gives them to it. It answers what undoes
  // it.
  const wire = (c, keys) => {
    let [width, height] = [c.width, c.height];
    const undo = [];
    const on = (type, listener) => {
      c.addEventListener(type, listener);
      undo.push(() => c.removeEventListener(type, listener));
    };
    if (typeof ResizeObserver === "function") {
      const observer = new ResizeObserver(() => {
        const [w, h] = canvasSize(c);
        if (w === width && h === height) return;
        [width, height] = [w, h];
        postDisplay(runId, "resize", width, height);
      });
      observer.observe(c);
      undo.push(() => observer.disconnect());
    }
    if (keys !== c) {
      on("pointerdown", () => keys.focus({ preventScroll: true }));
      return () => undo.forEach((f) => f());
    }
    // Where a pointer event is, in the canvas's pixels.
    const at = (e) => {
      const box = c.getBoundingClientRect();
      return [((e.clientX - box.left) * width) / box.width, ((e.clientY - box.top) * height) / box.height];
    };
    const key = (down) => (e) => {
      if (down && e.key === "Escape") {
        c.blur();
        return;
      }
      if (!e.code || e.code === "Escape") return;
      if (SCROLL_KEYS.includes(e.code) && !e.ctrlKey && !e.metaKey && !e.altKey) e.preventDefault();
      postDisplay(runId, "key", e.code, down);
      if (down && !keyed) {
        keyed = true;
        showTime();
      }
    };
    on("keydown", key(true));
    on("keyup", key(false));
    // A key or button let go elsewhere sends nothing here.
    on("blur", () => postDisplay(runId, "letGo"));
    on("pointermove", (e) => postDisplay(runId, "pointer", ...at(e)));
    on("pointerdown", (e) => {
      c.focus({ preventScroll: true });
      postDisplay(runId, "pointer", ...at(e));
      if (e.button !== 0) return;
      // The button's release reaches the canvas even off its edge.
      try {
        c.setPointerCapture(e.pointerId);
      } catch {
        // A pointer the browser no longer has: its release came already.
      }
      postDisplay(runId, "button", true);
    });
    const release = (e) => {
      if (e.button !== 0 && e.type === "pointerup") return;
      postDisplay(runId, "pointer", ...at(e));
      postDisplay(runId, "button", false);
    };
    on("pointerup", release);
    on("pointercancel", release);
    // The controllers go to the run at each read that differs from the one
    // sent last (listenPads), and the display starts with none. Each button
    // held at the run's first read, such as the press that started it, is
    // held back until it is let go, so the program never sees it pressed.
    let sent = "[]";
    let holding = null; // the buttons held back, by controller index
    undo.push(
      listenPads((pads) => {
        holding ??= new Map(pads.map((p) => [p.index, new Set(p.pressed.flatMap((down, b) => (down ? [b] : [])))]));
        const shown = pads.map((p) => {
          const back = holding.get(p.index);
          for (const b of back ?? []) if (!p.pressed[b]) back.delete(b);
          if (!back?.size) return p;
          return { ...p, values: p.values.map((v, b) => (back.has(b) ? 0 : v)), pressed: p.pressed.map((down, b) => down && !back.has(b)) };
        });
        const text = JSON.stringify(shown);
        if (text === sent) return;
        sent = text;
        postDisplay(runId, "pads", shown);
      }),
    );
    // The programs pause while the canvas is out of the window or the
    // page is hidden, and go on when both are back (settle).
    let inView = true;
    const look = () => {
      away = !inView || document.visibilityState === "hidden";
      settle();
    };
    if (typeof IntersectionObserver === "function") {
      const watcher = new IntersectionObserver((entries) => {
        inView = entries.at(-1).isIntersecting;
        look();
      });
      watcher.observe(c);
      undo.push(() => watcher.disconnect());
    }
    document.addEventListener("visibilitychange", look);
    undo.push(() => document.removeEventListener("visibilitychange", look));
    return () => undo.forEach((f) => f());
  };
  // settle holds the running programs while the reader paused them or
  // cannot see the picture, and lets them go on when neither holds,
  // through their displays, which hold each at its next input and let go
  // of the keys and the button; their budgets wait with them (pauseBudget).
  // A picture coming back into sight never lets go a program the reader
  // paused. The programs' sounds stop as they pause; the first event after
  // they go on sets the time their ticks stand at again (sounds).
  const settle = () => {
    const on = held || away;
    if (!live() || paused === on) return;
    paused = on;
    if (on) hush();
    for (const id of runs()) {
      postDisplay(id, on ? "pause" : "resume");
      pauseBudget(id, on);
    }
  };
  let drew = false; // whether this run has drawn a frame
  let beyond = false; // whether this run has drawn a frame past tick 0
  // showTime draws the time control at the tick the canvas shows, keyed
  // from the start for a program that reads its input.
  const showTime = () => {
    el.toggleAttribute("data-startable", startable());
    control?.show({ tick, max: Math.max(TIME_SPAN_TICKS, furthest), playing: live() && !held, started: live(), starting: live() && !drew, dragging, keyed: keyed || readsInput });
  };
  const key = ++stageSeq; // the worker's name for this picture's still
  let stillText = null; // the still frame the worker draws for the picture, or null
  let redraws = 0;
  // unstill tells the worker the picture shows no still of its now.
  const unstill = () => {
    if (stillText === null) return;
    stillText = null;
    stillStages.delete(stage);
    forgetStill(key);
  };
  // show sets the Run button. It reads Stop only once the program has run
  // for STOP_AFTER_MS: a still picture's program ends well before that, and
  // its button would flash Stop for a moment. The button stops a run in
  // flight whatever it reads.
  let stopLabel = null;
  const show = (running) => {
    clearTimeout(stopLabel);
    stopLabel = null;
    const paint = (stop) => {
      button.textContent = stop ? "Stop" : "Run";
      button.classList.toggle("is-stop", stop);
      button.setAttribute("aria-label", stop ? STAGE_STOP_LABEL : STAGE_RUN_LABEL);
    };
    if (running) stopLabel = setTimeout(() => paint(true), STOP_AFTER_MS);
    else paint(false);
  };
  // useControl puts the time control in the Run button's place (on), or
  // the Run button back in the time control's, and builds the control the
  // first time. The control takes over a run in flight as if it had
  // started it: playing, at the tick shown. Every drawing run keeps the
  // input it answers (cmd/nomi-draw's draw), so the slider seeks a run
  // the Run button started as it seeks any other.
  const useControl = (on) => {
    moving = on;
    if (!on) {
      control.el.remove();
      head.append(button);
      return;
    }
    clearTimeout(stopLabel);
    stopLabel = null;
    button.remove();
    if (!control) {
      control = timeControl();
      listen(control);
    }
    control.el.style.setProperty("--stage-width", String(shape[0]));
    control.el.style.setProperty("--stage-height", String(shape[1]));
    el.append(control.el);
    showTime();
  };
  // listen has the time control c start, hold, let go on and seek the
  // program.
  const listen = (c) => {
    // The control's button starts the program, holds it, and lets it go on.
    c.button.addEventListener("click", () => {
      if (!live()) {
        stage.start();
        return;
      }
      held = !held;
      if (!held) sought = next = null;
      settle();
      showTime();
      // Play gives the picture the keys again, as starting it does: the
      // button took the focus when it was pressed.
      if (!held) canvas?.focus({ preventScroll: true });
    });
    // The slider seeks as it moves, by the pointer or a key, one tick to
    // an arrow key.
    const time = c.slider;
    time.addEventListener("pointerdown", () => (dragging = true));
    time.addEventListener("input", () => stage.seek(Number(time.value)));
    const letGo = () => {
      dragging = false;
      showTime();
    };
    time.addEventListener("pointerup", letGo);
    time.addEventListener("pointercancel", letGo);
    time.addEventListener("change", letGo);
  };
  show(false);
  if (launch && animates && supported) useControl(true);
  else if (launch) head.append(button);
  if (!supported && launch) {
    note.textContent = NO_OFFSCREEN_NOTE;
    note.hidden = false;
  }
  // ends puts the picture's run away: its wiring, its budgets' pause and
  // its sounds. The time control stays at the tick shown, reading Play.
  const ends = () => {
    unwire?.();
    unwire = null;
    hush();
    if (paused) for (const id of runs()) pauseBudget(id, false);
    paused = held = away = dragging = false;
    sought = next = null;
    showTime();
  };
  const stage = {
    el,
    partner,
    // control is the element of the time control the picture shows, or
    // null.
    get control() {
      return moving ? control.el : null;
    },
    // running answers the picture's run in flight, or null.
    running: () => runId,
    // still draws text, a frame's text (the recorded first frame unless
    // given), on a fresh canvas, unless a program is running on it: from
    // its still list where the build recorded one (replayStill), else in
    // the worker.
    still(text = frame) {
      if (text === null || runId !== null) return;
      const list = stillOf(text);
      if (list) {
        unstill();
        replayStill(fresh(text), list);
        return;
      }
      if (!supported) return;
      stillText = text;
      stillStages.add(stage);
      postStill(key, text, handOver(fresh(text)));
    },
    // redraw draws the still again after its worker was replaced, twice
    // at most, so a worker that never loads does not have it ask forever.
    redraw() {
      if (stillText !== null && redraws++ < 2) stage.still(stillText);
    },
    // start runs the program from its start. A run the page stopped and
    // whose end has not come is let go: its end reaches nothing (ended).
    start() {
      if (live()) return;
      if (activeStage && activeStage !== stage) activeStage.stop();
      activeStage = stage;
      unstill();
      button.classList.remove("is-stale");
      control?.button.classList.remove("is-stale");
      stopped = false;
      show(true);
      tick = furthest = 0;
      drew = beyond = keyed = false;
      if (!supported) {
        [runId] = launch(null);
        return;
      }
      wakeAudio();
      // A failed run put the canvas away; it comes back before the new
      // one is measured, so the program draws at the canvas's own size.
      el.closest(".nomi-out-panel")?.classList.remove("is-failed");
      const before = canvas;
      const c = fresh();
      keep(before, c);
      const offscreen = handOver(c);
      const beside = partner?.lend() ?? null;
      const ids = launch(beside ? [offscreen, beside] : [offscreen]);
      runId = ids[0];
      partner?.follow(ids[1] ?? null, c);
      unwire = wire(c, c);
      showTime();
      c.focus({ preventScroll: true });
    },
    // lend gives a partner's run a fresh canvas of this picture, which
    // shows no still while it runs (follow), and answers it as an
    // OffscreenCanvas.
    lend() {
      unstill();
      return handOver(fresh());
    },
    // follow marks id as the run on the lent canvas, whose size changes
    // reach it, and whose program gets the input of keys, the canvas of
    // the picture it is beside, which a click on the lent one focuses.
    follow(id, keys) {
      if (id === null) return;
      unwire?.();
      runId = id;
      canvas.setAttribute("aria-label", GOAL_FOLLOWS_LABEL);
      unwire = wire(canvas, keys);
    },
    // shown hears that run id drew the frame of tick: the time control
    // shows it, but while a seek waits for the frame of its own tick. It
    // answers whether the picture now shows that tick.
    shown(id, at) {
      if (id !== runId || !live()) return false;
      drew = true;
      unkeep();
      beyond ||= at > 0;
      if (beyond && !moving && follows) useControl(true);
      if (sought !== null) {
        if (at !== sought) return false;
        sought = null;
        const then = next;
        next = null;
        if (then !== null && then !== at) {
          stage.seek(then);
          return false;
        }
      }
      tick = at;
      furthest = Math.max(furthest, at);
      showTime();
      return true;
    },
    // sounds hears that run id's sounds changed (run-worker.js's "sounds"):
    // event.stop names sounds to stop, event.start the sounds to start,
    // each with the tick it began at, and event.reset, after a seek, says
    // to stop every sound first. The run's first event, and the first after
    // a reset, a pause, or a tick heard late, sets the anchor: event.tick
    // stands at SOUND_LEAD_SECONDS from now, and a sound's beginning stands
    // at the anchor plus its ticks since the anchor's, so sounds begun 10
    // ticks apart are heard 10 ticks apart however late their frames came.
    // A sound that began before the event's tick is heard from that far
    // into it. The picture gets its Mute button at its first event. A
    // paused run sounds nothing.
    sounds(id, event) {
      if (id !== runId || !live()) return;
      if (!muter) {
        muter = muteButton();
        head.insertBefore(muter, full ?? note);
      }
      if (paused || !audio) return;
      if (event.reset) hush();
      for (const s of event.stop ?? []) {
        sounding.get(s)?.stop();
        sounding.delete(s);
      }
      const now = audio.context.currentTime;
      for (const [s, sound] of sounding) if (sound.end <= now) sounding.delete(s);
      let at = anchor && anchor.time + (event.tick - anchor.tick) * TICK_SECONDS;
      if (anchor === null || at < now) {
        anchor = { tick: event.tick, time: now + SOUND_LEAD_SECONDS };
        at = anchor.time;
      }
      for (const s of event.start ?? []) {
        const begins = anchor.time + (s.began - anchor.tick) * TICK_SECONDS;
        sounding.get(s.id)?.stop();
        sounding.set(s.id, playSound(audio.context, audio.master, s.voices ?? [], begins, at - begins));
      }
    },
    // seek sets the running programs' time to tick and holds them there
    // (stdcanvas.Browser.Seek): the slider's, and a moving goal lesson's
    // where the reader's picture differs from the goal. Before the program
    // has started, it starts the program held at tick. A picture with no
    // time control does not seek. One seek is out at a time: a seek to an
    // earlier tick runs the program again from its start, so a slider that
    // sent one for every step of a drag would queue that work. While a
    // seek waits for its frame, the control shows the newest tick asked
    // for, and only that one is sent when the frame arrives.
    seek(at) {
      if (!moving) return;
      at = Math.max(0, Math.round(at));
      if (live() && sought !== null) {
        next = tick = at;
        furthest = Math.max(furthest, at);
        showTime();
        return;
      }
      if (!live()) stage.start();
      if (!live()) return;
      held = true;
      settle();
      for (const id of runs()) postDisplay(id, "seek", at);
      sought = tick = at;
      furthest = Math.max(furthest, at);
      showTime();
    },
    // stop closes the screens, paused ones too: each program's next_input
    // answers None and its main returns, then its tests run and its run
    // reports its end. The page tells the runs nothing more, so a picture
    // stopped as another starts never reaches the other's runs.
    stop() {
      if (!live()) return;
      for (const id of runs()) postDisplay(id, "stop");
      stopped = true;
      ends();
    },
    // ended hears that run id ended, with no error when clean. A picture
    // whose own run ended on its own, not stopped, stops its partner's,
    // which goes with it. A run that ended on its own and clean, having
    // drawn tick 0 alone, drew a still picture (useControl).
    ended(id, clean = false) {
      if (id !== runId) return;
      if (!stopped) postDisplay(partner?.running() ?? null, "stop");
      const still = clean && !stopped && drew && !beyond;
      ends();
      runId = null;
      stopped = false;
      show(false);
      if (still && moving && follows) useControl(false);
      showTime();
      if (activeStage === stage) activeStage = null;
    },
    // edited stops the programs, whose code the reader changed, and marks
    // the picture's button as having something new to run.
    edited() {
      stage.stop();
      (moving ? control.button : button).classList.add("is-stale");
    },
  };
  button.addEventListener("click", () => (live() ? stage.stop() : stage.start()));
  return stage;
}

// soundOn builds a block's sound player (sound-player.mjs) for sound, {
// seconds, staged } (blockPicture), on the page's AudioContext and its
// Mute button, held to the rule pictures keep: one thing on the page
// sounds at a time, so a player that plays stops the picture or player
// that played before, and a picture that starts stops it (activeStage).
// launch runs the block's program for its sound.
function soundOn(sound, launch) {
  return soundPlayer(sound.seconds, {
    audio: () => audio,
    wake: wakeAudio,
    muteButton,
    claim(p) {
      if (activeStage && activeStage !== p) activeStage.stop();
      activeStage = p;
    },
    release(p) {
      if (activeStage === p) activeStage = null;
    },
    staged: sound.staged,
    launch,
  });
}

// soundOf answers the length in seconds of the sound a block's record
// holds (rehype-shiki.mjs's data-nomi-sound), or null for a block whose
// program hands over no sound.
function soundOf(pre) {
  return pre.dataset.nomiSound === undefined ? null : Number(pre.dataset.nomiSound);
}

// blockPicture gives a block that draws (frame, its recorded first frame,
// or null for a block that draws nothing) its picture at the top of its
// output panel, out, whose program launch starts (drawingStage), and
// answers { stage, goal }: that picture, and for a goal lesson (lesson,
// lessonOf's) the goal's before it, side by side where there is room
// (tour.css's .nomi-goal-pair). The goal's picture shows its frame. A
// picture whose program runs on (animates, the block's data-nomi-animates)
// has a time control; in a goal lesson that is decided by the goal instead.
// A goal that moves (lesson.later) is the reader's picture's partner: their
// one time control, under the two, plays the solution there too
// (drawOnStage). A goal that stands still leaves the reader's picture its
// Run button. With readsInput (the block's data-nomi-reads-input) both
// pictures are a game's (drawingStage). The block draws their frames
// (still) once it is in the page. A block whose program hands over a sound
// (sound, { seconds, staged }: the length its record names, and what
// answers the voices the build staged for the program as the block now
// reads, or null) gets a sound player there instead (soundOn), whose
// program launch([null]) runs with no canvas.
function blockPicture(out, frame, launch, lesson, animates, readsInput, sound = null) {
  if (sound !== null) {
    const stage = soundOn(sound, () => launch([null]));
    out.panel.prepend(stage.el);
    return { stage, goal: null };
  }
  if (frame === null) return { stage: null, goal: null };
  const goal = lesson?.goal != null ? drawingStage(lesson.goal, null, GOAL_LABEL, null, false, false, readsInput) : null;
  const moves = goal ? lesson.later != null : animates;
  const stage = drawingStage(frame, launch, goal ? YOURS_LABEL : PICTURE_LABEL, goal && moves ? goal : null, moves, !goal, readsInput);
  if (goal) {
    const pair = document.createElement("div");
    pair.className = "nomi-goal-pair";
    pair.append(goal.el, stage.el);
    out.panel.prepend(pair);
    if (stage.control) pair.after(stage.control);
  } else out.panel.prepend(stage.el);
  return { stage, goal };
}

// blockRuns answers how a block's runs go, for a block of one file or of
// several: button, whether its output panel has a Run button (a manual
// block's, which a lesson with tests calls Check; a goal lesson's one
// button is its picture's); onStage, whether its picture's button runs
// it, so an edit only stops it (a block that draws, but for a lesson with
// tests, which Check runs); and mode, dispatch's mode for that button's
// run.
function blockRuns(draws, manual, lesson) {
  return {
    button: manual && lesson?.goal == null,
    onStage: draws && (!lesson || lesson.goal !== null),
    mode: lesson ? lesson.mode : draws ? "tests" : "",
  };
}

// drawOnStage runs code, a block's source, on canvases[0], its picture's
// (the stage's launch), or with no canvases runs its tests, and answers the
// runs' ids, its own first. files names a multi-file source's Nomi tabs,
// as for a run, image the image the build staged for the block's program
// as written (dispatchDraw), and paintSem paints the tokens the run answers while
// block.req is the run. The output panel shows the run's status until its
// first frame, and what the program printed and its tests' report when it
// ends. Each frame drawn moves the picture's time control (stage.shown).
// A picture whose program runs on (stage.control) shows in the panel, from
// its first frame, what the program wrote at the tick the picture shows,
// replaced as that tick's frame is drawn, and only when it differs from
// what the panel shows. Once the run has printed anything the panel stays
// in place (showOutput's kept), empty at a tick with no output, through
// the run's end, whose output is its last tick's and what came after
// (cmd/nomi-draw's pageScreen.NextInput). A still picture's panel shows
// the run's output when it ends.
//
// A goal lesson's run (lesson, with its goal) is also its check, which
// the lesson bar reports as soon as it is known, and an error the run ends
// with afterwards replaces it. A goal that stands still is compared by its
// first frame. A goal that moves runs the lesson's solution on
// canvases[1], the goal's picture's (stage.partner), beside the reader's
// program, on its clock and its input; it prints nothing to the panel.
// The drawing run compares the two programs' frames tick by tick and tells
// a difference, or a match once they have been the same through the
// recording's last tick, and after a match it goes on and tells the first
// difference too, a second onCompared for the run. A run that differs
// plays on beside the goal, and the reader holds or seeks the two with the
// time control to compare them. With no canvases it runs main on the
// recording screen of every tour run (mode "frame"), which compares its
// first frame and its frame at the last tick with the goal's recorded
// ones and answers with the run's end.
//
// good() is called once, when the run shows the text good: at its first
// frame, or at an end with no error. The block formats the text then if
// the reader has left the editor, as after any other run.
function drawOnStage(block, stage, out, code, files, image, canvases, parser, query, paintSem, lesson = null, good = () => {}) {
  const id = ++reqSeq;
  block.req = id;
  out.setNote("");
  const status = out.beginRun(0);
  const goal = lesson?.goal ?? null;
  const later = lesson?.later ?? null;
  let compared = null;
  const judge = (output, error) => {
    if (goal !== null && block.req === id) lesson.result(output, error, code, compared);
  };
  let toldGood = false;
  const isGood = () => {
    if (toldGood || block.req !== id) return;
    toldGood = true;
    good();
  };
  // latest is the output of the last frame the run drew, which the worker
  // sends only when it changes, and showing the tick's output the panel
  // shows, each null before the first. printed is whether the run has
  // written anything.
  let latest = null;
  let showing = null;
  let printed = false;
  const cbs = {
    onLoading: status.loading,
    onStart: status.started,
    onFrame: (tick, output) => {
      status.end();
      isGood();
      if (output !== undefined) latest = output;
      if (!stage.shown(id, tick) || !stage.control || latest === null || latest === showing) return;
      showing = latest;
      printed ||= latest !== "";
      if (block.req === id) showOutput(out, latest, "", "", parser, query, printed);
    },
    onSem: (sem) => {
      if (block.req === id) paintSem(sem);
    },
    onSounds: (event) => stage.sounds(id, event),
    onSound: (voices, seconds) => stage.sound?.(id, voices, seconds),
    onCompared: (c) => {
      // A difference after a match says that the picture matched at first.
      compared = compared?.matches && !c.matches ? { ...c, matchedFirst: true } : c;
      judge("", "");
    },
    onRun: (output, error, _written, stage_, answered) => {
      stage.ended(id, !error);
      status.end();
      if (block.req !== id) return;
      showOutput(out, output, error, stage_, parser, query, printed);
      if (!error) isGood();
      if (error || !compared) {
        compared ??= answered ?? null;
        judge(output, error);
      }
    },
    onFail: (reason, stage_) => {
      stage.ended(id);
      status.end();
      if (block.req !== id) return;
      showOutput(out, "", reason, stage_ || "", parser, query);
      judge("", reason);
    },
  };
  if (!canvases) {
    if (goal !== null) dispatch(id, code, cbs, files, [], false, "frame", goal, later);
    else dispatch(id, code, cbs, files, [], false, "tests");
    return [id];
  }
  const runs = [{ id, source: code, canvas: canvases[0], cbs, files, image, goal, later }];
  if (canvases[1]) {
    const beside = ++reqSeq;
    const ended = () => stage.partner.ended(beside);
    const source = lesson.solution;
    runs.push({ id: beside, source, canvas: canvases[1], cbs: { onRun: ended, onFail: ended }, files: nomiFilesOf(source), image: lesson.solutionImage });
  }
  dispatchDraw(runs);
  return runs.map((r) => r.id);
}

// expectedErrorTracker follows a ```nomi-run error block as the reader edits
// it, and shows its "Expected error" badge after each run: the badge stays
// until an edit compiles, and comes back with the original code.
function expectedErrorTracker(original, live) {
  let compiled = false;
  return (code, error) => {
    const asWritten = code === original;
    if (asWritten) compiled = false;
    else if (!error) compiled = true;
    live.setExpectedError(Boolean(error) && (asWritten || !compiled));
  };
}

function mapOffsetThroughFormat(before, after, offset) {
  let prefix = 0;
  const maxPrefix = Math.min(before.length, after.length, offset);
  while (prefix < maxPrefix && before[prefix] === after[prefix]) prefix++;

  let suffix = 0;
  const beforeTail = before.length - offset;
  const maxSuffix = Math.min(before.length - prefix, after.length - prefix, beforeTail);
  while (
    suffix < maxSuffix &&
    before[before.length - 1 - suffix] === after[after.length - 1 - suffix]
  ) {
    suffix++;
  }

  if (offset <= prefix) return offset;
  if (offset >= before.length - suffix) return after.length - (before.length - offset);
  return prefix + Math.max(0, after.length - prefix - suffix);
}

function applyFormattedSource(ta, source, formatted) {
  // `nomi fmt` emits a trailing newline, as a file formatter should. An
  // editor's buffer is not a file: writing that back verbatim leaves a blank
  // line under the program's last `}`, visible as a gap above the output
  // panel. Normalized HERE rather than at either call site because both of
  // them (single-file on input, multi-file on the tab sweep) write through
  // this function, and because stripping before the equality check below is
  // what makes a format whose ONLY change was that newline a correct no-op.
  if (formatted) formatted = formatted.replace(/\n+$/, "");
  if (!formatted || formatted === source || ta.value !== source) return false;
  if (ta.selectionStart !== ta.selectionEnd) return false;

  const scrollTop = ta.scrollTop;
  const scrollLeft = ta.scrollLeft;
  const cursor = mapOffsetThroughFormat(source, formatted, ta.selectionStart);

  ta.value = formatted;
  ta.selectionStart = ta.selectionEnd = cursor;
  ta.scrollTop = scrollTop;
  ta.scrollLeft = scrollLeft;
  return true;
}

// An editor formats its text when the reader leaves it, after a run has
// found the text good, and on Shift+Alt+F (VS Code's Format Document) at
// any time; never while the reader is typing, where a pause would format
// half-written code (`fn main()` closed into `fn main() end`).
function isFormatShortcut(ev) {
  return ev.shiftKey && ev.altKey && !ev.ctrlKey && !ev.metaKey && ev.code === "KeyF";
}

// showAnchoredTooltip pins the shared `.nomi-hover` tooltip to a specific
// element (right-aligned with it, just below) instead of following the
// mouse. Used for the live-indicator dot where the tooltip should sit in
// a predictable place rather than wherever the cursor entered the dot.
function showAnchoredTooltip(html, anchor) {
  tooltip();
  clearTimeout(hideTimer);
  tipEl.innerHTML = html;
  tipEl.style.display = "block";
  // Read tipEl's size after it's painted, then anchor right-aligned and
  // just below the anchor element. Flip above if it would clip below.
  const r = anchor.getBoundingClientRect();
  const tr = tipEl.getBoundingClientRect();
  let left = r.right - tr.width;
  let top = r.bottom + 6;
  if (left < 8) left = 8;
  if (top + tr.height > window.innerHeight - 8) top = r.top - tr.height - 6;
  tipEl.style.left = left + "px";
  tipEl.style.top = top + "px";
}

// --- Tab in an editor ---
// Tab indents in an editor, so it cannot also move focus. Esc leaves the
// editor: focus moves to the editor's frame, from where Tab and Shift+Tab
// carry on as anywhere else (a keyboard user is never trapped). In the
// large view a second Esc, from the frame, closes it, as Esc does from any
// other control there. Each widget has one hint, which describes its
// editors to a screen reader and shows while one of them has focus.
const TAB_HINT = "Tab indents. Esc leaves the editor. Shift+Alt+F formats.";
let tabHintCount = 0;
// escapeClaimed is set while an editor's Esc keydown is dispatched, so the
// large view's cancel, which that Esc would fire, leaves the view open: the
// first Esc closes the completion list or leaves the editor, the next closes
// the view.
let escapeClaimed = false;
function claimEscape() {
  escapeClaimed = true;
  setTimeout(() => {
    escapeClaimed = false;
  });
}

// leaveEditor moves focus from ta to its editor's frame, which takes focus
// only this way (tabindex -1) and names the example for a screen reader.
// Until focus leaves the example, its editors drop out of the Tab order, so
// Tab from the frame passes the example's buttons and goes on to the page
// rather than back into the code; a click still puts the cursor in one.
function leaveEditor(ta) {
  const frame = ta.closest(".nomi-main");
  if (!frame) {
    ta.blur();
    return;
  }
  if (!frame.hasAttribute("tabindex")) {
    frame.tabIndex = -1;
    frame.setAttribute("role", "group");
    frame.setAttribute("aria-label", "Code example");
  }
  const example = ta.closest(".nomi-interactive") || frame;
  const editors = [...example.querySelectorAll("textarea.nomi-src")];
  for (const e of editors) e.tabIndex = -1;
  const restore = (ev) => {
    if (example.contains(ev.relatedTarget)) return;
    for (const e of editors) e.removeAttribute("tabindex");
    example.removeEventListener("focusout", restore);
  };
  example.addEventListener("focusout", restore);
  frame.focus();
}

function tabHint(main) {
  // A span: the page's rule that spaces apart adjacent blocks in the
  // content leaves spans alone. It sits in the editor's header before the
  // controls, and shows its sentence where the header has room for it and
  // a mark that shows the sentence in the page's tooltip where it has not
  // (tour.css).
  const hint = document.createElement("span");
  hint.className = "nomi-tab-hint";
  hint.id = `nomi-tab-hint-${++tabHintCount}`;
  hint.setAttribute("aria-live", "polite");
  const text = document.createElement("span");
  text.className = "nomi-tab-hint-text";
  text.textContent = TAB_HINT;
  const mark = document.createElement("span");
  mark.className = "nomi-tab-hint-mark";
  mark.setAttribute("aria-hidden", "true");
  mark.innerHTML = HINT_ICON;
  // The page's own tooltip, at once: a title attribute waits a second or
  // more before the browser shows it.
  mark.addEventListener("mouseenter", () => {
    const r = mark.getBoundingClientRect();
    const p = document.createElement("p");
    p.textContent = TAB_HINT;
    showTooltip(p.outerHTML, r.left, r.bottom - 8);
  });
  mark.addEventListener("mouseleave", scheduleHideTooltip);
  hint.append(text, mark);
  const bar = main.querySelector(".nomi-bar");
  const controls = bar && bar.querySelector(":scope > .nomi-live-controls");
  if (controls) controls.before(hint);
  else (bar || main).append(hint);
  return hint;
}

// tabKeys makes Tab indent ta, unless ta is read-only, when Tab moves focus
// as it does anywhere else; Esc moves focus out of ta to its frame.
function tabKeys(ta, hint) {
  ta.setAttribute("aria-describedby", hint.id);
  ta.addEventListener("keydown", (ev) => {
    if (ev.ctrlKey || ev.altKey || ev.metaKey || ev.isComposing) return;
    if (ev.key === "Shift") return;
    if (ta.readOnly) return;
    if (ev.key === "Escape") {
      ev.preventDefault();
      leaveEditor(ta);
      claimEscape();
      return;
    }
    if (ev.key !== "Tab") return;
    ev.preventDefault();
    typeText(ta, ta.selectionStart, ta.selectionEnd, "    ");
  });
}

// typeText replaces ta's text from start to end with text, the caret at the
// inserted text's end (or its start, caret "start"), and tells ta's
// listeners with an input event, so the editor paints, analyzes and runs
// the change as it does one the reader typed: Tab's indent, a completion
// the browser's own editing cannot insert, and a step's program (offerStep).
function typeText(ta, start, end, text, caret = "end") {
  ta.setRangeText(text, start, end, caret);
  ta.dispatchEvent(new Event("input"));
}

// --- per-block wiring ---
// --- First Steps lessons (a ```nomi-run lesson block) ---
// A lesson with tests is a manual block whose Run button reads Check, and
// a run's test report decides the result: every test passed, or some
// failed. A goal lesson has no tests and no Check: its solution records
// the goal picture (data-nomi-goal), which its panel shows beside the
// reader's, and the reader's picture's Run runs the program and compares
// its first frame with the goal (drawOnStage). A goal that moves records a
// later frame too (data-nomi-goal-later), and its picture's Play runs the
// solution there (blockPicture), its code still hidden, beside the
// reader's program, which must show its frame at every tick. The ```nomi-hint fences (none,
// one or several) and the ```nomi-solution fence that follow the block
// arrive as hidden siblings (rehype-shiki.mjs), and the bar under the
// widget reveals them: the hints one at a time, then the solution. A lesson is one file or several
// (`// FILE:` sections), and a block of either kind wires it the same way:
// lessonOf, blockPicture, blockRuns and drawOnStage serve both. Nothing is
// kept between visits: a lesson starts from its starter each time.
const LESSON_PASSED = /test result: ok\./;
const LESSON_FAILED = /test result: FAILED|^FAIL /m;

// testsOf is the part of text from its first `test` line on.
function testsOf(text) {
  const lines = text.split("\n");
  const i = lines.findIndex((l) => l.startsWith("test "));
  return i < 0 ? "" : lines.slice(i).join("\n");
}

// lessonTests answers the reader's tests in a lesson's code, a lesson where
// they write them: { name, tests }, the tests from the first `test` line on
// of the file that holds them (its first Nomi file with one), and that
// file's name, null for a lesson of one file.
function lessonTests(code) {
  const files = splitFiles(code);
  if (!files) return { name: null, tests: testsOf(code) };
  const file = files.find((f) => fileLanguage(f.name) === "nomi" && testsOf(f.body) !== "");
  return file ? { name: file.name, tests: testsOf(file.body) } : { name: null, tests: "" };
}

// withTests is code, a lesson's bug, with tests after the code of its file
// named name (null for a lesson of one file), as the doctest runs them
// (vmhost's withLessonTests).
function withTests(code, name, tests) {
  const files = splitFiles(code);
  if (!files || name === null) return code + "\n\n" + tests;
  return stitchFiles(files.map((f) => (f.name === name ? { ...f, body: f.body.replace(/\n+$/, "") + "\n\n" + tests } : f)));
}

// nomiFilesOf names a multi-file source's Nomi files, whose tokens a run
// answers per file, or is undefined for a source of one file.
function nomiFilesOf(source) {
  return splitFiles(source)?.filter((f) => fileLanguage(f.name) === "nomi").map((f) => f.name);
}

// A compile error after a lesson's run gets a plain note under the status, from
// the table in /lesson-notes.json: the first note whose match finds the
// run's first error, its first line and the help and note lines under it.
// vmhost/tour_lesson_notes_test.go holds each note to the message it
// answers. The table is fetched once, on the first error; without it the
// status shows alone.
let lessonNotes = null;
function loadLessonNotes() {
  lessonNotes ??= fetch("/lesson-notes.json")
    .then((r) => (r.ok ? r.json() : { notes: [] }))
    .then((t) => t.notes.map((n) => ({ ...n, re: new RegExp(n.match) })))
    .catch(() => []);
  return lessonNotes;
}

const LESSON_ERROR_DETAIL = /^\S+:\d+:\d+: (help|note): /;

function firstLessonError(text) {
  const lines = text.split("\n");
  let n = 1;
  while (n < lines.length && LESSON_ERROR_DETAIL.test(lines[n])) n++;
  return lines.slice(0, n).join("\n");
}

// lessonNoteElement renders a note: `code` spans as code, $1 and $2 as the
// match's groups, and the note's link after it, unless it links the lesson
// the reader is on.
function lessonNoteElement(note, groups) {
  const p = document.createElement("p");
  p.className = "nomi-lesson-note";
  const text = note.note.replace(/\$(\d)/g, (_, i) => groups[Number(i)] ?? "");
  text.split(/(`[^`]*`)/).forEach((part) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length > 1) {
      const code = document.createElement("code");
      code.textContent = part.slice(1, -1);
      p.append(code);
    } else if (part) {
      p.append(part);
    }
  });
  if (note.link && note.link.href !== location.pathname) {
    p.append(" ");
    const a = document.createElement("a");
    a.href = note.link.href;
    a.textContent = note.link.label + ".";
    p.append(a);
  }
  return p;
}

// solutionTabs shows a lesson's solution of several files (`// FILE:`
// sections) as the lesson's own editor shows its files: a tab per file
// (tabsNav), opening on the file the lesson's editor opens on (firstFile), each file
// highlighted in its language and read-only. A solution of one file stays
// the highlighted block it is. The solution of a ```nomi-run frame lesson
// (framed) mutes each Nomi file's frame, as the lesson's editor does, once
// the worker answers its tokens.
async function solutionTabs(solution, framed) {
  if (solution.dataset.tabs) return;
  solution.dataset.tabs = "1";
  const source = solution.querySelector("pre")?.textContent.replace(/\n+$/, "") ?? "";
  const files = splitFiles(source);
  if (!files || files.length < 2) return;
  const { parser, query } = await syntax();
  const view = document.createElement("div");
  view.className = "nomi-interactive nomi-multifile nomi-solution-files";
  const main = document.createElement("div");
  main.className = "nomi-main";
  const bar = document.createElement("div");
  bar.className = "nomi-bar";
  const label = document.createElement("span");
  label.className = "nomi-solution-label";
  label.textContent = "Solution";
  bar.append(label);
  const editors = document.createElement("div");
  editors.className = "nomi-editors";
  main.append(bar, editors);
  view.append(main);
  const first = firstFile(files);
  const panes = files.map((file, i) => {
    const lang = fileLanguage(file.name);
    const pane = document.createElement("div");
    pane.className = "nomi-editor is-readonly";
    pane.hidden = i !== first;
    const code = document.createElement("pre");
    code.className = "nomi-tour nomi-hl";
    const captures = lang === "nomi" ? query.captures(parser.parse(file.body).rootNode) : null;
    code.innerHTML = captures ? render(captures, [], file.body) : renderData(lang, file.body);
    pane.append(code);
    editors.append(pane);
    return { file, pane, code, captures };
  });
  tabsNav(view, bar, panes, first, (i) => panes.forEach((p, j) => (p.pane.hidden = i !== j)));
  solution.replaceChildren(view);
  if (!framed) return;
  const nomi = panes.filter((p) => p.captures);
  requestSem(source, nomi.map((p) => p.file.name), (sem, frame) => {
    for (const p of nomi) {
      p.code.innerHTML = render(p.captures, sem?.[p.file.name] || [], p.file.body, { frameLines: frame?.[p.file.name] ?? [] });
    }
  });
}

// lessonOf collects the lesson's hints, solution and goal before the block
// is replaced by its widget, and answers what attaches the lesson's bar,
// its goal (a goal lesson's, or null) and how Check runs the reader's code
// in a lesson with tests (mode: dispatch's), for a block of one file or of
// several alike. A lesson that draws and has tests checks its tests alone,
// since its main waits for a screen (its picture's Run runs that).
function lessonOf(pre) {
  const draws = pre.dataset.nomiDraws === "1";
  const hints = [];
  let solution = null;
  let bug = null;
  for (let el = pre.nextElementSibling; el; el = el.nextElementSibling) {
    if (el.matches("[data-nomi-hint]")) hints.push(el);
    else if (el.matches("[data-nomi-solution]")) solution = el;
    else if (el.matches("[data-nomi-bug]")) bug = el.textContent;
    else if (el.querySelector?.("[data-nomi-lesson]") || el.matches("pre, .nomi-interactive")) break;
  }
  // A goal lesson's goal picture, its solution's first frame, or null,
  // and for a goal that moves its later frame, or null.
  const goal = solution?.dataset.nomiGoal ?? null;
  const later = goal !== null ? solution.dataset.nomiGoalLater ?? null : null;
  let status;
  let note = null;
  let runs = 0;
  // The word on the button that runs a goal lesson's picture (attach).
  let runsWith = "Run";
  return {
    goal,
    later,
    // The solution's code, read before the reader asks to see it replaces
    // its block (solutionTabs), which the goal's picture runs, and for a
    // goal that moves the image the build staged for it (prehighlight.mjs).
    solution: solution?.querySelector("pre")?.textContent.replace(/\n+$/, "") ?? "",
    solutionImage: solution?.querySelector("pre")?.dataset.nomiImage ?? null,
    mode: draws ? "tests" : "",
    // attach puts the lesson's bar in widget, under its output panel, out.
    // word is the word on the button that runs a goal lesson's picture
    // (runWord): Run, or Play for a goal that moves.
    attach(widget, out, word) {
      runsWith = word;
      // A lesson with tests has the output's own button, which reads
      // Check; one that draws has its picture's button too. A goal lesson
      // has only its picture's.
      const button = out.head.querySelector(".nomi-run-button");
      if (button) {
        button.dataset.idleLabel = "Check";
        button.dataset.idleAria = "Check your code: run the tests below it.";
        button.textContent = button.dataset.idleLabel;
        button.setAttribute("aria-label", button.dataset.idleAria);
      }
      out.setNote(goal !== null ? "Press " + runsWith + " to compare your picture with the goal." : "Press Check to test your code.");
      const bar = document.createElement("div");
      bar.className = "nomi-lesson-bar";
      status = document.createElement("p");
      status.className = "nomi-lesson-status";
      status.setAttribute("role", "status");
      bar.append(status);
      note = document.createElement("div");
      bar.append(note);
      const buttons = document.createElement("div");
      buttons.className = "nomi-lesson-buttons";
      if (hints.length > 0) {
        // The hints open one at a time, in order, each under the ones
        // shown, and stay open. The next hint and the solution open under
        // the last hint shown, so the row of buttons moves from the bar to
        // just after it.
        let shown = 0;
        const showHint = document.createElement("button");
        showHint.type = "button";
        showHint.className = "nomi-lesson-button";
        showHint.textContent = "Show a hint";
        showHint.addEventListener("click", () => {
          const hint = hints[shown++];
          hint.hidden = false;
          if (shown < hints.length) {
            showHint.textContent = "Show another hint";
            hint.after(buttons);
            showHint.focus();
            return;
          }
          showHint.hidden = true;
          if (showSolution) {
            showSolution.hidden = false;
            hint.after(buttons);
          } else buttons.remove();
        });
        buttons.append(showHint);
      }
      let showSolution = null;
      if (solution) {
        showSolution = document.createElement("button");
        showSolution.type = "button";
        showSolution.className = "nomi-lesson-button";
        showSolution.textContent = "Show the solution";
        showSolution.hidden = hints.length > 0;
        showSolution.addEventListener("click", async () => {
          buttons.remove();
          await solutionTabs(solution, pre.dataset.nomiFramed === "1");
          solution.hidden = false;
        });
        buttons.append(showSolution);
      }
      bar.append(buttons);
      widget.after(bar);
    },
    done(said = "All the checks pass.") {
      status.className = "nomi-lesson-status is-passed";
      status.textContent = said;
    },
    // result judges a Check's run of the reader's code, its file or its
    // files stitched, or a goal lesson's Run of it. In a lesson with a
    // planted bug (```nomi-bug, the lesson's files with a mistake in their
    // code) the reader writes the tests: they pass on the lesson's code,
    // and then they run once more after the bug's code in the file that
    // holds them (withTests), where at least one must fail. In a goal lesson,
    // compared is how what the run showed compares with the goal
    // (stdcanvas.CompareSeen, or beside a goal that moves stdcanvas.InStep):
    // its difference names how it differs, or is "" for a difference no
    // sentence names, and matchedFirst is set for a difference at tick,
    // after a match.
    result(output, error, code, compared) {
      if (!status) return;
      const run = ++runs;
      note.replaceChildren();
      if (goal !== null && !error) {
        if (compared?.matches) {
          this.done("Your picture is the same as the goal.");
          return;
        }
        status.className = "nomi-lesson-status is-failed";
        if (compared?.matchedFirst) {
          const at = "Not yet. It matched the goal at first, but at tick " + compared.tick;
          status.textContent = compared.difference ? at + ": " + compared.difference : at + " your picture is not the same.";
          return;
        }
        status.textContent = "Not yet: your picture is not the same as the goal." + (compared?.difference ? " " + compared.difference : "");
        return;
      }
      // A failing test ends the run with an error too, so the report
      // decides first; an error with no report is code that doesn't run.
      // A failing test's report arrives as the run's error.
      const shown = output + "\n" + (error || "");
      if (!error && LESSON_PASSED.test(output)) {
        if (bug == null) {
          this.done();
          return;
        }
        status.className = "nomi-lesson-status";
        status.textContent = "Your tests pass. Now running them on the function with the mistake…";
        const settle = (out, err) => {
          if (run !== runs) return;
          if (LESSON_FAILED.test(out + "\n" + (err || ""))) {
            this.done("Your tests pass on the right function and catch the mistake.");
          } else if (!err && LESSON_PASSED.test(out)) {
            status.className = "nomi-lesson-status is-failed";
            status.textContent = "Not yet: your tests pass on the function with the mistake too, so they wouldn't catch it. Add an assert whose answer the mistake gets wrong.";
          } else {
            status.className = "nomi-lesson-status is-failed";
            status.textContent = "Your tests didn't run on the function with the mistake: " + (err || "no report") + ".";
          }
        };
        const { name, tests } = lessonTests(code);
        const planted = withTests(bug, name, tests);
        dispatch(++reqSeq, planted, { onRun: settle, onFail: (reason) => settle("", reason) }, nomiFilesOf(planted), [], true, draws ? "tests" : "");
      } else if (!error && !LESSON_FAILED.test(shown) && bug != null) {
        status.className = "nomi-lesson-status is-failed";
        status.textContent = "Write at least one test below the function, then press Check.";
      } else if (LESSON_FAILED.test(shown)) {
        status.className = "nomi-lesson-status is-failed";
        status.textContent = "Not yet: a check failed. The output shows which one, and the value your code made.";
      } else if (error) {
        status.className = "nomi-lesson-status is-failed";
        status.textContent = /^execution timed out/.test(error)
          ? "Your code ran too long, so the page stopped it."
          : "Your code doesn't run yet. Read the message in the output, fix it, and press " + (goal !== null ? runsWith : "Check") + " again.";
        const first = firstLessonError(error);
        loadLessonNotes().then((notes) => {
          if (run !== runs) return;
          for (const n of notes) {
            const m = n.re.exec(first);
            if (m) {
              note.replaceChildren(lessonNoteElement(n, m));
              return;
            }
          }
        });
      }
    },
  };
}

// editorLayer draws the highlight layer hl of the editor whose textarea is
// ta: draw(captures, sem, code, frame) renders code with the grammar's
// captures and the analyzer's tokens, as each paint of an editor does. In
// a ```nomi-run frame block (framed) it also mutes the block's frame, the
// lines cmd/nomi-wasm answers with the tokens (frame, null for code that
// does not parse): the last answer's lines, carried onto the code as it is
// now (carryLines), so a paint between answers, or of code that does not
// parse, mutes the lines it knew. The line the cursor is on is never
// muted, and the layer is drawn again when the cursor changes line. An
// answer for code the textarea no longer holds, which arrives after the
// reader typed on, is not drawn. A draw with sem null is a paint between
// answers: it shows the last answer's tokens carried onto the code as it
// is now (carryTokens), so typing does not strip the analyzer's colors
// until the next answer.
function editorLayer(hl, ta, framed) {
  let drawn = null;
  let known = null;
  let answered = null;
  let cursor = 0;
  const cursorLine = () => (document.activeElement === ta ? lineAt(ta.value, ta.selectionStart) : 0);
  const paint = () => {
    const options = known
      ? { ...EDITOR_RENDER, frameLines: carryLines(known.code, drawn.code, known.lines).filter((l) => l !== cursor) }
      : EDITOR_RENDER;
    hl.innerHTML = render(drawn.captures, drawn.sem, drawn.code, options);
  };
  if (framed) {
    const follow = () => {
      const line = cursorLine();
      if (line === cursor) return;
      cursor = line;
      if (drawn) paint();
    };
    for (const type of ["focus", "blur", "keyup", "mouseup", "select"]) ta.addEventListener(type, follow);
    document.addEventListener("selectionchange", follow);
  }
  return {
    draw(captures, sem, code, frame = null) {
      if (code !== ta.value) return;
      if (framed && frame) known = { code, lines: frame };
      if (sem) answered = { code, sem };
      drawn = { captures, sem: sem || (answered ? carryTokens(answered.code, code, answered.sem) : []), code };
      if (framed) cursor = cursorLine();
      paint();
    },
  };
}

// lineAt is the 1-based line of text that offset falls on.
function lineAt(text, offset) {
  let line = 1;
  for (let i = 0; i < offset && i < text.length; i++) if (text[i] === "\n") line++;
  return line;
}

// carryLines answers lines, 1-based lines of the text from, as lines of the
// text to: a line in the lines the two texts start with alike keeps its
// number, one in the lines they end with alike moves as they do, and one
// between them, a line an edit changed, is dropped.
function carryLines(from, to, lines) {
  if (from === to) return lines;
  const a = from.split("\n");
  const b = to.split("\n");
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  return lines.flatMap((l) => (l <= head ? [l] : l > a.length - tail ? [l + b.length - a.length] : []));
}

// enhance turns a runnable block, its <pre> or its static view, into its
// widget, once: it answers the one enhancement's promise, which settles
// once the widget has taken the block's place.
function enhance(pre) {
  if (!pre.enhanced) {
    // A build block's widget offers its reset where it was written (offerStep).
    const place = pre.parentElement?.matches(".nomi-edit-place") ? pre.parentElement : null;
    pre.enhanced = enhanceBlock(pre);
    const offer = () => {
      const widget = place?.firstElementChild;
      if (widget?.matches(".nomi-interactive:not(.is-static)")) offerStep(widget, place);
    };
    pre.enhanced.then(offer, () => {});
  }
  return pre.enhanced;
}

async function enhanceBlock(pre) {
  const lesson = pre.dataset.nomiLesson === "1" ? lessonOf(pre) : null;

  const codeEl = pre.querySelector("code");
  const source = codeEl.textContent.replace(/\n+$/, "");
  // The analyzer's answer the build staged, settled before the editor's
  // first paint, so its colors and muted frame come with it.
  const built = builtSem(pre, source);
  const [{ parser, query, marked, DOMPurify }] = await Promise.all([syntax(), built?.answer]);
  const isStdlibTest = codeEl.classList.contains("language-nomi-test");
  const stdlibModule = pre.dataset.nomiStdlibModule || "";
  const stdlibContext = pre.dataset.nomiStdlibContext || "";

  const expectError = pre.dataset.nomiExpect === "error";
  // ```nomi-run manual: run only when the reader asks.
  const manual = pre.dataset.nomiManual === "1";
  // ```nomi-run predict: the output waits for the reader's Show me.
  const predict = pre.dataset.nomiPredict === "1";
  // The output the block records, shown until its first run.
  const recorded = recordedOf(pre);
  // A block that draws: the first frame it records, which its picture
  // shows until the reader runs it (drawingStage), or null. Its program
  // runs only on the picture's Run, which in a goal lesson also compares
  // what it shows with the goal; a lesson that draws and has tests
  // checks its tests alone.
  const frame = isStdlibTest ? null : frameOf(pre);
  // A block whose program hands over a sound: the sound's length, which
  // its player shows until it has the sound (soundOn), or null. Its
  // program runs only on the player's Play, as a picture's does.
  const seconds = isStdlibTest ? null : soundOf(pre);
  const draws = frame !== null || seconds !== null;
  // ```nomi-run frame: the lines every program has (its imports, main's
  // first line and its end) are drawn muted (editorLayer).
  const framed = pre.dataset.nomiFramed === "1";

  const files = isStdlibTest ? null : splitFiles(source);
  if (files && files.length > 1) {
    // ```nomi-run read-only:<glob>: the data files only named, never read.
    const readOnlyGlobs = (pre.dataset.nomiReadOnly || "").split(" ").filter(Boolean);
    // ```nomi-run tool:<module>/<name>: `nomi tool <module> <name>` runs
    // in the block's project before each run.
    const tools = (pre.dataset.nomiTools || "")
      .split(" ")
      .filter(Boolean)
      .map((w) => ({ module: w.slice(0, w.indexOf("/")), name: w.slice(w.indexOf("/") + 1) }));
    return enhanceMultiFile(pre, files, parser, query, marked, DOMPurify, expectError, manual, recorded, readOnlyGlobs, tools, predict, frame, lesson, framed, built, seconds);
  }
  const runs = blockRuns(draws, manual, lesson);

  const widget = document.createElement("div");
  widget.className = "nomi-interactive" + (isStdlibTest ? " nomi-stdlib-test" : "");
  // A single-file block has the same bar as a multi-file one: the file's
  // name on the left (a stdlib reference example, which is a test body, says
  // "Interactive Tests") and the block's controls on the right, above the code rather
  // than over it.
  widget.innerHTML =
    '<div class="nomi-main">' +
    '<div class="nomi-bar"><span class="nomi-path nomi-path-single"></span></div>' +
    '<div class="nomi-editor">' +
    '<pre class="nomi-tour nomi-hl" aria-hidden="true"></pre>' +
    '<textarea class="nomi-src" rows="1" spellcheck="false" autocapitalize="off" autocorrect="off" aria-label="Code"></textarea>' +
    "</div>" +
    "</div>";
  const out = outputPanel(OUTPUT_LABEL);
  widget.append(out.panel);
  const hl = widget.querySelector(".nomi-hl");
  const ta = widget.querySelector(".nomi-src");
  ta.value = source;
  ta.written = source;
  ta.dataset.file = SINGLE_FILE;
  // The sound the build staged is the program's while the block reads as
  // it was built.
  const sound = seconds === null ? null : { seconds, staged: () => (built?.source === ta.value ? built.sound : null) };
  const { stage, goal } = blockPicture(out, frame, (canvases) => drawRun(canvases), lesson, pre.dataset.nomiAnimates === "1", pre.dataset.nomiReadsInput === "1", sound);
  pre.replaceWith(widget);
  goal?.still();
  if (!predict) stage?.still();
  widget.querySelector(".nomi-path-single").textContent = isStdlibTest ? "Interactive Tests" : SINGLE_FILE;
  const live = attachControls(widget, widget.querySelector(".nomi-bar"), out, expectError, runs.button ? () => run() : null,
    () => {
      edited = true;
      formatNow(ta.value);
    }, !draws);
  const trackExpected = expectError ? expectedErrorTracker(source, live) : () => {};

  const block = { hl, ta, out, captures: null, code: "", req: 0 };
  const layer = editorLayer(hl, ta, framed);

  const paint = () => {
    block.code = ta.value;
    block.captures = query.captures(parser.parse(block.code).rootNode);
    layer.draw(block.captures, null, block.code); // the last answer's tokens, carried; new ones arrive async
  };
  let formatToken = 0;
  let cleanFormatSource = null;
  let composing = false;
  // The page's text stays as the page wrote it until the reader edits the
  // block: a run on load never reformats it.
  let edited = false;
  const formatNow = (source) => {
    if (composing || ta.value !== source) return;
    const token = ++formatToken;
    requestFormat(source, (formatted, error) => {
      if (token !== formatToken) return;
      if (error || ta.value !== source) return;
      if (!applyFormattedSource(ta, source, formatted)) return;
      live.flashFormatting();
      paint();
      rerun();
    }, isStdlibTest ? "formatTestBody" : "format");
  };
  // After a format the code runs again, so that its output names the new
  // lines, except a block its picture's Run runs (blockRuns): formatting
  // keeps a program's meaning, so the picture is still this text's, and a
  // program running on it keeps running.
  const rerun = () => {
    if (runs.onStage) tokens();
    else run();
  };
  // Leaving the editor formats text a run found good, as saving does.
  const formatIfLeft = () => {
    if (edited && document.activeElement !== ta && cleanFormatSource === ta.value) formatNow(ta.value);
  };
  const run = () => {
    const id = ++reqSeq;
    block.req = id;
    const code = block.code;
    const captures = block.captures;
    out.setNote("");
    live.setStale(false);
    live.setRunning(true);
    const status = out.beginRun(manual ? 0 : STATUS_DELAY_MS);
    const runner = isStdlibTest
      ? (callbacks) => dispatchStdlibTest(id, stdlibModule, stdlibContext, code, callbacks)
      : (callbacks) => dispatch(id, code, callbacks, undefined, [], manual, runs.mode);
    runner({
      onLoading: status.loading,
      onStart: status.started,
      onSem: (sem, frame) => {
        if (block.req === id) layer.draw(captures, sem, code, frame);
      },
      onRun: (output, error, _written, stage_) => {
        if (block.req !== id) return;
        live.setRunning(false);
        status.end();
        trackExpected(code, error);
        showOutput(out, output, error, stage_, parser, query);
        lesson?.result(output, error, code);
        cleanFormatSource = error ? null : code;
        if (error) live.setFormatting(false);
        else formatIfLeft();
      },
      onFail: (reason, stage) => {
        if (block.req !== id) return;
        live.setRunning(false);
        status.end();
        showOutput(out, "", reason, stage || "", parser, query);
        lesson?.result("", reason, code);
        cleanFormatSource = null;
        live.setFormatting(false);
      },
    });
  };
  const drawRun = (canvases) => {
    const { code, captures } = block;
    return drawOnStage(block, stage, out, code, undefined, built?.image, canvases, parser, query, (sem, frame) => {
      layer.draw(captures, sem, code, frame);
    }, lesson, () => {
      cleanFormatSource = code;
      formatIfLeft();
    });
  };

  // A block an edit does not run (a manual one, or one its picture's button
  // runs) asks for the analyzer's tokens alone, which a run would bring.
  const tokens = () => {
    const { code, captures } = block;
    requestSem(code, null, (sem, frame) => {
      if (sem && ta.value === code) layer.draw(captures, sem, code, frame);
    }, built);
  };
  let debounce;
  ta.addEventListener("input", () => {
    edited = true;
    hideTooltip();
    cleanFormatSource = null;
    formatToken++;
    live.setFormatting(false);
    paint();
    clearTimeout(debounce);
    stage?.edited();
    if (manual) live.setStale(true);
    debounce = setTimeout(manual || draws ? tokens : run, DEBOUNCE_MS);
  });
  ta.addEventListener("compositionstart", () => {
    composing = true;
    live.setFormatting(false);
  });
  ta.addEventListener("compositionend", () => {
    composing = false;
  });
  ta.addEventListener("blur", formatIfLeft);
  ta.addEventListener("keydown", (ev) => {
    // A predict block's editor before Show me neither formats nor runs.
    if (ta.readOnly) return;
    if (isFormatShortcut(ev)) {
      ev.preventDefault();
      edited = true;
      formatNow(ta.value);
      return;
    }
    if ((manual || draws) && ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) {
      ev.preventDefault();
      if (runs.onStage) stage.start();
      else run();
    }
  });
  tabKeys(ta, tabHint(widget.querySelector(".nomi-main")));

  attachHover(ta, marked, DOMPurify, (line, col, cb) => requestHover(ta.value, line, col, cb));
  attachCompletion(ta, marked, DOMPurify, () => block.captures, (line, col, cb) =>
    requestCompletion(stitchFiles([{ name: SINGLE_FILE, body: ta.value }]), SINGLE_FILE, line, col, cb),
  );

  paint();
  if (recorded === null && !manual) {
    run();
    return;
  }
  // The block shows its recorded output and asks only for the analyzer's
  // tokens, which a run would bring; the reader's first edit runs it.
  showRecorded(out, recorded, expectError, manual || draws ? runWord(stage) : null, parser, query);
  if (predict) holdForPrediction(out, [ta], () => stage?.still());
  lesson?.attach(widget, out, runWord(stage));
  const id = ++reqSeq;
  block.req = id;
  const { code, captures } = block;
  requestSem(code, null, (sem, frame) => {
    if (block.req === id && sem) layer.draw(captures, sem, code, frame);
  }, built);
}

// textGrid is the monospace grid an editor's textarea lays its text on: a
// character in line l (from 0) and column c (from 0) has its top left corner
// at (padL + c * charW, padT + l * lineH) in the textarea's box, before its
// scroll. Hover maps the mouse to a cell with it, and completion a cell to
// the pixels its popup sits under. Measure it when the textarea is shown,
// since a multi-file editor's hidden tabs have no layout.
function textGrid(ta) {
  const cs = getComputedStyle(ta);
  return {
    padL: parseFloat(cs.paddingLeft) || 0,
    padT: parseFloat(cs.paddingTop) || 0,
    lineH: parseFloat(cs.lineHeight) || 20,
    charW: measureCharWidth(cs),
  };
}

// attachHover wires LSP hover to an editor's textarea: map the mouse to a
// (line, col) on the textarea's grid (textGrid), ask `ask(line, col, cb)`
// for the markdown, and show it in a tooltip, the same content Zed shows.
// The grid is measured on first use.
function attachHover(ta, marked, DOMPurify, ask) {
  let grid = null;
  let hoverDebounce;
  let lastCell = "";
  ta.addEventListener("mousemove", (ev) => {
    if (!grid) grid = textGrid(ta);
    const rect = ta.getBoundingClientRect();
    const x = ev.clientX - rect.left - grid.padL + ta.scrollLeft;
    const y = ev.clientY - rect.top - grid.padT + ta.scrollTop;
    if (x < 0 || y < 0) {
      hideTooltip();
      return;
    }
    const line = Math.floor(y / grid.lineH) + 1;
    const col = Math.floor(x / grid.charW) + 1;
    const cell = line + ":" + col;
    if (cell === lastCell) return; // same grid cell — nothing new to ask
    lastCell = cell;
    const cx = ev.clientX, cy = ev.clientY;
    clearTimeout(hoverDebounce);
    hoverDebounce = setTimeout(() => {
      ask(line, col, (md) => {
        if (md) showTooltip(renderHoverMarkdown(md, marked, DOMPurify), cx, cy);
        else hideTooltip();
      });
    }, 120);
  });
  ta.addEventListener("mouseleave", () => {
    clearTimeout(hoverDebounce);
    lastCell = "";
    scheduleHideTooltip();
  });
  ta.addEventListener("scroll", hideTooltip);
}

// --- completion ---
// attachCompletion gives an editor's textarea a completion popup, the list
// the language server answers at the cursor (nomiCompleteIn, through
// `ask(line, col, cb)`, positions as hover counts them). It asks after the
// reader types a `.` or an identifier character and pauses, and at once on
// Ctrl+Space, never in a read-only editor or in a comment or a string as
// the editor's tree-sitter captures (`capturesOf()`) tell, and drops an
// answer that arrives after the text or the cursor moved. An answer's item
// replaces the columns from..to of the cursor's line with its insert. The
// list is filtered on the page while the reader types within that word,
// prefix matches first, and closes when the cursor leaves it.
//
// While the list is open, Up and Down move its selection, Enter and Tab
// accept, and Esc closes it and does nothing else. A capturing listener on
// the textarea's parent takes those keys before the editor's own (tabKeys,
// format, run), so while the list is closed every key does what it does
// without completion. Accepting inserts through the browser's own editing
// (execCommand), so it is undone, painted and run as a typed edit is.
//
// The popup is one element for the page, as the hover tooltip is, placed
// under the word on the textarea's grid (textGrid), or above it when the
// viewport has no room below. The textarea keeps focus: it is a combobox
// whose aria-activedescendant names the selected option.
const COMPLETE_DELAY_MS = 150;
const IDENT_CHAR = /[\p{L}\p{N}_]/u;
// The node types whose text is a comment's or a string's own.
const NOT_CODE = new Set([
  "line_comment",
  "doc_comment",
  "shebang",
  "string_content",
  "triple_string_content",
  "raw_string_content",
  "escape_sequence",
]);
// The letter each kind's marker shows; another kind shows its first letter.
const KIND_MARKS = { function: "f", type: "T", interface: "I", variant: "V", field: "F", module: "M", keyword: "K", local: "L" };
const MODIFIER_KEYS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "AltGraph"]);
const CURSOR_KEYS = new Set(["ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown"]);

let completion = null; // { root, list, doc }, the page's one popup
let completionOwner = null; // { close, accept } of the editor showing it

function completionPopup() {
  if (!completion) {
    const root = document.createElement("div");
    root.className = "nomi-complete";
    root.hidden = true;
    const list = document.createElement("ul");
    list.className = "nomi-complete-list";
    list.id = "nomi-complete-list";
    list.setAttribute("role", "listbox");
    list.setAttribute("aria-label", "Completions");
    const doc = document.createElement("div");
    doc.className = "nomi-complete-doc";
    doc.hidden = true;
    root.append(list, doc);
    // A press in the popup leaves focus in the editor, and a click or a
    // tap on an option accepts it.
    root.addEventListener("mousedown", (ev) => ev.preventDefault());
    list.addEventListener("click", (ev) => {
      const li = ev.target.closest?.("li[data-index]");
      if (li) completionOwner?.accept(Number(li.dataset.index));
    });
    completion = { root, list, doc };
  }
  // In the large view, inside its dialog, which sits in the top layer.
  const host = modal?.current ? modal.dialog : document.body;
  if (completion.root.parentNode !== host) host.appendChild(completion.root);
  return completion;
}

// inCommentOrString says whether the character before offset at is in a
// comment or a string's text, by the smallest capture that holds it.
function inCommentOrString(captures, at) {
  const i = at - 1;
  if (i < 0 || !captures) return false;
  let best = null;
  for (const c of captures) {
    const s = c.node.startIndex, e = c.node.endIndex;
    if (s <= i && i < e && (!best || e - s < best.e - best.s)) best = { s, e, type: c.node.type };
  }
  return !!best && NOT_CODE.has(best.type);
}

// rankCompletions is items whose label holds typed, ignoring case, those
// that start with it first, each group in the answer's order, with where
// the label holds it.
function rankCompletions(items, typed) {
  const t = typed.toLowerCase();
  const prefix = [], inside = [];
  for (const item of items) {
    const at = String(item.label).toLowerCase().indexOf(t);
    if (at === 0) prefix.push({ item, at });
    else if (at > 0) inside.push({ item, at });
  }
  return prefix.concat(inside);
}

// firstParagraph is the doc an item shows: its text up to the first blank line.
function firstParagraph(doc) {
  return String(doc || "").trim().split(/\n\s*\n/)[0];
}

function attachCompletion(ta, marked, DOMPurify, capturesOf, ask) {
  // A file only named, or a binary one, is read-only for good.
  if (ta.readOnly) return;
  ta.setAttribute("role", "combobox");
  ta.setAttribute("aria-autocomplete", "list");
  ta.setAttribute("aria-expanded", "false");
  let timer = 0;
  let asked = null; // the request in flight
  // The open list: the answer's items, the cursor's line (lineStart), the
  // cursor when asked (at), where the word starts (start), the matches
  // shown and the selected one.
  let shown = null;
  let accepting = false;
  const owner = {};

  const close = () => {
    clearTimeout(timer);
    asked = null;
    if (!shown) return;
    shown = null;
    if (completionOwner === owner) {
      completionOwner = null;
      completion.root.hidden = true;
      completion.list.textContent = "";
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("resize", close);
    }
    ta.setAttribute("aria-expanded", "false");
    ta.removeAttribute("aria-controls");
    ta.removeAttribute("aria-activedescendant");
  };

  const request = () => {
    clearTimeout(timer);
    if (ta.readOnly || document.activeElement !== ta) return;
    const at = ta.selectionStart;
    if (at !== ta.selectionEnd || inCommentOrString(capturesOf(), at)) return;
    const value = ta.value;
    const lineStart = value.lastIndexOf("\n", at - 1) + 1;
    const line = value.slice(0, lineStart).split("\n").length;
    const sent = {};
    asked = sent;
    ask(line, at - lineStart + 1, (items) => {
      if (asked !== sent) return;
      asked = null;
      if (ta.value !== value || ta.selectionStart !== at || ta.selectionEnd !== at) return;
      if (ta.readOnly || document.activeElement !== ta) return;
      const usable = items.filter((it) => it && typeof it.label === "string" && it.label);
      if (!usable.length) {
        close();
        return;
      }
      const from = Math.max(0, Math.min(Number(usable[0].from) || 0, at - lineStart));
      open({ items: usable, lineStart, at, start: lineStart + from });
    });
  };

  const open = (state) => {
    if (completionOwner && completionOwner !== owner) completionOwner.close();
    hideTooltip();
    const pop = completionPopup();
    if (completionOwner !== owner) {
      completionOwner = owner;
      document.addEventListener("scroll", onScroll, true);
      document.addEventListener("pointerdown", onPointer, true);
      window.addEventListener("resize", close);
    }
    shown = { ...state, grid: textGrid(ta), matches: [], selected: 0 };
    pop.root.hidden = false;
    ta.setAttribute("aria-expanded", "true");
    ta.setAttribute("aria-controls", pop.list.id);
    if (!refilter()) close();
  };

  // refilter shows the items matching the word typed so far, and answers
  // whether any does.
  const refilter = () => {
    const typed = ta.value.slice(shown.start, ta.selectionStart);
    const matches = rankCompletions(shown.items, typed);
    if (!matches.length) return false;
    shown.matches = matches;
    shown.selected = 0;
    const list = completion.list;
    list.textContent = "";
    matches.forEach(({ item, at }, i) => {
      const li = document.createElement("li");
      li.id = "nomi-complete-option-" + i;
      li.setAttribute("role", "option");
      li.setAttribute("aria-label", item.detail ? item.label + ", " + item.detail : item.label);
      li.dataset.index = String(i);
      const kind = String(item.kind || "");
      const mark = document.createElement("span");
      mark.className = "nomi-complete-kind";
      mark.dataset.kind = kind;
      mark.setAttribute("aria-hidden", "true");
      mark.title = kind;
      mark.textContent = KIND_MARKS[kind] || kind.charAt(0);
      const label = document.createElement("span");
      label.className = "nomi-complete-label";
      const typedPart = document.createElement("span");
      typedPart.className = "nomi-complete-typed";
      typedPart.textContent = item.label.slice(at, at + typed.length);
      label.append(item.label.slice(0, at), typedPart, item.label.slice(at + typed.length));
      li.append(mark, label);
      if (item.detail) {
        const detail = document.createElement("span");
        detail.className = "nomi-complete-detail";
        detail.textContent = item.detail;
        li.append(detail);
      }
      list.append(li);
    });
    list.scrollTop = 0;
    select(0);
    return true;
  };

  const select = (i) => {
    const { list, doc } = completion;
    list.children[shown.selected]?.setAttribute("aria-selected", "false");
    shown.selected = i;
    const li = list.children[i];
    li.setAttribute("aria-selected", "true");
    ta.setAttribute("aria-activedescendant", li.id);
    if (li.offsetTop < list.scrollTop) list.scrollTop = li.offsetTop;
    else if (li.offsetTop + li.offsetHeight > list.scrollTop + list.clientHeight) {
      list.scrollTop = li.offsetTop + li.offsetHeight - list.clientHeight;
    }
    const text = firstParagraph(shown.matches[i].item.doc);
    doc.hidden = !text;
    doc.innerHTML = text ? renderHoverMarkdown(text, marked, DOMPurify) : "";
    place();
  };

  // place puts the popup under the word's line, its left edge at the word's
  // start, inside the editor's box, or above the line when only above has
  // room.
  const place = () => {
    const { root } = completion;
    const { grid, start } = shown;
    const value = ta.value;
    const lineStart = value.lastIndexOf("\n", start - 1) + 1;
    const lineIndex = value.slice(0, lineStart).split("\n").length - 1;
    const r = ta.getBoundingClientRect();
    const box = (ta.closest(".nomi-editor") || ta).getBoundingClientRect();
    const x = r.left + grid.padL + (start - lineStart) * grid.charW - ta.scrollLeft;
    const top = r.top + grid.padT + lineIndex * grid.lineH - ta.scrollTop;
    const bottom = top + grid.lineH;
    // Measured at the viewport's corner, where nothing narrows it.
    root.style.left = root.style.top = "0px";
    const room = Math.max(0, Math.min(box.width, window.innerWidth - 16)) + "px";
    root.style.minWidth = `min(18rem, ${room})`;
    root.style.maxWidth = `min(36rem, ${room})`;
    const p = root.getBoundingClientRect();
    const left = Math.max(box.left, Math.min(x, box.right - p.width));
    const below = window.innerHeight - 8 - bottom;
    const above = top - 8;
    const flip = p.height + 2 > below && above > below;
    root.classList.toggle("is-above", flip);
    root.style.left = Math.max(8, Math.min(left, window.innerWidth - 8 - p.width)) + "px";
    root.style.top = (flip ? top - p.height - 2 : bottom + 2) + "px";
  };

  // follow keeps the list open while the cursor is in its word, filtered
  // to what is typed there, and answers whether it is still open.
  const follow = () => {
    if (!shown) return false;
    const at = ta.selectionStart;
    const word = ta.value.slice(shown.start, at);
    if (at !== ta.selectionEnd || at < shown.start || [...word].some((c) => !IDENT_CHAR.test(c))) {
      close();
      return false;
    }
    if (refilter()) return true;
    close();
    return false;
  };

  const accept = (i) => {
    const { item } = shown.matches[i];
    const { lineStart, at } = shown;
    const cursor = ta.selectionStart;
    const lineEnd = ta.value.indexOf("\n", cursor);
    const from = Math.max(0, Math.min(Number(item.from) || 0, at - lineStart));
    const tail = Math.max(0, lineStart + (Number(item.to) || 0) - at);
    const start = Math.min(lineStart + from, cursor);
    const end = Math.min(cursor + tail, lineEnd < 0 ? ta.value.length : lineEnd);
    const insert = typeof item.insert === "string" ? item.insert : item.label;
    close();
    ta.focus({ preventScroll: true });
    ta.setSelectionRange(start, end);
    accepting = true;
    let inserted = false;
    try {
      inserted = document.execCommand("insertText", false, insert);
    } finally {
      accepting = false;
    }
    if (!inserted) typeText(ta, start, end, insert);
  };

  function onScroll(ev) {
    if (completion.root.contains(ev.target)) return;
    // The editor, or the large view around it, scrolled: the popup moves
    // with the word. The page scrolled: it closes.
    if (ev.target instanceof Element && ev.target.contains(ta)) place();
    else close();
  }
  function onPointer(ev) {
    if (!completion.root.contains(ev.target)) close();
  }

  owner.close = close;
  owner.accept = (i) => {
    if (shown && i < shown.matches.length) accept(i);
  };

  ta.parentElement.addEventListener(
    "keydown",
    (ev) => {
      if (ev.target !== ta || ev.isComposing || ta.readOnly) return;
      const plain = !ev.ctrlKey && !ev.altKey && !ev.metaKey && !ev.shiftKey;
      const taken = () => {
        ev.preventDefault();
        ev.stopPropagation();
      };
      if (ev.key === " " && ev.ctrlKey && !ev.altKey && !ev.metaKey && !ev.shiftKey) {
        taken();
        request();
        return;
      }
      if (!shown) return;
      const n = shown.matches.length;
      if (plain && (ev.key === "ArrowDown" || ev.key === "ArrowUp")) {
        taken();
        select((shown.selected + (ev.key === "ArrowDown" ? 1 : n - 1)) % n);
      } else if (plain && (ev.key === "Enter" || ev.key === "Tab")) {
        taken();
        accept(shown.selected);
      } else if (plain && ev.key === "Escape") {
        taken();
        claimEscape();
        close();
      } else if (MODIFIER_KEYS.has(ev.key)) {
        // Shift held to type a capital, or the start of a shortcut.
      } else if (ev.ctrlKey || ev.altKey || ev.metaKey) {
        // A shortcut (format, run, copy) does what it does, list closed.
        close();
      } else if (CURSOR_KEYS.has(ev.key)) {
        // It moves the cursor after this event. A key that types is
        // followed by its input.
        setTimeout(follow, 0);
      }
    },
    true,
  );

  ta.addEventListener("input", (ev) => {
    if (accepting) return;
    const typed = /^insert(Text|CompositionText)$/.test(ev.inputType || "") && ev.data ? [...ev.data].pop() : "";
    if (shown && ev.inputType && follow()) return;
    close();
    if (typed === "." || (typed && IDENT_CHAR.test(typed))) timer = setTimeout(request, COMPLETE_DELAY_MS);
  });
  ta.addEventListener("blur", close);
}

// enhanceMultiFile renders a block split by `// FILE: <name>` markers as a
// editor with one pane per file, picked from a tab strip (tabsNav) or, for a
// larger block, a file tree (treeNav, usesTree), a shared output panel
// below, and a single Run dispatch that stitches all panes back together
// with the FILE markers (matching the convention runtime.SplitMultiFile
// parses).
//
// Each file carries its own textarea + tree-sitter highlight layer, so
// edits in one file don't disturb others' state, and exactly one pane
// shows at a time. Each Nomi tab gets the analyzer's semantic tokens and LSP hover from one
// analysis of the whole program (every tab, nomi.toml and the catalogs, as
// the run builds it), so a name one tab imports from another resolves. A
// tab's text is its file's text, so a position in the tab is a position in
// that file and needs no offset. TOML tabs get neither. A block that draws
// (frame, its recorded first frame, or null) gets the picture a
// single-file one gets (blockPicture), whose Run runs it, and a lesson
// (lesson, lessonOf's, or null) is wired as a single-file one is. In a
// ```nomi-run frame block (framed) each Nomi tab mutes its frame
// (editorLayer).
async function enhanceMultiFile(pre, files, parser, query, marked, DOMPurify, expectError, manual, recorded, readOnlyGlobs, tools = [], predict = false, frame = null, lesson = null, framed = false, built = null, seconds = null) {
  const draws = frame !== null || seconds !== null;
  const runs = blockRuns(draws, manual, lesson);
  const tree = usesTree(files);
  const widget = document.createElement("div");
  widget.className = "nomi-interactive nomi-multifile" + (tree ? " nomi-has-tree" : "");

  const main = document.createElement("div");
  main.className = "nomi-main";
  const bar = document.createElement("div");
  bar.className = "nomi-bar";
  const editors = document.createElement("div");
  editors.className = "nomi-editors";
  main.append(bar, editors);
  const hint = tabHint(main);
  const out = outputPanel(OUTPUT_LABEL);
  widget.append(main, out.panel);
  const sound = seconds === null ? null : { seconds, staged: () => (built?.source === stitchSource() ? built.sound : null) };
  const { stage, goal } = blockPicture(out, frame, (canvases) => drawRun(canvases), lesson, pre.dataset.nomiAnimates === "1", pre.dataset.nomiReadsInput === "1", sound);

  // The block opens on the file its static view shows (firstFile).
  const first = firstFile(files);

  const panes = files.map((file, i) => {
    const lang = fileLanguage(file.name);
    const pane = document.createElement("div");
    pane.className = "nomi-editor";
    if (i !== first) pane.hidden = true;
    pane.innerHTML =
      '<pre class="nomi-tour nomi-hl" aria-hidden="true"></pre>' +
      '<textarea class="nomi-src" rows="1" spellcheck="false" autocapitalize="off" autocorrect="off"></textarea>';
    editors.appendChild(pane);

    const hl = pane.querySelector(".nomi-hl");
    const ta = pane.querySelector(".nomi-src");
    // A base64 file's tab is one line saying what it holds; the run reads
    // the section as the block wrote it (stitchSource).
    ta.value = file.base64 ? base64Placeholder(file.body) : file.body;
    if (!file.base64) ta.written = file.body;
    // Setting the value leaves the caret at the end, and focusing the pane
    // later would scroll the textarea and the page to it.
    ta.setSelectionRange(0, 0);
    ta.setAttribute("aria-label", file.name);
    ta.dataset.file = file.name;
    const readOnly = readOnlyReason(file, lang, readOnlyGlobs);
    if (readOnly) {
      ta.readOnly = true;
      pane.classList.add("is-readonly");
    }

    const layer = lang === "nomi" ? editorLayer(hl, ta, framed) : null;
    return { file, lang, readOnly, pane, hl, ta, layer, captures: null, code: ta.value };
  });

  // The tabs as the run reads them; hover sends the same text, so a hover
  // after a run reuses the worker's analysis of it.
  const stitchSource = () =>
    stitchFiles(panes.map((p) => ({ name: p.file.name, base64: p.file.base64, body: p.file.base64 ? p.file.body : p.ta.value })));

  const split = splitPanes(widget, main, bar, editors, panes, first);
  const nav = (tree ? treeNav : tabsNav)(widget, bar, panes, first, (i, focus) => {
    split.show(i);
    if (focus) panes[i].ta.focus({ preventScroll: true });
  }, panes.length > 1 ? split.controls : null);
  split.nav = nav;
  split.render();

  pre.replaceWith(widget);
  goal?.still();
  if (!predict) stage?.still();
  const live = attachControls(widget, bar, out, expectError, runs.button ? () => run() : null, () => {
    edited = true;
    formatNow(nomiPanes.map((q) => ({ p: q, body: q.ta.value })));
  }, !draws);
  const trackExpected = expectError ? expectedErrorTracker(stitchFiles(files), live) : () => {};
  // Only the Nomi files go through the formatter: `nomi fmt` would read a
  // nomi.toml or a data file as Nomi statements and space them apart.
  const nomiPanes = panes.filter((p) => p.lang === "nomi");

  const block = { req: 0 };
  let formatToken = 0;
  let cleanFormatSnapshots = null;
  // As in a single-file editor, the files keep the page's text until the
  // reader edits one of them.
  let edited = false;

  const paint = (p) => {
    p.code = p.ta.value;
    if (p.lang !== "nomi") {
      p.hl.innerHTML = renderData(p.lang, p.code, EDITOR_RENDER);
      return;
    }
    p.captures = query.captures(parser.parse(p.code).rootNode);
    p.layer.draw(p.captures, null, p.code);
  };

  // Formats each tab whose text is still what was read, then runs once if
  // any changed.
  const formatNow = (snapshots) => {
    if (snapshots.some((s) => s.p.ta.value !== s.body || s.p.composing)) return;
    let remaining = snapshots.length;
    let changed = false;
    const token = ++formatToken;
    for (const s of snapshots) {
      requestFormat(s.body, (formatted, error) => {
        if (token === formatToken && !error && s.p.ta.value === s.body && !s.p.composing) {
          if (applyFormattedSource(s.p.ta, s.body, formatted)) {
            paint(s.p);
            changed = true;
          }
        }
        remaining--;
        if (remaining === 0 && token === formatToken && changed) {
          live.flashFormatting();
          rerun();
        }
      });
    }
  };
  // Leaving the editor (focus outside every tab) formats tabs a run found
  // good, as saving does.
  const focusInPanes = () => panes.some((p) => document.activeElement === p.ta);
  const formatIfLeft = () => {
    if (!edited || focusInPanes() || !cleanFormatSnapshots) return;
    if (cleanFormatSnapshots.every((s) => s.p.ta.value === s.body)) formatNow(cleanFormatSnapshots);
  };
  // paintTabs paints each Nomi tab still holding the code it had when the
  // tokens were asked for (painted) with its tokens in sem and its frame
  // lines in frame.
  const paintTabs = (painted, sem, frame) => {
    for (const { p, code, captures } of painted) {
      if (p.code === code) p.layer.draw(captures, sem?.[p.file.name] || [], code, frame?.[p.file.name] ?? null);
    }
  };
  // A block an edit does not run (a manual one, or one its picture's button
  // runs) asks for the analyzer's tokens alone, which a run would bring.
  const tokens = () => {
    const painted = nomiPanes.map((p) => ({ p, code: p.code, captures: p.captures }));
    requestSem(stitchSource(), nomiPanes.map((p) => p.file.name), (sem, frame) => {
      if (sem) paintTabs(painted, sem, frame);
    }, built);
  };
  // After a format the code runs again, so that its output names the new
  // lines, except a block its picture's Run runs (blockRuns): formatting
  // keeps a program's meaning, so the picture is still this text's, and a
  // program running on it keeps running.
  const rerun = () => {
    if (runs.onStage) tokens();
    else run();
  };
  const drawRun = (canvases) => {
    const painted = nomiPanes.map((p) => ({ p, code: p.code, captures: p.captures }));
    const snapshots = nomiPanes.map((p) => ({ p, body: p.ta.value }));
    return drawOnStage(block, stage, out, stitchSource(), nomiPanes.map((p) => p.file.name), built?.image, canvases, parser, query, (sem, frame) =>
      paintTabs(painted, sem, frame),
    lesson, () => {
      cleanFormatSnapshots = snapshots;
      formatIfLeft();
    });
  };

  const run = () => {
    const id = ++reqSeq;
    block.req = id;
    const snapshots = nomiPanes.map((p) => ({ p, body: p.ta.value }));
    const stitched = stitchSource();
    const painted = nomiPanes.map((p) => ({ p, code: p.code, captures: p.captures }));
    out.setNote("");
    live.setStale(false);
    live.setRunning(true);
    const status = out.beginRun(manual ? 0 : STATUS_DELAY_MS);
    dispatch(id, stitched, {
      onLoading: status.loading,
      onStart: status.started,
      onSem: (sem, frame) => {
        if (block.req === id) paintTabs(painted, sem, frame);
      },
      onRun: (output, error, written, stage) => {
        if (block.req !== id) return;
        live.setRunning(false);
        status.end();
        // The files the block's tools wrote (the files `generate`
        // wrote) replace their tabs' text, as the tool replaces them
        // on disk.
        for (const p of panes) {
          const text = written?.[p.file.name];
          if (text !== undefined && text !== p.ta.value) {
            p.ta.value = text;
            paint(p);
          }
        }
        trackExpected(stitched, error);
        showOutput(out, output, error, stage, parser, query);
        lesson?.result(output, error, stitched);
        cleanFormatSnapshots = error ? null : snapshots;
        if (error) live.setFormatting(false);
        else formatIfLeft();
      },
      onFail: (reason, stage) => {
        if (block.req !== id) return;
        live.setRunning(false);
        status.end();
        showOutput(out, "", reason, stage || "", parser, query);
        lesson?.result("", reason, stitched);
        cleanFormatSnapshots = null;
        live.setFormatting(false);
      },
    }, nomiPanes.map((p) => p.file.name), tools, manual, runs.mode);
  };

  let debounce;
  panes.forEach((p) => {
    p.composing = false;
    paint(p);
    if (p.lang === "nomi") {
      attachHover(p.ta, marked, DOMPurify, (line, col, cb) =>
        requestHover(stitchSource(), line, col, cb, p.file.name),
      );
      attachCompletion(p.ta, marked, DOMPurify, () => p.captures, (line, col, cb) =>
        requestCompletion(stitchSource(), p.file.name, line, col, cb),
      );
    }
    p.ta.addEventListener("input", () => {
      edited = true;
      hideTooltip();
      cleanFormatSnapshots = null;
      formatToken++;
      live.setFormatting(false);
      paint(p);
      clearTimeout(debounce);
      stage?.edited();
      if (manual) live.setStale(true);
      debounce = setTimeout(manual || draws ? tokens : run, DEBOUNCE_MS);
    });
    p.ta.addEventListener("compositionstart", () => {
      p.composing = true;
      live.setFormatting(false);
    });
    p.ta.addEventListener("compositionend", () => {
      p.composing = false;
    });
    // Moving between tabs is not leaving: the check waits a turn so the
    // next tab has focus before it looks.
    p.ta.addEventListener("blur", () => setTimeout(formatIfLeft, 0));
    p.ta.addEventListener("keydown", (ev) => {
      if (isFormatShortcut(ev) && p.lang === "nomi" && !p.ta.readOnly) {
        ev.preventDefault();
        edited = true;
        formatNow(nomiPanes.map((q) => ({ p: q, body: q.ta.value })));
        return;
      }
      if ((manual || draws) && ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) {
        ev.preventDefault();
        if (runs.onStage) stage.start();
        else run();
      }
    });
    tabKeys(p.ta, hint);
  });

  if (recorded === null && !manual) {
    run();
    return;
  }
  // The block shows its recorded output, over the files as the block holds
  // them (a tool's generated files as committed), and asks only for the
  // analyzer's tokens, which a run would bring; the reader's first edit
  // runs it.
  showRecorded(out, recorded, expectError, manual || draws ? runWord(stage) : null, parser, query);
  if (predict) holdForPrediction(out, panes.map((p) => p.ta), () => stage?.still());
  lesson?.attach(widget, out, runWord(stage));
  const id = ++reqSeq;
  block.req = id;
  const painted = nomiPanes.map((p) => ({ p, code: p.code, captures: p.captures }));
  requestSem(stitchSource(), nomiPanes.map((p) => p.file.name), (sem, frame) => {
    if (block.req === id && sem) paintTabs(painted, sem, frame);
  }, built);
}

// showOutput writes a run's output and error into the output panel, and its
// heading, by the stage the run failed at (cmd/nomi-wasm's stages):
//
//   - "compile": the heading says the program did not compile, and the
//     panel holds the diagnostics with their help, and no output.
//   - "run": the program stopped (a trap, a failed `?` in main, an exit
//     with a status). The panel holds what it printed, then the failure
//     as a closing line of its own (showStop).
//   - "tests", or "" (a failure outside the program, such as the wasm not
//     loading): the error follows the output, on the line after it.
//
// A program that did not compile or that stopped has its picture's canvas
// put away (tour.css's .is-failed), so its message sits under the
// picture's heading, next to the code the failure is about. A run that
// printed nothing and did not fail is silent, and under a picture a silent
// panel shows no Output heading and no "(no output)" (.is-silent). With
// kept, the panel stays in place, its heading over nothing, as a picture
// whose program runs on keeps it once the program has printed (drawOnStage).
//
// internal/doctest's Shown is the output and then the error, which a
// block that fails on purpose holds in its expect block (showRecorded).
function showOutput(panel, output, error, stage, parser, query, kept = false) {
  const out = panel.out;
  panel.panel.classList.remove("is-recorded");
  panel.setHeading(error ? stage : "");
  panel.panel.classList.toggle("is-failed", !!error && (stage === "compile" || stage === "run"));
  panel.panel.classList.toggle("is-silent", !output && !error && !kept);
  out.textContent = "";
  if (error && stage === "compile") {
    appendDiagnostics(out, error);
    return;
  }
  if (output) appendRunText(out, output, "", parser, query);
  if (error && stage === "run") {
    showStop(out, error, parser, query);
    return;
  }
  if (error) {
    if (output && !output.endsWith("\n")) out.appendChild(document.createTextNode("\n"));
    appendRunText(out, error, "nomi-err", parser, query);
  }
  if (!output && !error && !kept) out.textContent = "(no output)";
}

// A diagnostic's help or note line, after its file, line and column.
const DIAGNOSTIC_ASIDE = /^[^\s:]+\.nomi:\d+:\d+: (help|note): /;

// appendDiagnostics writes a compile error's lines: each error in the
// error color, and each help or note that follows one in the text's.
function appendDiagnostics(out, text) {
  for (const line of text.replace(/\n+$/, "").split("\n")) {
    if (out.childNodes.length) out.appendChild(document.createTextNode("\n"));
    const s = document.createElement("span");
    s.className = DIAGNOSTIC_ASIDE.test(line) ? "nomi-diag-aside" : "nomi-err";
    s.textContent = line;
    out.appendChild(s);
  }
}

// showStop closes a run's output with the failure that stopped it, as a
// line of its own, styled apart from what the program printed: "Stopped at
// line 9: division by zero" for a failure at a line (`line 9: ...`),
// "Exited with status 2: <message>" for a process exit, and "Stopped:
// <failure>" for any other (`error: ` dropped, which the label says).
function showStop(out, failure, parser, query) {
  const lines = failure.replace(/\n+$/, "").split("\n");
  let label = "Stopped";
  let message = lines.join("\n");
  const exit = EXIT_STATUS.exec(lines[lines.length - 1]);
  const at = /^line (\d+): ([^]*)$/.exec(message);
  if (exit) {
    label = "Exited with status " + exit[1];
    message = lines.slice(0, -1).join("\n");
  } else if (at) {
    label = "Stopped at line " + at[1];
    message = at[2];
  } else if (message.startsWith("error: ")) {
    message = message.slice("error: ".length);
  }
  const stop = document.createElement("span");
  stop.className = "nomi-stop";
  const head = document.createElement("span");
  head.className = "nomi-stop-label";
  head.textContent = label;
  stop.append(head);
  if (message) {
    stop.append(document.createTextNode(": "));
    appendRunText(stop, message, "", parser, query);
  }
  out.append(stop);
}

function appendRunText(out, text, fallbackClass, parser, query) {
  const parts = text.split(/(\n)/);
  let inDbgBlock = false;
  for (const part of parts) {
    if (part === "") continue;
    if (part === "\n") {
      out.appendChild(document.createTextNode(part));
      continue;
    }
    const dbgState = appendHighlightedDbgLine(out, part, parser, query);
    if (dbgState) {
      inDbgBlock = dbgState === "block";
      continue;
    }
    if (inDbgBlock && appendHighlightedDbgContinuationLine(out, part, parser, query)) continue;
    if (!/^\s/.test(part)) inDbgBlock = false;
    if (appendHighlightedRunLine(out, part, parser, query)) continue;
    const cls = classForRunLine(part, fallbackClass);
    if (!cls) {
      out.appendChild(document.createTextNode(part));
      continue;
    }
    const s = document.createElement("span");
    s.className = cls;
    s.textContent = part;
    out.appendChild(s);
  }
}

function appendHighlightedRunLine(out, line, parser, query) {
  const value = line.match(/^(\s{6,}=\s)(.+)$/);
  if (value) {
    out.appendChild(document.createTextNode(value[1]));
    appendNomiInline(out, value[2], parser, query);
    return true;
  }

  const code = line.match(/^(\s{4,})(.+)$/);
  if (!code) return false;
  if (/^(where\b|defined as:|pipeline values:|values:|actual:)/.test(code[2])) return false;
  // A line diff's header and rows are not source: classForRunLine colors them.
  if (DIFF_HEADER.test(line) || DIFF_ROW.test(line)) return false;

  out.appendChild(document.createTextNode(code[1]));
  appendNomiInline(out, code[2], parser, query);
  return true;
}

function appendHighlightedDbgLine(out, line, parser, query) {
  const prefix = line.match(/^(dbg) (line \d+:)( ?)/);
  if (!prefix) return "";

  const label = document.createElement("span");
  label.className = "nomi-dbg-label";
  label.textContent = prefix[1];
  out.appendChild(label);
  out.appendChild(document.createTextNode(" "));

  const loc = document.createElement("span");
  loc.className = "nomi-dbg-loc";
  loc.textContent = prefix[2];
  out.appendChild(loc);
  out.appendChild(document.createTextNode(prefix[3]));

  const rest = line.slice(prefix[0].length);
  const valueSep = rest.lastIndexOf(" = ");
  if (valueSep < 0) {
    appendNomiInline(out, rest, parser, query);
    return rest === "" ? "block" : "line";
  }

  appendNomiInline(out, rest.slice(0, valueSep), parser, query);
  out.appendChild(document.createTextNode(" = "));
  appendNomiInline(out, rest.slice(valueSep + 3), parser, query);
  return "line";
}

function appendHighlightedDbgContinuationLine(out, line, parser, query) {
  const value = line.match(/^(\s{2}=\s)(.+)$/);
  if (value) {
    out.appendChild(document.createTextNode(value[1]));
    appendNomiInline(out, value[2], parser, query);
    return true;
  }

  const code = line.match(/^(\s{2})(.+)$/);
  if (!code) return false;
  out.appendChild(document.createTextNode(code[1]));
  appendNomiInline(out, code[2], parser, query);
  return true;
}

function appendNomiInline(out, code, parser, query) {
  const s = document.createElement("span");
  s.className = "nomi-inline-code";
  try {
    const captures = query.captures(parser.parse(code).rootNode);
    s.innerHTML = render(captures, [], code);
  } catch (_) {
    s.textContent = code;
  }
  out.appendChild(s);
}

// A failed assertion's line diff: the header naming the two sides, and each
// row's optional source line number, its `-`, `+` or blank marker, and `│`.
const DIFF_HEADER = /^\s{4,}.*\(-\) and .*\(\+\) differ$/;
const DIFF_ROW = /^\s{4,}(?:\d+\s+)?([-+ ]) │/;

function classForRunLine(line, fallbackClass) {
  if (/^FAIL\b/.test(line) || /^test result: FAILED\b/.test(line)) return "nomi-test-fail";
  if (/^ok\b/.test(line) || /^test result: ok\b/.test(line)) return "nomi-test-ok";
  if (/^  line \d+/.test(line)) return "nomi-test-detail";
  if (DIFF_HEADER.test(line)) return "nomi-test-detail";
  const row = line.match(DIFF_ROW);
  if (row) return row[1] === "-" ? "nomi-test-fail" : row[1] === "+" ? "nomi-test-ok" : fallbackClass;
  if (/^\s{4,}(where\b|defined as:|pipeline values:|values:|actual:)/.test(line)) return "nomi-test-detail";
  if (/^    /.test(line)) return "nomi-test-code";
  return fallbackClass;
}


// --- hover tooltip ---
function measureCharWidth(cs) {
  const m = document.createElement("span");
  m.style.cssText = "position:absolute;visibility:hidden;white-space:pre;top:-9999px;left:-9999px";
  m.style.fontFamily = cs.fontFamily;
  m.style.fontSize = cs.fontSize;
  m.style.fontWeight = cs.fontWeight;
  m.style.letterSpacing = cs.letterSpacing;
  m.textContent = "0".repeat(40);
  document.body.appendChild(m);
  const w = m.getBoundingClientRect().width / 40;
  m.remove();
  return w || 8;
}

let tipEl = null;
let hideTimer = null;
// tooltip answers the shared tooltip element, inside the open large view
// while there is one: a modal <dialog> sits in the top layer, above
// anything in the page's body whatever its z-index.
function tooltip() {
  if (!tipEl) {
    tipEl = document.createElement("div");
    tipEl.className = "nomi-hover";
    // Hovering the tooltip itself cancels a pending hide so the user can reach
    // it (e.g. to scroll horizontally on a long signature); leaving the tooltip
    // dismisses it. Editor `mousemove` may re-show it over the same token.
    tipEl.addEventListener("mouseenter", () => clearTimeout(hideTimer));
    tipEl.addEventListener("mouseleave", hideTooltip);
  }
  const host = modal?.current ? modal.dialog : document.body;
  if (tipEl.parentNode !== host) host.appendChild(tipEl);
  return tipEl;
}

function showTooltip(html, x, y) {
  tooltip();
  clearTimeout(hideTimer);
  tipEl.innerHTML = html;
  tipEl.style.display = "block";
  const pad = 14;
  const r = tipEl.getBoundingClientRect();
  let left = x + pad;
  let top = y + pad;
  if (left + r.width > window.innerWidth - 8) left = x - r.width - pad;
  if (top + r.height > window.innerHeight - 8) top = y - r.height - pad;
  tipEl.style.left = Math.max(8, left) + "px";
  tipEl.style.top = Math.max(8, top) + "px";
}
function scheduleHideTooltip() {
  clearTimeout(hideTimer);
  hideTimer = setTimeout(hideTooltip, 150);
}
function hideTooltip() {
  clearTimeout(hideTimer);
  if (tipEl) tipEl.style.display = "none";
}

// CommonMark via marked + DOMPurify. The marked renderer is configured
// in `syntax()` to route Nomi fences through the tree-sitter highlighter;
// everything else goes through marked's
// default. DOMPurify.sanitize is the last hop before innerHTML insertion
// so a stray <script> in any future user-authored doc comment can't
// reach the DOM. A hover links the site absolutely (an editor has no other
// way to reach it); here the link is made relative, so it opens the page
// on the site the tour is served from, a local dev server included.
function renderHoverMarkdown(md, marked, DOMPurify) {
  return DOMPurify.sanitize(marked.parse(md.replaceAll("](https://nomi-lang.org/", "](/")));
}

// highlightStatic renders a plain ```nomi block as a highlighted,
// non-interactive code block — syntactic layer only (no worker/semtokens),
// except a ```nomi-run frame lesson's solution of one file
// (data-nomi-framed), which asks for its tokens and mutes its frame, as the
// lesson's editor does. A built page arrives with both baked in
// (prehighlight.mjs) and never reaches here.
async function highlightStatic(pre) {
  if (pre.dataset.enhanced) return;
  pre.dataset.enhanced = "1";
  const { parser, query } = await syntax();
  const code = pre.querySelector("code").textContent.replace(/\n+$/, "");
  const out = document.createElement("pre");
  out.className = "nomi-tour nomi-code-nomi";
  const captures = query.captures(parser.parse(code).rootNode);
  out.innerHTML = render(captures, [], code);
  pre.replaceWith(chipped(out, "nomi"));
  if (pre.dataset.nomiFramed === "1") {
    requestSem(code, null, (sem, frame) => {
      out.innerHTML = render(captures, sem || [], code, { frameLines: frame ?? [] });
    });
  }
}

// --- copy buttons ---
// Every code block on the site has one Copy button, made by copyButton:
// each static block (copyControls) at its top right, and each live editor
// in its controls (attachControls), where it copies the open file as the
// reader has edited it. A static block copies what the build decided
// (rehype-shiki.mjs): a ```console block's commands, which it carries as
// data-nomi-commands ("" for a block of output alone, which gets no
// button), and any other block its text as written. A ```tree block is a
// list, not a <pre>, and gets none. Without a Clipboard API the page may
// write, the page shows no button at all.

const COPY_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<rect x="5.5" y="5.5" width="8" height="8" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/>' +
  '<path d="M3.5 10.5h-.5a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1v.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>';
const COPIED_ICON =
  '<svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" focusable="false">' +
  '<path d="M3 8.5l3.2 3.2L13 4.8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>';
// How long a button says "Copied" after a copy.
const COPIED_MS = 2000;

// clipboardWritable settles to whether the page may write the clipboard:
// not without the Clipboard API (an old browser, a page not served
// securely) or once the browser has denied it. A browser that does not
// name the permission allows a write on a press. A write it refuses
// settles it to false (copyButton), so an editor opened later has no
// button either.
let clipboardWritable = (async () => {
  if (!window.isSecureContext || typeof navigator.clipboard?.writeText !== "function") return false;
  try {
    const status = await navigator.permissions.query({ name: "clipboard-write" });
    return status.state !== "denied";
  } catch {
    return true;
  }
})();

// copyAnnounce says a copy's outcome through the page's one live region,
// made on the first copy.
let copyLive = null;
let copyLiveTimer;
function copyAnnounce(text) {
  if (!copyLive) {
    copyLive = document.createElement("span");
    copyLive.className = "nomi-sr-only";
    copyLive.setAttribute("role", "status");
    copyLive.setAttribute("aria-live", "polite");
    document.body.append(copyLive);
  }
  // Emptied first, so a second copy of the same block is announced again.
  copyLive.textContent = "";
  requestAnimationFrame(() => {
    copyLive.textContent = text;
  });
  clearTimeout(copyLiveTimer);
  copyLiveTimer = setTimeout(() => {
    copyLive.textContent = "";
  }, COPIED_MS);
}

// copyButton makes the button that copies text() and says "Copied" for
// COPIED_MS. A write the browser refuses takes every copy button off the
// page, since none of them can copy.
function copyButton(label, text) {
  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "nomi-copy";
  btn.setAttribute("aria-label", label);
  btn.title = label;
  btn.innerHTML = COPY_ICON + COPIED_ICON + '<span class="nomi-copy-done" aria-hidden="true">Copied</span>';
  let timer;
  btn.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText(text());
    } catch {
      clipboardWritable = Promise.resolve(false);
      for (const b of document.querySelectorAll(".nomi-copy")) b.remove();
      copyAnnounce("This browser does not let the page copy.");
      return;
    }
    btn.classList.add("is-copied");
    copyAnnounce("Copied");
    clearTimeout(timer);
    timer = setTimeout(() => btn.classList.remove("is-copied"), COPIED_MS);
  });
  return btn;
}

// copyControls gives each static block of the page its button, in a box
// around the block (and its language chip) that holds the button in its
// top right. The text is read at the press, from the box: a ```nomi block
// the page highlights later is a new <pre> in the same box.
function copyControls() {
  for (const pre of document.querySelectorAll(".sl-markdown-content pre")) {
    if (pre.closest(".nomi-interactive")) continue;
    // A runnable block becomes a live editor, which has its own button.
    if (pre.querySelector(":scope > code.language-nomi-run, :scope > code.language-nomi-test")) continue;
    const commands = pre.dataset.nomiCommands;
    if (commands === "") continue;
    const block = pre.parentElement.classList.contains("nomi-chip") ? pre.parentElement : pre;
    const box = document.createElement("div");
    box.className = "nomi-copyable";
    block.replaceWith(box);
    box.append(block);
    const text = commands !== undefined ? () => commands : () => box.querySelector("pre").textContent.replace(/\n+$/, "");
    box.append(copyButton(commands !== undefined ? "Copy command" : "Copy", text));
    cornerFit.observe(box);
  }
  document.fonts?.ready.then(() => fitCorners([...document.querySelectorAll(".nomi-copyable")]));
}

// fitCorners keeps each box's first line out from under its corner (the
// button, and a chip beside it): a box whose first line runs into the
// <pre>'s right padding, which tour.css sizes to the corner, moves its code
// below the corner (is-crowded). It reads every box before it writes any,
// so a page of blocks is laid out once.
function fitCorners(boxes) {
  const crowded = boxes.map((box) => {
    const pre = box.querySelector("pre");
    if (!pre) return false;
    const walker = document.createTreeWalker(pre, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    range.setStart(pre, 0);
    range.setEnd(pre, pre.childNodes.length);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const at = node.data.indexOf("\n");
      if (at >= 0) {
        range.setEnd(node, at);
        break;
      }
    }
    const style = getComputedStyle(pre);
    const rect = pre.getBoundingClientRect();
    const contentRight = rect.left + pre.clientLeft + pre.clientWidth - parseFloat(style.paddingRight);
    return range.getBoundingClientRect().right + pre.scrollLeft > contentRight;
  });
  boxes.forEach((box, i) => box.classList.toggle("is-crowded", crowded[i]));
}
const cornerFit = new ResizeObserver((entries) => fitCorners(entries.map((e) => e.target)));

clipboardWritable.then((writable) => {
  if (writable) copyControls();
});

// --- the home page's waves ---
// The waves under the hero raise one swell, and the wordmark above them
// rides it (tour.css: .nomi-home-waves.is-swelling, .hero > img.is-bobbing),
// when the pointer or the focus arrives on one of the hero's buttons, when
// the pointer arrives on the wordmark or the waves, and when the install
// command's Copy button is pressed. Each class stays until its animation ends, so a pointer
// that leaves at once does not cut the movement short, and one under way is
// not started again.
{
  const waves = document.querySelector(".nomi-home-waves");
  if (waves) {
    // The hero holds a wordmark for each theme and shows one.
    const marks = [...document.querySelectorAll(".hero > img")];
    const moving = [[waves, "is-swelling"], ...marks.map((mark) => [mark, "is-bobbing"])];
    for (const [el, name] of moving) {
      el.addEventListener("animationend", (ev) => {
        if (ev.target === el) el.classList.remove(name);
      });
    }
    // Only what is shown: a hidden wordmark runs no animation to end.
    const swell = () => {
      for (const [el, name] of moving) if (el.offsetParent) el.classList.add(name);
    };
    for (const link of document.querySelectorAll(".hero .actions a")) {
      link.addEventListener("pointerenter", swell);
      link.addEventListener("focus", swell);
    }
    for (const el of [waves, ...marks]) el.addEventListener("pointerenter", swell);
    document.querySelector(".nomi-home-install")?.addEventListener("click", (ev) => {
      if (ev.target.closest(".nomi-copy")) swell();
    });
  }
}

// --- tab groups (cmd/nomi-docgen/tabs.go writes them) ---
// A group is a div.nomi-tabgroup whose data-tabs names its key (`os`,
// `editor`), holding a div.nomi-tabpanel per tab, whose data-tab is its
// label and whose first child (p.nomi-tablabel) shows it. Without this
// script every panel shows under its label. tabGroup gives a group the tab
// strip a multi-file editor has (tabsNav) and shows one panel. A choice
// belongs to the key: picking a tab shows that label in every group of the
// page with the key, and is kept (TAB_STORE), so a later page opens on it.
// With nothing kept, a key with a detector in TAB_DETECT opens on what it
// answers, and any other on its first tab. tour.css stacks a group's panels
// in one cell, the tallest setting its height, and holds the strip's height
// from first paint, so choosing a tab moves nothing on the page.

const TAB_STORE = (key) => `nomi-tab-${key}`;
const TAB_DETECT = { os: detectOS };
const tabGroups = []; // { key, show(label) }

// detectOS answers the `os` label for the reader's system: Windows, Linux
// (Android and ChromeOS too, whose shells are Linux), and macOS for an
// Apple system or one it cannot tell.
function detectOS() {
  const platform = navigator.userAgentData?.platform || navigator.platform || navigator.userAgent || "";
  if (/mac|iphone|ipad|ipod/i.test(platform)) return "macOS";
  if (/win/i.test(platform)) return "Windows";
  if (/linux|android|cros|chrome os|x11|bsd/i.test(platform)) return "Linux";
  return "macOS";
}

function keptTab(key) {
  try {
    return localStorage.getItem(TAB_STORE(key));
  } catch {
    return null;
  }
}

// chooseTab shows label in every group with key and keeps it.
function chooseTab(key, label) {
  try {
    localStorage.setItem(TAB_STORE(key), label);
  } catch {
    // The choice holds for this page.
  }
  for (const g of tabGroups) if (g.key === key) g.show(label);
}

function tabGroup(group) {
  const key = group.dataset.tabs;
  const panels = [...group.children].filter((el) => el.classList.contains("nomi-tabpanel"));
  const labels = panels.map((p) => p.dataset.tab);
  const strip = document.createDocumentFragment();
  const nav = tabsNav(
    group,
    strip,
    panels.map((pane, i) => ({ file: { name: labels[i] }, pane })),
    0,
    (i) => chooseTab(key, labels[i]),
  );
  group.prepend(strip);
  const show = (label) => {
    const at = labels.indexOf(label);
    if (at < 0) return;
    nav.activate(at);
    panels.forEach((p, i) => {
      p.hidden = i !== at;
    });
  };
  tabGroups.push({ key, show });
  show([keptTab(key), TAB_DETECT[key]?.()].find((l) => labels.includes(l)) ?? labels[0]);
  group.classList.add("is-ready");
}
document.querySelectorAll(".nomi-tabgroup:not(.is-ready)").forEach(tabGroup);

// --- build blocks: the editor the reader brings to a chapter's steps ---
// A ```nomi-run build block arrives in the first of its places, and each
// `<!-- edit here -->` line after it is another, empty (rehype-shiki.mjs's
// editPlace): a div.nomi-edit-place whose data-nomi-build names the block,
// with a "Your program" header and a row, both hidden. Every place shows
// its header. One place has the block at a time, and the block is open
// there, under the header, in the place that holds it (is-held, holds).
// Every other place has its row there, the program's tabs, and under the
// row the first lines of the program, fading out, as the top of an editor
// not opened yet. A press anywhere on the two opens the block there. The
// block starts collapsed where it was written: that place has the block
// but does not hold it, so it shows the row and the lines, and under them
// the block's picture and output, its code put away (tour.css, from the
// first paint). bringBuild moves the widget, the same
// nodes and not a copy, to the place whose button the reader pressed, as
// openModal moves it into the large view: what the reader typed, the open
// tab, the output and a run in flight stay with it. A canvas handed to the
// worker keeps drawing where it is moved, and its observers keep watching
// it there. A block not enhanced yet is enhanced first. The widget arrives
// where the row of tabs was on the screen, with its editor focused, and
// opens downward from it. Where the block was collapsed it stays, and opens
// downward from the height the row, the lines and the widget had.
async function bringBuild(to) {
  const places = [...document.querySelectorAll(".nomi-edit-place")].filter((p) => p.dataset.nomiBuild === to.dataset.nomiBuild);
  const holder = () => places.find((p) => p.firstElementChild && !p.firstElementChild.matches(".nomi-edit-head"));
  const first = holder()?.firstElementChild;
  if (!first) return;
  if (first.matches("pre, .is-static")) {
    io.unobserve(first);
    await enhance(first).catch(() => {});
  }
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const from = holder();
  if (!from || (from === to && to.classList.contains("is-held"))) return;
  const widget = from.firstElementChild;
  hideTooltip();
  widget.closeFileMenu?.();
  const restoreScroll = scrollState(widget);
  const focused = widget.contains(document.activeElement) ? document.activeElement : null;
  // The widget opens where the pressed button was on the screen, so what
  // the reader was reading above it, the step's code, stays in sight: the
  // place the widget left closes, which moves everything under it up.
  const head = to.querySelector(":scope > .nomi-edit-head");
  const was = head.getBoundingClientRect().top;
  // What the place shows under its header before the editor: the row of
  // tabs and the fading lines, and the collapsed widget when it is there.
  const shut = [...to.querySelectorAll(":scope > .nomi-edit-here, :scope > .nomi-edit-peek, :scope > .nomi-interactive")].reduce((h, el) => h + el.getBoundingClientRect().height, 0);
  if (from !== to) to.prepend(widget);
  for (const p of places) holds(p, p === to);
  nameBuild(places, widget);
  offerStep(widget, to);
  restoreScroll();
  scrollBy({ top: head.getBoundingClientRect().top - was, behavior: "instant" });
  const top = head.getBoundingClientRect().top;
  const covered = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) || 0;
  if (top < covered || top >= innerHeight) to.scrollIntoView({ block: "start" });
  editorOf(widget, focused)?.focus({ preventScroll: true });
  // The place's row of tabs becomes the editor's own bar, which has the
  // same tabs in the same places and more after them, and the editor
  // opens downward under it, from the height the row and its fading lines
  // had to its own, which moves the text under it down. An editor is
  // often taller than the window, so it opens only as far as the window
  // shows.
  if (!still && shut > 0) {
    const at = widget.getBoundingClientRect();
    const open = Math.min(at.height, Math.max(innerHeight - at.top, shut));
    widget.animate([{ maxHeight: `${shut}px` }, { maxHeight: `${open}px` }], { duration: 280, easing: "ease-out" });
  }
}
// holds marks whether place holds the block open. Every place shows its
// header, "Your program", which is not a button. Joined under it is the
// block in the place that holds it, and in any other the row of tabs that
// bring the block there. The place where the block is collapsed reads "Your
// program so far".
const SO_FAR_LABEL = "Your program so far";
function holds(place, has) {
  const head = place.querySelector(":scope > .nomi-edit-head");
  head.hidden = false;
  head.firstChild.nodeValue = !has && place.firstElementChild !== head ? SO_FAR_LABEL : head.dataset.label;
  place.querySelector(":scope > .nomi-edit-here").hidden = has;
  place.classList.toggle("is-held", has);
}
// nameBuild writes the block's files into each of its places' rows, as
// the editor's own bar has them: a name for each tab, the open one
// marked, or for the one file. Under each row it writes the open file's
// first lines (PEEK_LINES), which the page fades out: a picture of an
// editor, not one. The row and the lines together are one thing to press,
// which brings the block to the place.
const PEEK_LINES = 5;
const PEEK_HINT = "Edit your program here";
function nameBuild(places, block) {
  const open = [...block.querySelectorAll("textarea.nomi-src")].find((ta) => !ta.closest("[hidden]"))?.value ?? block.querySelector("code")?.textContent ?? "";
  // A block not enhanced yet has its files in one text, each under its
  // `// FILE:` line, which is not part of the first file.
  const peek = open.replace(/^\/\/ FILE:.*\n/, "").split("\n").slice(0, PEEK_LINES).join("\n");
  const tabs = [...block.querySelectorAll(".nomi-tab")].map((t) => ({ name: t.textContent, open: t.getAttribute("aria-selected") === "true" }));
  const files = tabs.length ? tabs : [{ name: block.querySelector(".nomi-path")?.textContent || SINGLE_FILE, open: true }];
  // A block not enhanced yet marks no tab; its first file is the one shown.
  if (!files.some((f) => f.open)) files[0].open = true;
  for (const p of places) {
    p.querySelector(":scope > .nomi-edit-here > .nomi-edit-file").replaceChildren(
      ...files.map((f) => {
        const tab = document.createElement("span");
        tab.className = f.open ? "nomi-edit-tab is-active" : "nomi-edit-tab";
        tab.textContent = f.name;
        return tab;
      }),
    );
    const row = p.querySelector(":scope > .nomi-edit-here");
    if (!row.nextElementSibling?.matches(".nomi-edit-peek")) {
      const el = document.createElement("div");
      el.className = "nomi-edit-peek";
      el.dataset.pagefindIgnore = "";
      // The row and the lines are one thing to press, and the lines are
      // the button a keyboard reaches, named by what a press does.
      el.setAttribute("role", "button");
      el.tabIndex = 0;
      el.setAttribute("aria-label", PEEK_HINT);
      el.addEventListener("click", () => bringBuild(p));
      el.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        ev.preventDefault();
        bringBuild(p);
      });
      row.addEventListener("click", () => bringBuild(p));
      // The header is part of it too, while the place has no editor: the
      // one that has it shows Reset there.
      p.querySelector(":scope > .nomi-edit-head").addEventListener("click", () => {
        if (!p.classList.contains("is-held")) bringBuild(p);
      });
      // The lines fade in a box of their own, so that the words the page
      // shows under the pointer (PEEK_HINT, tour.css) do not fade with them.
      el.append(document.createElement("div"));
      el.firstElementChild.setAttribute("aria-hidden", "true");
      el.dataset.hint = PEEK_HINT;
      row.after(el);
    }
    row.nextElementSibling.firstElementChild.textContent = peek;
  }
}
// A marker's place may keep the block's program after that step, a hidden
// div[data-nomi-step] (rehype-shiki.mjs's stepAfter). While the widget is
// in such a place, or in the place it was written in, whose program is
// the block as written, the place's header shows "Reset to this step" at
// its right, and in any other place it hides it. A press makes the button
// read "Are you sure?", and a second press types each of the step's files
// into the editor of its name (typeText) and focuses the editor; the
// button reads "Resetting..." for a moment, pressed to no effect, and the
// editor's border flashes (.is-reset in tour.css), so the reader sees
// that something happened even when little of the text changed. Escape,
// leaving the button or moving the widget puts its first words back and
// changes nothing. offerStep makes the button the first time the widget
// is in a place, puts it in the place's header, and points it at the
// place's step.
const RESET_LABEL = "Reset to this step";
const RESET_SURE = "Are you sure?";
const RESET_DOING = "Resetting...";
// What the button does, in the page's tooltip under the pointer or focus.
const RESET_HELP_HTML =
  "<p><strong>Reset to this step.</strong> Replaces your program with the one it should be at this step.</p>" +
  "<p>Use it when your program stops working, or to start the step again.</p>";
const RESET_SHOWN_MS = 550;
function offerStep(widget, place) {
  widget.stepOffer ??= stepOffer(widget);
  place.querySelector(":scope > .nomi-edit-head").append(widget.stepOffer.reset);
  // The place the block was written in offers the program as written, each
  // editor's first text, so a reader can start again.
  const home = document.querySelector(`.nomi-edit-place[data-nomi-build="${place.dataset.nomiBuild}"]`) === place;
  const written = () => [...widget.querySelectorAll("textarea.nomi-src")].filter((ta) => ta.written !== undefined).map((ta) => ({ name: ta.dataset.file, body: ta.written }));
  widget.stepOffer.at(place.querySelector(":scope > [data-nomi-step]")?.textContent ?? (home ? written() : null));
}
function stepOffer(widget) {
  const reset = document.createElement("button");
  reset.type = "button";
  reset.className = "nomi-reset";
  let step = null;
  let doing = 0;
  const ask = (sure) => {
    if (doing) return;
    reset.textContent = sure ? RESET_SURE : RESET_LABEL;
    reset.classList.toggle("is-sure", sure);
  };
  const done = () => {
    clearTimeout(doing);
    doing = 0;
    reset.disabled = false;
    widget.classList.remove("is-reset");
    ask(false);
  };
  ask(false);
  reset.addEventListener("click", () => {
    hideTooltip();
    if (!reset.classList.contains("is-sure")) return ask(true);
    ask(false);
    reset.textContent = RESET_DOING;
    reset.disabled = true;
    widget.classList.add("is-reset");
    doing = setTimeout(done, RESET_SHOWN_MS);
    const files = Array.isArray(step) ? step : (splitFiles(step) ?? [{ name: SINGLE_FILE, body: step }]);
    for (const ta of widget.querySelectorAll("textarea.nomi-src")) {
      const file = files.find((f) => f.name === ta.dataset.file);
      if (file && !file.base64 && file.body !== ta.value) typeText(ta, 0, ta.value.length, file.body, "start");
    }
    editorOf(widget)?.focus({ preventScroll: true });
  });
  // The help is for the button as it first reads, not for its question
  // or while it resets.
  const help = () => {
    if (!doing && !reset.classList.contains("is-sure")) showAnchoredTooltip(RESET_HELP_HTML, reset);
  };
  reset.addEventListener("mouseenter", help);
  reset.addEventListener("mouseleave", scheduleHideTooltip);
  reset.addEventListener("focus", help);
  reset.addEventListener("blur", () => {
    hideTooltip();
    ask(false);
  });
  reset.addEventListener("keydown", (ev) => {
    if (ev.key !== "Escape" || !reset.classList.contains("is-sure")) return;
    ev.preventDefault();
    claimEscape();
    ask(false);
  });
  return {
    reset,
    at(text) {
      step = text;
      done();
      reset.hidden = text === null;
    },
  };
}
// Each place's header also says which it is, counted down the page from
// where the block was written: "Step 1", "Step 2" and so on. No place
// holds the block yet: it is collapsed where it was written.
const stepsSeen = new Map();
for (const place of document.querySelectorAll(".nomi-edit-place")) {
  const head = place.querySelector(":scope > .nomi-edit-head");
  const n = (stepsSeen.get(place.dataset.nomiBuild) ?? 0) + 1;
  stepsSeen.set(place.dataset.nomiBuild, n);
  head.dataset.label = `${head.textContent}: Step ${n}`;
  holds(place, false);
  if (place.firstElementChild !== head) nameBuild([...document.querySelectorAll(".nomi-edit-place")].filter((p) => p.dataset.nomiBuild === place.dataset.nomiBuild), place.firstElementChild);
}

// --- lazy activation: enhance/highlight each block as it nears the viewport ---

const io = new IntersectionObserver(
  (entries) => {
    for (const en of entries) {
      if (!en.isIntersecting) continue;
      io.unobserve(en.target);
      const code = en.target.querySelector("code");
      if (
        code &&
        (code.classList.contains("language-nomi-run") || code.classList.contains("language-nomi-test"))
      ) enhance(en.target); // runnable
      else highlightStatic(en.target); // language-nomi: static snippet/signature
    }
  },
  { rootMargin: "200px" },
);
document
  .querySelectorAll("pre > code.language-nomi, pre > code.language-nomi-run, pre > code.language-nomi-test")
  .forEach((code) => io.observe(code.closest(".nomi-interactive.is-static") ?? code.parentElement));

// --- a link to a heading stays on it ---
// A page opened at a heading (/book/round-and-round/#a-clock), or a link to
// one followed within the page, has the browser put that heading at the
// top. Blocks above it then become widgets, some taller than the code they
// replace, and in a browser that does not hold its place as the page above
// grows the heading moves down and out of sight. So while the reader has
// touched nothing, each change of the page's height puts the heading back
// where the browser put it. The first key, wheel, touch or press ends that.
// A page the browser came back to, or loaded again, is left where the
// browser restored it.
function holdHeading() {
  let held = null;
  const hold = () => {
    let id = location.hash.slice(1);
    try {
      id = decodeURIComponent(id);
    } catch {}
    held = id ? document.getElementById(id) : null;
  };
  const settle = () => {
    if (!held?.isConnected) return;
    const pad = parseFloat(getComputedStyle(document.documentElement).scrollPaddingTop) || 0;
    const off = held.getBoundingClientRect().top - pad;
    if (Math.abs(off) >= 1) scrollBy({ top: off, behavior: "instant" });
  };
  if (typeof ResizeObserver !== "function") return;
  new ResizeObserver(settle).observe(document.body);
  for (const kind of ["keydown", "wheel", "touchstart", "pointerdown"]) {
    addEventListener(kind, () => (held = null), { capture: true, passive: true });
  }
  addEventListener("hashchange", hold);
  if (performance.getEntriesByType("navigation")[0]?.type === "navigate") hold();
}
holdHeading();

// --- the Examples intro's filter (generated by cmd/nomi-docgen/examples.go) ---
// The page ships the selects hidden and the whole table, so without this
// script a reader sees every example. Each row carries data-subject and
// data-chapters; a select picks one value per kind, and a row shows when it
// matches both. The choice lives in the URL (?subject=, ?chapter=), so an
// example page's subject link opens the table filtered to it.
function filterExamples(controls, table) {
  const rows = [...table.querySelectorAll("tbody tr")];
  const selects = [...controls.querySelectorAll("select[data-filter]")];
  const count = controls.querySelector("[data-examples-count]");
  const known = (kind, value) =>
    selects.some((s) => s.dataset.filter === kind && [...s.options].some((o) => o.value === value));
  const params = new URLSearchParams(location.search);
  const chosen = {};
  for (const kind of ["subject", "chapter"]) {
    const value = params.get(kind) || "";
    chosen[kind] = known(kind, value) ? value : "";
  }
  const apply = () => {
    for (const s of selects) s.value = chosen[s.dataset.filter];
    let shown = 0;
    for (const row of rows) {
      const match =
        (!chosen.subject || row.dataset.subject === chosen.subject) &&
        (!chosen.chapter || row.dataset.chapters.split(" ").includes(chosen.chapter));
      row.hidden = !match;
      if (match) shown++;
    }
    count.textContent = shown === rows.length ? `Showing all ${rows.length} examples.` : `Showing ${shown} of ${rows.length} examples.`;
  };
  controls.addEventListener("change", (e) => {
    const s = e.target.closest("select[data-filter]");
    if (!s) return;
    chosen[s.dataset.filter] = s.value;
    const url = new URL(location.href);
    for (const kind of ["subject", "chapter"]) {
      if (chosen[kind]) url.searchParams.set(kind, chosen[kind]);
      else url.searchParams.delete(kind);
    }
    history.replaceState(history.state, "", url);
    apply();
  });
  apply();
  controls.hidden = false;
}
{
  const controls = document.querySelector("[data-examples-filter]");
  const table = document.querySelector("table[data-examples]");
  if (controls && table) filterExamples(controls, table);
}

// smallDevice reports a phone or tablet, where a page gets far less memory
// than on a desktop (iOS reliably gives a WebAssembly page about 300 MB).
// The worker cannot ask this itself: an iPad calls itself a Mac, and only
// the page sees its touch points. The worker lowers the compiler's heap
// limit for one (run-worker.js, "?small").
function smallDevice() {
  const ua = navigator.userAgent;
  if (/iPhone|iPad|iPod|Android/.test(ua)) return true;
  if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) return true;
  return typeof navigator.deviceMemory === "number" && navigator.deviceMemory <= 4;
}
