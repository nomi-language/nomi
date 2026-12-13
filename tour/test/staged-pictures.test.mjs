// Playing a program the reader has not changed never loads the compiler.
// The build stages the image of each program a page can draw as written
// (prehighlight.mjs, a nomi/image/<hash>.gz its <pre> names), and the run
// worker hands it to the drawing runner while the source is the one hashed
// (run-worker.js's stagePictures). The test builds pages as the build does
// (rehype-shiki.mjs, then prehighlight.mjs with the staged wasm) and loads
// them into headless Chrome with the real run worker. On the first, a still
// picture with no tests and a goal lesson whose goal moves play from their
// images with no request for nomi.wasm.gz, the lesson's solution beside the
// reader's program; an edit and Run then loads the compiler, and the run's
// output is the staged run's. On the second, a still picture with tests
// plays from its image, and once its main has returned the compiler loads
// and runs its tests: the panel shows what a run of the edited program
// shows. It needs the staged assets in public/nomi/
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

const circle = "Circle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}";
const stage = "Stage{width: 400, height: 300}";
// A still picture that prints, whose record says something else, so the
// panel shows when a run has ended.
const still = `import\n    std::canvas\n    std::io\n    std::picture\nend\n\nfn main()\n    io.print("drawn")\n    picture.circle(10) |> canvas.show()\nend`;
// The same with a test.
const tested = `import\n    std::canvas\n    std::io\n    std::picture\nend\n\nfn radius() -> Float\n    10.0\nend\n\nfn main()\n    io.print("drawn")\n    picture.circle(radius()) |> canvas.show()\nend\n\ntest "radius"\n    assert radius() == 10.0\nend`;
const stillRecord = `recorded\nfirst frame:\n${stage}\n${circle}`;
// A goal lesson's circle that moves speed units a tick from x -100, and
// its frame at x.
const slide = (speed) =>
  `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * ${speed} - 100, 0))\nend`;
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\n${circle}\nRestore`;

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 1200; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what);
};
const widgets = () => [...document.querySelectorAll(".nomi-interactive:not(.is-static):not(.nomi-solution-files)")];
const stageOf = (w) => [...w.querySelectorAll(".nomi-stage")].at(-1);
const runButton = (w) => stageOf(w).querySelector(".nomi-run-button");
const out = (w) => w.querySelector(".nomi-out").textContent;
const edit = (w) => {
  const ta = w.querySelector("textarea");
  ta.value += "\\n";
  ta.dispatchEvent(new Event("input"));
};
// run presses a still picture's Run and answers the panel's output once
// the run has ended.
const run = async (w) => {
  w.querySelector(".nomi-out").textContent = "";
  runButton(w).click();
  await waitFor("the run's end", () => out(w).includes("drawn") && runButton(w).textContent === "Run");
  return out(w);
};
`;

// page builds blocks as the build does and serves them with what
// prehighlight.mjs staged, and answers the server, the browser and the
// paths staged.
async function page(processHtml, chrome, blocks) {
  const staged = {};
  const html = processHtml(await built(blocks), (path, contents) => {
    staged[`/nomi/${path}`] = contents;
  });
  const doc = `<!doctype html><html><head><meta charset="utf-8"><script type="module" src="/nomi/tour-client.mjs"></script></head><body>${html}</body></html>`;
  const server = await serve(doc, staged);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  const browser = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile).catch((err) => {
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    throw err;
  });
  return {
    browser,
    server,
    images: Object.keys(staged).filter((p) => p.startsWith("/nomi/image/")),
    asked: (path) => server.requests.includes(path),
    async close() {
      await browser.close();
      server.close();
      rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    },
  };
}

test("a picture plays from its staged image without the compiler, and its tests run after it", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/nomi.wasm.gz"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const { prehighlighter } = await import("../prehighlight.mjs");
  const processHtml = await prehighlighter();

  await t.test("a still picture and a goal lesson whose goal moves", async () => {
    const p = await page(processHtml, chrome, [
      ...fence("nomi-run", "", still, stillRecord),
      ...fence("nomi-run", "lesson", slide(0), `first frame:\n${stage}\n${at(-100)}`),
      ...fence("nomi-solution", "", slide(2), `first frame:\n${stage}\n${at(-100)}\nlater frame:\n${stage}\n${at(-40)}`),
    ]);
    try {
      assert.equal(p.images.length, 3, "the still, the lesson's program and its solution each have an image staged");
      const staged = await p.browser.evaluate(`(async () => {${IN_PAGE}
        await waitFor("the pictures", () => widgets().length === 2 && runButton(widgets()[0]));
        const output = await run(widgets()[0]);
        const hold = widgets()[1].querySelector(".nomi-hold-button");
        hold.click();
        const tick = () => widgets()[1].querySelector(".nomi-stage-tick").textContent;
        await waitFor("the lesson's frames", () => hold.textContent === "Pause" && tick() !== "tick 0");
        await new Promise((r) => setTimeout(r, 500));
        return { output, hold: hold.textContent };
      })()`);
      assert.equal(staged.output, "drawn\n", "the still ran and printed");
      assert.equal(staged.hold, "Pause", "the lesson plays");
      for (const path of p.images) assert.ok(p.asked(path), `the worker fetched ${path}`);
      assert.ok(!p.asked("/nomi/nomi.wasm.gz"), "playing loaded no compiler: " + p.server.requests.join(" "));

      const edited = await p.browser.evaluate(`(async () => {${IN_PAGE}
        edit(widgets()[0]);
        return run(widgets()[0]);
      })()`);
      assert.ok(p.asked("/nomi/nomi.wasm.gz"), "an edit and Run load the compiler");
      assert.equal(edited, staged.output, "the compiled run prints what the staged one did");
    } finally {
      await p.close();
    }
  });

  await t.test("a still picture with tests", async () => {
    const p = await page(processHtml, chrome, fence("nomi-run", "", tested, stillRecord));
    try {
      assert.equal(p.images.length, 1, "the picture has its image staged");
      const said = await p.browser.evaluate(`(async () => {${IN_PAGE}
        await waitFor("the picture", () => widgets().length === 1 && runButton(widgets()[0]));
        const w = widgets()[0];
        const staged = await run(w);
        await waitFor("the tests' report", () => out(w).includes("test result"));
        const report = out(w);
        edit(w);
        await run(w);
        await waitFor("the tests' report", () => out(w).includes("test result"));
        return { report, compiled: out(w) };
      })()`);
      const order = (path) => p.server.requests.indexOf(path);
      assert.ok(p.asked(p.images[0]), "the worker fetched the image");
      assert.ok(p.asked("/nomi/nomi.wasm.gz"), "the tests loaded the compiler");
      assert.ok(order(p.images[0]) < order("/nomi/nomi.wasm.gz"), "the compiler loaded after the run started: " + p.server.requests.join(" "));
      assert.match(said.report, /^drawn\n[\s\S]*test result: ok\. 1 passed, 0 failed/, "the panel shows the output and the tests' report");
      assert.equal(said.report, said.compiled, "the staged run's report is the compiled run's");
    } finally {
      await p.close();
    }
  });
});
