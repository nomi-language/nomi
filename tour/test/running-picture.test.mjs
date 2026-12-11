// An animation's picture, one whose program still runs at the recording
// screen's last tick (its record holds a later frame), has a time control
// from the start: one button that reads Play, the slider at 0 and "tick
// 0". Play starts the program and reads Pause while it goes; Pause holds
// it and reads Play, and Play lets it go on. The readout shows the tick of
// the frame drawn, and the slider seeks: the page holds the program and
// sends seek with the tick, and before the program has started it starts
// it held there. There is no Stop: an edit ends the run, and the next Play
// starts from tick 0. The program pauses while the reader cannot see the
// picture: the page sends the drawing run pause when the canvas leaves the
// window or the page is hidden, and resume when both are back, but never
// resumes a program the reader paused. The frame budget, which stops a
// program that presents no frame for 2 seconds, waits through a pause and
// starts again whole after it. A goal lesson whose goal moves has one such
// control under both pictures, and its Play runs the solution on the
// goal's picture beside the reader's program: holding and seeking reach
// both, an edit ends both, a click on the goal's picture gives the keys to
// the reader's, and a run that differs from the goal plays on, as one
// that matched and then differs does, whose lesson bar says it matched at
// first and names the tick. A still picture, one whose program draws and
// returns, keeps a Run button, which reads Stop while it runs, and has no
// time control. An animation's Output panel shows what its program wrote
// at the tick on screen, and stays in place once the run has printed.
//
// The test loads tour-client.mjs into headless Chrome over the DevTools
// protocol, on a page holding an animation and room below it to scroll the
// block out of the window, then a goal lesson whose goal moves, then a
// still picture, with a run worker faked to record each message: a drawing
// run draws the frame of tick 0 and then the ticks the test sends (frame),
// answers a seek with the frame of its tick, answers a goal lesson that its
// picture starts right and differs at tick 30, or, once the test sets
// judgeLater, only what the test sends (compare), and ends when the page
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

const program = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) - 100, 0))\nend`;
// The frame of the circle at x.
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore`;
// The animation's record: its first frame and its frame at the later tick.
const frame = `first frame:\nStage{width: 400, height: 300}\n${at(-100)}\nlater frame:\nStage{width: 400, height: 300}\n${at(-70)}`;
// A goal lesson's circle that moves speed units a tick from x -100.
const slide = (speed) =>
  `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * ${speed} - 100, 0))\nend`;
