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
//                                            // { id, source, canvas, files?, goal?, later? },
//                                            // a program on canvas, an OffscreenCanvas (none for a
//                                            // program that only hands over a sound), until it
//                                            // ends or stops, all on one clock; with goal (and later) its frames are compared with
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
//                                            // multi-file run)
//        { id, kind: "run", output, error, stage, written } // so a hanging run still highlights;
//                                            // written: the files the tools wrote, by path;
//                                            // stage: where it failed ("compile", "run",
//                                            // "tests"), or ""; after a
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
//        { id, kind: "compared", compared }  // a drawing run with a goal: how its frames
//                                            // compare, { frame, matches, difference, tick };
//                                            // beside a goal that moves, a match and then
//                                            // perhaps a difference
//        { id, op: "format", output, error }  // formatter reply
//        { id, op: "hover", markdown }        // hover reply
//        { id, op: "complete", items, cut }   // completion reply: the items nomiCompleteIn
//                                            // answers, cut when it capped the list
//        { id, op: "sem", semtokens, frame }  // semantic tokens and frame lines reply
//   out: { type: "ready" }                   // Nomi loaded, queued work flushed
//        { type: "exited" }                  // the module stopped; replace this worker
//
// One module answers every message: crates/nomi-web, the compiler and the
// engine, staged as nomi-web.wasm.gz and spoken to through engine/page.mjs.
// It loads the first time a message needs it (hold), so a page whose blocks
// show their recorded frames and the tokens the build staged
// (tour-client.mjs's requestSem) never loads it. A recorded frame is drawn
// without it: the page draws one from the list the build recorded for it
// (tour-client.mjs's replayStill), and asks here only for one with no list
// (the dev server builds none).
//
// A module worker, loaded from this file's own directory, so its imports and
// the fetch below resolve against /nomi/.
import { functionsOf, still as drawStill } from "./engine/page.mjs";
import { Nomi } from "./engine/module.mjs";

// The module's functions once it is loaded. dead: it stopped, or could not
// load.
let nomi = null;
let dead = false;
let warmed = false;
const queue = [];

