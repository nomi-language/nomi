// A picture's control follows what its program does. The record chooses
// the control a picture starts with: the Run button for a still, the time
// control for an animation. A run on a picture with the Run button that
// draws a frame past tick 0 turns the button into the time control at that
// frame, on the same canvas and the same run, playing and at the tick
// shown; Pause holds the run, the slider seeks it, and the next start is
// Play. A run the reader gives a key keeps only its button until the next
// start, and a game, a block whose record says its program reads its
// input, has only its button from the start and in every run. A press of
// South or Start on a controller starts a game's picture that is on
// screen and not running, as a press on the picture does, and the program
// never sees that press. From a
// run's start to its first frame the button reads Starting… and the
// picture shown before stays on screen. A run on a
// picture with the time control that ends on its own having drawn tick 0
// alone brings the Run button back. A still run as recorded keeps its Run
// button.
//
// The test loads tour-client.mjs into headless Chrome over the DevTools
// protocol, on a page holding a block recorded as a still, one recorded as
// an animation and one as a game, with a run worker faked to record each message: a
// drawing run draws the frame of tick 0, then the ticks the test sends
// (frame), answers a seek with the frame of its tick, and ends when the
// page stops it or the test ends it (end), and navigator.getGamepads faked
// to list the controllers the test sets (pads). It needs the staged assets in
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

