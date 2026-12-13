// A page draws its pictures' recorded frames itself. The build records,
// for each frame a page shows before a run, what the drawing runner's
// still does on a 2D context (prehighlight.mjs's drawingRunner), and the
// page replays that list on the picture's canvas (tour-client.mjs's
// replayStill): a block of several files as its static view arrives,
// before any block becomes an editor, and every picture as its editor
// builds it. The test builds pages as the build does (rehype-shiki.mjs,
// then prehighlight.mjs with the staged wasm) and loads them into headless
// Chrome with the real run worker. On the first the syntax parser never
// loads, so no block becomes an editor: each static view's canvas shows
// its frame, a list too large for the page comes from its staged file,
// nothing fetches either wasm, and each canvas's pixels are the ones the
// runner's own still draws for the same frame at the same size, the
// runner loaded into the page afterwards for the comparison. On the
// second a picture's editor shows its frame with no wasm fetched, and Play
// fetches the drawing runner, not the compiler, and its first frame lands
// on the replayed pixels. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const black = "Some(Paint{red: 0, green: 0, blue: 0})";
const edge = (t) => `Some(Outline{color: Paint{red: 0, green: 0, blue: 0}, thickness: ${t}})`;
const circle = `Circle{radius: 10.0, fill: ${black}, outline: None}`;
const stage = "Stage{width: 400, height: 300}";
// A frame with every kind of step, so the list holds every call and
// property the runner's still makes.
const rich = [
  stage,
  `Rectangle{width: 160.0, height: 100.0, fill: Some(Paint{red: 200, green: 230, blue: 255}), outline: ${edge("2.0")}}`,
  "Save",
  "Move{x: -100.0, y: 50.0}",
  "Turn{degrees: 30.0}",
  "Scale{wide: 2.0, tall: 1.5}",
  "Opacity{amount: 0.5}",
  `Oval{width: 30.0, height: 20.0, fill: Some(Paint{red: 255, green: 165, blue: 0}), outline: None}`,
  "Restore",
  `Polygon{points: [(100.0, 0.0), (150.0, 50.0), (120.0, 90.0)], fill: Some(Paint{red: 95, green: 140, blue: 205}), outline: None}`,
  `Curve{points: [(-150.0, -50.0), (-100.0, -120.0), (-50.0, -60.0), (-90.0, -20.0)], fill: Some(Paint{red: 40, green: 160, blue: 80}), outline: ${edge("1.5")}}`,
  "Line{x: 150.0, y: -100.0, color: Paint{red: 255, green: 0, blue: 0}, thickness: 3.0}",
  "Move{x: 0.0, y: -110.0}",
  `Text{words: "Hello", size: 24.0, face: Sans, weight: Regular, italic?: False, anchor: Center, fill: ${black}, outline: ${edge("0.5")}}`,
  "Move{x: 0.0, y: 200.0}",
  `Text{words: "Wave\\n1", size: 30.0, face: Serif, weight: Bold, italic?: True, anchor: Left, fill: ${black}, outline: None}`,
].join("\n");
// A frame whose list is too large for the page, on a stage of another
// shape.
const many = [
  "Stage{width: 300, height: 300}",
  ...Array.from({ length: 1200 }, (_, i) => `Save\nMove{x: ${(i % 40) * 7 - 140}.0, y: ${Math.floor(i / 40) * 9 - 135}.0}\nCircle{radius: 3.0, fill: Some(Paint{red: ${i % 256}, green: 80, blue: 160}), outline: None}\nRestore`),
].join("\n");
const goal = `${stage}\nSave\nMove{x: 50.0, y: 0.0}\n${circle}\nRestore`;

