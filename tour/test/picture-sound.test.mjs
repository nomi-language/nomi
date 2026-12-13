// A drawing run's sounds play on the page while its program goes. The
// page's one AudioContext is made inside the press that starts a run. A
// run's first sounds event anchors its tick at a moment just after the
// context's now, and each sound it starts begins at the anchor plus its
// ticks since the anchor's, so sounds begun 10 ticks apart are 1/6 s
// apart; a stop stops a sound, and a pause silences the run, whose next
// event after it goes on anchors again. An edit ends the run and its
// sounds. A picture gets a Mute button once its run has sounded, which
// turns the page's master gain down and up and keeps the choice in
// localStorage.
//
// The test loads tour-client.mjs into headless Chrome (chrome.mjs) with a
// run worker faked as control-follows.test.mjs fakes it, which posts the
// sounds events the test sends (sounds), and an AudioContext faked to
// record what the page schedules on it, so it says what the page asks of
// Web Audio, not what is heard. It needs the staged assets in public/nomi/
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

const animation = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) - 100, 0))\nend`;
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}\nRestore`;
const animationFrame = `first frame:\nStage{width: 400, height: 300}\n${at(-100)}\nlater frame:\nStage{width: 400, height: 300}\n${at(-70)}`;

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
          send({ id: p.id, kind: "frame", tick: 0 });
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
// sounds has every drawing run send event, as the drawing runner's sounds
// callback does.
window.sounds = (event) => {
  for (const id of window.worker.drawing) window.worker.onmessage({ data: { id, kind: "sounds", event } });
};
window.end = (id) => {
  for (const run of id === undefined ? [...window.worker.drawing] : [id]) {
    window.worker.drawing.delete(run);
    window.worker.onmessage({ data: { id: run, kind: "drawn" } });
    window.worker.onmessage({ data: { id: run, kind: "run", output: "", error: "", stage: "" } });
  }
};
// An AudioContext that records what the page asks of it: each source with
// its start and stops, and each AudioParam's calls. Its time is now, which
// the test moves.
class Param {
  constructor(value) {
    this.value = value;
    this.calls = [];
  }
  setValueAtTime(v, t) { this.calls.push(["set", v, t]); this.value = v; }
  linearRampToValueAtTime(v, t) { this.calls.push(["ramp", v, t]); this.value = v; }
  setTargetAtTime(v, t, c) { this.calls.push(["target", v, t, c]); this.value = v; }
  cancelScheduledValues(t) { this.calls.push(["cancel", t]); }
}
class Node {
  connect(to) { this.to = to; return to; }
  disconnect() {}
}
window.contexts = [];
window.AudioContext = class {
  constructor() {
    window.contexts.push(this);
    this.now = 10;
    this.sampleRate = 48000;
    this.state = "suspended";
    this.destination = new Node();
    this.gains = [];
    this.sources = [];
  }
  get currentTime() { return this.now; }
  resume() { this.state = "running"; return Promise.resolve(); }
  createGain() { const g = new Node(); g.gain = new Param(1); this.gains.push(g); return g; }
  createOscillator() { return this.source({ frequency: new Param(440), type: "sine" }); }
  createBufferSource() { return this.source({}); }
  createBuffer(channels, length) { const data = new Float32Array(length); return { getChannelData: () => data }; }
  source(s) {
    Object.assign(s, { started: null, stops: [], connect: (to) => to });
    s.start = (t) => (s.started = t);
    s.stop = (t) => s.stops.push(t);
    this.sources.push(s);
    return s;
  }
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built(fence("nomi-run", "", animation, animationFrame))}
${await built(fence("nomi-run", "", animation, animationFrame))}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const block = (i) => document.querySelectorAll(".nomi-interactive")[i];
const stageOf = (i) => block(i)?.querySelector(".nomi-stage");
const hold = (i) => block(i)?.querySelector(".nomi-stage-control .nomi-hold-button") ?? null;
const muter = (i) => stageOf(i).querySelector("button.nomi-mute-button");
const heading = (i) => [...stageOf(i).querySelector(".nomi-out-head").children].map((e) => e.className);
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 100))));
const draws = () => window.posted.filter((m) => m.op === "draw");
const started = async (press) => {
  const before = draws().length;
  press.click();
  await waitFor("the drawing run", () => draws().length > before);
  await frames();
};
const audio = () => window.contexts[0];
const master = () => audio().gains.find((g) => g.to === audio().destination);
const round = (x) => (typeof x === "number" ? Math.round(x * 1e6) / 1e6 : x);
// tones is each tone the page started: its frequency, its start, and its
// stops after the one it was started with.
const tones = () => audio().sources.map((s) => ({ hertz: s.frequency.calls[0][1], started: round(s.started), stops: s.stops.slice(1).map(round) }));
const voice = (hertz) => ({ start: 0, length: 0.5, source: "sine", hertz, slideTo: null, volume: 0.3, gains: [[[0, 0], [0.01, 1], [0.5, 0]]] });
const sound = (id, began, hertz) => ({ id, began, voices: [voice(hertz)] });
`;

test("a picture plays its run's sounds and mutes them", async (t) => {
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
    const said = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the pictures", () => hold(0) && hold(1));
      block(0).scrollIntoView();
      await frames();
      const said = { before: { contexts: window.contexts.length, mute: !!muter(0) } };
      await started(hold(0));
      said.pressed = { contexts: window.contexts.length, state: audio().state, master: master().gain.value, mute: !!muter(0) };
      // Two sounds begun 10 ticks apart, the second sent 10 ticks later.
      window.sounds({ tick: 0, reset: false, stop: [], start: [sound(1, 0, 440)] });
      window.sounds({ tick: 10, reset: false, stop: [], start: [sound(2, 10, 660)] });
      await frames();
      said.sounding = { tones: tones(), apart: round(tones()[1].started - tones()[0].started), heading: heading(0), mute: muter(0)?.getAttribute("aria-pressed"), other: !!muter(1) };
      window.sounds({ tick: 12, reset: false, stop: [1], start: [] });
      await frames();
      said.stopped = tones().map((t) => t.stops);
      // Pause silences the run, and sounds nothing while it holds.
      hold(0).click();
      await frames();
      said.paused = tones().map((t) => t.stops);
      window.sounds({ tick: 20, reset: false, stop: [], start: [sound(3, 20, 880)] });
      await frames();
      said.whilePaused = tones().length;
      // Play again: the next event anchors its tick at the context's now.
      hold(0).click();
      audio().now = 20;
      window.sounds({ tick: 50, reset: false, stop: [], start: [sound(4, 48, 880)] });
      await frames();
      said.again = tones().slice(2);
      // A reset, after a seek, stops every sound and anchors again.
      window.sounds({ tick: 60, reset: true, stop: [], start: [sound(5, 55, 440)] });
      await frames();
      said.reset = tones().slice(2);
      // Mute turns the master gain down, keeps the choice, and Unmute
      // turns it up.
      muter(0).click();
      said.muted = { pressed: muter(0).getAttribute("aria-pressed"), kept: localStorage.getItem("nomi-muted"), gain: master().gain.calls.at(-1).map(round) };
      muter(0).click();
      said.unmuted = { pressed: muter(0).getAttribute("aria-pressed"), kept: localStorage.getItem("nomi-muted"), gain: master().gain.calls.at(-1).map(round) };
      muter(0).click();
      // An edit ends the run and its sounds; the Mute button stays.
      const ta = block(0).querySelector("textarea");
      ta.value += "\\n";
      ta.dispatchEvent(new Event("input"));
      await waitFor("the run's end", () => window.worker.drawing.size === 0);
      await frames();
      said.edited = { stops: tones()[3].stops, mute: muter(0)?.getAttribute("aria-pressed") };
      // Another picture whose run sounds gets a Mute button that is muted,
      // as the page's choice is, on the same context.
      block(1).scrollIntoView();
      await frames();
      await started(hold(1));
      window.sounds({ tick: 0, reset: false, stop: [], start: [] });
      await frames();
      said.second = { mute: muter(1)?.getAttribute("aria-pressed"), contexts: window.contexts.length };
      muter(1).click();
      return said;
    })()`);
    assert.deepEqual(said.before, { contexts: 0, mute: false }, "no context and no Mute button before a run");
    assert.deepEqual(said.pressed, { contexts: 1, state: "running", master: 1, mute: false }, "the press makes the context and wakes it; no Mute button before a sound");
    assert.deepEqual(said.sounding, {
      tones: [
        { hertz: 440, started: 10.03, stops: [] },
        { hertz: 660, started: 10.196667, stops: [] },
      ],
      apart: 0.166667,
      heading: ["nomi-out-title", "nomi-grid-button", "nomi-stage-where", "nomi-mute-button", "nomi-full-button", "nomi-out-note"],
      mute: "false",
      other: false,
    }, "the first event anchors its tick 30 ms after now, sounds begun 10 ticks apart start 1/6 s apart, and the picture gets its Mute button beside Full screen");
    assert.deepEqual(said.stopped, [[10.01], []], "a stop stops its sound with a 10 ms fade");
    assert.deepEqual(said.paused, [[10.01], [10.01]], "Pause stops every sound of the run");
    assert.equal(said.whilePaused, 2, "a paused run starts no sound");
    assert.deepEqual(said.again, [{ hertz: 880, started: 20.03, stops: [] }], "after a pause the next event anchors again; a sound begun before its tick is heard from that far into it, at once");
    assert.deepEqual(said.reset, [
      { hertz: 880, started: 20.03, stops: [20.01] },
      { hertz: 440, started: 20.03, stops: [] },
    ], "a reset stops every sound and starts those it lists from as far into them as they began before its tick");
    assert.deepEqual(said.muted, { pressed: "true", kept: "on", gain: ["ramp", 0, 20.01] }, "Mute turns the master gain to 0 and keeps the choice");
    assert.deepEqual(said.unmuted, { pressed: "false", kept: null, gain: ["ramp", 1, 20.01] }, "Unmute turns it back up and forgets the choice");
    assert.deepEqual(said.edited, { stops: [20.01], mute: "true" }, "an edit ends the run's sounds; the Mute button stays");
    assert.deepEqual(said.second, { mute: "true", contexts: 1 }, "every picture shares the page's choice and its one context");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