// The wasm is staged gzipped, a third of its size, and decompressed here, not
// by the host. The gzip magic is checked first so that a host which does add
// `Content-Encoding: gzip` (the browser then hands over the already
// decompressed module) still works.
async function fetchStaged(name) {
  const r = await fetch(new URL(name, import.meta.url));
  if (!r.ok) throw new Error(`fetch ${name}: HTTP ${r.status}`);
  const buf = await r.arrayBuffer();
  const head = new Uint8Array(buf, 0, Math.min(2, buf.byteLength));
  if (head[0] !== 0x1f || head[1] !== 0x8b) return buf;
  const stream = new Blob([buf]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Response(stream).arrayBuffer();
}

// load loads the module. One that cannot load is dead, and the page, told so,
// fails what it waits on and replaces this worker.
async function load() {
  try {
    const module = await Nomi.load(await fetchStaged("nomi-web.wasm.gz"));
    module.stopped = stopped;
    nomi = functionsOf(module);
    postMessage({ type: "ready" });
  } catch (err) {
    dead = true;
    postMessage({ type: "error", error: String(err) });
  }
}

// A visitor's program can stop the module: memory past its 1 GiB maximum, a
// stack deeper than the engine's, or a defect of the engine's own. A stopped
// module is as the failure left it. The request that stopped it is answered
// with what the module last said (callNomi), and then the worker posts
// `exited`, and the page replaces it and sends again what else was waiting.
// The memory of the stopped module goes with the worker, where a new instance
// here would need its own while the browser still holds that one's.
function stopped() {
  dead = true;
  setTimeout(() => postMessage({ type: "exited" }));
}

// A message that needs the module while it loads holds every message after it
// in queue, so the page's calls reach a run in the order it sent them.
let holding = false;

onmessage = (e) => {
  if (holding) queue.push(e.data);
  else handle(e.data);
};

// hold puts msg back at the head of the queue until loading settles, and then
// handles the queue.
function hold(msg, loading) {
  holding = true;
  queue.unshift(msg);
  loading.finally(() => {
    holding = false;
    while (queue.length && !holding) handle(queue.shift());
  });
}

// callNomi calls the module, and returns { value }, or { failure } when the
// call stopped it.
function callNomi(fn) {
  try {
    return { value: fn() };
  } catch (err) {
    return { failure: "the program stopped the Nomi runtime:\n" + (err?.message || String(err)) };
  }
}

// A block that draws runs on after its draw returns: its mains wait for each
// tick (engine/display.mjs). drawing holds its pictures' runs by id, { id,
// key, events }, until each reports its end: key is the module's for the
// picture (nomiBuildPicture), and events are the functions the page's
// "display" messages for that id call. One block's pictures run at a time;
// a draw stops the ones before.
let drawing = new Map();

// The canvases showing a still frame, by the page's key for each picture.
const stills = new Map();

function handle(msg) {
  // A message queued behind the one that stopped the module gets no answer
  // here; the page sends it again to the replacement worker.
  if (dead) return;
  if (msg.op === "still") {
    // A block that draws shows its recorded first frame until the reader
    // runs it, drawn here as the program draws it when the build recorded
    // no still list for it. The worker keeps the canvas, by the page's key
    // for its picture, so that it is not collected while the page shows
    // it, and draws the frame again when the browser gives the canvas back
    // a drawing context it had taken away (a GPU reset, a tab long in the
    // background), after which the canvas is blank.
    const still = { canvas: msg.canvas, frame: msg.frame };
    const draw = () => {
      const failed = drawStill(still.canvas.getContext("2d"), still.frame);
      if (failed) console.warn("nomi: a recorded frame does not draw: " + failed);
    };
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
  if (msg.op === "display") {
    const call = drawing.get(msg.id)?.events?.[msg.call];
    if (typeof call === "function") callNomi(() => call(...msg.args));
    return;
  }
  if (!nomi) {
    hold(msg, load());
    return;
  }

  if (msg.op === "format" || msg.op === "formatTestBody") {
    const r = callNomi(() =>
      msg.op === "format" ? nomi.nomiFormat(msg.source) : nomi.nomiFormatTestBody(msg.source),
    );
    const res = r.failure ? { output: "", error: r.failure } : r.value;
    postMessage({ id: msg.id, op: "format", output: res.output, error: res.error });
    return;
  }

  if (msg.op === "hover") {
    const r = callNomi(() =>
      msg.file
        ? nomi.nomiHoverIn(msg.source, msg.file, msg.line, msg.col)
        : nomi.nomiHover(msg.source, msg.line, msg.col),
    );
    postMessage({ id: msg.id, op: "hover", markdown: (!r.failure && r.value) || "" });
    return;
  }

  if (msg.op === "complete") {
    const r = callNomi(() => nomi.nomiCompleteIn(msg.source, msg.file, msg.line, msg.col));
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

  // The first run needs std ready (nomiWarm), which happens before the run's
  // start, inside the page's load allowance, not the run's budget.
  const runs = msg.op === "draw" ? msg.pictures : [msg];
  if (!warmed) {
    const w = callNomi(() => nomi.nomiWarm());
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
    const r = callNomi(() => nomi.nomiTool(source, t.module, t.name));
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
    : callNomi(() =>
        msg.op === "stdlibTest"
          ? nomi.nomiRunStdlibTest(msg.module, msg.source, msg.context || "")
          : nomi.nomiRun(source, msg.mode || "", msg.goal || "", msg.later || ""),
      );
  // A program that stops the module stopped while it ran; analysis that does is no stage of it.
  const res = r.failure ? { output: "", error: r.failure, stage: sem.failure ? "" : "run" } : r.value;
  const output = res.stage === "compile" ? "" : printed + res.output;
  const answer = { id: msg.id, kind: "run", output, error: res.error, stage: res.stage || "", written };
  if (msg.mode === "frame") answer.compared = comparedOf(res);
  postMessage(answer);
}

// semOf asks the module for source's tokens and frame lines (nomiSemTokens,
// or nomiSemTokensIn for msg's tabs), as a "sem" message carries them:
// semtokens, and frame, the lines a ```nomi-run frame block draws muted
// (null for a file that does not parse), each by its tab's file name for
// a multi-file source. failure is the call's, which leaves no tokens and
// no frame.
function semOf(msg, source) {
  const r = callNomi(() => (msg.files ? nomi.nomiSemTokensIn(source, ...msg.files) : nomi.nomiSemTokens(source)));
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
// from the answer of a "frame" run or a drawing run's compared call.
function comparedOf(c) {
  return { frame: c.frame || "", matches: !!c.matches, difference: c.difference || "", tick: c.tick || 0 };
}

// buildPicture is the module's answer for a picture's source
// (nomiBuildPicture), or a run's answer when the call stopped it.
function buildPicture(source) {
  const b = callNomi(() => nomi.nomiBuildPicture(source));
  return b.failure ? { output: "", error: b.failure, stage: "run" } : b.value;
}

// drawPictures starts a block's pictures (a "draw" message's), each a
// program on its canvas, together on one clock (engine/display.mjs's start),
// which returns while the programs wait for their next tick. A picture's
// tokens come first, as a run's do, then the module compiles it
// (nomiBuildPicture); one whose analysis stopped the module, or that does not
// compile or cannot run there, ends there with the answer the module gave. A
// run's end comes later, through done (endPicture), after which the "run"
// answer a plain run posts follows, its tests' report included. done can come
// before draw returns, for a goal that is no frame. Each frame drawn posts its
// tick, and the output the program wrote at that tick when it is not the
// output the run posted last, so a program that prints nothing, or the same at
// every tick, posts no text after its first frame. A change in what a run
// sounds posts its event (sounds), and a sound the program hands over alone
// posts it with its length (sound). A goal lesson's run (goal, and later for a
// goal that moves) also posts how what it shows compares with the goal: once,
// or beside a goal that moves a match and then perhaps a difference.
function drawPictures(pictures) {
  const starting = [];
  for (const p of pictures) {
    postMessage({ id: p.id, kind: "start" });
    const sem = semOf(p, p.source);
    postMessage({ id: p.id, kind: "sem", semtokens: sem.semtokens, frame: sem.frame });
    if (sem.failure) {
      postMessage({ id: p.id, kind: "run", output: "", error: sem.failure, stage: "", written: {} });
      continue;
    }
    const built = buildPicture(p.source);
    if (!built.image) {
      postRun(p.id, built);
      continue;
    }
    starting.push({ p, built });
  }
  if (!starting.length) return;
  // A run keeps what its end needs: the module's key for its program, and
  // whether that has tests.
  const runs = starting.map(({ p, built }) => ({
    id: p.id,
    key: built.key,
    tests: !!built.tests,
    events: null,
    ended: false,
    output: null,
  }));
  const r = callNomi(
    () =>
      nomi.nomiDrawRunner.draw(
        starting.map(({ p, built }, i) => ({
          image: built.image,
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
              // The tests run once the module's call has returned, not
              // inside it.
              queueMicrotask(() => endPicture(runs[i], res));
            },
          },
        })),
      ),
  );
  if (r.failure) {
    for (const run of runs) {
      if (run.ended) continue;
      postMessage({ id: run.id, kind: "run", output: "", error: r.failure, stage: "run", written: {} });
    }
    return;
  }
  // The draw stopped the pictures before; the page sends them
  // nothing more.
  drawing = new Map();
  runs.forEach((run, i) => {
    if (run.ended || !r.value[i]) return;
    run.events = r.value[i];
    drawing.set(run.id, run);
  });
}

// endPicture ends run, whose main ended as res says, { output, error }. A
// program with no tests ends with its main, and the run's answer is its
// output, and a main that failed as the stage "run". One with tests has them
// run on that output (nomiPictureEnd), unless the program stopped the module.
function endPicture(run, res) {
  if (dead || !run.tests) {
    postRun(run.id, res.error ? { output: res.output, error: res.error, stage: "run" } : { output: res.output, error: "" });
    return;
  }
  const r = callNomi(() => nomi.nomiPictureEnd(run.key, res.output, res.error));
  postRun(run.id, r.failure ? { output: "", error: r.failure, stage: "run" } : r.value);
}

// postRun posts res, a run's answer { output, error, stage }, for run id.
function postRun(id, res) {
  const output = res.stage === "compile" ? "" : res.output;
  postMessage({ id, kind: "run", output, error: res.error, stage: res.stage || "", written: {} });
}
