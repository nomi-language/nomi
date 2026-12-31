// Runs the site's staged module under Node, as run-worker.js runs it in a
// browser, for the tests of bundle.rs: `node driver.cjs <bundle> <probes>`, where
// the probes are a JSON list, each a source and what to ask of it. It writes the
// answers, a JSON list in the same order, to its standard output, and the name
// of each probe as it starts to its standard error.
const fs = require("fs");
const path = require("path");
const zlib = require("zlib");
const { pathToFileURL } = require("node:url");
const dir = process.argv[2];
(async () => {
  const { install } = await import(pathToFileURL(path.join(dir, "engine/page.mjs")));
  await install(zlib.gunzipSync(fs.readFileSync(path.join(dir, "nomi-web.wasm.gz"))));
  // The page's worker has std ready before its first run's budget starts
  // (nomiWarm); so does this harness, before it times a run.
  globalThis.nomiWarm();
  const probes = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
  const runner = globalThis.nomiDrawRunner;
  const answers = [];
  // A run's time is the lesser of its wall time and the process's CPU
  // time over it. On a loaded machine the wall time counts the time other
  // processes had the CPU, and the CPU time does not; while V8 still
  // compiles the module on its own threads, the CPU time counts that too,
  // and the wall time does not. The run itself is on one thread, so its
  // own time is no more than either.
  let lastRunMs = 0;
  const run = globalThis.nomiRun;
  globalThis.nomiRun = (source, mode, goal, later) => {
    const wall = performance.now();
    const cpu = process.cpuUsage();
    const r = run(source, mode, goal, later);
    const used = process.cpuUsage(cpu);
    lastRunMs = Math.min(performance.now() - wall, (used.user + used.system) / 1000);
    return r;
  };
  for (const p of probes) {
    const began = performance.now();
    fs.writeSync(2, "driver: " + p.name);
    answers.push(await answer(p));
    fs.writeSync(2, " " + Math.round(performance.now() - began) + " ms\n");
  }
  // A 2D context that records the name of each method called on it, on a
  // canvas 400 by 300 pixels: Node has no canvas.
  function fakeContext(calls) {
    const canvas = { width: 400, height: 300 };
    return new Proxy({}, {
      get: (_, name) => (name === "canvas" ? canvas : () => calls.push(String(name))),
      set: () => true,
    });
  }
  // A block that draws, run as run-worker.js runs one (a "draw" message's
  // pictures: nomiBuildPicture, the runner's draw, then nomiPictureEnd for
  // a run that ends and has tests): the probe's program, and with p.draw.beside the
  // goal's program on a second picture on the same clock, as a goal
  // lesson whose goal moves runs them. It stops the pictures after the
  // probe's program draws p.draw.stopAfter frames and answers when every
  // picture's run reports its end. A run with a partner that compares and
  // differs is sought to the comparison's tick, both pictures, as the page
  // does, and stopped once both have drawn that tick, which held reports.
  function drawn(p) {
    return new Promise((resolve) => {
      const calls = [];
      let frames = 0;
      let mainReturned = false;
      let events = [];
      let compares = 0;
      let compared = {};
      let result = null;
      let seekTo = -1;
      const held = [];
      const ends = [];
      let safeguard = null;
      // A picture's functions are released with its end.
      const stop = () => events.forEach((e, i) => e && !ends[i] && e.stop());
      const ended = (i) => {
        ends[i] = true;
        if (result && pictures.every((_, j) => ends[j])) {
          clearTimeout(safeguard);
          resolve(result);
        }
      };
      const shown = (i, tick) => {
        if (seekTo < 0) return;
        held[i] = tick;
        if (pictures.every((_, j) => held[j] === seekTo)) stop();
      };
      // The image of each program; one that does not compile is
      // the probe's answer.
      const built = [p.source, p.draw.beside].filter(Boolean).map((src) => globalThis.nomiBuildPicture(src));
      const failed = built.find((b) => !b.image);
      if (failed) {
        resolve({ name: p.name, output: failed.output, error: failed.error, stage: failed.stage || "" });
        return;
      }
      const image = (b) => ({ image: b.image });
      const pictures = [{
        ...image(built[0]), context: fakeContext(calls), goal: p.draw.goal, later: p.draw.later || "",
        page: {
          presented(tick) {
            frames++;
            shown(0, tick);
            if (seekTo < 0 && frames >= p.draw.stopAfter) stop();
          },
          drawn() {
            mainReturned = true;
          },
          compared(c) {
            compares++;
            compared = { frame: c.frame, matches: c.matches, difference: c.difference, tick: c.tick };
            if (!c.matches && pictures.length > 1) {
              // The worker posts the comparison, and the page's seek comes
              // back in a later message.
              setTimeout(() => {
                seekTo = c.tick;
                events.forEach((e, i) => e && !ends[i] && e.seek(c.tick));
                // A safeguard, so a seek that never draws its tick fails
                // the probe instead of hanging it.
                safeguard = setTimeout(stop, 10000);
              }, 0);
            }
          },
          done(ran) {
            stop();
            ends[0] = true;
            // The tests run once the module's call has returned, as in
            // run-worker.js.
            setTimeout(() => {
              const r = built[0].tests ? globalThis.nomiPictureEnd(built[0].key, ran.output, ran.error) : ran;
              result = {
                name: p.name, output: r.output, error: r.error || "", stage: r.stage || "", frames, drawn: mainReturned, calls: calls.length,
              compares, frame: compared.frame || "", matches: !!compared.matches, difference: compared.difference || "",
                tick: compared.tick || 0, held: held.map((t) => (t === undefined ? -1 : t)),
              };
              ended(0);
            }, 0);
          },
        },
      }];
      if (p.draw.beside) {
        pictures.push({
          ...image(built[1]), context: fakeContext([]),
          page: {
            presented(tick) { shown(1, tick); }, drawn() {}, compared() {},
            done() { ended(1); },
          },
        });
      }
      events = runner.draw(pictures) || [];
      if (frames >= p.draw.stopAfter) stop();
    });
  }
  function answer(p) {
    try {
      if (p.draw) return drawn(p);
      if (p.still !== undefined) {
        // A recorded frame, drawn as the page draws a block's picture.
        const calls = [];
        const error = runner.still(fakeContext(calls), p.still);
        return { name: p.name, output: calls.join("\n"), error };
      }
      if (p.hover) {
        // A hover probe, as run-worker.js asks for one in a multi-file tab.
        const md = globalThis.nomiHoverIn(p.source, p.hover.file, p.hover.line, p.hover.col);
        return { name: p.name, output: md, error: "" };
      }
      if (p.complete) {
        // A completion probe, with the arguments run-worker.js passes for
        // an op "complete" message; ms is the call's wall time.
        const start = performance.now();
        const json = globalThis.nomiCompleteIn(p.source, p.complete.file, p.complete.line, p.complete.col);
        return { name: p.name, output: json, error: "", ms: performance.now() - start };
      }
      if (p.module) {
        // An editor of std's reference, as run-worker.js runs one.
        const r = globalThis.nomiRunStdlibTest(p.module, p.source, p.context || "");
        return { name: p.name, output: r.output, error: r.error, stage: r.stage || "" };
      }
      // A block's tools run first, each on the source the one before
      // left, as run-worker.js runs them; what they print comes first.
      let source = p.source;
      let printed = "";
      for (const t of p.tools || []) {
        const r = globalThis.nomiTool(source, t[0], t[1]);
        printed += r.output;
        if (r.error) return { name: p.name, output: r.stage === "compile" ? "" : printed, error: r.error, stage: r.stage || "" };
        source = r.source;
      }
      // Only the run is timed: the page starts its run budget when the
      // worker answers the semantic tokens, after any tools have run. A run
      // over retryOverMs runs again and the faster time counts, so one
      // stall does not fail the block.
      const r = globalThis.nomiRun(source, p.mode || "", p.goal || "", p.later || "");
      let ms = lastRunMs;
      if (p.retryOverMs && ms > p.retryOverMs) {
        globalThis.nomiRun(source, p.mode || "", p.goal || "", p.later || "");
        ms = Math.min(ms, lastRunMs);
      }
      return {
        name: p.name, output: r.stage === "compile" ? "" : printed + r.output, error: r.error, stage: r.stage || "", ms,
        frame: r.frame || "", matches: !!r.matches, difference: r.difference || "",
      };
    } catch (err) {
      return { name: p.name, output: "", error: "host threw: " + String(err) };
    }
  }
  // A write to a pipe is asynchronous, so exiting at once drops what has
  // not drained; exit once the whole answer is written.
  process.stdout.write(JSON.stringify(answers), () => process.exit(0));
})().catch((err) => {
  process.stderr.write(String(err && err.stack ? err.stack : err));
  process.exit(1);
});
