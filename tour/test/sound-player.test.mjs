// A block whose program hands the page one sound shows a sound player in
// place of a picture (sound-player.mjs). The test builds a page as the
// build does (rehype-shiki.mjs, then prehighlight.mjs with the staged wasm,
// which stages each block's voices) and loads it into headless Chrome with
// the real run worker and an AudioContext faked as picture-sound.test.mjs
// fakes it, which records what the page schedules and whose time the test
// moves; the wave is rendered by the browser's own OfflineAudioContext.
// With its staged voices a player plays with no request for the compiler's
// or the drawing runner's wasm,
// starting one oscillator per tone; its playhead follows the context's
// time and goes back to the start at the end; Loop schedules the next pass
// before the end and goes on past it; a click on the canvas moves the
// place; Play on a second player stops the first; and after an edit Play
// reads "Starting…", the worker runs the program, and the notes change.
// The audio assertions say what the page asks of Web Audio, not what is
// heard. NOMI_PLAYER_SHOTS names a directory to save each player's picture
// in. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const program = (body) => `import\n    std::duration.Duration\n    std::pitch.Pitch\n    std::sound.{self, Sound}\nend\n\nfn main()\n    sound.play(beep())\nend\n\nfn beep() -> Sound\n${body}\nend`;
const square = program(`    sound.tone(Pitch"A4", Duration"200ms", .Square)`);
const squareRecord = `sound:\nseconds: 0.2\nVoice{start: 0.0, length: 0.2, source: "square", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}`;
const thump = program(
  `    sound.mix([\n        sound.noise(Duration"150ms") |> sound.fading(Duration"150ms") |> sound.volume(30%),\n        sound.tone(Pitch"110hz", Duration"300ms", .Square) |> sound.fading(Duration"300ms"),\n    ])`,
);
const thumpRecord = `sound:\nseconds: 0.3\nVoice{start: 0.0, length: 0.15, source: "noise", hertz: 0.0, slide_to: None, volume: 0.3, gains: [[(0.0, 1.0), (0.0, 1.0), (0.15, 0.0)]]}\nVoice{start: 0.0, length: 0.3, source: "square", hertz: 110.0, slide_to: None, volume: 1.0, gains: [[(0.0, 1.0), (0.0, 1.0), (0.3, 0.0)]]}`;

const FAKE_AUDIO = `<script>
class Param {
  constructor(value) { this.value = value; this.calls = []; }
  setValueAtTime(v, t) { this.calls.push(["set", v, t]); this.value = v; }
  linearRampToValueAtTime(v, t) { this.calls.push(["ramp", v, t]); this.value = v; }
  cancelScheduledValues(t) { this.calls.push(["cancel", t]); }
}
class Node { connect(to) { this.to = to; return to; } disconnect() {} }
window.contexts = [];
window.AudioContext = class {
  constructor() {
    window.contexts.push(this);
    this.now = 10;
    this.sampleRate = 48000;
    this.state = "suspended";
    this.destination = new Node();
    this.sources = [];
  }
  get currentTime() { return this.now; }
  resume() { this.state = "running"; return Promise.resolve(); }
  createGain() { const g = new Node(); g.gain = new Param(1); return g; }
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
</script>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 1200) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what);
};
const frames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 50))));
const widgets = () => [...document.querySelectorAll(".nomi-interactive:not(.is-static)")];
const player = (i) => widgets()[i].querySelector(".nomi-player");
const play = (i) => player(i).querySelector(".nomi-hold-button");
const loop = (i) => player(i).querySelector(".nomi-loop-button");
const readout = (i) => player(i).querySelector(".nomi-player-time").textContent;
const notes = (i) => player(i).querySelector(".nomi-player-notes").textContent;
const head = (i) => player(i).querySelector(".nomi-player-head").style.left;
const audio = () => window.contexts[0];
const oscillators = () => audio().sources.filter((s) => s.frequency);
// waved answers whether player i's canvas shows a wave: pixels drawn in
// its lower half.
const waved = (i) => {
  const c = player(i).querySelector("canvas");
  const data = c.getContext("2d").getImageData(0, Math.round(c.height * 0.6), c.width, Math.round(c.height * 0.3)).data;
  let n = 0;
  for (let k = 3; k < data.length; k += 4) if (data[k] > 0) n++;
  return n > c.width;
};
`;

