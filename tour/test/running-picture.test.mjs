// A program running on a block's picture pauses while the reader cannot
// see the picture: the page sends the drawing run pause when the canvas
// leaves the window or the page is hidden, and resume when both are
// back. The button reads Stop throughout, Stop on a paused program ends
// it, and the frame budget, which stops a program that presents no frame
// for 2 seconds, waits through a pause and starts again whole after it.
// The test loads tour-client.mjs into headless Chrome over the DevTools
// protocol, on a page holding one block that draws and room below it to
// scroll the block out of the window, with a run worker faked to record
// each message: a drawing run presents one frame and then nothing, and
// ends when the page stops it. A hidden page is faked by
// document.visibilityState and its event. It needs the staged assets in
// public/nomi/ (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names
// its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const program = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(tick - 100, 0))\nend`;
const frame = `first frame:\nStage{width: 400, height: 300}\nSave\nMove{x: -100, y: 0}\nCircle{radius: 10, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.terminated = 0;
window.Worker = class {
  postMessage(m) {
    window.posted.push({ ...m, canvas: undefined });
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (m.op === "still" || m.op === "forget") return;
      else if (m.op === "display") {
        if (m.call === "stop" && this.drawing) {
          const id = this.drawing;
          this.drawing = null;
          send({ id, kind: "drawn" });
          send({ id, kind: "run", output: "", error: "", stage: "" });
        }
      } else if (m.op === "draw") {
        this.drawing = m.id;
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", semtokens: [] });
        send({ id: m.id, kind: "frame" });
      } else {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", semtokens: [] });
        send({ id: m.id, kind: "run", output: "", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {
    window.terminated++;
  }
};
// hide fakes the page going out of sight (hidden) and coming back.
window.hide = (hidden) => {
  Object.defineProperty(document, "visibilityState", { value: hidden ? "hidden" : "visible", configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built(fence("nomi-run", "", program, frame))}
<div style="height: 8000px"></div>
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const button = () => document.querySelector(".nomi-stage .nomi-run-button");
const calls = () => window.posted.filter((m) => m.op === "display").map((m) => m.call);
const draws = () => window.posted.filter((m) => m.op === "draw").length;
const output = () => document.querySelector(".nomi-out-panel").textContent;
// frames lets the browser lay out and its observers answer.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 100))));
const away = async () => { window.scrollTo(0, 6000); await frames(); };
const back = async () => { window.scrollTo(0, 0); await frames(); };
const start = async () => {
  const before = draws();
  button().click();
  await waitFor("the drawing run", () => draws() > before && button().textContent === "Stop");
  await frames();
};
`;

test("a program running on its picture pauses while the reader cannot see it", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/web-tree-sitter.js"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const server = await serve(PAGE);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let page = null;
  try {
    page = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const seen = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the picture", () => button() && window.posted.some((m) => m.op === "still"));
      await start();
      const said = {};
      const mark = (name) => (said[name] = { calls: calls().filter((c) => c === "pause" || c === "resume"), button: button().textContent });
      mark("running");
      await away();
      mark("out of the window");
      hide(true);
      await frames();
      mark("and hidden");
      await back();
      mark("in the window, hidden");
      hide(false);
      await frames();
      mark("in sight");
      hide(true);
      await frames();
      hide(false);
      await frames();
      mark("hidden and back");
      return said;
    })()`);
    assert.deepEqual(seen, {
      running: { calls: [], button: "Stop" },
      "out of the window": { calls: ["pause"], button: "Stop" },
      "and hidden": { calls: ["pause"], button: "Stop" },
      "in the window, hidden": { calls: ["pause"], button: "Stop" },
      "in sight": { calls: ["pause", "resume"], button: "Stop" },
      "hidden and back": { calls: ["pause", "resume", "pause", "resume"], button: "Stop" },
    }, "the page pauses the run when the canvas leaves the window or the page hides, resumes it when both are back, and the button reads Stop");

    // Stop on a paused program ends it, and the page tells the run
    // nothing after the stop.
    const stopped = await page.evaluate(`(async () => {${IN_PAGE}
      await away();
      const at = calls().length;
      button().click();
      await waitFor("the run's end", () => button().textContent === "Run");
      await back();
      return { calls: calls().slice(at), button: button().textContent };
    })()`);
    assert.deepEqual(stopped, { calls: ["stop"], button: "Run" }, "Stop ends a paused program, and its picture coming back resumes nothing");

    // The frame budget waits through a pause: the program presents no
    // frame for longer than it while paused, and the run goes on. After
    // the pause the budget starts again, and a program that still
    // presents nothing is stopped.
    const budget = await page.evaluate(`(async () => {${IN_PAGE}
      await start();
      await away();
      const paused = calls().at(-1);
      await new Promise((r) => setTimeout(r, 3000));
      const during = { button: button().textContent, terminated: window.terminated, stalled: output().includes("stopped responding") };
      await back();
      const resumed = calls().at(-1);
      await waitFor("the stall", () => output().includes("stopped responding"), 120);
      return { paused, during, resumed, after: { button: button().textContent, terminated: window.terminated } };
    })()`);
    assert.deepEqual(budget, {
      paused: "pause",
      during: { button: "Stop", terminated: 0, stalled: false },
      resumed: "resume",
      after: { button: "Run", terminated: 1 },
    }, "a pause holds the frame budget, and the budget runs again after it");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
