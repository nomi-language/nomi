// A program running on a block's picture has a time control: the tick of
// the frame the picture shows, a Pause button beside Stop, and a slider
// under the canvas that sets the program's time. It pauses while the
// reader cannot see the picture: the page sends the drawing run pause when
// the canvas leaves the window or the page is hidden, and resume when both
// are back, but never resumes a program the reader paused. The button
// reads Stop throughout, Stop on a paused program ends it, and the frame
// budget, which stops a program that presents no frame for 2 seconds,
// waits through a pause and starts again whole after it. The slider seeks:
// the page holds the program and sends seek with the tick. Stop and an
// edit put the control away with the run. A goal lesson whose goal moves
// runs the solution on the goal's picture beside the reader's program,
// with one Run and one control for both: pausing, seeking and stopping
// reach both, and a run that differs from the goal is held at the tick
// where it differs.
//
// The test loads tour-client.mjs into headless Chrome over the DevTools
// protocol, on a page holding one block that draws and room below it to
// scroll the block out of the window, and then a goal lesson whose goal
// moves, with a run worker faked to record each message: a drawing run
// draws the frame of tick 0 and then the ticks the test sends (frame),
// answers a seek with the frame of its tick, answers a goal lesson that
// its picture starts right and differs at tick 30, and ends when the page
// stops it. A hidden page is faked by document.visibilityState and its
// event. It needs the staged assets in public/nomi/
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