// A picture shown once, a still, and its record.
const still = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(10) |> canvas.show()\nend`;
const stillFrame = `first frame:\nStage{width: 400, height: 300}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;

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
            this.judged = p.id;
            if (!window.judgeLater) send({ id: p.id, kind: "compared", compared: { frame: p.goal, matches: false, difference: "It starts right, but a moment later a shape is in a different place.", tick: 30 } });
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
// frame has every drawing run draw the frame of tick, with output, what
// the program wrote at that tick, when it is given.
window.frame = (tick, output) => {
  for (const id of window.worker.drawing) {
    const data = { id, kind: "frame", tick };
    if (output !== undefined) data.output = output;
    window.worker.onmessage({ data });
  }
};
// compare has the goal lesson's drawing run tell the page how it compares.
window.compare = (compared) => window.worker.onmessage({ data: { id: window.worker.judged, kind: "compared", compared } });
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
${await built(fence("nomi-run", "", still, stillFrame))}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const blocks = () => [...document.querySelectorAll(".nomi-interactive:not(.nomi-solution-files)")];
// block 0 is the animation, block 1 the goal lesson and block 2 the still.
const block = (i) => (i === 2 ? blocks().at(-1) : blocks()[i]);
const stageOf = (i) => [...(block(i)?.querySelectorAll(".nomi-stage") ?? [])].at(-1);
// A picture's Run button, a still's, or null.
const button = (i = 0) => stageOf(i)?.querySelector(".nomi-run-button") ?? null;
// The block's time control: an animation's, or a goal lesson's pair's.
const controlOf = (i) => block(i)?.querySelector(".nomi-stage-control") ?? null;
const readout = (i = 0) => controlOf(i).querySelector(".nomi-stage-tick");
const hold = (i = 0) => controlOf(i)?.querySelector(".nomi-hold-button");
const slider = (i = 0) => controlOf(i).querySelector(".nomi-stage-time");
const note = (i = 0) => block(i).querySelector(".nomi-out-panel > .nomi-out-head .nomi-out-note").textContent;
const displays = () => window.posted.filter((m) => m.op === "display");
const calls = () => displays().map((m) => m.call);
const draws = () => window.posted.filter((m) => m.op === "draw");
const output = () => document.querySelector(".nomi-out-panel").textContent;
// control is what the block's time control shows.
const control = (i = 0) => ({
  readout: readout(i).textContent,
  hold: hold(i).textContent,
  slider: [slider(i).value, slider(i).max],
});
// frames lets the browser lay out and its observers answer.
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 100))));
const away = async () => { window.scrollTo(0, 6000); await frames(); };
const back = async () => { window.scrollTo(0, 0); await frames(); };
// play presses Play on an animation that is not running, and waits for
// its run.
const play = async (i = 0) => {
  const before = draws().length;
  hold(i).click();
  await waitFor("the drawing run", () => draws().length > before && hold(i).textContent === "Pause");
  await frames();
};
// edit changes block i's code, which ends its run, and waits for the end.
const edit = async (i = 0) => {
  const ta = block(i).querySelector("textarea");
  ta.value += "\\n";
  ta.dispatchEvent(new Event("input"));
  await waitFor("the run's end", () => window.worker.drawing.size === 0);
  await frames();
};
const seek = async (i, tick) => {
  slider(i).value = String(tick);
  slider(i).dispatchEvent(new Event("input"));
  slider(i).dispatchEvent(new Event("change"));
  await frames();
};
`;

test("an animation's picture has one Play control and pauses while the reader cannot see it; a still keeps Run", async (t) => {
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
      await waitFor("the picture", () => hold() && window.posted.some((m) => m.op === "still"));
      const said = { before: { ...control(), run: button(), note: note(), draws: draws().length } };
      await play();
      const mark = (name) => (said[name] = { calls: calls().filter((c) => c === "pause" || c === "resume"), hold: hold().textContent });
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
      before: { readout: "tick 0", hold: "Play", slider: ["0", "1000"], run: null, note: "Recorded output. Press Play to run it.", draws: 0 },
      running: { calls: [], hold: "Pause" },
      "out of the window": { calls: ["pause"], hold: "Pause" },
      "and hidden": { calls: ["pause"], hold: "Pause" },
      "in the window, hidden": { calls: ["pause"], hold: "Pause" },
      "in sight": { calls: ["pause", "resume"], hold: "Pause" },
      "hidden and back": { calls: ["pause", "resume", "pause", "resume"], hold: "Pause" },
    }, "an animation has Play, the slider and tick 0 before any run and no Run button; the page pauses the run when the canvas leaves the window or the page hides, and resumes it when both are back");

    // An edit ends a paused program, and the page tells the run nothing
    // after it.
    const ended = await page.evaluate(`(async () => {${IN_PAGE}
      await away();
      const at = calls().length;
      await edit();
      await back();
      return { calls: calls().slice(at), hold: hold().textContent };
    })()`);
    assert.deepEqual(ended, { calls: ["stop"], hold: "Play" }, "an edit ends a paused program, and its picture coming back resumes nothing");

    // The frame budget waits through a pause: the program presents no
    // frame for longer than it while paused, and the run goes on. After
    // the pause the budget starts again, and a program that still
    // presents nothing is stopped.
    const budget = await page.evaluate(`(async () => {${IN_PAGE}
      await play();
      await away();
      const paused = calls().at(-1);
      await new Promise((r) => setTimeout(r, 3000));
      const during = { hold: hold().textContent, terminated: window.terminated, stalled: output().includes("stopped responding") };
      await back();
      const resumed = calls().at(-1);
      await waitFor("the stall", () => output().includes("stopped responding"), 120);
      return { paused, during, resumed, after: { hold: hold().textContent, terminated: window.terminated } };
    })()`);
    assert.deepEqual(budget, {
      paused: "pause",
      during: { hold: "Pause", terminated: 0, stalled: false },
      resumed: "resume",
      after: { hold: "Play", terminated: 1 },
    }, "a pause holds the frame budget, and the budget runs again after it");

    // The readout follows the frames drawn, and the slider reaches past
    // the furthest. Pause holds the program, reads Play, and holds it
    // through the picture leaving the window and coming back; Play lets
    // it go on.
    const paused = await page.evaluate(`(async () => {${IN_PAGE}
      await play();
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
      hold().focus();
      hold().click();
      await frames();
      said.played = { ...control(), calls: calls().slice(at) };
      said.keys = document.activeElement?.className ?? null;
      return said;
    })()`);
    assert.deepEqual(paused, {
      started: { readout: "tick 0", hold: "Pause", slider: ["0", "1000"] },
      drawn: { readout: "tick 137", hold: "Pause", slider: ["137", "1000"] },
      paused: { readout: "tick 137", hold: "Play", slider: ["137", "1000"], calls: ["pause"] },
      awayAndBack: { readout: "tick 137", hold: "Play", slider: ["137", "1000"], calls: ["pause"] },
      // The focus going to the button lets go of the keys (letGo), as a
      // reader's click on it does.
      played: { readout: "tick 137", hold: "Pause", slider: ["137", "1000"], calls: ["pause", "letGo", "resume"] },
      keys: "nomi-stage-canvas",
    }, "the readout shows the tick drawn, a pause the reader made outlasts the picture leaving sight, and Play gives the picture the keys again");

    // The slider holds the program and seeks. An edit ends the run and
    // leaves the control at the tick shown, and the next Play starts the
    // program again from tick 0. Before the program has started, the
    // slider starts it held at the tick chosen.
    const sought = await page.evaluate(`(async () => {${IN_PAGE}
      let at = displays().length;
      await seek(0, 50);
      const said = { sought: { ...control(), displays: displays().slice(at).map((m) => [m.call, ...m.args]) } };
      at = displays().length;
      for (const tick of [60, 70, 80]) {
        slider(0).value = String(tick);
        slider(0).dispatchEvent(new Event("input"));
      }
      said.dragging = { ...control(), displays: displays().slice(at).map((m) => [m.call, ...m.args]) };
      await frames();
      said.dragged = { ...control(), displays: displays().slice(at).map((m) => [m.call, ...m.args]) };
      await edit();
      said.edited = { ...control(), last: calls().at(-1) };
      await play();
      said.again = control();
      await edit();
      at = displays().length;
      const before = draws().length;
      await seek(0, 20);
      said.unstarted = { ...control(), draws: draws().length - before, displays: displays().slice(at).map((m) => [m.call, ...m.args]) };
      hold().click();
      await frames();
      said.played = { hold: hold().textContent, last: calls().at(-1) };
      await edit();
      return said;
    })()`);
    assert.deepEqual(sought, {
      sought: { readout: "tick 50", hold: "Play", slider: ["50", "1000"], displays: [["pause"], ["seek", 50]] },
      dragging: { readout: "tick 80", hold: "Play", slider: ["80", "1000"], displays: [["seek", 60]] },
      dragged: { readout: "tick 80", hold: "Play", slider: ["80", "1000"], displays: [["seek", 60], ["seek", 80]] },
      edited: { readout: "tick 80", hold: "Play", slider: ["80", "1000"], last: "stop" },
      again: { readout: "tick 0", hold: "Pause", slider: ["0", "1000"] },
      unstarted: { readout: "tick 20", hold: "Play", slider: ["20", "1000"], draws: 1, displays: [["pause"], ["seek", 20]] },
      played: { hold: "Pause", last: "resume" },
    }, "the slider holds the program and seeks to its tick, one seek out at a time and the newest tick next; an edit ends the run and Play starts again from tick 0; the slider starts a program that has not started, held at its tick");

    // A goal lesson whose goal moves: one control under both pictures and
    // no Run, whose Play runs the reader's program and the solution
    // together, holding and seeking both; a run that differs plays on,
    // and an edit ends both.
    const pair = await page.evaluate(`(async () => {${IN_PAGE}
      window.scrollTo(0, document.body.scrollHeight);
      await waitFor("the lesson", () => hold(1));
      const lesson = block(1);
      lesson.scrollIntoView();
      await frames();
      const stages = [...lesson.querySelectorAll(".nomi-goal-pair .nomi-stage")];
      const said = {
        runButtons: stages.map((s) => s.querySelector(".nomi-run-button")?.textContent ?? null),
        controls: lesson.querySelectorAll(".nomi-stage-control").length,
        underBoth: lesson.querySelector(".nomi-goal-pair + .nomi-stage-control") === controlOf(1),
        note: note(1),
        before: control(1),
      };
      const at = displays().length;
      const before = draws().length;
      hold(1).click();
      await waitFor("the drawing run", () => draws().length > before);
      const draw = draws().at(-1);
      const [yours, goal] = draw.pictures.map((p) => p.id);
      const name = (id) => (id === yours ? "yours" : id === goal ? "goal" : id);
      const since = (n) => displays().slice(n).map((m) => [name(m.id), m.call, ...m.args]);
      said.draw = draw.pictures.map((p) => ({ name: name(p.id), goal: p.goal !== undefined, later: p.later !== undefined, solution: p.source.includes("tick) * 2 ") }));
      await waitFor("the answer that it differs", () => /Not yet/.test(lesson.parentElement.textContent + lesson.textContent));
      said.differs = { ...control(1), displays: since(at) };
      // A click on the goal's canvas gives the keys to the reader's, and
      // sends the runs nothing.
      const canvasOf = (s) => s.querySelector("canvas.nomi-stage-canvas");
      document.activeElement?.blur();
      await frames();
      let n = displays().length;
      canvasOf(stages[0]).dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
      said.keys = {
        yours: document.activeElement === canvasOf(stages[1]),
        label: canvasOf(stages[0]).getAttribute("aria-label"),
        displays: since(n),
      };
      n = displays().length;
      hold(1).click();
      await frames();
      said.held = since(n);
      n = displays().length;
      await seek(1, 12);
      said.sought = { readout: readout(1).textContent, displays: since(n) };
      n = displays().length;
      await edit(1);
      said.edited = { displays: since(n), hold: hold(1).textContent };
      return said;
    })()`);
    assert.deepEqual(pair, {
      runButtons: [null, null],
      controls: 1,
      underBoth: true,
      note: "Press Play to compare your picture with the goal.",
      before: { readout: "tick 0", hold: "Play", slider: ["0", "1000"] },
      draw: [
        { name: "yours", goal: true, later: true, solution: false },
        { name: "goal", goal: false, later: false, solution: true },
      ],
      differs: { readout: "tick 0", hold: "Pause", slider: ["0", "1000"], displays: [] },
      keys: {
        yours: true,
        label: "The picture the program should draw. Its program gets the keys your picture gets, and clicking it gives the keys to your picture.",
        displays: [],
      },
      held: [["yours", "pause"], ["goal", "pause"]],
      sought: { readout: "tick 12", displays: [["yours", "seek", 12], ["goal", "seek", 12]] },
      edited: { displays: [["yours", "stop"], ["goal", "stop"]], hold: "Play" },
    }, "a moving goal's lesson has one Play under both pictures, which runs both programs, lets a run that differs play on, gives the keys to yours on a click on the goal, and holds and seeks both; an edit ends both");

    // A run that matches and later differs hears two answers: the lesson
    // bar says it matches, then that it matched at first and at which tick
    // it differs, and the run plays on.
    const twice = await page.evaluate(`(async () => {${IN_PAGE}
      const lesson = block(1);
      lesson.scrollIntoView();
      await frames();
      window.judgeLater = true;
      const before = draws().length;
      hold(1).click();
      await waitFor("the drawing run", () => draws().length > before);
      await frames();
      const status = () => document.querySelector(".nomi-lesson-status").textContent;
      const at = displays().length;
      window.compare({ frame: "", matches: true, difference: "", tick: 30 });
      await frames();
      const said = { matched: { status: status(), hold: hold(1).textContent } };
      window.compare({ frame: "", matches: false, difference: "A shape is in a different place.", tick: 41 });
      await frames();
      said.differs = { status: status(), hold: hold(1).textContent, displays: displays().slice(at).map((m) => m.call) };
      await edit(1);
      return said;
    })()`);
    assert.deepEqual(twice, {
      matched: { status: "Your picture is the same as the goal.", hold: "Pause" },
      differs: { status: "Not yet. It matched the goal at first, but at tick 41: A shape is in a different place.", hold: "Pause", displays: [] },
    }, "a difference after a match replaces the match in the lesson bar, names its tick, and lets the run play on");

    // A still picture keeps its Run button, which reads Stop once its
    // program has run a moment, and has no time control.
    const shown = await page.evaluate(`(async () => {${IN_PAGE}
      const said = { before: { run: button(2).textContent, control: controlOf(2), note: note(2) } };
      const at = calls().length;
      button(2).click();
      said.atOnce = button(2).textContent;
      await waitFor("the drawing run", () => button(2).textContent === "Stop");
      said.running = { run: button(2).textContent, control: controlOf(2) };
      button(2).click();
      await waitFor("the run's end", () => button(2).textContent === "Run");
      said.stopped = calls().slice(at);
      return said;
    })()`);
    assert.deepEqual(shown, {
      before: { run: "Run", control: null, note: "Recorded output. Press Run to run it." },
      atOnce: "Run",
      running: { run: "Stop", control: null },
      stopped: ["stop"],
    }, "a still picture keeps Run, reads Stop only once its program has run a moment, and has no time control");

    // An animation's Output panel shows what its program wrote at the tick
    // on screen, from its first frame. A frame whose output is the one
    // before carries none. Once the run has printed, a tick with no output
    // empties the panel and leaves it in place, through the run's end; a
    // run that never prints keeps it silent.
    const printed = await page.evaluate(`(async () => {${IN_PAGE}
      window.scrollTo(0, 0);
      await frames();
      const panel = () => block(0).querySelector(".nomi-out-panel");
      const look = () => ({
        silent: panel().classList.contains("is-silent"),
        heading: panel().querySelector(":scope > .nomi-out-head .nomi-out-title").textContent,
        text: panel().querySelector(":scope > .nomi-out").textContent,
      });
      await play();
      window.frame(1, "");
      await frames();
      const said = { nothing: look() };
      window.frame(2, "x is 2\\n");
      await frames();
      said.printed = look();
      window.frame(3);
      await frames();
      said.same = look();
      window.frame(4, "");
      await frames();
      said.none = look();
      await edit();
      said.ended = look();
      await play();
      window.frame(1, "");
      await frames();
      await edit();
      said.quiet = look();
      return said;
    })()`);
    assert.deepEqual(printed, {
      nothing: { silent: true, heading: "Output", text: "(no output)" },
      printed: { silent: false, heading: "Output", text: "x is 2\n" },
      same: { silent: false, heading: "Output", text: "x is 2\n" },
      none: { silent: false, heading: "Output", text: "" },
      ended: { silent: false, heading: "Output", text: "" },
      quiet: { silent: true, heading: "Output", text: "(no output)" },
    }, "an animation's panel shows the output of the tick on screen, stays in place once the run has printed, and stays silent for a run that never prints");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