test("a sound block gets a sound player", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/nomi.wasm.gz"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const { prehighlighter } = await import("../prehighlight.mjs");
  const processHtml = await prehighlighter();
  const staged = {};
  const html = processHtml(await built([...fence("nomi-run", "", square, squareRecord), ...fence("nomi-run", "", thump, thumpRecord)]), (path, contents) => {
    staged[`/nomi/${path}`] = contents;
  });
  assert.equal((html.match(/data-nomi-voices="/g) ?? []).length, 2, "each block's voices are in its page");
  assert.doesNotMatch(html, /data-nomi-draws|data-nomi-image/, "a sound block draws nothing and stages no image");
  const doc = `<!doctype html><html data-theme="light"><head><meta charset="utf-8"><link rel="stylesheet" href="/tour.css">${FAKE_AUDIO}<script type="module" src="/nomi/tour-client.mjs"></script></head><body><main style="max-width: 46rem; margin: 0 auto">${html}</main></body></html>`;
  const server = await serve(doc, staged);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let page = null;
  // The compiler and the drawing runner; the editor's grammar is
  // tree-sitter's wasm, which every block loads to become an editor.
  const wasm = () => server.requests.filter((p) => /\/nomi(-draw)?\.wasm(\.gz)?$/.test(p));
  try {
    page = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const shown = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the players", () => widgets().length === 2 && player(0) && player(1));
      player(0).scrollIntoView();
      await waitFor("the waves", () => waved(0) && waved(1));
      return widgets().map((w, i) => ({
        heading: w.querySelector(".nomi-player .nomi-out-title").textContent,
        pictures: w.querySelectorAll(".nomi-stage").length,
        notes: notes(i),
        readout: readout(i),
        axis: [...w.querySelectorAll(".nomi-player-tick")].map((s) => s.textContent),
        mute: !!w.querySelector(".nomi-player button.nomi-mute-button"),
      }));
    })()`);
    assert.deepEqual(shown, [
      { heading: "Sound", pictures: 0, notes: "Notes: A4.", readout: "0.00s / 0.20s", axis: ["0", "50ms", "100ms", "150ms", "200ms"], mute: true },
      { heading: "Sound", pictures: 0, notes: "Notes: noise, A2.", readout: "0.00s / 0.30s", axis: ["0", "50ms", "100ms", "150ms", "200ms", "250ms", "300ms"], mute: true },
    ], "each block has a player, its notes from the staged voices, and no picture");

    const shots = process.env.NOMI_PLAYER_SHOTS;
    if (shots) {
      mkdirSync(shots, { recursive: true });
      for (const [i, name] of [[0, "square-tone.png"], [1, "noise-and-low-note.png"]]) {
        const box = await page.evaluate(`(() => { const b = document.querySelectorAll(".nomi-player")[${i}].getBoundingClientRect(); return { x: b.left + scrollX, y: b.top + scrollY, width: b.width, height: b.height }; })()`);
        const { data } = await page.send("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 2 }, captureBeyondViewport: true });
        writeFileSync(join(shots, name), Buffer.from(data, "base64"));
      }
    }

    const played = await page.evaluate(`(async () => {${IN_PAGE}
      const said = {};
      play(0).click();
      await frames();
      said.started = { contexts: window.contexts.length, button: play(0).textContent, tones: oscillators().map((o) => [o.type, o.frequency.calls[0][1], o.started]) };
      audio().now += 0.1;
      await frames();
      said.halfway = { readout: readout(0), head: head(0) };
      audio().now += 0.2;
      await frames();
      said.ended = { readout: readout(0), head: head(0), button: play(0).textContent };
      // Loop: the next pass is scheduled before the end, and the playhead
      // goes on past it.
      loop(0).click();
      play(0).click();
      await frames();
      audio().now += 0.15;
      await frames();
      said.looping = { tones: oscillators().length, readout: readout(0) };
      audio().now += 0.1;
      await frames();
      said.past = { readout: readout(0), button: play(0).textContent };
      play(0).click();
      loop(0).click();
      await frames();
      // A click at the canvas's middle moves the place to the middle.
      const box = player(0).querySelector("canvas").getBoundingClientRect();
      const at = { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2, button: 0, pointerId: 1, bubbles: true };
      player(0).querySelector(".nomi-player-view").dispatchEvent(new PointerEvent("pointerdown", at));
      player(0).querySelector(".nomi-player-view").dispatchEvent(new PointerEvent("pointerup", at));
      said.sought = { readout: readout(0), head: head(0), button: play(0).textContent };
      // Play on the second player stops the first.
      play(0).click();
      await frames();
      const before = oscillators().length;
      play(1).click();
      await frames();
      said.second = { first: play(0).textContent, second: play(1).textContent, stopped: oscillators()[before - 1].stops.length > 1, tones: oscillators().slice(before).map((o) => o.frequency.calls[0][1]), noise: audio().sources.filter((s) => !s.frequency).length };
      play(1).click();
      return said;
    })()`);
    assert.equal(wasm().length, 0, "playing staged voices loads no wasm: " + wasm().join(" "));
    assert.deepEqual(played.started, { contexts: 1, button: "Pause", tones: [["square", 440, 10.03]] }, "Play makes the context and starts the voice's oscillator 30 ms ahead");
    assert.deepEqual(played.halfway, { readout: "0.07s / 0.20s", head: "35%" }, "the playhead follows the context's time");
    assert.deepEqual(played.ended, { readout: "0.00s / 0.20s", head: "0%", button: "Play" }, "at the end it stops and goes back to the start");
    assert.equal(played.looping.tones, 3, "Loop schedules the next pass before the end");
    assert.equal(played.past.button, "Pause", "and the sound goes on past the end");
    assert.equal(played.past.readout, "0.02s / 0.20s", "into the next pass");
    assert.deepEqual(played.sought, { readout: "0.10s / 0.20s", head: "50%", button: "Play" }, "a click moves the place");
    assert.deepEqual(played.second, { first: "Play", second: "Pause", stopped: true, tones: [110], noise: 1 }, "the second player stops the first and plays its tone and its noise");

    // An edit: Play runs the program in the worker, and its notes change.
    const edited = await page.evaluate(`(async () => {${IN_PAGE}
      const ta = widgets()[0].querySelector("textarea");
      ta.value = ta.value.replace('Pitch"A4"', 'Pitch"A5"');
      ta.dispatchEvent(new Event("input"));
      await frames();
      play(0).click();
      const starting = play(0).textContent;
      await waitFor("the edited program's sound", () => notes(0) !== "Notes: A4." && play(0).textContent === "Pause", 3600);
      return { starting, notes: notes(0), tone: oscillators().at(-1).frequency.calls[0][1] };
    })()`);
    assert.deepEqual(edited, { starting: "Starting…", notes: "Notes: A5.", tone: 880 }, "after an edit Play starts the program and plays what it hands over");
    assert.ok(server.requests.includes("/nomi/nomi.wasm.gz"), "the edited program loaded the compiler");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