const program = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(tick - 100, 0))\nend`;
const frame = `first frame:\nStage{width: 400, height: 300}\nSave\nMove{x: -100, y: 0}\nCircle{radius: 10, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore`;
// A goal lesson's circle that moves speed units a tick from x -100, and
// the frame of the circle at x.
const slide = (speed) =>
  `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(tick * ${speed} - 100, 0))\nend`;
const at = (x) => `Save\nMove{x: ${x}, y: 0}\nCircle{radius: 10, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.terminated = 0;
window.Worker = class {
  constructor() {
    this.drawing = new Set();
    window.worker = this;
  }
  postMessage(m) {
    window.posted.push(m.op === "draw" ? { ...m, pictures: m.pictures.map((p) => ({ ...p, canvas: undefined })) } : { ...m, canvas: undefined });
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (m.op === "still" || m.op === "forget") return;
      else if (m.op === "display") {
        if (!this.drawing.has(m.id)) return;
        if (m.call === "stop") {
          this.drawing.delete(m.id);
          send({ id: m.id, kind: "drawn" });
          send({ id: m.id, kind: "run", output: "", error: "", stage: "" });
        } else if (m.call === "seek") send({ id: m.id, kind: "frame", tick: m.args[0] });
      } else if (m.op === "draw") {
        for (const p of m.pictures) {
          this.drawing.add(p.id);
          send({ id: p.id, kind: "start" });
          send({ id: p.id, kind: "sem", semtokens: [] });
          send({ id: p.id, kind: "frame", tick: 0 });
          if (p.goal !== undefined && p.later !== undefined) {
            send({ id: p.id, kind: "compared", compared: { frame: p.goal, matches: false, difference: "It starts right, but a moment later a shape is in a different place.", tick: 30 } });
          }
        }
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
// frame has every drawing run draw the frame of tick.
window.frame = (tick) => {
  for (const id of window.worker.drawing) window.worker.onmessage({ data: { id, kind: "frame", tick } });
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
${await built([
  ...fence("nomi-run", "lesson", slide(0), `first frame:\nStage{width: 400, height: 300}\n${at(-100)}`),
  ...fence("nomi-solution", "", slide(2), `first frame:\nStage{width: 400, height: 300}\n${at(-100)}\nlater frame:\nStage{width: 400, height: 300}\n${at(-40)}`),
])}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const block = (i) => document.querySelectorAll(".nomi-interactive:not(.nomi-solution-files)")[i];
const stageOf = (i) => [...(block(i)?.querySelectorAll(".nomi-stage") ?? [])].at(-1);
const button = (i = 0) => stageOf(i)?.querySelector(".nomi-run-button");
const readout = (i = 0) => stageOf(i).querySelector(".nomi-stage-tick");
const hold = (i = 0) => stageOf(i).querySelector(".nomi-hold-button");
const slider = (i = 0) => stageOf(i).querySelector(".nomi-stage-time");
const displays = () => window.posted.filter((m) => m.op === "display");
const calls = () => displays().map((m) => m.call);
const draws = () => window.posted.filter((m) => m.op === "draw");
const output = () => document.querySelector(".nomi-out-panel").textContent;
// control is what the picture's time control shows.
const control = (i = 0) => ({
  hidden: [readout(i).hidden, hold(i).hidden, slider(i).hidden],
  readout: readout(i).textContent,
  hold: hold(i).textContent,
  slider: [slider(i).value, slider(i).max],
});
// frames lets the browser lay out and its observers answer.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 100))));
const away = async () => { window.scrollTo(0, 6000); await frames(); };
const back = async () => { window.scrollTo(0, 0); await frames(); };
const start = async (i = 0) => {
  const before = draws().length;
  button(i).click();
  await waitFor("the drawing run", () => draws().length > before && button(i).textContent === "Stop");
  await frames();
};
const seek = async (i, tick) => {
  slider(i).value = String(tick);
  slider(i).dispatchEvent(new Event("input"));
  slider(i).dispatchEvent(new Event("change"));
  await frames();
};
`;

test("a program running on its picture has a time control, and pauses while the reader cannot see it", async (t) => {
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
      const still = control().hidden;
      await start();
      const said = { still };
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
      still: [true, true, true],
      running: { calls: [], button: "Stop" },
      "out of the window": { calls: ["pause"], button: "Stop" },
      "and hidden": { calls: ["pause"], button: "Stop" },
      "in the window, hidden": { calls: ["pause"], button: "Stop" },
      "in sight": { calls: ["pause", "resume"], button: "Stop" },
      "hidden and back": { calls: ["pause", "resume", "pause", "resume"], button: "Stop" },
    }, "a still picture has no time control; the page pauses the run when the canvas leaves the window or the page hides, resumes it when both are back, and the button reads Stop");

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

    // The readout follows the frames drawn, and the slider reaches past
    // the furthest. Pause holds the program, reads Play, and holds it
    // through the picture leaving the window and coming back; Play lets
    // it go on.
    const paused = await page.evaluate(`(async () => {${IN_PAGE}
      await start();
      const said = { started: control() };
      window.frame(137);
      await frames();
      said.drawn = control();
      const at = calls().length;
      hold().click();
      await frames();
      said.paused = { ...control(), calls: calls().slice(at) };
      await away();
      await back();
      said.awayAndBack = { ...control(), calls: calls().slice(at) };
      hold().click();
      await frames();
      said.played = { ...control(), calls: calls().slice(at) };
      return said;
    })()`);
    assert.deepEqual(paused, {
      started: { hidden: [false, false, false], readout: "tick 0", hold: "Pause", slider: ["0", "300"] },
      drawn: { hidden: [false, false, false], readout: "tick 137", hold: "Pause", slider: ["137", "437"] },
      paused: { hidden: [false, false, false], readout: "tick 137", hold: "Play", slider: ["137", "437"], calls: ["pause"] },
      awayAndBack: { hidden: [false, false, false], readout: "tick 137", hold: "Play", slider: ["137", "437"], calls: ["pause"] },
      played: { hidden: [false, false, false], readout: "tick 137", hold: "Pause", slider: ["137", "437"], calls: ["pause", "resume"] },
    }, "the readout shows the tick drawn, and a pause the reader made outlasts the picture leaving sight");

    // The slider holds the program and seeks; Stop puts the control away,
    // and so does an edit.
    const sought = await page.evaluate(`(async () => {${IN_PAGE}
      const at = displays().length;
      await seek(0, 50);
      const said = { sought: { ...control(), displays: displays().slice(at).map((m) => [m.call, ...m.args]) } };
      button().click();
      await waitFor("the run's end", () => button().textContent === "Run");
      said.stopped = control().hidden;
      await start();
      const edit = block(0).querySelector("textarea");
      edit.value += "\\n";
      edit.dispatchEvent(new Event("input"));
      said.edited = { hidden: control().hidden, last: calls().at(-1) };
      await waitFor("the run's end", () => button().textContent === "Run");
      return said;
    })()`);
    assert.deepEqual(sought, {
      sought: { hidden: [false, false, false], readout: "tick 50", hold: "Play", slider: ["50", "437"], displays: [["pause"], ["seek", 50]] },
      stopped: [true, true, true],
      edited: { hidden: [true, true, true], last: "stop" },
    }, "the slider holds the program and seeks to its tick; Stop and an edit put the control away");

    // A goal lesson whose goal moves: one Run, which runs the reader's
    // program and the solution together, one control for both, and a
    // run that differs is held at the tick where it differs.
    const pair = await page.evaluate(`(async () => {${IN_PAGE}
      window.scrollTo(0, document.body.scrollHeight);
      await waitFor("the lesson", () => button(1));
      const lesson = block(1);
      lesson.scrollIntoView();
      await frames();
      const stages = [...lesson.querySelectorAll(".nomi-goal-pair .nomi-stage")];
      const said = {
        runButtons: stages.map((s) => s.querySelector(".nomi-run-button")?.textContent ?? null),
        controls: lesson.querySelectorAll(".nomi-stage-time").length,
      };
      const at = displays().length;
      await start(1);
      const draw = draws().at(-1);
      const [yours, goal] = draw.pictures.map((p) => p.id);
      const name = (id) => (id === yours ? "yours" : id === goal ? "goal" : id);
      const since = (n) => displays().slice(n).map((m) => [name(m.id), m.call, ...m.args]);
      said.draw = draw.pictures.map((p) => ({ name: name(p.id), goal: p.goal !== undefined, later: p.later !== undefined, solution: p.source.includes("tick * 2 ") }));
      await waitFor("the hold at the tick that differs", () => readout(1).textContent === "tick 30");
      said.differs = { ...control(1), displays: since(at) };
      let n = displays().length;
      hold(1).click();
      await frames();
      said.played = since(n);
      n = displays().length;
      await seek(1, 12);
      said.sought = { readout: readout(1).textContent, displays: since(n) };
      n = displays().length;
      button(1).click();
      await waitFor("the runs' end", () => button(1).textContent === "Run");
      said.stopped = { displays: since(n), hidden: control(1).hidden };
      await start(1);
      const [yours2, goal2] = draws().at(-1).pictures.map((p) => p.id);
      n = displays().length;
      const edit = lesson.querySelector("textarea");
      edit.value += "\\n";
      edit.dispatchEvent(new Event("input"));
      await waitFor("the runs' end", () => button(1).textContent === "Run");
      said.edited = displays().slice(n).filter((m) => m.call === "stop").map((m) => (m.id === yours2 ? "yours" : m.id === goal2 ? "goal" : m.id));
      return said;
    })()`);
    assert.deepEqual(pair, {
      runButtons: [null, "Run"],
      controls: 1,
      draw: [
        { name: "yours", goal: true, later: true, solution: false },
        { name: "goal", goal: false, later: false, solution: true },
      ],
      differs: {
        hidden: [false, false, false],
        readout: "tick 30",
        hold: "Play",
        slider: ["30", "330"],
        displays: [["yours", "pause"], ["goal", "pause"], ["yours", "seek", 30], ["goal", "seek", 30]],
      },
      played: [["yours", "resume"], ["goal", "resume"]],
      sought: { readout: "tick 12", displays: [["yours", "pause"], ["goal", "pause"], ["yours", "seek", 12], ["goal", "seek", 12]] },
      stopped: { displays: [["yours", "stop"], ["goal", "stop"]], hidden: [true, true, true] },
      edited: ["yours", "goal"],
    }, "a moving goal's lesson runs both programs on one Run, holds both at the tick where they differ, and pauses, seeks and stops both");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