const animation = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) - 100, 0))\nend`;
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore`;
const animationFrame = `first frame:\nStage{width: 400, height: 300}\n${at(-100)}\nlater frame:\nStage{width: 400, height: 300}\n${at(-70)}`;
// A game: an animation whose record says its program reads its input.
const gameFrame = `${animationFrame}\nreads input`;
const still = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(10) |> canvas.show()\nend`;
const stillFrame = `first frame:\nStage{width: 400, height: 300}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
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
        if (m.call === "stop") window.end(m.id);
        else if (m.call === "seek") send({ id: m.id, kind: "frame", tick: m.args[0] });
      } else if (m.op === "draw") {
        for (const p of m.pictures) {
          this.drawing.add(p.id);
          send({ id: p.id, kind: "start" });
          send({ id: p.id, kind: "sem", semtokens: [] });
          // slow holds a run's first frame back, as compiling a long
          // program does, until the test sends it (frame).
          if (!window.slow) send({ id: p.id, kind: "frame", tick: 0 });
        }
      } else {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", semtokens: [] });
        send({ id: m.id, kind: "run", output: "", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {}
};
// pads is the controllers navigator.getGamepads lists, and pad(index,
// held) a standard controller with the buttons at the places held pressed.
window.pads = [];
Object.defineProperty(navigator, "getGamepads", { value: () => window.pads, configurable: true });
window.pad = (index, held = []) => ({
  index,
  mapping: "standard",
  connected: true,
  axes: [0, 0, 0, 0],
  buttons: Array.from({ length: 17 }, (_, b) => ({ pressed: held.includes(b), value: held.includes(b) ? 1 : 0 })),
});
// frame has every drawing run draw the frame of tick, with output, what
// the program wrote at that tick, when it is given.
window.frame = (tick, output) => {
  for (const id of window.worker.drawing) {
    const data = { id, kind: "frame", tick };
    if (output !== undefined) data.output = output;
    window.worker.onmessage({ data });
  }
};
// end has run id, or every drawing run, end, as a program whose main
// returns does, or with error, as one that fails.
window.end = (id, error = "") => {
  for (const run of id === undefined ? [...window.worker.drawing] : [id]) {
    window.worker.drawing.delete(run);
    window.worker.onmessage({ data: { id: run, kind: "drawn" } });
    window.worker.onmessage({ data: { id: run, kind: "run", output: "", error, stage: "" } });
  }
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built(fence("nomi-run", "", still, stillFrame))}
${await built(fence("nomi-run", "", animation, animationFrame))}
${await built(fence("nomi-run", "", animation, gameFrame))}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
// block 0 was recorded as a still, block 1 as an animation, block 2 as a
// game.
const block = (i) => document.querySelectorAll(".nomi-interactive")[i];
const stageOf = (i) => block(i)?.querySelector(".nomi-stage");
const button = (i) => stageOf(i)?.querySelector(".nomi-run-button") ?? null;
const controlOf = (i) => block(i)?.querySelector(".nomi-stage-control") ?? null;
const canvasOf = (i) => stageOf(i).querySelector("canvas.nomi-stage-canvas");
const hold = (i) => controlOf(i)?.querySelector(".nomi-hold-button") ?? null;
const slider = (i) => controlOf(i).querySelector(".nomi-stage-time");
const displays = () => window.posted.filter((m) => m.op === "display").map((m) => [m.call, ...m.args]);
const draws = () => window.posted.filter((m) => m.op === "draw");
// look is what block i's picture shows for its control.
const look = (i) => ({
  run: button(i)?.textContent ?? null,
  control: controlOf(i)
    ? { hold: hold(i).textContent, readout: controlOf(i).querySelector(".nomi-stage-tick").textContent, slider: slider(i).value }
    : null,
});
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 100))));
// edit changes block i's code, which ends its run, and waits for the end.
const edit = async (i) => {
  const ta = block(i).querySelector("textarea");
  ta.value += "\\n";
  ta.dispatchEvent(new Event("input"));
  await waitFor("the run's end", () => window.worker.drawing.size === 0);
  await frames();
};
// started presses press and waits for the drawing run it starts.
const started = async (press) => {
  const before = draws().length;
  press.click();
  await waitFor("the drawing run", () => draws().length > before);
  await frames();
};
`;

test("a picture's control follows whether its program runs on", async (t) => {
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

    // A still run as recorded keeps its Run button, which reads Stop once
    // the run has gone on a moment, and gets no time control.
    const kept = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the pictures", () => button(0) && hold(1));
      block(0).scrollIntoView();
      await frames();
      const said = { before: look(0) };
      await started(button(0));
      await waitFor("Stop", () => button(0).textContent === "Stop");
      said.running = look(0);
      window.end();
      await frames();
      said.ended = look(0);
      return said;
    })()`);
    assert.deepEqual(kept, {
      before: { run: "Run", control: null },
      running: { run: "Stop", control: null },
      ended: { run: "Run", control: null },
    }, "a still run as recorded keeps Run and gets no time control");

    // The still edited into an animation: its run draws a frame past tick
    // 0, and the time control takes the Run button's place there, on the
    // same canvas, playing at the tick shown. Pause holds the run, and the
    // slider seeks it to an earlier tick, whose frame the picture shows.
    // An edit ends the run and leaves the time control, whose Play starts
    // the next run.
    const moved = await page.evaluate(`(async () => {${IN_PAGE}
      await edit(0);
      await started(button(0));
      const canvas = canvasOf(0);
      const said = { atTick0: look(0) };
      window.frame(1, "moving\\n");
      await frames();
      said.atTick1 = { ...look(0), sameCanvas: canvasOf(0) === canvas, output: block(0).querySelector(".nomi-out-panel > .nomi-out").textContent };
      window.frame(40);
      await frames();
      said.atTick40 = look(0);
      let n = displays().length;
      hold(0).click();
      await frames();
      said.paused = { ...look(0), displays: displays().slice(n) };
      n = displays().length;
      slider(0).value = "12";
      slider(0).dispatchEvent(new Event("input"));
      slider(0).dispatchEvent(new Event("change"));
      await frames();
      said.sought = { ...look(0), displays: displays().slice(n), sameCanvas: canvasOf(0) === canvas };
      n = displays().length;
      hold(0).click();
      await frames();
      said.played = { ...look(0), displays: displays().slice(n) };
      await edit(0);
      said.edited = look(0);
      await started(hold(0));
      said.again = look(0);
      canvasOf(0).dispatchEvent(new KeyboardEvent("keydown", { code: "KeyD", key: "d" }));
      await frames();
      said.keyed = { slider: slider(0).hidden, readout: controlOf(0).querySelector(".nomi-stage-tick").hidden };
      await edit(0);
      await started(hold(0));
      said.fresh = slider(0).hidden;
      await edit(0);
      return said;
    })()`);
    assert.deepEqual(moved, {
      atTick0: { run: "Run", control: null },
      atTick1: { run: null, control: { hold: "Pause", readout: "tick 1", slider: "1" }, sameCanvas: true, output: "moving\n" },
      atTick40: { run: null, control: { hold: "Pause", readout: "tick 40", slider: "40" } },
      paused: { run: null, control: { hold: "Play", readout: "tick 40", slider: "40" }, displays: [["pause"]] },
      sought: { run: null, control: { hold: "Play", readout: "tick 12", slider: "12" }, displays: [["seek", 12]], sameCanvas: true },
      played: { run: null, control: { hold: "Pause", readout: "tick 12", slider: "12" }, displays: [["resume"]] },
      edited: { run: null, control: { hold: "Play", readout: "tick 12", slider: "12" } },
      again: { run: null, control: { hold: "Pause", readout: "tick 0", slider: "0" } },
      keyed: { slider: true, readout: true },
      fresh: false,
    }, "a run that draws past tick 0 gets the time control during the run, which holds and seeks it, and the next start is Play; a key the reader gives the run leaves the button alone until the next start");

    // An animation edited into a still: its run ends on its own having
    // drawn tick 0 alone, and the Run button comes back, which runs it
    // again. An animation's run the page stops, or one that fails, keeps
    // the time control.
    const stilled = await page.evaluate(`(async () => {${IN_PAGE}
      block(1).scrollIntoView();
      await frames();
      const said = { before: look(1) };
      await started(hold(1));
      await edit(1);
      said.stopped = look(1);
      await started(hold(1));
      window.end(undefined, "error: div by zero");
      await frames();
      said.failed = look(1);
      await started(hold(1));
      said.running = look(1);
      window.end();
      await frames();
      said.ended = look(1);
      await started(button(1));
      said.again = look(1);
      window.end();
      await frames();
      said.againEnded = look(1);
      return said;
    })()`);
    assert.deepEqual(stilled, {
      before: { run: null, control: { hold: "Play", readout: "tick 0", slider: "0" } },
      stopped: { run: null, control: { hold: "Play", readout: "tick 0", slider: "0" } },
      failed: { run: null, control: { hold: "Play", readout: "tick 0", slider: "0" } },
      running: { run: null, control: { hold: "Pause", readout: "tick 0", slider: "0" } },
      ended: { run: "Run", control: null },
      again: { run: "Run", control: null },
      againEnded: { run: "Run", control: null },
    }, "a run that ends on its own at tick 0 brings the Run button back; a stopped or failed run does not");

    // A game's control is its button alone before any run, while a run
    // goes on, and in the next run, with no key given.
    const game = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the game's picture", () => hold(2));
      block(2).scrollIntoView();
      await frames();
      const bare = () => ({ hold: hold(2).textContent, slider: slider(2).hidden, readout: controlOf(2).querySelector(".nomi-stage-tick").hidden });
      const said = { before: bare() };
      await started(hold(2));
      said.running = bare();
      window.frame(1);
      await frames();
      said.atTick1 = bare();
      await edit(2);
      said.edited = bare();
      await started(hold(2));
      said.again = bare();
      await edit(2);
      return said;
    })()`);
    assert.deepEqual(game, {
      before: { hold: "Play", slider: true, readout: true },
      running: { hold: "Pause", slider: true, readout: true },
      atTick1: { hold: "Pause", slider: true, readout: true },
      edited: { hold: "Play", slider: true, readout: true },
      again: { hold: "Pause", slider: true, readout: true },
    }, "a game's time control is its button alone from the start and in every run");

    // A picture has a Full screen button, which asks the browser to show
    // its stage on the whole screen and, once it does, to show the page
    // again. Headless Chrome grants no request a script makes, so the
    // browser's part is stood in for here.
    const full = await page.evaluate(`(async () => {${IN_PAGE}
      const asked = [];
      let shown = null;
      Element.prototype.requestFullscreen = function () { asked.push("in:" + this.className); shown = this; document.dispatchEvent(new Event("fullscreenchange")); return Promise.resolve(); };
      document.exitFullscreen = () => { asked.push("out"); shown = null; document.dispatchEvent(new Event("fullscreenchange")); return Promise.resolve(); };
      Object.defineProperty(document, "fullscreenElement", { get: () => shown, configurable: true });
      const b = block(2).querySelector("button.nomi-full-button");
      const said = { buttons: [0, 1, 2].map((i) => block(i).querySelectorAll("button.nomi-full-button").length), before: b.getAttribute("aria-pressed") };
      b.click();
      await frames();
      said.on = b.getAttribute("aria-pressed") + " " + block(2).querySelector(".nomi-stage").classList.contains("is-full");
      b.click();
      await frames();
      said.off = b.getAttribute("aria-pressed") + " " + block(2).querySelector(".nomi-stage").classList.contains("is-full");
      said.asked = asked;
      return said;
    })()`);
    assert.deepEqual(full, {
      buttons: [1, 1, 1],
      before: "false",
      on: "true true",
      off: "false false",
      asked: ["in:nomi-stage", "out"],
    }, "a picture's Full screen button shows its stage on the whole screen and the page again");

    // From a run's start to its first frame the button reads Starting…
    // and the picture shown before stays over the run's blank canvas.
    const starting = await page.evaluate(`(async () => {${IN_PAGE}
      const kept = () => block(2).querySelectorAll("canvas.nomi-stage-canvas.is-kept").length;
      const state = () => ({ hold: hold(2).textContent, busy: hold(2).classList.contains("is-starting"), kept: kept(), canvases: block(2).querySelectorAll("canvas").length });
      const said = { before: state() };
      window.slow = true;
      await started(hold(2));
      said.starting = state();
      window.frame(0);
      await frames();
      said.drawn = state();
      window.slow = false;
      await edit(2);
      return said;
    })()`);
    assert.deepEqual(starting, {
      before: { hold: "Play", busy: false, kept: 0, canvases: 1 },
      starting: { hold: "Starting…", busy: true, kept: 1, canvases: 2 },
      drawn: { hold: "Pause", busy: false, kept: 0, canvases: 1 },
    }, "a run shows Starting… and the picture before it until its first frame");

    // A press on a game's picture that is not running starts it, as its
    // Play button does, and the press is not sent to the program. A press
    // on an animation's picture starts nothing.
    const pressed = await page.evaluate(`(async () => {${IN_PAGE}
      const press = (i) => canvasOf(i).dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, pointerId: 1 }));
      const said = { startable: [1, 2].map((i) => stageOf(i).hasAttribute("data-startable")) };
      const before = draws().length;
      press(1);
      await frames();
      said.animation = draws().length - before;
      const sent = displays().length;
      press(2);
      await waitFor("the game's run", () => draws().length > before);
      await frames();
      said.game = draws().length - before;
      said.buttons = displays().slice(sent).filter((d) => d[0] === "button").length;
      said.hold = hold(2).textContent;
      said.running = stageOf(2).hasAttribute("data-startable");
      await edit(2);
      return said;
    })()`);
    assert.deepEqual(pressed, { startable: [false, true], animation: 0, game: 1, buttons: 0, hold: "Pause", running: false }, "a press on a stopped game's picture starts it");

    // A press of South on a controller starts the game's picture, which is
    // on screen and stopped, and the program never sees it: the run's
    // controllers hold back each button held as it starts, South and East,
    // until it is let go, and the next press of South reaches the program.
    // A press of East starts nothing.
    const padded = await page.evaluate(`(async () => {${IN_PAGE}
      const sent = (from) => displays().slice(from).filter((d) => d[0] === "pads").map((d) => d[1].map((p) => p.pressed.flatMap((down, b) => (down ? [b] : []))));
      block(2).scrollIntoView();
      await frames();
      const before = draws().length;
      window.pads = [pad(0, [1])];
      dispatchEvent(new Event("gamepadconnected"));
      await frames();
      const said = { onEast: draws().length - before };
      const from = displays().length;
      window.pads = [pad(0, [0, 1])];
      await waitFor("the game's run", () => draws().length > before);
      await frames();
      said.game = draws().length - before;
      said.held = sent(from);
      window.pads = [pad(0, [1])];
      await frames();
      window.pads = [pad(0, [0, 1])];
      await frames();
      said.pressed = sent(from);
      await edit(2);
      window.pads = [];
      await frames();
      return said;
    })()`);
    assert.deepEqual(padded, { onEast: 0, game: 1, held: [[[]]], pressed: [[[]], [[0]]] }, "a press of South starts a stopped game, and the program never sees it");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