// A still picture that prints, whose record says something else, so the
// panel shows when a run has ended.
const still = `import\n    std::canvas\n    std::io\n    std::picture\nend\n\nfn main()\n    io.print("drawn")\n    picture.circle(10) |> canvas.show()\nend`;
// A block of several files: the program and a data file beside it.
const withNotes = (code) => `// FILE: main.nomi\n${code}\n\n// FILE: notes.txt\nhello`;

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 1200; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what);
};
// pixels answers c's pixels, drawn onto a canvas of its size for one whose
// control went to a worker.
const pixels = (c, width = c.width, height = c.height) => {
  const t = document.createElement("canvas");
  [t.width, t.height] = [width, height];
  const ctx = t.getContext("2d");
  ctx.drawImage(c, 0, 0);
  return ctx.getImageData(0, 0, width, height).data;
};
// drawn answers whether c shows its stage, white, and a shape on it.
const drawn = (c) => {
  const d = pixels(c);
  let white = false;
  let ink = false;
  for (let i = 0; i < d.length; i += 4) {
    if (d[i + 3] !== 255) continue;
    if (d[i] === 255 && d[i + 1] === 255 && d[i + 2] === 255) white = true;
    else ink = true;
  }
  return white && ink;
};
// differing answers how many bytes of two pixel arrays differ.
const differing = (a, b) => {
  if (a.length !== b.length) return -1;
  let n = 0;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) n++;
  return n;
};
// runnerStill answers the pixels the drawing runner's own still draws for
// frame on an OffscreenCanvas width by height, as the worker gave it one,
// the runner loaded into this page.
const runnerStill = async (frame, width, height) => {
  if (!window.nomiDrawRunner) {
    await new Promise((resolve, reject) => {
      const s = document.createElement("script");
      s.src = "/nomi/wasm_exec.js";
      s.onload = resolve;
      s.onerror = reject;
      document.head.append(s);
    });
    const go = new Go();
    const gz = await (await fetch("/nomi/nomi-draw.wasm.gz")).blob();
    const bytes = await new Response(gz.stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
    const { instance } = await WebAssembly.instantiate(bytes, go.importObject);
    go.run(instance);
  }
  const c = new OffscreenCanvas(width, height);
  const failed = nomiDrawRunner.still(c.getContext("2d"), frame);
  if (failed) throw new Error(failed);
  return c.getContext("2d").getImageData(0, 0, width, height).data;
};
`;

// page builds blocks as the build does and serves them with what
// prehighlight.mjs staged, and files besides, and answers the server, the
// browser and the paths staged.
async function page(processHtml, chrome, blocks, files = {}) {
  const staged = {};
  const html = processHtml(await built(blocks), (path, contents) => {
    staged[`/nomi/${path}`] = contents;
  });
  const doc = `<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="/tour.css"><script type="module" src="/nomi/tour-client.mjs"></script></head><body>${html}</body></html>`;
  const server = await serve(doc, { ...staged, ...files });
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  const browser = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile).catch((err) => {
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    throw err;
  });
  return {
    browser,
    html,
    staged: Object.keys(staged),
    asked: (path) => server.requests.includes(path),
    requests: () => server.requests.join(" "),
    async close() {
      await browser.close();
      server.close();
      rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    },
  };
}

const WASMS = ["/nomi/nomi.wasm.gz", "/nomi/nomi-draw.wasm.gz"];

test("a page draws its pictures' recorded frames without the drawing runner", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/nomi-draw.wasm.gz"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const { prehighlighter } = await import("../prehighlight.mjs");
  const processHtml = await prehighlighter();

  await t.test("the static views' pictures, before any block is an editor", async () => {
    const before = { ...processHtml.stills };
    // The parser fails to load, so no block becomes an editor.
    const p = await page(
      processHtml,
      chrome,
      [
        ...fence("nomi-run", "", withNotes(still), `recorded\nfirst frame:\n${rich}`),
        ...fence("nomi-run", "lesson", withNotes(still), `first frame:\n${stage}\n${circle}`),
        ...fence("nomi-solution", "", withNotes(still), `first frame:\n${goal}`),
        ...fence("nomi-run", "", withNotes(still), `recorded\nfirst frame:\n${many}`),
      ],
      { "/nomi/web-tree-sitter.js": "a module this page cannot load" },
    );
    try {
      assert.equal(processHtml.stills.inline - before.inline, 3, "the rich frame, the lesson's and its goal's lists are in the page");
      assert.equal(processHtml.stills.staged - before.staged, 1, "the large frame's list is staged");
      assert.equal(processHtml.stills.none, before.none, "every frame has a list");
      assert.equal(p.staged.filter((s) => s.startsWith("/nomi/still/")).length, 1);
      const shown = await p.browser.evaluate(`(async () => {${IN_PAGE}
        const canvases = () => [...document.querySelectorAll(".nomi-interactive.is-static canvas.nomi-stage-canvas")];
        await waitFor("the four pictures", () => canvases().length === 4 && canvases().every(drawn));
        await new Promise((r) => setTimeout(r, 1000));
        return {
          editors: document.querySelectorAll(".nomi-interactive:not(.is-static)").length,
          sizes: canvases().map((c) => [c.width, c.height]),
          box: canvases().map((c) => { const b = c.getBoundingClientRect(); return [b.width, b.height, devicePixelRatio]; }),
        };
      })()`);
      assert.equal(shown.editors, 0, "no block became an editor");
      for (const wasm of WASMS) assert.ok(!p.asked(wasm), `reading the page fetched no ${wasm}: ${p.requests()}`);
      assert.ok(!p.asked("/nomi/run-worker.js"), "no worker started: " + p.requests());
      assert.ok(p.staged.filter((s) => s.startsWith("/nomi/still/")).every(p.asked), "the staged list was fetched");
      for (const [w, h] of shown.sizes) assert.ok(w > 400 && h > 0, `a canvas is drawn at its box's size: ${shown.sizes} ${shown.box}`);

      // Each canvas, in the page's order: the rich frame, the goal, the
      // lesson's own, the large one.
      const frames = [rich, goal, `${stage}\n${circle}`, many];
      const compared = await p.browser.evaluate(`(async () => {${IN_PAGE}
        const frames = ${JSON.stringify(frames)};
        const canvases = [...document.querySelectorAll(".nomi-interactive.is-static canvas.nomi-stage-canvas")];
        const out = [];
        for (const [i, c] of canvases.entries()) {
          const runner = await runnerStill(frames[i], c.width, c.height);
          out.push({ differing: differing(pixels(c), runner), bytes: runner.length });
        }
        return out;
      })()`);
      for (const [i, c] of compared.entries()) assert.equal(c.differing, 0, `picture ${i}'s replay draws the runner's pixels (${c.bytes} bytes compared)`);
    } finally {
      await p.close();
    }
  });

  await t.test("a picture's editor, and Play", async () => {
    const record = `recorded\nfirst frame:\n${stage}\n${circle}`;
    const p = await page(processHtml, chrome, [...fence("nomi-run", "", still, record), ...fence("nomi-run", "", withNotes(still), record)]);
    try {
      const shown = await p.browser.evaluate(`(async () => {${IN_PAGE}
        const widgets = () => [...document.querySelectorAll(".nomi-interactive:not(.is-static)")];
        const canvasOf = (w) => w.querySelector("canvas.nomi-stage-canvas");
        await waitFor("the editors", () => widgets().length === 2 && widgets().every((w) => canvasOf(w) && drawn(canvasOf(w))));
        await new Promise((r) => setTimeout(r, 1000));
        window.still = widgets().map((w) => ({ c: canvasOf(w), pixels: pixels(canvasOf(w)), size: [canvasOf(w).width, canvasOf(w).height] }));
        return window.still.map((s) => s.size);
      })()`);
      for (const wasm of WASMS) assert.ok(!p.asked(wasm), `the editors fetched no ${wasm}: ${p.requests()}`);
      assert.ok(!p.asked("/nomi/run-worker.js"), "no worker started: " + p.requests());

      const played = await p.browser.evaluate(`(async () => {${IN_PAGE}
        const w = [...document.querySelectorAll(".nomi-interactive:not(.is-static)")][0];
        const button = w.querySelector(".nomi-run-button");
        w.querySelector(".nomi-out").textContent = "";
        button.click();
        await waitFor("the run's end", () => w.querySelector(".nomi-out").textContent.includes("drawn") && button.textContent === "Run");
        const c = w.querySelector("canvas.nomi-stage-canvas:not(.is-kept)");
        const [width, height] = window.still[0].size;
        return {
          replaced: c !== window.still[0].c,
          kept: w.querySelectorAll("canvas.is-kept").length,
          differing: differing(pixels(c, width, height), window.still[0].pixels),
        };
      })()`);
      assert.ok(p.asked("/nomi/nomi-draw.wasm.gz"), "Play fetched the drawing runner: " + p.requests());
      assert.ok(!p.asked("/nomi/nomi.wasm.gz"), "Play fetched no compiler: " + p.requests());
      assert.equal(played.replaced, true, "the run drew on a canvas of its own");
      assert.equal(played.kept, 0, "the still's canvas went once the run drew");
      assert.equal(played.differing, 0, `the run's first frame is the still's pixels (${shown[0]})`);
    } finally {
      await p.close();
    }
  });
});
